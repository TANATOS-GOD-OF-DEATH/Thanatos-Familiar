use crate::config::Settings;
use std::{
    ffi::c_void,
    ptr::NonNull,
    time::{Duration, Instant},
};
#[derive(Clone, Copy, PartialEq)]
pub enum Cue {
    Mail,
    Memory,
    Timer,
}

extern "C" {
    fn cue_open(samples: *const f32, count: usize, fd: *mut i32) -> *mut c_void;
    fn cue_close(c: *mut c_void);
    fn cue_dispatch(c: *mut c_void) -> bool;
}
pub struct Playback {
    stream: NonNull<c_void>,
    _samples: Vec<f32>,
    pub fd: i32,
    pub end: Instant,
}
impl Drop for Playback {
    fn drop(&mut self) {
        unsafe { cue_close(self.stream.as_ptr()) }
    }
}
impl Playback {
    pub fn dispatch(&mut self) -> bool {
        unsafe { cue_dispatch(self.stream.as_ptr()) }
    }
    pub fn start(cue: Cue, s: Settings, preview: bool) -> Option<Self> {
        if s.volume == 0
            || (!preview
                && !match cue {
                    Cue::Mail => s.mail_sound,
                    Cue::Memory => s.memory_sound,
                    Cue::Timer => s.timer_sound,
                })
        {
            return None;
        }
        // Soft attack, bell partials and a short fading tail. All levels are local.
        let notes: &[(usize, f32, f32)] = match cue {
            Cue::Mail => &[(0, 659.25, 0.21), (86, 987.77, 0.13)],
            Cue::Memory => &[(0, 587.33, 0.42), (155, 622.25, 0.4), (310, 880., 0.46)],
            Cue::Timer => &[
                (0, 440., 0.31),
                (130, 523.25, 0.30),
                (260, 659.25, 0.28),
                (425, 880., 0.32),
            ],
        };
        let length = if cue == Cue::Mail { 340 } else { 520 };
        let mut samples = vec![0.; (notes.last()?.0 + length) * 48];
        for &(start, hz, level) in notes {
            for (i, y) in samples[start * 48..]
                .iter_mut()
                .take(length * 48)
                .enumerate()
            {
                let t = i as f32 / 48000.;
                let phase = std::f32::consts::TAU * hz * t;
                let env = (t * 130.).min(1.) * (1. - i as f32 / (length * 48) as f32).powi(3);
                *y += level
                    * (s.volume as f32 / 100.)
                    * env
                    * (phase.sin() + 0.18 * (phase * 2.01).sin() + 0.08 * (phase * 3.97).sin());
            }
        }
        let mut fd = -1;
        let Some(stream) =
            NonNull::new(unsafe { cue_open(samples.as_ptr(), samples.len(), &mut fd) })
        else {
            crate::diagnostics::log("PipeWire cue unavailable");
            return None;
        };
        Some(Self {
            stream,
            _samples: samples,
            fd,
            end: Instant::now() + Duration::from_secs(3),
        })
    }
}
