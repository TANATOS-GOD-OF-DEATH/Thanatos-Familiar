use crate::config::{Position, Settings};
use std::{
    collections::{HashMap, HashSet},
    env, io,
    os::{
        fd::{AsFd, AsRawFd},
        unix::{
            fs::{FileTypeExt, MetadataExt, OpenOptionsExt},
            net::{UnixDatagram, UnixStream},
        },
    },
    path::PathBuf,
};
use wayland_client::{
    globals::{registry_queue_init, GlobalListContents},
    protocol::{wl_output, wl_registry},
    Connection, Dispatch, EventQueue, QueueHandle,
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

mod cosmic {
    use wayland_client;
    use wayland_client::protocol::*;
    pub mod __interfaces {
        use wayland_client::protocol::__interfaces::*;
        wayland_scanner::generate_interfaces!("protocols/cosmic-toplevel.xml");
    }
    use self::__interfaces::*;
    wayland_scanner::generate_client_code!("protocols/cosmic-toplevel.xml");
}
use cosmic::{zcosmic_toplevel_handle_v1 as handle, zcosmic_toplevel_info_v1 as info};
#[derive(Default)]
struct Windows {
    active: HashSet<handle::ZcosmicToplevelHandleV1>,
    bypass: HashSet<handle::ZcosmicToplevelHandleV1>,
    outputs: HashMap<u32, wl_output::WlOutput>,
    names: HashMap<wl_output::WlOutput, String>,
    locations: HashMap<handle::ZcosmicToplevelHandleV1, HashSet<wl_output::WlOutput>>,
}
impl Windows {
    fn bind_output(
        &mut self,
        registry: &wl_registry::WlRegistry,
        name: u32,
        version: u32,
        q: &QueueHandle<Self>,
    ) {
        if version >= 4 && !self.outputs.contains_key(&name) {
            self.outputs.insert(name, registry.bind(name, 4, q, ()));
        }
    }
    fn fullscreen(&self, output: &str, all: bool) -> bool {
        fullscreen_on(
            &self.active,
            &self.bypass,
            &self.locations,
            &self.names,
            output,
            all,
        )
    }
}
fn fullscreen_on<H: Eq + std::hash::Hash, O: Eq + std::hash::Hash>(
    active: &HashSet<H>,
    bypass: &HashSet<H>,
    locations: &HashMap<H, HashSet<O>>,
    names: &HashMap<O, String>,
    output: &str,
    all: bool,
) -> bool {
    active.difference(bypass).any(|h| {
        all || (!output.is_empty()
            && locations.get(h).is_some_and(|outputs| {
                outputs
                    .iter()
                    .any(|o| names.get(o).is_some_and(|n| n == output))
            }))
    })
}

#[test]
fn fullscreen_scope_follows_focus_monitor_and_close() {
    let mut active = HashSet::from([1]);
    let mut bypass = HashSet::new();
    let mut locations = HashMap::from([(1, HashSet::from([10])), (2, HashSet::from([20]))]);
    let names = HashMap::from([(10, "HDMI-A-1".into()), (20, "DP-1".into())]);
    let matches = |active: &_, bypass: &_, locations: &_, output, all| {
        fullscreen_on(active, bypass, locations, &names, output, all)
    };
    assert!(matches(&active, &bypass, &locations, "HDMI-A-1", false));
    assert!(!matches(&active, &bypass, &locations, "DP-1", false));
    assert!(matches(&active, &bypass, &locations, "DP-1", true));
    assert!(!matches(&active, &bypass, &locations, "", false));
    active.remove(&1);
    active.insert(2);
    assert!(!matches(&active, &bypass, &locations, "HDMI-A-1", false));
    assert!(matches(&active, &bypass, &locations, "DP-1", false));
    bypass.insert(2);
    assert!(!matches(&active, &bypass, &locations, "DP-1", false));
    bypass.remove(&2);
    locations.get_mut(&2).unwrap().remove(&20);
    assert!(!matches(&active, &bypass, &locations, "DP-1", false));
    locations.get_mut(&2).unwrap().insert(10);
    assert!(matches(&active, &bypass, &locations, "HDMI-A-1", false));
    active.remove(&2);
    assert!(!matches(&active, &bypass, &locations, "HDMI-A-1", true));
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Windows {
    fn event(
        w: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        q: &QueueHandle<Self>,
    ) {
        match event {
            wl_registry::Event::Global {
                name,
                interface,
                version,
            } if interface == "wl_output" => w.bind_output(registry, name, version, q),
            wl_registry::Event::GlobalRemove { name } => {
                if let Some(o) = w.outputs.remove(&name) {
                    w.names.remove(&o);
                    for outputs in w.locations.values_mut() {
                        outputs.remove(&o);
                    }
                    o.release();
                }
            }
            _ => {}
        }
    }
}
impl Dispatch<wl_output::WlOutput, ()> for Windows {
    fn event(
        w: &mut Self,
        output: &wl_output::WlOutput,
        event: wl_output::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_output::Event::Name { name } = event {
            if w.outputs.values().any(|o| o == output) {
                w.names.insert(output.clone(), name);
            }
        }
    }
}
impl Dispatch<info::ZcosmicToplevelInfoV1, ()> for Windows {
    fn event(
        _: &mut Self,
        _: &info::ZcosmicToplevelInfoV1,
        _: info::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
    wayland_client::event_created_child!(Windows, info::ZcosmicToplevelInfoV1, [
        info::EVT_TOPLEVEL_OPCODE => (handle::ZcosmicToplevelHandleV1, ())
    ]);
}
impl Dispatch<handle::ZcosmicToplevelHandleV1, ()> for Windows {
    fn event(
        w: &mut Self,
        h: &handle::ZcosmicToplevelHandleV1,
        event: handle::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            handle::Event::State { state } => {
                let has = |flag: handle::State| {
                    state
                        .chunks_exact(4)
                        .any(|b| b == (flag as u32).to_ne_bytes())
                };
                if has(handle::State::Activated)
                    && has(handle::State::Fullscreen)
                    && !has(handle::State::Minimized)
                {
                    w.active.insert(h.clone());
                } else {
                    w.active.remove(h);
                    w.bypass.remove(h);
                }
            }
            handle::Event::OutputEnter { output } => {
                w.locations.entry(h.clone()).or_default().insert(output);
            }
            handle::Event::OutputLeave { output } => {
                if let Some(outputs) = w.locations.get_mut(h) {
                    outputs.remove(&output);
                }
            }
            handle::Event::Closed => {
                w.locations.remove(h);
                w.active.remove(h);
                w.bypass.remove(h);
                h.destroy();
            }
            _ => {}
        }
    }
}

// The watcher has no layer surfaces. The entire UI connection can be
// dropped on hide, including buffers still held by the compositor.
struct Watch {
    conn: Connection,
    events: EventQueue<Windows>,
    windows: Windows,
}
impl Watch {
    fn new() -> Result<Self> {
        let path = PathBuf::from(env::var_os("XDG_RUNTIME_DIR").ok_or("Нет XDG_RUNTIME_DIR")?)
            .join(env::var_os("WAYLAND_DISPLAY").ok_or("Нет WAYLAND_DISPLAY")?);
        let conn = Connection::from_socket(UnixStream::connect(path)?)?;
        let (globals, mut events) = registry_queue_init::<Windows>(&conn)?;
        let mut windows = Windows::default();
        for g in globals
            .contents()
            .clone_list()
            .into_iter()
            .filter(|g| g.interface == "wl_output")
        {
            windows.bind_output(globals.registry(), g.name, g.version, &events.handle());
        }
        events.roundtrip(&mut windows)?;
        let _: info::ZcosmicToplevelInfoV1 = globals.bind(&events.handle(), 1..=1, ())?;
        events.roundtrip(&mut windows)?;
        Ok(Self {
            conn,
            events,
            windows,
        })
    }
}

#[derive(Clone, Copy)]
pub enum Command {
    On,
    Off,
    Recall,
    Minimize,
    Restore,
    AutoOn,
    AutoOff,
    Notifications,
}
impl Command {
    fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "--game-on" => Self::On,
            "--recall" => Self::Recall,
            "--game-off" => Self::Off,
            "--auto-on" => Self::AutoOn,
            "--auto-off" => Self::AutoOff,
            _ => return None,
        })
    }
}

fn send_command(path: &std::path::Path, command: &[u8]) -> io::Result<usize> {
    let client = UnixDatagram::unbound()?;
    client.set_nonblocking(true)?;
    client.send_to(command, path)
}

pub struct Control {
    socket_id: (u64, u64),
    socket: UnixDatagram,
    path: PathBuf,
    watch: Option<Watch>,
    pub rhythm: crate::rhythm::Rhythm,
    pub music: crate::music::Music,
    pub art: crate::art::Artwork,
    pub timer: Option<std::time::Instant>,
    signals: Option<std::os::fd::OwnedFd>,
    pub stopping: bool,
    manual: bool,
    pub recall: bool,
    pub cfg: Settings,
    pub place: Position,
    pub output: String,
    pub away: Option<Position>,
    pub save_failed: bool,
    pub notify_failed: bool,
    pub inbox: crate::notifications::Inbox,
}
impl Drop for Control {
    fn drop(&mut self) {
        if std::fs::symlink_metadata(&self.path).is_ok_and(|m| (m.dev(), m.ino()) == self.socket_id)
        {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}
impl Control {
    pub fn start() -> Result<Option<Self>> {
        let path = PathBuf::from(env::var_os("XDG_RUNTIME_DIR").ok_or("Нет XDG_RUNTIME_DIR")?)
            .join("thanatos-familiar.sock");
        let args: Vec<_> = env::args_os()
            .skip(1)
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        if !args.is_empty() {
            if args.len() != 1 || Command::parse(&args[0]).is_none() {
                return Err(
                    "Использование: thanatos-familiar [--recall|--game-on|--game-off|--auto-on|--auto-off]"
                        .into(),
                );
            }
            send_command(&path, args[0].as_bytes()).map_err(|e| match e.kind() {
                io::ErrorKind::WouldBlock => "Очередь команд Thanatos Familiar заполнена",
                _ => "Нет запущенного экземпляра Thanatos Familiar",
            })?;
            return Ok(None);
        }
        // Serialize stale socket recovery. Keep the lock file in XDG_RUNTIME_DIR
        // so concurrent launches always synchronize on the same inode.
        let guard = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path.with_extension("lock"))?;
        guard.lock()?;
        let socket = match UnixDatagram::bind(&path) {
            Err(e)
                if e.kind() == io::ErrorKind::AddrInUse
                    && std::fs::symlink_metadata(&path)?.file_type().is_socket() =>
            {
                match send_command(&path, b"activate") {
                    Err(e) if e.kind() == io::ErrorKind::ConnectionRefused => {
                        std::fs::remove_file(&path)?
                    }
                    Ok(_) => return Ok(None),
                    Err(e) => return Err(e.into()),
                }
                UnixDatagram::bind(&path)?
            }
            other => other?,
        };
        let meta = std::fs::symlink_metadata(&path)?;
        drop(guard);
        let (cfg, place, excluded) = Settings::load();
        let mut c = Self {
            socket_id: (meta.dev(), meta.ino()),
            socket,
            path,
            watch: None,
            rhythm: Default::default(),
            music: Default::default(),
            art: Default::default(),
            timer: None,
            signals: crate::diagnostics::signals()
                .map_err(|_| crate::diagnostics::log("signal diagnostics unavailable"))
                .ok(),
            stopping: false,
            manual: false,
            recall: false,
            cfg,
            output: place.output.clone(),
            place,
            away: None,
            save_failed: false,
            notify_failed: false,
            inbox: Default::default(),
        };
        c.inbox.history.excluded = excluded;
        c.watch_mode(Command::AutoOn);
        c.listener();
        Ok(Some(c))
    }
    pub fn save(&mut self) {
        self.save_failed = self
            .cfg
            .save(&self.place, &self.inbox.history.excluded)
            .is_err();
        if self.save_failed {
            crate::diagnostics::log("settings write failed");
            eprintln!("Не удалось сохранить настройки Thanatos Familiar");
        }
    }
    pub fn update(&mut self, cfg: Settings) {
        if !cfg.valid() {
            return;
        }
        let old = self.cfg;
        self.cfg = cfg;
        if (cfg.auto, cfg.fold_game) != (old.auto, old.fold_game) {
            self.watch_mode(Command::AutoOn);
        }
        if old.notify != cfg.notify
            || old.history != cfg.history
            || old.limit != cfg.limit
            || old.clear_lock != cfg.clear_lock
            || self.notify_failed
        {
            self.listener();
        }
        self.save();
    }
    pub fn listener(&mut self) {
        let wanted = self.cfg.notify && (!self.hidden() || self.cfg.collect);
        self.inbox.configure(self.cfg, wanted);
        self.notify_failed = wanted && !self.inbox.enabled();
        if self.notify_failed {
            crate::diagnostics::log("notification monitor unavailable");
        }
    }
    pub fn apply(&mut self, cmd: Command) {
        let old = self.cfg;
        match cmd {
            Command::Notifications => {
                self.cfg.notify = !self.cfg.notify;
                self.listener();
            }
            Command::On => {
                self.manual = true;
                self.watch_mode(cmd);
            }
            Command::Minimize => self.cfg.compact = true,
            Command::Restore | Command::Recall | Command::Off => {
                if !matches!(cmd, Command::Off) {
                    self.cfg.compact = false;
                    self.place.folded = None;
                }
                if matches!(cmd, Command::Recall) {
                    self.recall = true;
                    self.away = None;
                    crate::diagnostics::log("recall requested");
                }
                self.manual = false;
                self.watch_mode(cmd);
            }
            Command::AutoOn | Command::AutoOff => {
                self.cfg.fold_game = false;
                self.cfg.auto = matches!(cmd, Command::AutoOn);
                self.watch_mode(cmd);
            }
        }
        if self.cfg != old {
            self.save();
        }
    }
    fn watch_mode(&mut self, cmd: Command) {
        if self.manual || !(self.cfg.auto || self.cfg.fold_game) {
            self.watch = None;
            return;
        }
        if self.watch.is_none() {
            match Watch::new() {
                Ok(w) => self.watch = Some(w),
                Err(e) => {
                    eprintln!("Нет автоскрытия COSMIC: {e}");
                    crate::diagnostics::log("COSMIC toplevel watch unavailable");
                    return;
                }
            }
        }
        let w = &mut self.watch.as_mut().unwrap().windows;
        // Explicit return wins until the current fullscreen window loses focus.
        match cmd {
            Command::Off | Command::Restore | Command::Recall => w.bypass.clone_from(&w.active),
            Command::AutoOn => w.bypass.clear(),
            _ => {}
        }
    }
    fn fullscreen(&self) -> bool {
        self.watch.as_ref().is_some_and(|w| {
            w.windows
                .fullscreen(&self.output, self.cfg.game_all_outputs)
        })
    }
    pub fn hidden(&self) -> bool {
        self.manual || self.cfg.auto && self.fullscreen()
    }
    pub fn compact(&self) -> bool {
        self.cfg.compact || self.cfg.fold_game && self.fullscreen()
    }
    pub fn wait(&mut self, display: &mut libc::pollfd, timeout: i32, gpu_fd: i32) -> Result<()> {
        let [login, monitor] = self.inbox.fds();
        let mut fds = [
            *display,
            libc::pollfd {
                fd: self.socket.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: self
                    .watch
                    .as_ref()
                    .map_or(-1, |w| w.conn.as_fd().as_raw_fd()),
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: login,
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: monitor,
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: self.rhythm.fd(),
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: self.music.fd(),
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: self.inbox.playing.as_ref().map_or(-1, |p| p.fd),
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: self.signals.as_ref().map_or(-1, AsRawFd::as_raw_fd),
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: gpu_fd,
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: self.art.fd(),
                events: libc::POLLIN,
                revents: 0,
            },
        ];
        let timeout = self.inbox.playing.as_ref().map_or(timeout, |p| {
            let end = crate::timeout(Some(p.end));
            if timeout < 0 {
                end
            } else {
                timeout.min(end)
            }
        });
        let n = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as _, timeout) };
        if n < 0 {
            let e = io::Error::last_os_error();
            if e.kind() == io::ErrorKind::Interrupted {
                return Ok(());
            }
            return Err(e.into());
        }
        if fds[8].revents & libc::POLLIN != 0 {
            let mut info = std::mem::MaybeUninit::<libc::signalfd_siginfo>::uninit();
            let len = std::mem::size_of::<libc::signalfd_siginfo>();
            unsafe {
                if libc::read(fds[8].fd, info.as_mut_ptr().cast(), len) == len as isize {
                    crate::diagnostics::log(&format!(
                        "termination signal {}",
                        info.assume_init().ssi_signo
                    ));
                    self.stopping = true;
                    return Ok(());
                }
            }
        }
        display.revents = fds[0].revents;
        if fds[10].revents != 0 {
            self.art.reap();
        }
        if fds[5].revents != 0 {
            self.rhythm.dispatch();
        }
        if fds[6].revents != 0 {
            self.music.process();
        }
        if fds[3].revents != 0 || fds[4].revents != 0 {
            let hidden = self.hidden();
            self.inbox.process(hidden);
            if self.cfg.notify && (!hidden || self.cfg.collect) && !self.inbox.enabled() {
                self.notify_failed = true;
            }
        }
        self.inbox.sound_event(
            fds[7].revents != 0,
            fds[3].revents != 0 || fds[4].revents != 0,
        );
        if fds[2].revents != 0 {
            if let Some(w) = &mut self.watch {
                if w.events.blocking_dispatch(&mut w.windows).is_err() || w.conn.flush().is_err() {
                    crate::diagnostics::log("COSMIC watcher disconnected; auto-hide inactive");
                    self.watch = None;
                }
            }
        }
        if fds[1].revents != 0 {
            let mut msg = [0; 32];
            let n = match self.socket.recv(&mut msg) {
                Err(e) if e.kind() == io::ErrorKind::Interrupted => return Ok(()),
                other => other?,
            };
            if &msg[..n] == b"activate" {
                if self.hidden() || self.compact() {
                    self.apply(Command::Restore);
                }
            } else if let Some(cmd) = std::str::from_utf8(&msg[..n]).ok().and_then(Command::parse) {
                self.apply(cmd);
            }
        }
        Ok(())
    }
}
