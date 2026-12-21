use super::*;
use std::{
    ffi::CString,
    fs,
    time::{Duration, Instant},
};
const NA: &str = "Недоступно";
const GIB: f64 = 1073741824.;

fn usage(used: u64, total: u64) -> String {
    format!("{:.2} / {:.2} ГиБ", used as f64 / GIB, total as f64 / GIB)
}
fn temperature() -> Option<String> {
    for entry in fs::read_dir("/sys/class/hwmon").ok()?.flatten() {
        let p = entry.path();
        let name = fs::read_to_string(p.join("name")).unwrap_or_default();
        if matches!(name.trim(), "k10temp" | "coretemp" | "zenpower") {
            let t = fs::read_to_string(p.join("temp1_input"))
                .ok()?
                .trim()
                .parse::<i32>()
                .ok()?;
            return Some(format!("{:.0} °C", t as f64 / 1000.));
        }
    }
    None
}
use std::{collections::BTreeMap, path::PathBuf};
#[derive(PartialEq, Clone)]
struct Disk {
    key: String,
    name: String,
    tech: String,
    free: String,
}
struct Edit {
    disk: Disk,
    text: String,
    failed: bool,
}
type Names = BTreeMap<String, String>;
fn names_path() -> io::Result<PathBuf> {
    Ok(Settings::config_home()?.join("thanatos-familiar/disks.conf"))
}
fn names() -> Names {
    names_path()
        .and_then(|p| crate::config::read_text(p, 256 * 1024))
        .unwrap_or_default()
        .lines()
        .filter_map(|s| {
            let (k, v) = s.split_once('\t')?;
            (v.chars().count() <= 64 && !v.is_empty()).then(|| (k.to_owned(), v.to_owned()))
        })
        .collect()
}
fn save_names(map: &Names) -> io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let path = names_path()?;
    fs::create_dir_all(path.parent().unwrap())?;
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut f = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&tmp)?;
    let result = (|| {
        for (k, v) in map {
            writeln!(f, "{k}\t{v}")?;
        }
        f.sync_all()?;
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}
fn decode_label(s: &str) -> String {
    let mut bytes = Vec::new();
    let mut rest = s.as_bytes();
    while !rest.is_empty() {
        if rest.starts_with(b"\\x") && rest.len() >= 4 {
            if let Ok(n) = u8::from_str_radix(std::str::from_utf8(&rest[2..4]).unwrap_or(""), 16) {
                bytes.push(n);
                rest = &rest[4..];
                continue;
            }
        }
        bytes.push(rest[0]);
        rest = &rest[1..];
    }
    String::from_utf8_lossy(&bytes).replace(char::is_control, " ")
}
fn links(dir: &str) -> BTreeMap<PathBuf, String> {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            Some((
                e.path().canonicalize().ok()?,
                decode_label(e.file_name().to_str()?),
            ))
        })
        .collect()
}
fn mounts(text: &str) -> Vec<(PathBuf, String, String)> {
    let mut rows = Vec::new();
    for line in text.lines() {
        let Some((head, tail)) = line.split_once(" - ") else {
            continue;
        };
        let mut fields = tail.split_whitespace();
        let (Some(kind), Some(dev), Some(path)) =
            (fields.next(), fields.next(), head.split_whitespace().nth(4))
        else {
            continue;
        };
        if !dev.starts_with("/dev/")
            || ["/dev/loop", "/dev/ram", "/dev/zram", "/dev/fd/"]
                .iter()
                .any(|p| dev.starts_with(p))
            || matches!(
                kind,
                "tmpfs"
                    | "devtmpfs"
                    | "overlay"
                    | "squashfs"
                    | "proc"
                    | "sysfs"
                    | "fusectl"
                    | "autofs"
                    | "devpts"
            )
        {
            continue;
        }
        let decode = |s: &str| {
            s.replace("\\040", " ")
                .replace("\\011", "\t")
                .replace("\\012", "\n")
                .replace("\\134", "\\")
        };
        let dev = PathBuf::from(decode(dev));
        rows.push((
            dev.canonicalize().unwrap_or(dev),
            decode(path),
            kind.to_owned(),
        ));
    }
    // Prefer the root mount, then a short path over a nested bind or snapshot.
    rows.sort_by_key(|(_, p, _)| (p != "/", p.len()));
    let mut seen = std::collections::HashSet::new();
    rows.retain(|(dev, _, _)| seen.insert(dev.clone()));
    rows
}
fn disks() -> Vec<Disk> {
    let labels = links("/dev/disk/by-label");
    let ids = links("/dev/disk/by-uuid");
    let mut rows = vec![];
    for (dev, path, kind) in mounts(&fs::read_to_string("/proc/self/mountinfo").unwrap_or_default())
    {
        let Ok(c) = CString::new(path.as_str()) else {
            continue;
        };
        let mut stat = std::mem::MaybeUninit::uninit();
        let free = unsafe {
            if libc::statvfs(c.as_ptr(), stat.as_mut_ptr()) == 0 {
                let s = stat.assume_init();
                format!("{:.2} ГиБ", s.f_bavail as f64 * s.f_frsize as f64 / GIB)
            } else {
                NA.into()
            }
        };
        let key = ids
            .get(&dev)
            .cloned()
            .unwrap_or_else(|| dev.display().to_string().replace(char::is_control, " "));
        let name = if path == "/" {
            "Системный диск".into()
        } else {
            labels.get(&dev).cloned().unwrap_or_else(|| path.clone())
        };
        let tech = format!("{} · {} · {}", dev.display(), kind, path);
        rows.push(Disk {
            key,
            name,
            tech,
            free,
        });
    }
    rows
}
#[test]
fn mount_groups() {
    let rows=mounts("1 2 0:1 /@home /home rw - btrfs /dev/sda2 rw\n2 1 0:2 /@ / rw - btrfs /dev/sda2 rw\n3 1 0:3 / /proc rw - proc proc rw\n4 1 0:4 / /snap rw - squashfs /dev/loop1 ro\n5 1 0:5 / /share\\040disk rw - ext4 /dev/sdb1 rw");
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].1, "/");
    assert_eq!(rows[1].1, "/share disk");
    assert_eq!(decode_label("Мои\\x20дела"), "Мои дела");
}
fn cpu() -> Option<(u64, u64)> {
    let stat = fs::read_to_string("/proc/stat").ok()?;
    let v = stat
        .lines()
        .next()?
        .split_whitespace()
        .skip(1)
        .take(8)
        .map(str::parse::<u64>)
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    Some((v.iter().sum(), v.get(3)? + v.get(4)?))
}
fn process() -> Option<(Instant, f64)> {
    let mut t = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    if unsafe { libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &mut t) } != 0 {
        return None;
    }
    Some((Instant::now(), t.tv_sec as f64 + t.tv_nsec as f64 / 1e9))
}
pub struct Status {
    pub next: Instant,
    gpu: Option<crate::gpu::Worker>,
    cpu: Option<(u64, u64)>,
    process: Option<(Instant, f64)>,
    values: [String; 9],
    disks: Vec<Disk>,
    names: Names,
    edit: Option<Edit>,
    offset: usize,
}
impl Status {
    pub fn new() -> Self {
        Self {
            next: Instant::now(),
            gpu: crate::gpu::Worker::start(),
            cpu: None,
            process: None,
            values: Default::default(),
            disks: vec![],
            names: names(),
            edit: None,
            offset: 0,
        }
    }
    pub fn gpu_fd(&self) -> i32 {
        self.gpu.as_ref().map_or(-1, crate::gpu::Worker::fd)
    }
    pub fn deadline(&self) -> Instant {
        self.gpu
            .as_ref()
            .and_then(crate::gpu::Worker::deadline)
            .map_or(self.next, |t| t.min(self.next))
    }
    pub fn edit(&mut self, i: usize) {
        if let Some(disk) = self.disks.get(i + self.offset) {
            self.edit = Some(Edit {
                disk: disk.clone(),
                text: self.names.get(&disk.key).cloned().unwrap_or_default(),
                failed: false,
            });
        }
    }
    pub fn input(&mut self, key: u32, ch: Option<char>) -> bool {
        let Some(e) = &mut self.edit else {
            return false;
        };
        match key {
            1 => self.edit = None,
            14 => {
                e.text.pop();
            }
            28 | 96 => {
                let mut next = self.names.clone();
                let text = e.text.trim();
                if text.is_empty() {
                    next.remove(&e.disk.key);
                } else {
                    next.insert(e.disk.key.clone(), text.into());
                }
                if save_names(&next).is_ok() {
                    self.names = next;
                    self.edit = None;
                } else {
                    e.failed = true;
                }
            }
            _ => {
                if let Some(c) = ch.filter(|c| !c.is_control() && e.text.chars().count() < 64) {
                    e.text.push(c)
                } else {
                    return false;
                }
            }
        }
        true
    }
    pub fn scroll(&mut self, d: i32) -> bool {
        if self.edit.is_some() {
            return false;
        }
        let prev = self.offset;
        self.offset = self
            .offset
            .saturating_add_signed(d as isize)
            .min(self.disks.len().saturating_sub(4));
        prev != self.offset
    }
    pub fn update(&mut self, now: Instant) -> bool {
        let mut gpu_changed = false;
        if let Some(worker) = &mut self.gpu {
            if let Some(sample) = worker.receive(now) {
                let [gpu, temp, used, total] = sample;
                let values = [
                    if gpu <= 100 {
                        format!("{gpu}%")
                    } else {
                        NA.into()
                    },
                    if temp != u64::MAX {
                        format!("{temp} °C")
                    } else {
                        NA.into()
                    },
                    if total != u64::MAX && used <= total {
                        usage(used, total)
                    } else {
                        NA.into()
                    },
                ];
                for (i, value) in [2, 3, 6].into_iter().zip(values) {
                    gpu_changed |= self.values[i] != value;
                    self.values[i] = value;
                }
            }
        }
        if now < self.next {
            return gpu_changed;
        }
        self.next = now + Duration::from_secs(2);
        if let Some(worker) = &mut self.gpu {
            worker.request(now);
        }
        let current = cpu();
        let load = self.cpu.zip(current).and_then(|((a, b), (c, d))| {
            let total = c.checked_sub(a)?;
            let busy = total.checked_sub(d.checked_sub(b)?)?;
            (total > 0).then(|| format!("{:.1}%", busy as f64 * 100. / total as f64))
        });
        self.cpu = current;
        let current = process();
        let own = self.process.zip(current).and_then(|((a, b), (c, d))| {
            let n = unsafe { libc::sysconf(libc::_SC_NPROCESSORS_ONLN) };
            (n > 0 && c > a)
                .then(|| format!("{:.4}%", 100. * (d - b) / (c - a).as_secs_f64() / n as f64))
        });
        self.process = current;
        let info = fs::read_to_string("/proc/meminfo").unwrap_or_default();
        let [total, avail, swap, free] = crate::memory::values(&info);
        let pair = |total: Option<u64>, free: Option<u64>| match (total, free) {
            (Some(t), Some(f)) if t >= f => usage((t - f) * 1024, t * 1024),
            _ => NA.into(),
        };
        let rss = fs::read_to_string("/proc/self/status")
            .ok()
            .and_then(|s| {
                s.lines()
                    .find_map(|l| l.strip_prefix("VmRSS:"))?
                    .split_whitespace()
                    .next()?
                    .parse::<u64>()
                    .ok()
            })
            .map(|kb| format!("{:.2} МиБ", kb as f64 / 1024.));
        let [gpu, temp, vram] = [2, 3, 6].map(|i| {
            if self.values[i].is_empty() {
                NA.into()
            } else {
                self.values[i].clone()
            }
        });
        let values = [
            load.unwrap_or_else(|| NA.into()),
            temperature().unwrap_or_else(|| NA.into()),
            gpu,
            temp,
            pair(total, avail),
            if swap == Some(0) {
                "Отключён".into()
            } else {
                pair(swap, free)
            },
            vram,
            own.unwrap_or_else(|| NA.into()),
            rss.unwrap_or_else(|| NA.into()),
        ];
        let rows = disks();
        let changed = gpu_changed || values != self.values || rows != self.disks;
        self.values = values;
        self.disks = rows;
        self.scroll(0);
        changed
    }
}
impl Canvas {
    pub(super) fn status(&mut self, s: &Status) {
        self.rect(0, 0, W, 58, SIDE);
        self.text(24, 18, "Состояние ПК", WHITE, true);
        self.text(410, 18, "Обновление каждые 2 с", DIM, false);
        self.button(666, 12, 42, "Х", false, Action::Close);
        let v = &s.values;
        for (i, name) in ["CPU", "GPU"].iter().enumerate() {
            let x = 20 + i * 350;
            self.tile(x, 74, 338, 76, TILE);
            self.text(x + 15, 85, name, LIGHT, true);
            self.text(x + 15, 113, &v[i * 2], WHITE, true);
            self.text(x + 182, 113, &v[i * 2 + 1], WHITE, true);
        }
        for (i, name) in ["RAM", "Swap", "VRAM"].iter().enumerate() {
            let x = 20 + i * 232;
            self.tile(x, 162, 224, 73, TILE);
            self.text(x + 14, 171, name, LIGHT, true);
            self.text(x + 14, 199, &v[4 + i], WHITE, false);
        }
        if let Some(e) = &s.edit {
            self.text(24, 251, &self.short(&e.disk.tech, 670, true), LIGHT, true);
            self.tile(20, 283, 688, 38, TILE);
            let mut value = e.text.as_str();
            while value
                .chars()
                .map(|c| self.font.glyph(c, false)[0] as usize)
                .sum::<usize>()
                > 646
            {
                value = &value[value.chars().next().unwrap().len_utf8()..];
            }
            self.text(32, 290, &format!("{value}|"), WHITE, false);
            self.text(
                24,
                330,
                if e.failed {
                    "Не удалось сохранить название."
                } else {
                    "Своё название · Оставьте поле пустым для сброса"
                },
                if e.failed { 0xffff837f } else { DIM },
                false,
            );
            self.button(24, 372, 206, "Сохранить", true, Action::DiskSave);
            self.button(246, 372, 170, "Отмена", false, Action::DiskCancel);
        } else {
            self.text(24, 253, "СВОБОДНО НА ДИСКАХ", LIGHT, true);
            self.text(
                334,
                253,
                if s.disks.len() > 4 {
                    "Имя — щелчок · Список — колесо"
                } else {
                    "Нажмите на диск, чтобы назвать его"
                },
                DIM,
                false,
            );
            if s.disks.is_empty() {
                self.text(24, 285, NA, DIM, false);
            }
            for (i, d) in s.disks.iter().skip(s.offset).take(4).enumerate() {
                let y = 285 + i * 33;
                let label = s.names.get(&d.key).unwrap_or(&d.name);
                self.text(24, y, &self.short(label, 242, false), WHITE, false);
                self.text(278, y, &self.short(&d.tech, 246, false), DIM, false);
                self.text(538, y, &d.free, WHITE, true);
                self.hit([20, y - 5, 688, 32], Action::DiskEdit(i));
            }
        }
        self.rect(0, 430, W, 82, SIDE);
        self.text(24, 444, "Thanatos Familiar", LIGHT, true);
        self.text(
            24,
            474,
            &format!("CPU  {}   (от общей мощности)", v[7]),
            WHITE,
            false,
        );
        self.text(480, 474, &format!("RAM  {}", v[8]), WHITE, false);
    }
}
