//! The simulator's bottleneck: a capacity trace, one drop-tail queue measured in time, a base
//! one-way delay, and the loss processes, all in integer microseconds.
//!
//! Adapted from Punktfunk's `abr/sim/link.rs` (<https://github.com/punktfunk/punktfunk>,
//! Copyright (c) 2026 unom - Enrico Bühler, used under the MIT license); modified for Rubylight
//! in 2026: packets instead of a fluid byte queue, so every packet has an arrival time the
//! congestion controller's trendline can read, and loss drawn per packet in wire order.
//!
//! A packet waits for the packets ahead of it, then takes its own serialisation time at the
//! capacity in force; one that would wait longer than the buffer holds is refused (tail
//! drop). Airtime stalls carry nothing; cross traffic takes its share of the capacity.

use super::Rng;

/// One link's physical parameters. Every field is a rate, a time or a ratio, so a scenario
/// reads as the link it describes.
#[derive(Clone, Debug)]
pub(super) struct LinkCfg {
    /// Capacity steps `(from_ms, kbps)`, ascending. The last one holds.
    pub capacity: Vec<(u64, u32)>,
    /// Capacity wanders ± this many percent, re-drawn every `wander_ms`.
    pub wander_pct: u32,
    pub wander_ms: u64,
    /// Queue depth, in milliseconds of waiting.
    pub buffer_ms: u64,
    pub base_delay_ms: u64,
    /// Independent packet loss.
    pub loss_ppm: u32,
    /// Gilbert-Elliott, stepped per packet: odds to enter and leave the bad state, and the
    /// loss while in it.
    pub burst_in_ppm: u32,
    pub burst_out_ppm: u32,
    pub burst_loss_ppm: u32,
    /// Airtime stall: capacity 0 for the last `stall_ms` of every `stall_every_ms`.
    pub stall_every_ms: u64,
    pub stall_ms: u64,
    /// Foreign constant-rate traffic sharing the bottleneck.
    pub cross_kbps: u32,
}

impl Default for LinkCfg {
    fn default() -> Self {
        LinkCfg {
            capacity: vec![(0, 1_000_000)],
            wander_pct: 0,
            wander_ms: 60_000,
            buffer_ms: 50,
            base_delay_ms: 1,
            loss_ppm: 0,
            burst_in_ppm: 0,
            burst_out_ppm: 500_000,
            burst_loss_ppm: 0,
            stall_every_ms: 0,
            stall_ms: 0,
            cross_kbps: 0,
        }
    }
}

/// What became of one packet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Fate {
    /// Reached the client at this µs.
    Arrived(u64),
    /// Crossed the bottleneck and was lost after it (air loss).
    Lost,
    /// The queue was full: dropped before the bottleneck.
    Refused,
}

pub(super) struct Link {
    cfg: LinkCfg,
    rng: Rng,
    /// When the bottleneck has sent everything queued so far.
    busy_until_us: u64,
    wander_off: i64,
    wander_until_ms: u64,
    ge_bad: bool,
}

impl Link {
    pub(super) fn new(cfg: LinkCfg, seed: u64) -> Self {
        Link {
            cfg,
            rng: Rng::new(seed),
            busy_until_us: 0,
            wander_off: 0,
            wander_until_ms: 0,
            ge_bad: false,
        }
    }

    pub(super) fn base_delay_us(&self) -> u64 {
        self.cfg.base_delay_ms * 1_000
    }

    /// The trace's capacity at `now_ms` with the wander applied: what the buffer was sized
    /// for and what the metrics judge the stream against. Stalls and cross traffic aside.
    pub(super) fn nominal_kbps(&mut self, now_ms: u64) -> u32 {
        let mut base = self.cfg.capacity[0].1;
        for &(from, kbps) in &self.cfg.capacity {
            if now_ms >= from {
                base = kbps;
            }
        }
        if self.cfg.wander_pct > 0 {
            if now_ms >= self.wander_until_ms {
                let span = 2 * u64::from(self.cfg.wander_pct) + 1;
                self.wander_off = self.rng.below(span) as i64 - i64::from(self.cfg.wander_pct);
                self.wander_until_ms = now_ms + self.cfg.wander_ms;
            }
            base = (i64::from(base) * (100 + self.wander_off) / 100).max(1) as u32;
        }
        base
    }

    /// The end of the stall `t_us` falls in, if it does.
    fn stall_end_us(&self, t_us: u64) -> Option<u64> {
        let every = self.cfg.stall_every_ms * 1_000;
        if every == 0 || self.cfg.stall_ms == 0 {
            return None;
        }
        let into = t_us % every;
        (into >= every - self.cfg.stall_ms * 1_000).then(|| t_us - into + every)
    }

    /// How long a packet offered now would wait, µs: the queue delay.
    pub(super) fn queue_us(&self, now_us: u64) -> u64 {
        self.busy_until_us.saturating_sub(now_us)
    }

    /// Offer one packet of `bytes` at `t_us`. Offers must come in time order.
    pub(super) fn offer(&mut self, t_us: u64, bytes: u64) -> Fate {
        let nominal = self.nominal_kbps(t_us / 1_000);
        let capacity = nominal
            .saturating_sub(self.cfg.cross_kbps)
            .max(nominal / 20)
            .max(1);
        let mut start = self.busy_until_us.max(t_us);
        if let Some(end) = self.stall_end_us(start) {
            start = end;
        }
        if start - t_us > self.cfg.buffer_ms * 1_000 {
            return Fate::Refused;
        }
        // bits / kbps is ms; times 1000 is µs.
        let serialise_us = (bytes * 8_000).div_ceil(u64::from(capacity));
        self.busy_until_us = start + serialise_us;
        let random = self.cfg.loss_ppm > 0 && self.rng.chance_ppm(self.cfg.loss_ppm);
        let burst = if self.cfg.burst_in_ppm > 0 {
            self.ge_bad = if self.ge_bad {
                !self.rng.chance_ppm(self.cfg.burst_out_ppm)
            } else {
                self.rng.chance_ppm(self.cfg.burst_in_ppm)
            };
            self.ge_bad && self.rng.chance_ppm(self.cfg.burst_loss_ppm)
        } else {
            false
        };
        if random || burst {
            Fate::Lost
        } else {
            Fate::Arrived(self.busy_until_us + self.base_delay_us())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 8 Mbps is one byte a µs: a packet of 1000 bytes takes 1 ms, and the queue refuses
    /// what would wait past its depth.
    #[test]
    fn the_queue_serialises_at_the_capacity_and_refuses_past_its_depth() {
        let mut link = Link::new(
            LinkCfg {
                capacity: vec![(0, 8_000)],
                buffer_ms: 10,
                base_delay_ms: 2,
                ..LinkCfg::default()
            },
            1,
        );
        assert_eq!(link.offer(0, 1_000), Fate::Arrived(1_000 + 2_000));
        assert_eq!(link.offer(0, 1_000), Fate::Arrived(2_000 + 2_000));
        for _ in 0..8 {
            link.offer(0, 1_000);
        }
        assert_eq!(link.queue_us(0), 10_000);
        assert_eq!(
            link.offer(0, 1_000),
            Fate::Arrived(11_000 + 2_000),
            "exactly full"
        );
        assert_eq!(link.offer(0, 1_000), Fate::Refused);
        assert_eq!(link.offer(5_000, 1_000), Fate::Arrived(12_000 + 2_000));
    }

    #[test]
    fn a_stall_carries_nothing_while_it_lasts() {
        let mut link = Link::new(
            LinkCfg {
                capacity: vec![(0, 8_000)],
                buffer_ms: 200,
                base_delay_ms: 0,
                stall_every_ms: 1_000,
                stall_ms: 100,
                ..LinkCfg::default()
            },
            2,
        );
        assert_eq!(link.offer(950_000, 1_000), Fate::Arrived(1_001_000));
    }

    #[test]
    fn independent_loss_spends_its_ppm_and_a_clean_link_draws_nothing() {
        let mut link = Link::new(
            LinkCfg {
                loss_ppm: 10_000,
                buffer_ms: 1_000_000,
                ..LinkCfg::default()
            },
            3,
        );
        let lost = (0..100_000)
            .filter(|i| link.offer(*i, 100) == Fate::Lost)
            .count();
        assert!((900..=1_100).contains(&lost), "1 % of 100 000: {lost}");
        let mut clean = Link::new(LinkCfg::default(), 4);
        assert!((0..1_000).all(|i| matches!(clean.offer(i * 100, 100), Fate::Arrived(_))));
    }

    #[test]
    fn capacity_wander_stays_inside_its_band() {
        let mut link = Link::new(
            LinkCfg {
                capacity: vec![(0, 12_000)],
                wander_pct: 30,
                wander_ms: 100,
                ..LinkCfg::default()
            },
            5,
        );
        for t in 0..5_000 {
            let c = link.nominal_kbps(t);
            assert!((8_400..=15_600).contains(&c), "{c} kbps is outside ±30 %");
        }
    }
}
