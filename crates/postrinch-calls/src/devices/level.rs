//! The microphone's level as a meter shows it: 0 (quiet) to 1 (loud).
//!
//! rinch-rtc reports the RMS level of each 50 ms of sound in dBov: 0 is a
//! full-scale square wave, a full-scale sine reads about -3, and -127 is
//! digital silence. A meter reads better on a
//! narrower scale and with a fall: a voice sits between about -50 and -10
//! dBov, and a meter that drops as fast as it rises flickers between
//! words. So the level rises at once and falls at a steady rate.

/// The level shown as quiet: room noise through a processed microphone
/// sits under it.
const QUIET_DBOV: f32 = -60.0;
/// The level shown as full: a raised voice close to the microphone.
const FULL_DBOV: f32 = -10.0;
/// How far the meter falls in each 50 ms report: from full to quiet in
/// about 0.6 s.
const FALL: f32 = 0.08;

/// A meter's level from one report after another.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct LevelMeter {
    shown: f32,
}

impl LevelMeter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Take one report, in dBov, and give the level to show, 0 to 1.
    pub fn feed(&mut self, dbov: f32) -> f32 {
        let heard = scale(dbov);
        self.shown = heard.max(self.shown - FALL).max(0.0);
        self.shown
    }

    /// The level shown now, 0 to 1.
    pub fn shown(&self) -> f32 {
        self.shown
    }
}

/// `dbov` on the meter's scale: 0 at [`QUIET_DBOV`] and under, 1 at
/// [`FULL_DBOV`] and over, in a straight line between.
fn scale(dbov: f32) -> f32 {
    if dbov.is_nan() {
        return 0.0;
    }
    ((dbov - QUIET_DBOV) / (FULL_DBOV - QUIET_DBOV)).clamp(0.0, 1.0)
}

/// How many of a meter's `segments` a level of `level` (0 to 1) lights.
pub fn lit(level: f32, segments: usize) -> usize {
    if level.is_nan() {
        return 0;
    }
    ((level.clamp(0.0, 1.0) * segments as f32).round() as usize).min(segments)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scale_runs_from_quiet_to_full() {
        assert_eq!(scale(-127.0), 0.0);
        assert_eq!(scale(QUIET_DBOV), 0.0);
        assert!((scale(-35.0) - 0.5).abs() < 1e-6);
        assert_eq!(scale(FULL_DBOV), 1.0);
        assert_eq!(scale(0.0), 1.0);
        assert_eq!(scale(f32::NAN), 0.0);
    }

    #[test]
    fn the_meter_rises_at_once_and_falls_steadily() {
        let mut meter = LevelMeter::new();
        assert_eq!(meter.feed(FULL_DBOV), 1.0);
        let fell = meter.feed(-127.0);
        assert!((fell - (1.0 - FALL)).abs() < 1e-6, "{fell}");
        // A quieter sound than what is shown does not pull it down faster.
        let next = meter.feed(-50.0);
        assert!((next - (1.0 - 2.0 * FALL)).abs() < 1e-6, "{next}");
        for _ in 0..20 {
            meter.feed(-127.0);
        }
        assert_eq!(meter.shown(), 0.0, "and comes to rest at quiet");
        // A louder sound lifts it at once.
        assert!((meter.feed(-35.0) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn a_level_lights_its_share_of_the_segments() {
        assert_eq!(lit(0.0, 16), 0);
        assert_eq!(lit(0.56, 16), 9);
        assert_eq!(lit(1.0, 16), 16);
        assert_eq!(lit(1.5, 16), 16);
        assert_eq!(lit(-1.0, 16), 0);
        assert_eq!(lit(f32::NAN, 16), 0);
    }
}
