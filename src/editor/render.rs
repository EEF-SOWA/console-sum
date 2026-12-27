//! Draws the panel without a window: a layout check for every mode, and the README screenshots.

use std::collections::HashMap;
use std::fmt::Write as _;

use nih_plug::prelude::{
    BoolParam, EnumParam, GuiContext, IntParam, IntRange, ParamPtr, ParamSetter, PluginApi, PluginState,
};
use nih_plug_egui::egui::{
    self,
    epaint::Primitive,
    pos2, vec2, ClippedPrimitive, Color32, ImageData, Pos2, Rect, Shape, TextureId, TexturesDelta,
};

use super::{draw_panel, theme, widgets, ConsoleSumParams, EditorState, Mode};
use crate::Model;

struct NoHost;

impl GuiContext for NoHost {
    fn plugin_api(&self) -> PluginApi {
        PluginApi::Standalone
    }
    fn request_resize(&self) -> bool {
        false
    }
    unsafe fn raw_begin_set_parameter(&self, _: ParamPtr) {}
    unsafe fn raw_set_parameter_normalized(&self, _: ParamPtr, _: f32) {}
    unsafe fn raw_end_set_parameter(&self, _: ParamPtr) {}
    fn get_state(&self) -> PluginState {
        unimplemented!()
    }
    fn set_state(&self, _: PluginState) {}
}

/// One panel state: the mode, console model and Clean switch, plus the meter levels.
#[derive(Clone, Copy)]
struct View {
    mode: Mode,
    model: Model,
    clean: bool,
    rms: f32,
    peak: f32,
    clip: bool,
}

struct Shot {
    /// Pixels of content that do not fit the panel body.
    overflow: f32,
    ctx: egui::Context,
    shapes: Vec<egui::epaint::ClippedShape>,
    textures: TexturesDelta,
}

const SIZE: (f32, f32) = (384.0, 624.0);

fn shoot(v: View, ppp: f32, grain: bool) -> Shot {
    let params = ConsoleSumParams {
        mode: EnumParam::new("Mode", v.mode),
        model: EnumParam::new("Model", v.model),
        clean: BoolParam::new("Clean", v.clean),
        // The widest unit number a saved session can hold.
        seed: IntParam::new("Random", if v.clip { 65535 } else { 0 }, IntRange::Linear { min: 0, max: 65535 }),
        ..Default::default()
    };
    let mut state = EditorState {
        peak_hold: v.peak,
        ch_vu: v.rms,
        bus_vu: v.rms,
        needle: (widgets::vu_needle_norm(v.rms), 0.0),
        ..Default::default()
    };
    let ctx = egui::Context::default();
    theme::apply(&ctx);
    if !grain {
        // Baking the faceplate dominates a debug frame, and the layout check never looks at it.
        let flat = egui::ColorImage::new([1, 1], theme::PANEL_BG);
        state.chassis_tex = Some(ctx.load_texture("flat", flat, Default::default()));
    }
    let mut overflow = 0.0;
    let mut textures = TexturesDelta::default();
    let mut shapes = Vec::new();
    // A few late frames let the fades and glides settle.
    for frame in 0..4 {
        let mut input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(SIZE.0, SIZE.1))),
            time: Some(frame as f64 * 2.0),
            ..Default::default()
        };
        input.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(ppp);
        let out = ctx.run(input, |ctx| {
            egui::CentralPanel::default().frame(egui::Frame::new().fill(theme::BG)).show(ctx, |ui| {
                overflow = draw_panel(ui, &ParamSetter::new(&NoHost), &params, &mut state, v.clip);
            });
        });
        textures.append(out.textures_delta);
        shapes = out.shapes;
    }
    Shot { overflow, ctx, shapes, textures }
}

struct Tex {
    w: usize,
    h: usize,
    px: Vec<Color32>,
}

impl Tex {
    fn sample(&self, u: f32, v: f32) -> [f32; 4] {
        let (x, y) = (u * self.w as f32 - 0.5, v * self.h as f32 - 0.5);
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let at = |x: f32, y: f32| {
            let cx = x.clamp(0.0, self.w as f32 - 1.0) as usize;
            let cy = y.clamp(0.0, self.h as f32 - 1.0) as usize;
            self.px[cy * self.w + cx].to_array().map(f32::from)
        };
        // Flat fills sample one white texel.
        if fx == 0.0 && fy == 0.0 {
            return at(x0, y0);
        }
        let (a, b, c, d) = (at(x0, y0), at(x0 + 1.0, y0), at(x0, y0 + 1.0), at(x0 + 1.0, y0 + 1.0));
        std::array::from_fn(|i| (a[i] * (1.0 - fx) + b[i] * fx) * (1.0 - fy) + (c[i] * (1.0 - fx) + d[i] * fx) * fy)
    }
}

fn load_textures(delta: &TexturesDelta) -> HashMap<TextureId, Tex> {
    let mut all: HashMap<TextureId, Tex> = HashMap::new();
    for (id, d) in &delta.set {
        let (size, px) = match &d.image {
            ImageData::Color(i) => (i.size, i.pixels.clone()),
            ImageData::Font(i) => (i.size, i.srgba_pixels(None).collect()),
        };
        match d.pos {
            None => {
                all.insert(*id, Tex { w: size[0], h: size[1], px });
            }
            Some([x, y]) => {
                let t = all.get_mut(id).expect("patch for a known texture");
                for row in 0..size[1] {
                    let to = (y + row) * t.w + x;
                    t.px[to..to + size[0]].copy_from_slice(&px[row * size[0]..(row + 1) * size[0]]);
                }
            }
        }
    }
    all
}

/// Twice the signed area of a, b, p.
fn edge(a: Pos2, b: Pos2, p: Pos2) -> f32 {
    (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x)
}

/// Fills egui's triangles in software with its GL blend mode: premultiplied, gamma space.
fn rasterize(prims: &[ClippedPrimitive], tex: &HashMap<TextureId, Tex>, w: usize, h: usize, ppp: f32) -> Vec<[f32; 3]> {
    let mut fb = vec![[0.0f32; 3]; w * h];
    for prim in prims {
        let Primitive::Mesh(mesh) = &prim.primitive else { continue };
        let t = &tex[&mesh.texture_id];
        let clip = prim.clip_rect * ppp;
        for tri in mesh.indices.as_chunks::<3>().0 {
            let mut v = [0, 1, 2].map(|i| mesh.vertices[tri[i] as usize]);
            if edge(v[0].pos, v[1].pos, v[2].pos) < 0.0 {
                v.swap(1, 2);
            }
            let p = v.map(|v| (v.pos.to_vec2() * ppp).to_pos2());
            let area = edge(p[0], p[1], p[2]);
            let bounds = Rect::from_points(&p).intersect(clip);
            if area <= 0.0 || !bounds.is_positive() {
                continue;
            }
            let sides = [(p[1], p[2]), (p[2], p[0]), (p[0], p[1])];
            // A pixel exactly on a shared edge belongs to one triangle only, or the seam blends twice.
            let owns = sides.map(|(a, b)| b.y < a.y || (b.y == a.y && b.x > a.x));
            // u, v and the colour at each corner, scaled so the weights below need no division.
            let corner = v.map(|v| {
                let c = v.color.to_array().map(|c| c as f32 / area);
                [v.uv.x / area, v.uv.y / area, c[0], c[1], c[2], c[3]]
            });
            // Pixel centres inside the bounds.
            let from = |lo: f32| (lo - 0.5).ceil().max(0.0) as usize;
            let to = |hi: f32, max: usize| ((hi - 0.5).floor() + 1.0).clamp(0.0, max as f32) as usize;
            for y in from(bounds.top())..to(bounds.bottom(), h) {
                for x in from(bounds.left())..to(bounds.right(), w) {
                    let c = pos2(x as f32 + 0.5, y as f32 + 0.5);
                    let mut mix = [0.0f32; 6];
                    let mut inside = true;
                    for i in 0..3 {
                        let e = edge(sides[i].0, sides[i].1, c);
                        if e < 0.0 || (e == 0.0 && !owns[i]) {
                            inside = false;
                            break;
                        }
                        for k in 0..6 {
                            mix[k] += corner[i][k] * e;
                        }
                    }
                    if !inside {
                        continue;
                    }
                    let s = t.sample(mix[0], mix[1]);
                    let a = s[3] * mix[5] / (255.0 * 255.0);
                    let px = &mut fb[y * w + x];
                    for k in 0..3 {
                        px[k] = (s[k] * mix[k + 2] / 255.0 + px[k] * (1.0 - a)).min(255.0);
                    }
                }
            }
        }
    }
    fb
}

fn views() -> Vec<View> {
    let mut all = Vec::new();
    for mode in [Mode::Channel, Mode::Bus] {
        for model in [Model::Neutral, Model::Neve, Model::Ssl, Model::Api, Model::Harrison, Model::Dangerous] {
            for clean in [false, true] {
                for (rms, peak, clip) in [(0.0, 0.0, false), (0.03, 0.24, false), (1.0, 1.2, true)] {
                    all.push(View { mode, model, clean, rms, peak, clip });
                }
            }
        }
    }
    all
}

struct Ink {
    text: String,
    rect: Rect,
    clip: Rect,
    size: f32,
}

fn collect_text(shape: &Shape, clip: Rect, out: &mut Vec<Ink>) {
    match shape {
        Shape::Vec(v) => v.iter().for_each(|s| collect_text(s, clip, out)),
        Shape::Text(t) if !t.galley.text().trim().is_empty() => out.push(Ink {
            text: t.galley.text().to_owned(),
            // Glyph ink, not the line box: line boxes include empty ascender space.
            rect: t.galley.mesh_bounds.translate(t.pos.to_vec2()),
            clip,
            size: t.galley.job.sections[0].format.font_id.size,
        }),
        _ => {}
    }
}

/// The hard gates of the design rubric: everything fits without scrolling, no clipped text, no overlapping text, nothing under 10.5 px.
#[test]
fn panel_fits_and_text_never_clips_or_overlaps() {
    let mut bad = String::new();
    for v in views() {
        let mut inks = Vec::new();
        let shot = shoot(v, 1.0, false);
        for s in &shot.shapes {
            collect_text(&s.shape, s.clip_rect, &mut inks);
        }
        assert!(inks.len() > 20, "the panel drew almost nothing");
        let at = format!("bus {} {:?} clean {} clip {}", v.mode == Mode::Bus, v.model, v.clean, v.clip);
        if shot.overflow > 0.0 {
            writeln!(bad, "{at}: {} px do not fit", shot.overflow).unwrap();
        }
        for (i, a) in inks.iter().enumerate() {
            if !a.clip.expand(0.5).contains_rect(a.rect) {
                writeln!(bad, "{at}: {:?} {:?} clipped by {:?}", a.text, a.rect, a.clip).unwrap();
            }
            if a.size < 10.5 {
                writeln!(bad, "{at}: {:?} is {} px", a.text, a.size).unwrap();
            }
            for b in &inks[i + 1..] {
                let hit = a.rect.intersect(b.rect);
                // The same legend twice is its engraved shadow.
                if a.text != b.text && hit.width() > 1.0 && hit.height() > 1.0 {
                    writeln!(bad, "{at}: {:?} {:?} over {:?} {:?}", a.text, a.rect, b.text, b.rect).unwrap();
                }
            }
        }
    }
    assert!(bad.is_empty(), "\n{bad}");
}

/// Writes raw RGB frames for `tools/render_ui.py`, which turns them into PNGs.
#[test]
#[ignore = "writes files; run it through tools/render_ui.py"]
fn render_screenshots() {
    let dir = std::path::PathBuf::from(std::env::var_os("UI_RENDER_DIR").expect("UI_RENDER_DIR"));
    let ppp = 2.0;
    // The link count is process-wide, so the shots show a session of 16 channels.
    (0..16).for_each(|_| super::link::SHARED.channel_added());
    let channel = View { mode: Mode::Channel, model: Model::Neutral, clean: false, rms: 0.1, peak: 0.0, clip: false };
    let bus = View { mode: Mode::Bus, model: Model::Neve, peak: 0.42, ..channel };
    let shots = [
        ("sumzero-channel-ui", channel),
        ("sumzero-bus-ui", bus),
        ("sumzero-channel-ui-clean", View { clean: true, ..channel }),
        ("sumzero-bus-ui-clean", View { clean: true, ..bus }),
        ("sumzero-bus-ui-clip", View { clip: true, rms: 0.3, ..bus }),
    ];
    std::thread::scope(|threads| {
        for (name, view) in shots {
            let path = dir.join(name).with_extension("ppm");
            threads.spawn(move || {
                let shot = shoot(view, ppp, true);
                let prims = shot.ctx.tessellate(shot.shapes, ppp);
                let (w, h) = ((SIZE.0 * ppp) as usize, (SIZE.1 * ppp) as usize);
                let fb = rasterize(&prims, &load_textures(&shot.textures), w, h, ppp);
                let mut ppm = format!("P6\n{w} {h}\n255\n").into_bytes();
                ppm.extend(fb.iter().flatten().map(|c| c.round() as u8));
                std::fs::write(path, ppm).unwrap();
            });
        }
    });
    (0..16).for_each(|_| super::link::SHARED.channel_removed());
}
