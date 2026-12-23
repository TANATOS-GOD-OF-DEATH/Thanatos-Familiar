use crate::sound::{Cue, Playback};
use crate::{bubble::Bubble, config::Settings, history::History};
use dbus::{
    arg::{ArgType, Variant},
    channel::{BusType, Channel},
    Message, MessageType,
};
use std::{
    collections::VecDeque,
    env, io,
    path::PathBuf,
    time::{Duration, Instant},
};

const LIMIT: usize = 20;
const BUS: &str = "org.freedesktop.DBus";
const LOGIN: &str = "org.freedesktop.login1";
const SESSION: &str = "org.freedesktop.login1.Session";
const TIMEOUT: Duration = Duration::from_millis(750);

struct Listener {
    monitor: Option<Channel>,
    login: Channel,
    dnd: PathBuf,
    locked: bool,
    lock_requested: bool,
    session: dbus::Path<'static>,
}

impl Listener {
    fn open() -> Result<Self, dbus::Error> {
        let mut login = Channel::get_private(BusType::System)?;
        let get = Message::new_method_call(
            LOGIN,
            "/org/freedesktop/login1",
            "org.freedesktop.login1.Manager",
            "GetSession",
        )
        .unwrap()
        .append1("auto");
        let session = login
            .send_with_reply_and_block(get, TIMEOUT)?
            .read1::<dbus::Path>()?
            .into_static();
        let rule = format!("type='signal',sender='org.freedesktop.login1',path='{session}'");
        // An old LockedHint cannot be trusted if logind disappears.
        for rule in [rule.as_str(), "type='signal',sender='org.freedesktop.DBus',interface='org.freedesktop.DBus',member='NameOwnerChanged',arg0='org.freedesktop.login1'"] {
        let subscribe = Message::new_method_call(BUS, "/org/freedesktop/DBus", BUS, "AddMatch")
            .unwrap()
            .append1(rule);
        login.send_with_reply_and_block(subscribe, TIMEOUT)?;
 }
        login.set_watch_enabled(true);
        let config = env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| {
                PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(".config")
            });
        let mut l = Self {
            monitor: None,
            login,
            dnd: config.join("cosmic/com.system76.CosmicNotifications/v1/do_not_disturb"),
            locked: true,
            lock_requested: false,
            session,
        };
        l.refresh()?;
        Ok(l)
    }
    fn monitor() -> Result<Channel, dbus::Error> {
        let mut monitor = Channel::get_private(BusType::Session)?;
        // The return value maps the caller's serial to the server's notification ID.
        let rules=vec![
            "type='method_call',interface='org.freedesktop.Notifications',path='/org/freedesktop/Notifications',member='Notify'",
            "type='method_return',sender='org.freedesktop.Notifications'",
            "type='signal',interface='com.system76.CosmicSettingsDaemon.Config',member='Changed',path='/com/system76/CosmicSettingsDaemon/Config/com/system76/CosmicNotifications/V1'",
        ];
        let call = Message::new_method_call(
            BUS,
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus.Monitoring",
            "BecomeMonitor",
        )
        .unwrap()
        .append2(rules, 0u32);
        monitor.send_with_reply_and_block(call, TIMEOUT)?;
        monitor.set_watch_enabled(true);
        Ok(monitor)
    }
    fn refresh(&mut self) -> Result<(), dbus::Error> {
        let get = |key: &str| -> Result<bool, dbus::Error> {
            let msg = Message::new_method_call(
                LOGIN,
                &self.session,
                "org.freedesktop.DBus.Properties",
                "Get",
            )
            .unwrap()
            .append2(SESSION, key);
            let reply = self.login.send_with_reply_and_block(msg, TIMEOUT)?;
            Ok(reply.read1::<Variant<bool>>()?.0)
        };
        let locked = get("LockedHint")?;
        if locked {
            self.lock_requested = false;
        }
        self.locked = locked || self.lock_requested || !get("Active")?;
        Ok(())
    }
    fn muted(&self) -> bool {
        self.locked
            || match crate::config::read_text(&self.dnd, 1024) {
                Ok(s) => s.trim() != "false",
                Err(e) => e.kind() != io::ErrorKind::NotFound,
            }
    }
}

#[derive(Clone)]
pub struct Notice {
    pub app: String,
    pub title: String,
    pub body: String,
    pub critical: bool,
    pub urgency: u8,
    intro: Option<String>,
    pub(crate) id: u32,
    pub(crate) call: Option<(String, u32)>,
    received: Instant,
}
fn clip(text: &str, limit: usize) -> String {
    let mut chars = text.chars();
    let mut s = chars.by_ref().take(limit).collect::<String>();
    if chars.next().is_some() {
        s.push_str("...")
    }
    s
}
impl Notice {
    pub fn intro(&self) -> &str {
        self.intro.as_deref().unwrap_or("")
    }
    fn parse(m: &Message, now: Instant) -> Option<Self> {
        let mut it = m.iter_init();
        let app = clip(it.read().ok()?, 64);
        let id = it.read().ok()?;
        if !it.next() {
            return None;
        } // skip the icon
        let title = clip(it.read().ok()?, 160);
        let body = clip(it.read().ok()?, 2048);
        if !it.next() {
            return None;
        } // skip actions
        let mut hints = it.recurse(ArgType::Array)?;
        let mut urgency = 1;
        // Walk only dictionary keys. Never materialize image data or arbitrary variants.
        for _ in 0..64 {
            let Some(mut pair) = hints.recurse(ArgType::DictEntry) else {
                break;
            };
            let key = pair.read::<&str>().ok();
            if matches!(key, Some("x-thanatos-timer" | "x-thanatos-event")) {
                return None;
            }
            if key == Some("urgency") {
                urgency = pair.get::<Variant<u8>>().map_or(1, |v| v.0.min(2));
            }
            if !hints.next() {
                break;
            }
        }

        Some(Self {
            app,
            title,
            body,
            id,
            urgency,
            critical: urgency == 2,
            intro: Some(String::new()),
            call: Some((m.sender()?.to_string(), m.get_serial()?)),
            received: now,
        })
    }
    pub fn memory(title: String, body: &str, critical: bool) -> Self {
        let mut n = Self::summary(0, Instant::now());
        n.app = "Thanatos Familiar".into();
        n.title = title;
        n.body = body.into();
        n.critical = critical;
        n.urgency = if critical { 2 } else { 1 };
        n
    }
    fn summary(count: usize, now: Instant) -> Self {
        Self {
            app: "ПЕРЕКУР ОКОНЧЕН".into(),
            title: format!("Пропущено уведомлений: {count}"),
            body: String::new(),
            intro: None,
            critical: false,
            urgency: 1,
            id: 0,
            call: None,
            received: now,
        }
    }
}

#[derive(Default)]
struct Queue {
    items: VecDeque<Notice>,
    missed: usize,
    until: Option<Instant>,
    refresh: Option<Instant>,
    painted: Option<Instant>,
    wake: bool,
}
impl Queue {
    fn push(&mut self, mut item: Notice, hidden: bool) {
        let now = item.received;
        if let Some(i) = self.items.iter().position(|old| {
            old.app == item.app
                && ((item.id != 0 && old.id == item.id)
                    || (old.title == item.title
                        && old.body == item.body
                        && old.critical == item.critical
                        && (old.id == 0 || item.id == 0)))
        }) {
            let old = &self.items[i];
            if old.title == item.title && old.body == item.body && old.critical == item.critical {
                self.items[i].call = item.call;
                return;
            }
            item.intro.clone_from(&old.intro);
            if !hidden && item.critical && !old.critical {
                self.wake = true;
            }
            if hidden {
                self.items.remove(i);
                self.items.push_back(item);
                return;
            }
            self.items[i] = item;
            if i == 0 && self.until.is_some() {
                self.refresh = Some(self.painted.unwrap_or(now) + Duration::from_millis(500));
            }
            return;
        }
        if hidden {
            self.missed = self.missed.saturating_add(1);
        } else if item.critical {
            self.wake = true;
        }
        // Keep the displayed item stable during bursts. Prefer dropping old, non-critical entries.
        if self.items.len() == LIMIT {
            let skip = usize::from(self.until.is_some());
            let i = self
                .items
                .iter()
                .enumerate()
                .skip(skip)
                .find(|(_, n)| !n.critical)
                .map(|(i, _)| i)
                .unwrap_or(skip);
            self.items.remove(i);
        }
        self.items.push_back(item);
    }
    fn reply(&mut self, m: &Message) {
        let (Some(dest), Some(serial), Ok(id)) =
            (m.destination(), m.get_reply_serial(), m.read1::<u32>())
        else {
            return;
        };
        if let Some(n) = self.items.iter_mut().find(|n| {
            n.call
                .as_ref()
                .is_some_and(|(s, k)| *k == serial && s == &*dest)
        }) {
            n.id = id;
            n.call = None;
        }
    }
    fn finish(&mut self) {
        if self.until.take().is_some() {
            self.items.pop_front();
        }
        self.refresh = None;
        self.painted = None;
    }
    fn hide(&mut self) {
        self.finish();
        self.wake = false;
        self.missed = self.items.len();
    }
    fn resume(&mut self, now: Instant) {
        if self.missed == 0 {
            return;
        }
        self.items
            .retain(|n| now.duration_since(n.received) < Duration::from_secs(300));
        while self.items.len() > 2 {
            self.items.pop_front();
        }
        self.items.push_front(Notice::summary(self.missed, now));
        self.missed = 0;
    }
}

#[derive(Default)]
pub struct Inbox {
    pub playing: Option<Playback>,
    source: Option<Listener>,
    queue: Queue,
    pub history: History,
    prefs: Settings,
}
impl Inbox {
    pub fn play(&mut self, cue: Cue, cfg: Settings, preview: bool) {
        if self.source.as_ref().is_none_or(Listener::muted) {
            return;
        }
        if !preview && cue == Cue::Mail && self.playing.is_some() {
            return;
        }
        if let Some(sound) = Playback::start(cue, cfg, preview) {
            self.playing = Some(sound);
        }
    }
    pub fn sound_event(&mut self, ready: bool, privacy_changed: bool) {
        if let Some(p) = &mut self.playing {
            if Instant::now() >= p.end
                || (privacy_changed && self.source.as_ref().is_none_or(Listener::muted))
                || (ready && !p.dispatch())
            {
                self.playing = None;
            }
        }
    }

    pub fn test(&mut self, now: Instant) {
        let mut n = Notice::summary(0, now);
        n.app = "Thanatos Familiar".into();
        n.title = "Проверка доставки".into();
        n.body = "Рабочее удостоверение №001 готово.".into();
        n.intro = Some(String::new());
        n.id = u32::MAX;
        self.history.add(&n, self.prefs);
        self.queue.push(n, false);
    }
    pub fn enabled(&self) -> bool {
        self.source.as_ref().is_some_and(|l| l.monitor.is_some())
    }
    pub fn configure(&mut self, cfg: Settings, wanted: bool) {
        self.prefs = cfg;
        self.history.configure(cfg);
        if !wanted {
            self.queue = Queue::default();
        }
        // Session lock signals also gate timer and memory cues without a Notify monitor.
        if self.source.is_none() {
            self.source = Listener::open().ok();
        }
        let Some(l) = &mut self.source else {
            crate::diagnostics::log("login bus unavailable");
            self.history.set_locked(true, cfg);
            return;
        };
        self.history.set_locked(l.locked, cfg);
        if !wanted {
            l.monitor = None;
        } else if l.monitor.is_none() {
            l.monitor = Listener::monitor().ok();
        }
        self.process(false);
    }
    pub fn fds(&self) -> [i32; 2] {
        self.source.as_ref().map_or([-1, -1], |l| {
            [
                l.login.watch().fd,
                l.monitor.as_ref().map_or(-1, |m| m.watch().fd),
            ]
        })
    }
    pub fn process(&mut self, hidden: bool) {
        let Some(l) = self.source.as_mut() else {
            return;
        };
        let cfg = self.prefs;
        if l.login.read_write(Some(Duration::ZERO)).is_err() {
            crate::diagnostics::log("login bus disconnected");
            self.source = None;
            self.queue = Queue::default();
            self.history.set_locked(true, cfg);
            return;
        }
        let mut refresh = false;
        let mut boundary = l.locked;
        while let Some(signal) = l.login.pop_message() {
            match signal.member().as_deref() {
                Some("NameOwnerChanged") => {
                    boundary = true;
                    self.history.set_locked(true, cfg);
                    l.locked = true;
                    if signal.get3::<&str, &str, &str>().2 == Some("") {
                        refresh = false;
                        continue;
                    }
                }
                Some("Lock") => {
                    l.lock_requested = true;
                    boundary = true;
                    self.history.set_locked(true, cfg);
                }
                Some("Unlock") => {
                    l.lock_requested = false;
                    boundary = true;
                }
                _ => {}
            }
            refresh = true;
        }
        if refresh && l.refresh().is_err() {
            crate::diagnostics::log("session lock state unknown");
            l.locked = true;
        }
        self.history.set_locked(l.locked, cfg);
        let Some(monitor) = &l.monitor else {
            return;
        };
        if monitor.read_write(Some(Duration::ZERO)).is_err() {
            crate::diagnostics::log("notification bus disconnected");
            l.monitor = None;
            self.queue = Queue::default();
            return;
        }
        // Never replay messages buffered across a lock/unlock transition.
        let mut muted = boundary || l.muted();
        if muted {
            self.queue = Queue::default();
        }
        while let Some(m) = monitor.pop_message() {
            match m.msg_type() {
                MessageType::Signal => {
                    muted = boundary || l.muted();
                    if muted {
                        self.queue = Queue::default();
                    }
                }
                MessageType::MethodCall if !muted && m.member().as_deref() == Some("Notify") => {
                    if let Some(n) = Notice::parse(&m, Instant::now()) {
                        self.history.add(&n, cfg);
                        self.queue.push(n, hidden);
                    }
                }
                MessageType::MethodReturn if !muted => {
                    self.history.reply(&m);
                    self.queue.reply(&m);
                }
                _ => {}
            }
        }
    }
    pub fn compact_delivery(&mut self, cfg: Settings) {
        if !self.queue.items.is_empty() {
            if self.queue.items.iter().any(|n| n.intro.is_some()) {
                self.play(Cue::Mail, cfg, false);
            }
            self.clear_delivery();
        }
    }
    pub fn refresh_intro(&mut self) {
        if let Some(line) = self.queue.items.front_mut().and_then(|n| n.intro.as_mut()) {
            line.clear();
            self.queue.refresh = Some(Instant::now());
        }
    }
    pub fn clear_delivery(&mut self) {
        self.queue = Queue::default();
    }
    pub fn delivery_allowed(&self) -> bool {
        self.source.as_ref().is_some_and(|s| !s.muted())
    }
    pub fn hide(&mut self) {
        self.queue.hide()
    }
    pub fn resume(&mut self) {
        if self.source.as_ref().is_some_and(Listener::muted) {
            self.queue = Queue::default();
        }
        self.queue.resume(Instant::now());
    }
    pub fn deadline(&self) -> Option<Instant> {
        self.queue.refresh.into_iter().chain(self.queue.until).min()
    }
    pub fn dismiss(&mut self) {
        self.queue.finish();
    }
    pub fn present(&mut self, b: &mut Bubble, now: Instant) -> bool {
        let mut ring = false;
        let q = &mut self.queue;
        let wake = std::mem::take(&mut q.wake);
        if q.until.is_some_and(|t| now >= t) {
            q.finish();
        }
        if b.deadline().is_some() {
            q.until = None;
            q.refresh = None;
            if b.notice.take().is_some() {
                b.changed = true;
            }
            return wake;
        }
        if q.until.is_none() {
            if !q.items.is_empty() && self.source.as_ref().is_some_and(Listener::muted) {
                *q = Queue::default();
            }
            if let Some(item) = q.items.front() {
                q.until = Some(
                    now + Duration::from_secs(if item.intro.is_none() {
                        4
                    } else {
                        if item.critical {
                            b.cfg.critical_seconds
                        } else {
                            b.cfg.seconds
                        }
                    }),
                );
                ring = q.painted.is_none() && item.intro.is_some();
                q.refresh = Some(now);
            } else if b.notice.take().is_some() {
                b.changed = true;
            }
        }
        if q.refresh.is_some_and(|t| now >= t) {
            if let Some(line) = q.items.front_mut().and_then(|n| n.intro.as_mut()) {
                if line.is_empty() {
                    *line = crate::phrases::say(b.cfg.tone, "delivery");
                }
            }
            b.notice = q.items.front().cloned();
            b.changed = true;
            q.refresh = None;
            q.painted = Some(now);
        }
        if ring {
            self.play(Cue::Mail, b.cfg, false);
        }
        wake
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(i: u32) -> Notice {
        let mut n = Notice::summary(0, Instant::now());
        n.app = "Тест".into();
        n.id = i;
        n.title = i.to_string();
        n
    }
    #[test]
    fn burst_updates_and_resume() {
        let mut q = Queue::default();
        for i in 1..=25 {
            q.push(sample(i), true);
        }
        q.push(sample(25), true);
        let mut update = sample(24);
        update.body = "Обновление".into();
        q.push(update, true);
        assert_eq!(q.items.len(), LIMIT);
        assert_eq!(q.missed, 25);
        q.resume(Instant::now());
        assert_eq!(q.items.len(), 3);
        assert_eq!(q.items[1].id, 25);
        assert_eq!(q.items[2].body, "Обновление");
    }
    #[test]
    fn history_privacy_and_updates() {
        let mut h = History::default();
        let mut s = Settings::default();
        h.add(&sample(1), s);
        assert!(h.entries.is_empty());
        h.set_locked(false, s);
        for i in 1..=107 {
            h.add(&sample(i), s);
        }
        assert_eq!((h.unread, h.entries.back().unwrap().n.id), (100, 8));
        h.read(None);
        let mut update = sample(30);
        update.body = "Обновлено".into();
        h.add(&update, s);
        h.add(&update, s);
        assert_eq!((h.entries.len(), h.unread, h.entries[0].n.id), (100, 1, 30));
        s.limit = 20;
        h.configure(s);
        assert_eq!(h.entries.len(), 20);
        h.read(Some(h.entries[0].key));
        assert_eq!(h.unread, 0);
        h.delete(h.entries[0].key);
        assert_eq!(h.entries.len(), 19);
        s.clear_lock = false;
        h.set_locked(true, s);
        h.add(&sample(200), s);
        assert_eq!(h.entries.len(), 19);
        h.set_locked(false, s);
        h.excluded.push("Тест".into());
        h.add(&sample(201), s);
        assert_eq!(h.unread, 0);
        s.clear_lock = true;
        h.set_locked(true, s);
        assert!(h.entries.is_empty());
        h.set_locked(false, s);
        h.add(&Notice::memory("RAM".into(), "Тест", true), s);
        assert_eq!(h.unread, 1);
        s.history = false;
        h.configure(s);
        h.add(&sample(1), s);
        assert!(h.entries.is_empty());
    }
    #[test]
    fn archive_commits_only_visible_current_versions() {
        let mut h = History::default();
        let s = Settings::default();
        h.set_locked(false, s);
        for i in 1..=8 {
            h.add(&sample(i), s);
        }
        let visible: Vec<_> = h.entries.iter().take(5).map(|e| e.key).collect();
        h.stage(&visible);
        assert_eq!(h.unread, 8);
        let mut changed = sample(8);
        changed.body = "new content".into();
        h.add(&changed, s);
        h.add(&sample(9), s);
        h.finish_view();
        assert_eq!(h.unread, 5);
        assert!(!h.entries[0].read && !h.entries[1].read);
        h.clear_archive();
        assert_eq!(h.entries.len(), 5);
        h.read(None);
        assert_eq!(h.unread, 0);
        h.add(&sample(10), s);
        h.finish_view();
        assert_eq!(h.unread, 1);
        assert!(!h.entries[0].read);
    }
    #[test]
    fn manual_read_updates_unread_before_closing_and_keeps_unseen() {
        let mut h = History::default();
        let s = Settings::default();
        h.set_locked(false, s);
        for id in 1..=4 {
            h.add(&sample(id), s);
        }
        let selected = h.entries[0].key;
        let viewed = h.entries[1].key;
        h.stage(&[selected, viewed]);
        h.dirty = false;
        h.read(Some(selected));
        assert!(h.dirty && h.entries[0].read);
        assert_eq!(h.unread, 3);
        assert!(!h.entries[1].read);
        h.finish_view();
        assert_eq!(h.unread, 2);
        h.clear_archive();
        assert_eq!(h.entries.len(), 2);
        assert!(h.entries.iter().all(|e| !e.read));
        h.read(None);
        assert_eq!(h.unread, 0);
        h.add(&sample(5), s);
        h.finish_view();
        assert_eq!(h.unread, 1);
    }
    #[test]
    fn memory_preempts_delivery() {
        let now = Instant::now();
        let mut inbox = Inbox::default();
        let mut b = Bubble::default();
        inbox.queue.push(sample(1), false);
        assert!(!inbox.present(&mut b, now));
        assert!(b.notice.is_some());
        b.update(
            [
                Some(crate::memory::Alert {
                    critical: true,
                    tenths: 950,
                }),
                None,
            ],
            now,
            &mut inbox.history,
        );
        inbox.present(&mut b, now);
        assert!(b.notice.is_none());
        b.dismiss();
        inbox.present(&mut b, now);
        assert_eq!(b.notice.unwrap().id, 1);
    }
}

// Deliver directly to the desktop even if passive monitoring is disabled.
pub fn timer_done(tone: usize) -> Result<(), dbus::Error> {
    desktop(
        "Таймер завершён",
        &crate::phrases::say(tone, "timer"),
        false,
    )
}
pub fn desktop(title: &str, body: &str, critical: bool) -> Result<(), dbus::Error> {
    use dbus::arg::PropMap;
    let bus = Channel::get_private(BusType::Session)?;
    let mut hints = PropMap::new();
    hints.insert("x-thanatos-event".into(), Variant(Box::new(true)));
    hints.insert("suppress-sound".into(), Variant(Box::new(true)));
    if critical {
        hints.insert("urgency".into(), Variant(Box::new(2u8)));
    }
    let service = "org.freedesktop.Notifications";
    let call =
        Message::new_method_call(service, "/org/freedesktop/Notifications", service, "Notify")
            .unwrap()
            .append3("Thanatos Familiar", 0u32, "")
            .append3(title, body, Vec::<String>::new())
            .append2(hints, -1i32);
    bus.send_with_reply_and_block(call, TIMEOUT)?;
    Ok(())
}
