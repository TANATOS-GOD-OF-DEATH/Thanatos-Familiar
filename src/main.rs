mod diagnostics;
use diagnostics::log;
mod sound;
use sound::Cue;
mod behavior;
mod bubble;
mod game;
mod gpu;
mod history;
mod memory;
mod music;
mod notifications;
mod phrases;
mod rhythm;
mod sprite;
use behavior::Behavior;
use game::{Command, Control};
mod config;
mod settings;
use config::{Position, Settings};
use settings::{Action, Window};
use std::os::unix::fs::FileExt;
use std::{
    fs::File,
    io,
    os::fd::{AsFd, AsRawFd, FromRawFd},
    time::{Duration, Instant},
};
use wayland_client::{
    delegate_noop,
    globals::{registry_queue_init, GlobalListContents},
    protocol::*,
    Connection, Dispatch, QueueHandle, WEnum,
};
use wayland_protocols::{wp::viewporter::client::*, xdg::xdg_output::zv1::client::*};
use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1 as shell, zwlr_layer_surface_v1 as layer,
};

type Q = QueueHandle<App>;
type Point = (i32, i32);
struct Screen {
    output: wl_output::WlOutput,
    logical: zxdg_output_v1::ZxdgOutputV1,
    layer: layer::ZwlrLayerSurfaceV1,
    retired: bool,
    configured: bool,
    logical_size: Point,

    id: u32,
    name: String,
    origin: Point,
    size: Point,
    base: wl_surface::WlSurface,
    sprite: wl_surface::WlSurface,
    sub: wl_subsurface::WlSubsurface,
    viewport: wp_viewport::WpViewport,
    visible: bool,
}
struct Frame {
    buffer: wl_buffer::WlBuffer,
    busy: bool,
}
struct App {
    compositor: wl_compositor::WlCompositor,
    screens: Vec<Screen>,
    added: Vec<(u32, u32)>,
    layout_changed: bool,
    frames: Vec<Frame>,
    file: File,
    buffer_size: Point,
    pixels: Vec<u8>,
    prefs: Settings,
    seat: wl_seat::WlSeat,
    window: Option<Window>,
    action: Option<Action>,
    moved: bool,
    behavior: Behavior,
    bubble: bubble::Bubble,
    badge: bubble::Badge,
    over_badge: bool,
    over_bubble: bool,
    previous: [u32; sprite::PIXELS],
    runs: Vec<(i32, i32, i32)>,
    current: usize,
    pos: Point,
    home: Point,
    pointer: Point,
    focus: Option<usize>,
    grab: Option<Point>,
    buttons: u32,
    folded: Option<Instant>,
    icon: Point,
    unread: bool,
    click_candidate: bool,
    menu: bool,
    auto: bool,
    notify: bool,
    dismiss_notice: bool,
    command: Option<Command>,
    dirty: bool,
    quit: bool,
}
fn buffers(
    (size, height): Point,
    shm: &wl_shm::WlShm,
    q: &Q,
) -> io::Result<(wl_buffer::WlBuffer, Vec<Frame>, File)> {
    // Rotate through three buffers and reuse them after release.
    let fd = unsafe { libc::memfd_create(c"thanatos".as_ptr(), libc::MFD_CLOEXEC) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    let file = unsafe { File::from_raw_fd(fd) };
    let bytes = size * height * 4;
    let len = 4 + bytes * 3;
    file.set_len(len as u64)?;

    let pool = shm.create_pool(file.as_fd(), len, q, ());
    let blank = pool.create_buffer(0, 1, 1, 4, wl_shm::Format::Argb8888, q, ());
    let mut frames = Vec::new();
    for i in 0..3 {
        let buffer = pool.create_buffer(
            4 + i * bytes,
            size,
            height,
            size * 4,
            wl_shm::Format::Argb8888,
            q,
            (),
        );
        frames.push(Frame {
            buffer,
            busy: false,
        });
    }
    pool.destroy();
    Ok((blank, frames, file))
}
// Never overwrite a frame while the compositor still owns its buffer.
impl Dispatch<wl_buffer::WlBuffer, ()> for App {
    fn event(
        a: &mut Self,
        b: &wl_buffer::WlBuffer,
        _: wl_buffer::Event,
        _: &(),
        _: &Connection,
        _: &Q,
    ) {
        if let Some(f) = a.frames.iter_mut().find(|f| f.buffer == *b) {
            f.busy = false;
        }
    }
}
impl App {
    fn center_icon(&self) -> Point {
        let n = self.prefs.icon_size;
        (
            self.pos.0 + (self.prefs.size - n) / 2,
            self.pos.1 + (sprite::height(self.prefs.size) - n) / 2,
        )
    }
    fn place_icon(&mut self, saved: Option<[i32; 4]>) {
        let screen = &self.screens[self.current];
        if let Some([x, y, ix, iy]) = saved {
            self.pos = screen.clamp((x, y), self.prefs.size);
            self.icon = (ix, iy);
        }
        let n = self.prefs.icon_size;
        self.icon.0 = self.icon.0.clamp(0, screen.size.0 - n);
        self.icon.1 = self.icon.1.clamp(0, screen.size.1 - n);
    }
    fn position(&self, compact: bool) -> Position {
        let icon = if self.folded.is_some() {
            self.icon
        } else {
            self.center_icon()
        };
        Position {
            output: self.screens[self.current].name.clone(),
            x: self.home.0,
            y: self.home.1,
            folded: compact.then_some([self.pos.0, self.pos.1, icon.0, icon.1]),
        }
    }
    fn extent(&self) -> Point {
        if self.menu {
            if self.folded.is_some() {
                bubble::MINI
            } else {
                bubble::MENU
            }
        } else if self.folded.is_some() {
            (self.prefs.icon_size, self.prefs.icon_size)
        } else {
            (self.prefs.size, sprite::height(self.prefs.size))
        }
    }
    fn draw_pos(&self) -> Point {
        let s = &self.screens[self.current];
        let (size, height) = self.extent();
        let pos = if self.folded.is_some() {
            self.icon
        } else {
            self.pos
        };
        (
            pos.0.min((s.size.0 - size).max(0)),
            pos.1.min((s.size.1 - height).max(0)),
        )
    }
    fn paint(
        &mut self,
        q: &Q,
        now: Instant,
        shm: &wl_shm::WlShm,
        control: &mut Control,
    ) -> io::Result<()> {
        let (size, height) = self.extent();
        if self.buffer_size != (size, height) {
            let (blank, frames, file) = buffers((size, height), shm, q)?;
            blank.destroy();
            for f in self.frames.drain(..) {
                f.buffer.destroy();
            }
            self.file = file;
            self.frames = frames;
            self.buffer_size = (size, height);
            self.previous = [0; sprite::PIXELS];
        }
        let pos = self.draw_pos();
        let scale = if self.folded.is_some() { 1 } else { size / 32 };
        let image = if self.menu {
            [1 + u32::from(self.auto) + 2 * u32::from(self.notify); sprite::PIXELS]
        } else {
            if self.folded.is_some() {
                [4 + u32::from(self.unread); sprite::PIXELS]
            } else {
                let mut pose = self.behavior.step(now, self.prefs);
                if self.bubble.deadline().is_some()
                    || self.bubble.notice.as_ref().is_some_and(|n| n.critical)
                {
                    pose.gesture = None;
                }
                let mut beat = 0.;
                if pose.state == behavior::State::Dancing
                    && self.prefs.rhythm
                    && self.prefs.music
                    && self.prefs.dance
                {
                    if let Some(player) = control
                        .music
                        .selected(self.prefs.player)
                        .filter(|p| p.playing())
                    {
                        beat = control.rhythm.motion(&player.name, self.prefs, now);
                    }
                } else {
                    control.rhythm.stop();
                }
                sprite::draw(pose, self.prefs.sparks, beat)
            }
        };
        let changed = image != self.previous;
        if !changed && !self.dirty {
            return Ok(());
        }
        let mut attach = None;
        if changed || !self.screens[self.current].visible {
            let Some((i, f)) = self.frames.iter_mut().enumerate().find(|(_, f)| !f.busy) else {
                self.dirty = true;
                return Ok(());
            };
            let stride = size as usize * 4;
            self.pixels.resize(height as usize * stride, 0);
            if self.folded.is_some() && !self.menu {
                self.pixels.shrink_to_fit();
            }
            let pixels = &mut self.pixels;
            self.runs.clear();
            if self.menu {
                bubble::menu(
                    pixels,
                    self.auto,
                    self.notify,
                    self.folded.is_some(),
                    self.prefs.tone,
                    self.prefs.chatter,
                );
                self.runs.push((0, 0, size));
            } else if self.folded.is_some() {
                sprite::icon(pixels, size, self.unread, &mut self.runs);
            } else {
                for (y, row) in image.chunks_exact(32).enumerate() {
                    let mut start = None;
                    let offset = y * scale as usize * stride;
                    for (x, pixel) in row.iter().enumerate() {
                        if *pixel != 0 {
                            start.get_or_insert(x);
                        }
                        if *pixel == 0 || x == 31 {
                            if let Some(left) = start.take() {
                                let end = x + usize::from(*pixel != 0);
                                self.runs.push((
                                    scale * left as i32,
                                    scale * y as i32,
                                    scale * (end - left) as i32,
                                ));
                            }
                        }
                        let start = offset + x * scale as usize * 4;
                        for chunk in pixels[start..start + scale as usize * 4].chunks_exact_mut(4) {
                            chunk.copy_from_slice(&pixel.to_ne_bytes());
                        }
                    }
                    for line in 1..scale as usize {
                        pixels.copy_within(offset..offset + stride, offset + line * stride);
                    }
                }
            }
            self.file
                .write_all_at(pixels, (4 + i * pixels.len()) as u64)?;
            f.busy = true;
            attach = Some(&f.buffer);
            self.previous = image;
        }
        self.dirty = false;
        for (i, s) in self.screens.iter_mut().enumerate() {
            let active = i == self.current;
            if !active && !s.visible {
                continue;
            }
            let mask = self.compositor.create_region(q, ());
            if active {
                let (x, y) = pos;
                for &(dx, dy, w) in &self.runs {
                    mask.add(x + dx, y + dy, w, if self.menu { height } else { scale });
                }
                s.sub.set_position(x, y);
                if let Some(buffer) = attach {
                    s.sprite.attach(Some(buffer), 0, 0);
                    s.sprite.damage_buffer(0, 0, size, height);
                    s.sprite.commit();
                }
            } else {
                s.sprite.attach(None, 0, 0);
                s.sprite.commit();
            }
            s.base.set_input_region(Some(&mask));
            mask.destroy();
            s.base.commit();
            s.visible = active;
        }
        Ok(())
    }
    fn motion(&mut self, x: f64, y: f64) {
        if let Some(w) = self.window.as_mut().filter(|w| w.pointer.is_some()) {
            w.pointer = Some((x as i32, y as i32));
            return;
        }
        let Some(i) = self.focus else { return };
        let (ox, oy) = self.screens[i].origin;
        self.pointer = (ox + x.floor() as i32, oy + y.floor() as i32);
        if self.folded.is_none()
            && self.prefs.petting
            && !self.menu
            && self.buttons == 0
            && self.grab.is_none()
            && i == self.current
        {
            let scale = self.prefs.size / 32;
            self.dirty |= self.behavior.stroke(
                (x as i32 - self.pos.0) / scale,
                (y as i32 - self.pos.1) / scale,
                Instant::now(),
            );
        }
        if let Some((dx, dy)) = self.grab {
            let (px, py) = self.pointer;
            if self.folded.is_none()
                && self.prefs.gestures
                && self.behavior.shake_motion(self.pointer, Instant::now())
            {
                if self.bubble.deadline().is_none() && self.bubble.notice.is_none() {
                    self.bubble.poke = Some((
                        phrases::say(self.prefs.tone, "shake"),
                        Instant::now() + Duration::from_secs(self.prefs.seconds.min(5)),
                    ));
                    self.bubble.changed = true;
                }
            }
            let origin = self.screens[self.current].origin;
            let at = self.draw_pos();
            if (px, py) != (origin.0 + at.0 + dx, origin.1 + at.1 + dy) {
                self.click_candidate = false;
            }
            for (j, s) in self.screens.iter().enumerate() {
                if !s.ready(self.prefs.size) {
                    continue;
                }
                let (x, y) = (px - s.origin.0, py - s.origin.1);
                if (0..s.size.0).contains(&x) && (0..s.size.1).contains(&y) {
                    if self.folded.is_some() {
                        let n = self.prefs.icon_size;
                        let icon = (
                            (x - dx).clamp(0, s.size.0 - n),
                            (y - dy).clamp(0, s.size.1 - n),
                        );
                        if self.current != j || self.icon != icon {
                            self.current = j;
                            self.icon = icon;
                            self.moved = true;
                            self.dirty = true;
                            let size = self.prefs.size;
                            self.pos = s.clamp(
                                (
                                    icon.0 + (n - size) / 2,
                                    icon.1 + (n - sprite::height(size)) / 2,
                                ),
                                size,
                            );
                        }
                        break;
                    }
                    let pos = (
                        (x - dx).clamp(0, s.size.0 - self.prefs.size),
                        (y - dy).clamp(0, (s.size.1 - sprite::height(self.prefs.size)).max(0)),
                    );
                    self.moved |= self.current != j || self.pos != pos;
                    self.dirty |= self.current != j || self.pos != pos;
                    self.current = j;
                    self.pos = pos;
                    break;
                }
            }
        }
    }
    fn button(&mut self, button: u32, pressed: bool) {
        if !pressed {
            if button == 0x110 && self.grab.take().is_some() {
                if self.folded.is_some() {
                    if self.click_candidate && !self.moved {
                        self.command = Some(Command::Restore);
                    }
                    return;
                }
                let now = Instant::now();
                if self.moved && self.prefs.snap {
                    let (w, h) = self.screens[self.current].size;
                    let size = self.prefs.size;
                    let snap = |p: i32, end: i32| {
                        if p.min(end - p) <= 20 {
                            if p <= end - p {
                                0
                            } else {
                                end.max(0)
                            }
                        } else {
                            p
                        }
                    };
                    self.pos = (
                        snap(self.pos.0, w - size),
                        snap(self.pos.1, h - sprite::height(size)),
                    );
                    self.dirty = true;
                }
                let line = if !self.click_candidate && self.moved && self.prefs.gestures {
                    self.behavior
                        .release_drag(now)
                        .map(|_| phrases::say(self.prefs.tone, "drag"))
                } else {
                    self.behavior.interact(now, false);
                    if self.click_candidate {
                        self.behavior
                            .click(now)
                            .map(|_| phrases::say(self.prefs.tone, "pokes"))
                    } else {
                        None
                    }
                };
                if let Some(line) = line {
                    self.bubble.poke =
                        Some((line, now + Duration::from_secs(self.prefs.seconds.min(5))));
                    self.bubble.changed = true;
                }
            }
            return;
        }
        if self.over_badge {
            if button == 0x110 {
                self.action = Some(Action::Archive);
            }
            return;
        }
        if self.over_bubble {
            self.dismiss_notice = self.bubble.notice.is_some();
            self.bubble.dismiss();
            return;
        }
        if self.focus != Some(self.current) {
            return;
        }
        let (ox, oy) = self.screens[self.current].origin;
        let pos = self.draw_pos();
        let offset = (self.pointer.0 - ox - pos.0, self.pointer.1 - oy - pos.1);
        if self.folded.is_some() {
            match button {
                0x111 if self.grab.is_none() => {
                    self.menu = !self.menu;
                    self.dirty = true;
                }
                0x110 if self.menu => {
                    if (0..bubble::MINI.0).contains(&offset.0) {
                        match offset.1 {
                            0..=31 => self.command = Some(Command::Restore),
                            32..=63 => self.action = Some(Action::Archive),
                            64..=95 => self.action = Some(Action::Timer),
                            96..=127 => self.action = Some(Action::Open),
                            128..=159 => self.command = Some(Command::On),
                            160..=215 => {
                                log("exit from icon menu");
                                self.quit = true;
                            }
                            _ => {}
                        }
                    }
                    self.menu = false;
                    self.dirty = true;
                }
                0x110 => {
                    self.click_candidate = true;
                    self.grab = Some(offset);
                }
                _ => {}
            }
            return;
        }
        match button {
            0x111 if self.grab.is_none() => self.menu = !self.menu,
            0x110 if self.menu => {
                match offset.1 {
                    0..=31 => self.action = Some(Action::Open),
                    32..=63 => self.command = Some(Command::On),
                    64..=119 => {
                        self.command = Some(if self.auto {
                            Command::AutoOff
                        } else {
                            Command::AutoOn
                        })
                    }
                    120..=151 => self.command = Some(Command::Notifications),
                    152..=183 => self.action = Some(Action::Music),
                    184..=215 => self.action = Some(Action::Archive),
                    216..=247 => self.action = Some(Action::Timer),
                    248..=279 => self.action = Some(Action::Status),
                    280..=349 => self.command = Some(Command::Minimize),
                    350..=405 if (0..bubble::MENU.0).contains(&offset.0) => {
                        log("exit from menu");
                        self.quit = true;
                    }
                    _ => {}
                }
                self.menu = false;
            }
            0x110 => {
                self.click_candidate = true;
                self.grab = Some(offset);
            }
            _ => return,
        }
        let now = Instant::now();
        self.behavior.interact(now, self.grab.is_some());
        if self.grab.is_some() {
            self.behavior.start_grab(self.pointer, now);
        }
    }
}
impl Dispatch<wl_pointer::WlPointer, ()> for App {
    fn event(
        a: &mut Self,
        _: &wl_pointer::WlPointer,
        e: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &Q,
    ) {
        use wl_pointer::Event::*;
        if matches!(
            e,
            Enter { .. } | Motion { .. } | Button { .. } | Axis { .. }
        ) {
            a.behavior.stop_walk(Instant::now());
        }
        match e {
            Enter {
                surface,
                surface_x,
                surface_y,
                ..
            } => {
                if let Some(w) = &mut a.window {
                    w.pointer =
                        (w.surface == surface).then_some((surface_x as i32, surface_y as i32));
                }
                a.over_badge = a.badge.owns(&surface);
                a.over_bubble = a.bubble.owns(&surface);
                a.focus = a.screens.iter().position(|s| s.base == surface);
                a.motion(surface_x, surface_y);
            }
            Leave { .. } => {
                a.behavior.stop_stroke();
                a.buttons = 0;
                if let Some(w) = &mut a.window {
                    w.pointer = None;
                }
                a.over_badge = false;
                a.over_bubble = false;
                a.focus = None;
                a.click_candidate = false;
                a.button(0x110, false);
            }
            Motion {
                surface_x,
                surface_y,
                ..
            } => a.motion(surface_x, surface_y),
            Axis {
                axis: WEnum::Value(wl_pointer::Axis::VerticalScroll),
                value,
                ..
            } if value != 0. => {
                if let Some(w) = a
                    .window
                    .as_mut()
                    .filter(|w| w.pointer.is_some() && w.status.is_some())
                {
                    w.dirty |= w.status.as_mut().unwrap().scroll(value.signum() as i32);
                } else if let Some(w) = a
                    .window
                    .as_mut()
                    .filter(|w| w.pointer.is_some() && (w.archive || w.page == 7))
                {
                    w.dirty |= w.view.scroll(value.signum() as i32);
                } else if a.folded.is_none()
                    && a.prefs.wheel
                    && !a.menu
                    && a.grab.is_none()
                    && a.focus == Some(a.current)
                {
                    // The base surface accepts input only on the opaque sprite runs.
                    let mut cfg = match a.action {
                        Some(Action::Set(s)) => s,
                        None => a.prefs,
                        _ => return,
                    };
                    let sizes = config::SIZES;
                    let i = sizes.partition_point(|&v| v < cfg.size);
                    let j = if value < 0. {
                        (i + 1).min(sizes.len() - 1)
                    } else {
                        i.saturating_sub(1)
                    };
                    if i != j {
                        cfg.size = sizes[j];
                        a.action = Some(Action::Set(cfg));
                    }
                }
            }
            Button {
                button,
                serial,
                state: WEnum::Value(state),
                ..
            } => {
                a.behavior.stop_stroke();
                if state == wl_pointer::ButtonState::Pressed {
                    a.buttons = a.buttons.saturating_add(1);
                } else {
                    a.buttons = a.buttons.saturating_sub(1);
                }
                if let Some(w) = &a.window {
                    if let Some(pt) = w.pointer {
                        if state == wl_pointer::ButtonState::Pressed && button == 0x110 {
                            a.action = w.action(pt);
                            if a.action.is_none() && pt.1 < 62 {
                                w.top._move(&a.seat, serial);
                            }
                        }
                        return;
                    }
                }
                a.button(button, state == wl_pointer::ButtonState::Pressed)
            }
            _ => {}
        }
    }
}
impl Dispatch<wl_seat::WlSeat, ()> for App {
    fn event(
        _: &mut Self,
        seat: &wl_seat::WlSeat,
        e: wl_seat::Event,
        _: &(),
        _: &Connection,
        q: &Q,
    ) {
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(c),
        } = e
        {
            if c.contains(wl_seat::Capability::Pointer) {
                seat.get_pointer(q, ());
            }
        }
    }
}
impl Dispatch<layer::ZwlrLayerSurfaceV1, usize> for App {
    fn event(
        a: &mut Self,
        l: &layer::ZwlrLayerSurfaceV1,
        e: layer::Event,
        &i: &usize,
        _: &Connection,
        _: &Q,
    ) {
        match e {
            layer::Event::Configure {
                serial,
                width,
                height,
            } => {
                l.ack_configure(serial);
                let Some(s) = a.screens.iter_mut().find(|s| s.id == i as u32) else {
                    return;
                };
                let size = (
                    if width == 0 {
                        s.logical_size.0
                    } else {
                        width as i32
                    },
                    if height == 0 {
                        s.logical_size.1
                    } else {
                        height as i32
                    },
                );
                if size != s.size || !s.configured {
                    s.size = size;
                    s.configured = true;
                    a.layout_changed = true;
                    log(&format!("output {} configured {}x{}", s.id, size.0, size.1));
                }
            }
            layer::Event::Closed => {
                log(&format!("layer closed on output {i}"));
                a.retire(i as u32);
            }
            _ => {}
        }
    }
}
impl Dispatch<zxdg_output_v1::ZxdgOutputV1, usize> for App {
    fn event(
        a: &mut Self,
        _: &zxdg_output_v1::ZxdgOutputV1,
        e: zxdg_output_v1::Event,
        &i: &usize,
        _: &Connection,
        _: &Q,
    ) {
        let Some(s) = a.screens.iter_mut().find(|s| s.id == i as u32) else {
            return;
        };
        match e {
            zxdg_output_v1::Event::LogicalPosition { x, y } => {
                if s.origin != (x, y) {
                    s.origin = (x, y);
                    a.layout_changed = true;
                }
            }
            zxdg_output_v1::Event::LogicalSize { width, height } => {
                s.logical_size = (width, height);
                if s.configured && (s.size.0 == 0 || s.size.1 == 0) {
                    s.size = s.logical_size;
                    a.layout_changed = true;
                }
            }
            zxdg_output_v1::Event::Name { name } => s.name = name,
            _ => {}
        }
    }
}
impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for App {
    fn event(
        a: &mut Self,
        _: &wl_registry::WlRegistry,
        e: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &Q,
    ) {
        match e {
            wl_registry::Event::GlobalRemove { name } => {
                a.added.retain(|(id, _)| *id != name);
                if a.screens.iter().any(|s| s.id == name) {
                    log(&format!("output {name} removed"));
                    a.retire(name);
                }
            }
            wl_registry::Event::Global {
                name,
                interface,
                version,
            } if interface == "wl_output" => a.added.push((name, version)),
            _ => {}
        }
    }
}
impl Screen {
    fn ready(&self, size: i32) -> bool {
        !self.retired
            && self.configured
            && self.size.0 >= size
            && self.size.1 >= sprite::height(size)
    }
    fn clamp(&self, p: Point, size: i32) -> Point {
        (
            p.0.clamp(0, (self.size.0 - size).max(0)),
            p.1.clamp(0, (self.size.1 - sprite::height(size)).max(0)),
        )
    }
    fn destroy(self) {
        self.layer.destroy();
        self.logical.destroy();
        self.sub.destroy();
        self.sprite.destroy();
        self.viewport.destroy();
        self.base.destroy();
        if wayland_client::Proxy::version(&self.output) >= 3 {
            self.output.release();
        }
    }
}
impl App {
    fn retire(&mut self, id: u32) {
        if let Some(s) = self.screens.iter_mut().find(|s| s.id == id) {
            s.retired = true;
            self.layout_changed = true;
        }
    }
    fn primary(&self) -> Option<usize> {
        self.screens
            .iter()
            .enumerate()
            .filter(|(_, s)| s.ready(self.prefs.size))
            .min_by_key(|(_, s)| {
                (
                    s.origin != (0, 0),
                    std::cmp::Reverse(i64::from(s.size.0) * i64::from(s.size.1)),
                )
            })
            .map(|(i, _)| i)
    }
    fn reset_pointer(&mut self) {
        self.focus = None;
        self.grab = None;
        self.buttons = 0;
        self.menu = false;
        self.over_badge = false;
        self.over_bubble = false;
        self.click_candidate = false;
        self.behavior.stop_stroke();
        self.behavior.schedule_walk(Instant::now());
        self.dirty = true;
    }
}
macro_rules! ignore {($($t:ty),*)=>{$(delegate_noop!(App: ignore $t);)*}}
ignore!(
    wl_compositor::WlCompositor,
    wl_output::WlOutput,
    wl_region::WlRegion,
    wl_surface::WlSurface,
    wl_shm::WlShm,
    wl_shm_pool::WlShmPool,
    wl_subcompositor::WlSubcompositor,
    wl_subsurface::WlSubsurface,
    wp_viewporter::WpViewporter,
    wp_viewport::WpViewport,
    shell::ZwlrLayerShellV1,
    zxdg_output_manager_v1::ZxdgOutputManagerV1
);
fn timeout(deadline: Option<Instant>) -> i32 {
    deadline.map_or(-1, |t| {
        t.saturating_duration_since(Instant::now())
            .as_nanos()
            .div_ceil(1_000_000)
            .min(i32::MAX as u128) as i32
    })
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::args_os().len() == 2
        && std::env::args_os()
            .nth(1)
            .is_some_and(|a| a == "--gpu-worker")
    {
        return gpu::run().map_err(Into::into);
    }
    diagnostics::install();
    if std::env::args_os().len() > 1 {
        return Control::start().map(|_| ());
    }
    diagnostics::independent_launch()?;
    let Some(control) = Control::start()? else {
        return Ok(());
    };
    log(concat!("start v", env!("CARGO_PKG_VERSION")));
    let result = run(control);
    match &result {
        Ok(()) => log("normal exit"),
        Err(e) => {
            let reason = if let Some(io) = e.downcast_ref::<io::Error>() {
                format!("I/O {:?}", io.kind())
            } else if e.is::<wayland_client::DispatchError>() {
                "Wayland dispatch".into()
            } else if e.is::<wayland_client::backend::WaylandError>() {
                "Wayland transport".into()
            } else if e.is::<wayland_client::ConnectError>() {
                "Wayland connection".into()
            } else {
                "startup or display initialization".into()
            };
            log(&format!("fatal: {reason}"));
        }
    }
    result
}
fn run(mut control: Control) -> Result<(), Box<dyn std::error::Error>> {
    phrases::reload();
    let mut first = true;
    loop {
        while control.hidden() {
            if control.stopping {
                return Ok(());
            }
            if !control.cfg.collect && control.inbox.enabled() {
                control.listener();
            }
            if control.timer.is_some_and(|end| Instant::now() >= end) {
                control.timer = None;
                control.inbox.play(Cue::Timer, control.cfg, false);
                if control.inbox.delivery_allowed()
                    && notifications::timer_done(control.cfg.tone).is_err()
                {
                    log("timer delivery failed");
                    eprintln!("Не удалось доставить уведомление таймера");
                }
            }
            control.wait(
                &mut libc::pollfd {
                    fd: -1,
                    events: 0,
                    revents: 0,
                },
                timeout(control.timer),
                -1,
            )?;
        }
        control.listener();
        control.inbox.resume();
        log("visible");
        let again = visible(&mut control, std::mem::take(&mut first))?;
        control.inbox.history.finish_view();
        if !again {
            return Ok(());
        }
        log("hidden");
        control.rhythm.stop();
        control.music.configure(false);
        control.inbox.hide();
        // Return unused UI heap pages once, before the indefinite wait.
        #[cfg(target_env = "gnu")]
        unsafe {
            libc::malloc_trim(0);
        }
    }
}

// All graphical objects belong to this connection. Disconnecting releases
// them together without ever writing to storage still used by Wayland.
fn visible(control: &mut Control, first: bool) -> Result<bool, Box<dyn std::error::Error>> {
    let conn = Connection::connect_to_env()?;
    let (globals, mut events) = registry_queue_init::<App>(&conn)?;
    let q = &events.handle();
    let compositor: wl_compositor::WlCompositor = globals.bind(q, 4..=4, ())?;
    let subs: wl_subcompositor::WlSubcompositor = globals.bind(q, 1..=1, ())?;
    let views: wp_viewporter::WpViewporter = globals.bind(q, 1..=1, ())?;
    let outputs: zxdg_output_manager_v1::ZxdgOutputManagerV1 = globals.bind(q, 2..=2, ())?;
    let layers: shell::ZwlrLayerShellV1 = globals
        .bind(q, 1..=4, ())
        .map_err(|_| "Layer Shell недоступен")?;
    let seat: wl_seat::WlSeat = globals.bind(q, 1..=5, ())?;
    let shm = globals.bind(q, 1..=1, ())?;
    let (blank, frames, file) = buffers((1, 1), &shm, q)?;
    let mut screens = Vec::new();
    let add_output = |screens: &mut Vec<Screen>, id: u32, version: u32| {
        // Use the registry ID as callback data. Vector indices change on hot-unplug.
        if screens.iter().any(|s| s.id == id) {
            return;
        }
        log(&format!("output {id} connected"));
        let empty = compositor.create_region(q, ());
        let i = id as usize;
        let out: wl_output::WlOutput = globals.registry().bind(id, version.min(3), q, ());
        let logical = outputs.get_xdg_output(&out, q, i);
        let base = compositor.create_surface(q, ());
        let viewport = views.get_viewport(&base, q, ());
        let l = layers.get_layer_surface(
            &base,
            Some(&out),
            shell::Layer::Overlay,
            "thanatos-familiar".into(),
            q,
            i,
        );
        l.set_anchor(layer::Anchor::all());
        l.set_size(0, 0);
        l.set_exclusive_zone(-1);
        base.set_input_region(Some(&empty));
        base.commit();
        let sprite = compositor.create_surface(q, ());
        sprite.set_input_region(Some(&empty));
        let sub = subs.get_subsurface(&sprite, &base, q, ());
        screens.push(Screen {
            output: out,
            logical,
            layer: l,
            configured: false,
            retired: false,
            logical_size: (0, 0),
            id,
            name: String::new(),
            origin: (0, 0),
            size: (0, 0),
            base,
            sprite,
            sub,
            viewport,
            visible: false,
        });

        empty.destroy();
    };
    for g in globals
        .contents()
        .clone_list()
        .into_iter()
        .filter(|g| g.interface == "wl_output")
    {
        add_output(&mut screens, g.name, g.version);
    }
    let bubbles = bubble::Factory {
        compositor: compositor.clone(),
        subs: subs.clone(),
        views: views.clone(),
        shm,
    };
    let mut app = App {
        screens,
        added: vec![],
        layout_changed: true,
        compositor: compositor.clone(),
        frames,
        file,
        buffer_size: (1, 1),
        pixels: Vec::new(),
        prefs: control.cfg,
        seat,
        window: None,
        action: None,
        moved: false,
        previous: [0; sprite::PIXELS],
        runs: Vec::new(),
        behavior: Behavior::new(Instant::now()),
        bubble: Default::default(),
        badge: Default::default(),
        over_badge: false,
        over_bubble: false,
        current: 0,
        pos: (0, 0),
        home: (0, 0),
        pointer: (0, 0),
        focus: None,
        grab: None,
        buttons: 0,
        folded: None,
        icon: (0, 0),
        unread: false,
        click_candidate: false,
        menu: false,
        auto: control.cfg.auto,
        notify: control.inbox.enabled(),
        dismiss_notice: false,
        command: None,
        dirty: true,
        quit: false,
    };
    app.bubble.cfg = control.cfg;
    events.roundtrip(&mut app)?;
    let mut placed = false;
    let mut retry_layers = false;
    let mut next = Instant::now();
    let mut check = next;
    let mut monitor = memory::Monitor::default();
    if first {
        app.behavior.cue = Some("start");
    }
    let mut info = String::with_capacity(4096);
    let mut last_layout = None;
    let mut playing = false;

    loop {
        events.dispatch_pending(&mut app)?;
        if app.quit || control.stopping {
            break;
        }
        if control.recall && !retry_layers && app.primary().is_none() {
            retry_layers = true;
            for g in globals
                .contents()
                .clone_list()
                .into_iter()
                .filter(|g| g.interface == "wl_output")
            {
                add_output(&mut app.screens, g.name, g.version);
            }
        }
        for (id, version) in std::mem::take(&mut app.added) {
            add_output(&mut app.screens, id, version);
        }
        if app.layout_changed {
            app.layout_changed = false;
            let old = app.screens.get(app.current).map(|s| s.id);
            app.bubble.detach();
            app.badge = Default::default();
            last_layout = None;
            if app.grab.is_some() {
                app.behavior.interact(Instant::now(), false);
            }
            app.reset_pointer();
            for i in (0..app.screens.len()).rev() {
                if app.screens[i].retired {
                    app.screens.remove(i).destroy();
                }
            }
            for s in &mut app.screens {
                if s.configured && s.size.0 > 0 && s.size.1 > 0 {
                    s.viewport.set_destination(s.size.0, s.size.1);
                    s.base.attach(Some(&blank), 0, 0);
                    s.base.damage_buffer(0, 0, 1, 1);
                    s.base.commit();
                }
            }
            if let Some(fallback) = app.primary() {
                let size = app.prefs.size;
                let chosen = app.screens.iter().position(|s| {
                    s.ready(size)
                        && if placed {
                            Some(s.id) == old
                        } else {
                            s.name == control.place.output
                        }
                });
                app.current = chosen.unwrap_or(fallback);
                let s = &app.screens[app.current];
                if !placed {
                    let saved = if chosen.is_some() {
                        (control.place.x, control.place.y)
                    } else {
                        (s.size.0 - size - 80, s.size.1 - size - 100)
                    };
                    app.home = s.clamp(saved, size);
                    app.pos = control
                        .away
                        .take()
                        .filter(|p| p.output == s.name)
                        .map_or(app.home, |p| s.clamp((p.x, p.y), size));
                } else {
                    app.home = s.clamp(app.home, size);
                    app.pos = s.clamp(app.pos, size);
                }
                let output = s.name.clone();
                let restore = !placed && chosen.is_some() && control.cfg.compact;
                if app.folded.is_some() {
                    if !placed {
                        app.icon = app.center_icon();
                    }
                    app.place_icon(if restore { control.place.folded } else { None });
                }
                placed = true;
                if !app.screens.iter().any(|candidate| !candidate.configured)
                    && !control.place.output.is_empty()
                    && (output != control.place.output
                        || app.home != (control.place.x, control.place.y))
                {
                    control.place = app.position(control.cfg.compact);
                    control.save();
                }
                next = Instant::now();
            } else {
                log("waiting for usable output");
                control.rhythm.stop();
                app.window = None;
                control.inbox.history.finish_view();
                app.action = None;
                app.current = 0;
                placed = false;
            }
        }
        if !placed {
            if control.hidden() {
                return Ok(true);
            }
            if control.timer.is_some_and(|t| Instant::now() >= t) {
                control.timer = None;
                control.inbox.play(Cue::Timer, control.cfg, false);
                if control.inbox.delivery_allowed()
                    && notifications::timer_done(control.cfg.tone).is_err()
                {
                    log("timer delivery failed");
                }
            }
            poll_display(&conn, &events, control, control.timer, -1)?;
            continue;
        }
        if std::mem::take(&mut control.recall) {
            retry_layers = false;
            app.reset_pointer();
            app.current = app.primary().unwrap_or(app.current);
            let (w, h) = app.screens[app.current].size;
            let size = app.prefs.size;
            app.pos = ((w - size) / 2, (h - sprite::height(size)) / 2);
            app.home = app.pos;
            app.moved = true;
            app.behavior.interact(Instant::now(), false);
            next = Instant::now();
            log("recall centered");
        }
        if let Some(cmd) = app.command.take() {
            if matches!(cmd, Command::Minimize) {
                control.place = app.position(true);
            }
            control.apply(cmd);
        }
        let mut redraw = false;
        if let Some(action) = app.action.take() {
            redraw = true;
            match action {
                Action::Log(op) => {
                    if let Some(w) = &mut app.window {
                        redraw = w.view.apply(op, control);
                    }
                }
                Action::Start(seconds) => {
                    if control.timer.is_none() && seconds > 0 {
                        control.timer = Some(Instant::now() + Duration::from_secs(seconds));
                    }
                }
                Action::Cancel => control.timer = None,
                Action::Adjust(seconds) => {
                    if let Some(w) = &mut app.window {
                        w.custom = seconds;
                    }
                }
                Action::Autostart(enabled) => {
                    if let Some(w) = &mut app.window {
                        w.startup_error = config::set_autostart(enabled).is_err();
                    }
                }
                Action::Open | Action::Music | Action::Archive | Action::Timer | Action::Status => {
                    let status = matches!(action, Action::Status);
                    let timer = matches!(action, Action::Timer);
                    let archive = matches!(action, Action::Archive);
                    let panel = matches!(action, Action::Music);
                    if app.window.as_ref().is_none_or(|w| {
                        w.panel != panel
                            || w.archive != archive
                            || w.timer != timer
                            || w.status.is_some() != status
                    }) {
                        let from_music = app.window.as_ref().is_some_and(|w| w.panel);
                        let mut window = Window::new(
                            &app.compositor,
                            globals.bind(q, 1..=1, ())?,
                            q,
                            panel,
                            timer,
                        );
                        if status {
                            window.status = Some(Box::new(settings::Status::new()));
                            window.top.set_title("Состояние ПК".into());
                        } else if archive {
                            window.archive = true;
                            window.top.set_title("Загробная канцелярия".into());
                            window.keyboard = Some(settings::Keyboard::new(&app.seat, q));
                            window.view.remark = control.inbox.history.remark(control.cfg.tone);
                        } else if from_music && !timer {
                            window.page = 5;
                        }
                        app.window = Some(window);
                    }
                }
                Action::PlayerVolume(up) => control.music.adjust_volume(control.cfg.player, up),
                Action::Transport(i) => control.music.command(control.cfg.player, i),
                Action::Close => {
                    app.window = None;
                    #[cfg(target_env = "gnu")]
                    unsafe {
                        libc::malloc_trim(0);
                    }
                }
                Action::Page(page) => {
                    if let Some(w) = &mut app.window {
                        w.page = page;
                        w.view = Default::default();
                    }
                }
                Action::Set(cfg) => control.update(cfg),
                Action::Reset => {
                    if let Some(w) = &mut app.window {
                        w.startup_error = config::set_autostart(false).is_err();
                    }
                    control.inbox.history.excluded.clear();
                    control.update(Settings::default());
                }
                Action::DiskEdit(i) => {
                    if let Some(w) = &mut app.window {
                        if let Some(s) = &mut w.status {
                            s.edit(i);
                            if w.keyboard.is_none() {
                                w.keyboard = Some(settings::Keyboard::new(&app.seat, q));
                            }
                        }
                    }
                }
                Action::DiskSave | Action::DiskCancel => {
                    if let Some(s) = app.window.as_mut().and_then(|w| w.status.as_mut()) {
                        s.input(
                            if matches!(action, Action::DiskSave) {
                                28
                            } else {
                                1
                            },
                            None,
                        );
                    }
                }
                Action::Reload => {
                    let count = phrases::reload();
                    if let Some(w) = &mut app.window {
                        w.loaded = Some(count);
                    }
                }
                Action::TestRam => {
                    app.bubble
                        .test_ram(Instant::now(), &mut control.inbox.history);
                    if app.folded.is_some() {
                        app.bubble.dismiss();
                    }
                }
                Action::Preview(cue) => control.inbox.play(cue, control.cfg, true),
                Action::TestMail => control.inbox.test(Instant::now()),
            }
        }
        let resized = app.prefs.size != control.cfg.size;
        if app.prefs != control.cfg {
            let old = app.prefs;
            let cfg = control.cfg;
            if old.size != cfg.size {
                let (w, h) = app.screens[app.current].size;
                let resize = |(x, y): Point| {
                    (
                        (x + (old.size - cfg.size) / 2).clamp(0, (w - cfg.size).max(0)),
                        (y + (sprite::height(old.size) - sprite::height(cfg.size)) / 2)
                            .clamp(0, (h - sprite::height(cfg.size)).max(0)),
                    )
                };
                app.pos = resize(app.pos);
                app.home = resize(app.home);
                app.bubble.changed = true;
            }
            if resized && !app.screens[app.current].ready(cfg.size) {
                app.layout_changed = true;
            }
            if old.icon_size != cfg.icon_size && app.folded.is_some() {
                let (w, h) = app.screens[app.current].size;
                let delta = (old.icon_size - cfg.icon_size) / 2;
                app.icon = (
                    (app.icon.0 + delta).clamp(0, w - cfg.icon_size),
                    (app.icon.1 + delta).clamp(0, h - cfg.icon_size),
                );
            }
            if old.flight != cfg.flight {
                app.pos = Behavior::constrain(app.pos, app.home, cfg.flight);
            }
            if old.flight != cfg.flight
                || old.size != cfg.size
                || old.wander != cfg.wander
                || old.radius != cfg.radius
                || old.return_home != cfg.return_home
            {
                app.behavior.schedule_walk(Instant::now());
            }
            if old.size != cfg.size || old.petting != cfg.petting {
                app.behavior.stop_stroke();
            }
            if old.sleep != cfg.sleep
                || old.cycle != cfg.cycle
                || old.nap_min != cfg.nap_min
                || old.nap_max != cfg.nap_max
                || old.awake_min != cfg.awake_min
                || old.awake_max != cfg.awake_max
            {
                app.behavior.interact(Instant::now(), false);
            }
            if old.thresholds() != cfg.thresholds() || old.interval != cfg.interval {
                monitor = memory::Monitor::default();
                check = Instant::now();
                app.bubble.dismiss();
            }
            app.auto = cfg.auto;
            app.notify = control.inbox.enabled();
            if old.tone != cfg.tone {
                app.bubble.retone(cfg.tone);
                control.inbox.refresh_intro();
            }
            app.bubble.cfg = cfg;
            app.prefs = cfg;
            app.dirty = true;
            redraw = true;
            next = Instant::now();
        }
        control.output.clone_from(&app.screens[app.current].name);
        if (app.moved || resized) && (app.grab.is_none() || control.hidden()) {
            if app.moved {
                app.home = app.pos;
            }
            app.moved = false;
            control.place = app.position(control.cfg.compact);
            control.save();
        }
        if app.layout_changed {
            continue;
        }
        if control.hidden() {
            control.away = (app.pos != app.home).then(|| Position {
                folded: None,
                output: app.screens[app.current].name.clone(),
                x: app.pos.0,
                y: app.pos.1,
            });
            return Ok(true);
        }
        let compact = control.compact();
        let changing_mode = compact != app.folded.is_some();
        if changing_mode {
            let now = Instant::now();
            app.window = None;
            app.action = None;
            let focus = app.focus;
            app.reset_pointer();
            app.focus = focus;
            app.bubble.detach();
            app.bubble.dismiss();
            app.bubble.notice = None;
            app.badge = Default::default();
            app.dismiss_notice = false;
            control.inbox.clear_delivery();
            control.rhythm.stop();
            playing = false;
            if compact {
                app.folded = Some(now);
                app.icon = app.center_icon();
                if control.cfg.compact && control.place.output == app.screens[app.current].name {
                    app.place_icon(control.place.folded);
                }
                log("compact");
            } else if let Some(since) = app.folded.take() {
                app.behavior.resume_icon(since, now);
                app.behavior.cue = Some("expand");
                log("expanded");
            }
            next = now;
            last_layout = None;
            redraw = true;
        }
        if compact && control.cfg.compact && app.grab.is_none() {
            let snapshot = app.position(true);
            if snapshot != control.place {
                control.place = snapshot;
                control.save();
            }
        }
        control.music.configure(control.cfg.music && !compact);

        let changed = std::mem::take(&mut control.music.dirty);
        if !compact && (changed || redraw) {
            playing = control
                .music
                .selected(control.cfg.player)
                .is_some_and(|p| p.playing());
            app.behavior.music(playing, control.cfg, Instant::now());
        }
        if !compact && (!app.behavior.dancing() || !control.cfg.rhythm || !playing || app.menu) {
            control.rhythm.stop();
        }
        if std::mem::take(&mut app.dismiss_notice) {
            control.inbox.dismiss();
        }
        let tick = Duration::from_nanos(1_000_000_000 / control.cfg.fps);
        let monitoring = control.cfg.ram || control.cfg.swap;
        let now = Instant::now();
        if monitoring && now >= check {
            use std::io::Read;
            info.clear();
            if File::open("/proc/meminfo")
                .and_then(|mut f| f.read_to_string(&mut info))
                .is_err()
            {
                info.clear();
            }
            let alerts = monitor.check(&info, control.cfg);
            if alerts.iter().flatten().any(|a| a.critical) {
                control.inbox.play(Cue::Memory, control.cfg, false);
                if !compact && app.grab.is_none() {
                    app.behavior.interact(now, false);
                }
            }
            app.bubble.update(alerts, now, &mut control.inbox.history);
            if compact {
                if control.inbox.delivery_allowed() {
                    for (header, phrase) in app.bubble.critical_messages() {
                        if notifications::desktop(header, phrase, true).is_err() {
                            log("memory notification failed");
                        }
                    }
                }
                app.bubble.dismiss();
            }
            check += Duration::from_secs(control.cfg.interval);
            if check <= now {
                check = now + Duration::from_secs(control.cfg.interval);
            }
        } else if app.bubble.deadline().is_some_and(|t| now >= t) {
            app.bubble
                .update([None, None], now, &mut control.inbox.history);
        }
        if control.timer.is_some_and(|end| now >= end) {
            control.timer = None;
            if !compact && app.grab.is_none() {
                app.behavior.interact(now, false);
            }
            control.inbox.play(Cue::Timer, control.cfg, false);
            if compact {
                if control.inbox.delivery_allowed()
                    && notifications::timer_done(control.cfg.tone).is_err()
                {
                    log("timer delivery failed");
                }
            } else {
                app.bubble.timer_done(now);
            }
        }
        if !app.window.as_ref().is_some_and(|w| w.archive) {
            control.inbox.history.finish_view();
        }
        let mut status_tick = None;
        let mut gpu_fd = -1;
        let mut timer_tick = control.timer;
        let h = &mut control.inbox.history;
        let changed_history = std::mem::take(&mut h.dirty);
        if !h.unlocked
            && app
                .window
                .as_ref()
                .is_some_and(|w| w.archive || w.page == 7)
            && changed_history
        {
            app.window = None;
        }
        if let Some(w) = &mut app.window {
            if let Some(status) = &mut w.status {
                w.dirty |= status.update(now);
                status_tick = Some(status.deadline());
                gpu_fd = status.gpu_fd();
            }
            if w.timer {
                let seconds = control.timer.map_or(0, |end| {
                    end.saturating_duration_since(now)
                        .as_nanos()
                        .div_ceil(1_000_000_000) as u64
                });
                w.dirty |= seconds != w.remaining;
                w.remaining = seconds;
                if let Some(end) = control.timer {
                    timer_tick = Some(end - Duration::from_secs(seconds - 1));
                }
            }
            w.dirty |= redraw
                || (changed && (w.panel || w.page == 5))
                || (changed_history && (w.archive || w.page == 7));
            w.render(&bubbles.shm, q, control)?;
        }
        if compact {
            control.inbox.compact_delivery(control.cfg);
            let h = &control.inbox.history;
            let unread = control.cfg.badge && h.unlocked && h.unread > 0;
            if unread != app.unread {
                app.unread = unread;
                if !app.menu {
                    app.dirty = true;
                }
            }
            if app.dirty {
                app.paint(q, now, &bubbles.shm, control)?;
            }
            // Return pages left behind by the menu, large sprites and audio capture.
            #[cfg(target_env = "gnu")]
            if changing_mode {
                unsafe {
                    libc::malloc_trim(0);
                }
            }
            // No animation, movement, wake or decorative deadlines in icon mode.
            let deadline = [status_tick, timer_tick, monitoring.then_some(check)]
                .into_iter()
                .flatten()
                .min();
            poll_display(&conn, &events, control, deadline, gpu_fd)?;
            continue;
        }
        if control.inbox.present(&mut app.bubble, now)
            && control.cfg.wake
            && app.grab.is_none()
            && app.behavior.asleep()
        {
            app.behavior.interact(now, false);
        }
        let wake_line = app.behavior.auto_wake(now, control.cfg);
        if now >= next && (app.behavior.needs_animation() || app.dirty) {
            if app.menu
                || app.grab.is_some()
                || app.buttons != 0
                || app.focus.is_some()
                || app.over_badge
                || app.over_bubble
                || app.bubble.deadline().is_some()
                || app.bubble.notice.as_ref().is_some_and(|n| n.critical)
            {
                app.behavior.stop_walk(now);
            } else {
                let (w, h) = app.screens[app.current].size;
                let size = app.prefs.size;
                let pos = app.behavior.walk(
                    now,
                    app.prefs,
                    app.pos,
                    app.home,
                    ((w - size).max(0), (h - sprite::height(size)).max(0)),
                );
                app.dirty |= pos != app.pos;
                app.pos = pos;
            }
            app.paint(q, now, &bubbles.shm, control)?;
            next += tick;
            if next <= now {
                next = now + tick;
            }
        }
        if app.bubble.poke.as_ref().is_some_and(|(_, end)| {
            now >= *end
                || app.menu
                || app.bubble.deadline().is_some()
                || app.bubble.notice.is_some()
        }) {
            app.bubble.poke = None;
            app.bubble.changed = true;
        }
        let free = app.bubble.poke.is_none()
            && app.behavior.awake_for_chat()
            && app.grab.is_none()
            && !app.menu
            && app.bubble.deadline().is_none()
            && app.bubble.notice.is_none();
        let music_comments = playing && control.cfg.remarks;
        let enabled = if app.bubble.ambient {
            control.cfg.chatter
        } else {
            music_comments
        };
        if app
            .bubble
            .song
            .as_ref()
            .is_some_and(|(_, end)| now >= *end || !free || !enabled)
        {
            app.bubble.song = None;
            app.bubble.changed = true;
        }
        let chatter = app.behavior.chatter(now).filter(|_| control.cfg.chatter);
        let music_line = app.behavior.comment.take().filter(|_| music_comments);
        if wake_line.is_some() && free && app.bubble.song.is_none() {
            app.bubble.ambient = true;
            app.bubble.song = Some((
                phrases::say(control.cfg.tone, "wake"),
                now + Duration::from_secs(control.cfg.seconds),
            ));
            app.bubble.changed = true;
        }
        if free && app.bubble.song.is_none() {
            if let Some(line) = music_line
                .map(|_| {
                    phrases::say(
                        control.cfg.tone,
                        if app.behavior.dancing() {
                            "dance"
                        } else {
                            "music"
                        },
                    )
                })
                .or_else(|| {
                    chatter.map(|i| {
                        phrases::say(
                            control.cfg.tone,
                            if i % 2 == 0 { "idle" } else { "chatter" },
                        )
                    })
                })
            {
                app.bubble.ambient = music_line.is_none();
                app.bubble.song = Some((line, now + Duration::from_secs(control.cfg.seconds)));
                app.bubble.changed = true;
            }
        }
        if let Some(event) = app.behavior.cue.take() {
            if control.cfg.chatter
                && (free || event == "sleep")
                && app.bubble.deadline().is_none()
                && app.bubble.notice.is_none()
                && app.bubble.poke.is_none()
                && app.bubble.song.is_none()
                && app.behavior.allow_line(now)
            {
                app.bubble.poke = Some((
                    phrases::say(control.cfg.tone, event),
                    now + Duration::from_secs(control.cfg.seconds.min(5)),
                ));
                app.bubble.changed = true;
            }
        }
        let layout = (app.current, app.pos, app.screens[app.current].size);
        let h = &control.inbox.history;
        let at = (!app.menu && control.cfg.badge && h.unlocked && h.unread > 0).then(|| {
            let (x, y) = app.pos;
            let size = control.cfg.size;
            (if x >= 26 { x - 26 } else { x + size }, y + size / 4)
        });
        app.badge.sync(&bubbles, q, &app.screens, app.current, at)?;
        if app.bubble.changed || (last_layout != Some(layout) && !app.dirty) {
            bubbles.sync(&mut app.bubble, q, &app.screens, app.current, app.pos)?;
            last_layout = Some(layout);
        }
        let deadline = [
            app.behavior.wake_deadline(),
            status_tick,
            timer_tick,
            monitoring.then_some(check),
            (app.behavior.needs_animation() || app.dirty).then_some(next),
            app.bubble.deadline(),
            app.bubble.poke.as_ref().map(|(_, end)| *end),
            app.bubble.song.as_ref().map(|(_, end)| *end),
            control.inbox.deadline(),
        ]
        .into_iter()
        .flatten()
        .min();
        poll_display(&conn, &events, control, deadline, gpu_fd)?;
    }
    Ok(false)
}

fn poll_display(
    conn: &Connection,
    events: &wayland_client::EventQueue<App>,
    control: &mut Control,
    deadline: Option<Instant>,
    gpu_fd: i32,
) -> Result<(), Box<dyn std::error::Error>> {
    let writable = match conn.flush() {
        Ok(()) => 0,
        Err(wayland_client::backend::WaylandError::Io(e))
            if e.kind() == io::ErrorKind::WouldBlock =>
        {
            libc::POLLOUT
        }
        Err(e) => return Err(e.into()),
    };
    let Some(read) = events.prepare_read() else {
        return Ok(());
    };
    let mut fd = libc::pollfd {
        fd: conn.as_fd().as_raw_fd(),
        events: libc::POLLIN | writable,
        revents: 0,
    };
    let wait = timeout(deadline);
    control.wait(&mut fd, wait, gpu_fd)?;
    if fd.revents & !libc::POLLOUT != 0 {
        match read.read() {
            Ok(_) => (),
            Err(wayland_client::backend::WaylandError::Io(e))
                if e.kind() == io::ErrorKind::WouldBlock =>
            {
                ()
            }
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}
