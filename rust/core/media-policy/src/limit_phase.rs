//! Steers a frame limiter so that a game's pictures reach the client just before its latch.
//!
//! At the display's exact rate ([`crate::client_refresh`]) pictures keep their place within a
//! refresh, but which place is chance, and a late frame moves it for good: MangoHud counts each
//! frame from the one before. Each picture then waits anywhere from nothing to a whole refresh for
//! its latch, or misses it. The capture cannot move them without holding them. The limiter can: a
//! limit a little lower brings each picture a little later.
//!
//! Where the latch is, the client's reports say (control message 0x5530), twice a second and with
//! an error of a millisecond. Where the pictures are, the times the host took them say, at once: not
//! the times they were sent, which vary by milliseconds with a picture's size. So the reports only keep the latch's place in the host's clock, and the limit follows the pictures.
//!
//! Each change of the limit costs a frame: MangoHud starts its limiter anew and lets the next one
//! through without a wait. It comes early by what the game leaves of a frame time, and those after
//! it with it. So the limit is left alone while the pictures are near their place. To move them it
//! is changed twice, there and back, and the two jumps, measured each time, are part of the way.
use crate::framegen::Rate;
use rubylight_protocol::phase_lock::Report;
use std::{collections::VecDeque, time::Instant};

/// How long before the latch the early edge of the pictures is held, in milliseconds. On an Odin 2
/// Portal at 120 Hz, 3 ms showed 99.8 % of them one refresh after the other; at 2 ms whole groups
/// missed the latch.
const MARGIN: f64 = 3.;
/// Pictures this much closer to the latch are moved, and this much further from it.
const CLOSER: f64 = 0.8;
const FURTHER: f64 = 1.4;
/// The most the pictures are moved, in milliseconds a second: the limit changes by 0.5 % and a
/// frame time at 120 Hz by 42 µs.
const FASTEST: f64 = 5.;
/// The most a display and a limiter are taken to be off their rates, in the same unit. A display's
/// rate was found 0.1 % from the one measured hours before.
const OFF_RATE: f64 = 2.;
/// MangoHud looks for a changed file every 0.1 s and then waits 0.1 s: a change takes this long in
/// the mean, and this long at most.
const TAKES: f64 = 0.15;
const TAKES_AT_MOST: f64 = 0.2;
/// Without a report for this long, the latch's place is no longer known.
const TIMEOUT: f64 = 3.;
/// Sent frames that say where the pictures are now.
const NOW: usize = 12;
const EVERY: f64 = 0.1;
/// Sent frames remembered: a report covers up to 256.
const FRAMES: usize = 256;

/// Where the latch is: the lead of a picture sent at a whole number of refreshes.
#[derive(Clone, Copy)]
struct Latch {
    lead: f64,
    /// How the lead grows, in milliseconds a second: the display is off the rate assumed.
    drift: f64,
    at: f64,
    target: f64,
    reports: u32,
    /// Reports in a row that say another place: one of them is a late burst on Wi-Fi.
    strays: u32,
}

/// The pictures since the limit was last left alone, to learn how far off it is.
#[derive(Clone, Copy)]
struct Hold {
    since: f64,
    first: f64,
    last: f64,
}

/// Places within a refresh are in milliseconds, times in seconds since `epoch`. A limit is given as
/// how much later each second it brings the pictures than `base`, in milliseconds.
#[derive(Default)]
pub struct LimitPhase {
    epoch: Option<Instant>,
    sent: VecDeque<f64>,
    base: Rate,
    /// The display's refresh in milliseconds: one of its refreshes at `base`, or an even part.
    period: f64,
    latch: Option<Latch>,
    /// The limit in force, and the one at which the pictures keep their place.
    limit: f64,
    level: f64,
    /// 1 while the pictures are moved later, -1 earlier, 0 while they are left.
    moving: f64,
    /// When the limit was changed, and how early the pictures were to be once that took effect,
    /// until it is compared.
    changed: f64,
    before: Option<f64>,
    /// How much later within a refresh the pictures are after a change of the limit.
    jump: f64,
    hold: Option<Hold>,
    outside: u32,
    /// Moves that did not last, and when the next may start.
    in_vain: i32,
    rest: f64,
    looked: f64,
}

/// `value` as a place within the refresh that starts at `from`.
fn within(value: f64, from: f64, period: f64) -> f64 {
    from + (value - from).rem_euclid(period)
}
fn nearest(value: f64, period: f64) -> f64 {
    within(value, -period / 2., period)
}

impl LimitPhase {
    fn seconds(&self, at: Instant) -> f64 {
        self.epoch.map_or(0., |epoch| {
            at.saturating_duration_since(epoch).as_secs_f64()
        })
    }
    /// A frame has left the host that it took from the capture at `at`.
    pub fn sent(&mut self, at: Instant) {
        self.epoch.get_or_insert(at);
        if self.sent.len() == FRAMES {
            self.sent.pop_front();
        }
        self.sent.push_back(self.seconds(at));
    }
    /// `at_120` milliseconds, less on a faster display.
    fn scaled(&self, at_120: f64) -> f64 {
        at_120.min(at_120 * self.period * 0.12)
    }
    /// The middle place of the last frames, and how far apart most of them are.
    fn place(&self, frames: usize) -> Option<(f64, f64)> {
        let last = *self.sent.back()? * 1e3;
        if frames == 0 || frames > self.sent.len() {
            return None;
        }
        // Around the last one, as a cluster can lie across the start of a refresh.
        let mut around: Vec<f64> = self
            .sent
            .range(self.sent.len() - frames..)
            .map(|at| nearest(at * 1e3 - last, self.period))
            .collect();
        around.sort_by(f64::total_cmp);
        let spread = around[frames * 9 / 10] - around[frames / 10];
        Some(((last + around[frames / 2]) % self.period, spread))
    }

    pub fn report(&mut self, report: &Report, now: Instant) {
        // Pictures ready at any time within a refresh: the game is not at its limit.
        if self.base.0 == 0 || report.period_ns == 0 || report.spread_ns > report.period_ns / 2 {
            return;
        }
        let base = 1e6 / f64::from(self.base.0);
        let refreshes = (base * 1e6 / f64::from(report.period_ns)).round().max(1.);
        if self.period != base / refreshes {
            self.period = base / refreshes;
            self.latch = None;
        }
        let frames = usize::from(report.frames).min(self.sent.len());
        // Moved in between, they say nothing about one place.
        let Some((place, _)) = self
            .place(frames)
            .filter(|(_, spread)| *spread <= self.scaled(2.5))
        else {
            return;
        };
        let (at, period) = (self.seconds(now), self.period);
        let lead = f64::from(report.lead_ns) / 1e6 + place;
        // Short of half a refresh, or early pictures would read as late ones.
        let target = MARGIN
            .max(f64::from(report.spread_ns) / 2e6)
            .min(period * 0.4);
        let stray = self.scaled(1.5);
        let new = Latch {
            lead,
            drift: 0.,
            at,
            target,
            reports: 1,
            strays: 0,
        };
        let Some(latch) = self.latch.as_mut().filter(|latch| at - latch.at < TIMEOUT) else {
            self.latch = Some(new);
            return;
        };
        let elapsed = at - latch.at;
        let expected = latch.lead + latch.drift * elapsed;
        let error = nearest(lead - expected, period);
        if error.abs() > stray {
            latch.strays += 1;
            if latch.strays == 3 {
                *latch = Latch {
                    drift: latch.drift,
                    ..new
                };
            }
            return;
        }
        latch.reports += 1;
        latch.lead = expected + error * (1. / f64::from(latch.reports)).max(0.2);
        if latch.reports > 4 {
            let drift = latch.drift + 0.03 * error / elapsed.max(0.2);
            latch.drift = drift.clamp(-OFF_RATE, OFF_RATE);
        }
        (latch.at, latch.target, latch.strays) = (at, target, 0);
    }

    /// Whether [`Self::take`] is to look again, ten times a second.
    pub fn due(&mut self, now: Instant) -> bool {
        let at = self.seconds(now);
        let due = at >= self.looked + EVERY;
        if due {
            self.looked = at;
        }
        due
    }
    /// The limit to set now, where it is to change. `base` is the one in force without this.
    pub fn take(&mut self, base: Rate, now: Instant) -> Option<Rate> {
        let at = self.seconds(now);
        if self.base != base {
            // The limiter was set to it. The latch keeps its place only at the same rate.
            *self = Self {
                epoch: self.epoch,
                sent: std::mem::take(&mut self.sent),
                base,
                jump: self.jump,
                looked: at,
                changed: at,
                ..Self::default()
            };
        }
        // Moved for longer than a whole refresh takes: the reports or the frames stopped.
        if self.moving != 0. && at > self.changed + TIMEOUT {
            self.before = None;
            return Some(self.change(at, self.level, 0.));
        }
        let latch = self
            .latch
            .filter(|latch| latch.reports >= 2 && at - latch.at < TIMEOUT)?;
        let last = NOW as f64 * 1e3 / f64::from(base.0);
        if at < self.changed + TAKES_AT_MOST + last {
            return None;
        }
        let (place, spread) = self.place(NOW)?;
        if self.sent[self.sent.len() - NOW] < at - 1.6 * last || spread > self.scaled(3.5) {
            return None;
        }
        // How much later the pictures should come.
        let early = latch.lead + latch.drift * (at - latch.at) - place - latch.target;
        if let Some(before) = self.before.take() {
            let moved = (self.limit - self.level) * (at - self.changed - TAKES);
            let error = nearest(before - moved - early - self.jump, self.period);
            self.jump = (self.jump + error / 2.).rem_euclid(self.period);
        }
        // The way that does not cross the latch, unless they are only just too close to it.
        let closest = 1. - latch.target;
        if self.moving != 0. {
            let left = within(
                (early - self.jump) * self.moving,
                -self.scaled(0.5),
                self.period,
            );
            let meanwhile = (self.limit - self.level) * TAKES;
            if left > meanwhile.abs() {
                return None;
            }
            self.before = Some(early - meanwhile);
            return Some(self.change(at, self.level, 0.));
        }
        let early = within(early, closest.min(0.), self.period);
        let jumped = self.scaled(0.8);
        match &mut self.hold {
            Some(hold) if (early - hold.last).abs() < jumped => hold.last = early,
            hold => {
                *hold = Some(Hold {
                    since: at,
                    first: early,
                    last: early,
                });
            }
        }
        if early > -self.scaled(CLOSER) && early < self.scaled(FURTHER) {
            self.outside = 0;
            return None;
        }
        self.outside += 1;
        if self.outside < 2 || at < self.rest {
            return None;
        }
        if let Some(hold) = self.hold.filter(|hold| at - hold.since > 0.8) {
            let held = at - hold.since;
            let drift = (hold.last - hold.first) / held * (held / 3.).min(1.);
            self.level = (self.level + drift).clamp(-OFF_RATE, OFF_RATE);
        }
        // A game that is not at its limit does not follow it: try less and less often.
        self.in_vain = if at - self.changed > 3. {
            0
        } else {
            (self.in_vain + 1).min(6)
        };
        self.rest = at + 0.25 * f64::from(1 << self.in_vain);
        let way = within(early - 2. * self.jump, closest.min(0.), self.period);
        let speed = (way.abs() * 2.).clamp(1., FASTEST);
        self.before = Some(early);
        Some(self.change(at, self.level + speed * way.signum(), way.signum()))
    }
    fn change(&mut self, at: f64, limit: f64, moving: f64) -> Rate {
        (self.changed, self.limit, self.moving) = (at, limit, moving);
        (self.hold, self.outside) = (None, 0);
        Rate((f64::from(self.base.0) * (1. - limit / 1e3)).round() as u32)
    }
}

#[cfg(test)]
mod tests;
