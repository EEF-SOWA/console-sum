# Console Sum UI Reference Research & Implementation Plan (2026-11-17)

## Answer

To fit the reference summing workflow (Waves NLS, Brainworx bx_console, Slate VCC, Sonimus Satson/Britson, Airwindows PurestConsole) while passing `audio-knowledge/ui/design-quality-rubric.md`, `console_sum` should keep its single-binary Channel/Bus split, elevate the Channel pre-encoder `Fader` plus a new `-18 dBFS = 0 VU` meter as the primary gain-staging anchor, replace flat 16 px bars with 32 px hit-target console controls on a strict 4 px grid with bundled OFL fonts, and add a `Drive 0%` (`bx`-transparent) quick preset plus a Link-mismatch warning badge.

---

## Details (Reference Research)

### 1. Channel vs Bus Separation & Workflow Friction

- **Confirmed (`[web]`, `[platforms]`)**: All direct summing references separate track-level `Channel` and master/subgroup `Buss` interfaces (Waves NLS Channel/Buss, Slate VCC Virtual Channel/Mixbuss, Sonimus Satson/Britson, Airwindows PurestConsole) rather than mixing both workflows on one cluttered strip — [Waves NLS manual](https://www.waves.com/1lib/pdf/plugins/nls-non-linear-summer.pdf), [Slate VCC](https://support.slatedigital.com/hc/en-us/articles/211057928-Virtual-Console-Collection), [Airwindows PurestConsole](https://gearspace.com/threads/airwindows-purestconsole-au-mac-and-pc-vst.1195581/).
- **Single-source (`[platforms]`)**: Waves NLS users report friction across 32+ tracks from duplicated instances locking the same channel unit, an 8-group VCA cap, subgroup/master VCA double-gain confusion, and a ±12 dB fader range on Buss that duplicates channel faders — [r/audioengineering 2019-05-11](https://www.reddit.com/r/audioengineering/comments/bna1cy/i_have_a_couple_questions_about_console_emulation/), [r/audioengineering 2025-11-06](https://www.reddit.com/r/audioengineering/comments/1oq7v7p/for_folks_using_waves_nls_whats_your/), [Gearspace 2014-11-10](https://gearspace.com/board/music-computers/966000-waves-nls-subgroup-routing-confusion.html).
- **Single-source (`[platforms]`)**: Airwindows PurestConsole's lack of UI and strict unity-gain requirement forces users to freeze DAW faders and stack external gain utilities, and bypassing only one end leaves un-decoded distortion — [rcjach blog 2021-07-02](https://rcjach.github.io/blog/aw-console-basics/).

### 2. Gain Staging, Metering & Calibration

- **Confirmed (`[web]`, `[web_search]`)**: Sonimus Satson/Britson center their UI around a `0 VU = -18 dBFS` VU meter (with `-20/-18/-14` calibration and `PRE`/`POST` switching) so tracks hit the console sweet spot before the bus — [Sonimus Satson manual](https://sonimus.com/files/2023/06/Sonimus-Satson-Manual-EN.pdf), [Sonimus Britson manual](https://sonimus.com/files/2020/01/Britson_1.1_Manual_EN.pdf).
- **Confirmed (`[web]`, `[web_search]`)**: Slate VCC uses a three-tier vertical hierarchy: upper analog VU meter + calibration + Clip LED, middle stepped Console Selector + Drive + Input/Output trims, and lower group/bypass switches — [Slate VCC](https://slatedigital.com/virtual-console-collection/).
- **Confirmed (`[web_search]`)**: Waves NLS `Drive` (`0..+12`) increases harmonics while reducing internal headroom with automatic makeup compensation, paired with `-12..+12 dB` `Trim`/`Output` for level matching — [Waves NLS manual](https://www.waves.com/1lib/pdf/plugins/nls-non-linear-summer.pdf).

### 3. Tolerance Modeling, Multi-Instance Control & Visual Density

- **Confirmed (`[web]`, `[web_search]`)**: Brainworx `bx_console` (`SSL 4000 E`, `N`, `AMEK 9099`) exposes a `TMT` channel selector (up to 72 channels) with `Random All` and Analog/Digital stereo mode alongside compact `V-Gain` (noise) and `THD` knobs — [bx_console SSL 4000 E manual](https://files.plugin-alliance.com/products/bx_console_ssl_4000_e/bx_console_ssl_4000_e_manual.pdf).
- **Single-source (`[platforms]`)**: Users criticize dense channel strips like `bx_console AMEK 9099` and Slate VMR racks for knob crowding on 40–60+ track mixes, while criticizing Sonimus Satson for hiding Drive, Crosstalk, and Grouping behind a logo click (low discoverability) — [r/plugindeals 2022-08-11](https://www.reddit.com/r/plugindeals/comments/wlktm5/2999_bx_console_amek_9099/), [r/mixingmastering 2023-09-18](https://www.reddit.com/r/mixingmastering/comments/16loqdy/what_do_you_use_for_summing_daw_emulations_like/), [Gearspace Satson](https://gearspace.com/gear/sonimus-satson.8519/).

---

## For this codebase (`/Users/sungha/dev/console-sum` & `design-quality-rubric.md`)

| Need (Reference + Rubric) | Current Status in Repo | Plan / What to Change |
|---|---|---|
| Hero control hierarchy (Rubric §1) | Equal 46%/54% card grid with uniform 16 px bars (`src/editor/mod.rs:61-331`) | Make Channel `Fader` + VU meter the dominant strip; make Bus `Drive`/`Channels`/Headroom+VU the focal block |
| `0 VU = -18 dBFS` track metering (`MANUAL.md:97`, Satson/VCC) | Bus has clamp headroom bar only (`src/editor/widgets.rs:344`); Channel has no meter | Add lock-free pre-encoder `channel_vu` and `bus_vu` (`300 ms` rise / `1 s` fall) anchored at `-18 dBFS = 0 VU` |
| `>= 10.5 px` type & bundled OFL font (Rubric Hard Gate) | `FontId::monospace(9.5)` (`widgets.rs:282`), `.small()` ~10 px, system egui font | Bundle an OFL UI + mono font via `ctx.set_fonts`; restrict to 5 sizes (`10.5 / 11.5 / 13 / 16 / 20`) |
| Contrast `>= 4.5:1` text, `>= 3:1` borders (Rubric Hard Gate) | `TEXT_MUTED` on `PANEL_BG` is `2.99:1`, `PANEL_BORDER` is `1.31:1` (`theme.rs:4-14`) | Brighten `TEXT_MUTED` to `>= 4.5:1` (e.g. `#9099A8`); raise interactive border/bevel contrast to `>= 3:1` |
| Hit targets `>= 32x32` + keyboard/focus (Rubric Hard Gate) | `param_bar` height is `16 px` (`widgets.rs:189`); small buttons have `(7,3)` padding, no focus ring | Enlarge slider hit rects to `32 px` height, buttons to `>= 28-32 px`, add keyboard arrows/Home and focus ring |
| 4 px spacing tokens & 45° top-left light (Rubric Tokens) | Uses `6.0`, `10`, `34.0` (`mod.rs:170`, `theme.rs:48`, `widgets.rs:249`); flat strokes | Snap all padding/gaps to `4 / 8 / 12 / 16 / 24`; add consistent 1 px top-left highlight & bottom-right shadow |
| Multi-instance Link & `bx` transparency parity (`MANUAL.md:42,57`) | `Link` shares Summing silently; `Light`/`Heavy` presets only (`mod.rs:207-214`) | Show live channel count + amber `MISMATCH` badge if `Link` is off and `Summing != SHARED`; add `Zero` (`Drive 0%`) chip for `bx`-level transparency |
| UI snapshot & golden gate (`vst-ui-playbook.md`) | No snapshot runner or `golden_compare.py` integration | Add headless egui snapshot runner (`100%`, `150%`, Channel/Bus) + `golden_compare.py` check for 0 clipping/overlap |

---

## Concrete Implementation Sequence

1. **Step 1 — Tokens, Font & Style Tile (`src/editor/theme.rs`, `src/editor/widgets.rs`)**:
   - Embed compact OFL UI/mono fonts, define 5-step typography (`>= 10.5 px`), strict 4 px spacing constants, `>= 4.5:1` muted text, and 45° top-left lit console bevel primitives.
   - Upgrade `param_bar` (`32 px` hit height, focus outline, arrow-key step + `Home` reset), `pill_toggle` (`32 px` min height), and `vu_meter` (`0 VU = -18 dBFS` scale, `300 ms / 1 s` ballistics, `Clip` hold).
2. **Step 2 — Telemetry (`src/lib.rs`, `src/editor/mod.rs`)**:
   - Add lock-free `AtomicU32` mean-square/RMS taps for Channel pre-encoder VU and Bus post-decode VU (`dsp.rs` audio output untouched; `golden_render` unchanged).
   - Expose `Link` mismatch status (`!link && step_of(own) != SHARED.step()`) so Channel/Bus mismatch is visible at a glance.
3. **Step 3 — Hero-Driven Channel & Bus Layouts (`src/editor/mod.rs`)**:
   - **Header**: `CONSOLE SUM`, compact latency/clean/link-count status chip (`16 ch linked`), `[Channel | Bus]` segmented switch.
   - **Channel mode**: Hero `CHANNEL STRIP` (~60% width) featuring vertical `Fader` + side-by-side `-18 dBFS` VU meter; secondary left utility column for `Summing` + `Unit #seed` (`<`, `Random`, `0`).
   - **Bus mode**: Primary `BUS STAGE` with `[Zero | Light | Heavy]` starting points, `Drive`, `Channels` (`Auto ch`), `Output`, and combined `0 VU` + soft-clamp `Headroom / CLIP` dual meter; secondary `SIDECHAIN` (`Bleed`, `Load`).
4. **Step 4 — Verification Gate**:
   - Run `cargo test --release`, `cargo clippy --all-targets`, snapshot render checks at 100%/150% for Channel & Bus (`golden_compare.py`), `xtask` bundle build, and host/DAW visual verification.

---

## Lane Status

| Lane | Status | Notes |
|---|---|---|
| `web` (deep-research / web_search) | partial | Covered Waves NLS, bx_console, Slate VCC, Sonimus Satson/Britson, Airwindows, Console 1; supplemented by 3 targeted `web_search` queries on NLS Buss, bx_console TMT/V-Gain, Sonimus VU/Crosstalk |
| `community` (last30days) | timed out | Timed out after 90s+30s wait; closed cleanly |
| `platforms` (agent-reach) | partial | Returned 9 sourced Reddit/Gearspace/blog findings on 32+ track friction; YouTube transcripts hit HTTP 429 (`RATE_LIMITED`) |
| `search` (Bright Data) | partial | `bdata` queries hit redirect/proxy errors; synthesized from web sources (`UNREAD` official PDF manuals listed) |
| `codebase` (local audit) | ok | Full audit of `console-sum` UI and `design-quality-rubric.md` hard gates |
| `academic` | skipped | Excluded: commercial summing plugin UI layout/metering conventions are not covered by peer-reviewed literature |

## Not Covered

- `commAgent` (`last30days`) timed out before returning.
- YouTube video transcripts (`CoyF0mGy514`, `L3qzbWRdKas`, `l963m6g-qmo`) hit HTTP 429 rate limits, and official PDF manuals (`nls-non-linear-summer.pdf`, `bx_console_ssl_4000_e_manual.pdf`, `Sonimus-Satson-Manual-EN.pdf`) were not fetched in full; exact pixel dimensions of `bx_console AMEK 9099` vs `SSL 4000 E` meters remain unverified visually.
- No live `console_sum` Bus-mode screenshot or `golden_compare.py` baseline exists in the repo yet.
