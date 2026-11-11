//! Console summing core. No `nih_plug` here so it builds and tests on its own.
//!
//! Channel insert encodes `f(x) = x - a*x^3` (after a per-instance tolerance EQ). The DAW then sums
//! those encodes linearly, which is the only point where real summing happens. The bus insert
//! decodes with `f^-1`, so one channel cancels exactly while N channels produce intermodulation
//! that grows with N -- the whole trick (see docs/2026-11-11-summing-plugin-design.md).

use std::f32::consts::TAU;

use crate::hysteresis::Hysteresis;

/// Level scale into the cubic. Keeps a normal mix inside the decode's monotonic region.
const S: f32 = 0.5;
/// Soft clamp starts at this fraction of the decode limit.
const KNEE: f32 = 0.9;
/// L/R bleed at Drive 0 and Drive 1, dB. A fan port bleeds more the harder the console is pushed.
const CT_DB_MIN: f32 = -74.0;
const CT_DB_MAX: f32 = -60.0;
/// Time constant for knob and seed changes. Short enough not to smear, long enough not to click.
const SMOOTH_SECONDS: f32 = 0.02;
/// Tolerance-EQ crossfade after a Random roll.
const XFADE_SECONDS: f32 = 0.03;
/// Flux scale that puts 50 Hz at 0 dBFS around the saturation knee.
const FLUX_SCALE: f32 = 12.0;

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub summing: f32,
    pub drive: f32,
    pub channels: u32,
    pub seed: u64,
}

impl Default for Settings {
    fn default() -> Self {
        Self { summing: 0.35, drive: 0.30, channels: 16, seed: 0 }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Channel,
    Bus,
}

/// Per-block extras for the bus instance: nothing here is needed in Channel mode.
#[derive(Clone, Copy, Default)]
pub struct BusFeed<'a> {
    /// 0 bleeds from this bus's own opposite channel, 1 from the sidechain.
    pub bleed: f32,
    /// 0 leaves the power supply alone, 1 lets the sidechain drag it down.
    pub load: f32,
    /// Routed sidechain, `None` when nothing is routed (or the host hands us silence).
    pub sc: Option<(&'a [f32], &'a [f32])>,
    /// A second routed bus. It only adds to the supply load; Bleed never reads it.
    pub sc_load: Option<(&'a [f32], &'a [f32])>,
    /// Only the cubic pair: tolerance EQ, crosstalk, transformer, bandwidth and noise are off.
    pub clean: bool,
}

/// Keeps decaying state out of the denormal range, where every sample costs a trap.
fn flush(x: f32) -> f32 {
    if x.abs() < 1e-20 {
        0.0
    } else {
        x
    }
}

// ---------------------------------------------------------------- cubic core

/// Monotonic boundary of `x - a*x^3`, in encode units.
fn limit(a: f32) -> f32 {
    (1.0 / (3.0 * a)).sqrt()
}

fn encode(x: f32, a: f32) -> f32 {
    let u = S * x;
    u - a * u * u * u
}

fn soft_clamp(y: f32, a: f32) -> f32 {
    // 2L/3 is where the cubic turns around; past it there is no unique inverse any more.
    let lim = 2.0 * limit(a) / 3.0;
    let knee = KNEE * lim;
    let ay = y.abs();
    if ay <= knee {
        y
    } else {
        (knee + (lim - knee) * ((ay - knee) / (lim - knee)).tanh()).copysign(y)
    }
}

/// `f^-1` by Newton. Starts at the cubic-tail guess `y + a*y^3`, which is already within a few
/// percent, then converges quadratically. Six steps clears f32 even near the monotonic boundary;
/// clamping every step means no input can make it diverge.
fn inv_cubic(y: f32, a: f32) -> f32 {
    let lim = limit(a);
    let mut x = (y + a * y * y * y).clamp(-lim, lim);
    for _ in 0..6 {
        let f = x - a * x * x * x - y;
        let df = 1.0 - 3.0 * a * x * x;
        if df < 1e-4 {
            break;
        }
        x = (x - f / df).clamp(-lim, lim);
    }
    x
}

fn decode(y: f32, a: f32) -> f32 {
    inv_cubic(soft_clamp(y, a), a) / S
}

// ---------------------------------------------------------------- primitives

fn splitmix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Next splitmix value as 0..1.
fn rand01(h: &mut u64) -> f32 {
    (splitmix64(h) >> 40) as f32 / (1u32 << 24) as f32
}

/// Decorrelated white noise in [0, 1).
#[derive(Clone, Copy, Default)]
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f32 {
        (splitmix64(&mut self.0) >> 40) as f32 / (1u32 << 24) as f32
    }
}

/// Transposed direct form II, so it survives parameter jumps without blowing up.
#[derive(Clone, Copy, Default)]
struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl Biquad {
    /// RBJ peaking EQ.
    fn peaking(sr: f32, fc: f32, q: f32, gain_db: f32) -> Self {
        let amp = 10f32.powf(gain_db / 40.0);
        let w0 = TAU * (fc / sr).clamp(1.0 / 64.0, 0.45);
        let (sn, cs) = w0.sin_cos();
        let alpha = sn / (2.0 * q.max(0.1));
        let a0 = 1.0 + alpha / amp;
        Self {
            b0: (1.0 + alpha * amp) / a0,
            b1: (-2.0 * cs) / a0,
            b2: (1.0 - alpha * amp) / a0,
            a1: (-2.0 * cs) / a0,
            a2: (1.0 - alpha / amp) / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = flush(self.b1 * x - self.a1 * y + self.z2);
        self.z2 = flush(self.b2 * x - self.a2 * y);
        y
    }
}

#[derive(Clone, Copy, Default)]
struct OnePole {
    a: f32,
    z: f32,
}

impl OnePole {
    fn coef(fc: f32, sr: f32) -> f32 {
        1.0 - (-TAU * fc / sr).exp()
    }

    fn process(&mut self, x: f32) -> f32 {
        self.z = flush(self.z + self.a * (x - self.z));
        self.z
    }
}

#[derive(Clone, Copy)]
struct DcBlock {
    r: f32,
    x1: f32,
    y1: f32,
}

impl Default for DcBlock {
    fn default() -> Self {
        Self { r: 0.998, x1: 0.0, y1: 0.0 }
    }
}

impl DcBlock {
    fn process(&mut self, x: f32) -> f32 {
        // 15 Hz: the flux integrator's own 4 Hz decay would otherwise survive as a long DC tail.
        let y = x - self.x1 + self.r * self.y1;
        self.x1 = flush(x);
        self.y1 = flush(y);
        y
    }
}

/// Fixed-capacity delay. 64 samples covers 0.2 ms up to 192 kHz plus slack.
#[derive(Clone, Copy)]
struct Delay<const N: usize> {
    buf: [f32; N],
    pos: usize,
}

impl<const N: usize> Default for Delay<N> {
    fn default() -> Self {
        Self { buf: [0.0; N], pos: 0 }
    }
}

impl<const N: usize> Delay<N> {
    /// Reads `n` samples back; `n == 0` is the current input.
    fn tap(&mut self, x: f32, n: usize) -> f32 {
        let n = n.min(N - 1);
        let out = self.buf[(self.pos + N - n) % N];
        self.buf[self.pos] = x;
        self.pos = (self.pos + 1) % N;
        out
    }
}

// ---------------------------------------------------------------- bus sections

/// Highpass (+6 dB/oct above the corner) into a short delay: the comb ripple is the point.
#[derive(Clone, Copy, Default)]
struct Crosstalk {
    lp: OnePole,
    delay: Delay<64>,
    delay_len: usize,
}

impl Crosstalk {
    fn process(&mut self, x: f32) -> f32 {
        let hp = x - self.lp.process(x);
        self.delay.tap(hp, self.delay_len)
    }
}

/// Flux saturation: integrate (the low end saturates first), run the core, differentiate back.
#[derive(Clone, Copy)]
struct Transformer {
    hyst: Hysteresis,
    phi: f32,
    u_prev: f32,
    dc: DcBlock,
    on: bool,
    /// Leaky-integrator coefficient; a per-unit corner so no two instances sound the same.
    alpha: f32,
    g_tgt: f32,
    g_cur: f32,
    bias_tgt: f32,
    bias_cur: f32,
    /// False until the differentiator has been primed to the core's standing output.
    primed: bool,
}

impl Default for Transformer {
    fn default() -> Self {
        Self {
            hyst: Hysteresis::default(),
            phi: 0.0,
            u_prev: 0.0,
            dc: DcBlock::default(),
            on: false,
            alpha: 0.0,
            g_tgt: 1.0,
            g_cur: 1.0,
            bias_tgt: 0.0,
            bias_cur: 0.0,
            primed: false,
        }
    }
}

impl Transformer {
    fn process(&mut self, x: f32, sm: f32, load: f32) -> f32 {
        if !self.on {
            self.phi = 0.0;
            self.u_prev = 0.0;
            self.dc = DcBlock { r: self.dc.r, ..DcBlock::default() };
            self.hyst.reset();
            self.primed = false;
            return x;
        }
        self.g_cur += sm * (self.g_tgt - self.g_cur);
        self.bias_cur += sm * (self.bias_tgt - self.bias_cur);

        // Loading pushes the core harder; the same factor comes back out of the differentiator,
        // so the level holds while the distortion does not.
        let g = self.g_cur * load;
        self.phi = flush(self.alpha * self.phi + x);
        let h = self.phi * g + self.bias_cur;
        if !self.primed {
            // The core sits at its standing output the moment it is enabled; without this the
            // first sample differentiates against zero and thumps.
            self.hyst.prime(h);
            self.u_prev = self.hyst.value(h);
            self.primed = true;
        }
        let u = self.hyst.process(h);
        // Differentiating an integrator returns the input, so undo the same scale.
        let y = (u - self.u_prev) / g;
        self.u_prev = flush(u);
        self.dc.process(y)
    }

    fn snap(&mut self) {
        self.g_cur = self.g_tgt;
        self.bias_cur = self.bias_tgt;
        self.primed = false;
    }
}

// ---------------------------------------------------------------- console

pub struct Console {
    sr: f32,
    settings: Settings,
    /// `a` ramps so moving the Summing knob does not zipper the decode curve.
    a_tgt: f32,
    a_cur: f32,
    sm: f32,
    /// (seed, sample rate) the tolerance EQ was built for.
    eq_key: (u64, f32),
    eq: [Biquad; 2],
    eq_old: [Biquad; 2],
    xf: f32,
    xf_step: f32,
    ct: [Crosstalk; 2],
    trans: [Transformer; 2],
    bw: [OnePole; 2],
    noise: [Rng; 2],
    noise_lp: [OnePole; 2],
    noise_amp: f32,
    ct_gain: f32,
    /// Unloaded bandwidth corner, before the supply sag takes its cut.
    fc_base: f32,
    /// Smoothed sidechain level, 0..1 in dB below full scale.
    load_env: f32,
    /// 1.0 unloaded, up to 1.35 at full load.
    load: f32,
    /// Drive is above zero; the transformer also needs `!clean` to run.
    drive_on: bool,
    clean: bool,
    /// Set when a bus input reached the soft clamp's knee; cleared by `take_clip`.
    clipped: bool,
}

impl Console {
    pub fn new(sample_rate: f32) -> Self {
        let mut c = Self {
            sr: 0.0,
            settings: Settings::default(),
            a_tgt: 0.05,
            a_cur: 0.05,
            sm: 1.0,
            eq_key: (u64::MAX, 0.0),
            eq: [Biquad::default(); 2],
            eq_old: [Biquad::default(); 2],
            xf: 1.0,
            xf_step: 1.0,
            ct: [Crosstalk::default(); 2],
            trans: [Transformer::default(); 2],
            bw: [OnePole::default(); 2],
            noise: [Rng::default(); 2],
            noise_lp: [OnePole::default(); 2],
            noise_amp: 0.0,
            ct_gain: 0.0,
            fc_base: 22000.0,
            load_env: 0.0,
            load: 1.0,
            clipped: false,
            drive_on: false,
            clean: false,
        };
        c.set_sample_rate(sample_rate);
        c
    }

    pub fn reset(&mut self) {
        let (s, sr) = (self.settings, self.sr);
        *self = Self::new(sr);
        self.set(s);
        self.snap();
    }

    pub fn set_sample_rate(&mut self, sr: f32) {
        self.sr = sr.max(8000.0);
        self.sm = 1.0 - (-1.0 / (SMOOTH_SECONDS * self.sr)).exp();
        self.xf_step = 1.0 / (XFADE_SECONDS * self.sr);
        self.eq_key = (u64::MAX, 0.0);
        let s = self.settings;
        self.set(s);
        self.snap();
    }

    /// Everything derived from the knob positions and the seed. Called once per block.
    pub fn set(&mut self, s: Settings) {
        self.settings = s;
        // Quantized so a channel instance and the bus instance always agree on `a`.
        let k = (s.summing.clamp(0.0, 1.0) * 32.0).round() / 32.0;
        self.a_tgt = 0.05 + 0.30 * k * k;

        let n = s.channels.max(1) as f32;
        let drive = s.drive.clamp(0.0, 1.0);

        self.drive_on = drive > 1e-4;

        // One seed stream drives every per-unit deviation, each side independently.
        for side in 0..2 {
            let mut h = s.seed ^ (side as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
            let (r1, r2, r3) = (rand01(&mut h), rand01(&mut h), rand01(&mut h));

            let t = &mut self.trans[side];
            // 4 Hz +-20%: how much of the low end the core actually sees.
            let corner = 4.0 * (0.8 + 0.4 * r1);
            t.alpha = (-TAU * corner / self.sr).exp();
            t.dc.r = (-TAU * 15.0 / self.sr).exp();
            // sqrt(N) on the drive: more channels loaded on the virtual earth, more V-Gain.
            t.g_tgt = FLUX_SCALE
                * (1.0 - t.alpha)
                * (1.0 + 6.0 * drive)
                * (1.0 + 0.35 * n.sqrt());
            // A small standing field: real cores are never perfectly symmetric, and the offset is
            // what turns a symmetric signal into even-order harmonics.
            t.bias_tgt = (r2 - 0.5) * 0.24;

            self.ct[side].lp.a = OnePole::coef(3000.0 * (0.85 + 0.3 * r3), self.sr);
            self.ct[side].delay_len = ((0.00010 + 0.00010 * r1) * self.sr).round() as usize;
            self.noise_lp[side].a = OnePole::coef(1000.0 + 1000.0 * r2, self.sr);
        }

        let fc = (22000.0 - 120.0 * (n - 1.0)).max(8000.0);
        self.fc_base = fc;
        let bw_a = OnePole::coef(fc, self.sr);
        for b in &mut self.bw {
            b.a = bw_a;
        }

        self.ct_gain = 10f32.powf((CT_DB_MIN + (CT_DB_MAX - CT_DB_MIN) * drive) / 20.0);

        // -108 dBFS per channel is inaudible alone; 32 channels sum to about -93.
        self.noise_amp = 10f32.powf((-108.0 + 10.0 * n.log10()) / 20.0);

        if self.eq_key != (s.seed, self.sr) {
            let seed = s.seed;
            let sr = self.sr;
            self.eq_key = (seed, sr);
            // Crossfade instead of swapping coefficients, which would click.
            self.eq_old = self.eq;
            self.eq = [
                tolerance_eq(seed, sr),
                // One more splitmix step so L and R differ like two adjacent console channels.
                tolerance_eq(seed ^ 0x9E37_79B9_7F4A_7C15, sr),
            ];
            self.xf = 0.0;
            for (i, r) in self.noise.iter_mut().enumerate() {
                r.0 = seed ^ 0x1234_5678_9ABC_DEF0 ^ (i as u64) << 32;
            }
        }
    }

    /// True if a bus input hit the soft clamp since the last call.
    pub fn take_clip(&mut self) -> bool {
        std::mem::take(&mut self.clipped)
    }

    /// Jump every ramp to its target: used on construction and reset, not on user moves.
    fn snap(&mut self) {
        self.a_cur = self.a_tgt;
        for t in &mut self.trans {
            t.snap();
        }
        self.xf = 1.0;
    }

    /// In-place. `r` empty means mono. Lengths of `l` and `r` are equal when not empty.
    #[cfg(test)]
    pub fn process(&mut self, mode: Mode, l: &mut [f32], r: &mut [f32]) {
        self.process_sc(mode, l, r, BusFeed::default());
    }

    /// Bus mode with an optional sidechain: another bus routed in, so the bleed comes from real
    /// audio instead of this bus's own opposite channel, and its level drags the supply down.
    pub fn process_sc(&mut self, mode: Mode, l: &mut [f32], r: &mut [f32], feed: BusFeed) {
        let bleed = feed.bleed.clamp(0.0, 1.0);
        let sc = feed.sc;
        self.clean = feed.clean;
        let on = self.drive_on && !feed.clean;
        for t in &mut self.trans {
            t.on = on;
        }
        let ct_gain = if feed.clean { 0.0 } else { self.ct_gain };
        match mode {
            Mode::Channel => {
                if r.is_empty() {
                    for x in l.iter_mut() {
                        let a = self.tick();
                        let y = self.eq_at(0, *x);
                        *x = encode(y, a);
                    }
                    return;
                }
                let n = l.len().min(r.len());
                for i in 0..n {
                    let a = self.tick();
                    let (xl, xr) = (l[i], r[i]);
                    l[i] = encode(self.eq_at(0, xl), a);
                    r[i] = encode(self.eq_at(1, xr), a);
                }
            }
            Mode::Bus => {
                self.update_load(feed.load.clamp(0.0, 1.0), sc, feed.sc_load, l.len());
                let knee = KNEE * 2.0 * limit(self.a_cur) / 3.0;
                if l.iter().chain(r.iter()).any(|x| x.abs() > knee) {
                    self.clipped = true;
                }
                if r.is_empty() {
                    for x in l.iter_mut() {
                        let a = self.tick();
                        *x = self.bus_tail(decode(*x, a), 0);
                    }
                    return;
                }
                let n = l.len().min(r.len());
                for i in 0..n {
                    let a = self.tick();
                    let dl = decode(l[i], a);
                    let dr = decode(r[i], a);
                    // Each side bleeds from the *opposite* side of the source, which is the
                    // sidechain when one is routed and this bus's other channel otherwise.
                    let (src_l, src_r) = match sc {
                        Some((sl, sr2)) if bleed > 0.0 && sl.len() > i => {
                            let s_r = sr2.get(i).copied().unwrap_or(sl[i]);
                            (dr * (1.0 - bleed) + s_r * bleed, dl * (1.0 - bleed) + sl[i] * bleed)
                        }
                        _ => (dr, dl),
                    };
                    let bl = self.ct[0].process(src_l) * ct_gain;
                    let br = self.ct[1].process(src_r) * ct_gain;
                    l[i] = self.bus_tail(dl + bl, 0);
                    r[i] = self.bus_tail(dr + br, 1);
                }
            }
        }
    }

    /// Power-supply sag: how hard the rest of the mix is pulling on the summing node. Block rate,
    /// asymmetric so it ducks fast and recovers slowly, and it never touches the audio directly --
    /// it moves the core drive, the bandwidth and the noise floor.
    fn update_load(
        &mut self,
        amount: f32,
        sc: Option<(&[f32], &[f32])>,
        extra: Option<(&[f32], &[f32])>,
        frames: usize,
    ) {
        let target = if amount > 0.0 && frames > 0 {
            // Two buses pull on the same supply, so their powers add.
            let p = mean_power(sc) + mean_power(extra);
            // -36 dBFS is an idle supply, 0 dBFS is a fully loaded one.
            let db = 10.0 * (p.max(1e-12) as f32).log10();
            ((db + 36.0) / 36.0).clamp(0.0, 1.0)
        } else {
            0.0
        };

        let block = frames as f32 / self.sr;
        let tau = if target > self.load_env { 0.01 } else { 0.2 };
        let coef = if block > 0.0 { 1.0 - (-block / tau).exp() } else { 0.0 };
        self.load_env = flush(self.load_env + coef * (target - self.load_env));
        self.load = 1.0 + 0.35 * amount * self.load_env;

        // Always rewritten, including back to the base: turning Load off has to restore the
        // unloaded bandwidth rather than leave the last sag in place.
        let a = OnePole::coef(self.fc_base / self.load.sqrt(), self.sr);
        for b in &mut self.bw {
            b.a = a;
        }
    }

    /// Advances every ramp by one sample and returns the current `a`.
    fn tick(&mut self) -> f32 {
        self.a_cur += self.sm * (self.a_tgt - self.a_cur);
        if self.xf < 1.0 {
            self.xf = (self.xf + self.xf_step).min(1.0);
        }
        self.a_cur
    }

    /// Seed EQ, blended with the previous one for a moment after a Random roll.
    fn eq_at(&mut self, side: usize, x: f32) -> f32 {
        let n = self.eq[side].process(x);
        let y = if self.xf >= 1.0 {
            n
        } else {
            let old = self.eq_old[side].process(x);
            old + (n - old) * self.xf
        };
        // Filters keep running in clean mode so switching it off does not click.
        if self.clean {
            x
        } else {
            y
        }
    }

    fn bus_tail(&mut self, x: f32, side: usize) -> f32 {
        let sm = self.sm;
        let y = self.trans[side].process(x, sm, self.load);
        let y = self.bw[side].process(y);
        let w = self.noise[side].next();
        let pink = 0.7 * w + 0.7 * self.noise_lp[side].process(w);
        if self.clean {
            x
        } else {
            y + pink * self.noise_amp * self.load
        }
    }

    /// Test hook: nothing is stuck. 1e-5 is far above denormal range and far below anything
    /// audible, and a genuinely stuck state would be O(1), so it separates the two cleanly.
    /// `u_prev` is exempt -- a core holds remanence, and that constant is exactly what the
    /// differentiator subtracts.
    #[cfg(test)]
    fn states_are_zero(&self) -> bool {
        let small = |x: f32| x.abs() < 1e-5;
        self.trans.iter().all(|t| small(t.phi) && small(t.dc.x1) && small(t.dc.y1))
            && self.bw.iter().all(|b| small(b.z))
    }
}

fn mean_power(sc: Option<(&[f32], &[f32])>) -> f64 {
    let Some((l, r)) = sc else { return 0.0 };
    let n = l.len().min(r.len());
    if n == 0 {
        return 0.0;
    }
    let acc: f64 = l.iter().zip(r).map(|(a, b)| (a * a + b * b) as f64).sum();
    acc / (2 * n) as f64
}

/// TMT-style tolerance EQ: a seed turns into a fixed, small, per-instance filter.
fn tolerance_eq(seed: u64, sr: f32) -> Biquad {
    let mut h = seed;
    let r1 = rand01(&mut h);
    let r2 = rand01(&mut h);
    let r3 = rand01(&mut h);
    let gain_db = (r1 - 0.5) * 0.8;
    let fc = 8000.0 * (0.85 + 0.3 * r2);
    let q = 0.5 + 0.3 * r3;
    Biquad::peaking(sr, fc, q, gain_db)
}

// ---------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48000.0;

    fn rng_audio(n: usize, seed: u64) -> Vec<f32> {
        let mut r = Rng(seed);
        (0..n).map(|_| (r.next() - 0.5) * 1.9).collect()
    }

    #[test]
    fn inverse_roundtrips() {
        for &a in &[0.05f32, 0.2, 0.35] {
            let mut u = -0.9f32;
            while u <= 0.9 {
                let y = u - a * u * u * u;
                let back = inv_cubic(y, a);
                assert!((back - u).abs() < 1e-5, "a={a} u={u} back={back}");
                u += 0.05;
            }
        }
    }

    #[test]
    fn single_channel_nulls() {
        for &x in &rng_audio(2000, 7) {
            let y = encode(x, 0.35);
            let back = decode(y, 0.35);
            assert!((back - x).abs() < 1e-6, "x={x} back={back}");
        }
    }

    /// The whole claim: one channel round-trips exactly, and the deviation from a plain linear sum
    /// grows with channel count.
    #[test]
    fn intermodulation_grows_with_channels() {
        let a = 0.35f32;
        let n = 48000;
        let mut res = Vec::new();
        for channels in [1usize, 2, 4, 8, 16] {
            // Any single set of phases can put one N slightly below its neighbour, so average
            // over a few draws: the claim is about the trend, not one lucky arrangement.
            let mut acc = 0.0f64;
            for seed in [99u64, 7, 1234, 555] {
                let mut sum = vec![0.0f32; n];
                let mut linear = vec![0.0f32; n];
                let mut ph = Rng(seed);
                for _ in 0..channels {
                    // Same level on every channel, as if the mixer left the faders alone and
                    // simply piled on more tracks: the bus gets hotter and the cross-terms grow.
                    let gain = 0.04;
                    // Random (not evenly spaced) phases: incoherent summing, so the bus climbs as
                    // sqrt(N). Evenly spaced phases cancel out entirely at some channel counts.
                    let phase = TAU * ph.next();
                    let phase2 = TAU * ph.next();
                    for i in 0..n {
                        let t = i as f32 / SR;
                        let x = gain
                            * ((TAU * 1000.0 * t + phase).sin()
                                + (TAU * 1100.0 * t + phase2).sin());
                        sum[i] += encode(x, a);
                        linear[i] += x;
                    }
                }
                // Exactly what the plugin does: decode, then compare against a plain digital sum.
                acc += sum
                    .iter()
                    .zip(&linear)
                    .map(|(&y, &x)| {
                        let d = decode(y, a) - x;
                        (d * d) as f64
                    })
                    .sum::<f64>();
            }
            res.push((acc / (4 * n) as f64).sqrt() as f32);
        }
        assert!(res[0] < 1e-5, "single channel residual {}", res[0]);
        for w in res.windows(2) {
            assert!(w[1] > w[0], "not monotone: {res:?}");
        }
    }

    #[test]
    fn thirty_two_channels_stay_finite() {
        let mut c = Console::new(SR);
        c.set(Settings { summing: 1.0, drive: 0.0, channels: 32, seed: 3 });
        c.snap();
        let mut l = vec![0.0f32; 4096];
        for i in 0..l.len() {
            let t = i as f32 / SR;
            l[i] = 32.0 * (TAU * 220.0 * t).sin(); // 32 full-scale tracks, perfectly aligned
        }
        c.process(Mode::Bus, &mut l, &mut []);
        // Ceiling is L/S: the decode's monotonic boundary, not 0 dBFS. Only a perfectly aligned
        // 32-track full-scale pile reaches it; a real console clips there too.
        let ceiling = limit(0.35) / S + 0.01;
        for &x in &l {
            assert!(x.is_finite() && x.abs() <= ceiling, "bad sample {x}");
        }
    }

    #[test]
    fn transformer_settles_to_silence() {
        let mut c = Console::new(SR);
        c.set(Settings { summing: 0.35, drive: 0.7, channels: 8, seed: 1 });
        let n = 24000;
        let mut l: Vec<f32> = (0..n)
            .map(|i| {
                let t = i as f32 / SR;
                if t < 0.25 {
                    (TAU * 60.0 * t).sin() + 0.5 * (TAU * 10_000.0 * t).sin()
                } else {
                    0.0
                }
            })
            .collect();
        c.process(Mode::Bus, &mut l, &mut []);
        for &x in &l {
            assert!(x.is_finite());
        }
        // The core rings out slowly; what matters is that the offset keeps falling and is gone by
        // the end, not that it is gone one block after the burst.
        let win = |k: usize| {
            let t = &l[k * 2400..(k + 1) * 2400];
            (t.iter().map(|x| x * x).sum::<f32>() / 2400.0).sqrt()
        };
        let (a, b) = (win(8), win(9));
        assert!(b < a * 0.8, "dc not decaying: {a} then {b}");
        let tail = &l[n - 2400..];
        let mean = tail.iter().sum::<f32>() / tail.len() as f32;
        assert!(mean.abs() < 5e-3, "dc drift {mean}");
    }

    #[test]
    fn crosstalk_leaks_but_keeps_mono() {
        let mut c = Console::new(SR);
        c.set(Settings { summing: 0.0, drive: 0.0, channels: 1, seed: 1 });
        c.snap();
        let n = 4800;
        let a = 0.05;
        // The bus expects an encoded signal, so encode here: decode then returns the tone as-is.
        let mut l: Vec<f32> = (0..n)
            .map(|i| encode(0.5 * (TAU * 1000.0 * i as f32 / SR).sin(), a))
            .collect();
        let mut r = vec![0.0f32; n];
        let input_rms = (l.iter().map(|x| (x / S) * (x / S)).sum::<f32>() / n as f32).sqrt();
        c.process(Mode::Bus, &mut l, &mut r);

        let leak: f32 = r.iter().map(|x| x * x).sum::<f32>().sqrt();
        assert!(leak > 0.0, "no crosstalk leaked into R");

        let mono_rms = (l.iter().zip(&r).map(|(a, b)| (a + b) * (a + b)).sum::<f32>()
            / n as f32)
            .sqrt();
        let db = 20.0 * (mono_rms / input_rms).log10();
        assert!(db.abs() < 1.0, "mono sum changed by {db} dB");
    }

    #[test]
    fn denormals_flush() {
        let mut c = Console::new(SR);
        c.set(Settings { summing: 0.35, drive: 0.8, channels: 8, seed: 2 });
        let mut burst = vec![0.0f32; 4800];
        for (i, x) in burst.iter_mut().enumerate() {
            *x = 0.5 * (TAU * 80.0 * i as f32 / SR).sin();
        }
        c.process(Mode::Bus, &mut burst, &mut []);
        let mut silence = vec![0.0f32; 96000];
        c.process(Mode::Bus, &mut silence, &mut []);
        assert!(c.states_are_zero(), "state left decaying in silence");

        // Only the dither floor may remain.
        let mut more = vec![0.0f32; 4800];
        c.process(Mode::Bus, &mut more, &mut []);
        for &x in &more {
            assert!(x.abs() < 2e-5, "silence is not silent: {x}");
        }
    }

    #[test]
    fn knob_move_is_smooth() {
        let mut c = Console::new(SR);
        c.set(Settings { summing: 0.0, drive: 0.0, channels: 2, seed: 0 });
        c.snap();
        let frames = 4800;
        // The bus sees an encoded tone; the decode curve is what the knob moves.
        let tone = |i: usize| encode(0.7 * (TAU * 1000.0 * i as f32 / SR).sin(), 0.05);
        let mut l = (0..frames).map(tone).collect::<Vec<_>>();
        c.process(Mode::Bus, &mut l, &mut []);
        let steady = l.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);

        // Jump the knob between two blocks; the seam must stay continuous.
        c.set(Settings { summing: 1.0, drive: 0.0, channels: 2, seed: 0 });
        let mut l2 = (0..frames).map(tone).collect::<Vec<_>>();
        c.process(Mode::Bus, &mut l2, &mut []);
        let seam = (l2[0] - l[frames - 1]).abs();
        assert!(seam < steady, "zipper at the knob jump: {seam} vs {steady}");
    }

    fn goertzel(x: &[f32], freq: f32, sr: f32) -> f32 {
        let w = TAU * freq / sr;
        let coeff = 2.0 * w.cos();
        let (mut s1, mut s2) = (0.0f32, 0.0f32);
        for &v in x {
            let s0 = v + coeff * s1 - s2;
            s2 = s1;
            s1 = s0;
        }
        let mag = (s1 * s1 + s2 * s2 - coeff * s1 * s2).max(0.0).sqrt();
        2.0 * mag / x.len() as f32
    }

    /// The cubic is memoryless, so near-Nyquist content generates a 3rd harmonic above Nyquist
    /// that folds back. The transformer is not the culprit: the flux integrator starves the core
    /// of treble and the number barely moves with Drive. Oversampling would fix it but break the
    /// exact single-channel null, which is the headline property -- so this is the documented
    /// bound instead. A 15 kHz tone at 0.9 (near 0 dBFS) is the worst case; at 0.5 it is 11 dB
    /// better, and a real mix has nothing like that energy up there.
    #[test]
    fn foldback_bound() {
        let n = 48000;
        let fold_db = |amp: f32| {
            let mut c = Console::new(SR);
            // Drive off: this measures the encoder's own alias, not the core's.
            c.set(Settings { summing: 0.35, drive: 0.0, channels: 32, seed: 4 });
            c.snap();
            let mut l: Vec<f32> = (0..n)
                .map(|i| encode(amp * (TAU * 15_000.0 * i as f32 / SR).sin(), 0.35))
                .collect();
            c.process(Mode::Bus, &mut l, &mut []);
            let settled = &l[9600..];
            // 45 kHz, i.e. the 3rd harmonic, folds back to 3 kHz.
            let fund = goertzel(settled, 15_000.0, SR);
            let fold = goertzel(settled, 3000.0, SR);
            20.0 * (fold / fund).log10()
        };
        let loud = fold_db(0.9);
        let normal = fold_db(0.5);
        assert!(loud < -34.0, "foldback at full scale: {loud} dB");
        assert!(normal < -45.0, "foldback at -6 dBFS: {normal} dB");
    }

    /// Offline render twice must land on the same samples, or a recall is not a recall.
    #[test]
    fn render_is_deterministic() {
        let n = 9600;
        let src: Vec<f32> = (0..n)
            .map(|i| {
                let t = i as f32 / SR;
                0.3 * ((TAU * 110.0 * t).sin() + (TAU * 900.0 * t).sin())
            })
            .collect();
        let run = || {
            let mut c = Console::new(SR);
            c.set(Settings { summing: 0.6, drive: 0.65, channels: 24, seed: 11 });
            c.snap();
            let mut l = src.clone();
            let mut r: Vec<f32> = src.iter().map(|x| 0.7 * x).collect();
            c.process(Mode::Bus, &mut l, &mut r);
            (l, r)
        };
        assert_eq!(run(), run());
    }

    /// Worst case for mono: Drive at max is where the bleed is loudest (-60 dB at the source,
    /// ~-74 dB after the 3 kHz highpass takes its cut of a 1 kHz probe).
    #[test]
    fn mono_stays_intact_at_max_drive() {
        let n = 9600;
        let leak_db = |drive: f32| {
            let mut c = Console::new(SR);
            c.set(Settings { summing: 0.0, drive, channels: 1, seed: 1 });
            c.snap();
            let a = 0.05;
            let mut l: Vec<f32> = (0..n)
                .map(|i| encode(0.5 * (TAU * 1000.0 * i as f32 / SR).sin(), a))
                .collect();
            let mut r = vec![0.0f32; n];
            c.process(Mode::Bus, &mut l, &mut r);
            let leak = (r.iter().map(|x| x * x).sum::<f32>() / n as f32).sqrt();
            let fund = (l.iter().map(|x| x * x).sum::<f32>() / n as f32).sqrt();
            20.0 * (leak / fund).log10()
        };
        let (quiet, loud) = (leak_db(0.0), leak_db(1.0));
        assert!(loud < -68.0, "bleed too loud at max drive: {loud} dB");
        assert!(loud > quiet, "Drive did not open the bleed: {quiet} -> {loud}");
    }

    /// A routed sidechain replaces this bus's own opposite channel as the bleed source.
    #[test]
    fn sidechain_drives_the_bleed() {
        let n = 9600;
        let sc: Vec<f32> = (0..n)
            .map(|i| 0.4 * (TAU * 1000.0 * i as f32 / SR).sin())
            .collect();
        let rms = |bleed: f32| {
            let mut c = Console::new(SR);
            c.set(Settings { summing: 0.0, drive: 0.0, channels: 1, seed: 1 });
            c.snap();
            let mut l = vec![0.0f32; n];
            let mut r = vec![0.0f32; n];
            let feed = BusFeed { bleed, sc: Some((&sc, &sc)), ..Default::default() };
            c.process_sc(Mode::Bus, &mut l, &mut r, feed);
            let lv = (l.iter().map(|x| x * x).sum::<f32>() / n as f32).sqrt();
            let rv = (r.iter().map(|x| x * x).sum::<f32>() / n as f32).sqrt();
            (lv, rv)
        };
        let (off_l, off_r) = rms(0.0);
        let (on_l, on_r) = rms(1.0);
        // Only the dither floor survives at bleed 0.
        assert!(off_l < 1e-5 && off_r < 1e-5, "sidechain leaked at bleed 0: {off_l} {off_r}");
        assert!(on_l > 1e-5 && on_r > 1e-5, "sidechain did nothing: {on_l} {on_r}");
        // -70 dB at the crossing plus the 3 kHz highpass on a 1 kHz probe.
        let db = 20.0 * (on_l / 0.283).log10();
        assert!((-90.0..-50.0).contains(&db), "bleed level {db} dB");
    }

    /// A loud sidechain drags the supply down; a silent one must change nothing at all.
    #[test]
    fn loading_follows_the_sidechain() {
        let n = 48000;
        let tone: Vec<f32> = (0..n)
            .map(|i| encode(0.5 * (TAU * 1000.0 * i as f32 / SR).sin(), 0.05))
            .collect();
        let run = |sc_amp: f32, load: f32| {
            let sc: Vec<f32> = (0..n)
                .map(|i| sc_amp * (TAU * 90.0 * i as f32 / SR).sin())
                .collect();
            let mut c = Console::new(SR);
            c.set(Settings { summing: 0.35, drive: 0.7, channels: 16, seed: 5 });
            c.snap();
            let mut l = tone.clone();
            let mut r = tone.clone();
            let feed = BusFeed { load, sc: Some((&sc, &sc)), ..Default::default() };
            c.process_sc(Mode::Bus, &mut l, &mut r, feed);
            l
        };
        // Silent sidechain: the load detector reads 0, so the knob must be inaudible.
        assert_eq!(run(0.0, 0.0), run(0.0, 1.0));

        let (idle, loaded) = (run(0.8, 0.0), run(0.8, 1.0));
        let diff = (idle.iter().zip(&loaded).map(|(a, b)| (a - b) * (a - b)).sum::<f32>()
            / n as f32)
            .sqrt();
        let level = (idle.iter().map(|x| x * x).sum::<f32>() / n as f32).sqrt();
        let db = 20.0 * (diff / level).log10();
        assert!(db > -40.0, "loading did nothing: {db} dB");

        // Level must hold while the distortion moves: it is a supply sag, not a compressor.
        let lvl = 20.0 * ((loaded.iter().map(|x| x * x).sum::<f32>() / n as f32).sqrt() / level)
            .log10();
        assert!(lvl.abs() < 3.0, "loading changed the level by {lvl} dB");

        // Turning Load off has to give the unloaded bandwidth back, not leave the last sag.
        let mut c = Console::new(SR);
        c.set(Settings { summing: 0.35, drive: 0.7, channels: 16, seed: 5 });
        c.snap();
        let sc = vec![0.8f32; 4800];
        c.process_sc(Mode::Bus, &mut [0.0; 4800], &mut [0.0; 4800], BusFeed {
            load: 1.0,
            sc: Some((&sc, &sc)),
            ..Default::default()
        });
        assert!(c.load > 1.0);
        c.process_sc(Mode::Bus, &mut [0.0; 4800], &mut [0.0; 4800], BusFeed::default());
        let base = OnePole::coef(c.fc_base, SR);
        assert!((c.bw[0].a - base).abs() < 1e-6, "bandwidth not restored");
    }

    /// Enabling the core must not thump. The standing bias is a step into the hysteresis
    /// otherwise, and that step differentiates into a half-scale click.
    #[test]
    fn enabling_drive_is_silent() {
        let mut c = Console::new(SR);
        c.set(Settings { summing: 0.0, drive: 1.0, channels: 1, seed: 1 });
        c.snap();
        let mut l = vec![0.0f32; 4800];
        c.process(Mode::Bus, &mut l, &mut []);
        for &x in &l {
            assert!(x.abs() < 1e-5, "thump {x}");
        }
    }

    /// Every rate the host might hand us, including the ones where the crosstalk delay buffer and
    /// the hysteresis step size are least comfortable.
    #[test]
    fn works_at_every_sample_rate() {
        for sr in [44100.0f32, 48000.0, 88200.0, 96000.0, 192_000.0] {
            let mut c = Console::new(sr);
            c.set(Settings { summing: 0.7, drive: 0.9, channels: 32, seed: 6 });
            c.snap();
            let n = (sr / 10.0) as usize;
            let gen = || -> Vec<f32> {
                (0..n)
                    .map(|i| {
                        let t = i as f32 / sr;
                        0.8 * ((TAU * 55.0 * t).sin() + 0.4 * (TAU * 3000.0 * t).sin())
                    })
                    .collect()
            };
            let mut l = gen();
            let mut r = gen();
            c.process(Mode::Bus, &mut l, &mut r);
            assert!(l.iter().chain(&r).all(|x| x.is_finite()), "non-finite at {sr}");

            // A full second: the 15 Hz output blocker needs it to reach zero, not just to be quiet.
            let mut sl = vec![0.0f32; sr as usize];
            let mut sr_ = vec![0.0f32; sr as usize];
            c.process(Mode::Bus, &mut sl, &mut sr_);
            assert!(c.states_are_zero(), "state left decaying at {sr}");
            // Skip the first half: the burst stops mid-cycle, so the step edge rings for a
            // moment. What matters is that the tail is only the dither floor.
            let tail = sl.len() / 2;
            for &x in sl[tail..].iter().chain(&sr_[tail..]) {
                assert!(x.abs() < 3e-5, "silence not silent at {sr}: {x}");
            }
        }
    }

    /// Coarse fingerprint of a fixed render. Guards against a change that silently alters the
    /// sound without breaking any of the behavioural tests above.
    #[test]
    fn golden_render() {
        let run = |summing: f32, drive: f32, seed: u64| {
            let mut c = Console::new(SR);
            c.set(Settings { summing, drive, channels: 16, seed });
            c.snap();
            let n = 24000;
            let mut l: Vec<f32> = (0..n)
                .map(|i| {
                    let t = i as f32 / SR;
                    0.5 * ((TAU * 90.0 * t).sin() + 0.3 * (TAU * 1000.0 * t).sin())
                        + 0.1 * (TAU * 5000.0 * t).sin()
                })
                .collect();
            let mut r = l.clone();
            c.process(Mode::Bus, &mut l, &mut r);
            let f = |v: &[f32], hz: f32| goertzel(&v[8000..], hz, SR);
            [
                (l.iter().map(|x| x * x).sum::<f32>() / n as f32).sqrt(),
                l.iter().fold(0.0f32, |a, x| a.max(x.abs())),
                f(&l, 90.0),
                f(&l, 1000.0),
                f(&l, 5000.0),
                f(&l, 270.0),
            ]
        };
        // [rms, peak, 90 Hz, 1 kHz, 5 kHz, 270 Hz]
        const GOLDEN_A: [f32; 6] = [0.7967582, 2.9012156, 1.0344466, 0.29107213, 0.1972424, 0.17874004];
        const GOLDEN_B: [f32; 6] = [0.7553623, 3.1585932, 0.9769176, 0.29312626, 0.19756347, 0.12876335];
        for (got, table) in [(run(0.35, 0.5, 3), GOLDEN_A), (run(0.7, 0.9, 11), GOLDEN_B)] {
            for (i, (g, w)) in got.iter().zip(&table).enumerate() {
                let tol = (w.abs() * 0.02).max(1e-4);
                assert!((g - w).abs() <= tol, "render changed at [{i}]: {got:?} vs {table:?}");
            }
        }
    }

    #[test]
    fn clip_flag_follows_the_knee() {
        let mut c = Console::new(SR);
        c.set(Settings { summing: 1.0, ..Settings::default() });
        c.snap();
        let mut l = vec![0.3f32; 64];
        let mut r = vec![0.3f32; 64];
        c.process(Mode::Bus, &mut l, &mut r);
        assert!(!c.take_clip(), "quiet input flagged");
        let mut l = vec![0.9f32; 64];
        let mut r = vec![0.0f32; 64];
        c.process(Mode::Bus, &mut l, &mut r);
        assert!(c.take_clip(), "hot input not flagged");
        assert!(!c.take_clip(), "flag not cleared");
    }

    #[test]
    fn clean_chain_nulls_through_the_whole_plugin() {
        // Channel EQ -> encode -> bus decode with every extra on, then the same with Clean.
        let run = |clean: bool| {
            let mut ch = Console::new(SR);
            let mut bus = Console::new(SR);
            let s = Settings { summing: 1.0, drive: 0.7, channels: 16, seed: 42 };
            ch.set(s);
            bus.set(s);
            ch.snap();
            bus.snap();
            let x = rng_audio(4800, 3);
            let (mut l, mut r) = (x.clone(), x.clone());
            let feed = BusFeed { clean, ..Default::default() };
            ch.process_sc(Mode::Channel, &mut l, &mut r, feed);
            bus.process_sc(Mode::Bus, &mut l, &mut r, feed);
            l.iter().zip(&x).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max)
        };
        assert!(run(false) > 1e-3, "extras should colour the signal");
        assert!(run(true) < 1e-6, "clean left a residue: {}", run(true));
    }

    #[test]
    fn second_sidechain_adds_load() {
        let sc = vec![0.3f32; 4800];
        let run = |extra: bool| {
            let mut c = Console::new(SR);
            c.set(Settings { summing: 0.35, drive: 0.7, channels: 16, seed: 5 });
            c.snap();
            let feed = BusFeed {
                load: 1.0,
                sc: Some((&sc, &sc)),
                sc_load: extra.then_some((&sc[..], &sc[..])),
                ..Default::default()
            };
            c.process_sc(Mode::Bus, &mut [0.0; 4800], &mut [0.0; 4800], feed);
            c.load
        };
        assert!(run(true) > run(false), "second bus did not load the supply");
    }

    #[test]
    fn cpu_budget() {
        let mut c = Console::new(SR);
        let s = Settings { summing: 0.5, drive: 0.5, channels: 32, seed: 9 };
        c.set(s);
        c.snap();
        let frames = 48000;
        let mut l = vec![0.1f32; frames];
        let mut r = vec![0.1f32; frames];
        c.process(Mode::Bus, &mut l, &mut r); // warm up
        let t0 = std::time::Instant::now();
        for _ in 0..10 {
            c.process(Mode::Bus, &mut l, &mut r);
        }
        let secs = t0.elapsed().as_secs_f32();
        eprintln!("bus: {secs:.3} s for 10 s of stereo = {:.1}% of one core", secs * 10.0);
        // Debug builds are ~20x slower than release; this only catches a real regression.
        assert!(secs < 5.0, "bus too slow: {secs} s");
    }

    #[test]
    fn seed_changes_the_unit() {
        let n = 24000;
        let input: Vec<f32> = (0..n)
            .map(|i| {
                let t = i as f32 / SR;
                0.4 * ((TAU * 60.0 * t).sin() + (TAU * 1000.0 * t).sin())
            })
            .collect();
        let run = |seed: u64| {
            let mut c = Console::new(SR);
            c.set(Settings { summing: 0.35, drive: 0.8, channels: 8, seed });
            let mut l = input.clone();
            c.process(Mode::Bus, &mut l, &mut []);
            l
        };
        let (a, b) = (run(0), run(7));
        let diff = (a.iter().zip(&b).map(|(x, y)| (x - y) * (x - y)).sum::<f32>() / n as f32)
            .sqrt();
        let level = (input.iter().map(|x| x * x).sum::<f32>() / n as f32).sqrt();
        let db = 20.0 * (diff / level).log10();
        assert!(db > -40.0, "seeds sound identical: {db} dB");
        assert!(a.iter().chain(&b).all(|x| x.is_finite()));
    }

    #[test]
    fn seed_crossfade_does_not_click() {
        let mut c = Console::new(SR);
        c.set(Settings { summing: 0.5, drive: 0.0, channels: 2, seed: 0 });
        let frames = 9600;
        let tone = |i: usize| 0.6 * (TAU * 1000.0 * i as f32 / SR).sin();
        let mut l: Vec<f32> = (0..frames).map(tone).collect();
        c.process(Mode::Channel, &mut l, &mut []);
        let steady = l.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);

        c.set(Settings { summing: 0.5, drive: 0.0, channels: 2, seed: 1 });
        let mut l2: Vec<f32> = (0..frames).map(tone).collect();
        c.process(Mode::Channel, &mut l2, &mut []);
        let step = l2.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
        assert!(step < steady * 1.5, "click on seed change: {step} vs {steady}");
    }
}
