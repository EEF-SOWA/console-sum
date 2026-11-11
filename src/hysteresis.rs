//! Jiles-Atherton hysteresis for the console output transformer.
//!
//! A plain `tanh` is odd-symmetric and memoryless, so it can never make even harmonics or the
//! B-H loop a real iron core leaves behind. This integrates the JA magnetization in the *field*
//! domain instead: the loop shape then does not depend on the sample rate, only on the field step.

/// `coth(x) - 1/x`, the Langevin-like anhysteretic shape. Series near zero, exponential far out.
fn langevin(x: f32) -> f32 {
    let ax = x.abs();
    // coth(x) - 1/x cancels catastrophically in f32 below |x| ~ 0.3, so the series carries the
    // whole middle: x/3 - x^3/45 + 2x^5/945 is exact to f32 there.
    if ax < 0.25 {
        x / 3.0 + x * x * x * (-1.0 / 45.0 + x * x * (2.0 / 945.0))
    } else {
        let t = (-2.0 * ax).exp();
        ((1.0 + t) / (1.0 - t)) * x.signum() - 1.0 / x
    }
}

#[derive(Clone, Copy)]
pub struct Hysteresis {
    ms: f32,
    a: f32,
    k: f32,
    alpha: f32,
    c: f32,
    inv_norm: f32,
    m: f32,
    man_prev: f32,
    h_prev: f32,
}

impl Default for Hysteresis {
    fn default() -> Self {
        // Ms, a, k, alpha, c: a soft nickel-iron core that starts bending well below full scale.
        let mut h = Self {
            ms: 0.0,
            a: 0.0,
            k: 0.0,
            alpha: 0.0,
            c: 0.0,
            inv_norm: 1.0,
            m: 0.0,
            man_prev: 0.0,
            h_prev: 0.0,
        };
        h.set_params(1.0, 0.30, 0.15, 0.10, 0.20);
        h
    }
}

impl Hysteresis {
    /// `ms` saturation, `a` pinning width, `k` coercivity, `alpha` mean-field coupling,
    /// `c` reversibility. All in field units.
    pub fn set_params(&mut self, ms: f32, a: f32, k: f32, alpha: f32, c: f32) {
        self.ms = ms.max(1e-3);
        self.a = a.max(1e-3);
        self.k = k.max(1e-4);
        self.c = c.clamp(0.0, 0.9);
        // Initial susceptibility. alpha*chi has to stay below 1 or the mean field runs away.
        let chi = self.ms / (3.0 * self.a);
        // alpha*chi*c has to stay below 1 or the mean field runs away.
        self.alpha = alpha.clamp(0.0, 0.9 / (chi * self.c.max(1e-3)));
        // Divide out the small-signal slope so inserting the model does not change the gain.
        // Above the pinning rate M tracks mostly the reversible branch, so that is the slope to
        // normalize against; a slow sweep sees the steeper full loop, which is the point.
        let ac = self.c * chi / (1.0 - self.alpha * self.c * chi);
        self.inv_norm = 1.0 / (1.0 + ac);
    }

    /// The memoryless part of the curve at `h`, given the current state. Used to prime the
    /// differentiator so enabling the core does not start with a step from zero.
    pub fn value(&self, h: f32) -> f32 {
        (h + self.m) * self.inv_norm
    }

    /// Adopts `h` as the resting field without moving the magnetization: lets the caller start a
    /// signal path at a standing bias without the first sample looking like a step.
    pub fn prime(&mut self, h: f32) {
        self.h_prev = h;
        self.man_prev = self.ms * langevin((h + self.alpha * self.m) / self.a);
    }

    pub fn reset(&mut self) {
        self.m = 0.0;
        self.man_prev = 0.0;
        self.h_prev = 0.0;
    }

    pub fn process(&mut self, h: f32) -> f32 {
        let he = h + self.alpha * self.m;
        let man = self.ms * langevin(he / self.a);
        let d = man - self.m;
        let dh = h - self.h_prev;

        if dh != 0.0 {
            // Irreversible wall motion: dM = (Man-M) dH / (k sign(dH) - alpha (Man-M)).
            // Signed dH and sign(dH) both matter -- using |dH| alone ratchets the state upward
            // once per cycle and the core walks away from zero.
            let den = self.k * dh.signum() - self.alpha * d;
            let den = if den.abs() < 0.05 * self.k { 0.05 * self.k * den.signum() } else { den };
            let rev = self.c * (man - self.man_prev);
            // Clamped so the state can reach the anhysteretic curve in one step but never
            // overshoot past it -- that is what keeps a large field jump from diverging.
            let lim = (1.0 - self.c) * d;
            let irr = ((1.0 - self.c) * d * dh / den).clamp(lim.min(0.0), lim.max(0.0));
            self.m = flush(self.m + irr + rev);
        }

        self.man_prev = man;
        self.h_prev = h;
        self.m = self.m.clamp(-2.0 * self.ms, 2.0 * self.ms);
        flush((h + self.m) * self.inv_norm)
    }
}

fn flush(x: f32) -> f32 {
    if x.abs() < 1e-20 {
        0.0
    } else {
        x
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48000.0;

    fn gain_db(h: &mut Hysteresis, amp: f32, freq: f32) -> f32 {
        let n = 48000;
        let mut out = 0.0f64;
        let mut inp = 0.0f64;
        let mut sum = 0.0f64;
        let mut cnt = 0.0f64;
        let mut ys = Vec::new();
        for i in 0..n {
            let x = amp * (freq * std::f32::consts::TAU * i as f32 / SR).sin();
            let y = h.process(x);
            // Skip the first quarter second so the loop settles.
            if i > 12000 {
                ys.push(y as f64);
                inp += (x * x) as f64;
                sum += y as f64;
                cnt += 1.0;
            }
        }
        // AC gain: the core keeps some remanence, and that DC would otherwise swamp the RMS.
        let mean = sum / cnt;
        for y in ys {
            let d = y - mean;
            out += d * d;
        }
        10.0 * (out / inp).log10() as f32
    }

    #[test]
    fn small_signal_unity_gain() {
        let mut h = Hysteresis::default();
        // 1 % of the saturation field.
        let db = gain_db(&mut h, 0.003, 1000.0);
        assert!(db.abs() < 1.0, "small-signal gain {db} dB");
    }

    #[test]
    fn loop_is_open() {
        let mut h = Hysteresis::default();
        let amp = 0.6;
        let n = 48000;
        // Slow triangle so the whole loop is swept, 10 Hz.
        let mut up = Vec::new();
        for i in 0..n {
            let t = i as f32 / SR;
            let phase = (10.0 * t).fract();
            let x = amp * (4.0 * phase - 1.0);
            let y = h.process(x);
            up.push((x, y));
        }
        // Compare the two branches at the same field: find pairs whose field is close but whose
        // slope history differs (rising vs falling).
        let mid = amp * 0.5;
        let rising = up.iter().rev().find(|(x, _)| *x > mid).map(|(_, y)| *y).unwrap_or(0.0);
        let falling = up.iter().find(|(x, _)| *x > mid).map(|(_, y)| *y).unwrap_or(0.0);
        let diff = (rising - falling).abs();
        assert!(diff > 0.05 * mid, "no loop: branches differ by {diff}");
    }

    #[test]
    fn no_nan_for_extremes() {
        let mut h = Hysteresis::default();
        let mut s = 12345u64;
        for i in 0..1_000_000u64 {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let x = ((s >> 40) as f32 / (1u32 << 24) as f32 - 0.5) * 2e4;
            let y = h.process(x);
            assert!(y.is_finite(), "NaN at {i}");
            if i % 1000 == 0 {
                assert!(h.m.is_finite() && h.m.abs() <= 2.0 * h.ms);
            }
        }
        for _ in 0..100_000 {
            assert!(h.process(0.0).is_finite());
        }
    }

    /// Remanence is physically right but must not reach denormal territory.
    #[test]
    fn denormals_flush() {
        let mut h = Hysteresis::default();
        for i in 0..10_000 {
            let x = 1e-30 * (i % 3) as f32;
            h.process(x);
        }
        assert_eq!(h.m, 0.0, "tiny state did not flush");
        assert_eq!(h.process(0.0), 0.0);
    }

    #[test]
    fn asymmetry_produces_even_harmonics() {
        // Separate instances: a core left magnetized by the biased run would leak a DC offset
        // into the symmetric one and the test would pass for the wrong reason.
        let mut biased = Hysteresis::default();
        let mut plain = Hysteresis::default();
        let n = 96000;
        let mut sum_biased = 0.0f32;
        let mut sum_plain = 0.0f32;
        for i in 0..n {
            let t = i as f32 / SR;
            let s = (100.0 * std::f32::consts::TAU * t).sin();
            let yb = biased.process(0.5 + 0.25 * s);
            let yp = plain.process(0.25 * s);
            if i > 12000 {
                sum_biased += yb;
                sum_plain += yp;
            }
        }
        let n = n - 12000;
        assert!(sum_biased / n as f32 > 0.05, "no DC response: {}", sum_biased / n as f32);
        assert!((sum_plain / n as f32).abs() < 0.02, "odd symmetry broken: {}", sum_plain / n as f32);
    }

    #[test]
    fn state_stays_bounded_over_a_long_tone() {
        let mut h = Hysteresis::default();
        for i in 0..480_000 {
            let t = i as f32 / SR;
            let y = h.process(0.4 * (440.0 * std::f32::consts::TAU * t).sin());
            assert!(y.is_finite());
        }
        assert!(h.m.abs() <= 2.0 * h.ms);
    }

}

