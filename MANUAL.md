# Console Sum — manual

An insert-and-forget summing console. Put the plugin on every track, put another instance on the
mix bus, set both to the same **Summing**, and turn **Random** until the mix settles.

There is one idea here that no other console plugin has: **the amount of interaction grows with the
number of tracks**, because the encoder and the decoder are an exact mathematical pair and only the
sum of many channels breaks the symmetry.

---

## Quick start

1. Insert **Console Sum** on every track or group. Leave **Mode** on `Channel`.
2. Insert another instance on the mix bus. Set **Mode** to `Bus`.
3. Set **Summing** to the same value on all of them. This matters — see below.
4. Set **Channels** to roughly how many tracks feed that bus.
5. Push **Random** once per track if you want every channel to sit slightly differently.

That is the whole workflow. Everything else has a default that does nothing.

---

## What the controls do

### Summing (0–100 %)
The amount. On a channel it bends the signal with `f(x) = x − a·x³`; on the bus the matching
`f⁻¹` undoes it. The curve pair cancels to the last bit (−178 dBFS in the bench test). The full plugin adds a
tiny tolerance EQ, a bandwidth rolloff and a noise floor on top, so one track is *nearly*
transparent, not bit-exact. Two tracks produce intermodulation; thirty-two
produce a lot more.

**Set it identically on the channel and bus instances.** A mismatch is not a subtle colour change;
it is a different decode curve and it will sound wrong. There is no way for the plugin to check
this for you — the instances do not talk to each other.

### Drive (0–100 %)
How hard the output transformer core is pushed, and how much the fan ports bleed between L and R.
This is the only control that behaves differently between modes: the channel instance ignores it.

### Channels (1–48)
How many tracks you are summing. This is not a counter — nothing reads the session. It sets three
things on the bus: the summing amplifier's bandwidth, the drive that many channels would put on the
core, and the noise floor those channels would contribute. It is a character control. Set it to
what your session actually looks like.

### Random
Rerolls this instance's console unit: a small tolerance EQ, the core's standing bias (which is what
gives even harmonics), the flux integrator corner, the crosstalk delay, the noise colour. Press it
on each channel and they stop being carbon copies of each other.

### Mode
`Channel` for track inserts, `Bus` for the mix bus. One plugin, two signal paths.

### Output (−12 … +12 dB)
Makeup. Use it to level-match when you A/B; the plugin does not match level for you.

### Bleed / Load (Advanced, need a sidechain)
Route another bus into the plugin's sidechain input and these two use it instead of guessing.

- **Bleed** crossfades the crosstalk source from this bus's own opposite channel (0 %) to the
  sidechain (100 %). At 0 % the channel and bus bleed into each other; at 100 % the routed bus does.
- **Load** models the power supply sagging under the rest of the mix: as the sidechain gets loud,
  the core is driven harder, the bandwidth closes down and the noise floor rises. The level is
  compensated, so it does not duck — it roughens.

With nothing routed, both are completely inert and the buffers the host hands us are silent.

---

## Gain staging

- The inserts are **pre-fader**. Keep track faders at unity, or the bus decodes the wrong curve.
- At high Summing the bus input clamps softly above about −3.7 dBFS peak at 100 % (more headroom
  at lower settings). A hot 32-track sum can reach it; pull the channel levels down, not the bus.
- On a Bus instance the **Clip** LED lights when the input reaches that clamp. Drive, Channels,
  Bleed, Load and the 4K / 80 buttons only show in Bus mode; Channel mode needs none of them.
- The 4K / 80 buttons set Drive and Channels only. Summing never changes behind your back.

---

## What it is not

- Not a tape/console "colour" plugin. There is no EQ curve to pick and no drive preset that makes
  it sound like a specific desk.
- Not an oversampled design. The cubic is memoryless, so a near-Nyquist full-scale tone generates a
  folded-back third harmonic: measured at about −35 dB for a 15 kHz tone at −1 dBFS, and −46 dB at
  −6 dBFS. Oversampling would remove that but it would also destroy the exact single-channel null,
  which is the entire point of the design. The null wins.
- Not a compressor. **Load** moves distortion and bandwidth, not level.

---

## Measured

| Property | Value |
|---|---|
| Single channel null (encode → decode) | −178 dBFS |
| Third harmonic foldback, 15 kHz @ −1 dBFS | −35 dB |
| Third harmonic foldback, 15 kHz @ −6 dBFS | −46 dB |
| Crosstalk, Drive 0 → 1 | −74 dB → −60 dB |
| Noise floor, 1 → 32 channels | −108 → −93 dBFS |
| Latency | 0 samples |
| CPU, 32-channel bus instance | ~0.6 % of one core |

---

## Support

If something sounds wrong, the first thing to check is that **Summing matches** between the channel
and bus instances, and that **Channels** is somewhere near reality. A bus set to 48 channels with
three tracks on it will sound like a very noisy console, because that is what it is modelling.
