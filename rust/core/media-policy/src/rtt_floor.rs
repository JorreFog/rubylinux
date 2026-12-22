//! Rolling per-second RTT floor used by link-rate and adaptive-pacing queue detectors.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Rolling per-second minimum RTT over a fixed time window.
pub(crate) struct RttFloor {
    buckets: VecDeque<(Instant, Duration)>,
    window: Duration,
    max_buckets: usize,
}

impl RttFloor {
    pub(crate) fn new(window: Duration, max_buckets: usize) -> Self {
        Self {
            buckets: VecDeque::with_capacity(max_buckets),
            window,
            max_buckets,
        }
    }

    pub(crate) fn observe(&mut self, now: Instant, rtt: Duration) {
        match self.buckets.back_mut() {
            Some((at, low)) if now.saturating_duration_since(*at) < Duration::from_secs(1) => {
                *low = (*low).min(rtt);
            }
            _ => {
                if self.buckets.len() >= self.max_buckets {
                    self.buckets.pop_front();
                }
                self.buckets.push_back((now, rtt));
            }
        }
        while self
            .buckets
            .front()
            .is_some_and(|(at, _)| now.saturating_duration_since(*at) > self.window)
        {
            self.buckets.pop_front();
        }
    }

    pub(crate) fn floor(&self) -> Option<Duration> {
        self.buckets.iter().map(|(_, low)| *low).min()
    }

    pub(crate) fn span(&self) -> Duration {
        match (self.buckets.front(), self.buckets.back()) {
            (Some((oldest, _)), Some((newest, _))) => newest.saturating_duration_since(*oldest),
            _ => Duration::ZERO,
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.buckets.len()
    }

    pub(crate) fn clear(&mut self) {
        self.buckets.clear();
    }

    pub(crate) fn reset(&mut self, now: Instant, rtt: Duration) {
        self.buckets.clear();
        self.buckets.push_back((now, rtt));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracks_minimum_per_second_and_expires_old_buckets() {
        let start = Instant::now();
        let mut floor = RttFloor::new(Duration::from_secs(30), 32);
        assert_eq!(floor.floor(), None);

        floor.observe(start, Duration::from_millis(10));
        floor.observe(start + Duration::from_millis(200), Duration::from_millis(4));
        floor.observe(start + Duration::from_millis(500), Duration::from_millis(8));
        assert_eq!(floor.floor(), Some(Duration::from_millis(4)));
        assert_eq!(floor.len(), 1);
        assert_eq!(floor.span(), Duration::ZERO);

        floor.observe(start + Duration::from_secs(10), Duration::from_millis(6));
        assert_eq!(floor.len(), 2);
        assert_eq!(floor.span(), Duration::from_secs(10));

        floor.observe(start + Duration::from_secs(31), Duration::from_millis(12));
        assert_eq!(floor.floor(), Some(Duration::from_millis(6)));
        assert_eq!(floor.len(), 2);
        assert_eq!(floor.span(), Duration::from_secs(21));

        floor.reset(start + Duration::from_secs(32), Duration::from_millis(20));
        assert_eq!(floor.floor(), Some(Duration::from_millis(20)));
        assert_eq!(floor.len(), 1);
        assert_eq!(floor.span(), Duration::ZERO);

        floor.clear();
        assert_eq!(floor.floor(), None);
        assert_eq!(floor.len(), 0);
        assert_eq!(floor.span(), Duration::ZERO);
    }
}
