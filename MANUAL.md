# Console Sum — manual

An insert-and-forget summing console. Put the plugin on every track, put another instance on the
mix bus, set both to the same **Summing**, and click **Unit → RND** if you want every instance to
carry slightly different component tolerances.

The core is a channel encoder and a bus decoder that are an exact mathematical pair (the idea
Airwindows' PurestConsole uses, with a cubic pair instead of sin/asin). What this adds: **the
interaction grows with the number of tracks**, the bus has real headroom (a soft clamp instead of
a hard wall), the console reacts to how many channels it carries, and every instance is a slightly
different unit.

---

## Quick start

1. Insert **Console Sum** on every track or group. Leave **Mode** on `Channel`.
2. Insert another instance on the mix bus. Set **Mode** to `Bus`.
3. **Summing** is always shared between every instance in the session; the newest change wins.
4. **Channels** counts the live Channel instances for you (**Auto**). Turn Auto off, or use a
   sub-bus, and set it by hand to roughly how many tracks feed that bus.
5. Click **Unit → RND** once per track if you want every channel to sit slightly differently
   (**CAL** returns to the calibrated reference unit).

That is the whole workflow. Everything else has a default that does nothing.

---

## What the controls do

### Summing (0–100 %)
The amount. On a channel it bends the signal with `f(x) = x − a·x³`; on the bus the matching
`f⁻¹` undoes it. Around the pair sits a pre-emphasis: the channel encodes 6 dB less below
120 Hz and above 5 kHz, and the bus restores exactly that after decoding. One track through the
plugin on **Clean** comes back within 10⁻⁶ (−120 dB). Two tracks intermodulate; sixteen do more.
The emphasis keeps that interaction out of the places where it sounds bad. Measured with Summing
at 100 %: a loud 50 Hz track puts sidebands on a 1 kHz track at −44 dB instead of −32 dB. The
cubic runs at 2× on both ends, so intermod that lands above Nyquist is filtered out instead of
folding back into the audio band as inharmonic grit: two loud top-end tracks leave nothing folded
above −116 dB (−53 dB when the cubic ran at the base rate).

**It must be identical on the channel and bus instances.** A mismatch is a different decode
curve and it will sound wrong, so the instances in one host process always stay in step
(only the value is shared, no audio, so no latency). The slider on an idle instance catches up
when its window opens. Plugins loaded in a different process cannot see each other; there, match
the value by hand.

### Drive (0–100 %)
How hard the output transformer core is pushed, and how much the fan ports bleed between L and R.
The channel instance ignores it. The core saturates on flux, so the low end goes first. A class-A
stage behind the core adds the warmth: it shapes only the band below 1.5 kHz, and its bias gives
the even harmonics. Above 4 kHz a second stage, driven harder, adds air: the top end gets its own
even harmonics. A third stage shapes the presence band (1.6–4.2 kHz) at low drive, so voices and
cymbals gain even harmonics without a level change. The bus top shelf follows Drive
too: +1 dB above 10 kHz at the default 30 %, flat at 0 %, and linear in between.

| Drive | THD, 50 Hz @ −18 dBFS | 50 Hz @ −6 dBFS | 1 kHz @ −6 dBFS |
|---|---|---|---|
| 0 % | off | off | off |
| 30 % (default) | −57 dB | −38 dB | −59 dB |
| 70 % | −41 dB | −28 dB | −52 dB |
| 100 % | −29 dB | −18 dB | −42 dB |

The default is a design target: low enough at 0 VU to stay out of the way on its own, there when
you push it. At 50 Hz it sits between Waves NLS Mike (−56 dB) and Nevo (−70 dB) at their defaults.
At 1 kHz the distortion is even-led: the second harmonic sits 8 to 12 dB above the third from
−20 to −3 dBFS. By 70 % Drive the odd harmonics catch up, which is what a pushed iron core does.
For a nearly transparent bus like bx_console's (harmonics under −100 dBc), use Drive 0 %.

### Channels (1–48)
How many tracks you are summing. With **Auto** on, the bus uses the number of Channel instances
alive in the session (all buses together); with no Channel instance, or Auto off, the lamp panel is
used. Set it by hand on sub-buses. It sets three
things on the bus: the summing amplifier's bandwidth, the drive that many channels would put on the
core, and the noise floor those channels would contribute. It is a character control. Set it to
what your session actually looks like.

### Unit (`<`, `CAL`, `>`, `RND`)
Steps through or rerolls this instance's console unit tolerances (shown as **Random** in host
automation): ±0.2 dB around 8 kHz, ±0.15 dB around 60–100 Hz, ±0.1 dB of gain, the core's
asymmetry (which is what gives even harmonics), the flux integrator corner, the crosstalk delay,
and the noise colour. Click **RND** on each channel and they stop being carbon copies of each
other, or click **CAL** to reset to the calibrated unit.

### Model (Bus mode)
Which console the bus behaves like: **Neutral** (the original Console Sum), **Neve**, **SSL**, **API**,
**Harrison** or **Dangerous**. Pick one from the row of keys under the Bus meter. The cubic
pair is the same in every model, so the channels never need to know; only the bus changes.

| Model | THD, 1 kHz -2 dBFS, Drive 30 % | Pushed: 100 Hz -2 dBFS, Drive 100 % | What changes |
|---|---|---|---|
| Neutral | -51.5 dB | -17.8 dB, lean varies per unit | the original voicing |
| Neve | -63.9 dB | -34.2 dB, even | transformer core, low end first, gentle Drive response, a little noisier |
| SSL | -90.2 dB | -25.9 dB, odd | very clean until pushed, then breaks up hard; quiet, slightly band-limited |
| API | -74.2 dB | -25.2 dB, odd | core into a transformer, steeper bass corner, bass bleeds between L and R |
| Harrison | -78.6 dB | -33.7 dB, even | mild core, low crosstalk |
| Dangerous | -84.4 dB | -38.2 dB, even | almost no core, flat to 50 kHz, lowest crosstalk |

The 1 kHz figures match each console's published spec within 2 dB. The pushed lean holds on every unit
(seed). At normal level the cleanest models (SSL, API) can lean either way, because there the tiny
per-unit tolerances of the channels are as loud as the console itself. The even/odd lean is a design
choice: only the Dangerous Harmonics circuit has a published lean. Neve pushed is about 10 dB hotter
than the Rupert Neve 5059 Silk maximum, so Drive keeps its range. Sources: `docs/2026-11-18-console-model-targets.md`.

### Mode
`Channel` for track inserts, `Bus` for the mix bus. One plugin, two signal paths.

### Fader (−60 … +12 dB, Channel mode)
Level *before* the encoder. The plugin sits before the DAW fader, so a moved DAW fader changes
what the bus decodes. Leave the DAW fader at unity and mix with this one.

### Output (−12 … +12 dB, Bus mode)
Makeup after the decoder. Use it to level-match when you A/B; the plugin does not match level for
you.

### Clean
Switches off everything except the cubic pair: tolerance EQ, crosstalk, transformer, bandwidth,
the bus top-end shelf and noise. A channel and a bus instance both on Clean
null to the last bit for one track, so you can check the claim yourself. It also silences the
noise floor for stem bounces. While Clean is on, the panel fades every control it bypasses.

### Bleed / Load (Advanced, need a sidechain)
Route another bus into the plugin's sidechain input and these two use it instead of guessing.
A second sidechain input only adds to Load (two buses pull on the same supply).

- **Bleed** crossfades the crosstalk source from this bus's own opposite channel (0 %) to the
  sidechain (100 %). At 0 % the channel and bus bleed into each other; at 100 % the routed bus does.
- **Load** models the power supply sagging under the rest of the mix: as the sidechain gets loud,
  the core is driven harder, the bandwidth closes down and the noise floor rises. The level is
  compensated, so it does not duck — it roughens.

With nothing routed, both are completely inert and the buffers the host hands us are silent.

---

## Max for Live

`max/ConsoleSum.amxd` is a Max for Live audio effect that hosts `console_sum.vst3` inside `vst~`, so
it sounds exactly like the VST3 and links with VST3 instances in the same Live set. Its controls are
Mode, Model, Summing, Drive, Fader, Output, Channels, Unit and Clean; **EDIT** opens the full plugin
window. Bleed and Load are not on the device (they need a sidechain).

Install: copy `console_sum.vst3` to `~/Library/Audio/Plug-Ins/VST3/` and `ConsoleSum.amxd` to
`User Library/Presets/Audio Effects/Max Audio Effect/`. Rebuild the device with
`python3 tools/make_amxd.py`. After replacing the VST3, restart Live: a running Live keeps the old
plugin binary loaded.

## Gain staging

- The inserts are **pre-fader**. Keep DAW faders at unity and use the plugin's **Fader**.
- Reference level is **−18 dBFS = 0 VU**. The transformer and the noise floor are calibrated to it,
  so tracks that peak around −18 to −10 dBFS behave like a real desk.
- At high Summing the bus input leaves the exact decode above about −3.7 dBFS peak at 100 % (more
  headroom at lower settings). Past that point it limits softly instead of splattering. A hot
  32-track sum can reach it; pull the channel levels down, not the bus.
- Both modes show a VU meter calibrated to 0 VU = −18 dBFS. On a Bus instance the **Clip** LED
  lights when the input reaches that clamp, and **Model**, **Drive**, **Zero / Light / Heavy**,
  **Auto CH**, **Channels**, **Output**, **Bleed** and **Load** are shown; Channel mode shows
  **Fader** instead of **Output**.
- The Zero / Light / Heavy buttons set Drive (0 / 35 / 55 %) and, for Light and Heavy only,
  Channels (32 / 24). Zero leaves Channels alone. Summing never changes behind your back.
- The VU needle moves like a real movement: about 300 ms to reach a step, with a small overshoot.

---

## What it is not

- Not a circuit-level SPICE or schematic recreation of a specific hardware desk. The six console
  models are calibrated from published specifications rather than measured hardware units.
- Not a latency-adding oversampler. The cubic pair runs at 2× on both ends through zero-latency
  polyphase halfband IIR filters, and the bus solves the channel's filtered curve exactly, so one
  track still cancels. The transformer core runs at 4× (2× at 88.2 and 96 kHz, 1× from 176.4 kHz),
  so it sees the same rate in every session, and only what the core changes goes through the
  filters: the dry signal keeps its phase. One limit is left: past the knee the bus soft-clips at
  the session rate, so overs alias (about −60 dB for a 3.1 kHz tone at +5 dBFS, Summing 100 %).
- Not a compressor. **Load** moves distortion and bandwidth, not level.

---

## Measured

| Property | Value |
|---|---|
| Curve pair null (encode → decode), full-scale noise | −141 dBFS peak |
| One track through the plugin, Clean | < 10⁻⁶ (−120 dB) |
| THD at defaults, 50 Hz / 1 kHz @ −18 dBFS | −57 / −76 dB |
| H2 over H3 at 1 kHz, Drive 30 %, −20 to −3 dBFS | 8 to 12 dB |
| H2 at 5 kHz @ −18 dBFS, Drive 30 % (H3 −95 dB) | −64 dB |
| Frequency response at defaults, 32 Hz / 20 kHz | −0.18 / +0.79 dB |
| IMD (SMPTE 60 Hz + 7 kHz) at defaults | −43 dB |
| Bass sidebands on a 7 kHz tone (60 Hz at −6 dBFS) | −57 dB |
| Alias spur, 15 kHz @ −6 dBFS | −118 dBc |
| Everything folded back, 15 kHz @ −6 dBFS, Drive 30 % / 100 %, 44.1 kHz | −111 / −92 dB |
| Everything folded back, two tracks at 13.16 + 15.79 kHz, −6 dBFS, Summing 100 %, 44.1 kHz | −116 dB (Drive 100 %: −87 dB) |
| Crosstalk, Drive 0 → 1 | −74 dB → −60 dB |
| Noise floor, 16 channels | −108.5 dBFS RMS (about −120 for one, −105 for 32) |
| Output identical at any host block size (1 / 64 / 4096) | yes |
| 1 kHz gain across 44.1 / 48 / 96 kHz (Drive 70 %), and H3 within 1.5 dB | within 0.1 dB |
| Latency | 0 samples |
| Phase against the input, 1 to 16 kHz, Drive 30 % | within 4 degrees |
| CPU, 32-channel bus instance | ~4.5 % of one core |
| CPU, 1 channel instance | ~0.15 % of one core |
| CPU, 100-track session (100 channels + 1 bus) | ~19 % of one core |

How these were measured, and how bx_console compares on the same host, is in
`docs/validation/2026-11-11-bx-reference/`.

---

## Support

If something sounds wrong, the first thing to check is that **Summing matches** between the channel
and bus instances, and that **Channels** is somewhere near reality. A bus set to 48 channels with
three tracks on it will sound like a very noisy console, because that is what it is modelling.
