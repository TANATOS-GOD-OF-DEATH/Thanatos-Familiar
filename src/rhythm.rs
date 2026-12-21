use crate::config::Settings;
use std::{
    ffi::{c_char, c_void, CString},
    time::Instant,
};

// Second-order Butterworth sections, transposed direct form II.
#[derive(Default)]
struct Filter {
    b: f32,
    sign: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}
impl Filter {
    fn new(rate: u32, hz: f32, high: bool) -> Self {
        let (sin, cos) = (std::f32::consts::TAU * hz / rate as f32).sin_cos();
        let alpha = sin * std::f32::consts::FRAC_1_SQRT_2;
        let scale = 1. / (1. + alpha);
        let sign = if high { -1. } else { 1. };
        Self {
            b: (1. - sign * cos) * 0.5 * scale,
            sign,
            a1: -2. * cos * scale,
            a2: (1. - alpha) * scale,
            ..Default::default()
        }
    }
    fn step(&mut self, x: f32) -> f32 {
        let v = self.b * x;
        let y = v + self.z1;
        self.z1 = 2. * self.sign * v - self.a1 * y + self.z2;
        self.z2 = v - self.a2 * y;
        y
    }
}

#[derive(Default)]
struct Detector {
    rate: u32,
    hp: Filter,
    lp: Filter,
    count: u32,
    energy: f32,
    full: f32,
    broad: f32,
    envelope: f32,
    mean: f32,
    cooldown: u8,
    armed: bool,
    sensitivity: usize,
    pending: bool,
}
impl Detector {
    fn feed(&mut self, xs: &[f32], rate: u32) {
        if !(8000..=384000).contains(&rate) {
            return;
        }
        if rate != self.rate {
            *self = Self {
                rate,
                hp: Filter::new(rate, 40., true),
                lp: Filter::new(rate, 180., false),
                sensitivity: self.sensitivity,
                armed: true,
                ..Default::default()
            };
        }
        for &x in xs {
            let x = if x.is_finite() { x.clamp(-4., 4.) } else { 0. };
            let y = self.lp.step(self.hp.step(x));
            self.energy += y * y;
            self.full += x * x;
            self.count += 1;
            if self.count >= rate / 200 {
                let e = self.energy / self.count as f32;
                // Keep broadband energy across the filter tail. Otherwise the
                // end of a treble burst can look like an isolated bass hit.
                self.broad = self.full.max(self.broad * 0.72);
                let bass = self.energy > self.broad * 0.025 && self.full > 1e-7;
                if self.broad < 1e-15 {
                    self.broad = 0.;
                }
                let old = self.envelope;
                self.envelope += 0.55 * (e - self.envelope);
                // Limit the influence of an unusually loud hit on the next one.
                let level = if self.cooldown > 0 {
                    self.envelope.min((self.mean * 6.).max(1e-5))
                } else {
                    self.envelope
                };
                self.mean += 0.021 * (level - self.mean);
                self.cooldown = self.cooldown.saturating_sub(1);
                let threshold = [4.2, 2.6, 1.7][self.sensitivity] * self.mean;
                if self.envelope < self.mean * 1.2 || self.envelope < 1e-7 {
                    self.armed = true;
                }
                if self.armed
                    && self.cooldown == 0
                    && bass
                    && self.envelope > threshold.max(1e-6)
                    && self.envelope > old * 1.24
                {
                    self.pending = true;
                    self.armed = false;
                    self.cooldown = 34;
                }
                if self.full == 0. && self.envelope < 1e-15 {
                    self.hp.z1 = 0.;
                    self.hp.z2 = 0.;
                    self.lp.z1 = 0.;
                    self.lp.z2 = 0.;
                    self.envelope = 0.;
                }
                if self.mean < 1e-15 {
                    self.mean = 0.;
                }
                self.count = 0;
                self.energy = 0.;
                self.full = 0.;
            }
        }
    }
}

extern "C" {
    fn capture_open(player: *const c_char, detector: *mut c_void, fd: *mut i32) -> *mut c_void;
    fn capture_dispatch(c: *mut c_void) -> bool;
    fn capture_close(c: *mut c_void);
}
// PipeWire invokes this only inside capture_dispatch, without RT_PROCESS.
// The borrowed mapped buffer is returned immediately by the C adapter.
#[no_mangle]
unsafe extern "C" fn rhythm_samples(det: *mut Detector, x: *const f32, n: usize, rate: u32) {
    (*det).feed(std::slice::from_raw_parts(x, n), rate);
}
struct Capture {
    raw: *mut c_void,
    fd: i32,
    detector: *mut Detector,
}
impl Capture {
    fn open(player: &str) -> Option<Self> {
        let player = CString::new(player).ok()?;
        let detector = Box::into_raw(Box::<Detector>::default());
        let mut fd = -1;
        let raw = unsafe { capture_open(player.as_ptr(), detector.cast(), &mut fd) };
        if raw.is_null() {
            crate::diagnostics::log("PipeWire capture unavailable");
            unsafe { drop(Box::from_raw(detector)) };
            return None;
        }
        Some(Self { raw, fd, detector })
    }
}
impl Drop for Capture {
    fn drop(&mut self) {
        unsafe {
            capture_close(self.raw);
            drop(Box::from_raw(self.detector));
        }
    }
}

#[derive(Default)]
pub struct Rhythm {
    player: String,
    capture: Option<Capture>,
    last: Option<Instant>,
    depth: f32,
    sampled: Option<Instant>,
}
impl Rhythm {
    pub fn fd(&self) -> i32 {
        self.capture.as_ref().map_or(-1, |c| c.fd)
    }
    pub fn dispatch(&mut self) {
        if let Some(c) = &self.capture {
            if !unsafe { capture_dispatch(c.raw) } {
                crate::diagnostics::log("PipeWire capture ended or source removed");
                self.capture = None;
                self.last = None;
            }
        }
    }
    pub fn stop(&mut self) {
        self.capture = None;
        self.last = None;
        self.player.clear();
        self.depth = 0.;
        self.sampled = None;
    }
    pub fn motion(&mut self, name: &str, s: Settings, now: Instant) -> f32 {
        if self.player != name {
            self.stop();
            self.player.push_str(name);
            // Only one attempt per dance even if the server is unavailable.
            self.capture = Capture::open(name.split(".instance").next().unwrap_or(name));
        }
        let Some(c) = &self.capture else {
            return 0.;
        };
        let detector = unsafe { &mut *c.detector };
        detector.sensitivity = s.sensitivity;
        let hit = std::mem::take(&mut detector.pending);
        if hit
            && self
                .last
                .is_none_or(|t| now.duration_since(t) >= std::time::Duration::from_millis(240))
        {
            self.last = Some(now);
        }
        let target = self.last.map_or(0., |t| {
            pulse(now.duration_since(t).as_secs_f32(), s.intensity)
        });
        let dt = self
            .sampled
            .replace(now)
            .map_or(0., |t| now.duration_since(t).as_secs_f32());
        self.depth = approach(self.depth, target, dt);
        self.depth
    }
}

fn pulse(age: f32, intensity: usize) -> f32 {
    let t = (1. - age / 0.48).clamp(0., 1.);
    [0.65, 0.82, 1.0][intensity] * t * t * (3. - 2. * t)
}
fn approach(current: f32, target: f32, dt: f32) -> f32 {
    let tau = if target > current { 0.09 } else { 0.16 };
    (current + (target - current) * (1. - (-dt / tau).exp())).clamp(0., 1.)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bass_onsets_and_rejection() {
        // 5 ms windows; change the amplitude each hit, including a sharp reduction.
        for (hz, starts, expected) in [
            (80., &[50, 150, 250, 350, 450, 550, 650, 750][..], 8),
            (70., &[36, 106, 242, 354, 407, 572, 668, 722][..], 8),
            (80., &[60, 81, 210, 232][..], 2),
            (4000., &[50, 150, 250, 350][..], 0),
            (80., &[][..], 0),
        ] {
            let mut detector = Detector {
                sensitivity: 1,
                ..Default::default()
            };
            let mut hits = 0;
            for w in 0..800 {
                let mut block = [0.; 240];
                if let Some((i, &start)) = starts
                    .iter()
                    .enumerate()
                    .find(|(_, start)| (**start..**start + 18).contains(&w))
                {
                    for (j, x) in block.iter_mut().enumerate() {
                        let t = ((w - start) * 240 + j) as f32 / 48000.;
                        *x = [0.05, 0.09, 0.18, 0.33, 0.7, 0.45, 0.24, 0.15][i]
                            * (std::f32::consts::TAU * hz * t).sin();
                    }
                }
                detector.feed(&block, 48000);
                hits += usize::from(std::mem::take(&mut detector.pending));
            }
            assert_eq!(hits, expected, "{hz} Hz {starts:?}");
        }
    }
}

#[test]
fn accents_are_bounded_and_decay_at_every_rate() {
    for fps in [6, 12, 24] {
        for intensity in 0..3 {
            let mut depth = 0.;
            for frame in 0..fps * 4 {
                let t = frame as f32 / fps as f32;
                let age = if t < 2. { t % 0.25 } else { t - 1.75 };
                let old = depth;
                depth = approach(depth, pulse(age, intensity), 1. / fps as f32);
                assert!((0. ..=1.).contains(&depth));
                assert!((depth - old).abs() < 0.85);
            }
            assert!(depth < 0.001);
        }
    }
}
