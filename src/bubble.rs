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
        let w = sw.min(width as i32);
        let h = sh.min(height as i32);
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
            let x = (px + b.cfg.size / 2 - w / 2).clamp(0, sw - w);
            let y = if v.below {
                py + crate::sprite::height(b.cfg.size)
            } else {
                py - h
            };
            v.sub.set_position(x, y.clamp(0, sh - h));
            s.base.commit();
        }
        Ok(())
    }
}

pub const MENU: (i32, i32) = (304, 406);
pub const MINI: (i32, i32) = (236, 216);
pub fn menu(
    pixels: &mut [u8],
    auto: bool,
    notify: bool,
    compact: bool,
    tone: usize,
    chatter: bool,
) {
    let font = Font::load();
    let size = if compact { MINI } else { MENU };
    let width = size.0 as usize;
    let mut panel = vec![BG; width * size.1 as usize];
    let items: &[_] = if compact {
        &[
            (0, "Развернуть Олега", LILAC, None),
            (32, "Уведомления", TEXT, None),
            (64, "Таймер", TEXT, None),
            (96, "Настройки", TEXT, None),
            (128, "Полностью скрыть", TEXT, None),
            (160, "Выход", CORAL, None),
        ]
    } else {
        &[
            (0, "Настройки", LILAC, None),
            (32, "Скрыть персонажа", TEXT, None),
            (64, "Автоскрытие при", TEXT, Some(auto)),
            (120, "Уведомления", TEXT, Some(notify)),
            (152, "Музыка", TEXT, None),
            (184, "История уведомлений", TEXT, None),
            (216, "Таймер", TEXT, None),
            (248, "Состояние ПК", TEXT, None),
            (280, "Свернуть Олега", LILAC, None),
            (350, "Выход", CORAL, None),
        ]
    };
    for &(y, label, color, checked) in items {
        panel[y * width..(y + 1) * width].fill(if y == 0 { LILAC } else { 0xff432858 });
        font.draw_at(&mut panel, width, label, (12, y + 6), color, true);
        if chatter && matches!(y, 160 | 280 | 350) {
            let line = phrases::say(tone, if y == 280 { "fold" } else { "exit" });
            for (i, s) in font
                .limited(&line, width - 24, false, if y == 280 { 2 } else { 1 })
                .iter()
                .enumerate()
            {
                font.draw_at(
                    &mut panel,
                    width,
                    s,
                    (12, y + 29 + 19 * i),
                    0xffccb9df,
                    false,
                );
            }
        }
        if !compact && y == 64 {
            font.draw_at(
                &mut panel,
                width,
                "полноэкранном приложении",
                (12, y + 28),
                TEXT,
                true,
            );
        }
        if let Some(active) = checked {
            for j in y + 12..y + 21 {
                panel[j * width + 278..j * width + 287].fill(if active {
                    LILAC
                } else {
                    0xff50475f
                });
            }
        }
    }
    for (bytes, color) in pixels.chunks_exact_mut(4).zip(panel) {
        bytes.copy_from_slice(&color.to_ne_bytes());
    }
}
