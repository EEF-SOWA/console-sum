# SUMZERO

[한국어](README.md) | **English**

Analog-style console summing as a VST3 plugin. Put one instance on every track in **Channel** mode
and one on the mix bus in **Bus** mode. The channel encoder and the bus decoder are an exact
mathematical pair, so one track cancels out and the character comes only from tracks meeting on the
bus: the more tracks, the more they interact.

<p align="center">
  <img src="docs/sumzero-channel-ui.png" width="384" alt="SUMZERO in Channel mode: VU meter, Fader, Summing and the linked channel count">
  <img src="docs/sumzero-bus-ui.png" width="384" alt="SUMZERO in Bus mode: VU meter, six console models, Drive, Summing, Channels, Output, Bleed and Load">
</p>

*Both screenshots are rendered by the plugin's own UI code with sample settings and levels.*

## Download

**[Download the latest release](https://github.com/EEF-SOWA/sumzero/releases/latest)**

| File | Contents |
| --- | --- |
| **macOS ZIP** (`SUMZERO-macOS.zip`, Apple Silicon) | `VST3` / `Standalone` + `INSTALL.txt` |
| **Windows x64 ZIP** (`SUMZERO-Windows-x64.zip`) | `VST3` / `Standalone` + `INSTALL.txt` |

There is no CLAP or AU build. Quit your DAW, copy the files to the folders below, then rescan plug-ins.

**macOS**

- VST3: `~/Library/Audio/Plug-Ins/VST3/`
- Standalone (`.app`): `/Applications/`

To install for all users, use `/Library` instead of `~/Library`.

**Windows**

- VST3: `C:\Program Files\Common Files\VST3\`
- Standalone (`.exe`): run it from any folder

The macOS build is ad-hoc signed and not notarized, so macOS may block it the first time.
`INSTALL.txt` in the ZIP explains how to allow it.

## Features

- **Six console models** on the bus: Neutral, Neve, SSL, API, Harrison and Dangerous.
- **Linked instances**: Summing is shared by every instance in the same host process, and the bus
  counts the live channels for you.
- **Every instance is a different unit**: small per-unit tolerances in EQ, gain, harmonics and noise.
- **0 samples of latency**, about 4.5 % of one core for a 32-channel bus.
- **Max for Live device** that hosts the VST3 and links with it.

[MANUAL.md](MANUAL.md) explains every control and lists the measured limits.

## Quick start

1. Insert SUMZERO on every track, before the DAW fader. Leave it on **Channel**.
2. Insert it on the mix bus and switch it to **Bus**.
3. Keep the DAW faders at 0 dB and mix with the plugin's **Fader**. Aim for peaks near 0 VU
   (−18 dBFS).
4. Pick a console model on the bus, then set **Drive** and **Summing**.

## Controls

| Control | Mode | Function |
|---|---|---|
| Fader | Channel | Level before the encoder, −60 to +12 dB |
| Summing | Both | Amount of interaction between tracks. Shared by all linked instances |
| Model | Bus | Which console the bus behaves like |
| Drive | Bus | How hard the output stage is pushed. **Zero**, **Light** and **Heavy** are starting points |
| Channels | Bus | Track count the console reacts to: bandwidth, drive and noise. **Auto CH** counts live instances |
| Output | Bus | Makeup gain after the decoder, −12 to +12 dB |
| Bleed, Load | Bus | Crosstalk source and supply sag, driven by a sidechain. No effect with nothing routed |
| Unit | Both | This instance's tolerances. **CAL** is the calibrated unit, **RND** picks a random one |
| Clean | Both | Runs only the encode/decode pair. The controls it bypasses fade on the panel |

Drag a knob to set it, hold Shift for fine steps, double-click to type, and Cmd/Ctrl-click to reset.

### Console models

| Model | THD, 1 kHz at −2 dBFS, Drive 30 % | THD, 100 Hz at −2 dBFS, Drive 100 % | Character |
|---|---|---|---|
| Neutral | −51.5 dB | −17.8 dB | The original SUMZERO voicing |
| Neve | −63.9 dB | −34.2 dB, even | Transformer core, low end first, a little noisier |
| SSL | −90.2 dB | −25.9 dB, odd | Very clean until pushed, then breaks up hard |
| API | −74.2 dB | −25.2 dB, odd | Steeper bass corner, bass bleeds between L and R |
| Harrison | −78.6 dB | −33.7 dB, even | Mild core, low crosstalk |
| Dangerous | −84.4 dB | −38.2 dB, even | Almost no core, flat to 50 kHz |

The models are built from published specifications, not from the circuits or from recordings of the
hardware. Sources and design choices are in
[docs/2026-11-18-console-model-targets.md](docs/2026-11-18-console-model-targets.md).

## Formats

| Format | Status |
|---|---|
| VST3 | macOS and Windows, built by CI |
| Standalone | macOS and Windows, built by CI |
| Max for Live | `max/ConsoleSum.amxd`, needs the VST3 installed |
| AU, CLAP | Not provided |

Prebuilt files are under [Download](#download). There is no notarized build or installer yet.
`ConsoleSum.amxd` is not in the ZIP; get it from this repository.

## Build and install

You need a stable Rust toolchain.

```sh
cargo run --release -p xtask -- bundle console_sum --release   # target/bundled/SUMZERO.{vst3,app}
cp -R target/bundled/SUMZERO.vst3 ~/Library/Audio/Plug-Ins/VST3/   # macOS, current user
cargo run --release --bin console_sum                          # standalone, no DAW needed
```

### Max for Live

Install `SUMZERO.vst3` first, then copy `max/ConsoleSum.amxd` to
`User Library/Presets/Audio Effects/Max Audio Effect/`. The device exposes Mode, Model, Summing,
Drive, Fader, Output, Channels, Unit and Clean; **EDIT** opens the full plugin window. Bleed and Load
are left out because they need a sidechain. `python3 tools/make_amxd.py` rebuilds the device.

## Test

```sh
cargo test                     # DSP, link and UI layout
cargo clippy --all-targets
python3 tools/render_ui.py     # redraws both screenshots, no window or GPU needed
```

The DSP tests cover the single-track null, intermodulation growth, aliasing, block sizes, sample
rates, non-finite input and a golden render. The layout test draws both modes with every model and
fails on clipped text, overlapping text or content that does not fit.

On Linux the build needs the X11, XCB, OpenGL, ALSA and JACK development packages.

Measurement tables, ignored by default:

```sh
cargo test --release --lib -- --ignored bench_table --nocapture   # gain, H2, H3, DC, aliasing
cargo test --release --lib -- --ignored alias_table --nocapture   # folded energy per model and Drive
```

## Validation status

| Gate | Status |
|---|---|
| `cargo test` | Passes: 73 tests, 7 ignored (macOS arm64 & Linux x86_64, 2026-12-27) |
| `cargo clippy --all-targets` | No lints in this code. The VST3 export macro in `nih_plug` triggers a future-compatibility warning |
| `pluginval --strictness-level 10`, VST3 | Passes (macOS arm64, 2026-12-27) |
| Current UI in a DAW | Not checked |
| Max for Live device with the current UI | Not checked |

Measurements against other plugins are in
[docs/validation/2026-11-11-bx-reference/](docs/validation/2026-11-11-bx-reference/README.md).

## Source layout

| Path | Contents |
|---|---|
| `src/dsp.rs` | Encode/decode pair, output stage, crosstalk, loading, console models |
| `src/hysteresis.rs` | Jiles-Atherton transformer core |
| `src/lib.rs` | Parameters, audio I/O and processing |
| `src/link.rs` | Shared Summing and channel count between instances |
| `src/editor/` | Front panel (egui) and its headless renderer |
| `max/` | Max for Live device |
| `tools/` | Measurement, listening-test and rendering scripts |

## License

This source code is licensed under the ISC License; see [LICENSE](LICENSE) (also declared in
`Cargo.toml`).

The VST3 bindings used by `nih_plug` ([vst3-sys](https://github.com/RustAudio/vst3-sys)) are GPLv3, so
a distributed VST3 build must comply with the GPLv3.

The embedded fonts, Barlow Condensed, Inter and JetBrains Mono, are used under the SIL Open Font
License 1.1. The license texts are in `assets/fonts/`.

Product and company names belong to their owners. They identify the consoles whose published
specifications guided each model. EON Audio is not affiliated with or endorsed by them.
