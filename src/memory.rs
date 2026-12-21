#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    #[default]
    Normal,
    Warning,
    Critical,
}

#[derive(Default)]
struct Meter {
    level: Level,
    pending: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Alert {
    pub critical: bool,
    pub tenths: u64,
}

impl Meter {
    fn sample(&mut self, used: u64, warn: u64, critical: u64) -> Option<Alert> {
        use Level::*;
        let old = self.level;
        let (warn, critical) = (warn * 10, critical * 10);
        self.level = match old {
            _ if used >= critical => Critical,
            Critical if used >= critical.saturating_sub(50).max(1) => Critical,
            Critical | Warning if used >= warn.saturating_sub(50).max(1) => Warning,
            Normal if used >= warn && self.pending => Warning,
            _ => Normal,
        };
        self.pending = self.level == Normal && used >= warn;
        (self.level > old).then_some(Alert {
            critical: self.level == Critical,
            tenths: used,
        })
    }
}

#[derive(Default)]
pub struct Monitor([Meter; 2]);
pub fn values(text: &str) -> [Option<u64>; 4] {
    let mut values = [None; 4];
    for line in text.lines() {
        let mut words = line.split_ascii_whitespace();
        let i = match words.next() {
            Some("MemTotal:") => 0,
            Some("MemAvailable:") => 1,
            Some("SwapTotal:") => 2,
            Some("SwapFree:") => 3,
            _ => continue,
        };
        values[i] = words.next().and_then(|v| v.parse::<u64>().ok());
    }
    values
}
impl Monitor {
    pub fn check(&mut self, text: &str, prefs: crate::config::Settings) -> [Option<Alert>; 2] {
        let values = values(text);
        std::array::from_fn(|i| {
            let meter = &mut self.0[i];
            let (enabled, warn, critical) = prefs.thresholds()[i];
            if !enabled {
                *meter = Meter::default();
                return None;
            }
            match (values[i * 2], values[i * 2 + 1]) {
                (Some(0), _) if i == 1 => {
                    *meter = Meter::default();
                    None
                }
                (Some(total), Some(free)) if total > 0 && free <= total => {
                    // Truncate only after computing the ratio, never round up to a threshold.
                    meter.sample(
                        ((total - free) as u128 * 1000 / total as u128) as u64,
                        warn,
                        critical,
                    )
                }
                _ => {
                    meter.pending = false;
                    None
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn independent_thresholds() {
        let mut monitor = Monitor::default();
        let mut sample = |ram, swap| {
            monitor
                .check(
                    &format!(
                    "MemTotal: 1000 kB\nMemAvailable: {} kB\nSwapTotal: 1000 kB\nSwapFree: {} kB",
                    1000 - ram,
                    1000 - swap
                ),
                    Default::default(),
                )
                .map(|a| a.map(|v| v.critical))
        };
        let warn = Some(false);
        let crit = Some(true);
        assert_eq!(sample(800, 950), [None, crit]);
        assert_eq!(sample(799, 900), [None, None]);
        assert_eq!(sample(800, 949), [None, None]);
        assert_eq!(sample(800, 950), [warn, None]);
        assert_eq!(sample(950, 899), [crit, None]);
        assert_eq!(sample(960, 950), [None, crit]);
        assert_eq!(sample(899, 749), [None, None]);
        assert_eq!(sample(950, 800), [crit, None]);
        assert_eq!(sample(750, 810), [None, warn]);
        assert_eq!(sample(810, 750), [None, None]);
        assert_eq!(sample(820, 800), [None, None]);
        assert_eq!(sample(749, 800), [None, None]);
        assert_eq!(sample(800, 800), [None, None]);
        assert_eq!(sample(800, 800), [warn, None]);
        assert_eq!(
            monitor.check("SwapTotal: 0 kB\nSwapFree: 0 kB", Default::default()),
            [None, None]
        );
        assert_eq!(monitor.0[1].level, Level::Normal);
    }
}
