// Use the compositor's layout only while the archive or disk editor has keyboard focus.
use super::*;
use std::{ffi::c_void, os::unix::fs::FileExt, ptr};
use wayland_client::{Proxy, WEnum};
type Handle = *mut c_void;
#[link(name = "xkbcommon")]
extern "C" {
    fn xkb_context_new(flags: u32) -> Handle;
    fn xkb_context_unref(ctx: Handle);
    fn xkb_keymap_new_from_string(ctx: Handle, data: *const u8, format: u32, flags: u32) -> Handle;
    fn xkb_keymap_unref(map: Handle);
    fn xkb_state_new(map: Handle) -> Handle;
    fn xkb_state_unref(state: Handle);
    fn xkb_state_update_mask(state: Handle, d: u32, l: u32, k: u32, a: u32, b: u32, g: u32) -> u32;
    fn xkb_state_key_get_utf32(state: Handle, key: u32) -> u32;
}
pub struct Keyboard {
    object: wl_keyboard::WlKeyboard,
    state: Handle,
    focus: bool,
}
impl Keyboard {
    pub fn new(seat: &wl_seat::WlSeat, q: &Q) -> Self {
        Self {
            object: seat.get_keyboard(q, ()),
            state: ptr::null_mut(),
            focus: false,
        }
    }
    pub(super) fn focused(&self) -> bool {
        self.focus
    }
    fn keymap(&mut self, file: File, size: u32) {
        if size > 4194304 || size == 0 {
            return;
        }
        let mut data = vec![0; size as usize];
        if file.read_exact_at(&mut data, 0).is_err() {
            return;
        }
        data.push(0);
        // The compiled state retains the keymap and its context.
        unsafe {
            let ctx = xkb_context_new(0);
            if ctx.is_null() {
                return;
            }
            let map = xkb_keymap_new_from_string(ctx, data.as_ptr(), 1, 0);
            xkb_context_unref(ctx);
            if map.is_null() {
                return;
            }
            if !self.state.is_null() {
                xkb_state_unref(self.state)
            }
            self.state = xkb_state_new(map);
            xkb_keymap_unref(map);
        }
    }
}
impl Drop for Keyboard {
    fn drop(&mut self) {
        if self.object.version() >= 3 {
            self.object.release();
        }
        if !self.state.is_null() {
            unsafe { xkb_state_unref(self.state) }
        }
    }
}
impl Dispatch<wl_keyboard::WlKeyboard, ()> for App {
    fn event(
        a: &mut Self,
        obj: &wl_keyboard::WlKeyboard,
        e: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &Q,
    ) {
        use wl_keyboard::Event::*;
        let Some(w) = &mut a.window else { return };
        let Some(k) = w.keyboard.as_mut().filter(|k| k.object == *obj) else {
            return;
        };
        match e {
            Keymap {
                format: WEnum::Value(wl_keyboard::KeymapFormat::XkbV1),
                fd,
                size,
            } => k.keymap(fd.into(), size),
            Enter { surface, .. } => {
                k.focus = surface == w.surface;
                if k.focus && w.archive {
                    w.dirty = true;
                }
            }
            Leave { .. } => {
                if k.focus && w.archive {
                    a.action = Some(Action::Close);
                }
                k.focus = false;
            }
            Modifiers {
                mods_depressed,
                mods_latched,
                mods_locked,
                group,
                ..
            } if !k.state.is_null() => unsafe {
                xkb_state_update_mask(
                    k.state,
                    mods_depressed,
                    mods_latched,
                    mods_locked,
                    0,
                    0,
                    group,
                );
            },
            Key {
                state: WEnum::Value(wl_keyboard::KeyState::Pressed),
                key,
                ..
            } if k.focus => {
                if key == 1 && w.archive {
                    a.action = Some(Action::Close);
                    return;
                }
                if k.state.is_null() {
                    return;
                }
                let ch = char::from_u32(unsafe { xkb_state_key_get_utf32(k.state, key + 8) });
                w.dirty |= if let Some(s) = w.status.as_mut() {
                    s.input(key, ch)
                } else {
                    w.view.input(key, ch)
                };
            }
            _ => {}
        }
    }
}
