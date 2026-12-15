//! A bounded ring of past windows, kept in memory so a collector or ACS
//! outage loses nothing that happened during it: outputs read from the
//! ring and catch up when they can.
//!
//! The ring is bounded twice: by a count of windows, the configuration's,
//! and by BUDGET bytes, whichever is reached first. A pack's readings ride
//! in every window, and a home with a dozen clients makes each window tens
//! of kilobytes: by count alone, 288 of them outgrew an 8 MB container and
//! the kernel killed the agent. A busy home keeps fewer windows instead.
//!
//! Entries are closed windows as structured values, rendered to Bulk Data
//! JSON only when they are sent: rendered, a window with model paths runs
//! to about 1.5 KB per target, and a day of them (288) for the model's 32
//! targets would take the whole memory budget. Nothing is written to flash: the history
//! survives an outage, not a gateway reboot, because writing every window
//! wears the flash of a device with megabytes to spare.

use std::collections::VecDeque;

/// The most windows a configuration may keep.
pub const MAX_WINDOWS: usize = 2016;

/// The most bytes the held windows may take, as `push` is told them.
pub const BUDGET: usize = 2 * 1024 * 1024;

#[derive(Clone)]
pub struct History<T> {
    cap: usize,
    budget: usize,
    /// (sequence number, window, its size)
    items: VecDeque<(u64, T, usize)>,
    bytes: usize,
    next: u64,
}

impl<T> History<T> {
    pub fn new(cap: usize) -> History<T> {
        History {
            cap: cap.clamp(1, MAX_WINDOWS),
            budget: BUDGET,
            items: VecDeque::new(),
            bytes: 0,
            next: 0,
        }
    }

    /// Holds `window`, of about `size` bytes, dropping the oldest until
    /// the count and the budget allow it. The newest is always held.
    pub fn push(&mut self, window: T, size: usize) -> u64 {
        let seq = self.next;
        self.items.push_back((seq, window, size));
        self.bytes += size;
        self.next += 1;
        self.trim();
        seq
    }

    fn trim(&mut self) {
        while self.items.len() > 1 && (self.items.len() > self.cap || self.bytes > self.budget) {
            if let Some((_, _, size)) = self.items.pop_front() {
                self.bytes -= size;
            }
        }
    }

    /// Sequence number of the oldest window still held.
    pub fn oldest(&self) -> u64 {
        self.items.front().map(|(s, _, _)| *s).unwrap_or(self.next)
    }

    /// Sequence number the next window will get.
    pub fn next(&self) -> u64 {
        self.next
    }

    /// Up to `n` windows from sequence `from` (or the oldest held, if
    /// `from` has already been dropped), oldest first.
    pub fn from(&self, from: u64, n: usize) -> impl Iterator<Item = (u64, &T)> {
        let start = from.max(self.oldest());
        self.items
            .iter()
            .filter(move |(s, _, _)| *s >= start)
            .take(n)
            .map(|(s, w, _)| (*s, w))
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Every window held, oldest first.
    pub fn iter(&self) -> impl Iterator<Item = &T> {
        self.items.iter().map(|(_, w, _)| w)
    }

    /// Changes the capacity, dropping the oldest windows if it shrinks.
    pub fn resize(&mut self, cap: usize) {
        self.cap = cap.clamp(1, MAX_WINDOWS);
        self.trim();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_newest_windows() {
        let mut h = History::new(3);
        for i in 0..5 {
            h.push(format!("w{i}"), 1);
        }
        assert_eq!(h.len(), 3);
        assert_eq!(h.oldest(), 2);
        assert_eq!(h.next(), 5);
        let got: Vec<&str> = h.from(0, 10).map(|(_, r)| r.as_str()).collect();
        assert_eq!(
            got,
            ["w2", "w3", "w4"],
            "a cursor older than the ring starts at the oldest held"
        );
        let got: Vec<u64> = h.from(3, 1).map(|(s, _)| s).collect();
        assert_eq!(got, [3]);
    }

    #[test]
    fn capacity_is_bounded() {
        assert_eq!(History::<()>::new(0).cap, 1);
        assert_eq!(History::<()>::new(1_000_000).cap, MAX_WINDOWS);
        let mut h = History::new(5);
        for i in 0..5 {
            h.push(i, 1);
        }
        h.resize(2);
        assert_eq!(h.iter().copied().collect::<Vec<_>>(), [3, 4]);
    }

    #[test]
    fn bytes_are_bounded_and_the_newest_is_always_held() {
        let mut h = History::new(288);
        let size = BUDGET / 10;
        for i in 0..50 {
            h.push(i, size);
        }
        assert_eq!(h.len(), 10, "a busy home keeps fewer windows, not all 288");
        assert_eq!(h.oldest(), 40);
        assert!(h.bytes <= BUDGET);
        h.push(99, BUDGET * 3);
        assert_eq!(h.iter().copied().collect::<Vec<_>>(), [99]);
    }
}
