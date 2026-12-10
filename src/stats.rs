//! Per-target aggregation over a reporting window, in the data model's
//! units: counts, and round trip times in microseconds.
//!
//! A window holds at most `WindowSeconds / Interval` samples (60 at the
//! defaults), so percentiles are computed exactly from the samples rather
//! than from a histogram. The sample buffer is capped so a misconfigured
//! interval cannot grow memory without bound.

/// Upper bound on samples kept per window, whatever the configuration.
pub const MAX_SAMPLES: usize = 4096;

#[derive(Debug, Default)]
pub struct Window {
    rtts_us: Vec<u32>,
    sent: u32,
    lost: u32,
    errors: u32,
}

/// `Target.{i}.Result.`: round trips in microseconds, `None` when nothing
/// was answered.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Summary {
    pub sent: u32,
    pub received: u32,
    pub lost: u32,
    pub errors: u32,
    pub min: Option<u32>,
    pub avg: Option<u32>,
    pub max: Option<u32>,
    pub p95: Option<u32>,
    pub p99: Option<u32>,
    /// Mean absolute difference between consecutive answered probes, in
    /// the order they were sent (the RFC 3550 interarrival idea, without
    /// its smoothing, over one window).
    pub jitter: Option<u32>,
}

impl Summary {
    /// Whether the window crossed a target's thresholds (0 disables one):
    /// p95 round trip above `latency_us`, or loss above `loss_percent`.
    pub fn degraded(&self, latency_us: u32, loss_percent: u32) -> bool {
        self.crossed(latency_us, loss_percent).is_some()
    }

    /// The threshold the window crossed, as the `Degraded!` event states
    /// it: metric, the window's value and the threshold. Loss wins when
    /// both are crossed, since a lossy window's round trips are the
    /// survivors'.
    pub fn crossed(&self, latency_us: u32, loss_percent: u32) -> Option<(&'static str, u32, u32)> {
        if loss_percent > 0 && self.sent > 0 && self.lost * 100 > loss_percent * self.sent {
            return Some(("Loss", self.loss_percent(), loss_percent));
        }
        match self.p95 {
            Some(p) if latency_us > 0 && p > latency_us => Some(("Latency", p, latency_us)),
            _ => None,
        }
    }

    /// The window's loss in whole percent.
    pub fn loss_percent(&self) -> u32 {
        if self.sent == 0 {
            0
        } else {
            self.lost * 100 / self.sent
        }
    }
}

impl Window {
    pub fn record_rtt(&mut self, rtt_us: u32) {
        self.sent += 1;
        if self.rtts_us.len() < MAX_SAMPLES {
            self.rtts_us.push(rtt_us);
        }
    }

    pub fn record_loss(&mut self) {
        self.sent += 1;
        self.lost += 1;
    }

    /// A probe that could not be sent at all (no route, socket refused).
    /// Counted apart from loss: it says the agent could not measure, not
    /// that the network dropped something.
    pub fn record_error(&mut self) {
        self.errors += 1;
    }

    /// Summarises the window and starts the next one.
    pub fn take(&mut self) -> Summary {
        let s = summarise(&self.rtts_us, self.sent, self.lost, self.errors);
        self.rtts_us.clear();
        self.sent = 0;
        self.lost = 0;
        self.errors = 0;
        s
    }
}

fn summarise(rtts: &[u32], sent: u32, lost: u32, errors: u32) -> Summary {
    let mut s = Summary {
        sent,
        received: sent - lost,
        lost,
        errors,
        ..Summary::default()
    };
    if rtts.is_empty() {
        return s;
    }
    if rtts.len() > 1 {
        let sum: u64 = rtts
            .windows(2)
            .map(|w| (w[0] as i64 - w[1] as i64).unsigned_abs())
            .sum();
        s.jitter = Some((sum / (rtts.len() as u64 - 1)) as u32);
    }
    let mut sorted = rtts.to_vec();
    sorted.sort_unstable();
    let total: u64 = sorted.iter().map(|&v| v as u64).sum();
    s.min = Some(sorted[0]);
    s.max = sorted.last().copied();
    s.avg = Some((total / sorted.len() as u64) as u32);
    s.p95 = Some(percentile(&sorted, 95));
    s.p99 = Some(percentile(&sorted, 99));
    s
}

/// Nearest-rank percentile of sorted samples.
fn percentile(sorted: &[u32], p: usize) -> u32 {
    let rank = (p * sorted.len()).div_ceil(100).max(1);
    sorted[rank - 1]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summarises_and_resets() {
        let mut w = Window::default();
        for v in [10_000, 12_000, 11_000, 30_000] {
            w.record_rtt(v);
        }
        w.record_loss();
        let s = w.take();
        assert_eq!((s.sent, s.received, s.lost), (5, 4, 1));
        assert_eq!(s.loss_percent(), 20);
        assert_eq!(
            (s.min, s.max, s.avg),
            (Some(10_000), Some(30_000), Some(15_750))
        );
        assert_eq!(s.p95, Some(30_000));
        // |10-12| + |12-11| + |11-30| ms = 22 ms over 3 pairs.
        assert_eq!(s.jitter, Some(7_333));
        assert_eq!(w.take().sent, 0);
    }

    #[test]
    fn all_lost_has_no_latency() {
        let mut w = Window::default();
        w.record_loss();
        w.record_loss();
        let s = w.take();
        assert_eq!(s.loss_percent(), 100);
        assert_eq!((s.avg, s.jitter), (None, None));
    }

    #[test]
    fn errors_are_not_loss() {
        let mut w = Window::default();
        w.record_error();
        let s = w.take();
        assert_eq!((s.sent, s.lost, s.errors), (0, 0, 1));
    }

    #[test]
    fn thresholds() {
        let mut w = Window::default();
        for v in [1_000; 19] {
            w.record_rtt(v);
        }
        w.record_rtt(90_000);
        let s = w.take();
        assert!(!s.degraded(0, 0), "both checks off");
        assert!(!s.degraded(50_000, 0), "p95 of 20 samples is the 19th");
        assert!(s.degraded(500, 0));
        let mut w = Window::default();
        for _ in 0..9 {
            w.record_rtt(1_000);
        }
        w.record_loss();
        let s = w.take();
        assert!(!s.degraded(0, 10), "10% loss is not above 10%");
        assert!(s.degraded(0, 5));
    }

    #[test]
    fn percentile_nearest_rank() {
        let v: Vec<u32> = (1..=100).collect();
        assert_eq!(percentile(&v, 95), 95);
        assert_eq!(percentile(&v, 99), 99);
        assert_eq!(percentile(&[7], 99), 7);
    }

    #[test]
    fn samples_are_bounded() {
        let mut w = Window::default();
        for _ in 0..MAX_SAMPLES + 10 {
            w.record_rtt(1000);
        }
        assert_eq!(w.rtts_us.len(), MAX_SAMPLES);
        assert_eq!(w.take().sent as usize, MAX_SAMPLES + 10);
    }
}
