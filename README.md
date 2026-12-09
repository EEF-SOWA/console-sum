# Console Sum

A summing console you insert and forget. The interaction grows with the number of tracks, because
the channel encoder and the bus decoder are an exact mathematical pair — one track cancels to the
last bit, thirty-two do not.

VST3, standalone and a Max for Live device, 0 samples latency, ~4.5 % of one core for a 32-channel bus.

See [MANUAL.md](MANUAL.md) for how to use it, what the controls do, and the measured limits.

## Build

```sh
cargo test                      # 67 tests: null, IMD growth, aliasing, hysteresis, loading,
                                #   block-size and sample-rate invariance, golden render
cargo run --release --bin console_sum            # standalone, no DAW needed
cargo run --release -p xtask -- bundle console_sum --release
# -> target/bundled/console_sum.{vst3,app}
```

Install (per-user, no admin):

```sh
cp -R target/bundled/console_sum.vst3 ~/Library/Audio/Plug-Ins/VST3/
```

Measure the DSP (ignored by default; prints gain, H2, H3, DC, aliasing):
`cargo test --release --lib -- --ignored bench_table --nocapture`. Folded energy per model and
Drive: `cargo test --release --lib -- --ignored alias_table --nocapture`.
To compare against the reference plugins, re-run `tools/measure.py` and diff against
`docs/validation/2026-11-11-bx-reference/`.

Requires a stable Rust toolchain. `nih_plug` is pinned to a git revision.

## Layout

| File | Contents |
|---|---|
| `src/dsp.rs` | The cubic encode/decode pair, transformer path, crosstalk, loading, tolerance EQ, console model profiles |
| `src/hysteresis.rs` | Jiles-Atherton core, field-domain integration |
| `src/lib.rs` | Parameters, audio IO, process |
| `src/link.rs` | Process-wide Summing / channel-count link between instances |
| `src/editor/` | egui front panel (`mod.rs`, `theme.rs`, `widgets.rs`) |
| `max/ConsoleSum.amxd` | Max for Live device hosting the VST3 in `vst~`; written by `tools/make_amxd.py` |
| `MANUAL.md` | Product manual |
| `tools/measure.py` | Offline measurement vs bx_console (pedalboard) and Waves NLS (`tools/auhost.swift`); `tools/render_abx.py` blind A/B set |
| `tools/render_models.py` | Blind listening set: plain sum and every console model |
| `docs/validation/` | Measurement evidence |

## Status

Validated with `pluginval --strictness-level 10` (VST3). CLAP was dropped for the MVP, so its
`clap-validator` results no longer apply.
Not yet: AU (by decision), Windows signing and
macOS notarization (needs an Apple developer account), presets, licensing. CI builds Windows and macOS.
