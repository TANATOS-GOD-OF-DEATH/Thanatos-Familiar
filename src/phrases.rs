use std::{
    cell::RefCell,
    collections::{HashMap, HashSet, VecDeque},
    env,
    path::PathBuf,
};
pub const TONES: [&str; 4] = ["Вежливый", "Саркастичный", "Наглый", "Без цензуры"];
const FILES: [&str; 4] = ["polite.txt", "sarcastic.txt", "bold.txt", "uncensored.txt"];
const BUILTIN: [&str; 4] = [
    include_str!("../characters/oleg/polite.txt"),
    include_str!("../characters/oleg/sarcastic.txt"),
    include_str!("../characters/oleg/bold.txt"),
    include_str!("../characters/oleg/uncensored.txt"),
];
const EVENTS: [&str; 24] = [
    "ram",
    "ram_critical",
    "swap",
    "swap_critical",
    "delivery",
    "music",
    "archive",
    "timer",
    "pokes",
    "drag",
    "chatter",
    "wake",
    "start",
    "exit",
    "idle",
    "sleep",
    "pet",
    "lift",
    "walk",
    "home",
    "dance",
    "fold",
    "expand",
    "shake",
];
type Lines = HashMap<&'static str, Vec<String>>;
fn parse(text: &str) -> Option<Lines> {
    let mut groups = Lines::new();
    let mut seen = HashSet::new();
    for row in text.trim_start_matches('\u{feff}').lines().map(str::trim) {
        if row.is_empty() || row.starts_with('#') {
            continue;
        }
        let (key, value) = row.split_once('=')?;
        let key = *EVENTS.iter().find(|&&k| k == key.trim())?;
        let value = value.trim();
        if value.is_empty()
            || value.chars().count() > 90
            || value.chars().any(char::is_control)
            || !seen.insert(value)
        {
            return None;
        }
        groups.entry(key).or_default().push(value.to_owned());
    }
    (EVENTS
        .iter()
        .filter(|&&key| key != "shake")
        .all(|key| groups.contains_key(key)))
    .then_some(groups)
}
fn load(path: Option<PathBuf>, tone: usize) -> (Lines, bool) {
    if let Some(mut lines) = path
        .and_then(|p| crate::config::read_text(p, 65536).ok())
        .and_then(|text| parse(&text))
    {
        lines
            .entry("shake")
            .or_insert_with(|| parse(BUILTIN[tone]).unwrap().remove("shake").unwrap());
        return (lines, true);
    }
    (parse(BUILTIN[tone]).expect("built-in phrases"), false)
}
#[derive(Default)]
struct Book {
    tones: [Lines; 4],
    recent: VecDeque<String>,
    last: [HashMap<&'static str, usize>; 4],
}
impl Book {
    fn read(&mut self) -> usize {
        let dir = env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
            .map(|p| p.join("thanatos-familiar/characters/oleg"));
        let mut count = 0;
        for (i, name) in FILES.iter().enumerate() {
            let (lines, external) = load(dir.as_ref().map(|p| p.join(name)), i);
            self.tones[i] = lines;
            self.last[i].clear();
            count += usize::from(external);
        }
        count
    }
    fn choose(&mut self, tone: usize, event: &str) -> String {
        let (&key, options) = self.tones[tone].get_key_value(event).expect("known event");
        let start = std::hash::BuildHasher::hash_one(
            &std::collections::hash_map::RandomState::new(),
            event,
        ) as usize
            % options.len();
        // Prefer unseen lines. For a small group recycle the least recent one.
        let last = self.last[tone].get(key).copied();
        let index = (0..options.len())
            .map(|i| (start + i) % options.len())
            .filter(|&i| options.len() == 1 || Some(i) != last)
            .min_by_key(|&i| {
                self.recent
                    .iter()
                    .position(|v| v == &options[i])
                    .map_or(0, |j| j + 1)
            })
            .unwrap();
        self.last[tone].insert(key, index);
        let line = options[index].clone();
        self.recent.retain(|v| v != &line);
        self.recent.push_back(line.clone());
        if self.recent.len() > 12 {
            self.recent.pop_front();
        }
        line
    }
}
thread_local! {static BOOK:RefCell<Book>=RefCell::new(Book::default());}
pub fn reload() -> usize {
    BOOK.with_borrow_mut(Book::read)
}
pub fn say(tone: usize, event: &str) -> String {
    BOOK.with_borrow_mut(|b| {
        if b.tones[0].is_empty() {
            b.read();
        }
        b.choose(tone, event)
    })
}
pub fn example(tone: usize) -> String {
    BOOK.with_borrow(|b| b.tones[tone]["ram"][0].clone())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn vocabulary() {
        let mut unique = HashSet::new();
        for (i, text) in BUILTIN.iter().enumerate() {
            let mut b = Book::default();
            b.tones[i] = parse(text).unwrap();
            for event in EVENTS {
                for line in &b.tones[i][event] {
                    assert!(unique.insert(line.clone()));
                }
                let n = b.tones[i][event].len();
                assert_eq!(
                    (0..n)
                        .map(|_| b.choose(i, event))
                        .collect::<HashSet<_>>()
                        .len(),
                    n
                );
            }
            assert!(b.recent.len() <= 12);
        }
        assert_eq!(unique.len(), 308);
    }
    #[test]
    fn edits() {
        let path = env::temp_dir().join(format!("oleg-test-{}", std::process::id()));
        let mut b = Book::default();
        let text = BUILTIN[0]
            .lines()
            .filter(|l| !l.starts_with("pet="))
            .collect::<Vec<_>>()
            .join("\n");
        for line in ["Спасибо!", "Ещё!"] {
            std::fs::write(&path, format!("{text}\npet={line}")).unwrap();
            let (lines, ok) = load(Some(path.clone()), 0);
            assert!(ok);
            b.tones[0] = lines;
            for _ in 0..2 {
                assert_eq!(b.choose(0, "pet"), line);
            }
        }
        let legacy = BUILTIN[0]
            .lines()
            .filter(|l| !l.starts_with("shake="))
            .collect::<Vec<_>>()
            .join("\n");
        std::fs::write(&path, &legacy).unwrap();
        let (lines, ok) = load(Some(path.clone()), 0);
        assert!(ok);
        assert_eq!(lines["shake"].len(), 5);
        assert_eq!(lines["ram"], parse(&legacy).unwrap()["ram"]);
        std::fs::write(&path, [0xff]).unwrap();
        assert_eq!(
            load(Some(path.clone()), 0),
            (parse(BUILTIN[0]).unwrap(), false)
        );
        std::fs::remove_file(&path).unwrap();
        assert!(!load(Some(path), 0).1);
        assert!(parse(&text).is_none());
    }
}
