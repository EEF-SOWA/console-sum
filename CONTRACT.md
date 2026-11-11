> **Historical.** This was the original split-of-work spec. The code has moved on: the transformer is a
> Jiles-Atherton core (`src/hysteresis.rs`, not ADAA tanh), `inv_cubic` runs 6 steps, the DC blocker is
> ~5 Hz, there is a pre-emphasis pair around the cubic, and `process_sc` takes a `BusFeed`. Trust `src/dsp.rs`.

# console-sum — interface contract (read-only, do not edit)

Standalone nih-plug VST3/CLAP plugin implementing the design in
`/Users/sungha/dev/multi-fx-rack/docs/2026-11-11-summing-plugin-design.md`.

Split of work:
- `src/dsp.rs` — std-only DSP, no nih_plug imports. Owns all state and all `#[cfg(test)]` tests.
- `src/lib.rs` + `src/editor.rs` + `Cargo.toml` — plugin shell, params, egui editor. Calls only the API below.
- `xtask/` — copy of `/Users/sungha/dev/multi-fx-rack/xtask` (3-line nih_plug_xtask launcher).

Nobody edits a file outside their own list.

## The exact API `src/dsp.rs` must expose

```rust
#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub summing: f32,   // knob 0..1
    pub drive: f32,     // knob 0..1
    pub channels: u32,  // 1..48
    pub seed: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode { Channel, Bus }

pub struct Console { /* opaque */ }

impl Console {
    pub fn new(sample_rate: f32) -> Self;
    pub fn reset(&mut self);                        // clear every state variable
    pub fn set_sample_rate(&mut self, sr: f32);     // recompute sample-rate dependent coefficients
    pub fn set(&mut self, s: Settings);             // called once per block; rebuild seed EQ if seed changed
    /// In-place. `r` empty means mono. Lengths of `l` and `r` are equal when not empty.
    pub fn process(&mut self, mode: Mode, l: &mut [f32], r: &mut [f32]);
    /// Bus mode with an optional routed sidechain as the bleed source (`bleed` crossfades to it).
    pub fn process_sc(&mut self, mode: Mode, l: &mut [f32], r: &mut [f32],
                      bleed: f32, sc: Option<(&[f32], &[f32])>);
}
```

`process` must not allocate and must stay finite for any input (`assert_process_allocs` is on in the host).

## Numbers — use exactly these

Common: `s = 0.5`, `a = 0.05 + 0.30 * k²` where `k` is the summing knob quantized to `1/32` steps
(quantize so channel and bus instances always agree), `L = 1/sqrt(3a)`, `lim = 2L/3`.

### Channel mode (per sample, per channel, L and R independent)
```
x → seed EQ (linear biquad) → u = s*x → y = u - a*u³
```
Seed EQ: `splitmix64` chain from the seed → `g_db = (r1-0.5)*0.8`, `fc = 8000*(0.85+0.3*r2)`,
`q = 0.5 + 0.3*r3`; RBJ peaking biquad at `fc`, gain `g_db`, Q `q`. L uses the seed as given,
R uses the seed hashed once more (`seed ^ 0x9E37_79B9_7F4A_7C15` and re-run splitmix) so the two
sides differ like two console channels.

### Bus mode (per sample, per channel)
```
Y → soft clamp to ±lim → X = inv_cubic(Y)/s → L/R crosstalk → transformer → bandwidth LP → noise
```
Order matters. `inv_cubic` is guarded Newton from `y`:

```rust
// f(x)=x-a x^3 inverse. y pre-clamped to [-2L/3, 2L/3] by the soft clamp.
fn inv_cubic(y: f32, a: f32) -> f32 {
    let lim = (1.0 / (3.0 * a)).sqrt();
    let mut x = y.clamp(-lim, lim);
    for _ in 0..4 {
        let f = x - a * x * x * x - y;
        let df = 1.0 - 3.0 * a * x * x;
        if df < 1e-4 { break; }
        x = (x - f / df).clamp(-lim, lim);
    }
    x
}
```
Soft clamp (C1, only touches the knee): with `knee = 0.9*lim`,
`|Y| <= knee → Y`, else `sign*(knee + (lim-knee)*tanh((|Y|-knee)/(lim-knee)))`.

Crosstalk (stereo only, skipped when mono), fixed `k = 10^(-70/20)`:
```
L' = L + k*H(R),  R' = R + k*H(L)
H  = 1st-order highpass at 3 kHz  →  0.15 ms delay (ring buffer, size ≥ 0.2 ms at 192 kHz)
```

Transformer, bypassed entirely when `drive < 1e-4` (and keep its state at zero while bypassed):
```
alpha = exp(-TAU*4.0/sr)          // 4 Hz leaky integrator
Φ     = alpha*Φ + x
u     = adaa_tanh(Φ * g)          // 1st-order ADAA, f64 internally
y     = u - u_prev                // one-sample memory
y     = dc_block(y)               // R = 0.9995, y - x_prev + R*y_prev  (≈3.5 Hz)
g     = (1.0 + 6.0*drive) * (1.0 + 0.1*sqrt(N))
```
ADAA tanh: copy the working implementation from `/Users/sungha/dev/multi-fx-rack/src/fx.rs`
(`struct Adaa`, ~line 85-130) — 1st-order antiderivative `ln(cosh)`, f64, `dx.abs() < 1e-6` fallback.

Bandwidth LP: 1st-order one-pole at `fc = max(8000, 22000 - 120*(N-1))` Hz.

Noise: `level_db = -108 + 10*log10(N)` dBFS, added at the very end. Pink-ish is enough:
`0.7*white + 0.7*one_pole_lp(white, 1500 Hz)`, xorshift seeded from the seed.

## Required tests (`#[cfg(test)] mod tests` in `src/dsp.rs`)

1. `inv_cubic(f(u)) ≈ u` within `1e-5` for `u` in `-0.9..=0.9` step `0.05`, `a` in `{0.05, 0.2, 0.35}`.
2. Single-channel null: for 2000 samples of a loud pseudo-random signal, `decode(encode(x)) - x` peak `< 1e-6`
   (`a` at max, drive 0).
3. Summing grows with channel count: two tones (1 kHz + 1.1 kHz) through `Channel`, N copies summed with
   distinct gains/phases, `Bus` decode; residual RMS after removing the linear part increases monotonically
   for N = 1,2,4,8,16 and is ~0 at N = 1.
4. 32 channels at full scale (0.999) → output finite (no NaN/Inf) and `|out| <= 1.5`.
5. Transformer on (`drive` 0.7) with a 60 Hz + 10 kHz burst → output finite, and mean output over 1 s of
   silence after the burst decays to `< 1e-3`.
6. Stereo bus crosstalk leaks: L-only input produces a non-zero R output, and the mono sum (L+R) RMS is
   within 1 dB of the input RMS.

Run `cargo test` yourself and make them pass. Do not weaken a tolerance to make a test pass — fix the DSP.
