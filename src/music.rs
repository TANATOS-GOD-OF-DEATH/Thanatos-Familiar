use crate::config::Preference;
use dbus::{
    arg::{prop_cast, PropMap},
    channel::{BusType, Channel},
    Message, MessageType,
};
use std::time::Duration;
const BUS: &str = "org.freedesktop.DBus";
const PATH: &str = "/org/mpris/MediaPlayer2";
const PREFIX: &str = "org.mpris.MediaPlayer2.";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
const PROPS: &str = "org.freedesktop.DBus.Properties";
fn bus(method: &str) -> Message {
    Message::new_method_call(BUS, "/org/freedesktop/DBus", BUS, method).unwrap()
}

#[derive(Default, PartialEq)]
pub struct Player {
    pub name: String,
    owner: String,
    pending: Option<u32>,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub(crate) art_url: Option<String>,
    pub seconds: i64,
    pub status: String,
    volume: Option<f64>,
    volume_set: Option<u32>,
    readonly: bool,
    control: bool,
    play: bool,
    pause: bool,
    previous: bool,
    next: bool,
}
impl Player {
    pub fn volume(&self) -> Option<f64> {
        self.volume.filter(|_| self.control && !self.readonly)
    }
    pub fn playing(&self) -> bool {
        self.status == "Playing"
    }
    pub fn actions(&self) -> [bool; 3] {
        [
            self.control && self.previous,
            self.control
                && if self.playing() {
                    self.pause
                } else {
                    self.play
                },
            self.control && self.next,
        ]
    }
    fn request(&mut self, ch: &Channel) {
        let get = Message::new_method_call(self.owner.as_str(), PATH, PROPS, "GetAll")
            .unwrap()
            .append1(PLAYER);
        self.pending = ch.send(get).ok();
    }
    fn update(&mut self, data: &PropMap) -> bool {
        let mut changed = false;
        if data.contains_key("Volume") {
            let value = prop_cast::<f64>(data, "Volume")
                .copied()
                .filter(|v| v.is_finite() && *v >= 0.);
            changed |= self.volume != value;
            self.volume = value;
        }
        for (key, slot) in [
            ("CanControl", &mut self.control),
            ("CanPlay", &mut self.play),
            ("CanPause", &mut self.pause),
            ("CanGoPrevious", &mut self.previous),
            ("CanGoNext", &mut self.next),
        ] {
            if let Some(&v) = prop_cast::<bool>(data, key) {
                changed |= *slot != v;
                *slot = v;
            }
        }
        if let Some(v) = prop_cast::<String>(data, "PlaybackStatus") {
            // Do not retain arbitrary payloads in place of the three MPRIS states.
            let status = match v.as_str() {
                "Playing" | "Paused" | "Stopped" => v.as_str(),
                _ => "",
            };
            changed |= self.status != status;
            self.status.clear();
            self.status.push_str(status);
        }
        if let Some(meta) = prop_cast::<PropMap>(data, "Metadata") {
            let text = |key: &str| {
                prop_cast::<String>(meta, key)
                    .map(|s| s.chars().take(256).collect::<String>())
                    .unwrap_or_default()
            };
            let artist = prop_cast::<Vec<String>>(meta, "xesam:artist")
                .map(|a| {
                    a.iter()
                        .take(5)
                        .map(|s| s.chars().take(100).collect::<String>())
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .unwrap_or_else(|| text("xesam:artist"));
            let art_url = prop_cast::<String>(meta, "mpris:artUrl")
                .filter(|url| crate::art::supported_uri(url))
                .cloned();
            changed |= self.art_url != art_url;
            self.art_url = art_url;
            let title = text("xesam:title");
            let album = text("xesam:album");
            let seconds = meta
                .get("mpris:length")
                .and_then(|v| v.0.as_i64().or_else(|| i64::try_from(v.0.as_u64()?).ok()))
                .unwrap_or(0)
                / 1_000_000;
            changed |= self.title != title
                || self.album != album
                || self.artist != artist
                || self.seconds != seconds;
            self.title = title;
            self.artist = artist;
            self.album = album;
            self.seconds = seconds;
        } else if data.contains_key("Metadata") {
            changed |= self.art_url.take().is_some();
        }
        changed
    }
}

#[derive(Default)]
pub struct Music {
    channel: Option<Channel>,
    pub players: Vec<Player>,
    pub dirty: bool,
    started: bool,
}
impl Music {
    pub fn available(&self) -> bool {
        self.channel.is_some()
    }
    pub fn fd(&self) -> i32 {
        self.channel.as_ref().map_or(-1, |c| c.watch().fd)
    }
    pub fn configure(&mut self, on: bool) {
        if on == self.started {
            return;
        }
        if !on {
            *self = Self::default();
            return;
        }
        self.started = true;
        if self.open().is_err() {
            crate::diagnostics::log("MPRIS unavailable");
            self.channel = None;
            self.players.clear();
        }
    }
    fn open(&mut self) -> Result<(), dbus::Error> {
        let mut ch = Channel::get_private(BusType::Session)?;
        let timeout = Duration::from_millis(500);
        for rule in [
            "type='signal',sender='org.freedesktop.DBus',member='NameOwnerChanged',arg0namespace='org.mpris.MediaPlayer2'",
            "type='signal',path='/org/mpris/MediaPlayer2',interface='org.freedesktop.DBus.Properties',member='PropertiesChanged',arg0='org.mpris.MediaPlayer2.Player'",
        ] {
            ch.send_with_reply_and_block(bus("AddMatch").append1(rule), timeout)?;
        }
        let names = ch
            .send_with_reply_and_block(bus("ListNames"), timeout)?
            .read1::<Vec<String>>()?;
        ch.set_watch_enabled(true);
        self.channel = Some(ch);
        for name in names.iter().filter(|n| n.starts_with(PREFIX)) {
            if let Ok(reply) = self
                .channel
                .as_ref()
                .unwrap()
                .send_with_reply_and_block(bus("GetNameOwner").append1(name), timeout)
            {
                if let Ok(owner) = reply.read1::<String>() {
                    self.owner(name, owner);
                }
            }
        }
        self.process();
        Ok(())
    }
    fn owner(&mut self, service: &str, owner: String) {
        let Some(name) = service.strip_prefix(PREFIX) else {
            return;
        };
        self.players.retain(|p| p.name != name);
        if !owner.is_empty() {
            let mut p = Player {
                name: name.into(),
                owner,
                ..Default::default()
            };
            p.request(self.channel.as_ref().unwrap());
            self.players.push(p);
            self.players.sort_by(|a, b| a.name.cmp(&b.name));
        }
        self.dirty = true;
    }
    pub fn selected(&self, pref: Preference) -> Option<&Player> {
        let preferred = pref.as_str();
        self.players.iter().min_by_key(|p| {
            if p.name == preferred {
                0
            } else if !preferred.is_empty()
                && p.name.split(".instance").next() == preferred.split(".instance").next()
            {
                1
            } else if p.name.split('.').next() == Some("spotify") {
                2
            } else if p.playing() {
                3
            } else {
                4
            }
        })
    }
    pub fn cycle(&self, pref: Preference, settings: bool) -> Preference {
        let current = if settings {
            pref.as_str()
        } else {
            self.selected(pref).map_or("", |p| p.name.as_str())
        };
        let mut items = if settings {
            vec!["spotify"]
        } else {
            Vec::new()
        };
        for p in &self.players {
            if !items.contains(&p.name.as_str()) {
                items.push(&p.name);
            }
        }
        if settings {
            items.push("");
        }
        let i = items
            .iter()
            .position(|&s| s == current)
            .map_or(0, |i| i + 1);
        items
            .get(i)
            .or_else(|| items.first())
            .and_then(|s| s.parse().ok())
            .unwrap_or_default()
    }
    pub fn adjust_volume(&mut self, pref: Preference, up: bool) {
        let Some(p) = self.selected(pref) else { return };
        let Some(v) = p.volume() else { return };
        let target = if up {
            (v + 0.05).min(1.)
        } else {
            (v - 0.05).max(0.)
        };
        if target == v || (up && v >= 1.) {
            return;
        }
        let call = Message::new_method_call(p.owner.as_str(), PATH, PROPS, "Set")
            .unwrap()
            .append3(PLAYER, "Volume", dbus::arg::Variant(target));
        let Some(serial) = self.channel.as_ref().and_then(|ch| ch.send(call).ok()) else {
            return;
        };
        let index = self
            .players
            .iter()
            .position(|other| std::ptr::eq(p, other))
            .unwrap();
        self.players[index].volume_set = Some(serial);
    }
    pub fn command(&self, pref: Preference, i: usize) {
        let Some(p) = self.selected(pref) else { return };
        if !p.actions()[i] {
            return;
        }
        let method = ["Previous", "PlayPause", "Next"][i];
        let mut msg = Message::new_method_call(p.owner.as_str(), PATH, PLAYER, method).unwrap();
        msg.set_no_reply(true);
        let _ = self.channel.as_ref().unwrap().send(msg);
    }
    pub fn process(&mut self) {
        let Some(ch) = &self.channel else { return };
        if ch.read_write(Some(Duration::ZERO)).is_err() {
            crate::diagnostics::log("MPRIS disconnected");
            self.channel = None;
            self.players.clear();
            self.dirty = true;
            return;
        }
        while let Some(m) = self.channel.as_ref().unwrap().pop_message() {
            let sender = m.sender();
            if m.msg_type() == MessageType::Signal
                && sender.as_deref() == Some(BUS)
                && m.member().as_deref() == Some("NameOwnerChanged")
            {
                if let Ok((name, _, owner)) = m.read3::<String, String, String>() {
                    self.owner(&name, owner);
                }
                continue;
            }
            for p in self
                .players
                .iter_mut()
                .filter(|p| sender.as_deref() == Some(p.owner.as_str()))
            {
                if p.volume_set.is_some() && m.get_reply_serial() == p.volume_set {
                    p.volume_set = None;
                    if m.msg_type() == MessageType::Error {
                        p.readonly = true;
                        self.dirty = true;
                    } else {
                        p.request(self.channel.as_ref().unwrap());
                    }
                } else if m.msg_type() == MessageType::MethodReturn
                    && p.pending.is_some()
                    && m.get_reply_serial() == p.pending
                {
                    p.pending = None;
                    if let Ok(data) = m.read1::<PropMap>() {
                        if !data.contains_key("Volume") {
                            self.dirty |= p.volume.take().is_some();
                        }
                        if !data.contains_key("Metadata") {
                            self.dirty |= p.art_url.take().is_some();
                        }
                        self.dirty |= p.update(&data);
                    }
                } else if m.msg_type() == MessageType::Signal
                    && m.member().as_deref() == Some("PropertiesChanged")
                    && m.interface().as_deref() == Some(PROPS)
                {
                    if let Ok((PLAYER, data, invalid)) = m.read3::<&str, PropMap, Vec<String>>() {
                        self.dirty |= p.update(&data);
                        if invalid.iter().any(|k| k == "Metadata") {
                            self.dirty |= p.art_url.take().is_some();
                        }
                        if invalid.iter().any(|k| {
                            matches!(
                                k.as_str(),
                                "Volume"
                                    | "Metadata"
                                    | "PlaybackStatus"
                                    | "CanControl"
                                    | "CanPause"
                                    | "CanPlay"
                                    | "CanGoNext"
                                    | "CanGoPrevious"
                            )
                        }) {
                            p.request(self.channel.as_ref().unwrap());
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn rejects_oversized_playback_status() {
    use dbus::arg::Variant;
    let mut player = Player::default();
    let mut data = PropMap::new();
    data.insert(
        "PlaybackStatus".into(),
        Variant(Box::new("Playing".to_owned())),
    );
    assert!(player.update(&data) && player.playing());
    data.insert(
        "PlaybackStatus".into(),
        Variant(Box::new("x".repeat(65536))),
    );
    assert!(player.update(&data));
    assert!(player.status.is_empty() && player.status.capacity() < 64);
}

#[test]
fn artwork_metadata_changes_even_when_title_does_not() {
    use dbus::arg::Variant;
    let mut player = Player::default();
    let metadata = |uri: Option<&str>| {
        let mut meta = PropMap::new();
        meta.insert("xesam:title".into(), Variant(Box::new("Track".to_string())));
        if let Some(uri) = uri {
            meta.insert("mpris:artUrl".into(), Variant(Box::new(uri.to_string())));
        }
        let mut data = PropMap::new();
        data.insert("Metadata".into(), Variant(Box::new(meta)));
        data
    };
    assert!(player.update(&metadata(Some("https://example.test/a.png"))));
    assert!(!player.update(&metadata(Some("https://example.test/a.png"))));
    assert!(player.update(&metadata(Some("https://example.test/b.jpg"))));
    assert_eq!(
        player.art_url.as_deref(),
        Some("https://example.test/b.jpg")
    );
    assert!(player.update(&metadata(None)));
    assert!(player.art_url.is_none());
    assert!(!player.update(&metadata(Some("ftp://example.test/a.png"))));
}
