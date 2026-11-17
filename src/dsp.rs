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
/// The decode leaves the exact inverse at this fraction of the cubic's turning point.
const KNEE: f32 = 0.9;
/// L/R bleed at Drive 0 and Drive 1, dB. A fan port bleeds more the harder the console is pushed.
const CT_DB_MIN: f32 = -74.0;
const CT_DB_MAX: f32 = -60.0;
/// Core field and noise rise by up to this factor at full supply sag (x2 = +6 dB of drive).
const LOAD_SPAN: f32 = 1.0;
/// Pre-emphasis shelves: encode this much less below/above the corners.
const EMPH_DB: f32 = -6.0;
const EMPH_LO_HZ: f32 = 120.0;
const EMPH_HI_HZ: f32 = 5000.0;
/// Control-rate period for the supply-sag detector, in samples.
const CTRL: u32 = 32;
/// Time constant for knob and seed changes. Short enough not to smear, long enough not to click.
const SMOOTH_SECONDS: f32 = 0.02;
/// Tolerance-EQ crossfade after a Random roll.
const XFADE_SECONDS: f32 = 0.03;
/// Flux scale at default Drive and 16 channels, measured: a 50 Hz tone at -18 dBFS (0 VU) gives a
/// third harmonic near -60 dB, 1 kHz near -85 dB. Real consoles are that clean at nominal level;
/// the colour comes with level and Drive.
const FLUX_SCALE: f32 = 0.095;
/// Drive knob span around the default (0.3), in dB of core field: Drive 1 is +30 dB, Drive 0 -13.
const DRIVE_DB_PER_UNIT: f32 = 30.0 / 0.7;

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

/// `f^-1` by Newton. Starts at the cubic-tail guess `y + a*y^3`, which is already within a few
/// percent, then converges quadratically. Six steps clears f32 even near the monotonic boundary;
/// clamping every step means no input can make it diverge.
fn inv_cubic(y: f32, a: f32, lim: f32) -> f32 {
    let mut x = (y + a * y * y * y).clamp(-lim, lim);
    for _ in 0..4 {
        let f = x - a * x * x * x - y;
        let df = 1.0 - 3.0 * a * x * x;
        if df < 1e-4 {
            break;
        }
        x = (x - f / df).clamp(-lim, lim);
    }
    x
}

/// Everything `decode` needs that only depends on `a`. `limit` costs a sqrt and the knee needs a
/// whole extra inverse, so both are computed once per `a` instead of once per sample per side.
/// `a` freezes once the summing ramp falls below an ulp, so a steady knob is a permanent cache hit.
#[derive(Clone, Copy)]
struct Knee {
    a: f32,
    /// Monotonic boundary in encode units; also the Newton clamp bound.
    lim: f32,
    /// Knee position in each domain, the inverse's slope there, and the room left to `lim`.
    y: f32,
    x: f32,
    slope: f32,
    room: f32,
}

impl Default for Knee {
    fn default() -> Self {
        Self::new(0.05)
    }
}

impl Knee {
    fn new(a: f32) -> Self {
        let lim = limit(a);
        let y = KNEE * 2.0 * lim / 3.0;
        let x = inv_cubic(y, a, lim);
        Self { a, lim, y, x, slope: 1.0 / (1.0 - 3.0 * a * x * x), room: lim - x }
    }
}

/// Exact `f^-1` up to the knee. Past it the inverse would steepen toward infinity at the cubic's
/// turning point, so it continues with the knee's own slope and eases into the monotonic limit.
/// Overload then sounds like a soft limiter instead of a sudden splatter.
fn decode(y: f32, k: &Knee) -> f32 {
    let ay = y.abs();
    let x = if ay <= k.y {
        inv_cubic(ay, k.a, k.lim)
    } else {
        k.x + k.room * (k.slope * (ay - k.y) / k.room).tanh()
    };
    x.copysign(y) / S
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

/// One f64 biquad section. The emphasis shelves sit at 120 Hz, where f32 poles round enough to
/// leave a -86 dB residue after the inverse; f64 keeps the pair at f32 output precision.
#[derive(Clone, Copy, Default)]
struct Sos {
    b: [f64; 3],
    a: [f64; 2],
    z: [f64; 2],
}

impl Sos {
    /// RBJ shelf, slope 1. Shelves are minimum phase at any gain, so `inverse` is stable.
    fn shelf(sr: f32, fc: f32, gain_db: f32, high: bool) -> Self {
        let amp = 10f64.powf(gain_db as f64 / 40.0);
        let w0 = std::f64::consts::TAU * (fc as f64 / sr as f64).clamp(1.0 / 2048.0, 0.45);
        let (sn, cs) = w0.sin_cos();
        let k = amp.sqrt() * sn * 2f64.sqrt();
        let (ap, am) = (amp + 1.0, amp - 1.0);
        let s = if high { -1.0 } else { 1.0 };
        let a0 = ap + s * am * cs + k;
        Self {
            b: [
                amp * (ap - s * am * cs + k) / a0,
                s * 2.0 * amp * (am - s * ap * cs) / a0,
                amp * (ap - s * am * cs - k) / a0,
            ],
            a: [-s * 2.0 * (am + s * ap * cs) / a0, (ap + s * am * cs - k) / a0],
            z: [0.0; 2],
        }
    }

    /// The exact inverse filter: numerator and denominator swapped.
    fn inverse(&self) -> Self {
        let b0 = self.b[0];
        Self {
            b: [1.0 / b0, self.a[0] / b0, self.a[1] / b0],
            a: [self.b[1] / b0, self.b[2] / b0],
            z: [0.0; 2],
        }
    }

    fn process(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        // Same denormal guard as the f32 filters.
        for z in &mut self.z {
            if z.abs() < 1e-30 {
                *z = 0.0;
            }
        }
        y
    }
}

/// Pre-emphasis around the cubic pair: the channel encodes less low end and less top, the bus
/// restores them exactly after decoding. One channel still cancels; summed channels intermodulate
/// less where it hurts -- kick and bass modulating the whole mix, and top-end products folding
/// back below Nyquist.
#[derive(Clone, Copy, Default)]
struct Emphasis {
    lo: Sos,
    hi: Sos,
}

impl Emphasis {
    fn new(sr: f32, decode: bool) -> Self {
        let lo = Sos::shelf(sr, EMPH_LO_HZ, EMPH_DB, false);
        let hi = Sos::shelf(sr, EMPH_HI_HZ, EMPH_DB, true);
        if decode {
            Self { lo: lo.inverse(), hi: hi.inverse() }
        } else {
            Self { lo, hi }
        }
    }

    fn process(&mut self, x: f32) -> f32 {
        self.hi.process(self.lo.process(x as f64)) as f32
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

    /// Coefficient whose magnitude matches the analog one-pole at 20 kHz (or 0.45 sr), so the
    /// top end is the same at every sample rate even for a corner above Nyquist.
    fn matched(fc: f32, sr: f32) -> f32 {
        let fm = 20000f32.min(0.45 * sr) as f64;
        let t2 = 1.0 / (1.0 + (fm / fc as f64).powi(2));
        if t2 > 1.0 - 1e-12 {
            return 1.0;
        }
        let c = (std::f64::consts::TAU * fm / sr as f64).cos();
        let p = 1.0 - t2 * c;
        let b = (p - (p * p - (1.0 - t2) * (1.0 - t2)).sqrt()) / (1.0 - t2);
        (1.0 - b) as f32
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
        // 5 Hz: takes out the flux integrator's 4 Hz leak and stays -0.1 dB at 32 Hz. Measured:
        // 15 Hz buys no DC rejection (the settled offset is zero either way) and costs 1 dB at 30.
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
    /// Even-order asymmetry of the core, per unit. A standing bias field would do this too, but
    /// the hysteresis model then distorts signals smaller than the bias heavily (-23 dBc at a
    /// field of 0.001), so the asymmetry goes in as a term that vanishes for small signals.
    even_tgt: f32,
    even_cur: f32,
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
            even_tgt: 0.0,
            even_cur: 0.0,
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
        self.even_cur += sm * (self.even_tgt - self.even_cur);

        // Loading pushes the core harder; the same factor comes back out of the differentiator,
        // so the level holds while the distortion does not.
        let g = self.g_cur * load;
        self.phi = flush(self.alpha * self.phi + x);
        let h = self.phi * g;
        // h^2 for small fields (H2 grows with level), |h| for large ones, so it never flips sign.
        let h = h + self.even_cur * h * h / (1.0 + h.abs());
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
        self.even_cur = self.even_tgt;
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
    /// `decode`'s sample-rate-independent constants, rebuilt only when `a_cur` moves.
    knee: Knee,
    sm: f32,
    /// (seed, sample rate) the tolerance EQ was built for.
    eq_key: (u64, f32),
    eq: [Tolerance; 2],
    eq_old: [Tolerance; 2],
    /// Channel pre-emphasis and bus de-emphasis. Always on, Clean included: Clean is per
    /// instance, and the pair only cancels if both ends filter.
    emph: [Emphasis; 2],
    deemph: [Emphasis; 2],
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
    /// Sidechain mean-square, tracked per sample so the result never depends on the host block.
    load_ms: f32,
    load_ms_a: f32,
    /// Samples since the last control-rate update.
    ctrl: u32,
    /// Load knob for the current block.
    load_amount: f32,
    /// 1.0 unloaded, up to 1 + LOAD_SPAN at full load.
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
            knee: Knee::default(),
            sm: 1.0,
            eq_key: (u64::MAX, 0.0),
            eq: [Tolerance::default(); 2],
            eq_old: [Tolerance::default(); 2],
            emph: [Emphasis::default(); 2],
            deemph: [Emphasis::default(); 2],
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
            load_ms: 0.0,
            load_ms_a: 0.0,
            ctrl: 0,
            load_amount: 0.0,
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
        self.load_ms_a = OnePole::coef(1.0 / (TAU * 0.01), self.sr);
        self.emph = [Emphasis::new(self.sr, false); 2];
        self.deemph = [Emphasis::new(self.sr, true); 2];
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
            t.dc.r = (-TAU * 5.0 / self.sr).exp();
            // sqrt(N) on the drive: more channels loaded on the virtual earth, more V-Gain.
            // Normalized so 16 channels is the reference.
            t.g_tgt = FLUX_SCALE
                * (1.0 - t.alpha)
                * 10f32.powf((drive - 0.3) * DRIVE_DB_PER_UNIT / 20.0)
                * (1.0 + 0.35 * n.sqrt())
                / 2.4;
            // Real cores are never perfectly symmetric; sign and size differ per unit. At the
            // shipped default seed this puts H2 16-19 dB under H3, which reproduces the reference
            // snapshot exactly. It is a per-unit random: comparing absolute H2 across seeds says
            // nothing (see `harmonics_are_console_like`).
            t.even_tgt = (r2 - 0.5) * 2.0;

            self.ct[side].lp.a = OnePole::coef(3000.0 * (0.85 + 0.3 * r3), self.sr);
            self.ct[side].delay_len = ((0.00010 + 0.00010 * r1) * self.sr).round() as usize;
            self.noise_lp[side].a = OnePole::coef(1000.0 + 1000.0 * r2, self.sr);
        }

        // Closed-loop bandwidth of the summing amp falls as channels load the virtual earth:
        // ~100 kHz at 16 channels (-0.2 dB at 20 kHz), ~43 kHz at 48.
        self.fc_base = 300_000.0 / (1.0 + n / 8.0);
        self.update_bw();

        self.ct_gain = 10f32.powf((CT_DB_MIN + (CT_DB_MAX - CT_DB_MIN) * drive) / 20.0);

        // Measured RMS: about -120 dBFS for one channel, -108 for 16. Design target: a quiet bus
        // with +4 dBu at -18 dBFS, well under bx_console's default V-Gain (-90 to -100).
        self.noise_amp = 10f32.powf((-108.0 + 10.0 * n.log10()) / 20.0);

        if self.eq_key != (s.seed, self.sr) {
            let seed = s.seed;
            let sr = self.sr;
            self.eq_key = (seed, sr);
            // Crossfade instead of swapping coefficients, which would click.
            self.eq_old = self.eq;
            self.eq = [
                Tolerance::new(seed, sr),
                // One more splitmix step so L and R differ like two adjacent console channels.
                Tolerance::new(seed ^ 0x9E37_79B9_7F4A_7C15, sr),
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
        self.knee = Knee::new(self.a_cur);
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
                        *x = encode(self.emph[0].process(y), a);
                    }
                    return;
                }
                let n = l.len().min(r.len());
                for i in 0..n {
                    let a = self.tick();
                    let (xl, xr) = (l[i], r[i]);
                    let (yl, yr) = (self.eq_at(0, xl), self.eq_at(1, xr));
                    l[i] = encode(self.emph[0].process(yl), a);
                    r[i] = encode(self.emph[1].process(yr), a);
                }
            }
            Mode::Bus => {
                self.load_amount = feed.load.clamp(0.0, 1.0);
                let power = |i: usize| -> f32 {
                    let p = |s: Option<(&[f32], &[f32])>| {
                        s.and_then(|(a, b)| Some((*a.get(i)?, *b.get(i)?)))
                            .map_or(0.0, |(a, b)| 0.5 * (a * a + b * b))
                    };
                    p(sc) + p(feed.sc_load)
                };
                let loading = self.load_amount > 0.0;
                if l.iter().chain(r.iter()).any(|x| x.abs() > self.knee.y) {
                    self.clipped = true;
                }
                if r.is_empty() {
                    for (i, x) in l.iter_mut().enumerate() {
                        self.tick();
                        self.load_tick(if loading { power(i) } else { 0.0 });
                        let k = self.knee;
                        let d = self.deemph[0].process(decode(*x, &k));
                        *x = self.bus_tail(d, 0);
                    }
                    return;
                }
                let n = l.len().min(r.len());
                for i in 0..n {
                    self.tick();
                    self.load_tick(if loading { power(i) } else { 0.0 });
                    let k = self.knee;
                    let dl = self.deemph[0].process(decode(l[i], &k));
                    let dr = self.deemph[1].process(decode(r[i], &k));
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

    /// Power-supply sag: how hard the rest of the mix is pulling on the summing node. The level is
    /// tracked every sample and acted on every `CTRL` samples, asymmetric so it ducks fast and
    /// recovers slowly. It never touches the audio directly -- it moves the core drive, the
    /// bandwidth and the noise floor.
    fn load_tick(&mut self, power: f32) {
        self.load_ms = flush(self.load_ms + self.load_ms_a * (power - self.load_ms));
        self.ctrl += 1;
        if self.ctrl < CTRL {
            return;
        }
        self.ctrl = 0;
        let target = if self.load_amount > 0.0 {
            // -36 dBFS is an idle supply, 0 dBFS is a fully loaded one.
            let db = 10.0 * self.load_ms.max(1e-12).log10();
            ((db + 36.0) / 36.0).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let tau = if target > self.load_env { 0.01 } else { 0.2 };
        let coef = 1.0 - (-(CTRL as f32) / (tau * self.sr)).exp();
        self.load_env = flush(self.load_env + coef * (target - self.load_env));
        self.load = 1.0 + LOAD_SPAN * self.load_amount * self.load_env;
        // Always rewritten, including back to the base: turning Load off has to restore the
        // unloaded bandwidth rather than leave the last sag in place.
        self.update_bw();
    }

    fn update_bw(&mut self) {
        let a = OnePole::matched(self.fc_base / self.load.sqrt(), self.sr);
        for b in &mut self.bw {
            b.a = a;
        }
    }

    /// Advances every ramp by one sample and returns the current `a`.
    fn tick(&mut self) -> f32 {
        self.a_cur += self.sm * (self.a_tgt - self.a_cur);
        if self.knee.a != self.a_cur {
            self.knee = Knee::new(self.a_cur);
        }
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
        // Centred: an offset here would sit after the DC blocker and reach the output.
        let w = self.noise[side].next() - 0.5;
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

/// TMT-style channel tolerance: a seed turns into a fixed, small, per-instance deviation in the
/// top end, the low end and the gain. Linear and before the encoder, so it never breaks the pair.
#[derive(Clone, Copy, Default)]
struct Tolerance {
    hf: Biquad,
    lf: Biquad,
    gain: f32,
}

impl Tolerance {
    fn new(seed: u64, sr: f32) -> Self {
        let mut h = seed;
        let r1 = rand01(&mut h);
        let r2 = rand01(&mut h);
        let r3 = rand01(&mut h);
        // Drawn after the first three so existing seeds keep their top end.
        let (r4, r5, r6) = (rand01(&mut h), rand01(&mut h), rand01(&mut h));
        // +-0.2 dB: a well-matched desk, as bx_console measures (L/R within 0.1 dB).
        let hf = Biquad::peaking(sr, 8000.0 * (0.85 + 0.3 * r2), 0.5 + 0.3 * r3, (r1 - 0.5) * 0.4);
        // Coupling-cap spread: +-0.15 dB somewhere around 60-100 Hz.
        let lf = Biquad::peaking(sr, 60.0 + 40.0 * r5, 0.7, (r4 - 0.5) * 0.3);
        let gain = 10f32.powf((r6 - 0.5) * 0.2 / 20.0);
        Self { hf, lf, gain }
    }

    fn process(&mut self, x: f32) -> f32 {
        self.hf.process(self.lf.process(x)) * self.gain
    }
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
                let back = inv_cubic(y, a, limit(a));
                assert!((back - u).abs() < 1e-5, "a={a} u={u} back={back}");
                u += 0.05;
            }
        }
    }

    #[test]
    fn single_channel_nulls() {
        for &x in &rng_audio(2000, 7) {
            let y = encode(x, 0.35);
            let back = decode(y, &Knee::new(0.35));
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
                        let d = decode(y, &Knee::new(a)) - x;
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
        // The decode stops at L/S, its monotonic boundary. De-emphasis then gives back at most the
        // 6 dB the channels took off, so the clipped edges can reach twice that -- still bounded.
        // Only a perfectly aligned 32-track full-scale pile gets here; a real console clips too.
        let ceiling = 2.0 * limit(0.35) / S + 0.01;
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
    /// Two loud top-end tracks: 2*13k + 15k = 41 kHz folds back to 7 kHz. Pre-emphasis encodes the
    /// top 6 dB lower, so that product must stay well down.
    #[test]
    fn top_end_intermod_stays_down() {
        let n = 48000;
        let mut ch = Console::new(SR);
        let mut bus = Console::new(SR);
        let s = Settings { summing: 1.0, drive: 0.0, channels: 2, seed: 4 };
        ch.set(s);
        bus.set(s);
        ch.snap();
        bus.snap();
        let tone = |f: f32| -> Vec<f32> { (0..n).map(|i| 0.5 * (TAU * f * i as f32 / SR).sin()).collect() };
        let (mut a, mut b) = (tone(13_000.0), tone(15_000.0));
        ch.process(Mode::Channel, &mut a, &mut []);
        let mut ch2 = Console::new(SR);
        ch2.set(s);
        ch2.snap();
        ch2.process(Mode::Channel, &mut b, &mut []);
        let mut sum: Vec<f32> = a.iter().zip(&b).map(|(x, y)| x + y).collect();
        bus.process(Mode::Bus, &mut sum, &mut []);
        let settled = &sum[9600..];
        let fold = 20.0 * (goertzel(settled, 7000.0, SR) / goertzel(settled, 15_000.0, SR)).log10();
        eprintln!("7 kHz fold product: {fold:.1} dB");
        assert!(fold < -40.0, "fold product {fold} dB");
    }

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
        // The core is calibrated to console levels, so a full sag moves the output by tens of dB
        // below the signal: subtle, not nothing.
        assert!(db > -50.0, "loading did nothing: {db} dB");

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
        let base = OnePole::matched(c.fc_base, SR);
        assert!((c.bw[0].a - base).abs() < 1e-6, "bandwidth not restored");
    }

    /// Enabling the core must not thump: the core starts at its standing output, and any step
    /// into the hysteresis would differentiate into a click.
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

            // A full second: the output blocker needs it to reach zero, not just to be quiet.
            let mut sl = vec![0.0f32; sr as usize];
            let mut sr_ = vec![0.0f32; sr as usize];
            c.process(Mode::Bus, &mut sl, &mut sr_);
            assert!(c.states_are_zero(), "state left decaying at {sr}");
            // A core pushed to saturation at max Drive relaxes for about half a second, below
            // -80 dBFS; after that only the noise floor (-93 dBFS at 32 channels) is left.
            let half = sl.len() / 2;
            for &x in sl[half..].iter().chain(&sr_[half..]) {
                assert!(x.abs() < 1e-4, "core still ringing at {sr}: {x}");
            }
            let last = sl.len() * 3 / 4;
            for &x in sl[last..].iter().chain(&sr_[last..]) {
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
            // The real path: a channel instance encodes, the bus decodes.
            let mut ch = Console::new(SR);
            ch.set(Settings { summing, drive, channels: 16, seed });
            ch.snap();
            ch.process(Mode::Channel, &mut l, &mut r);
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
        const GOLDEN_A: [f32; 6] = [0.37512258, 0.7551137, 0.49959984, 0.15007499, 0.098751605, 0.001836976];
        const GOLDEN_B: [f32; 6] = [0.38110048, 0.79398954, 0.5067228, 0.15169542, 0.10017783, 0.016151141];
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
    fn emphasis_pair_is_an_identity() {
        for &sr in &[44100.0f32, 48000.0, 96000.0] {
            let (mut e, mut d) = (Emphasis::new(sr, false), Emphasis::new(sr, true));
            let x = rng_audio(4800, 5);
            let err = x.iter().map(|&v| (d.process(e.process(v)) - v).abs()).fold(0.0f32, f32::max);
            assert!(err < 1e-5, "sr {sr}: {err}");
            // And it really is a shelf pair, not two flat filters.
            let mut e = Emphasis::new(sr, false);
            let lf: Vec<f32> = (0..sr as usize).map(|i| e.process((TAU * 30.0 * i as f32 / sr).sin())).collect();
            let g = 20.0 * goertzel(&lf[(sr / 2.0) as usize..], 30.0, sr).log10();
            assert!((g - EMPH_DB).abs() < 0.5, "low shelf {g} dB");
        }
    }

    /// A loud 50 Hz track under a 1 kHz track: the cubic puts sidebands at 1 kHz +- 100 Hz, the
    /// bass modulating everything else. The low shelf encodes the bass 6 dB lower, so less of it.
    #[test]
    fn bass_modulates_the_mix_less() {
        let n = 48000;
        let s = Settings { summing: 1.0, drive: 0.0, channels: 2, seed: 4 };
        let track = |f: f32, amp: f32| -> Vec<f32> {
            let mut ch = Console::new(SR);
            ch.set(s);
            ch.snap();
            let mut x: Vec<f32> = (0..n).map(|i| amp * (TAU * f * i as f32 / SR).sin()).collect();
            ch.process(Mode::Channel, &mut x, &mut []);
            x
        };
        let (a, b) = (track(50.0, 0.5), track(1000.0, 0.1));
        let mut sum: Vec<f32> = a.iter().zip(&b).map(|(x, y)| x + y).collect();
        let mut bus = Console::new(SR);
        bus.set(s);
        bus.snap();
        bus.process(Mode::Bus, &mut sum, &mut []);
        let t = &sum[9600..];
        let side = (goertzel(t, 900.0, SR).powi(2) + goertzel(t, 1100.0, SR).powi(2)).sqrt();
        let db = 20.0 * (side / goertzel(t, 1000.0, SR)).log10();
        eprintln!("1 kHz sidebands from 50 Hz: {db:.1} dB");
        assert!(db < -40.0, "bass modulation {db} dB");
    }

    #[test]
    fn decode_is_exact_below_the_knee_and_smooth_past_it() {
        for &a in &[0.05f32, 0.2, 0.35] {
            let lim = limit(a);
            let k = Knee::new(a);
            let yk = k.y;
            // Below the knee: the exact inverse. `inv_cubic` runs a fixed number of Newton steps,
            // so sweep the whole range including right up to the knee rather than trusting one
            // probe point to prove the step count is enough.
            let mut y = -0.99 * yk;
            while y <= 0.99 * yk {
                // Newton's job is to solve the cubic. Check the residual directly rather than
                // against itself, so a too-small step count has nowhere to hide.
                let x = decode(y, &k) * S;
                let r = x - a * x * x * x - y;
                assert!(r.abs() < 1e-6 * (1.0 + y.abs()), "a={a} y={y} residual={r}");
                y += 0.01 * yk;
            }
            // At the knee: continuous value and slope.
            let e = 1e-4;
            let (lo, at, hi) = (decode(yk - e, &k), decode(yk, &k), decode(yk + e, &k));
            let (s1, s2) = ((at - lo) / e, (hi - at) / e);
            assert!((s1 - s2).abs() < 0.02 * s1, "kink at the knee: {s1} vs {s2}");
            // Far past it: bounded by the monotonic limit, never NaN.
            for &y in &[1.0f32, 10.0, 1e6] {
                let x = decode(y, &k);
                assert!(x.is_finite() && x <= lim / S + 1e-4, "y={y} x={x}");
            }
        }
    }

    #[test]
    fn matched_pole_hits_the_analog_magnitude() {
        for &sr in &[44100.0f32, 48000.0, 96000.0] {
            let fc = 100_000.0;
            let a = OnePole::matched(fc, sr);
            let fm = 20000f32.min(0.45 * sr);
            let w = TAU * fm / sr;
            let b = 1.0 - a;
            let mag = a / (1.0 - 2.0 * b * w.cos() + b * b).sqrt();
            let want = 1.0 / (1.0 + (fm / fc).powi(2)).sqrt();
            assert!((20.0 * (mag / want).log10()).abs() < 0.01, "sr {sr}: {mag} vs {want}");
        }
    }

    /// One block of a tone through the real path: a channel instance encodes, a bus instance
    /// decodes. Shared by the bench and the harmonic pin so the two can never drift apart.
    fn pair_render(s: Settings, amp: f32, f: f32, n: usize) -> Vec<f32> {
        let (mut ch, mut bus) = (Console::new(SR), Console::new(SR));
        ch.set(s);
        bus.set(s);
        ch.snap();
        bus.snap();
        let mut l: Vec<f32> = (0..n).map(|i| amp * (TAU * f * i as f32 / SR).sin()).collect();
        let mut r = l.clone();
        ch.process(Mode::Channel, &mut l, &mut r);
        bus.process(Mode::Bus, &mut l, &mut r);
        l
    }

    /// Where the bus time goes. Run with
    /// `cargo test --release --lib -- --ignored bench_cpu --nocapture`.
    #[test]
    #[ignore]
    fn bench_cpu() {
        let run = |label: &str, s: Settings, clean: bool| {
            let mut c = Console::new(SR);
            c.set(s);
            c.snap();
            let frames = 48_000;
            let mut l = vec![0.1f32; frames];
            let mut r = vec![0.1f32; frames];
            let feed = BusFeed { clean, ..Default::default() };
            for _ in 0..4 {
                c.process_sc(Mode::Bus, &mut l, &mut r, feed);
            }
            let t0 = std::time::Instant::now();
            for _ in 0..20 {
                c.process_sc(Mode::Bus, &mut l, &mut r, feed);
            }
            let secs = t0.elapsed().as_secs_f64();
            eprintln!("{label:<34} {:>5.3} % of one core", secs / 20.0 * 100.0);
        };
        let s = Settings { summing: 0.5, drive: 0.7, channels: 32, seed: 9 };
        run("bus, full", s, false);
        run("bus, no transformer (Drive 0)", Settings { drive: 0.0, ..s }, false);
        run("bus, cubic pair only", s, true);
        // The other half of a session: one instance per track. Each gets its own seed, as
        // Random would give them, and its own buffers.
        let run_ch = |label: &str, instances: usize, clean: bool, frames: usize| {
            let mut cs: Vec<Console> = (0..instances)
                .map(|i| {
                    let mut c = Console::new(SR);
                    c.set(Settings { summing: 0.5, drive: 0.7, channels: 16, seed: i as u64 });
                    c.snap();
                    c
                })
                .collect();
            let mut bufs: Vec<(Vec<f32>, Vec<f32>)> =
                (0..instances).map(|_| (vec![0.1f32; frames], vec![0.1f32; frames])).collect();
            let feed = BusFeed { clean, ..Default::default() };
            let round = |cs: &mut [Console], bufs: &mut [(Vec<f32>, Vec<f32>)]| {
                for (c, (l, r)) in cs.iter_mut().zip(bufs.iter_mut()) {
                    c.process_sc(Mode::Channel, l, r, feed);
                }
            };
            round(&mut cs, &mut bufs);
            let t0 = std::time::Instant::now();
            round(&mut cs, &mut bufs);
            let secs = t0.elapsed().as_secs_f64();
            eprintln!(
                "{label:<34} {:>5.3} % of one core",
                secs / (frames as f64 / SR as f64) * 100.0
            );
        };
        run_ch("1 channel instance", 1, false, 480_000);
        run_ch("channel, cubic pair only", 1, true, 480_000);
        run_ch("100 channel instances (0.1 s each)", 100, false, 4_800);

        // Per-stage cost, one stereo frame per iteration, matching the bus loop.
        use std::hint::black_box;
        const FRAMES: usize = 480_000; // 10 s of audio
        let mut t = |label: &str, f: &mut dyn FnMut(usize)| {
            let t0 = std::time::Instant::now();
            f(FRAMES);
            let secs = t0.elapsed().as_secs_f64();
            eprintln!("{label:<34} {:>5.2} % of one core", secs / 10.0 * 100.0);
        };
        let a = 0.35f32;
        t("decode x2", &mut |n| {
            let k = Knee::new(a);
            for i in 0..n {
                let x = black_box(i as f32 * 1e-5);
                black_box(decode(x, &k) + decode(x * 0.7, &k));
            }
        });
        t("de-emphasis x2", &mut |n| {
            let (mut e0, mut e1) = (Emphasis::new(SR, true), Emphasis::new(SR, true));
            for i in 0..n {
                let x = black_box(i as f32 * 1e-5);
                black_box(e0.process(x) + e1.process(x));
            }
        });
        t("noise x2", &mut |n| {
            let (mut n0, mut n1) = (Rng(1), Rng(2));
            for i in 0..n {
                let x = black_box(i as f32 * 1e-5);
                black_box((n0.next() + n1.next()) * x);
            }
        });
        t("bandwidth pole x2", &mut |n| {
            let mut b0 = OnePole { a: OnePole::coef(100_000.0, SR), z: 0.0 };
            let mut b1 = b0;
            for i in 0..n {
                let x = black_box(i as f32 * 1e-5);
                black_box(b0.process(x) + b1.process(x));
            }
        });
    }

    /// Measurement bench, not a pass/fail test: run with
    /// `cargo test --release -- --ignored bench --nocapture`.
    #[test]
    #[ignore]
    fn bench_table() {
        // Seed 4 here, not the shipped default: `even_tgt` is a per-unit random, so H2 in these
        // numbers is not comparable to `docs/validation` (which runs the plugin at seed 0). For the
        // reference-comparable figure use `harmonics_are_console_like` or `tools/measure.py`.
        let n = 48_000;
        let sr = SR;
        let pair = |drive: f32, amp: f32, f: f32| {
            let out = pair_render(
                Settings { summing: 0.35, drive, channels: 16, seed: 4 },
                amp,
                f,
                n,
            );
            let t = &out[9600..];
            let fnd = goertzel(t, f, sr);
            // Above a quarter of the sample rate the harmonic does not exist to measure: it folds
            // back down and would be reported as if it were a harmonic.
            let harm = |k: f32| {
                if k * f < sr / 2.0 {
                    20.0 * (goertzel(t, k * f, sr) / fnd).log10()
                } else {
                    f32::NAN
                }
            };
            let dc = t.iter().sum::<f32>() / t.len() as f32;
            eprintln!(
                "D{drive:.2} N16 {amp:.3}@{f:>6.0}Hz: gain {:+.2} dB  H2 {:>6.1}  H3 {:>6.1} dB  \
                 dc {:+.1} dB",
                20.0 * (fnd / amp).log10(),
                harm(2.0),
                harm(3.0),
                20.0 * dc.abs().max(1e-12).log10()
            );
        };

        for drive in [0.0f32, 0.3, 0.9] {
            eprintln!("--- level sweep, 1 kHz, Drive {drive}, pair (channel+16ch bus) ---");
            for amp in [0.03f32, 0.1, 0.3, 0.6] {
                pair(drive, amp, 1000.0);
            }
        }
        eprintln!("--- frequency sweep, 0.5 (-6 dBFS), Drive 0.5 ---");
        for f in [5.0f32, 10.0, 20.0, 30.0, 60.0, 120.0, 500.0, 2000.0, 5000.0, 10_000.0, 15_000.0] {
            pair(0.5, 0.5, f);
        }

        // Aliasing: everything in the output that is not a multiple of 1 kHz.
        let out = pair_render(
            Settings { summing: 0.5, drive: 1.0, channels: 16, seed: 2 },
            0.6,
            1000.0,
            n,
        );
        let fnd = goertzel(&out[9600..], 1000.0, sr);
        let mut worst = (0.0f32, 0.0f32);
        let mut f = 200.0f32;
        while f < 20_000.0 {
            if (f / 1000.0 - (f / 1000.0).round()).abs() > 0.2 {
                let m = goertzel(&out[9600..], f, sr);
                if m > worst.1 {
                    worst = (f, m);
                }
            }
            f += 250.0;
        }
        eprintln!(
            "--- aliasing at Drive 1, 0.6 @ 1 kHz: worst non-harmonic {:.0} Hz at {:.1} dB ---",
            worst.0,
            20.0 * (worst.1 / fnd).log10()
        );

        // Iron: harmonics of a low tone, the classic transformer test.
        eprintln!("--- transformer harmonics, 50 Hz, Drive 0.7, N=16 ---");
        for amp in [0.03f32, 0.1, 0.3] {
            pair(0.7, amp, 50.0);
        }

        // Offset: does the bus settle at zero, or does the flux pole leave a wander?
        let mut c = Console::new(sr);
        let s = Settings { summing: 0.35, drive: 1.0, channels: 16, seed: 4 };
        c.set(s);
        c.snap();
        let mut l = vec![0.0f32; 48_000];
        let mut means = Vec::new();
        for _ in 0..8 {
            for (i, x) in l.iter_mut().enumerate() {
                *x = 0.7 * (TAU * 50.0 * i as f32 / sr).sin();
            }
            c.process(Mode::Bus, &mut l, &mut []);
            means.push(l.iter().sum::<f32>() / l.len() as f32);
        }
        // The transformer settles out of its startup transient on the first block, so every
        // window after that must be flat: a nonzero later window means a real DC leak.
        eprintln!("--- 50 Hz @ Drive 1: offset per second block (dBFS) ---");
        eprintln!(
            "{:?}",
            means.iter().skip(1).map(|&m| (20.0 * m.abs().max(1e-12).log10() * 10.0).round() / 10.0).collect::<Vec<_>>()
        );
    }

    /// Pins the even/odd balance to the validated snapshot
    /// (`docs/validation/2026-11-11-bx-reference/after`): at the shipped default seed, H2 sits
    /// 16-19 dB under H3 at every level. The gap is seed-dependent -- `even_tgt` is a per-unit
    /// random span -- so measuring any other seed and comparing the absolute number is meaningless.
    /// bx_console SSL 4000 E measures H2 = H3 and Waves NLS Nevo measures H2 21 dB *above* H3, so
    /// this end of the range is the reference set's clean side, not an outlier.
    #[test]
    fn harmonics_are_console_like() {
        let s = Settings { summing: 0.35, drive: 0.3, channels: 16, seed: 0 };
        for amp in [0.03f32, 0.1, 0.3, 0.6] {
            let out = pair_render(s, amp, 1000.0, 48_000);
            let t = &out[9600..];
            let f = goertzel(t, 1000.0, SR);
            let h2 = 20.0 * (goertzel(t, 2000.0, SR) / f).log10();
            let h3 = 20.0 * (goertzel(t, 3000.0, SR) / f).log10();
            assert!((14.0..22.0).contains(&(h3 - h2)), "H2/H3 out of range at {amp}: {h2} {h3}");
            // Real even-order content, not just f32 dust, and odd order still in charge.
            assert!(h2 < -70.0, "too much H2 at {amp}: {h2}");
            assert!(h3 > -110.0, "no distortion at all at {amp}: {h3}");
        }
    }

    #[test]
    fn render_does_not_depend_on_the_host_block_size() {
        let n = 9600;
        let x = rng_audio(n, 21);
        let sc: Vec<f32> = rng_audio(n, 22).iter().map(|v| v * 0.5).collect();
        let render = |block: usize| {
            let mut c = Console::new(SR);
            c.set(Settings { summing: 0.6, drive: 0.7, channels: 24, seed: 3 });
            c.snap();
            let (mut l, mut r) = (x.clone(), x.clone());
            for start in (0..n).step_by(block) {
                let end = (start + block).min(n);
                let feed = BusFeed {
                    bleed: 0.5,
                    load: 1.0,
                    sc: Some((&sc[start..end], &sc[start..end])),
                    ..Default::default()
                };
                c.set(Settings { summing: 0.6, drive: 0.7, channels: 24, seed: 3 });
                c.process_sc(Mode::Bus, &mut l[start..end], &mut r[start..end], feed);
            }
            l
        };
        let one = render(1);
        assert_eq!(one, render(64), "64-sample blocks differ");
        assert_eq!(one, render(4096), "4096-sample blocks differ");
    }

    #[test]
    fn noise_floor_has_no_dc() {
        let mut c = Console::new(SR);
        c.set(Settings { channels: 48, ..Settings::default() });
        c.snap();
        let (mut l, mut r) = (vec![0.0f32; 96000], vec![0.0f32; 96000]);
        c.process(Mode::Bus, &mut l, &mut r);
        let mean = l[48000..].iter().map(|&v| v as f64).sum::<f64>() / 48000.0;
        assert!(mean.abs() < 1e-7, "DC {mean}");
    }

    #[test]
    fn same_sound_at_every_sample_rate() {
        // Gain and third harmonic of a 1 kHz bus tone, with the transformer on.
        let measure = |sr: f32| {
            let mut c = Console::new(sr);
            c.set(Settings { summing: 0.35, drive: 0.7, channels: 16, seed: 1 });
            c.snap();
            let n = sr as usize;
            let tone: Vec<f32> =
                (0..n).map(|i| encode(0.25 * (TAU * 1000.0 * i as f32 / sr).sin(), c.a_cur)).collect();
            let (mut l, mut r) = (tone.clone(), tone);
            c.process(Mode::Bus, &mut l, &mut r);
            let tail = &l[n / 2..];
            let f1 = goertzel(tail, 1000.0, sr);
            (20.0 * (f1 / 0.25).log10(), 20.0 * (goertzel(tail, 3000.0, sr) / f1).log10())
        };
        let (g48, h48) = measure(48000.0);
        for sr in [44100.0f32, 96000.0] {
            let (g, h) = measure(sr);
            assert!((g - g48).abs() < 0.1, "gain at {sr}: {g} vs {g48}");
            assert!((h - h48).abs() < 1.5, "H3 at {sr}: {h} vs {h48}");
        }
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
