use crate::{config::Settings, notifications::Notice};
use std::collections::VecDeque;

pub struct Entry {
    pub key: u64,
    pub n: Notice,
    pub date: String,
    pub read: bool,
    seen: bool,
}
fn timestamp() -> String {
    let mut tm = std::mem::MaybeUninit::uninit();
    // Convert once at receipt, including the local time zone.
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        if libc::localtime_r(&now, tm.as_mut_ptr()).is_null() {
            return String::new();
        }
        let t = tm.assume_init();
        format!(
            "{:02}.{:02}.{}  {:02}:{:02}:{:02}",
            t.tm_mday,
            t.tm_mon + 1,
            t.tm_year + 1900,
            t.tm_hour,
            t.tm_min,
            t.tm_sec
        )
    }
}

#[derive(Default)]
pub struct History {
    pub entries: VecDeque<Entry>,
    pub excluded: Vec<String>,
    pub unlocked: bool,
    pub dirty: bool,
    pub unread: usize,
    serial: u64,
    opens: u8,
}
impl History {
    pub fn clear(&mut self) {
        self.entries = VecDeque::new();
        self.changed();
    }
    fn changed(&mut self) {
        self.dirty = true;
        self.unread = self.entries.iter().filter(|e| !e.read).count();
    }
    pub fn configure(&mut self, s: Settings) {
        if !s.history || (!self.unlocked && s.clear_lock) {
            self.clear();
        } else if self.entries.len() > s.limit {
            self.entries.truncate(s.limit);
            self.changed();
        }
    }
    pub fn set_locked(&mut self, locked: bool, s: Settings) {
        if self.unlocked == locked {
            self.unlocked = !locked;
            self.dirty = true;
        }
        if locked && s.clear_lock && !self.entries.is_empty() {
            self.clear();
        }
    }
    pub fn add(&mut self, n: &Notice, s: Settings) {
        if !s.history || !self.unlocked || self.excluded.contains(&n.app) {
            return;
        }
        // The display queue may already have discarded this notification.
        let prior = self.entries.iter().position(|e| {
            e.n.app == n.app
                && ((n.id != 0 && n.id == e.n.id)
                    || (n.id == 0
                        && e.n.id == 0
                        && n.call.is_some()
                        && e.n.call.is_some()
                        && e.n.title == n.title
                        && e.n.body == n.body
                        && e.n.urgency == n.urgency))
        });
        let key = if let Some(i) = prior {
            let old = &mut self.entries[i];
            if old.n.title == n.title && old.n.body == n.body && old.n.urgency == n.urgency {
                old.n.call.clone_from(&n.call);
                return;
            }
            self.entries.remove(i).unwrap().key
        } else {
            self.serial += 1;
            self.serial
        };
        self.entries.push_front(Entry {
            key,
            n: n.clone(),
            date: timestamp(),
            read: false,
            seen: false,
        });
        self.entries.truncate(s.limit);
        self.changed();
    }
    pub fn reply(&mut self, m: &dbus::Message) {
        let (Some(dest), Some(serial), Ok(id)) =
            (m.destination(), m.get_reply_serial(), m.read1::<u32>())
        else {
            return;
        };
        if let Some(e) = self.entries.iter_mut().find(|e| {
            e.n.call
                .as_ref()
                .is_some_and(|(s, k)| *k == serial && s == &*dest)
        }) {
            e.n.id = id;
            e.n.call = None;
        }
    }
    #[cfg(test)]
    pub fn read(&mut self, key: Option<u64>) {
        for e in &mut self.entries {
            if key.is_none_or(|k| k == e.key) {
                e.read = true;
            }
        }
        self.changed();
    }
    pub fn stage(&mut self, keys: &[u64]) {
        for e in &mut self.entries {
            if !e.read && keys.contains(&e.key) {
                e.seen = true;
            }
        }
    }
    pub fn stage_all(&mut self) {
        for e in &mut self.entries {
            e.seen = true;
        }
    }
    pub fn finish_view(&mut self) {
        if self.entries.iter().any(|e| e.seen) {
            for e in &mut self.entries {
                if std::mem::take(&mut e.seen) {
                    e.read = true;
                }
            }
            self.changed();
        }
    }
    pub fn clear_archive(&mut self) {
        self.entries.retain(|e| !e.read);
        self.changed();
    }
    pub fn delete(&mut self, key: u64) {
        self.entries.retain(|e| e.key != key);
        self.changed();
    }
}
impl History {
    pub fn remark(&mut self, tone: usize) -> Option<String> {
        self.opens = (self.opens + 1) % 5;
        (self.opens == 1).then(|| crate::phrases::say(tone, "archive"))
    }
}
