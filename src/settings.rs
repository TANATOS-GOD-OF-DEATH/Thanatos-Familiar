mod status;
pub use status::Status;
mod archive;
mod keyboard;
use crate::{
    behavior::{Pose, State},
    bubble::Font,
    config::*,
    phrases, sprite, App, Point, Q,
};
pub use keyboard::Keyboard;
use std::{
    fs::File,
    io::{self, Write},
    os::fd::{AsFd, FromRawFd},
};
use wayland_client::{protocol::*, Connection, Dispatch};
use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base};

const W: usize = 728;
const H: usize = 512;
const BG: u32 = 0xff171321;
const SIDE: u32 = 0xff100e18;
const TILE: u32 = 0xff292237;
const EDGE: u32 = 0xff372c49;
const ON: u32 = 0xff8345d3;
const LIGHT: u32 = 0xffc89aff;
const WHITE: u32 = 0xfffaf7ff;
const DIM: u32 = 0xffb8aecb;
const X: usize = 220;
const RIGHT: usize = 704;

#[derive(Clone, Copy)]
pub enum Action {
    Status,
    DiskEdit(usize),
    DiskSave,
    DiskCancel,
    Autostart(bool),
    Timer,
    Start(u64),
    Adjust(u64),
    Cancel,
    Open,
    Archive,
    Log(archive::Op),
    Music,
    Transport(usize),
    PlayerVolume(bool),
    Close,
    Page(usize),
    Set(Settings),
    Reset,
    Reload,
    TestRam,
    TestMail,
    Preview(crate::sound::Cue),
}
struct Hit {
    rect: [usize; 4],
    action: Action,
}
pub struct Window {
    pub surface: wl_surface::WlSurface,
    shell: xdg_wm_base::XdgWmBase,
    role: xdg_surface::XdgSurface,
    pub top: xdg_toplevel::XdgToplevel,
    buffer: Option<wl_buffer::WlBuffer>,
    pub archive: bool,
    pub view: archive::View,
    pub keyboard: Option<Keyboard>,
    pub status: Option<Box<Status>>,
    pub loaded: Option<usize>,
    pub startup_error: bool,
    pub timer: bool,
    pub custom: u64,
    pub remaining: u64,
    pub panel: bool,
    pub page: usize,
    ready: bool,
    pub dirty: bool,
    hits: Vec<Hit>,
    pub pointer: Option<Point>,
}
impl Drop for Window {
    fn drop(&mut self) {
        self.top.destroy();
        self.role.destroy();
        self.surface.destroy();
        if let Some(b) = self.buffer.take() {
            b.destroy();
        }
        self.shell.destroy();
    }
}
impl Window {
    pub fn new(
        compositor: &wl_compositor::WlCompositor,
        shell: xdg_wm_base::XdgWmBase,
        q: &Q,
        panel: bool,
        timer: bool,
    ) -> Self {
        let surface = compositor.create_surface(q, ());
        let role = shell.get_xdg_surface(&surface, q, ());
        let top = role.get_toplevel(q, ());
        top.set_title(
            if timer {
                "Таймер"
            } else if panel {
                "Музыка"
            } else {
                "Личное дело сотрудника №001"
            }
            .into(),
        );
        let (w, h) = dimensions(panel, timer);
        top.set_app_id("thanatos-familiar".into());
        top.set_min_size(w as i32, h as i32);
        top.set_max_size(w as i32, h as i32);
        surface.commit();
        Self {
            surface,
            shell,
            role,
            top,
            buffer: None,
            panel,
            status: None,
            loaded: None,
            startup_error: false,
            timer,
            custom: 60,
            remaining: 0,
            archive: false,
            view: Default::default(),
            keyboard: None,
            page: 0,
            ready: false,
            dirty: true,
            hits: Vec::new(),
            pointer: None,
        }
    }
    pub fn action(&self, (x, y): Point) -> Option<Action> {
        self.hits
            .iter()
            .find(|h| {
                let [l, t, w, h] = h.rect;
                (l..l + w).contains(&(x as usize)) && (t..t + h).contains(&(y as usize))
            })
            .map(|h| h.action)
    }
    pub fn render(
        &mut self,
        shm: &wl_shm::WlShm,
        q: &Q,
        c: &mut crate::game::Control,
    ) -> io::Result<()> {
        if !self.ready || !self.dirty {
            return Ok(());
        }
        let (w, h) = dimensions(self.panel, self.timer);
        let mut canvas = Canvas {
            width: w,
            p: vec![BG; w * h],
            font: Font::load(),
            hits: Vec::new(),
        };
        if let Some(status) = &self.status {
            canvas.status(status);
        } else if self.timer {
            canvas.timer(self.custom, self.remaining);
        } else if self.archive {
            canvas.archive(&mut self.view, c);
        } else if self.panel {
            canvas.panel(c);
        } else {
            canvas.layout(
                self.page,
                c.cfg,
                self.startup_error || c.save_failed,
                c.notify_failed,
                &c.music,
            );
            if self.page == 1 {
                if let Some(count) = self.loaded {
                    canvas.text(
                        X,
                        365,
                        &format!("Загружено файлов: {count}/4. Встроенных: {}", 4 - count),
                        DIM,
                        false,
                    );
                }
            }
            if matches!(self.page, 6 | 7) {
                canvas.preferences(self.page, &mut self.view, c);
            }
        }
        self.hits = canvas.hits;
        // Immutable until the compositor releases its copy. No backing file on disk.
        let fd = unsafe { libc::memfd_create(c"thanatos-settings".as_ptr(), libc::MFD_CLOEXEC) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        let mut file = unsafe { File::from_raw_fd(fd) };
        let bytes =
            unsafe { std::slice::from_raw_parts(canvas.p.as_ptr().cast::<u8>(), w * h * 4) };
        file.write_all(bytes)?;
        let pool = shm.create_pool(file.as_fd(), bytes.len() as i32, q, ());
        let buffer = pool.create_buffer(
            0,
            w as i32,
            h as i32,
            w as i32 * 4,
            wl_shm::Format::Argb8888,
            q,
            (),
        );
        pool.destroy();
        self.surface.attach(Some(&buffer), 0, 0);
        self.surface.damage_buffer(0, 0, w as i32, h as i32);
        self.surface.commit();
        if let Some(old) = self.buffer.replace(buffer) {
            old.destroy();
        }
        if self.archive && self.keyboard.as_ref().is_some_and(Keyboard::focused) {
            c.inbox.history.stage(&self.view.visible);
        }
        self.dirty = false;
        Ok(())
    }
}
impl Dispatch<xdg_wm_base::XdgWmBase, ()> for App {
    fn event(
        _: &mut Self,
        s: &xdg_wm_base::XdgWmBase,
        e: xdg_wm_base::Event,
        _: &(),
        _: &Connection,
        _: &Q,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = e {
            s.pong(serial);
        }
    }
}
impl Dispatch<xdg_surface::XdgSurface, ()> for App {
    fn event(
        a: &mut Self,
        s: &xdg_surface::XdgSurface,
        e: xdg_surface::Event,
        _: &(),
        _: &Connection,
        _: &Q,
    ) {
        if let xdg_surface::Event::Configure { serial } = e {
            if let Some(w) = a.window.as_mut().filter(|w| w.role == *s) {
                s.ack_configure(serial);
                w.dirty |= !w.ready;
                w.ready = true;
            }
        }
    }
}
impl Dispatch<xdg_toplevel::XdgToplevel, ()> for App {
    fn event(
        a: &mut Self,
        t: &xdg_toplevel::XdgToplevel,
        e: xdg_toplevel::Event,
        _: &(),
        _: &Connection,
        _: &Q,
    ) {
        if matches!(e, xdg_toplevel::Event::Close) && a.window.as_ref().is_some_and(|w| w.top == *t)
        {
            a.action = Some(Action::Close);
        }
    }
}

fn dimensions(panel: bool, timer: bool) -> (usize, usize) {
    if panel {
        (440, 296)
    } else if timer {
        (440, 248)
    } else {
        (W, H)
    }
}
struct Canvas {
    width: usize,
    p: Vec<u32>,
    font: Font,
    hits: Vec<Hit>,
}
impl Canvas {
    fn short(&self, text: &str, width: usize, bold: bool) -> String {
        self.font
            .limited(text, width, bold, 1)
            .into_iter()
            .next()
            .unwrap_or_default()
    }
    fn panel(&mut self, c: &crate::game::Control) {
        let music = &c.music;
        self.rect(0, 0, 440, 54, SIDE);
        self.icon(20, 19, &[31, 17, 31, 17, 17, 115, 119, 102], LIGHT);
        self.text(48, 16, "Музыка", WHITE, true);
        self.icon(405, 19, &[129, 66, 36, 24, 24, 36, 66, 129], DIM);
        self.hit([390, 4, 46, 46], Action::Close);
        let Some(p) = music.selected(c.cfg.player) else {
            let msg = if !c.cfg.music {
                "Интеграция MPRIS выключена"
            } else if !music.available() {
                "D-Bus недоступен"
            } else {
                "Нет открытых плееров MPRIS"
            };
            self.center(0, 96, 440, msg, WHITE);
            self.button(108, 156, 224, "Настройки музыки", true, Action::Open);
            return;
        };
        let multi = music.players.len() > 1;
        let name = if p.name == "spotify" {
            "Spotify"
        } else {
            &p.name
        };
        let label = self.short(name, 182, true);
        self.tile(162, 10, 218, 34, TILE);
        self.center(
            162,
            16,
            218,
            &format!("{label}{}", if multi { "  >" } else { "" }),
            LIGHT,
        );
        if multi {
            self.hit(
                [162, 10, 218, 34],
                Action::Set(Settings {
                    player: music.cycle(c.cfg.player, false),
                    ..c.cfg
                }),
            );
        }
        // Tiny record sleeve drawn locally, independent of album art.
        self.tile(18, 70, 86, 86, 0xff382254);
        for y in -35i32..=35 {
            for x in -35i32..=35 {
                let r = x * x + y * y;
                let color = match r {
                    0..=6 => SIDE,
                    7..=120 => LIGHT,
                    121..=160 => ON,
                    161..=1230 if (r as f32).sqrt() as i32 % 5 == 0 => 0xff362849,
                    161..=1230 => SIDE,
                    _ => continue,
                };
                self.rect((61 + x) as usize, (113 + y) as usize, 1, 1, color);
            }
        }
        self.icon(20, 72, &[31, 17, 31, 17, 17, 115, 119, 102], LIGHT);
        let title = if p.title.is_empty() {
            "Без названия"
        } else {
            &p.title
        };
        self.text(122, 69, &self.short(title, 295, true), WHITE, true);
        self.text(122, 101, &self.short(&p.artist, 295, false), LIGHT, false);
        let status = match p.status.as_str() {
            "Playing" => "Играет",
            "Paused" => "Пауза",
            "Stopped" => "Остановлено",
            _ => "...",
        };
        let mut detail = status.to_owned();
        if p.seconds > 0 {
            detail += &format!("  /  {}:{:02}", p.seconds / 60, p.seconds % 60);
        }
        if !p.album.is_empty() {
            detail += &format!("  /  {}", p.album);
        }
        self.text(122, 132, &self.short(&detail, 298, false), DIM, false);
        self.rect(18, 170, 404, 1, EDGE);
        let volume = p.volume();
        self.text(
            18,
            252,
            "Громкость плеера",
            if volume.is_some() { WHITE } else { DIM },
            false,
        );
        if let Some(v) = volume {
            self.center(270, 252, 102, &format!("{:.0}%", v * 100.), LIGHT);
        } else {
            self.center(270, 252, 102, "Недоступно", DIM);
        }
        for (x, label, up) in [(220, "-", false), (378, "+", true)] {
            if volume.is_some_and(|v| if up { v < 1. } else { v > 0. }) {
                self.button(x, 246, 44, label, false, Action::PlayerVolume(up));
            } else {
                self.tile(x, 246, 44, 34, TILE);
                self.center(x, 252, 44, label, 0xff706681);
            }
        }
        for (i, enabled) in p.actions().into_iter().enumerate() {
            let x = 18 + i * 138;
            self.tile(x, 187, 128, 44, if enabled && i == 1 { ON } else { TILE });
            let color = if enabled { WHITE } else { 0xff706681 };
            let icon = match i {
                0 => [65, 67, 71, 79, 79, 71, 67, 65],
                2 => [130, 194, 226, 242, 242, 226, 194, 130],
                _ if p.playing() => [102; 8],
                _ => [64, 96, 112, 120, 120, 112, 96, 64],
            };
            self.icon(x + 12, 201, &icon, color);
            self.center(
                x + 24,
                198,
                100,
                [
                    "Назад",
                    if p.playing() {
                        "Пауза"
                    } else {
                        "Играть"
                    },
                    "Далее",
                ][i],
                color,
            );
            if enabled {
                self.hit([x, 187, 128, 44], Action::Transport(i));
            }
        }
    }

    fn rect(&mut self, x: usize, y: usize, w: usize, h: usize, c: u32) {
        for row in y..y + h {
            self.p[row * self.width + x..row * self.width + x + w].fill(c);
        }
    }
    fn tile(&mut self, x: usize, y: usize, w: usize, h: usize, c: u32) {
        self.rect(x + 3, y, w - 6, h, c);
        self.rect(x, y + 3, w, h - 6, c);
        self.rect(x + 1, y + 1, w - 2, h - 2, c);
    }
    fn text(&mut self, x: usize, y: usize, s: &str, c: u32, bold: bool) {
        self.font
            .draw_at(&mut self.p, self.width, s, (x as i32, y), c, bold);
    }
    fn center(&mut self, x: usize, y: usize, w: usize, s: &str, c: u32) {
        let len: usize = s
            .chars()
            .map(|c| self.font.glyph(c, true)[0] as usize)
            .sum();
        self.text(x + w.saturating_sub(len) / 2, y, s, c, true);
    }
    fn hit(&mut self, rect: [usize; 4], action: Action) {
        self.hits.push(Hit { rect, action });
    }
    fn button(&mut self, x: usize, y: usize, w: usize, label: &str, active: bool, action: Action) {
        self.tile(x, y, w, 34, if active { ON } else { TILE });
        self.center(x, y + 6, w, label, if active { WHITE } else { 0xffe4daef });
        self.hit([x, y, w, 34], action);
    }
    fn choices(
        &mut self,
        x: usize,
        y: usize,
        labels: &[&str],
        s: Settings,
        set: impl Fn(&mut Settings, usize),
    ) {
        let step = (RIGHT - x + 4) / labels.len();
        for (i, label) in labels.iter().enumerate() {
            let mut next = s;
            set(&mut next, i);
            self.button(
                x + i * step,
                y,
                step - 4,
                label,
                next == s,
                Action::Set(next),
            );
        }
    }
    fn toggle(&mut self, x: usize, y: usize, w: usize, label: &str, value: bool, next: Settings) {
        self.text(x, y + 7, label, WHITE, false);
        self.switch(x + w - 42, y + 6, value);
        self.hit([x, y, w, 36], Action::Set(next));
    }
    fn switch(&mut self, x: usize, y: usize, value: bool) {
        self.tile(x, y, 42, 23, if value { ON } else { 0xff494157 });
        self.tile(
            x + if value { 22 } else { 3 },
            y + 3,
            17,
            17,
            if value { WHITE } else { DIM },
        );
    }
    fn counter(
        &mut self,
        x: usize,
        y: usize,
        value: u64,
        unit: &str,
        s: Settings,
        set: impl Fn(&mut Settings, u64),
    ) {
        self.tile(x, y, 145, 34, TILE);
        self.center(x + 32, y + 6, 81, &format!("{value}{unit}"), WHITE);
        for (dx, label, v) in [(0, "-", value.saturating_sub(1)), (111, "+", value + 1)] {
            let mut n = s;
            set(&mut n, v);
            self.center(
                x + dx,
                y + 6,
                34,
                label,
                if n.valid() { LIGHT } else { 0xff635871 },
            );
            if n.valid() {
                self.hit([x + dx, y, 34, 34], Action::Set(n));
            }
        }
    }
    fn icon(&mut self, x: usize, y: usize, rows: &[u8; 8], c: u32) {
        for (j, bits) in rows.iter().enumerate() {
            for i in 0..8 {
                if bits & (128 >> i) != 0 {
                    self.rect(x + i * 2, y + j * 2, 2, 2, c);
                }
            }
        }
    }
    fn layout(
        &mut self,
        page: usize,
        s: Settings,
        error: bool,
        failed: bool,
        music: &crate::music::Music,
    ) {
        self.rect(0, 0, W, 62, SIDE);
        self.rect(0, 62, 196, 394, SIDE);
        self.rect(196, 62, 1, 394, EDGE);
        self.rect(0, 61, W, 1, EDGE);
        self.rect(0, 456, W, 56, SIDE);
        self.rect(0, 456, W, 1, EDGE);
        self.tile(18, 14, 36, 34, 0xff40265f);
        self.icon(28, 23, &[60, 126, 255, 153, 153, 255, 90, 90], LIGHT);
        self.text(68, 19, "Личное дело сотрудника №001", WHITE, true);
        self.tile(557, 15, 102, 31, TILE);
        self.center(557, 20, 102, concat!("v", env!("CARGO_PKG_VERSION")), LIGHT);
        self.icon(685, 23, &[129, 66, 36, 24, 24, 36, 66, 129], DIM);
        self.hit([672, 9, 44, 44], Action::Close);
        let tabs = [
            ("Внешность", [129, 195, 255, 126, 90, 126, 60, 24]),
            ("Характер", [0, 102, 255, 255, 126, 60, 24, 0]),
            ("Мониторинг", [0, 126, 66, 90, 90, 66, 126, 90]),
            ("Уведомления", [24, 60, 66, 66, 66, 255, 0, 24]),
            ("Игровой режим", [0, 126, 129, 165, 243, 169, 102, 0]),
            ("Музыка", [31, 17, 31, 17, 17, 115, 119, 102]),
        ];
        for (i, (name, icon)) in tabs.iter().enumerate() {
            let y = 70 + i * 39;
            let active = i
                == match page {
                    6 | 7 | 9 => 3,
                    8 | 10 => 0,
                    _ => page,
                };
            if active {
                self.tile(10, y, 176, 37, 0xff382254);
                self.rect(10, y + 9, 3, 21, LIGHT);
            }
            self.icon(22, y + 11, icon, if active { LIGHT } else { DIM });
            self.text(46, y + 9, name, if active { WHITE } else { DIM }, true);
            self.hit([10, y, 176, 37], Action::Page(i));
        }
        self.rect(22, 308, 152, 1, EDGE);
        let pose = Pose {
            state: State::Idle,
            frame: 0,
            gesture: None,
            irritation: 0,
            glance: 0,
            flutter: s.kick,
            blink: false,
            settle: 0,
            drape: 0,
            lift: 0,
        };
        for (i, p) in sprite::draw(pose, s.sparks, 0.).into_iter().enumerate() {
            if p != 0 {
                self.rect(50 + 3 * (i % 32), 313 + 3 * (i / 32), 3, 3, p);
            }
        }
        let enabled = autostart();
        self.text(19, 422, "Автозапуск", WHITE, false);
        self.switch(134, 422, enabled);
        self.hit([10, 415, 176, 36], Action::Autostart(!enabled));
        self.button(14, 467, 168, "По умолчанию", false, Action::Reset);
        let status = if error {
            "Ошибка сохранения"
        } else if failed {
            "D-Bus недоступен"
        } else {
            "Изменения сохраняются автоматически"
        };
        self.text(
            212,
            474,
            status,
            if error || failed { 0xffff958d } else { DIM },
            false,
        );
        self.button(602, 467, 102, "Готово", true, Action::Close);
        let label = match page {
            0 => "ВНЕШНОСТЬ",
            1 => "ХАРАКТЕР",
            2 => "МОНИТОРИНГ ПАМЯТИ",
            3 => "УВЕДОМЛЕНИЯ",
            5 => "МУЗЫКА",
            6 => "ИСТОРИЯ УВЕДОМЛЕНИЙ",
            7 => "ИСКЛЮЧЕНИЯ",
            9 => "ЗВУКИ",
            8 => "ПРОГУЛКИ",
            10 => "СОН И БОДРСТВОВАНИЕ",
            _ => "ИГРОВОЙ РЕЖИМ",
        };
        self.text(X, 82, label, LIGHT, true);
        match page {
            6 | 7 => {}
            9 => {
                use crate::sound::Cue;
                let rows = [
                    (
                        "Обычные уведомления",
                        Cue::Mail,
                        s.mail_sound,
                        Settings {
                            mail_sound: !s.mail_sound,
                            ..s
                        },
                    ),
                    (
                        "Критическая память",
                        Cue::Memory,
                        s.memory_sound,
                        Settings {
                            memory_sound: !s.memory_sound,
                            ..s
                        },
                    ),
                    (
                        "Завершение таймера",
                        Cue::Timer,
                        s.timer_sound,
                        Settings {
                            timer_sound: !s.timer_sound,
                            ..s
                        },
                    ),
                ];
                for (i, (label, cue, on, next)) in rows.into_iter().enumerate() {
                    let y = 122 + i * 51;
                    self.toggle(X, y, 306, label, on, next);
                    self.button(544, y, 160, "Прослушать", false, Action::Preview(cue));
                }
                self.rect(X, 280, 484, 1, EDGE);
                self.text(X, 306, "Громкость стажёра", WHITE, false);
                self.counter(559, 299, s.volume, "%", s, |s, v| {
                    s.volume = if v > s.volume {
                        (s.volume + 5).min(100)
                    } else {
                        s.volume.saturating_sub(5)
                    }
                });
                self.text(X, 354, "В режиме тишины сигналы отключены.", DIM, false);
                self.button(X, 395, 156, "Назад", false, Action::Page(3));
            }
            10 => {
                self.toggle(
                    X,
                    119,
                    484,
                    "Самостоятельное пробуждение",
                    s.cycle,
                    Settings {
                        cycle: !s.cycle,
                        ..s
                    },
                );
                self.text(X, 170, "Длительность, мин", DIM, false);
                self.center(396, 170, 145, "От", LIGHT);
                self.center(559, 170, 145, "До", LIGHT);
                self.text(X, 217, "Сон", WHITE, false);
                self.counter(396, 210, s.nap_min, "", s, |s, v| s.nap_min = v);
                self.counter(559, 210, s.nap_max, "", s, |s, v| s.nap_max = v);
                self.text(X, 267, "Бодрствование", WHITE, false);
                self.counter(396, 260, s.awake_min, "", s, |s, v| s.awake_min = v);
                self.counter(559, 260, s.awake_max, "", s, |s, v| s.awake_max = v);
                self.text(
                    X,
                    318,
                    "Первый сон зависит от времени бездействия.",
                    DIM,
                    false,
                );
                self.text(
                    X,
                    349,
                    if s.sleep == 0 {
                        "Засыпание отключено."
                    } else if !s.cycle {
                        "Сон до ручного пробуждения или события."
                    } else {
                        "Пределы каждого диапазона от 1 до 180 минут."
                    },
                    DIM,
                    false,
                );
                self.button(X, 398, 156, "Назад", false, Action::Page(0));
            }
            8 => {
                self.toggle(
                    X,
                    120,
                    484,
                    "Самостоятельное перемещение",
                    s.wander,
                    Settings {
                        wander: !s.wander,
                        ..s
                    },
                );
                self.text(X, 176, "Радиус прогулки, px", WHITE, false);
                self.choices(
                    X,
                    206,
                    &["100", "250", "500", "Весь монитор"],
                    s,
                    |s, i| s.radius = RADII[i],
                );
                self.toggle(
                    X,
                    259,
                    484,
                    "Возвращаться домой",
                    s.return_home,
                    Settings {
                        return_home: !s.return_home,
                        ..s
                    },
                );
                self.toggle(
                    X,
                    304,
                    484,
                    "Прилипать к краям при переносе (20 px)",
                    s.snap,
                    Settings { snap: !s.snap, ..s },
                );
                self.choices(
                    X,
                    350,
                    &["Горизонталь", "До +/-30 px", "Свободно"],
                    s,
                    |s, i| s.flight = i as u8,
                );
                self.button(X, 398, 156, "Назад", false, Action::Page(0));
            }

            0 => {
                self.button(456, 74, 86, "Сон >", false, Action::Page(10));
                self.button(550, 74, 154, "Прогулки  >", false, Action::Page(8));
                self.text(X, 129, "Размер, px", WHITE, false);
                self.choices(350, 122, &["64", "96", "128", "192", "256"], s, |s, i| {
                    s.size = SIZES[i]
                });
                self.text(X, 177, "Частота, FPS", WHITE, false);
                self.choices(350, 170, &["6", "12", "24"], s, |s, i| s.fps = RATES[i]);
                self.text(X, 222, "Засыпать через", WHITE, false);
                self.toggle(
                    410,
                    215,
                    294,
                    "Размер колёсиком мыши",
                    s.wheel,
                    Settings {
                        wheel: !s.wheel,
                        ..s
                    },
                );
                self.choices(
                    X,
                    253,
                    &["30 с", "1 мин", "2 мин", "5 мин", "10 мин", "Никогда"],
                    s,
                    |s, i| s.sleep = SLEEPS[i],
                );
                self.text(X, 301, "Иконка, px", WHITE, false);
                self.choices(350, 294, &["24", "32", "48"], s, |s, i| {
                    s.icon_size = [24, 32, 48][i]
                });
                self.toggle(
                    X,
                    329,
                    228,
                    "Моргание",
                    s.blink,
                    Settings {
                        blink: !s.blink,
                        ..s
                    },
                );
                self.toggle(
                    476,
                    329,
                    228,
                    "Взгляд в сторону",
                    s.glance,
                    Settings {
                        glance: !s.glance,
                        ..s
                    },
                );
                self.toggle(
                    X,
                    368,
                    228,
                    "Колыхание плаща",
                    s.kick,
                    Settings { kick: !s.kick, ..s },
                );
                self.toggle(
                    476,
                    368,
                    228,
                    "Искры",
                    s.sparks,
                    Settings {
                        sparks: !s.sparks,
                        ..s
                    },
                );
                self.toggle(
                    X,
                    407,
                    228,
                    "Поглаживания",
                    s.petting,
                    Settings {
                        petting: !s.petting,
                        ..s
                    },
                );
                self.toggle(
                    476,
                    407,
                    228,
                    "Жесты и реплики",
                    s.gestures,
                    Settings {
                        gestures: !s.gestures,
                        ..s
                    },
                );
            }
            1 => {
                self.text(X, 122, "Как стажёр обращается к вам", WHITE, false);
                for (i, tone) in phrases::TONES.iter().enumerate() {
                    self.button(
                        X + i % 2 * 244,
                        159 + i / 2 * 44,
                        240,
                        tone,
                        s.tone == i,
                        Action::Set(Settings { tone: i, ..s }),
                    );
                }
                self.button(455, 74, 249, "Перезагрузить реплики", false, Action::Reload);
                self.tile(X, 266, 484, 96, TILE);
                self.rect(X, 280, 3, 68, LIGHT);
                self.text(X + 16, 280, "Пример реплики", LIGHT, true);
                for (i, line) in self
                    .font
                    .limited(&phrases::example(s.tone), 450, false, 2)
                    .iter()
                    .enumerate()
                {
                    self.text(X + 16, 309 + i * 22, line, WHITE, false);
                }
                self.toggle(
                    X,
                    396,
                    484,
                    "Случайные реплики каждые 15-30 минут",
                    s.chatter,
                    Settings {
                        chatter: !s.chatter,
                        ..s
                    },
                );
            }
            2 => {
                self.text(385, 121, "Предупреждение", DIM, true);
                self.text(564, 121, "Критический", DIM, true);
                for (i, (on, w, c)) in s.thresholds().into_iter().enumerate() {
                    let y = 159 + i * 52;
                    self.toggle(
                        X,
                        y,
                        130,
                        if i == 0 { "RAM" } else { "Swap" },
                        on,
                        if i == 0 {
                            Settings { ram: !on, ..s }
                        } else {
                            Settings { swap: !on, ..s }
                        },
                    );
                    self.counter(380, y, w, "%", s, |s, n| {
                        if i == 0 {
                            s.ram_warn = n
                        } else {
                            s.swap_warn = n
                        }
                    });
                    self.counter(559, y, c, "%", s, |s, n| {
                        if i == 0 {
                            s.ram_critical = n
                        } else {
                            s.swap_critical = n
                        }
                    });
                }
                self.text(
                    X,
                    260,
                    "Критический порог выше обычного минимум на 1 п. п.",
                    DIM,
                    false,
                );
                self.rect(X, 301, 484, 1, EDGE);
                self.text(X, 327, "Проверять каждые", WHITE, false);
                self.choices(405, 320, &["2 с", "5 с", "10 с", "30 с"], s, |s, i| {
                    s.interval = INTERVALS[i]
                });
                self.button(
                    X,
                    388,
                    265,
                    "Тестовое предупреждение",
                    true,
                    Action::TestRam,
                );
            }
            3 => {
                self.toggle(
                    X,
                    113,
                    484,
                    "Системные уведомления",
                    s.notify,
                    Settings {
                        notify: !s.notify,
                        ..s
                    },
                );
                self.toggle(
                    X,
                    154,
                    484,
                    "Копить в игровом режиме",
                    s.collect,
                    Settings {
                        collect: !s.collect,
                        ..s
                    },
                );
                self.toggle(
                    X,
                    195,
                    484,
                    "Будить при критическом уведомлении",
                    s.wake,
                    Settings { wake: !s.wake, ..s },
                );
                self.rect(X, 247, 484, 1, EDGE);
                self.text(X, 266, "Обычное облачко", WHITE, false);
                self.counter(559, 259, s.seconds, " с", s, |s, v| s.seconds = v);
                self.text(X, 309, "Критическое облачко", WHITE, false);
                self.counter(559, 302, s.critical_seconds, " с", s, |s, v| {
                    s.critical_seconds = v
                });
                self.text(
                    X,
                    351,
                    "Проверка режима тишины в COSMIC ограничена.",
                    DIM,
                    false,
                );
                self.button(X, 392, 144, "Тест", true, Action::TestMail);
                self.button(376, 392, 146, "Звуки  >", false, Action::Page(9));
                self.button(534, 392, 170, "История  >", false, Action::Page(6));
            }
            5 => {
                self.toggle(
                    X,
                    108,
                    484,
                    "Интеграция MPRIS",
                    s.music,
                    Settings {
                        music: !s.music,
                        ..s
                    },
                );
                self.text(X, 154, "Приоритет", WHITE, false);
                let name = if s.player.as_str().is_empty() {
                    "Авто (Spotify)"
                } else {
                    s.player.as_str()
                };
                let label = self.short(name, 250, true);
                self.button(
                    400,
                    147,
                    304,
                    &format!("{label}  >"),
                    false,
                    Action::Set(Settings {
                        player: music.cycle(s.player, true),
                        ..s
                    }),
                );
                self.toggle(
                    X,
                    187,
                    232,
                    "Танцы",
                    s.dance,
                    Settings {
                        dance: !s.dance,
                        ..s
                    },
                );
                self.toggle(
                    476,
                    187,
                    228,
                    "Реплики",
                    s.remarks,
                    Settings {
                        remarks: !s.remarks,
                        ..s
                    },
                );
                self.text(X, 235, "Частота реакций", WHITE, false);
                self.choices(
                    405,
                    228,
                    &["Редко", "Иногда", "Чаще"],
                    s,
                    |s, i| s.frequency = i,
                );
                self.rect(X, 274, 484, 1, EDGE);
                self.toggle(
                    X,
                    282,
                    484,
                    "Синхронизация с ритмом",
                    s.rhythm,
                    Settings {
                        rhythm: !s.rhythm,
                        ..s
                    },
                );
                self.text(
                    X,
                    325,
                    if s.music && !music.available() {
                        "D-Bus недоступен"
                    } else {
                        "Только звук выбранного плеера"
                    },
                    DIM,
                    false,
                );
                self.text(X, 362, "Чувствительность", WHITE, false);
                self.text(X, 406, "Интенсивность", WHITE, false);
                let levels = ["Низкая", "Средняя", "Высокая"];
                self.choices(405, 355, &levels, s, |s, i| s.sensitivity = i);
                self.choices(405, 399, &levels, s, |s, i| s.intensity = i);
            }
            _ => {
                self.text(
                    X,
                    118,
                    "При активном полноэкранном приложении",
                    WHITE,
                    false,
                );
                self.choices(
                    X,
                    152,
                    &["Оставить", "Свернуть", "Скрыть"],
                    s,
                    |s, i| {
                        s.auto = i == 2;
                        s.fold_game = i == 1;
                    },
                );
                self.text(X, 199, "Область автоскрытия", WHITE, false);
                self.choices(
                    X,
                    227,
                    &["Монитор Олега", "Все мониторы"],
                    s,
                    |s, i| s.game_all_outputs = i == 1,
                );
                self.tile(X, 276, 484, 115, TILE);
                for (i, line) in [
                    "Свернуть - оставить иконку и уведомления.",
                    "Скрыть - остановить отрисовку, мониторинг",
                    "памяти и анализ ритма. После выхода",
                    "Олег вернётся в прежнее состояние.",
                ]
                .iter()
                .enumerate()
                {
                    self.text(X + 16, 282 + i * 25, line, WHITE, false);
                }
                self.text(X, 397, "Ручное скрытие имеет приоритет.", LIGHT, true);
                self.text(
                    X,
                    427,
                    "Возврат через thanatos-familiar --game-off",
                    DIM,
                    false,
                );
            }
        }
    }
}

impl Canvas {
    fn timer(&mut self, custom: u64, remaining: u64) {
        self.rect(0, 0, 440, 52, SIDE);
        self.icon(20, 18, &[126, 66, 36, 24, 24, 36, 90, 126], LIGHT);
        self.text(48, 15, "Таймер", WHITE, true);
        self.button(384, 9, 40, "Х", false, Action::Close);
        if remaining > 0 {
            self.center(0, 76, 440, "Осталось", LIGHT);
            self.center(
                0,
                111,
                440,
                &format!(
                    "{:02} : {:02} : {:02}",
                    remaining / 3600,
                    remaining / 60 % 60,
                    remaining % 60
                ),
                WHITE,
            );
            self.button(88, 177, 264, "Отменить таймер", true, Action::Cancel);
            return;
        }
        self.text(16, 58, "Быстрый старт, мин", LIGHT, true);
        for (i, m) in [1, 5, 10, 15, 25, 30, 45, 60].into_iter().enumerate() {
            self.button(
                16 + i * 52,
                85,
                44,
                &m.to_string(),
                false,
                Action::Start(m * 60),
            );
        }
        for (i, (unit, limit, label)) in
            [(3600, 100, "Часы"), (60, 60, "Минуты"), (1, 60, "Секунды")]
                .into_iter()
                .enumerate()
        {
            let x = 16 + i * 138;
            let value = custom / unit % limit;
            let adjust =
                |step| Action::Adjust(custom - value * unit + (value + step) % limit * unit);
            self.center(x, 132, 130, label, DIM);
            self.button(x, 155, 38, "-", false, adjust(limit - 1));
            self.center(x + 38, 161, 54, &format!("{value:02}"), WHITE);
            self.button(x + 92, 155, 38, "+", false, adjust(1));
        }
        if custom != 0 {
            self.button(16, 202, 408, "Запустить", true, Action::Start(custom));
        } else {
            self.center(0, 208, 440, "Укажите время", DIM);
        }
    }
}
