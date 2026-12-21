use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Idle,
    Sitting,
    Sleeping,
    Dragging,
    Dancing,
}

#[derive(Clone, Copy, Debug)]
pub enum Gesture {
    Pet,
    Cloak,
    Yawn,
    Hood,
    Shake,
}

#[derive(Clone, Copy, Debug)]
pub struct Pose {
    pub gesture: Option<(Gesture, f32)>,
    pub state: State,
    pub frame: usize,
    pub irritation: u8,
    pub glance: i32,
    pub flutter: bool,
    pub blink: bool,
    pub settle: i32,
    pub lift: i32,
    pub drape: i32,
}

struct Stroke {
    anchor: (i32, i32),
    direction: (i32, i32),
    turns: u8,
    last: Instant,
}

use crate::Point;

struct Flight {
    from: Point,
    to: Point,
    start: Instant,
    duration: Duration,
    homeward: bool,
}
impl Flight {
    fn new(from: Point, to: Point, start: Instant, homeward: bool) -> Self {
        let distance = ((to.0 - from.0) as f64).hypot((to.1 - from.1) as f64);
        Self {
            from,
            to,
            start,
            duration: Duration::from_secs_f64((distance / 68.).max(1.0)),
            homeward,
        }
    }
    fn position(&self, now: Instant) -> Point {
        let t = (now.saturating_duration_since(self.start).as_secs_f64()
            / self.duration.as_secs_f64())
        .min(1.);
        let ease = t * t * (3. - 2. * t);
        let axis = |a: i32, b: i32| a + ((b - a) as f64 * ease).round() as i32;
        (axis(self.from.0, self.to.0), axis(self.from.1, self.to.1))
    }
}
pub struct Behavior {
    flight: Option<Flight>,
    walk_at: Instant,
    wake_at: Option<Instant>,
    active_until: Option<Instant>,
    state: State,
    last: Instant,
    switch: Instant,
    action: Instant,
    blink: Instant,
    playing: bool,
    dance_at: Instant,
    chatter_at: Instant,
    comment_at: Instant,
    frequency: usize,
    pub cue: Option<&'static str>,
    pub comment: Option<usize>,
    gesture: Option<(Gesture, Instant)>,
    next_gesture: Instant,
    stroke: Option<Stroke>,
    shake: Option<Stroke>,
    shake_started: Instant,
    shake_after: Instant,
    waking_grab: bool,
    clicks: u8,
    last_click: Instant,
    reply_after: Instant,
    seed: u64,
    direction: i32,
    frame: usize,
    settle: i32,
    lift: i32,
    drape: i32,
}
impl Behavior {
    pub fn new(now: Instant) -> Self {
        let mut b = Self {
            flight: None,
            walk_at: now,
            wake_at: None,
            active_until: None,
            state: State::Idle,
            last: now,
            switch: now,
            action: now,
            blink: now,
            playing: false,
            dance_at: now,
            chatter_at: now,
            comment_at: now,
            frequency: 1,
            cue: None,
            comment: None,
            gesture: None,
            next_gesture: now,
            stroke: None,
            shake: None,
            shake_started: now,
            shake_after: now,
            waking_grab: false,
            clicks: 0,
            last_click: now,
            reply_after: now,
            seed: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos() as u64
                | 1,
            direction: 1,
            frame: 0,
            settle: 0,
            lift: 0,
            drape: 0,
        };
        b.enter(State::Idle, now);
        b.chatter_at = now + b.delay(900, 900);
        b.schedule_walk(now);
        b.next_gesture = now + b.delay(30, 45);
        b.blink = now + b.delay(2, 3);
        b
    }
    fn sleep_due(&self, now: Instant, idle: u64) -> bool {
        idle != 0
            && self.active_until.map_or_else(
                || now.duration_since(self.last) >= Duration::from_secs(idle),
                |t| now >= t,
            )
    }
    fn span(&mut self, lo: u64, hi: u64) -> Duration {
        Duration::from_secs(lo * 60 + self.random() % ((hi - lo) * 60 + 1))
    }
    pub fn wake_deadline(&self) -> Option<Instant> {
        self.wake_at
    }
    pub fn auto_wake(&mut self, now: Instant, s: crate::config::Settings) -> Option<usize> {
        if !self.wake_at.is_some_and(|t| now >= t) {
            return None;
        }
        self.interact(now, false);
        self.dance_at = self.dance_at.max(now + Duration::from_secs(2));
        self.active_until = Some(now + self.span(s.awake_min, s.awake_max));
        self.schedule_walk(now);
        self.gesture = Some((Gesture::Hood, now));
        if s.chatter && now >= self.reply_after {
            self.reply_after = now + Duration::from_secs(12);
            self.chatter_at = now + self.delay(900, 900);
            Some(self.random() as usize % 4)
        } else {
            None
        }
    }
    pub fn constrain(pos: Point, home: Point, mode: u8) -> Point {
        (
            pos.0,
            match mode {
                0 => home.1,
                1 => pos.1.clamp(home.1 - 30, home.1 + 30),
                _ => pos.1,
            },
        )
    }
    pub fn schedule_walk(&mut self, now: Instant) {
        self.flight = None;
        self.walk_at = now + self.delay(120, 180);
    }
    pub fn stop_walk(&mut self, now: Instant) {
        if self.flight.is_some() {
            self.schedule_walk(now);
        }
    }
    pub fn walk(
        &mut self,
        now: Instant,
        s: crate::config::Settings,
        pos: Point,
        home: Point,
        bounds: Point,
    ) -> Point {
        if !s.wander
            || !matches!(self.state, State::Idle | State::Sitting)
            || self.sleep_due(now, s.sleep)
        {
            self.stop_walk(now);
            return pos;
        }
        if self.flight.is_none() {
            if now < self.walk_at || now.duration_since(self.last) < Duration::from_secs(4) {
                return pos;
            }
            // Draw a destination inside the home circle. The entire segment stays on this output.
            let mut target = home;
            for _ in 0..8 {
                let angle = (self.random() % 10000) as f64 * std::f64::consts::TAU / 10000.;
                let fraction = (self.random() % 10000) as f64 / 10000.;
                let point = if s.flight != 2 {
                    let x = if s.radius == 0 {
                        (fraction * bounds.0 as f64) as i32
                    } else {
                        home.0 + (fraction * 2. * s.radius as f64).round() as i32 - s.radius
                    };
                    (
                        x.clamp(0, bounds.0),
                        (home.1 + (self.random() % 61) as i32 - 30).clamp(0, bounds.1),
                    )
                } else if s.radius == 0 {
                    (
                        (angle / std::f64::consts::TAU * bounds.0 as f64) as i32,
                        (fraction * bounds.1 as f64) as i32,
                    )
                } else {
                    let r = (s.radius - 1) as f64 * (0.45 + 0.55 * fraction);
                    (
                        (home.0 + (r * angle.cos()).round() as i32).clamp(0, bounds.0),
                        (home.1 + (r * angle.sin()).round() as i32).clamp(0, bounds.1),
                    )
                };
                let point = Self::constrain(point, home, s.flight);
                if (point.0 - pos.0).abs() + (point.1 - pos.1).abs() > 40 {
                    target = point;
                    break;
                }
            }
            self.enter(State::Idle, now);
            if !s.return_home || self.seed % 2 == 0 {
                self.cue = Some("walk");
            }
            self.flight = Some(Flight::new(pos, target, now, false));
        }
        let flight = self.flight.as_ref().unwrap();
        let point = flight.position(now);
        if now >= flight.start + flight.duration {
            if !flight.homeward && s.return_home && point != home {
                let resume = now + self.delay(2, 4);
                self.flight = Some(Flight::new(point, home, resume, true));
            } else {
                if flight.homeward {
                    self.cue = Some("home");
                }
                self.schedule_walk(now);
            }
        }
        point
    }
    fn random(&mut self) -> u64 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        self.seed
    }
    fn delay(&mut self, min: u64, range: u64) -> Duration {
        Duration::from_millis(min * 1000 + self.random() % (range * 1000))
    }
    fn enter(&mut self, state: State, now: Instant) {
        if state == State::Idle && self.state != State::Idle {
            self.frame = if self.state == State::Dragging { 18 } else { 0 };
        }
        self.gesture = None;
        self.stroke = None;
        self.state = state;
        self.shake = None;
        self.switch = now
            + if state == State::Idle {
                self.delay(10, 10)
            } else {
                self.delay(7, 6)
            };
        self.action = now + self.delay(2, 3);
        self.direction = if self.seed & 2 == 0 { -1 } else { 1 };
    }
    // Decay is evaluated only on input and frames already being drawn.
    fn irritation(&self, now: Instant) -> u8 {
        let lost = (now.saturating_duration_since(self.last_click).as_millis() / 900).min(5);
        self.clicks.saturating_sub(lost as u8)
    }
    pub fn click(&mut self, now: Instant) -> Option<usize> {
        let previous = self.irritation(now);
        self.clicks = (previous + 1).min(5);
        self.last_click = now;
        if previous == 4 && now >= self.reply_after {
            self.reply_after = now + Duration::from_secs(12);
            // interact() has just advanced the animation RNG.
            Some(self.seed as usize % 3)
        } else {
            None
        }
    }
    pub fn interact(&mut self, now: Instant, dragging: bool) {
        let waking = self.state == State::Sleeping || self.waking_grab;
        self.waking_grab = waking && dragging;
        self.last = now;
        self.wake_at = None;
        self.active_until = None;
        self.enter(
            if dragging {
                State::Dragging
            } else {
                State::Idle
            },
            now,
        );
        if waking && !dragging {
            self.gesture = Some((Gesture::Hood, now));
        }
    }
    pub fn stop_stroke(&mut self) {
        self.stroke = None;
    }
    pub fn stroke(&mut self, x: i32, y: i32, now: Instant) -> bool {
        let y = y - self.lift;
        if !matches!(self.state, State::Idle | State::Sitting | State::Sleeping)
            || self.irritation(now) >= 3
            || !(5..=21).contains(&x)
            || !(6..=11).contains(&y)
        {
            self.stop_stroke();
            return false;
        }
        let stroke = self.stroke.get_or_insert(Stroke {
            anchor: (x, y),
            direction: (0, 0),
            turns: 0,
            last: now,
        });
        let delta = (x - stroke.anchor.0, y - stroke.anchor.1);
        if delta.0.abs().max(delta.1.abs()) < 4 {
            return false;
        }
        if now.duration_since(stroke.last) > Duration::from_millis(650) {
            stroke.turns = 0;
            stroke.direction = (0, 0);
        }
        let mut reacted = false;
        if delta.0 * stroke.direction.0 + delta.1 * stroke.direction.1 < 0 {
            stroke.turns += 1;
            if stroke.turns >= 2 {
                if self.state != State::Sleeping {
                    self.cue = Some("pet");
                }
                reacted = true;
                self.gesture = Some((Gesture::Pet, now));
                stroke.turns = 0;
            }
        }
        stroke.direction = delta;
        stroke.anchor = (x, y);
        stroke.last = now;
        reacted
    }
    // Logical pointer coordinates, independent of sprite position or output.
    pub fn shake_motion(&mut self, point: Point, now: Instant) -> bool {
        if self.state != State::Dragging {
            return false;
        }
        let sample = self.shake.get_or_insert(Stroke {
            anchor: point,
            direction: (0, 0),
            turns: 0,
            last: now,
        });
        if now.duration_since(sample.last) > Duration::from_millis(180)
            || now.duration_since(self.shake_started) > Duration::from_millis(750)
        {
            *sample = Stroke {
                anchor: point,
                direction: (0, 0),
                turns: 0,
                last: now,
            };
            self.shake_started = now;
            return false;
        }
        let delta = (point.0 - sample.anchor.0, point.1 - sample.anchor.1);
        if delta.0.abs().max(delta.1.abs()) < 18 {
            return false;
        }
        let dot =
            delta.0 as i64 * sample.direction.0 as i64 + delta.1 as i64 * sample.direction.1 as i64;
        if dot < 0 {
            sample.turns = sample.turns.saturating_add(1);
        }
        sample.anchor = point;
        sample.direction = delta;
        sample.last = now;
        if sample.turns >= 3 && now >= self.shake_after {
            sample.turns = 0;
            self.shake_after = now + Duration::from_secs(12);
            self.reply_after = self.reply_after.max(self.shake_after);
            self.gesture = Some((Gesture::Shake, now));
            return true;
        }
        false
    }
    pub fn start_grab(&mut self, point: Point, now: Instant) {
        self.shake_started = now;
        self.shake = Some(Stroke {
            anchor: point,
            direction: (0, 0),
            turns: 0,
            last: now,
        });
    }
    pub fn needs_animation(&self) -> bool {
        !self.asleep() || self.gesture.is_some()
    }

    pub fn release_drag(&mut self, now: Instant) -> Option<usize> {
        let elapsed = now.duration_since(self.last);
        self.interact(now, false);
        if elapsed >= Duration::from_millis(450) && elapsed < Duration::from_secs(4) {
            self.cue = Some("lift");
        }
        self.gesture = Some((Gesture::Cloak, now));
        if elapsed >= Duration::from_secs(4) && now >= self.reply_after && self.seed % 3 == 0 {
            self.reply_after = now + Duration::from_secs(20);
            Some((self.seed / 3) as usize % 3)
        } else {
            None
        }
    }
    pub fn allow_line(&mut self, now: Instant) -> bool {
        if now < self.reply_after {
            return false;
        }
        self.reply_after = now + Duration::from_secs(12);
        true
    }
    pub fn awake_for_chat(&self) -> bool {
        matches!(self.state, State::Idle | State::Sitting | State::Dancing)
    }
    pub fn chatter(&mut self, now: Instant) -> Option<usize> {
        if now < self.chatter_at {
            return None;
        }
        self.chatter_at = now + self.delay(900, 900);
        (self.awake_for_chat() && now.duration_since(self.last) > Duration::from_secs(3))
            .then(|| self.random() as usize % 4)
    }
    pub fn dancing(&self) -> bool {
        self.state == State::Dancing
    }
    pub fn asleep(&self) -> bool {
        self.state == State::Sleeping && self.settle == 6 && self.drape == 0 && self.lift == 2
    }
    pub fn music(&mut self, playing: bool, s: crate::config::Settings, now: Instant) {
        if self.playing != playing || self.frequency != s.frequency {
            self.frequency = s.frequency;
            self.playing = playing;
            self.dance_at = now + self.delay([18, 7, 3][s.frequency], 5);
            self.comment_at = now + self.delay([100, 55, 30][s.frequency], 20);
        }
        if self.state == State::Dancing && (!playing || !s.dance) {
            self.enter(State::Idle, now);
        }
    }
    pub fn step(&mut self, now: Instant, prefs: crate::config::Settings) -> Pose {
        use State::*;
        if matches!(self.state, Idle | Sitting | Dancing) {
            if self.sleep_due(now, prefs.sleep) {
                self.stop_walk(now);
                self.active_until = None;
                self.wake_at = prefs
                    .cycle
                    .then(|| now + self.span(prefs.nap_min, prefs.nap_max));
                self.cue = Some("sleep");
                self.enter(Sleeping, now);
                if prefs.gestures {
                    self.gesture = Some((Gesture::Yawn, now));
                }
            } else if self.flight.is_some() { /* Keep the floating pose during travel and stops. */
            } else if self.state == Dancing {
                if now >= self.switch {
                    self.enter(Idle, now);
                }
            } else if self.playing && prefs.dance && now >= self.dance_at {
                self.enter(Dancing, now);
                self.frame = 0;
                self.switch = now + self.delay(4, 3);
                self.dance_at = self.switch + self.delay([65, 32, 14][prefs.frequency], 12);
            } else if now >= self.switch && (self.state == Sitting || self.frame == 0) {
                self.enter(if self.state == Idle { Sitting } else { Idle }, now);
            }
        }
        if self.playing
            && now >= self.reply_after
            && prefs.remarks
            && matches!(self.state, Idle | Sitting | Dancing)
            && now >= self.comment_at
        {
            self.comment_at = now + self.delay([420, 240, 120][prefs.frequency], 60);
            self.comment = Some(self.seed as usize % 3);
        }
        let target = match self.state {
            Idle | Dragging | Dancing => 0,
            Sitting => 3,
            Sleeping => 6,
        };
        // Let the yawn finish before the final closed-cloak pose.
        let target = if self.state == Sleeping
            && self.gesture.is_some_and(|(g, t)| {
                matches!(g, Gesture::Yawn) && now.duration_since(t) < Duration::from_millis(700)
            }) {
            target.min(3)
        } else {
            target
        };
        self.settle += (target - self.settle).signum();
        // Interpolate independently so grabbing or waking midway never snaps the anchor.
        let phase = self.frame as f32 * std::f32::consts::TAU / 24.;
        let lift = match self.state {
            Idle => (phase.sin() * 1.6).round() as i32,
            Dragging => -2,
            Sitting => 1 + (phase.sin() * 0.75).round() as i32,
            Sleeping => 2,
            Dancing => -(phase * 2.).cos().round() as i32,
        };
        let drape = match self.state {
            Dragging => -4,
            Dancing => 4,
            _ => 0,
        };
        self.lift += (lift - self.lift).signum();
        self.drape += (drape - self.drape).signum();
        let mut glance = 0;
        if self.state == Idle && now >= self.action {
            let i = (now.duration_since(self.action).as_millis() * 12 / 1000) as usize;
            if i < 8 {
                glance = self.direction;
            } else {
                self.action = now + self.delay(3, 5);
                self.direction = if self.seed & 2 == 0 { -1 } else { 1 };
            }
        }
        if now.saturating_duration_since(self.blink) >= Duration::from_millis(160) {
            self.blink = now + self.delay(2, 4);
        }
        if prefs.gestures
            && now >= self.next_gesture
            && self.gesture.is_none()
            && matches!(self.state, Idle | Sitting)
            && now.duration_since(self.last) > Duration::from_secs(5)
        {
            self.next_gesture = now + self.delay(35, 55);
            self.gesture = Some((
                if self.seed & 1 == 0 {
                    Gesture::Yawn
                } else {
                    Gesture::Hood
                },
                now,
            ));
        }
        let gesture = self.gesture.and_then(|(kind, start)| {
            let duration = match kind {
                Gesture::Pet => 1.5,
                Gesture::Cloak => 0.75,
                Gesture::Yawn => 1.8,
                Gesture::Hood => 1.2,
                Gesture::Shake => 1.0,
            };
            let t = now.saturating_duration_since(start).as_secs_f32() / duration;
            let enabled = if matches!(kind, Gesture::Pet) {
                prefs.petting
            } else {
                prefs.gestures
            };
            (enabled && t < 1.).then_some((kind, t))
        });
        if gesture.is_none() {
            self.gesture = None;
        }
        let pose = Pose {
            gesture,
            state: self.state,
            frame: self.frame,
            irritation: self.irritation(now),
            glance: if prefs.glance { glance } else { 0 },
            flutter: prefs.kick, // Keep the existing on-disk animation preference.
            blink: prefs.blink && now >= self.blink,
            settle: self.settle,
            lift: self.lift,
            drape: self.drape,
        };
        self.frame = (self.frame + 1) % 24;
        pose
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Settings;
    #[test]
    fn icon_pauses_sleep() {
        let start = Instant::now();
        let mut b = Behavior::new(start);
        let s = Settings {
            sleep: 30,
            cycle: true,
            nap_min: 1,
            nap_max: 1,
            ..Default::default()
        };
        let at = |sec| start + Duration::from_secs(sec);
        for t in 30..37 {
            b.step(at(t), s);
        }
        b.resume_icon(at(40), at(400));
        assert!(b.asleep());
        assert_eq!(b.wake_deadline(), Some(at(450)));
    }
    #[test]
    fn sleep_and_wake() {
        let start = Instant::now();
        let mut b = Behavior::new(start);
        let mut s = Settings {
            sleep: 30,
            nap_min: 1,
            nap_max: 1,
            awake_min: 1,
            awake_max: 1,
            ..Default::default()
        };
        let at = |sec| start + Duration::from_secs(sec);
        for second in 30..37 {
            b.step(at(second), s);
        }
        assert!(b.asleep());
        assert_eq!(b.wake_deadline(), Some(at(90)));
        assert!(b.auto_wake(at(89), s).is_none());
        assert!(b.auto_wake(at(90), s).is_some());
        assert!(matches!(
            b.step(at(90), s).gesture,
            Some((Gesture::Hood, _))
        ));
        assert_ne!(b.step(at(149), s).state, State::Sleeping);
        assert_eq!(b.step(at(150), s).state, State::Sleeping);
        b.interact(at(151), false);
        assert_eq!(b.wake_deadline(), None);
        s.cycle = false;
        assert_eq!(b.step(at(181), s).state, State::Sleeping);
        assert_eq!(b.wake_deadline(), None);
    }
    #[test]
    fn flight_stays_on_output() {
        let start = Instant::now();
        let mut b = Behavior::new(start);
        b.seed = 4321;
        for flight in 0..=2 {
            let mut dy = 0;
            for bounds in [(1024, 736), (1664, 792)] {
                let home = (bounds.0 - 10, bounds.1 - 20);
                let mut pos = home;
                for radius in crate::config::RADII {
                    let s = Settings {
                        sleep: 0,
                        return_home: false,
                        radius,
                        flight,
                        ..Default::default()
                    };
                    for _ in 0..4 {
                        let now = b.walk_at;
                        b.walk(now, s, pos, home, bounds);
                        let end = now + b.flight.as_ref().unwrap().duration;
                        pos = b.walk(end, s, pos, home, bounds);
                        assert!((0..=bounds.0).contains(&pos.0) && (0..=bounds.1).contains(&pos.1));
                        assert!(radius == 0 || (pos.0 - home.0).abs() <= radius);
                        dy = dy.max((pos.1 - home.1).abs());
                    }
                }
            }
            match flight {
                0 => assert_eq!(dy, 0),
                1 => assert!((1..=30).contains(&dy)),
                _ => assert!(dy > 30),
            }
        }
    }
}

impl Behavior {
    // Shift sleep deadlines by the time spent in the icon. Never replay a dance.
    pub fn resume_icon(&mut self, since: Instant, now: Instant) {
        let paused = now.saturating_duration_since(since);
        self.last = self.last.min(since) + paused;
        self.wake_at = self.wake_at.map(|t| t + paused);
        self.active_until = self.active_until.map(|t| t + paused);
        self.chatter_at += paused;
        self.next_gesture += paused;
        self.comment = None;
        self.gesture = None;
        self.shake = None;
        self.waking_grab = false;
        self.playing = false;
        self.schedule_walk(now);
        if self.state != State::Sleeping {
            self.enter(State::Idle, now);
        }
    }
}

#[cfg(test)]
mod reaction_tests {
    use super::*;
    use crate::config::Settings;

    #[test]
    fn sleeping_pet_preserves_deadline_and_settles() {
        let start = Instant::now();
        for fps in [6, 12, 24] {
            let mut b = Behavior::new(start);
            let settings = Settings {
                sleep: 30,
                fps,
                ..Default::default()
            };
            for i in 0..fps * 4 {
                b.step(
                    start
                        + Duration::from_secs(30)
                        + Duration::from_secs_f64(i as f64 / fps as f64),
                    settings,
                );
            }
            assert!(b.asleep());
            let deadline = b.wake_deadline();
            let now = start + Duration::from_secs(34);
            for (i, x) in [7, 15, 7, 15].into_iter().enumerate() {
                let reacted = b.stroke(x, 10, now + Duration::from_millis(i as u64 * 100));
                assert_eq!(reacted, i == 3);
            }
            assert!(b.asleep() && b.needs_animation());
            let pose = b.step(now + Duration::from_millis(600), settings);
            assert!(matches!(pose.gesture, Some((Gesture::Pet, _))));
            let pose = b.step(now + Duration::from_secs(2), settings);
            assert!(pose.gesture.is_none());
            assert!(b.asleep() && !b.needs_animation());
            assert_eq!(b.wake_deadline(), deadline);
        }
    }

    #[test]
    fn rhythm_does_not_change_base_frames() {
        let start = Instant::now();
        for fps in [6, 12, 24] {
            let settings = Settings {
                fps,
                sleep: 0,
                ..Default::default()
            };
            let mut b = Behavior::new(start);
            b.enter(State::Dancing, start);
            b.switch = start + Duration::from_secs(10);
            for i in 0..fps * 2 {
                let pose = b.step(
                    start + Duration::from_secs_f64(i as f64 / fps as f64),
                    settings,
                );
                assert_eq!(pose.state, State::Dancing);
                assert_eq!(pose.frame, i as usize % 24);
                for beat in [0., 0.25, 0.5, 0.75, 1.] {
                    let rendered = crate::sprite::draw(pose, true, beat);
                    assert!(rendered.iter().any(|&pixel| pixel != 0));
                }
            }
        }
    }

    #[test]
    fn shake_requires_fast_reversals_and_respects_cooldown() {
        let start = Instant::now();
        let mut b = Behavior::new(start);
        b.interact(start, true);
        b.start_grab((0, 0), start);
        for i in 1..8 {
            assert!(!b.shake_motion((i * 20, 0), start + Duration::from_millis(i as u64 * 80)));
        }
        let now = start + Duration::from_secs(2);
        b.start_grab((0, 0), now);
        for (i, x) in [40, 0, 40, 0].into_iter().enumerate() {
            assert_eq!(
                b.shake_motion((x, 0), now + Duration::from_millis((i as u64 + 1) * 90)),
                i == 3
            );
        }
        let pose = b.step(now + Duration::from_millis(500), Settings::default());
        assert!(matches!(pose.gesture, Some((Gesture::Shake, _))));
        b.start_grab((0, 0), now + Duration::from_millis(501));
        for i in 1..=300 {
            assert!(!b.shake_motion(
                ((i % 2) * 40, 0),
                now + Duration::from_millis(501 + i as u64)
            ));
        }
        assert_eq!(b.shake.as_ref().unwrap().turns, u8::MAX);
        b.start_grab((0, 0), now + Duration::from_secs(1));
        for (i, x) in [40, 0, 40, 0].into_iter().enumerate() {
            assert!(!b.shake_motion(
                (x, 0),
                now + Duration::from_secs(1) + Duration::from_millis((i as u64 + 1) * 90)
            ));
        }
        b.release_drag(now + Duration::from_secs(2));
        assert_eq!(
            b.step(now + Duration::from_secs(2), Settings::default())
                .state,
            State::Idle
        );
    }
}
