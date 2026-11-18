# Analog console hardware UI references (2026-11-18)

Run: research-all (web, search, community lanes; codebase audited inline; academic skipped).
Scope: what from real console faceplates transfers to a 384x588 egui plugin window.

## Answer

Real console panels read well because of four habits: terse white-on-dark uppercase legends, one legend family
in few sizes, knob caps coded by function, and lamps that mean one thing. Plugin users complain about the
opposite: tiny text, low contrast, too many sizes/colours, dark inactive items, tiny white knob dots.
Applied here: bigger single-family type, function-coded cap tops, terse engraved-style legends.

## Details

- **Cap colour by function (confirmed, 3 sources).** Neve 1081-era caps: grey/red/blue Marconi, with a forum claim of
  red = gain, blue = frequency, grey = Q (single source; ~70% of Neve consoles were custom). Neve 8078 "new
  appearance": lighter "Extra Dark Sea Grey" panel, black knobs with blue tops. SSL The Bus+: blue caps for the
  compressor, black for dynamics. RND 5059: red / dark blue / silver caps.
  https://vintageking.com/pages/neve-1081-mic-pre-eq , https://gearspace.com/threads/neve-1081-modules.726580/ ,
  https://www.soundonsound.com/reviews/ssl-the-bus-plus , https://tapeop.com/reviews/gear/92/5059-satellite-summing-mixer
- **Legends are white on dark (single-source).** Neve lettering was engraved through black-over-white laminate.
  Typeface unresolved (forum guesses: Univers 57, Urbano Ultra, Letraset-era). SSL/API/Harrison/Trident: no
  source found. https://groupdiy.com/threads/worn-lettering-on-buttons-switches-faceplates-820.27941/ ,
  https://groupdiy.com/threads/neve-typography.74464/
- **VU face.** Black scale turning red from 0 VU, range about -20..+3, 300 ms ballistics, second 0-100% scale on
  some faces. The existing meter already matches. https://www.soundonsound.com/sound-advice/vu-meters-virtually-useless-or-very-useful ,
  https://en.wikipedia.org/wiki/VU_meter
- **LED conventions.** API 2500: blue power LED, red threshold LED; yellow/green meter-source LEDs; RND 5059 has
  signal + clip LEDs only. https://www.soundonsound.com/reviews/api-2500 , https://apiaudio.com/docs/manuals/2500-50th_user_2019-07-18.pdf
- **Readability evidence.** Apple HIG: 13 pt default, 10 pt minimum, 4.5:1 contrast to 17 pt.
  KVR open letter: non-scalable fonts, too many sizes/colours, dark low-contrast designs, inactive items too dark.
  "A tiny white dot on a gradient knob is the most frustrating UI". Value readouts: always-visible preferred,
  hover-only draws misclick complaints. Users want corner-drag resize, not fixed zoom steps.
  https://developer.apple.com/design/human-interface-guidelines/typography.md ,
  https://www.kvraudio.com/forum/viewtopic.php?p=8700079 , https://www.kvraudio.com/forum/viewtopic.php?p=9035544 ,
  https://www.kvraudio.com/forum/viewtopic.php?p=9112774 ,
  https://www.production-expert.com/production-expert-1/plugin-designs-why-we-love-some-and-hate-others
- **Fonts (all OFL).** Barlow / Barlow Semi Condensed (DIN-like, static TTFs, 18 files each) is the safest
  console-legend pick; IBM Plex Sans Condensed (static) is the alternate. Roboto Condensed, Archivo, Overpass, Inter ship
  variable-only on google/fonts. https://github.com/google/fonts/tree/main/ofl/barlowsemicondensed ,
  https://learnui.design/blog/din-similar-fonts.html

## For this codebase

| Need | Status before | Done |
|---|---|---|
| Value text >= 12 px | hero value 10 px, utility 9.5 px, VU ticks 10 px | tokens 12 / 13 / 16; hero value 15, utility 12 |
| One legend family | Inter body mixed with Barlow | Body and Small text styles now Barlow Condensed |
| Terse engraved legends | prose + mono path line in Gain Staging card | two uppercase lines, path line removed |
| Function-coded caps | all caps black | red level (Fader, Output), blue amount (Summing, Drive), steel aux (Bleed, Load) |
| Resizable window | fixed | corner drag in plugin hosts. Tested: the standalone window ignores the resize request. |

## Not covered

No hex/Pantone/RAL for any panel, no SSL 4000G/API/Harrison/Trident legend typeface, no 88RS/Shelford/Harrison cap
colours, no sourced plugin minimum font size. Gearspace, Reddit, VI-Control and the manufacturer PDFs were blocked or
unreadable. The red = gain / blue = frequency mapping is a single forum claim.
