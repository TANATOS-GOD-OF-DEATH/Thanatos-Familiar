use crate::{config::Settings, memory::Alert, phrases, Point, Screen, Q};
use std::{
    fs::File,
    io::{self, Write},
    os::fd::{AsFd, FromRawFd},
    time::{Duration, Instant},
};
use wayland_client::protocol::*;
use wayland_protocols::wp::viewporter::client::*;

const WIDTH: usize = 336;
const TIP: usize = 12;
const BG: u32 = 0xff1a112a;
const TEXT: u32 = 0xfff9f4ff;
const LILAC: u32 = 0xffcd9aff;
const CORAL: u32 = 0xffff837f;

struct Message {
    header: String,
    phrase: String,
    critical: bool,
    until: Instant,
}
impl Message {
    fn new(i: usize, a: Alert, now: Instant, cfg: Settings) -> Self {
        let name = if i == 0 { "RAM" } else { "SWAP" };
        let event = match (i, a.critical) {
            (0, false) => "ram",
            (0, true) => "ram_critical",
            (_, false) => "swap",
            _ => "swap_critical",
        };
        let label = if a.critical {
            "КРИТИЧНО"
        } else {
            "ВНИМАНИЕ"
        };
        Self {
            header: format!(
                "{}  {},{}%   /   {}",
                name,
                a.tenths / 10,
                a.tenths % 10,
                label
            ),
            phrase: phrases::say(cfg.tone, event),
            critical: a.critical,
            until: now
                + Duration::from_secs(if a.critical {
                    cfg.critical_seconds
                } else {
                    cfg.seconds
                }),
        }
    }
}

// Adapt only the display copy. The notification and its history keep the original UTF-8.
fn display(text: &str) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\n' => out.push(c),
            '\r'
            | '\u{ad}'
            | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{feff}'
            | '\u{fe00}'..='\u{fe0f}'
            | '\u{20e3}'
            | '\u{1f3fb}'..='\u{1f3ff}'
            | '\u{e0020}'..='\u{e007f}' => (),
            '\u{0308}' if out.ends_with(['е', 'Е']) => {
                let lower = out.pop() == Some('е');
                out.push(if lower { 'ё' } else { 'Ё' });
            }
            '\u{0306}' if out.ends_with(['и', 'И']) => {
                let lower = out.pop() == Some('и');
                out.push(if lower { 'й' } else { 'Й' });
            }
            '\u{0300}'..='\u{036f}' => (),
            '\u{1f1e6}'..='\u{1f1ff}' => {
                out.push('[');
                out.push((b'A' + (c as u32 - 0x1f1e6) as u8) as char);
                if let Some(d @ '\u{1f1e6}'..='\u{1f1ff}') = chars.peek().copied() {
                    chars.next();
                    out.push((b'A' + (d as u32 - 0x1f1e6) as u8) as char);
                }
                out.push(']');
            }
            c if c.is_whitespace() => {
                out.push(if matches!(c, '\u{a0}' | '\u{202f}' | '\u{2007}') {
                    '\u{a0}'
                } else {
                    ' '
                })
            }
            c if c.is_control() => (),
            c if matches!(c,'\u{1f000}'..='\u{1faff}'|'\u{2600}'..='\u{27ff}') => {
                let mut joined = false;
                loop {
                    while matches!(chars.peek(), Some('\u{fe0f}' | '\u{1f3fb}'..='\u{1f3ff}')) {
                        chars.next();
                    }
                    if chars.peek() != Some(&'\u{200d}') {
                        break;
                    }
                    chars.next();
                    if !matches!(
                        chars.peek(),
                        Some('\u{1f000}'..='\u{1faff}' | '\u{2600}'..='\u{27ff}' | '\u{2b1b}')
                    ) {
                        break;
                    }
                    chars.next();
                    joined = true;
                }
                if joined {
                    out.push_str("[эмодзи]");
                } else if extra(c).is_some() {
                    out.push(c)
                } else {
                    out.push_str(match c {
                        '🔋' => "[батарея]",
                        '🔔' => "[звонок]",
                        '👍' => "[класс]",
                        '🔥' => "[огонь]",
                        '💀' => "☠",
                        '✅' => "✓",
                        '❌' => "×",
                        '🎵' | '🎶' => "♫",
                        '💜' | '💚' | '💛' | '💙' => "♥",
                        '🙂' => "☺",
                        _ => "[эмодзи]",
                    })
                }
            }
            ' '..='~' | 'А'..='я' | 'ё' | 'Ё' | '№' => out.push(c),
            c if extra(c).is_some() => out.push(c),
            _ => {
                let _ = write!(out, "[U+{:04X}]", c as u32);
            }
        }
    }
    out
}
type Pair = [&'static [u8]; 2];
fn extra(c: char) -> Option<Pair> {
    static MASKS: std::sync::OnceLock<Vec<(u32, Pair)>> = std::sync::OnceLock::new();
    let masks = MASKS.get_or_init(|| {
        let mut data = &include_bytes!("../assets/extra.bin")[..];
        let mut v = Vec::new();
        while !data.is_empty() {
            let code = u32::from_le_bytes(data[..4].try_into().unwrap());
            data = &data[4..];
            let pair = std::array::from_fn(|_| {
                let (g, rest) = data.split_at(5 + data[3] as usize * data[4] as usize);
                data = rest;
                g
            });
            v.push((code, pair));
        }
        v
    });
    masks
        .binary_search_by_key(&(c as u32), |m| m.0)
        .ok()
        .map(|i| masks[i].1)
}
#[test]
fn unicode_text() {
    let f = Font::load();
    for space in [
        ' ', '\u{a0}', '\u{202f}', '\u{2009}', '\u{2007}', '\u{3000}',
    ] {
        let line = f.limited(&format!("Заряд батареи 45{space}%"), 300, false, 1);
        assert_eq!(line[0].replace('\u{a0}', " "), "Заряд батареи 45 %");
    }
    for bold in [false, true] {
        let g = f.glyph('°', bold);
        assert_eq!(Some(g), extra('°').map(|p| p[bold as usize]));
        assert!(g[5..].iter().any(|&p| p != 0));
        let mut pixels = vec![0; 80 * 24];
        f.draw_at(&mut pixels, 80, "45 °C", (0, 0), TEXT, bold);
        assert!(pixels.iter().any(|&p| p != 0));
    }
    let text = "Ёж — «café» 0123… ±×÷−≤≥≠∞ № “Ё”";
    assert_eq!(display(text), text);
    assert_eq!(display("👩🏽‍💻🇷🇺ёй"), "[эмодзи][RU]ёй");
    assert_eq!(display("\u{10ffff}"), "[U+10FFFF]");
    for bold in [true, false] {
        let mut buf = vec![0; 600 * 20];
        for line in f.limited(&format!("{text} 👍🏽🔋❤️\u{10ffff}"), 600, bold, 3) {
            f.draw_at(&mut buf, 600, &line, (0, 0), TEXT, bold);
        }
    }
}

// Embedded DejaVu Sans coverage masks. Per glyph: advance, left, top, width, height, pixels.
pub(crate) struct Font(Vec<&'static [u8]>);
impl Font {
    pub(crate) fn load() -> Self {
        let mut data = &include_bytes!("../assets/glyphs.bin")[..];
        let mut glyphs = Vec::with_capacity(324);
        while !data.is_empty() {
            let (g, rest) = data.split_at(5 + data[3] as usize * data[4] as usize);
            glyphs.push(g);
            data = rest;
        }
        Self(glyphs)
    }
    pub(crate) fn glyph(&self, c: char, bold: bool) -> &[u8] {
        let index = match c {
            ' '..='~' => c as usize - 32,
            'А'..='я' => 95 + c as usize - 'А' as usize,
            'Ё' => 159,
            'ё' => 160,
            '№' => 161,
            _ => {
                return extra(c)
                    .or_else(|| extra('�'))
                    .map_or(self.0[3], |g| g[bold as usize])
            }
        };
        self.0[index + if bold { 162 } else { 0 }]
    }
    // Preserve literal text. Wrap long unbroken words and bound the visible height.
    pub(crate) fn limited(
        &self,
        text: &str,
        width: usize,
        bold: bool,
        limit: usize,
    ) -> Vec<String> {
        let mut result = Vec::new();
        let printable = display(text);
        let mut rest = printable.as_str();
        let measure = |c| self.glyph(c, bold)[0] as usize;
        while !rest.is_empty() && result.len() < limit {
            let mut used = 0;
            let mut end = rest.len();
            let mut space = 0;
            for (i, c) in rest.char_indices() {
                if c == '\n' {
                    end = i + 1;
                    break;
                }
                if used + measure(c) > width {
                    end = if space > 0 { space } else { i };
                    break;
                }
                used += measure(c);
                if c == ' ' {
                    space = i + 1;
                }
            }
            let mut line = rest[..end].trim_end_matches(['\r', '\n']).to_string();
            rest = &rest[end..];
            if result.len() + 1 == limit && !rest.is_empty() {
                while !line.is_empty()
                    && line.chars().map(measure).sum::<usize>() + 3 * measure('.') > width
                {
                    line.pop();
                }
                line.push_str("...");
            }
            result.push(line);
        }
        result
    }
    fn draw(&self, buf: &mut [u32], text: &str, y: usize, color: u32, bold: bool) {
        self.draw_at(buf, WIDTH, text, (18, y), color, bold);
    }
    pub(crate) fn draw_at(
        &self,
        buf: &mut [u32],
        stride: usize,
        text: &str,
        (mut x, y): (i32, usize),
        color: u32,
        bold: bool,
    ) {
        for c in display(text).chars() {
            let g = self.glyph(c, bold);
            let left = (x + g[1] as i8 as i32).max(0) as usize;
            let top = y.saturating_add_signed(g[2] as i8 as isize);
            let w = g[3] as usize;
            if left + w > stride.saturating_sub(3) {
                break;
            }
            for (i, &alpha) in g[5..].iter().enumerate() {
                let Some(p) = buf.get_mut((top + i / w) * stride + left + i % w) else {
                    break;
                };
                let a = alpha as u32;
                let mix =
                    |s: u32| (((color >> s & 255) * a + (*p >> s & 255) * (255 - a)) / 255) << s;
                *p = 0xff000000 | mix(16) | mix(8) | mix(0);
            }
            x += g[0] as i32;
        }
    }
}

struct Surface {
    buffer: wl_buffer::WlBuffer,
    screen: usize,
    surface: wl_surface::WlSurface,
    sub: wl_subsurface::WlSubsurface,
    view: wp_viewport::WpViewport,
    below: bool,
    size: Point,
}
impl Drop for Surface {
    fn drop(&mut self) {
        self.buffer.destroy();
        self.sub.destroy();
        self.view.destroy();
        self.surface.destroy();
    }
}

#[derive(Default)]
pub struct Bubble {
    messages: [Option<Message>; 3],
    pub poke: Option<(String, Instant)>,
    pub ambient: bool,
    pub song: Option<(String, Instant)>,
    pub notice: Option<crate::notifications::Notice>,
    surface: Option<Surface>,
    pub changed: bool,
    pub cfg: Settings,
}
impl Bubble {
    pub fn detach(&mut self) {
        self.surface = None;
        self.changed = true;
    }
    fn archive(&self, i: usize, h: &mut crate::history::History) {
        if let Some(m) = &self.messages[i] {
            h.add(
                &crate::notifications::Notice::memory(m.header.clone(), &m.phrase, m.critical),
                self.cfg,
            );
        }
    }
    pub fn test_ram(&mut self, now: Instant, h: &mut crate::history::History) {
        if self.messages[0].as_ref().is_some_and(|m| m.critical) {
            return;
        }
        let alert = Alert {
            critical: false,
            tenths: self.cfg.ram_warn * 10,
        };
        let mut msg = Message::new(0, alert, now, self.cfg);
        msg.header = format!("ТЕСТ RAM   {}%", self.cfg.ram_warn);
        self.messages[0] = Some(msg);
        self.archive(0, h);
        self.changed = true;
    }
    pub fn critical_messages(&self) -> impl Iterator<Item = (&str, &str)> {
        self.messages[..2]
            .iter()
            .flatten()
            .filter(|m| m.critical)
            .map(|m| (m.header.as_str(), m.phrase.as_str()))
    }
    pub fn timer_done(&mut self, now: Instant) {
        self.messages[2] = Some(Message {
            header: "Таймер завершён".into(),
            phrase: phrases::say(self.cfg.tone, "timer"),
            critical: false,
            until: now + Duration::from_secs(self.cfg.seconds),
        });
        self.changed = true;
    }
    pub fn update(
        &mut self,
        events: [Option<Alert>; 2],
        now: Instant,
        h: &mut crate::history::History,
    ) {
        for (i, event) in events.into_iter().chain([None]).enumerate() {
            if let Some(a) = event {
                self.messages[i] = Some(Message::new(i, a, now, self.cfg));
                self.archive(i, h);
                self.changed = true;
            } else if self.messages[i].as_ref().is_some_and(|m| now >= m.until) {
                self.messages[i] = None;
                self.changed = true;
            }
        }
    }
    pub fn deadline(&self) -> Option<Instant> {
        self.messages.iter().flatten().map(|m| m.until).min()
    }
    pub fn owns(&self, s: &wl_surface::WlSurface) -> bool {
        self.surface.as_ref().is_some_and(|v| v.surface == *s)
    }
    pub fn retone(&mut self, tone: usize) {
        self.poke = None;
        self.song = None;
        for (i, m) in self.messages.iter_mut().enumerate() {
            if let Some(m) = m {
                m.phrase = phrases::say(
                    tone,
                    match (i, m.critical) {
                        (0, false) => "ram",
                        (0, true) => "ram_critical",
                        (1, false) => "swap",
                        (1, true) => "swap_critical",
                        _ => "timer",
                    },
                );
            }
        }
        self.changed = true;
    }
    pub fn dismiss(&mut self) {
        self.poke = None;
        self.song = None;
        self.messages = [None, None, None];
        self.changed = true;
    }
    fn raster(&self, below: bool) -> (Vec<u32>, usize) {
        let font = Font::load();
        let mut lines = Vec::new();
        let mut y = 10;
        let mut accent = LILAC;
        if let Some(n) = &self.notice {
            if n.critical {
                accent = CORAL;
            }
            for (text, bold, color, limit) in [
                (n.intro(), false, LILAC, 2),
                (n.app.as_str(), true, accent, 1),
                (n.title.as_str(), true, TEXT, 2),
                (n.body.as_str(), false, TEXT, 3),
            ] {
                if text.is_empty() {
                    continue;
                }
                let width = if y == 10 { WIDTH - 60 } else { WIDTH - 36 };
                for line in font.limited(text, width, bold, limit) {
                    lines.push((line, y, color, bold));
                    y += 20;
                }
                y += 5;
            }
            y += 7;
        } else if let Some((line, _)) = self.poke.as_ref().or(self.song.as_ref()) {
            for text in font.limited(line, WIDTH - 60, false, 4) {
                lines.push((text, y, TEXT, false));
                y += 21;
            }
            y += 12;
        } else {
            for m in self.messages.iter().flatten() {
                if m.critical {
                    accent = CORAL;
                }
                lines.push((
                    m.header.clone(),
                    y,
                    if m.critical { CORAL } else { LILAC },
                    true,
                ));
                y += 24;
                for line in font.limited(&m.phrase, WIDTH - 36, false, 4) {
                    lines.push((line, y, TEXT, false));
                    y += 20;
                }
                y += 16;
            }
        }
        let body = y;
        let height = body + TIP;
        let mut pixels = vec![0; WIDTH * height];
        let top = if below { TIP } else { 0 };
        for y in 0..body {
            let row = &mut pixels[(top + y) * WIDTH..(top + y + 1) * WIDTH];
            let edge = y.min(body - y - 1);
            let cut = match edge {
                0..=1 => 8,
                2..=3 => 4,
                4..=7 => 2,
                _ => 0,
            };
            row[cut..WIDTH - cut].fill(accent);
            if edge >= 2 {
                row[cut + 2..WIDTH - cut - 2].fill(BG);
            }
        }
        for i in 0..TIP {
            let y = if below { TIP - 1 - i } else { body + i };
            let span = TIP - i / 2 * 2;
            let mid = y * WIDTH + WIDTH / 2;
            pixels[mid - span..mid + span].fill(accent);
            if span > 2 {
                pixels[mid - span + 2..mid + span - 2].fill(BG);
            }
        }
        for (line, y, color, bold) in lines {
            font.draw(&mut pixels, &line, top + y, color, bold);
        }
        for i in 0..10 {
            for x in [WIDTH - 28 + i, WIDTH - 19 - i] {
                let j = (top + 17 + i) * WIDTH + x;
                pixels[j..j + 2].fill(accent);
            }
        }
        (pixels, height)
    }
}

pub struct Factory {
    pub compositor: wl_compositor::WlCompositor,
    pub subs: wl_subcompositor::WlSubcompositor,
    pub views: wp_viewporter::WpViewporter,
    pub shm: wl_shm::WlShm,
}
#[derive(Default)]
pub struct Badge {
    surface: Option<Surface>,
    pos: Point,
}
impl Badge {
    pub fn owns(&self, s: &wl_surface::WlSurface) -> bool {
        self.surface.as_ref().is_some_and(|v| v.surface == *s)
    }
    pub fn sync(
        &mut self,
        f: &Factory,
        q: &Q,
        screens: &[Screen],
        current: usize,
        at: Option<Point>,
    ) -> io::Result<()> {
        if self
            .surface
            .as_ref()
            .is_some_and(|v| v.screen != current || at.is_none())
        {
            let old = self.surface.take().unwrap();
            let parent = &screens[old.screen].base;
            drop(old);
            parent.commit();
        }
        let Some((x, y)) = at else { return Ok(()) };
        let screen = &screens[current];
        const D: usize = 26;
        let pos = (
            x.clamp(0, (screen.size.0 - D as i32).max(0)),
            y.clamp(0, (screen.size.1 - D as i32).max(0)),
        );
        if self.surface.is_some() && self.pos == pos {
            return Ok(());
        }
        let v = if let Some(v) = &self.surface {
            v
        } else {
            let mut pixels = vec![0; D * D];
            for (i, p) in pixels.iter_mut().enumerate() {
                let (x, y) = ((i % D) as i32, (i / D) as i32);
                let r = (2 * x - 25).pow(2) + (2 * y - 25).pow(2);
                *p = match r {
                    0..=480 => 0xff8943e0,
                    481..=580 => LILAC,
                    581..=676 => BG,
                    _ => 0,
                };
                if (6..20).contains(&x) && (8..18).contains(&y) {
                    *p = if y >= 9 && y <= 13 && (2 * y + (2 * x - 25).abs() - 29).abs() <= 1 {
                        0xff7130b8
                    } else {
                        TEXT
                    };
                }
            }
            self.surface
                .insert(f.child(q, screen, current, pixels, D, false)?)
        };
        v.sub.set_position(pos.0, pos.1);
        screen.base.commit();
        self.pos = pos;
        Ok(())
    }
}
impl Factory {
    fn child(
        &self,
        q: &Q,
        s: &Screen,
        current: usize,
        pixels: Vec<u32>,
        width: usize,
        below: bool,
    ) -> io::Result<Surface> {
        let (sw, sh) = s.size;
        let height = pixels.len() / width;
        let surface = self.compositor.create_surface(q, ());
        let sub = self.subs.get_subsurface(&surface, &s.base, q, ());
        let view = self.views.get_viewport(&surface, q, ());
        let (w, h) = crate::fit_extent((width as i32, height as i32), (sw, sh));
        view.set_destination(w, h);
        let mask = self.compositor.create_region(q, ());
        for y in 0..h {
            let i = y as usize * height / h as usize * width;
            let row = &pixels[i..i + width];
            if let Some(cut) = row.iter().position(|&v| v != 0) {
                let left = (cut as i32 * w + width as i32 - 1) / width as i32;
                mask.add(left, y, w - 2 * left, 1);
            }
        }
        surface.set_input_region(Some(&mask));
        mask.destroy();
        let fd = unsafe { libc::memfd_create(c"thanatos-bubble".as_ptr(), libc::MFD_CLOEXEC) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        let mut file = unsafe { File::from_raw_fd(fd) };
        let bytes: Vec<u8> = pixels.iter().flat_map(|p| p.to_ne_bytes()).collect();
        file.write_all(&bytes)?;
        let pool = self
            .shm
            .create_pool(file.as_fd(), bytes.len() as i32, q, ());
        let buffer = pool.create_buffer(
            0,
            width as i32,
            height as i32,
            width as i32 * 4,
            wl_shm::Format::Argb8888,
            q,
            (),
        );
        pool.destroy();
        surface.attach(Some(&buffer), 0, 0);
        surface.damage_buffer(0, 0, width as i32, height as i32);
        surface.commit();

        Ok(Surface {
            buffer,
            screen: current,
            surface,
            sub,
            view,
            below,
            size: (w, h),
        })
    }

    // A separate synchronized child keeps the sprite and its input mask untouched.
    pub fn sync(
        &self,
        b: &mut Bubble,
        q: &Q,
        screens: &[Screen],
        current: usize,
        pos: Point,
    ) -> io::Result<()> {
        if !b.changed && b.surface.is_none() {
            return Ok(());
        }
        let s = &screens[current];
        let (sw, sh) = s.size;
        let (px, py) = pos;
        let mut replace = b.changed || b.surface.as_ref().is_some_and(|v| v.screen != current);
        if let Some(v) = &b.surface {
            let below = py < v.size.1 && sh - py - crate::sprite::height(b.cfg.size) > py;
            replace |= below != v.below;
        }
        if replace {
            if let Some(old) = b.surface.take() {
                let parent = &screens[old.screen].base;
                drop(old);
                parent.commit();
            }
            b.changed = false;
            if b.poke.is_none() && b.song.is_none() && b.deadline().is_none() && b.notice.is_none()
            {
                return Ok(());
            }
            let (mut pixels, height) = b.raster(false);
            let below = py < (height as i32) && sh - py - crate::sprite::height(b.cfg.size) > py;
            if below {
                pixels = b.raster(true).0;
            }
            b.surface = Some(self.child(q, s, current, pixels, WIDTH, below)?);
        }
        if let Some(v) = &b.surface {
            let (w, h) = v.size;
            let x = (px + b.cfg.size / 2 - w / 2).clamp(0, (sw - w).max(0));
            let y = if v.below {
                py + crate::sprite::height(b.cfg.size)
            } else {
                py - h
            };
            v.sub.set_position(x, y.clamp(0, (sh - h).max(0)));
            s.base.commit();
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuAction {
    Archive,
    Music,
    Status,
    Timer,
    Notifications,
    Settings,
    Minimize,
    Hide,
    Restore,
    Exit,
}
use MenuAction as M;

const MARGIN: usize = 12;
const ROW_HEIGHT: i32 = 34;
const HEADER_HEIGHT: i32 = 64;
const REPLY_HEIGHT: i32 = 44;
const APP_ICON: &[u8; 32 * 32 * 4] = include_bytes!("../assets/menu-icon.rgba");

#[derive(Clone, Copy)]
enum MenuRow {
    Header,
    Section(&'static str),
    Space(i32),
    Divider,
    Action(&'static str, MenuAction, [u8; 8]),
    Reply,
}
impl MenuRow {
    fn height(self) -> i32 {
        match self {
            Self::Header => HEADER_HEIGHT,
            Self::Section(_) => 22,
            Self::Space(height) => height,
            Self::Divider => 12,
            Self::Action(..) => ROW_HEIGHT,
            Self::Reply => REPLY_HEIGHT,
        }
    }
    fn action(self) -> Option<MenuAction> {
        match self {
            Self::Action(_, action, _) => Some(action),
            _ => None,
        }
    }
}
use MenuRow as R;

const ARCHIVE_ICON: [u8; 8] = [255, 129, 165, 153, 165, 129, 255, 0];
const MUSIC_ICON: [u8; 8] = [31, 17, 31, 17, 17, 115, 119, 102];
const STATUS_ICON: [u8; 8] = [255, 129, 165, 219, 129, 255, 24, 126];
const TIMER_ICON: [u8; 8] = [126, 66, 36, 24, 24, 36, 90, 126];
const SETTINGS_ICON: [u8; 8] = [24, 90, 126, 231, 231, 126, 90, 24];
const HIDE_ICON: [u8; 8] = [0, 60, 66, 165, 153, 66, 60, 0];
const EXIT_ICON: [u8; 8] = [124, 68, 68, 95, 95, 68, 68, 124];
const FULL: &[MenuRow] = &[
    R::Header,
    R::Space(14),
    R::Section("Рабочие инструменты"),
    R::Action("Загробная канцелярия", M::Archive, ARCHIVE_ICON),
    R::Action("Музыка", M::Music, MUSIC_ICON),
    R::Action("Состояние ПК", M::Status, STATUS_ICON),
    R::Action("Таймер", M::Timer, TIMER_ICON),
    R::Divider,
    R::Action(
        "Уведомления",
        M::Notifications,
        [24, 60, 66, 66, 66, 255, 0, 24],
    ),
    R::Divider,
    R::Section("Управление"),
    R::Action("Настройки", M::Settings, SETTINGS_ICON),
    R::Action("Свернуть Олега", M::Minimize, [0, 0, 0, 0, 0, 126, 126, 0]),
    R::Action("Скрыть персонажа", M::Hide, HIDE_ICON),
    R::Divider,
    R::Action("Выход", M::Exit, EXIT_ICON),
    R::Space(12),
    R::Reply,
    R::Space(12),
];
const COMPACT: &[MenuRow] = &[
    R::Header,
    R::Space(14),
    R::Action(
        "Развернуть Олега",
        M::Restore,
        [0, 24, 60, 126, 24, 24, 24, 0],
    ),
    R::Divider,
    R::Action("Загробная канцелярия", M::Archive, ARCHIVE_ICON),
    R::Action("Таймер", M::Timer, TIMER_ICON),
    R::Divider,
    R::Action("Настройки", M::Settings, SETTINGS_ICON),
    R::Action("Полностью скрыть", M::Hide, HIDE_ICON),
    R::Divider,
    R::Action("Выход", M::Exit, EXIT_ICON),
    R::Space(12),
    R::Reply,
    R::Space(12),
];

fn menu_items(compact: bool) -> &'static [MenuRow] {
    if compact {
        COMPACT
    } else {
        FULL
    }
}
pub fn menu_extent(compact: bool) -> Point {
    (
        if compact { 280 } else { 320 },
        menu_items(compact).iter().map(|row| row.height()).sum(),
    )
}
fn menu_rows(compact: bool) -> impl Iterator<Item = (i32, MenuRow)> {
    menu_items(compact).iter().copied().scan(0, |y, row| {
        let start = *y;
        *y += row.height();
        Some((start, row))
    })
}
pub fn menu_hit(compact: bool, (x, y): Point) -> Option<MenuAction> {
    let (width, height) = menu_extent(compact);
    if !(MARGIN as i32..width - MARGIN as i32).contains(&x) || !(0..height).contains(&y) {
        return None;
    }
    menu_rows(compact)
        .find(|(top, row)| (*top..*top + row.height()).contains(&y))
        .and_then(|(_, row)| row.action())
}

#[derive(Default)]
pub struct MenuHover {
    action: Option<MenuAction>,
    line: Option<String>,
    pub revision: u32,
}
impl MenuHover {
    pub fn update(&mut self, action: Option<MenuAction>, tone: usize, chatter: bool) -> bool {
        if action == self.action {
            return false;
        }
        self.action = action;
        self.line = if chatter {
            match action {
                Some(M::Minimize) => Some(phrases::say(tone, "fold")),
                Some(M::Exit) => Some(phrases::say(tone, "exit")),
                _ => None,
            }
        } else {
            None
        };
        self.revision = self.revision.wrapping_add(1);
        true
    }
}

pub fn menu(pixels: &mut [u8], notify: bool, compact: bool, hover: &MenuHover) {
    use crate::settings::{draw_switch, BG, DIM, EDGE, LIGHT, SIDE, TILE, WHITE};
    let font = Font::load();
    let (width, height) = menu_extent(compact);
    let width = width as usize;
    let mut panel = vec![BG; width * height as usize];
    let row_text = |panel: &mut [u32], label: &str, x: usize, y: usize, max: usize, color, bold| {
        if let Some(line) = font.limited(label, max, bold, 1).first() {
            font.draw_at(panel, width, line, (x as i32, y), color, bold);
        }
    };
    for (top, row) in menu_rows(compact) {
        let y = top as usize;
        match row {
            R::Header => {
                panel[y * width..(y + HEADER_HEIGHT as usize) * width].fill(SIDE);
                // Exact pixels of the supplied 32 px launcher icon, alpha-blended over the header.
                for (i, rgba) in APP_ICON.chunks_exact(4).enumerate() {
                    let p = &mut panel[(y + 16 + i / 32) * width + MARGIN + i % 32];
                    let a = u32::from(rgba[3]);
                    let mix = |fg: u8, shift: u32| {
                        (u32::from(fg) * a + (*p >> shift & 255u32) * (255 - a)) / 255
                    };
                    *p = 0xff000000
                        | (mix(rgba[0], 16) << 16)
                        | (mix(rgba[1], 8) << 8)
                        | mix(rgba[2], 0);
                }
                let x = MARGIN + 32 + 12;
                row_text(
                    &mut panel,
                    "Олег",
                    x,
                    y + 4,
                    width - x - MARGIN,
                    LIGHT,
                    true,
                );
                row_text(
                    &mut panel,
                    "Младший специалист",
                    x,
                    y + 21,
                    width - x - MARGIN,
                    DIM,
                    false,
                );
                row_text(
                    &mut panel,
                    "по загробным делам",
                    x,
                    y + 37,
                    width - x - MARGIN,
                    DIM,
                    false,
                );
            }
            R::Section(label) => {
                row_text(&mut panel, label, MARGIN, y, width - 2 * MARGIN, DIM, true);
            }
            R::Space(_) => {}
            R::Divider => {
                panel[(y + 5) * width + MARGIN..(y + 5) * width + width - MARGIN].fill(EDGE);
            }
            R::Reply => {
                for yy in y..y + REPLY_HEIGHT as usize {
                    panel[yy * width + MARGIN..yy * width + width - MARGIN].fill(SIDE);
                }
                if let Some(line) = &hover.line {
                    for (i, line) in font
                        .limited(line, width - 2 * MARGIN - 16, false, 2)
                        .iter()
                        .enumerate()
                    {
                        font.draw_at(
                            &mut panel,
                            width,
                            line,
                            ((MARGIN + 8) as i32, y + 2 + i * 19),
                            DIM,
                            false,
                        );
                    }
                }
            }
            R::Action(label, action, icon) => {
                let hovered = hover.action == Some(action);
                let background = if hovered { TILE } else { BG };
                if hovered {
                    for yy in y..y + ROW_HEIGHT as usize {
                        panel[yy * width + MARGIN..yy * width + width - MARGIN].fill(background);
                    }
                }
                let color = match action {
                    M::Exit => CORAL,
                    M::Restore | M::Minimize | M::Settings => LIGHT,
                    _ => WHITE,
                };
                let icon_x = MARGIN + 4;
                for (dy, bits) in icon.iter().enumerate() {
                    for dx in 0..8 {
                        if bits & (128 >> dx) != 0 {
                            for yy in y + 9 + dy * 2..y + 11 + dy * 2 {
                                panel[yy * width + icon_x + dx * 2
                                    ..yy * width + icon_x + 2 + dx * 2]
                                    .fill(color);
                            }
                        }
                    }
                }
                let text_x = icon_x + 16 + 12;
                row_text(
                    &mut panel,
                    label,
                    text_x,
                    y + 7,
                    width - text_x - if action == M::Notifications { 52 } else { 32 },
                    color,
                    true,
                );
                if action == M::Notifications {
                    // Same switch shape as settings, reduced to the menu's 32×18 target.
                    let mut switch = [background; 42 * 23];
                    draw_switch(&mut switch, 42, 0, 0, notify);
                    for dy in 0..18 {
                        for dx in 0..32 {
                            panel[(y + 8 + dy) * width + width - MARGIN - 36 + dx] =
                                switch[dy * 23 / 18 * 42 + dx * 42 / 32];
                        }
                    }
                } else if matches!(
                    action,
                    M::Archive | M::Music | M::Status | M::Timer | M::Settings
                ) {
                    row_text(&mut panel, ">", width - MARGIN - 12, y + 7, 12, DIM, true);
                }
            }
        }
    }
    for (bytes, color) in pixels.chunks_exact_mut(4).zip(panel) {
        bytes.copy_from_slice(&color.to_ne_bytes());
    }
}

#[test]
fn shared_menu_geometry() {
    for compact in [false, true] {
        let (w, h) = menu_extent(compact);
        let expected = if compact {
            vec![
                M::Restore,
                M::Archive,
                M::Timer,
                M::Settings,
                M::Hide,
                M::Exit,
            ]
        } else {
            vec![
                M::Archive,
                M::Music,
                M::Status,
                M::Timer,
                M::Notifications,
                M::Settings,
                M::Minimize,
                M::Hide,
                M::Exit,
            ]
        };
        let mut actual = Vec::new();
        for (y, row) in menu_rows(compact) {
            for yy in y..y + row.height() {
                assert_eq!(menu_hit(compact, (MARGIN as i32, yy)), row.action());
                assert_eq!(menu_hit(compact, (w - MARGIN as i32 - 1, yy)), row.action());
                assert_eq!(menu_hit(compact, (MARGIN as i32 - 1, yy)), None);
                assert_eq!(menu_hit(compact, (w - MARGIN as i32, yy)), None);
            }
            if let R::Action(label, action, _) = row {
                actual.push(action);
                let width = w as usize
                    - (MARGIN + 4 + 16 + 12)
                    - if action == M::Notifications { 52 } else { 32 };
                let font = Font::load();
                assert_eq!(font.limited(label, width, true, 1), vec![label.to_string()]);
            }
        }
        assert_eq!(actual, expected);
        for p in [(-1, 0), (w, 0), (0, -1), (w / 2, h)] {
            assert_eq!(menu_hit(compact, p), None);
        }
    }
}

#[test]
fn hover_selects_a_reply_once_per_entry() {
    let mut hover = MenuHover::default();
    assert!(hover.update(Some(M::Minimize), 2, true));
    let line = hover.line.clone();
    let revision = hover.revision;
    assert!(line.is_some());
    for _ in 0..10 {
        assert!(!hover.update(Some(M::Minimize), 2, true));
        assert_eq!(hover.line, line);
        assert_eq!(hover.revision, revision);
    }
    assert!(hover.update(Some(M::Music), 2, true));
    assert!(hover.line.is_none());
    assert!(hover.update(Some(M::Exit), 2, true));
    assert!(hover.line.is_some());
    assert!(hover.update(None, 2, true));
    assert!(hover.line.is_none());
    assert!(hover.update(Some(M::Exit), 2, false));
    assert!(hover.line.is_none());
}
