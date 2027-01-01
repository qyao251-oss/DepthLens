//! Shared public-feed diagnostics. A positive result is a short observation,
//! not a guarantee of lossless delivery or a check on historical coverage.
#[derive(Debug, Default)]
pub struct OkxSample {
    first: Option<u64>,
    book: Option<u64>,
    advances: usize,
    trade: Option<u64>,
    candle: Option<u64>,
}

impl OkxSample {
    pub fn observe_book(&mut self, ts: u64) {
        if let Some(prev) = self.book {
            // Replayed snapshots and idle duplicate messages cannot establish progress.
            if ts == prev {
                return;
            }
            if ts < prev || ts - prev > 10_000 {
                *self = Self::default();
            }
        }
        self.first.get_or_insert(ts);
        self.book = Some(ts);
        self.advances += 1;
    }

    pub fn observe_trade(&mut self, ts: u64) {
        self.trade = self.trade.max(Some(ts));
    }

    pub fn observe_candle(&mut self, ts: u64) {
        self.candle = Some(ts);
    }

    /// Returns the verified book, execution and minute timestamps, in milliseconds.
    pub fn aligned(&self, now: u64) -> Option<(u64, u64, u64)> {
        let (b, t, c) = (self.book?, self.trade?, self.candle?);
        let same_minute = |ts: u64| ts / 60_000 * 60_000 == c;
        (self.advances >= 10
            && b.saturating_sub(self.first?) >= 3_000
            && b.abs_diff(t) <= 5_000
            && now.abs_diff(b) <= 10_000
            && now.abs_diff(t) <= 15_000
            && b.max(t) <= now.saturating_add(2_000)
            && same_minute(now)
            && same_minute(b)
            && same_minute(t))
        .then_some((b, t, c))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> OkxSample {
        let mut sample = OkxSample::default();
        for n in 0..10 {
            sample.observe_book(60_000 + n * 400);
        }
        sample.observe_trade(63_500);
        sample.observe_candle(60_000);
        sample
    }

    #[test]
    fn current_minute_requires_all_three_aligned_streams() {
        let mut s = sample();
        assert_eq!(s.aligned(64_000), Some((63_600, 63_500, 60_000)));
        s.observe_candle(0);
        assert!(s.aligned(64_000).is_none());
        s.observe_candle(120_000);
        assert!(s.aligned(64_000).is_none());
        s.observe_candle(60_001);
        assert!(s.aligned(64_000).is_none());
    }

    #[test]
    fn rollover_waits_for_the_first_execution_in_the_new_bar() {
        let mut s = sample();
        s.trade = Some(59_900);
        assert!(s.aligned(64_000).is_none());
        s.observe_trade(63_900);
        s.observe_trade(59_800);
        assert!(s.aligned(64_000).is_some());
    }

    #[test]
    fn rejects_future_or_stalled_samples() {
        let s = sample();
        assert!(s.aligned(60_000).is_none());
        assert!(s.aligned(75_000).is_none());
        assert!(s.aligned(120_000).is_none());
    }

    #[test]
    fn duplicate_frames_do_not_count_as_progress() {
        let mut s = OkxSample::default();
        for n in 0..100 {
            s.observe_book(60_000 + n.min(8) * 400);
        }
        s.observe_trade(63_100);
        s.observe_candle(60_000);
        assert!(s.aligned(64_000).is_none());
        s.observe_book(63_600);
        assert!(s.aligned(64_000).is_some());
    }

    #[test]
    fn discontinuity_discards_previous_evidence() {
        for ts in [63_400, 74_000] {
            let mut s = sample();
            s.observe_book(ts);
            for n in 1..10 {
                s.observe_book(ts + n * 400);
            }
            assert!(s.aligned(ts + 4_000).is_none());
            s.observe_trade(ts + 3_700);
            s.observe_candle(60_000);
            assert!(s.aligned(ts + 4_000).is_some());
        }
    }
}
