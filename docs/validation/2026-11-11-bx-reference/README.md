# bx_console reference measurement (2026-11-11)

## Method

`tools/measure.py` hosts every plugin in the same process with pedalboard at 48 kHz, 512-sample
blocks, and writes one JSON per device with the full parameter dump.

- **console_sum**: one Channel instance per track, plain sum, one Bus instance. Link and Auto are
  off so the instances do not share state between renders.
- **bx_console SSL 4000 E, N, AMEK 9099**: one channel strip per track, plain sum, which is how bx
  is used (it has no summing stage). Filters, dynamics, EQ, mono maker and width are off. THD and
  V-Gain stay at their shipped defaults.
- **Waves NLS Spike, Mike, Nevo** (V17.4, added 2026-11-12): NLS Channel per track, plain sum, NLS
  Buss, every control at its shipped default (Drive 0, Noise off). pedalboard cannot scan the Waves
  shell, so these go through `tools/auhost.swift`, which opens the AudioUnit by its component code.
  Offline there is no way to give each track its own console channel, so every track uses the same
  channel unit (reset between tracks): the per-channel spread of the real NLS is not in these numbers.

Tones use whole-hertz frequencies over the last half second, so the FFT bins are coherent.
`interaction_db` is `out(all) - Σ out(each alone) + (N-1)·out(silence)`: only the cross terms
between tracks remain, because console_sum's noise is deterministic and additive.

`baseline/` is the code before the recalibration (`55f6dba`), `after/` is after (`2fa89d5`).
`SUMMARY.md` in each is `tools/summary.py` over the JSON files. The bx files in `after/` are copied
from `baseline/`, not re-rendered: bx did not change. The interaction metric's own floor is
−107 dB (the `"1"` entry), so the N ≥ 2 values are well clear of it.

## What bx is, and is not, a reference for

Hosted offline, bx_console's THD control has no measurable effect. With noise off, THD Off and THD
−30 render bit-identically on N and 9099, and differ by −111 dB on the 4000 E. Its harmonics stay
below −100 dBc at every level tested. This could be the host, the licence state, or the design.
It was not resolved, so bx is used only for:

- transparency at nominal level: flat to ±0.1 dB, harmonics under −100 dBc
- noise floor: −90 to −100 dBFS RMS at default V-Gain
- channel matching: L/R within 0.1 dB

Its inter-track interaction is zero by design (each strip is independent, and the sum is linear).
The numbers in its `interaction_db` column are its random noise, not interaction. console_sum's
interaction is its own design, with no bx counterpart.

## What Waves NLS is a reference for

NLS is a summing plugin with a channel and a buss stage, like console_sum, and its THD, IMD and
interaction all respond to level, so it is the reference for how much colour a summing plugin ships
with. Defaults, 50 Hz @ −18 dBFS: Spike −29 dB (mostly H2), Mike −56 dB, Nevo −70 dB. Its buss
saturates the sum, so 16 tracks interact at −17 to −21 dB. It is not oversampled either: the
15 kHz alias spur is −32 (Spike), −44 (Mike) and −79 dBc (Nevo). Mike rolls off −1.1 dB at 20 kHz
and has 1 dB L/R difference at 16 kHz; Spike is −2.5 dB at 20 kHz.

## Where console_sum deliberately differs from bx

At the default Drive (30 %) console_sum is about 50 dB less transparent than bx at 50 Hz
(−59 dB vs below −100 dBc). That target comes from this project's own choice of a desk with some
transformer at 0 VU, not from bx. At Drive 0 % it measures −113 dB, in line with bx. Against NLS the
default sits between Mike (−56) and Nevo (−70) at 50 Hz, and is cleaner than all three studios in
the mids and highs (1 kHz −84, 5 kHz −99 dB), in aliasing (−95 dBc) and in 16-track interaction
(−34 dB).

## Pass criteria (console_sum, defaults, 16 channels)

| Criterion | Target | after/ |
|---|---|---|
| THD 1 kHz @ −18 dBFS | ≤ −80 dB | −84.4 |
| THD 50 Hz @ −18 dBFS | ≤ −55 dB | −58.6 |
| Response 32 Hz – 20 kHz @ −30 dBFS | within ±0.3 dB | −0.22 … +0.10 |
| L/R match at 16 kHz | ≤ 0.2 dB | 0.09 |
| Noise DC | < 1e-7 | 1e-8 |
| Alias spur, 15 kHz @ −6 dBFS | ≤ −80 dBc | −94.7 |
| Host block size changes output | never | bit-identical at 1 / 64 / 4096 (unit test) |
| 44.1 / 48 / 96 kHz, 1 kHz gain | within 0.1 dB | unit test |

## Listening

`tools/render_abx.py STEMS_DIR OUT_DIR` renders a plain sum, console_sum, the three bx models
and the three NLS studios from a folder of WAV stems. The versions are level-matched by RMS,
renamed A–H at random, and the answers go to `KEY.json`. Listening was not done here; it needs real multitrack stems and ears.
