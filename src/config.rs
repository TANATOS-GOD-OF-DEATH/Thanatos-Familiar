use std::{
    env, fs,
    io::{self, Read, Write},
    os::unix::fs::OpenOptionsExt,
    path::PathBuf,
};

// Read at most limit + 1 bytes, even if the file grows after opening.
// O_NONBLOCK prevents waiting for a writer on a misplaced FIFO.
pub(crate) fn read_text(path: impl AsRef<std::path::Path>, limit: u64) -> io::Result<String> {
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() > limit {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut text = String::new();
    file.take(limit + 1).read_to_string(&mut text)?;
    if text.len() as u64 > limit {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(text)
}

pub const RADII: [i32; 4] = [100, 250, 500, 0];
pub const ICON_SIZES: [i32; 6] = [24, 32, 48, 64, 96, 128];
pub const SIZES: [i32; 5] = [64, 96, 128, 192, 256];
pub fn next_size(sizes: &[i32], current: i32, up: bool) -> i32 {
    let i = sizes.partition_point(|&v| v < current);
    sizes[if up { (i + 1).min(sizes.len() - 1) } else { i.saturating_sub(1) }]
}
pub const RATES: [u64; 3] = [6, 12, 24];
pub const SLEEPS: [u64; 6] = [30, 60, 120, 300, 600, 0];
pub const LIMITS: [usize; 5] = [20, 50, 100, 250, 500];
pub const INTERVALS: [u64; 4] = [2, 5, 10, 30];

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Position {
    pub folded: Option<[i32; 4]>,
    pub output: String,
    pub x: i32,
    pub y: i32,
}

// One list defines the typed keys, defaults and on-disk representation.
macro_rules! settings {
    ($($key:ident:$ty:ty=$value:expr),+ $(,)?)=>{
        #[derive(Clone,Copy,PartialEq,Debug)]
        pub struct Settings {$(pub $key:$ty,)+}
        impl Default for Settings {
            fn default()->Self { Self{$($key:$value,)+} }
        }
        impl Settings {
            fn encode(self,pos:&Position)->String{
                let mut txt=String::new();
                $(txt.push_str(&format!("{}={}\n",stringify!($key),self.$key));)+
                txt.push_str(&format!("output={}\nx={}\ny={}\n",pos.output,pos.x,pos.y));
                if self.compact{if let Some([x,y,ix,iy])=pos.folded{txt.push_str(&format!("folded={x},{y},{ix},{iy}\n"));}}
                txt
            }
            fn decode(txt:&str)->Option<(Self,Position)>{
                let mut fields=std::collections::HashMap::new();
                for line in txt.lines(){
                    let (k,v)=line.split_once('=')?;
                    if fields.insert(k,v).is_some(){return None;}
                }
                if !fields.contains_key("music"){for (k,v) in [("music","true"),("dance","true"),("remarks","true"),("frequency","1"),("player","")]{if fields.insert(k,v).is_some(){return None;}}}
                if !fields.contains_key("rhythm"){
                    for (k,v) in [("rhythm","false"),("sensitivity","1"),("intensity","1")]{
                        if fields.insert(k,v).is_some(){return None;}
                    }
                }
                if !fields.contains_key("history"){
                    for (k,v) in [("history","true"),("limit","100"),("badge","true"),("clear_lock","true")]{
                        if fields.insert(k,v).is_some(){return None;}
                    }
                }
                for k in ["wheel","petting","gestures","wander","return_home"]{fields.entry(k).or_insert("true");}
                fields.entry("radius").or_insert("250");
                for (key,value) in [("volume","35"),("mail_sound","false"),("memory_sound","true"),("timer_sound","true")]{fields.entry(key).or_insert(value);}
                fields.entry("snap").or_insert("false");fields.entry("chatter").or_insert("true");
                for (key,value) in [("cycle","true"),("nap_min","5"),("nap_max","15"),("awake_min","10"),("awake_max","30"),("flight","1")]{fields.entry(key).or_insert(value);}
                for (key,value) in [("compact","false"),("fold_game","false"),("icon_size","32")]{fields.entry(key).or_insert(value);}
                fields.entry("game_all_outputs").or_insert("false");
                let folded=match fields.remove("folded"){None=>None,Some(v)=>Some(v.split(',').map(str::parse::<i32>).collect::<Result<Vec<_>,_>>().ok()?.try_into().ok()?)};
                let s=Self{$($key:fields.remove(stringify!($key))?.parse().ok()?,)+};
                let pos=Position{folded,output:fields.remove("output")?.to_owned(),x:fields.remove("x")?.parse().ok()?,y:fields.remove("y")?.parse().ok()?};
                (fields.is_empty()&&s.valid()&&pos.output.len()<256).then_some((s,pos))
            }
        }
    }
}
settings! {
 compact:bool=false,fold_game:bool=false,game_all_outputs:bool=false,icon_size:i32=32,volume:u64=35,mail_sound:bool=false,memory_sound:bool=true,timer_sound:bool=true,
 cycle:bool=true,nap_min:u64=5,nap_max:u64=15,awake_min:u64=10,awake_max:u64=30,flight:u8=1,
 snap:bool=false,chatter:bool=true,wander:bool=true,return_home:bool=true,radius:i32=250,
 size:i32=128, wheel:bool=true,petting:bool=true,gestures:bool=true, fps:u64=12, sleep:u64=120,
 blink:bool=true, glance:bool=true, kick:bool=true, sparks:bool=true,
 tone:usize=2, ram:bool=true, swap:bool=true,
 ram_warn:u64=80,ram_critical:u64=95,swap_warn:u64=80,swap_critical:u64=95,interval:u64=5,
 history:bool=true,limit:usize=100,badge:bool=true,clear_lock:bool=true,
 notify:bool=false, collect:bool=true, wake:bool=true,
 seconds:u64=8, critical_seconds:u64=10, auto:bool=false,
 rhythm:bool=false,sensitivity:usize=1,intensity:usize=1,
 music:bool=true,dance:bool=true,remarks:bool=true,frequency:usize=1,player:Preference=Preference::default(),
}
impl Settings {
    pub fn thresholds(self) -> [(bool, u64, u64); 2] {
        [
            (self.ram, self.ram_warn, self.ram_critical),
            (self.swap, self.swap_warn, self.swap_critical),
        ]
    }
    pub fn valid(self) -> bool {
        ICON_SIZES.contains(&self.icon_size)
            && !(self.auto && self.fold_game)
            && self.flight <= 2
            && [
                (self.nap_min, self.nap_max),
                (self.awake_min, self.awake_max),
            ]
            .iter()
            .all(|&(min, max)| min >= 1 && min <= max && max <= 180)
            && self.volume <= 100
            && RADII.contains(&self.radius)
            && LIMITS.contains(&self.limit)
            && SIZES.contains(&self.size)
            && RATES.contains(&self.fps)
            && SLEEPS.contains(&self.sleep)
            && INTERVALS.contains(&self.interval)
            && self.tone < 4
            && self.frequency < 3
            && self.sensitivity < 3
            && self.intensity < 3
            && self
                .thresholds()
                .iter()
                .all(|&(_, w, c)| w > 0 && w < c && c <= 100)
            && (1..=60).contains(&self.seconds)
            && (1..=60).contains(&self.critical_seconds)
    }
    pub(crate) fn config_home() -> io::Result<PathBuf> {
        let base = env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .ok_or(io::ErrorKind::NotFound)?;
        Ok(base)
    }
    fn path() -> io::Result<PathBuf> {
        Ok(Self::config_home()?.join("thanatos-familiar/settings.conf"))
    }
    pub fn load() -> (Self, Position, Vec<String>) {
        Self::path()
            .ok()
            .and_then(|p| {
                let text = read_text(p, 16384).ok()?;
                let mut excluded = Vec::new();
                let mut settings = String::new();
                for line in text.lines() {
                    if let Some(name) = line.strip_prefix("exclude=") {
                        if excluded.len() < 48 && valid_app(name) {
                            excluded.push(name.to_owned());
                        }
                    } else {
                        settings.push_str(line);
                        settings.push('\n');
                    }
                }
                let (cfg, pos) = Self::decode(&settings)?;
                Some((cfg, pos, excluded))
            })
            .unwrap_or_default()
    }
    pub fn save(self, pos: &Position, excluded: &[String]) -> io::Result<()> {
        if !self.valid() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let path = Self::path()?;
        let dir = path.parent().unwrap();
        fs::create_dir_all(dir)?;
        let tmp = dir.join(format!(".settings.{}.tmp", std::process::id()));
        let mut f = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&tmp)?;
        let result = (|| {
            f.write_all(self.encode(pos).as_bytes())?;
            for name in excluded.iter().take(48).filter(|a| valid_app(a)) {
                writeln!(f, "exclude={name}")?;
            }
            f.sync_all()?;
            fs::rename(&tmp, &path)?;
            fs::File::open(dir)?.sync_all()
        })();
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compact_settings() {
        for auto in [true, false] {
            let s = Settings {
                auto,
                ..Default::default()
            };
            let p = Position::default();
            let old = s
                .encode(&p)
                .lines()
                .filter(|l| {
                    !l.starts_with("compact=")
                        && !l.starts_with("fold_game=")
                        && !l.starts_with("game_all_outputs=")
                        && !l.starts_with("icon_size=")
                })
                .collect::<Vec<_>>()
                .join("\n");
            assert_eq!(Settings::decode(&old), Some((s, p)));
        }
        let p = Position {
            folded: Some([10, 20, 58, 68]),
            ..Default::default()
        };
        let s = Settings {
            compact: true,
            fold_game: true,
            game_all_outputs: true,
            icon_size: 48,
            ..Default::default()
        };
        let txt = s.encode(&p);
        assert_eq!(Settings::decode(&txt), Some((s, p)));
        assert!(Settings::decode(&txt.replace("icon_size=48", "icon_size=40")).is_none());
    }
    #[test]
    fn icon_sizes_roundtrip_and_scroll_independently() {
        let p = Position::default();
        let mut s = Settings { icon_size: 24, ..Settings::default() };
        for size in ICON_SIZES {
            assert_eq!(s.icon_size, size);
            s.icon_size = size;
            assert_eq!(Settings::decode(&s.encode(&p)), Some((s, p.clone())));
            s.icon_size = next_size(&ICON_SIZES, size, true);
            assert_eq!(s.size, 128);
        }
        assert_eq!(next_size(&ICON_SIZES, 24, false), 24);
        assert_eq!(next_size(&ICON_SIZES, 128, true), 128);
        assert_eq!(next_size(&ICON_SIZES, 96, false), 64);
    }
    #[test]
    fn memory_limits() {
        let s = Settings::default();
        assert_eq!(s.critical_seconds, 10);
        for w in [95, 96] {
            for bad in [
                Settings { ram_warn: w, ..s },
                Settings { swap_warn: w, ..s },
            ] {
                assert!(!bad.valid());
                assert!(Settings::decode(&bad.encode(&Position::default())).is_none());
            }
        }
        let old = Settings {
            critical_seconds: 15,
            ..s
        };
        assert_eq!(
            Settings::decode(&old.encode(&Position::default()))
                .unwrap()
                .0,
            old
        );
    }
    #[test]
    fn roundtrip_and_reject_corruption() {
        let p = Position {
            folded: None,
            output: "HDMI-A-1".into(),
            x: 300,
            y: 450,
        };
        let s = Settings {
            size: 192,
            fps: 24,
            notify: true,
            ..Default::default()
        };
        let txt = s.encode(&p);
        assert_eq!(Settings::decode(&txt), Some((s, p)));
        for bad in [
            txt.replace("192", "193"),
            txt.replace("warn=80", "warn=95"),
            txt.replace("fps=24", "fps=0"),
            txt[..16].to_owned(),
        ] {
            assert!(Settings::decode(&bad).is_none())
        }
    }
}

// MPRIS bus-name suffix, bounded so Settings stays a copyable value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Preference([u8; 232]);
impl Default for Preference {
    fn default() -> Self {
        Self([0; 232])
    }
}
impl Preference {
    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.0).unwrap().trim_end_matches('\0')
    }
}
impl std::fmt::Display for Preference {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}
impl std::str::FromStr for Preference {
    type Err = ();
    fn from_str(s: &str) -> Result<Self, ()> {
        let mut p = Self::default();
        if s.len() > p.0.len()
            || !s
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        {
            return Err(());
        }
        p.0[..s.len()].copy_from_slice(s.as_bytes());
        Ok(p)
    }
}

pub fn valid_app(s: &str) -> bool {
    !s.trim().is_empty() && s.chars().count() <= 67 && !s.chars().any(char::is_control)
}

fn startup_file() -> io::Result<PathBuf> {
    Ok(Settings::config_home()?.join("autostart/thanatos-familiar.desktop"))
}
const OWNER: &str = "X-Thanatos-Familiar=true";
pub fn autostart() -> bool {
    startup_file()
        .and_then(|p| read_text(p, 16384))
        .is_ok_and(|s| s.lines().any(|l| l == OWNER) && !s.lines().any(|l| l == "Hidden=true"))
}
pub fn set_autostart(enable: bool) -> io::Result<()> {
    let path = startup_file()?;
    match read_text(&path, 16384) {
        Ok(data) if !data.lines().any(|l| l == OWNER) => {
            return Err(io::ErrorKind::AlreadyExists.into())
        }
        Ok(_) if !enable => return fs::remove_file(path),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            if !enable {
                return Ok(());
            }
        }
        Err(e) => return Err(e),
        _ => {}
    }
    let exe = env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|home| home.is_absolute())
        .ok_or(io::ErrorKind::NotFound)?
        .join(".local/bin/thanatos-familiar");
    if !exe.is_file() {
        return Err(io::ErrorKind::NotFound.into());
    }
    let exe = exe
        .to_str()
        .filter(|v| !v.chars().any(char::is_control))
        .ok_or(io::ErrorKind::InvalidInput)?;
    // Exec has its own quoting rules in addition to desktop-entry string escaping.
    let mut cmd = String::new();
    for ch in exe.chars() {
        if matches!(ch, '"' | '$' | '`' | '\\') {
            cmd.push('\\');
        }
        if ch == '%' {
            cmd.push('%');
        }
        cmd.push(ch);
    }
    let escaped = cmd.replace('\\', "\\\\");
    let data=format!("[Desktop Entry]\nType=Application\nName=Thanatos Familiar\nExec=\"{escaped}\"\nTerminal=false\n{OWNER}\n");
    fs::create_dir_all(path.parent().unwrap())?;
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)?;
    use io::Write;
    let r = f
        .write_all(data.as_bytes())
        .and_then(|_| fs::rename(&tmp, &path));
    if r.is_err() {
        let _ = fs::remove_file(tmp);
    }
    r
}
