//! Parameter-only link between the instances loaded in one host process. No audio crosses it, so
//! it adds no latency: it only shares the Summing step and a count of live Channel instances.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};

/// Summing steps: the DSP quantizes the knob to 1/32, so a step fits in a byte.
pub const STEPS: u32 = 32;

pub fn step_of(summing: f32) -> u8 {
    (summing.clamp(0.0, 1.0) * STEPS as f32).round() as u8
}

/// Newest change wins: a millisecond stamp over the step makes `fetch_max` the whole protocol.
/// Stamp 0 is reserved for "nothing published", so real stamps start at 1.
pub fn pack(stamp_ms: u64, step: u8) -> u64 {
    (stamp_ms.max(1) << 8) | step as u64
}

pub fn unpack_step(packed: u64) -> u8 {
    packed as u8
}

pub struct Shared {
    summing: AtomicU64,
    channels: AtomicU32,
}

pub static SHARED: Shared = Shared::new();

impl Shared {
    pub const fn new() -> Self {
        Self { summing: AtomicU64::new(0), channels: AtomicU32::new(0) }
    }

    pub fn publish(&self, packed: u64) {
        self.summing.fetch_max(packed, Relaxed);
    }

    /// The shared step, `None` until some instance has published.
    pub fn step(&self) -> Option<u8> {
        match self.summing.load(Relaxed) {
            0 => None,
            p => Some(unpack_step(p)),
        }
    }

    pub fn channel_added(&self) {
        self.channels.fetch_add(1, Relaxed);
    }

    pub fn channel_removed(&self) {
        // Never below zero, so a stray extra call cannot wrap to 4 billion channels.
        let mut c = self.channels.load(Relaxed);
        while c > 0 {
            match self.channels.compare_exchange_weak(c, c - 1, Relaxed, Relaxed) {
                Ok(_) => break,
                Err(now) => c = now,
            }
        }
    }

    pub fn channels(&self) -> u32 {
        self.channels.load(Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newest_stamp_wins_whatever_the_order() {
        let s = Shared::new();
        assert_eq!(s.step(), None);
        s.publish(pack(200, 20));
        s.publish(pack(100, 7)); // an older session value loading late
        assert_eq!(s.step(), Some(20));
        s.publish(pack(300, 3));
        assert_eq!(s.step(), Some(3));
    }

    #[test]
    fn new_instance_never_overrides() {
        let s = Shared::new();
        s.publish(pack(5_000, 12));
        s.publish(pack(1, 32));
        assert_eq!(s.step(), Some(12));
    }

    #[test]
    fn step_zero_is_still_published() {
        let s = Shared::new();
        s.publish(pack(1, 0));
        assert_eq!(s.step(), Some(0));
    }

    #[test]
    fn channel_count_never_underflows() {
        let s = Shared::new();
        s.channel_added();
        s.channel_removed();
        s.channel_removed();
        assert_eq!(s.channels(), 0);
    }

    #[test]
    fn step_rounds_like_the_dsp() {
        assert_eq!(step_of(0.35), 11);
        assert_eq!(step_of(1.5), 32);
    }
}
