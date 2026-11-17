# Skeuomorphic Analog Material & Hardware Faceplate Font Research (2026-11-17)

## Answer

To turn `console-sum` from flat 2D primitives into a tactile Slate Digital Revival-class 500-series rack unit in pure `egui 0.31.1`, combine four techniques verified across `Tube-comp`, `ii76`, `va-pirus`, and Rust/JUCE skeuomorphic guides: (1) a once-baked deterministic `ColorImage`/`TextureHandle` for irregular brushed anodized slate grain and vertical chassis lighting, (2) `egui::Mesh` triangle-fan anisotropic lathe gradients (`cos(2*(theta - phi))`) + Lambert-shaded rotating flutes + 3-layer directional contact shadows for 3D machined knobs, (3) a proud beveled meter housing with a top-warm radial incandescent bloom `Mesh` and recessed glass specular for the cream VU dial, and (4) SIL OFL **Barlow Condensed** (SemiBold/Bold) with a `(0.8, 1.0)` silkscreen shadow for DIN-style faceplate legends paired with **JetBrains Mono** for tabular numeric readouts.

## Details

### 1. Procedural Brushed & Anodized Metal Faceplate
- **Confirmed** (`platforms`, `codebase`): Uniform 2 px horizontal strokes read as digital stripes; authentic brushed aluminum uses deterministic xorshift per-row brightness variation, irregular horizontal streak lengths, and subtle patina speckling baked once into a cached bitmap/texture (`ii76/DesignSystem.h:255-345`, `Rusted Moog` / `Skia shaders`).
- **Confirmed** (`web`, `platforms`, `codebase`): In `egui 0.31.1`, bake a static `egui::ColorImage` once via `Context::load_texture(..., TextureOptions::LINEAR)` for zero per-frame CPU cost, paired with milled recessed panel wells (dark top edge + lower catchlight) and dual-hairline engraved section dividers (`DIV_DARK` + `DIV_LIGHT`).

### 2. Multi-Layer 3D Knobs & Single Light Vector
- **Confirmed** (`codebase`, `platforms`, `search`): All raised hardware shares one upper-left light vector (`L = (-0.42, -0.78)`, ~135°). Every knob layers: (a) a 3-step offset `ContactShadow` ellipse with quadratic alpha falloff, (b) a recessed dark collar seat on the panel, (c) a tapered fluted/knurled skirt where each tooth receives Lambertian light on its lit flank and shadow on the opposite flank (`KnurlRing`), (d) a turned aluminum top cap rendered with `egui::Mesh` triangle fans using anisotropic bowtie reflection `cos(2 * (theta - light_angle))` + concentric lathe grooves, and (e) a raised-cosine `SpecularRim` crescent arc (`TubeCompLookAndFeel.cpp:155-295`, `ii76/DesignSystem.h:53-58,165-235`, `egui_colorimage_gradients`).

### 3. Backlit Analog VU Meter & Tactile Switches
- **Confirmed** (`codebase`, `platforms`, `search`): Slate Revival's VU window gains depth from a 4-to-6-layer down-right cast shadow under a metallic beveled bezel, a sunken dark cavity, a radial incandescent cream-to-amber vignette (`Mesh` triangle fan centered near the upper lamp filament), a damped needle with a `(1.5, 2.0)` shadow, and a low-alpha feathered diagonal glass reflection (`VUMeterComponent.cpp:97-208`).
- **Confirmed** (`platforms`, `codebase`): Beveled switches use vertical `egui::Mesh` gradients (top-lit when proud, inverted top-dark when pressed) and 3D jewel LEDs (dark socket rim, radial halo, inner bright core, upper-left white specular highlight dot).

### 4. Hardware Faceplate Fonts (SIL OFL)
- **Confirmed** (`web`, `community`, `platforms`, `search`): **Barlow Condensed** (SIL OFL 1.1) closely matches DIN 1451 / industrial console silkscreen legibility at compact 500-series widths while **Roboto Condensed** / **Archivo Narrow** serve tight legends and **Michroma** / **Rajdhani** match Eurostile/Microgramma brand badges. Pairing condensed silkscreen labels (`Barlow Condensed SemiBold/Bold`) with a tabular monospace (`JetBrains Mono Medium`) for live numeric readouts (`0 dB`, `35 %`, `+0.0 VU`) and a `(0.8, 1.0)` drop shadow anchors text onto the metal surface (`ii76/DesignSystem.h:125-141,285`).

## For this codebase
| Need | Status | Where / what to add |
|---|---|---|
| Condensed DIN-like OFL silkscreen font | Missing (only Inter + JetBrains Mono) | Bundle `BarlowCondensed-{SemiBold,Bold}.ttf` + `OFL-Barlow.txt` in `assets/fonts/` and register `FontFamily::Name("silk")` in `theme.rs` |
| Baked brushed-anodized chassis texture | Missing (uniform lines in `draw_chassis`) | Bake deterministic `ColorImage` once in `widgets.rs` via `ctx.load_texture` |
| 3D conical/anisotropic fluted knobs | Missing (flat circles in `rotary_knob`) | Add 3-layer `ContactShadow`, Lambertian rotating flutes, `egui::Mesh` bowtie cap, cosine `SpecularRim` |
| Backlit radial VU glow & proud bezel | Flat cream fill in `analog_vu_meter` | Add cast shadow, metallic gradient bezel, radial incandescent `Mesh` vignette, feathered glass sheen |
| Beveled switches, milled wells, 3D jewel LEDs | Flat strokes/fills | Add vertical `Mesh` button gradients, recessed well bevels, specular jewel LEDs, `silkscreen_text` shadow pass |

## Lane status
| Lane | Status | Notes |
|---|---|---|
| web | partial | Covered Revival faceplate cues, `egui::Mesh` / `ColorImage` shading, and OFL DIN/Eurostile fonts |
| community | partial | Confirmed VMR/Revival 500-series structure, `nih_plug_egui` texture caching, and `Barlow Condensed` / `D-DIN` consensus |
| platforms | ok | Synthesized `ii76`, `Tube-comp`, `rusted-moog`, Skia/Compose anisotropic brushed metal formulas, and font pairings |
| search | partial | Confirmed Slate Revival 0 VU = -18 dBFS spec, `Barlow Condensed` DIN ranking, and `egui` Mesh/conic techniques (3 Bright Data proxy errors) |
| codebase | ok | Audited `console-sum`, `Tube-comp`, `va-pirus`, and `ii76` exact implementations |
| academic | skipped | Peer-reviewed literature does not cover VST skeuomorphic UI shaders or faceplate font choices |

## Not covered
- Direct pixel-level measurement of Slate Digital Revival's proprietary bitmap texture and exact commercial font file.
- Direct Gearspace/KVR thread retrieval on sub-10 px `egui` font hinting differences across Windows ClearType vs macOS CoreText.
