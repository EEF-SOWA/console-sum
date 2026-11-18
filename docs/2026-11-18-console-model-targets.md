# Console model targets (2026-11-18)

Run: research-all (web: Neve/SSL, search: API/Harrison/Dangerous, community+academic). All lanes `partial`.
Level map used here: 0 VU = +4 dBu = -18 dBFS, so +20 dBu = -2 dBFS and +22 dBu = 0 dBFS.

## Answer

Published numbers exist for the modern descendants, not for the vintage desks. No source gives the harmonic order
(2nd vs 3rd) of any console, and no independent THD-vs-level curve of a real mix bus was found. So each model below
is anchored on the nearest published spec, and the parts that are not sourced are marked as a design choice.

## Sourced numbers

| Model | Source unit | THD(+N) | Noise | Response | Crosstalk | Transformers |
|---|---|---|---|---|---|---|
| Neve | 1073 line path (AMS Neve) | <= 0.07 % (-63 dB) at +20 dBu, 50 Hz-10 kHz | <= -83 dBu | +/-0.5 dB 20 Hz-20 kHz, -3 dB at 40 kHz | not found | in and out |
| Neve (push) | RND 5059 Silk at +20 dBu, 100 Hz | 0.35 % red / 0.65 % blue at max (-49 / -44 dB); 0.003 % with Silk off | -101 dBV bus | +/-0.1 dB to 20 kHz | -117 dBu at 10 kHz (5057, SOS measured) | output |
| SSL | SiX (SuperAnalogue) | < 0.0015 % (-96 dB) at +20 dBu, 1 kHz | < -85 dBu all channels routed, < -90 dBu one channel | +0.1/-0.3 dB 20 Hz-20 kHz | not found | none |
| SSL | X-Rack mix bus | < 0.005 % 20 Hz-10 kHz at +24 dBu | EIN < -88 dBu | +/-0.1 dB, -3 dB at 150 kHz | not found | none |
| API | ASM164 | < 0.02 % (-74 dB) at +4 dBu, 1 kHz | SNR -112 dBr | +/-0.5 dB 20 Hz-40 kHz | 2520 combining amp: -100 dB max (1972 sheet) | 2520 + output transformer |
| API | The Box | - | SNR -118 dB from +28 dBu | +/-0.5 dB 20 Hz-50 kHz | not found | output |
| Harrison | 32Classic (retailer snippet, unverified) | < 0.01 % (-80 dB) | EIN < -129 dBu | +/-0.25 dB 20 Hz-20 kHz | not found | switchable Jensen on the mix bus |
| Dangerous | 2-Bus+ | < 0.0048 % (-86 dB) at +4 dBu, < 0.0026 % at +22 dBu | < -86 dBu unity | within 0.1 dB 10 Hz-50 kHz | > 108 dB at 1 kHz | none (Cinemag pair only with X-Former) |
| Dangerous (push) | 2-Bus+ Harmonics | about 1 % at 12 o'clock, mostly even | - | - | - | - |

API 2520 combining-amp noise grows with inputs: EIN -105 dBm for 10 inputs, -95 dBm for 32 (1972 API sheet).
SSL SiX shows the same: 5 dB more noise with all channels routed. This supports the existing Channels-to-noise link.

Relative behaviour, from Hugh Robjohns' Audio Precision test of Slate VCC (a plugin, not hardware; SOS Oct 2011):
SSL saturates first and is the quietest and band-limited at both ends; Neve stays linear longest, is the noisiest,
has no bass roll-off and a rising top; API has a flat top, a steeper bass roll-off and heavy LF crosstalk.

Transformer nonlinearity sits at low frequency only (Paiva et al., EURASIP JASP 2011: below about 100 Hz / 30 Hz
for the two measured parts). That matches the flux-driven Jiles-Atherton core already in `src/hysteresis.rs`.

## Model targets

Drive 30 % is the "as specified" point; Drive 100 % is the pushed point.

| Model | THD at defaults, 1 kHz -2 dBFS | Low end | Noise, all channels | Top end | Crosstalk | Design choices (not sourced) |
|---|---|---|---|---|---|---|
| Neutral | current behaviour, unchanged | current | current | current | current | - |
| Neve | about -63 dB; up to about -44 dB at 100 Hz pushed | strongest core, LF first | about -105 dBFS | -0.5 dB at 20 kHz | medium | even-led harmonics |
| SSL | about -90 dB | no core | about -107 dBFS | flat, slightly band-limited | lowest | odd-led, saturates early when pushed |
| API | about -74 dB | core on, lighter than Neve; steeper bass roll-off | about -112 dBFS | flat | LF-heavy | odd-led "punch" |
| Harrison | about -80 dB | light core (Jensen) | about -108 dBFS | flat | low | even-led, mild |
| Dangerous | about -86 dB; about -40 dB pushed, mostly even | no core | about -108 dBFS | flat to 50 kHz | lowest | - |

## Sources

- https://www.manualslib.com/manual/1197029/Neve-1073.html?page=9 (snippet)
- https://rupertneve.com/s/775-000155059-Manual_RevC2.pdf , https://www.soundonsound.com/reviews/rupert-neve-designs-5057-orbit
- https://vintageking.com/cdn/shop/files/solid-state-logic-six-manual.pdf , https://personalcare.manualsonline.com/manuals/mfg/ssl/xr622.html?p=7
- https://apiaudio.com/product/asm164/ , https://apiaudio.com/docs/files/TheBOX-8_specs_19-1-15.pdf ,
  https://www.steampoweredradio.com/pdf/api/manuals/api%202520%20op%20amp.pdf , https://www.soundonsound.com/reviews/api-box
- https://www.soundonsound.com/reviews/harrison-32classic , fullcompass listing (403, snippet only)
- https://dangerousmusic.com/product/2-bus-plus , https://www.soundonsound.com/node/4913378 ,
  https://www.manualsdir.com/manuals/672834/dangerous-music-2-bus.html?page=11
- https://www.soundonsound.com/reviews/slate-vcc , https://link.springer.com/content/pdf/10.1155%2F2011%2F347645.pdf

## Not covered

Vintage Neve 8078/8068 and SSL 4000 E/G / 9000J bus specs, any 2nd/3rd harmonic split, crosstalk for SSL, API consoles
and Harrison, original Harrison 32C specs, Brainworx TMT tolerance percentages. Unread: SSL Sigma and 9000 manuals,
API 1608-II manual, Harrison 32Classic guide v2.0 section 8, GroupDIY BA283 threads, Woods transformer thesis.
