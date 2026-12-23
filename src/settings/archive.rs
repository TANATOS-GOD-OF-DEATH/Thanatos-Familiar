use super::*;
use crate::{
    game::Control,
    history::{Entry, History},
};
use Action::Log;
use Op::*;

#[derive(Clone, Copy)]
pub enum Op {
    OpenEntry(u64),
    Read(u64),
    ReadAll,
    Remove(u64),
    AskClear,
    Clear,
    Back,
    Scroll(i32),
    Tab(bool),
    ResetSearch,
    Apps,
    Pick(usize),
    Exclude(usize),
}
#[derive(Default)]
pub struct View {
    query: String,
    app: Option<String>,
    archived: bool,
    pub(super) visible: Vec<u64>,
    selected: Option<u64>,
    confirm: bool,
    picker: bool,
    names: Vec<String>,
    offset: usize,
    max: usize,
    list_offset: usize,
    pub remark: Option<String>,
}
impl View {
    fn back(&mut self) {
        self.confirm = false;
        if self.picker || self.selected.is_some() {
            self.offset = self.list_offset;
        }
        self.picker = false;
        self.selected = None;
    }
    pub fn scroll(&mut self, delta: i32) -> bool {
        if self.confirm {
            return false;
        }
        let old = self.offset;
        self.offset = old.saturating_add_signed(delta as isize).min(self.max);
        old != self.offset
    }
    pub fn input(&mut self, key: u32, ch: Option<char>) -> bool {
        if self.confirm || self.selected.is_some() || self.picker {
            if key == 1 {
                self.back();
                return true;
            }
            return false;
        }
        match key {
            1 if !self.query.is_empty() => self.query.clear(),
            14 if !self.query.is_empty() => {
                self.query.pop();
            }
            _ => {
                if let Some(c) = ch.filter(|c| !c.is_control() && self.query.chars().count() < 64) {
                    self.query.push(c)
                } else {
                    return false;
                }
            }
        }
        self.offset = 0;
        true
    }
    pub fn apply(&mut self, op: Op, c: &mut Control) -> bool {
        let h = &mut c.inbox.history;
        match op {
            OpenEntry(key) => {
                self.list_offset = self.offset;
                self.selected = Some(key);
                self.offset = 0;
            }
            Remove(key) => {
                h.delete(key);
                self.back();
            }
            Read(key) => {
                h.read(Some(key));
                self.back();
            }
            ReadAll => h.read(None),
            AskClear => self.confirm = true,
            Clear => {
                h.clear_archive();
                self.back();
                self.offset = 0;
                self.app = None;
                self.query.clear();
            }
            Back => self.back(),
            Scroll(d) => return self.scroll(d),
            Tab(archived) => {
                self.archived = archived;
                self.offset = 0;
            }
            ResetSearch => {
                self.query.clear();
                self.offset = 0;
            }
            Apps => {
                self.list_offset = self.offset;
                self.offset = 0;
                self.picker = true;
            }
            Pick(i) => {
                self.app = self.names.get(i).cloned();
                self.back();
                self.offset = 0;
            }
            Exclude(i) => {
                let Some(name) = self.names.get(i) else {
                    return false;
                };
                if h.excluded.contains(name) {
                    h.excluded.retain(|n| n != name);
                } else if h.excluded.len() < 48 && valid_app(name) {
                    h.excluded.push(name.clone());
                } else {
                    return false;
                }
                c.save();
            }
        }
        true
    }
    fn range(&mut self, len: usize, rows: usize) {
        self.max = len.saturating_sub(rows);
        self.offset = self.offset.min(self.max);
    }
    fn apps(&mut self, h: &History, settings: bool) {
        self.names.clear();
        if h.unlocked {
            self.names.extend(h.entries.iter().map(|e| e.n.app.clone()));
        }
        if settings {
            self.names.extend(h.excluded.iter().cloned());
            self.names.push("Thanatos Familiar".into());
        }
        self.names.sort();
        self.names.dedup();
    }
    fn matches(&self, e: &Entry, q: &str) -> bool {
        (self.archived == e.read)
            && self.app.as_ref().is_none_or(|a| *a == e.n.app)
            && (q.is_empty()
                || e.n.title.to_lowercase().contains(q)
                || e.n.body.to_lowercase().contains(q))
    }
}
fn priority(e: &Entry) -> (&'static str, u32) {
    match e.n.urgency {
        2 => ("Критично", 0xffff9389),
        0 => ("Низкая", DIM),
        _ => ("Обычная", LIGHT),
    }
}
impl Canvas {
    pub(super) fn preferences(&mut self, page: usize, v: &mut View, c: &Control) {
        let s = c.cfg;
        if page == 6 {
            self.toggle(
                X,
                120,
                484,
                "Сохранять историю в памяти",
                s.history,
                Settings {
                    history: !s.history,
                    ..s
                },
            );
            self.toggle(
                X,
                163,
                484,
                "Индикатор непрочитанных",
                s.badge,
                Settings {
                    badge: !s.badge,
                    ..s
                },
            );
            self.toggle(
                X,
                206,
                484,
                "Очищать при блокировке экрана",
                s.clear_lock,
                Settings {
                    clear_lock: !s.clear_lock,
                    ..s
                },
            );
            self.text(X, 264, "Лимит записей", WHITE, false);
            self.choices(368, 258, &["20", "50", "100", "250", "500"], s, |s, i| {
                s.limit = LIMITS[i]
            });
            self.text(X, 318, "Отключение истории удалит все записи.", DIM, false);
            self.button(X, 392, 144, "Назад", false, Action::Page(3));
            self.button(
                380,
                392,
                324,
                &format!("Исключения  ({})  >", c.inbox.history.excluded.len()),
                true,
                Action::Page(7),
            );
        } else {
            let h = &c.inbox.history;
            v.apps(h, true);
            v.range(v.names.len(), 5);
            self.text(
                X,
                115,
                &format!("Не записывать новые сообщения   {}/48", h.excluded.len()),
                DIM,
                false,
            );
            for (i, name) in v.names.iter().enumerate().skip(v.offset).take(5) {
                let y = 150 + 44 * (i - v.offset);
                self.tile(X, y, 484, 39, TILE);
                self.text(X + 10, y + 8, &self.short(name, 398, false), WHITE, false);
                self.switch(650, y + 8, h.excluded.contains(name));
                self.hit([X, y, 484, 39], Log(Exclude(i)));
            }
            self.button(X, 392, 144, "Назад", false, Action::Page(6));
            self.pager(480, 392, v, 5);
        }
    }
    fn pager(&mut self, x: usize, y: usize, v: &View, step: i32) {
        if v.offset > 0 {
            self.button(x, y, 44, "<", false, Log(Scroll(-step)));
        }
        if v.offset < v.max {
            self.button(x + 48, y, 44, ">", false, Log(Scroll(step)));
        }
    }
    pub(super) fn archive(&mut self, v: &mut View, c: &Control) {
        let h = &c.inbox.history;
        v.visible.clear();
        self.rect(0, 0, W, 60, SIDE);
        self.tile(20, 13, 36, 34, 0xff45286a);
        self.icon(30, 22, &[0, 255, 195, 165, 153, 129, 255, 0], LIGHT);
        self.text(68, 19, "Загробная канцелярия", WHITE, true);
        self.text(
            422,
            19,
            &format!("Непрочитанных  {}", h.unread),
            LIGHT,
            true,
        );
        self.button(666, 13, 42, "Х", false, Action::Close);
        if !c.cfg.history || !h.unlocked {
            self.center(
                0,
                228,
                W,
                if !c.cfg.history {
                    "История отключена в настройках уведомлений"
                } else {
                    "История недоступна до разблокировки"
                },
                DIM,
            );
            return;
        }
        if v.confirm {
            self.tile(92, 165, 544, 176, TILE);
            self.center(92, 194, 544, "Удалить все записи архива?", WHITE);
            self.center(92, 228, 544, "Восстановить записи будет невозможно.", DIM);
            self.button(170, 276, 180, "Отмена", false, Log(Back));
            self.button(374, 276, 184, "Удалить всё", true, Log(Clear));
            return;
        }
        if let Some(key) = v.selected {
            if let Some(e) = h.entries.iter().find(|e| e.key == key) {
                v.visible.push(e.key);
                self.detail(v, e);
                return;
            }
            v.back();
        }
        if v.picker {
            v.apps(h, false);
            v.range(v.names.len(), 7);
            self.button(
                20,
                76,
                688,
                "Все приложения",
                v.app.is_none(),
                Log(Pick(usize::MAX)),
            );
            for (i, name) in v.names.iter().enumerate().skip(v.offset).take(7) {
                self.button(
                    20,
                    120 + 45 * (i - v.offset),
                    688,
                    &self.short(name, 650, true),
                    v.app.as_ref() == Some(name),
                    Log(Pick(i)),
                );
            }
            self.button(20, 462, 130, "Назад", false, Log(Back));
            self.pager(616, 462, v, 7);
            return;
        }
        self.tile(20, 74, 292, 34, TILE);
        self.rect(24, 107, 284, 2, LIGHT);
        if v.query.is_empty() {
            self.text(31, 80, "Поиск по заголовку и тексту", DIM, false);
        } else {
            let mut text = v.query.as_str();
            while text
                .chars()
                .map(|c| self.font.glyph(c, false)[0] as usize)
                .sum::<usize>()
                > 230
            {
                text = &text[text.chars().next().unwrap().len_utf8()..];
            }
            self.text(31, 80, text, WHITE, false);
            self.button(276, 74, 36, "Х", false, Log(ResetSearch));
        }
        let label = self.short(v.app.as_deref().unwrap_or("Все приложения"), 188, true);
        self.button(
            322,
            74,
            224,
            &format!("{label}  >"),
            v.app.is_some(),
            Log(Apps),
        );
        self.button(556, 74, 74, "Новые", !v.archived, Log(Tab(false)));
        self.button(634, 74, 74, "Архив", v.archived, Log(Tab(true)));
        let q = v.query.to_lowercase();
        let rows: Vec<_> = h.entries.iter().filter(|e| v.matches(e, &q)).collect();
        v.range(rows.len(), 5);
        if rows.is_empty() {
            self.center(
                0,
                251,
                W,
                if !v.archived && h.unread == 0 {
                    "Новых уведомлений нет"
                } else if v.archived && !h.entries.iter().any(|e| e.read) {
                    "Архив пока пуст"
                } else {
                    "Ничего не найдено"
                },
                DIM,
            );
        }
        for (i, e) in rows.iter().skip(v.offset).take(5).enumerate() {
            v.visible.push(e.key);
            let y = 117 + i * 64;
            self.tile(20, y, 688, 60, if e.read { 0xff211c2d } else { TILE });
            if !e.read {
                self.tile(31, y + 14, 9, 9, LIGHT);
            }
            self.text(
                51,
                y + 6,
                &self.short(&e.n.app, 245, true),
                if e.read { DIM } else { LIGHT },
                true,
            );
            let (level, color) = priority(e);
            self.text(324, y + 6, level, color, false);
            self.text(456, y + 6, &e.date, DIM, false);
            let title = self.short(&e.n.title, 246, true);
            let w = title
                .chars()
                .map(|c| self.font.glyph(c, true)[0] as usize)
                .sum::<usize>();
            self.text(51, y + 31, &title, WHITE, true);
            self.text(
                66 + w,
                y + 31,
                &self.short(&e.n.body, 583 - w, false),
                DIM,
                false,
            );
            self.hit([20, y, 637, 60], Log(OpenEntry(e.key)));
            self.icon(673, y + 22, &[24, 126, 0, 90, 90, 90, 66, 126], DIM);
            self.hit([658, y, 50, 60], Log(Remove(e.key)));
        }
        self.rect(0, 449, W, 63, SIDE);
        self.pager(20, 463, v, 5);
        self.text(
            128,
            469,
            &format!("{} / {}", (v.offset + 5).min(rows.len()), rows.len()),
            DIM,
            false,
        );
        if h.unread > 0 {
            self.button(361, 463, 188, "Прочитать все", true, Log(ReadAll));
        }
        if v.archived && h.entries.iter().any(|e| e.read) {
            self.button(560, 463, 148, "Очистить", false, Log(AskClear));
        }
        if let Some(line) = v.remark.take() {
            self.rect(20, 439, 688, 20, BG);
            self.center(20, 437, 688, &self.short(&line, 680, true), LIGHT);
        }
    }
    fn detail(&mut self, v: &mut View, e: &Entry) {
        self.tile(20, 78, 688, 357, TILE);
        self.text(40, 96, &self.short(&e.n.app, 260, true), LIGHT, true);
        let (level, color) = priority(e);
        self.text(318, 96, level, color, false);
        self.text(472, 96, &e.date, DIM, false);
        self.rect(40, 132, 646, 1, EDGE);
        let mut lines = self.font.limited(&e.n.title, 630, true, usize::MAX);
        let title = lines.len();
        lines.extend(self.font.limited(&e.n.body, 630, false, usize::MAX));
        v.range(lines.len(), 11);
        for (i, line) in lines.iter().enumerate().skip(v.offset).take(11) {
            self.text(
                40,
                147 + (i - v.offset) * 25,
                line,
                if i < title { WHITE } else { 0xffe1d9ed },
                i < title,
            );
        }
        if v.max > 0 {
            self.rect(689, 148 + 242 * v.offset / v.max, 3, 28, LIGHT);
        }
        self.button(20, 463, 146, "К списку", false, Log(Back));
        if !e.read {
            self.button(176, 463, 132, "Прочитать", true, Log(Read(e.key)));
        }
        self.pager(316, 463, v, 11);
        self.button(554, 463, 154, "Удалить", false, Log(Remove(e.key)));
    }
}
