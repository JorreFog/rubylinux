//! Steers a frame limiter so that a game's pictures reach the client just before its latch.
//!
//! At the display's exact rate ([`crate::client_refresh`]) pictures keep their place within a
//! refresh, but which place is chance: each then waits anywhere from nothing to a whole refresh
//! for its latch. The capture cannot move them without holding them. The limiter can: a limit a
//! little lower brings each picture a little later, until the client's reports (control message
//! 0x5530) say that they are ready just before the latch.
use crate::framegen::Rate;
use rubylight_protocol::phase_lock::Report;
use std::time::{Duration, Instant};

/// How long before the latch the early edge of the pictures is held. On an Odin 2 Portal at 120 Hz,
/// 3 ms showed 99.8 % of them one refresh after the other; at 2 ms whole groups missed the latch.
const MARGIN_NS: i64 = 3_000_000;
/// Correction for each millisecond off the target, in parts per million: two fifths of the error
/// a second.
const GAIN: f64 = 400.;
/// What a lasting error adds to the correction each second. It takes up what the measured rate
/// and the limiter's own are off.
const TRIM: f64 = GAIN * 0.4 / 4.;
/// The most the limit moves, 0.24 Hz at 120 Hz: a frame time changes by 17 µs. A display's rate
/// was found 0.1 % from the one measured hours before.
const MOST: f64 = 2_000.;
/// Without a report for this long, the last ones are no longer compared with.
const TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Default)]
pub struct LimitPhase {
    /// The errors of the last reports: a late burst on Wi-Fi moves one of them.
    errors: [f64; 3],
    seen: usize,
    trim: f64,
    offset: f64,
    last: Option<Instant>,
    fresh: bool,
}

impl LimitPhase {
    pub fn report(&mut self, report: &Report, now: Instant) {
        let period = i64::from(report.period_ns);
        let spread = i64::from(report.spread_ns);
        // Pictures ready at any time within a refresh: the game is not at its limit.
        if period <= 0 || spread > period / 2 {
            return;
        }
        let elapsed = self.last.map(|last| now.saturating_duration_since(last));
        if elapsed.is_none_or(|elapsed| elapsed > TIMEOUT) {
            self.seen = 0;
        }
        self.last = Some(now);
        // Short of half a refresh, or early pictures would read as late ones.
        let target = MARGIN_NS.max(spread / 2).min(period * 2 / 5);
        let mut error = (i64::from(report.lead_ns) - target).rem_euclid(period);
        if error > period / 2 {
            error -= period;
        }
        self.errors[self.seen % 3] = error as f64 / 1e6;
        self.seen += 1;
        if self.seen < 3 {
            return;
        }
        let mut errors = self.errors;
        errors.sort_by(f64::total_cmp);
        let (error, spread) = (errors[1], errors[2] - errors[0]);
        // Around half a refresh off, the errors of one place have both signs.
        if spread > period as f64 / 2e6 {
            return;
        }
        let seconds = elapsed.map_or(0., |elapsed| elapsed.min(TIMEOUT).as_secs_f64());
        self.trim = (self.trim + TRIM * error * seconds).clamp(-MOST, MOST);
        self.offset = (GAIN * error + self.trim).clamp(-MOST, MOST);
        self.fresh = true;
    }

    /// The limit to set instead of `rate`, once after each report that says one.
    pub fn take(&mut self, rate: Rate) -> Option<Rate> {
        std::mem::take(&mut self.fresh)
            .then(|| Rate((f64::from(rate.0) * (1. - self.offset / 1e6)).round() as u32))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LATCH: f64 = 1. / 119.77;

    /// A game limited to `limit` whose limiter runs `off` ppm fast, to a display latching every
    /// `LATCH`, for `seconds`. Returns the early edge of each report in milliseconds.
    fn run(start: f64, off: f64, seconds: f64, steer: bool) -> Vec<f64> {
        let base = Rate(119_770);
        let (mut limit, mut phase) = (base, LimitPhase::default());
        let epoch = Instant::now();
        let (mut at, mut seed, mut leads) = (start, 7_u32, Vec::new());
        let mut slacks = Vec::new();
        while at < seconds {
            at += 1. / (f64::from(limit.0) / 1000. * (1. + off / 1e6));
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            let ready = at + 0.001 * f64::from(seed >> 16) / 65_536.;
            slacks.push((ready / LATCH).ceil() * LATCH - ready);
            if slacks.len() < 60 {
                continue;
            }
            // Around the first one, as a cluster can lie across the latch.
            let first = slacks[0];
            let mut around: Vec<f64> = slacks
                .drain(..)
                .map(|s| (s - first + LATCH * 1.5).rem_euclid(LATCH) - LATCH / 2.)
                .collect();
            around.sort_by(f64::total_cmp);
            let mut lead = (first + around[6]).rem_euclid(LATCH);
            if lead > LATCH / 2. {
                lead -= LATCH;
            }
            leads.push(lead * 1e3);
            let report = Report {
                frames: 60,
                period_ns: 8_333_333,
                lead_ns: (lead * 1e9) as i32,
                spread_ns: ((around[54] - around[6]) * 1e9) as u32,
            };
            phase.report(&report, epoch + Duration::from_secs_f64(at));
            if let Some(rate) = phase.take(base).filter(|_| steer) {
                assert!(rate.0.abs_diff(base.0) <= 240, "{rate:?}");
                limit = rate;
            }
        }
        leads
    }

    #[test]
    fn pictures_settle_just_before_the_latch_from_any_place_in_a_refresh() {
        for start in [0., 0.002, 0.004, 0.006, 0.008] {
            for off in [-900., -300., 0., 300., 900.] {
                let leads = run(start, off, 60., true);
                for lead in &leads[leads.len() / 2..] {
                    assert!((2.5..3.6).contains(lead), "{start} {off}: {lead}");
                }
            }
        }
        // Not steered, they stay where they started.
        let left = run(0.002, 0., 60., false);
        assert!((left[0] - left[left.len() - 1]).abs() < 0.3);
        assert!(!(2.5..3.6).contains(&left[left.len() - 1]));
    }

    #[test]
    fn a_game_below_its_limit_is_left_alone() {
        let mut phase = LimitPhase::default();
        let start = Instant::now();
        for index in 0..20 {
            let report = Report {
                frames: 45,
                period_ns: 8_333_333,
                lead_ns: index * 400_000,
                spread_ns: 6_600_000,
            };
            phase.report(&report, start + Duration::from_millis(500) * index as u32);
        }
        assert_eq!(phase.take(Rate(119_770)), None);
    }
}
