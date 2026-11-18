use std::f32::consts::TAU;

use nih_plug::prelude::{BoolParam, EnumParam, IntParam, Param, ParamSetter};
use nih_plug_egui::egui::{
    self, emath, pos2, vec2, Align, Align2, Color32, FontId, Key, Mesh, Painter, Pos2, Rect,
    Response, Sense, Shape, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui,
};

use super::super::Mode;
use super::theme;

// One light from the upper left, shared by every part so the faceplate reads as one lit object.
const LIGHT_X: f32 = -0.42;
const LIGHT_Y: f32 = -0.78;

#[derive(Clone, Copy, Default)]
struct DragState {
    active: bool,
    start_norm: f32,
    accum: f32,
}

/// Inline numeric entry opened by a double click on a value window.
#[derive(Clone, Default)]
pub(crate) struct EditState {
    pub text: String,
    pub fresh: bool,
}

/// Typed numbers use the unit shown in the readout: percent divides by 100, dB stays plain.
pub(crate) fn parse_typed(display: &str, typed: &str) -> Option<f32> {
    let cleaned: String = typed
        .chars()
        .filter(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | ','))
        .collect();
    let n: f32 = cleaned.replace(',', ".").parse().ok()?;
    Some(if display.contains('%') { n / 100.0 } else { n })
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum KnobSize {
    Hero,
    Utility,
}

pub struct KnobOptions<'a> {
    pub label: &'a str,
    pub badge: Option<(&'a str, Color32)>,
    pub accent: Color32,
    pub size: KnobSize,
    pub bipolar: bool,
    pub unity_norm: Option<f32>,
    pub enabled: bool,
    pub override_norm: Option<f32>,
    pub override_text: Option<&'a str>,
}

pub fn set<P: Param>(setter: &ParamSetter, param: &P, v: P::Plain) {
    // The gesture wrapper makes hosts record the change for undo and automation.
    setter.begin_set_parameter(param);
    setter.set_parameter(param, v);
    setter.end_set_parameter(param);
}

#[inline]
fn hash_step(mut s: u32) -> u32 {
    s ^= s << 13;
    s ^= s >> 17;
    s ^= s << 5;
    s
}

#[inline]
fn rand01(s: &mut u32) -> f32 {
    *s = hash_step(s.wrapping_add(0x9E37_79B9));
    (*s & 0x00FF_FFFF) as f32 / 16_777_215.0
}

/// Dot product with the shared light: 1 faces the light, -1 faces away from it.
fn light_dot(nx: f32, ny: f32) -> f32 {
    nx * LIGHT_X + ny * LIGHT_Y
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    Color32::from_rgba_unmultiplied(
        (a.r() as f32 + (b.r() as f32 - a.r() as f32) * t).round() as u8,
        (a.g() as f32 + (b.g() as f32 - a.g() as f32) * t).round() as u8,
        (a.b() as f32 + (b.b() as f32 - a.b() as f32) * t).round() as u8,
        (a.a() as f32 + (b.a() as f32 - a.a() as f32) * t).round() as u8,
    )
}

#[inline]
fn push_vtx(mesh: &mut Mesh, pos: Pos2, col: Color32) -> u32 {
    let idx = mesh.vertices.len() as u32;
    mesh.colored_vertex(pos, col);
    idx
}

/// Triangle fan around `center` closed over a ring of (point, colour) pairs.
fn fill_fan(painter: &Painter, center: Pos2, center_col: Color32, ring: &[(Pos2, Color32)]) {
    let mut mesh = Mesh::default();
    let c = push_vtx(&mut mesh, center, center_col);
    let r0 = mesh.vertices.len() as u32;
    for &(pt, col) in ring {
        push_vtx(&mut mesh, pt, col);
    }
    let n = ring.len() as u32;
    for i in 0..n {
        mesh.add_triangle(c, r0 + i, r0 + (i + 1) % n);
    }
    painter.add(Shape::mesh(mesh));
}

fn fill_radial_bloom(painter: &Painter, center: Pos2, radius: f32, inner: Color32, outer: Color32) {
    let segs = 24;
    let ring: Vec<(Pos2, Color32)> = (0..segs)
        .map(|s| {
            let a = (s as f32 / segs as f32) * TAU;
            (center + vec2(a.cos(), a.sin()) * radius, outer)
        })
        .collect();
    fill_fan(painter, center, inner, &ring);
}

/// Silkscreen legend: a dark offset pass under the ink keeps it readable on the charcoal.
pub fn silkscreen_text(
    painter: &Painter,
    pos: Pos2,
    align: Align2,
    text: &str,
    font: FontId,
    color: Color32,
) {
    painter.text(pos + vec2(0.7, 0.9), align, text, font.clone(), Color32::from_black_alpha(170));
    painter.text(pos, align, text, font, color);
}

/// Matte charcoal faceplate with fine grain, baked once on the first frame.
pub fn bake_chassis_texture(ctx: &egui::Context) -> TextureHandle {
    let (w, h) = (368usize, 572usize);
    let r = 8.0_f32;
    let mut rgba = vec![0u8; w * h * 4];
    let mut seed = 0x0B5E_55ED_u32;
    for y in 0..h {
        // Light falls from the top, so the upper rows sit a little brighter.
        let sheen = 3.0 - 6.0 * y as f32 / (h - 1) as f32;
        for x in 0..w {
            let qx = (x as f32 + 0.5 - w as f32 * 0.5).abs() - (w as f32 * 0.5 - r);
            let qy = (y as f32 + 0.5 - h as f32 * 0.5).abs() - (h as f32 * 0.5 - r);
            let dist = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r;
            let alpha = (0.5 - dist).clamp(0.0, 1.0);
            if alpha <= 0.0 {
                continue;
            }
            let grain = (rand01(&mut seed) - 0.5) * 7.0;
            let v = 44.0 + sheen + grain;
            let idx = (y * w + x) * 4;
            rgba[idx] = v.clamp(0.0, 255.0) as u8;
            rgba[idx + 1] = (v + 1.0).clamp(0.0, 255.0) as u8;
            rgba[idx + 2] = (v + 3.0).clamp(0.0, 255.0) as u8;
            rgba[idx + 3] = (alpha * 255.0).round() as u8;
        }
    }
    let img = egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba);
    ctx.load_texture("console_chassis", img, TextureOptions::LINEAR)
}

/// Phillips-style screw head with the slot turned by the given angle.
fn draw_screw(painter: &Painter, c: Pos2, angle: f32) {
    painter.circle_filled(c, 5.0, Color32::from_black_alpha(170));
    painter.circle_filled(c, 4.0, Color32::from_rgb(92, 94, 100));
    painter.circle_stroke(c, 4.0, Stroke::new(0.8_f32, Color32::from_white_alpha(40)));
    let (s, co) = angle.sin_cos();
    let slot = Stroke::new(1.2_f32, Color32::from_rgb(30, 31, 34));
    let d = vec2(co, s) * 3.0;
    let e = vec2(-s, co) * 3.0;
    painter.line_segment([c - d, c + d], slot);
    painter.line_segment([c - e, c + e], slot);
}

/// Faceplate: drop shadow, grain, silver top rail and two top screws.
pub fn draw_chassis(painter: &Painter, rect: Rect, tex: &TextureHandle) {
    for (i, alpha) in [(3.0_f32, 40u8), (2.0, 60), (1.0, 90)] {
        painter.rect_filled(
            rect.translate(vec2(-LIGHT_X * i * 1.4, -LIGHT_Y * i * 1.4)),
            8.0,
            Color32::from_black_alpha(alpha),
        );
    }
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    painter.image(tex.id(), rect, uv, Color32::WHITE);

    let rail = Rect::from_min_max(rect.left_top(), pos2(rect.right(), rect.top() + 3.0));
    painter.rect_filled(
        rail,
        egui::CornerRadius { nw: 8, ne: 8, sw: 0, se: 0 },
        Color32::from_rgb(150, 152, 156),
    );
    painter.line_segment(
        [pos2(rect.left(), rect.top() + 3.5), pos2(rect.right(), rect.top() + 3.5)],
        Stroke::new(1.0_f32, Color32::from_black_alpha(120)),
    );
    for x in [rect.left() + 0.5, rect.right() - 0.5] {
        painter.line_segment(
            [pos2(x, rect.top() + 4.0), pos2(x, rect.bottom() - 4.0)],
            Stroke::new(1.0_f32, Color32::from_black_alpha(150)),
        );
    }
    painter.rect_stroke(rect, 8.0, Stroke::new(1.0_f32, theme::PANEL_BORDER), StrokeKind::Middle);

    draw_screw(painter, pos2(rect.left() + 12.0, rect.top() + 12.0), 0.72);
    draw_screw(painter, pos2(rect.right() - 12.0, rect.top() + 12.0), -0.45);
}

/// Nameplate strip along the bottom edge, where the bx_console plates sit.
pub fn draw_bottom_plate(painter: &Painter, rect: Rect, tag: &str) {
    painter.rect_filled(
        rect,
        egui::CornerRadius { nw: 0, ne: 0, sw: 8, se: 8 },
        Color32::from_rgb(38, 39, 43),
    );
    painter.line_segment(
        [rect.left_top(), rect.right_top()],
        Stroke::new(1.0_f32, Color32::from_black_alpha(190)),
    );
    painter.line_segment(
        [rect.left_top() + vec2(0.0, 1.0), rect.right_top() + vec2(0.0, 1.0)],
        Stroke::new(1.0_f32, Color32::from_white_alpha(26)),
    );
    let mid = rect.center().y;
    draw_screw(painter, pos2(rect.left() + 12.0, mid), 0.6);
    draw_screw(painter, pos2(rect.right() - 12.0, mid), -0.3);
    silkscreen_text(
        painter,
        pos2(rect.left() + 26.0, mid),
        Align2::LEFT_CENTER,
        "console_sum",
        theme::font_silk_bold(theme::FS_LABEL + 3.0),
        theme::TEXT,
    );
    silkscreen_text(
        painter,
        pos2(rect.right() - 26.0, mid),
        Align2::RIGHT_CENTER,
        tag,
        theme::font_silk(theme::FS_CAPTION),
        theme::TEXT_DIM,
    );
}

/// Thin engraved rule between sections: dark groove over a light lip.
pub fn engraved_divider(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 2.0), Sense::hover());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        p.line_segment(
            [pos2(rect.left(), rect.top()), pos2(rect.right(), rect.top())],
            Stroke::new(1.0_f32, Color32::from_black_alpha(130)),
        );
        p.line_segment(
            [pos2(rect.left(), rect.top() + 1.0), pos2(rect.right(), rect.top() + 1.0)],
            Stroke::new(1.0_f32, Color32::from_white_alpha(20)),
        );
    }
}

/// Recessed black window: a readout trough cut into the faceplate.
pub fn draw_milled_well(painter: &Painter, rect: Rect, radius: f32) {
    painter.rect_filled(rect, radius, theme::TRACK_BG);
    painter.rect_stroke(rect, radius, Stroke::new(1.0_f32, theme::PANEL_BORDER), StrokeKind::Middle);
    well_lips(painter, rect, radius, 170, 22);
}

/// Top inner overhang shadow and lower lip catchlight around an already laid-out subpanel.
pub fn draw_well_bevel(painter: &Painter, rect: Rect, radius: f32) {
    well_lips(painter, rect, radius, 150, 24);
}

/// Dark overhang along the top edge and a light lip along the bottom edge of a well.
fn well_lips(painter: &Painter, rect: Rect, radius: f32, top_alpha: u8, bottom_alpha: u8) {
    painter.line_segment(
        [pos2(rect.left() + radius, rect.top() + 1.0), pos2(rect.right() - radius, rect.top() + 1.0)],
        Stroke::new(1.0_f32, Color32::from_black_alpha(top_alpha)),
    );
    painter.line_segment(
        [pos2(rect.left() + radius, rect.bottom() + 0.5), pos2(rect.right() - radius, rect.bottom() + 0.5)],
        Stroke::new(1.0_f32, Color32::from_white_alpha(bottom_alpha)),
    );
}

/// Jewel lamp: a glow when lit, a dark bulb when not.
/// Glide slider default (per-mille). The slider maps 0..1000 to 0..GLIDE_MAX_SCALE times the base
/// animation times, so the default is 2x slower than the original hand-tuned values.
pub const GLIDE_DEFAULT: u32 = 500;
const GLIDE_MAX_SCALE: f32 = 4.0;

fn glide_id() -> egui::Id {
    egui::Id::new("glide-scale")
}

/// Publishes the slider value to this editor's context; every animation reads it back.
pub fn set_glide(ctx: &egui::Context, permille: u32) {
    let scale = permille.min(1000) as f32 / 1000.0 * GLIDE_MAX_SCALE;
    ctx.data_mut(|d| d.insert_temp(glide_id(), scale));
}

/// Animation time for `secs` of base time under the current glide. Never zero: egui divides by it.
fn glide(ui: &Ui, secs: f32) -> f32 {
    let scale = ui.ctx().data(|d| d.get_temp::<f32>(glide_id())).unwrap_or(2.0);
    (secs * scale).max(0.001)
}

/// Eases a 0..1 flag so LEDs, caps and labels fade instead of popping.
fn fade(ui: &Ui, id: egui::Id, on: bool, secs: f32) -> f32 {
    ui.ctx().animate_bool_with_time(id, on, glide(ui, secs))
}

/// Draggable smoothing control: left is instant, right is slowest. Double-click resets.
pub fn glide_slider(ui: &mut Ui, glide_val: &std::sync::atomic::AtomicU32) {
    use std::sync::atomic::Ordering::Relaxed;
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), theme::HIT), Sense::click_and_drag());
    let track = Rect::from_min_max(
        pos2(rect.left() + 12.0 + 54.0, rect.center().y - 4.0),
        pos2(rect.right() - 12.0 - 44.0, rect.center().y + 4.0),
    );
    if resp.double_clicked() {
        glide_val.store(GLIDE_DEFAULT, Relaxed);
    } else if resp.dragged() || resp.clicked() {
        if let Some(pt) = resp.interact_pointer_pos() {
            let v = ((pt.x - track.left()) / track.width()).clamp(0.0, 1.0);
            glide_val.store((v * 1000.0).round() as u32, Relaxed);
        }
    }
    let v = glide_val.load(Relaxed).min(1000) as f32 / 1000.0;
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let y = rect.center().y;
        let font = theme::font_silk(theme::FS_CAPTION + 0.5);
        silkscreen_text(p, pos2(rect.left() + 12.0, y), Align2::LEFT_CENTER, "GLIDE", font, theme::TEXT_DIM);
        p.rect_filled(track, 3.0, theme::TRACK_BG);
        let mut fill = track;
        fill.set_right(track.left() + track.width() * v);
        p.rect_filled(fill, 3.0, theme::ACCENT.gamma_multiply(0.55));
        p.rect_stroke(track, 3.0, Stroke::new(0.8_f32, theme::CONTROL_BORDER), StrokeKind::Middle);
        let thumb = Rect::from_center_size(pos2(track.left() + track.width() * v, y), vec2(10.0, 18.0));
        draw_bevel_cap(p, thumb, 0.0, if resp.dragged() || resp.hovered() { 1.0 } else { 0.0 });
        let text = if v == 0.0 { String::from("OFF") } else { format!("{:.1}x", v * GLIDE_MAX_SCALE) };
        p.text(
            pos2(rect.right() - 12.0, y),
            Align2::RIGHT_CENTER,
            text,
            FontId::monospace(theme::FS_CAPTION),
            theme::TEXT,
        );
    }
    resp.on_hover_text("How slowly the knobs, lamps and buttons glide. Drag; double-click resets.");
}

/// `lit` is 0..1 so a lamp can fade in and out.
fn draw_jewel_led(painter: &Painter, center: Pos2, r: f32, lit: f32, accent: Color32) {
    painter.circle_filled(center, r + 1.8, Color32::from_rgb(8, 9, 10));
    painter.circle_stroke(center, r + 1.8, Stroke::new(0.8_f32, theme::CONTROL_BORDER));
    if lit > 0.01 {
        fill_radial_bloom(painter, center, r * 2.6, accent.gamma_multiply(0.45 * lit), Color32::TRANSPARENT);
    }
    painter.circle_filled(center, r, lerp_color(Color32::from_rgb(28, 29, 33), accent, lit));
    painter.circle_filled(
        center + vec2(-0.3 * r, -0.3 * r),
        (r * 0.28).max(0.8),
        Color32::from_white_alpha((30.0 * (1.0 - lit)) as u8),
    );
    if lit > 0.01 {
        painter.circle_filled(
            center + vec2(-0.2 * r, -0.2 * r),
            r * 0.6,
            lerp_color(accent, Color32::WHITE, 0.4).gamma_multiply(lit),
        );
    }
}

/// Black plastic push cap: flat face, a light top edge, a small shadow when it stands proud.
/// `on` and `hover` are 0..1 so the cap eases between its states.
fn draw_bevel_cap(painter: &Painter, rect: Rect, on: f32, hover: f32) {
    if on < 0.99 {
        let a = (120.0 * (1.0 - on)) as u8;
        painter.rect_filled(rect.translate(vec2(0.0, 1.5)), 4.0, Color32::from_black_alpha(a));
    }
    let fill = lerp_color(Color32::from_rgb(38, 39, 44), Color32::from_rgb(22, 23, 26), on);
    painter.rect_filled(rect, 4.0, fill);
    // Premultiplied alpha colours do not lerp cleanly, so fade the two edge lines separately.
    let edge = [pos2(rect.left() + 3.0, rect.top() + 1.0), pos2(rect.right() - 3.0, rect.top() + 1.0)];
    painter.line_segment(edge, Stroke::new(1.0_f32, Color32::from_white_alpha((38.0 * (1.0 - on)) as u8)));
    painter.line_segment(edge, Stroke::new(1.0_f32, Color32::from_black_alpha((120.0 * on) as u8)));
    let border = lerp_color(theme::CONTROL_BORDER, theme::TEXT_DIM, hover.max(on));
    painter.rect_stroke(rect, 4.0, Stroke::new(1.0_f32, border), StrokeKind::Middle);
}

fn focus_ring(ui: &Ui, resp: &Response) {
    if resp.has_focus() {
        ui.painter().rect_stroke(
            resp.rect.expand(2.0),
            5.0,
            Stroke::new(2.0_f32, theme::TEXT),
            StrokeKind::Outside,
        );
    }
}

/// Allocates a push-button cell of the minimum hit height and paints its bevel cap.
fn button_cell(ui: &mut Ui, w: f32, on: bool) -> (Rect, Response, f32) {
    let (rect, resp) = ui.allocate_exact_size(vec2(w, theme::HIT), Sense::click());
    let on_t = fade(ui, resp.id.with("on"), on, 0.12);
    if ui.is_rect_visible(rect) {
        let hover = fade(ui, resp.id.with("hover"), resp.hovered(), 0.1);
        draw_bevel_cap(ui.painter(), rect, on_t, hover);
    }
    (rect, resp, on_t)
}

/// Push button with the minimum hit height. A lit one gets an accent bar along its base.
pub fn chip(ui: &mut Ui, label: &str, on: bool, accent: Color32, min_w: f32) -> Response {
    let text_w = label.len() as f32 * 6.8 + 18.0;
    let w = min_w.max(text_w);
    let (rect, resp, on_t) = button_cell(ui, w, on);
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        if on_t > 0.01 {
            p.rect_filled(
                Rect::from_min_max(pos2(rect.left() + 5.0, rect.bottom() - 3.0), pos2(rect.right() - 5.0, rect.bottom() - 1.0)),
                1.0,
                accent.gamma_multiply(on_t),
            );
        }
        silkscreen_text(
            p,
            rect.center(),
            Align2::CENTER_CENTER,
            label,
            theme::font_silk(theme::FS_LABEL + 0.5),
            lerp_color(theme::TEXT_DIM, theme::TEXT, on_t),
        );
    }
    focus_ring(ui, &resp);
    resp
}

/// Toggle button with an illuminated jewel lamp, as on the bx_console switch banks.
pub fn hardware_switch(ui: &mut Ui, label: &str, on: bool, accent: Color32, min_w: f32) -> Response {
    let text_w = label.len() as f32 * 6.6 + 30.0;
    let w = min_w.max(text_w);
    let (rect, resp, on_t) = button_cell(ui, w, on);
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let led = pos2(rect.left() + 11.0, rect.center().y);
        draw_jewel_led(p, led, 3.0, on_t, accent);
        silkscreen_text(
            p,
            pos2(led.x + 9.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            theme::font_silk(theme::FS_LABEL + 0.5),
            lerp_color(theme::TEXT_DIM, theme::TEXT, on_t),
        );
    }
    focus_ring(ui, &resp);
    resp
}

/// Two-position selector: the chosen side is a light key, the other side is printed on the panel.
pub fn segmented_mode(ui: &mut Ui, setter: &ParamSetter, param: &EnumParam<Mode>) {
    let cur = param.value();
    egui::Frame::new()
        .fill(theme::TRACK_BG)
        .stroke(Stroke::new(1.0_f32, theme::CONTROL_BORDER))
        .corner_radius(5)
        .inner_margin(2)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                // Parent header uses right-to-left layout, so Bus goes first to sit on the right.
                for (m, label) in [(Mode::Bus, "BUS"), (Mode::Channel, "CHANNEL")] {
                    let active = cur == m;
                    let (rect, resp) = ui.allocate_exact_size(vec2(62.0, theme::HIT - 4.0), Sense::click());
                    if ui.is_rect_visible(rect) {
                        let act = fade(ui, resp.id.with("act"), active, 0.14);
                        let hover = fade(ui, resp.id.with("hover"), resp.hovered() && !active, 0.1);
                        let p = ui.painter();
                        let key = Color32::from_rgb(226, 226, 222);
                        let ink = Color32::from_rgb(16, 17, 19);
                        if hover > 0.01 {
                            p.rect_filled(rect, 4.0, Color32::from_white_alpha((12.0 * hover) as u8));
                        }
                        if act > 0.01 {
                            p.rect_filled(rect, 4.0, key.gamma_multiply(act));
                        }
                        let font = if act > 0.5 {
                            theme::font_silk_bold(theme::FS_LABEL + 0.5)
                        } else {
                            theme::font_silk(theme::FS_LABEL + 0.5)
                        };
                        // The engraved shadow only belongs to the printed (unlit) legend.
                        p.text(
                            rect.center() + vec2(0.7, 0.9),
                            Align2::CENTER_CENTER,
                            label,
                            font.clone(),
                            Color32::from_black_alpha((170.0 * (1.0 - act)) as u8),
                        );
                        p.text(rect.center(), Align2::CENTER_CENTER, label, font, lerp_color(theme::TEXT_DIM, ink, act));
                    }
                    focus_ring(ui, &resp);
                    if resp.clicked() && !active {
                        set(setter, param, m);
                    }
                }
            });
        });
}

pub fn pill_toggle(
    ui: &mut Ui,
    setter: &ParamSetter,
    param: &BoolParam,
    label: &str,
    accent: Color32,
) -> Response {
    let on = param.value();
    let resp = hardware_switch(ui, label, on, accent, 0.0);
    if resp.clicked() {
        set(setter, param, !on);
    }
    resp
}

/// Channel count as a lamp matrix: 48 lamps in 8 by 6, lit up to the count. Click or drag to set.
pub fn led_channel_panel(
    ui: &mut Ui,
    setter: &ParamSetter,
    param: &IntParam,
    opts: KnobOptions<'_>,
    shown: i32,
    cell_w: f32,
) {
    const COLS: i32 = 8;
    const ROWS: i32 = 6;
    const LAMPS: i32 = COLS * ROWS;
    const PITCH_Y: f32 = 9.5;
    let (cell, _) = ui.allocate_exact_size(vec2(cell_w, 92.0), Sense::hover());
    let pitch_x = (cell_w / COLS as f32).floor();
    let grid = Rect::from_min_size(
        pos2(cell.center().x - pitch_x * COLS as f32 * 0.5, cell.top() + 22.0),
        vec2(pitch_x * COLS as f32, PITCH_Y * ROWS as f32),
    );
    let hit_id = ui.make_persistent_id(opts.label).with(cell.left().to_bits());
    let resp = ui.interact(
        grid.expand(2.0),
        hit_id,
        if opts.enabled { Sense::click_and_drag() } else { Sense::hover() },
    );
    let edit_id = hit_id.with(0xED17);
    let editing = ui.data(|d| d.get_temp::<EditState>(edit_id)).is_some();
    if resp.double_clicked() && !editing {
        ui.data_mut(|d| {
            d.insert_temp(edit_id, EditState { text: shown.to_string(), fresh: true });
        });
    } else if resp.clicked() && ui.input(|i| i.modifiers.ctrl || i.modifiers.command) {
        setter.begin_set_parameter(param);
        setter.set_parameter(param, param.preview_plain(param.default_normalized_value()));
        setter.end_set_parameter(param);
    } else {
        if resp.drag_started() || resp.clicked() {
            setter.begin_set_parameter(param);
        }
        if resp.dragged() || resp.clicked() {
            if let Some(p) = resp.interact_pointer_pos() {
                let col = ((p.x - grid.left()) / pitch_x).floor().clamp(0.0, (COLS - 1) as f32) as i32;
                let row = ((p.y - grid.top()) / PITCH_Y).floor().clamp(0.0, (ROWS - 1) as f32) as i32;
                setter.set_parameter(param, (row * COLS + col + 1).clamp(1, LAMPS));
            }
        }
        if resp.drag_stopped() || resp.clicked() {
            setter.end_set_parameter(param);
        }
    }
    if ui.is_rect_visible(cell) {
        let p = ui.painter();
        let font = theme::font_silk(theme::FS_CAPTION + 0.5);
        silkscreen_text(p, pos2(cell.left() + 2.0, cell.top() + 4.0), Align2::LEFT_TOP, opts.label, font, theme::TEXT_DIM);
        if let Some((text, color)) = opts.badge {
            let font = theme::font_silk(theme::FS_CAPTION);
            silkscreen_text(p, pos2(cell.right() - 2.0, cell.top() + 4.0), Align2::RIGHT_TOP, text, font, color);
        }
        for row in 0..ROWS {
            for col in 0..COLS {
                let center = pos2(grid.left() + (col as f32 + 0.5) * pitch_x, grid.top() + (row as f32 + 0.5) * PITCH_Y);
                let idx = row * COLS + col;
                let lit = fade(ui, hit_id.with(idx), idx < shown, 0.1);
                draw_jewel_led(p, center, 2.6, lit, opts.accent);
            }
        }
        let readout = Rect::from_center_size(
            pos2(cell.center().x, cell.top() + 84.0),
            vec2(cell_w - 8.0, 16.0),
        );
        if let Some(mut st) = ui.data(|d| d.get_temp::<EditState>(edit_id)) {
            let te = egui::TextEdit::singleline(&mut st.text)
                .id(edit_id)
                .frame(false)
                .horizontal_align(Align::Center)
                .desired_width(cell_w - 14.0)
                .text_color(theme::TEXT);
            let te_resp = ui.put(readout, te);
            if st.fresh {
                te_resp.request_focus();
                st.fresh = false;
            }
            if ui.input(|i| i.key_pressed(Key::Escape)) {
                ui.data_mut(|d| d.remove_temp::<EditState>(edit_id));
            } else if te_resp.lost_focus() {
                if let Ok(n) = st.text.trim().parse::<i32>() {
                    setter.begin_set_parameter(param);
                    setter.set_parameter(param, n.clamp(1, LAMPS));
                    setter.end_set_parameter(param);
                }
                ui.data_mut(|d| d.remove_temp::<EditState>(edit_id));
            } else {
                ui.data_mut(|d| d.insert_temp(edit_id, st));
            }
        } else {
            let font = theme::font_silk_bold(theme::FS_CAPTION);
            silkscreen_text(p, pos2(cell.center().x, cell.top() + 84.0), Align2::CENTER_CENTER, &format!("{shown} ch"), font, theme::TEXT);
        }
    }
    focus_ring(ui, &resp);
}

fn handle_knob_input<P: Param>(
    ui: &Ui,
    resp: &Response,
    setter: &ParamSetter,
    param: &P,
    current_norm: f32,
    on_commit: &mut impl FnMut(P::Plain),
) {
    let id = resp.id;
    let mut state = ui.data(|d| d.get_temp::<DragState>(id)).unwrap_or_default();
    if resp.drag_started() {
        state = DragState { active: true, start_norm: current_norm, accum: 0.0 };
        setter.begin_set_parameter(param);
    }

    let mut next_norm = None;
    if resp.clicked() && ui.input(|i| i.modifiers.ctrl || i.modifiers.command) {
        next_norm = Some(param.default_normalized_value());
    } else if resp.dragged() {
        let sens = if ui.input(|i| i.modifiers.shift) { 0.001 } else { 0.0045 };
        let delta = resp.drag_delta();
        state.accum += (delta.x - delta.y) * sens;
        next_norm = Some((state.start_norm + state.accum).clamp(0.0, 1.0));
    } else if resp.has_focus() {
        let (step, reset) = ui.input(|i| {
            let fine = if i.modifiers.shift { 0.002 } else { 0.02 };
            let mut s = 0.0;
            if i.key_pressed(Key::ArrowRight) || i.key_pressed(Key::ArrowUp) {
                s += fine;
            }
            if i.key_pressed(Key::ArrowLeft) || i.key_pressed(Key::ArrowDown) {
                s -= fine;
            }
            (s, i.key_pressed(Key::Home) || i.key_pressed(Key::Delete))
        });
        if reset {
            next_norm = Some(param.default_normalized_value());
        } else if step != 0.0 {
            next_norm = Some((current_norm + step).clamp(0.0, 1.0));
        }
    }

    if let Some(norm) = next_norm {
        let plain = param.preview_plain(norm);
        if state.active {
            setter.set_parameter(param, plain);
        } else {
            setter.begin_set_parameter(param);
            setter.set_parameter(param, plain);
            setter.end_set_parameter(param);
        }
        on_commit(param.preview_plain(norm));
    }

    if resp.drag_stopped() && state.active {
        state.active = false;
        setter.end_set_parameter(param);
    }
    ui.data_mut(|d| d.insert_temp(id, state));
}

/// Pointer direction for a knob at the given normalized value: 270 degree sweep, gap at the bottom.
fn dial_dir(norm: f32) -> egui::Vec2 {
    let ang = (-135.0_f32 + 270.0 * norm).to_radians();
    vec2(ang.sin(), -ang.cos())
}

/// How lit the scale segment at `t` is for a knob at `norm` (0..1). Each segment fades in over a
/// short span of the value rather than flipping, so a moving knob lights its ring smoothly.
fn segment_cover(norm: f32, t: f32, bipolar: bool) -> f32 {
    let cover = |d: f32| (d * 30.0 + 1.0).clamp(0.0, 1.0);
    if bipolar {
        let (dn, dt) = (norm - 0.5, t - 0.5);
        if dn * dt >= 0.0 { cover(dn.abs() - dt.abs()) } else { 0.0 }
    } else {
        cover(norm - t)
    }
}

fn paint_contact_shadow(painter: &Painter, center: Pos2, radius: f32, lift: f32) {
    let dx = -LIGHT_X * lift;
    let dy = -LIGHT_Y * lift;
    for i in (1..=3).rev() {
        let f = i as f32 / 3.0;
        let rr = radius * (1.0 + f * 0.16);
        let alpha = (68.0 * (1.0 - f) * (1.0 - f)) as u8 + 14;
        painter.circle_filled(center + vec2(dx * f, dy * f), rr, Color32::from_black_alpha(alpha));
    }
}

/// bx_console-style knob: a black plastic cap in a ring of scale segments that light up with the
/// value, a white pointer, and a recessed readout window below.
pub fn rotary_knob<P: Param<Plain = f32>>(
    ui: &mut Ui,
    setter: &ParamSetter,
    param: &P,
    opts: KnobOptions<'_>,
    cell_w: f32,
    mut on_commit: impl FnMut(P::Plain),
) {
    let norm = opts
        .override_norm
        .unwrap_or_else(|| param.modulated_normalized_value())
        .clamp(0.0, 1.0);
    let owned_text;
    let val_text = match opts.override_text {
        Some(t) => t,
        None => {
            owned_text = param.to_string();
            &owned_text
        }
    };

    let hero = opts.size == KnobSize::Hero;
    let (total_h, dial_d, ring_in, ring_out, cap_r) = if hero {
        (134.0_f32, 88.0_f32, 30.0_f32, 37.0_f32, 24.0_f32)
    } else {
        (92.0_f32, 52.0_f32, 17.0_f32, 23.0_f32, 13.5_f32)
    };
    let (label_fs, val_fs, pill_w, pill_h) = if hero {
        (theme::FS_LABEL + 1.0, theme::FS_VALUE - 3.0, 108.0_f32, 24.0_f32)
    } else {
        (theme::FS_CAPTION + 0.5, theme::FS_CAPTION - 1.0, 72.0_f32, 19.0_f32)
    };

    let (cell, _) = ui.allocate_exact_size(vec2(cell_w, total_h), Sense::hover());
    let center = pos2(cell.center().x, cell.top() + 18.0 + dial_d * 0.5);
    let hit_id = ui.make_persistent_id(opts.label).with(cell.left().to_bits());
    let resp = ui.interact(
        Rect::from_center_size(center, vec2(dial_d, dial_d)).expand(4.0),
        hit_id,
        if opts.enabled { Sense::click_and_drag() } else { Sense::hover() },
    );
    let resp = if opts.enabled {
        resp.on_hover_text("Drag vertically, arrow keys (Shift = fine). Double-click or Home resets.")
    } else {
        resp
    };
    let edit_id = hit_id.with(0xED17);
    let editing = ui.data(|d| d.get_temp::<EditState>(edit_id)).is_some();
    if opts.enabled && resp.double_clicked() && !editing {
        ui.data_mut(|d| {
            d.insert_temp(edit_id, EditState { text: param.to_string(), fresh: true });
        });
    } else if opts.enabled && !editing {
        handle_knob_input(ui, &resp, setter, param, norm, &mut on_commit);
    }

    if ui.is_rect_visible(cell) {
        let p = ui.painter();
        let label_color = if opts.enabled { theme::TEXT } else { theme::TEXT_MUTED };
        if let Some((badge, color)) = opts.badge {
            silkscreen_text(
                p,
                pos2(cell.left() + 4.0, cell.top() + 7.0),
                Align2::LEFT_CENTER,
                opts.label,
                theme::font_silk(label_fs),
                label_color,
            );
            silkscreen_text(
                p,
                pos2(cell.right() - 4.0, cell.top() + 7.0),
                Align2::RIGHT_CENTER,
                badge,
                theme::font_silk_bold(theme::FS_CAPTION),
                color,
            );
        } else {
            silkscreen_text(
                p,
                pos2(cell.center().x, cell.top() + 7.0),
                Align2::CENTER_CENTER,
                opts.label,
                theme::font_silk(label_fs),
                label_color,
            );
        }

        // Segments and pointer follow an eased copy of the value, so quantized steps (Summing's
        // 1/32), typed values, resets and host automation glide instead of jumping.
        let shown_norm = ui
            .ctx()
            .animate_value_with_time(hit_id.with("norm"), norm, glide(ui, if resp.dragged() { 0.07 } else { 0.15 }));
        let norm = shown_norm;
        // Scale segments light up to the value; a drag lights them in the accent colour.
        let lit_col = if !opts.enabled {
            theme::TEXT_MUTED
        } else {
            lerp_color(theme::TEXT, opts.accent, fade(ui, hit_id.with("drag"), resp.dragged(), 0.12))
        };
        for i in 0..=10 {
            let t = i as f32 / 10.0;
            let amount = segment_cover(norm, t, opts.bipolar);
            let d = dial_dir(t);
            let outer = if opts.bipolar && i == 5 { ring_out + 3.0 } else { ring_out };
            let col = lerp_color(theme::SCALE_DIM, lit_col, amount);
            p.line_segment(
                [center + d * ring_in, center + d * outer],
                Stroke::new(if hero { 2.0_f32 } else { 1.6_f32 }, col),
            );
        }
        if let Some(u) = opts.unity_norm {
            let d = dial_dir(u);
            p.line_segment(
                [center + d * (ring_in - 2.0), center + d * (ring_out + 3.0)],
                Stroke::new(2.2_f32, theme::ACCENT),
            );
        }

        paint_contact_shadow(p, center, cap_r + 1.0, if hero { 4.0 } else { 2.5 });

        // Black plastic cap: a radial dome lit from the upper left, dark at the rim.
        let segs = 72;
        let dome = center + vec2(LIGHT_X, LIGHT_Y) * cap_r * 0.24;
        let ring: Vec<(Pos2, Color32)> = (0..segs)
            .map(|s| {
                let a = s as f32 / segs as f32 * TAU;
                let (sn, cs) = a.sin_cos();
                let lit = (0.5 + 0.5 * light_dot(cs, sn)).clamp(0.0, 1.0);
                let edge = lerp_color(Color32::from_rgb(8, 9, 11), theme::KNOB_CAP, 0.30 + 0.40 * lit);
                (center + vec2(cs, sn) * cap_r, edge)
            })
            .collect();
        fill_fan(p, dome, lerp_color(theme::KNOB_CAP, Color32::from_rgb(84, 88, 96), 0.60), &ring);
        // Machined rim: dark outline, thin inner catch-light, shadow under the bottom edge.
        p.circle_stroke(center, cap_r, Stroke::new(1.2_f32, Color32::from_black_alpha(215)));
        p.circle_stroke(center, cap_r - 1.0, Stroke::new(0.8_f32, Color32::from_white_alpha(22)));
        let arc: Vec<Pos2> = (0..=10)
            .map(|i| {
                let a = (-170.0_f32 + 110.0 * i as f32 / 10.0).to_radians();
                center + vec2(a.cos(), a.sin()) * (cap_r - 2.4)
            })
            .collect();
        p.add(Shape::line(arc, Stroke::new(1.2_f32, Color32::from_white_alpha(46))));
        let shade: Vec<Pos2> = (0..=10)
            .map(|i| {
                let a = (20.0_f32 + 110.0 * i as f32 / 10.0).to_radians();
                center + vec2(a.cos(), a.sin()) * (cap_r - 2.4)
            })
            .collect();
        p.add(Shape::line(shade, Stroke::new(1.2_f32, Color32::from_black_alpha(90))));
        // Specular glint on the lit shoulder.
        let glint = center + vec2(LIGHT_X, LIGHT_Y) * cap_r * 0.55;
        fill_radial_bloom(p, glint, cap_r * 0.34, Color32::from_white_alpha(44), Color32::TRANSPARENT);
        // Knurled skirt: fine flutes around the rim, as on a machined console knob.
        for i in 0..44 {
            let a = i as f32 / 44.0 * TAU;
            let d = vec2(a.sin(), -a.cos());
            let col = if i % 2 == 0 {
                Color32::from_black_alpha(120)
            } else {
                Color32::from_white_alpha(28)
            };
            p.line_segment(
                [center + d * (cap_r - 1.6), center + d * (cap_r - 4.4)],
                Stroke::new(0.9_f32, col),
            );
        }
        // Anodised collar between the skirt and the cap top.
        p.circle_stroke(center, cap_r - 5.0, Stroke::new(0.8_f32, Color32::from_white_alpha(16)));
        p.circle_stroke(center, cap_r - 5.6, Stroke::new(0.8_f32, Color32::from_black_alpha(90)));

        // White pointer on the cap.
        let dir = dial_dir(norm);
        let ptr = if opts.enabled { theme::TEXT } else { theme::TEXT_MUTED };
        // Recessed slot under the pointer, then the printed line on top.
        p.line_segment(
            [center + dir * (cap_r * 0.26), center + dir * (cap_r * 0.90)],
            Stroke::new(if hero { 3.4_f32 } else { 2.6_f32 }, Color32::from_black_alpha(110)),
        );
        p.line_segment(
            [center + dir * (cap_r * 0.30), center + dir * (cap_r * 0.86)],
            Stroke::new(if hero { 2.4_f32 } else { 1.8_f32 }, ptr),
        );

        let pill = Rect::from_center_size(
            pos2(cell.center().x, cell.bottom() - pill_h * 0.5),
            vec2(pill_w, pill_h),
        );
        draw_milled_well(p, pill, 3.0);
        if let Some(mut st) = ui.data(|d| d.get_temp::<EditState>(edit_id)) {
            let te = egui::TextEdit::singleline(&mut st.text)
                .id(edit_id)
                .frame(false)
                .horizontal_align(Align::Center)
                .desired_width(pill_w - 10.0)
                .text_color(theme::TEXT);
            let te_resp = ui.put(pill.shrink2(vec2(2.0, 1.0)), te);
            if st.fresh {
                te_resp.request_focus();
                st.fresh = false;
            }
            if ui.input(|i| i.key_pressed(Key::Escape)) {
                ui.data_mut(|d| d.remove_temp::<EditState>(edit_id));
            } else if te_resp.lost_focus() {
                if let Some(plain) = parse_typed(&param.to_string(), &st.text) {
                    let plain = param.preview_plain(param.preview_normalized(plain));
                    setter.begin_set_parameter(param);
                    setter.set_parameter(param, plain);
                    setter.end_set_parameter(param);
                    on_commit(plain);
                }
                ui.data_mut(|d| d.remove_temp::<EditState>(edit_id));
            } else {
                ui.data_mut(|d| d.insert_temp(edit_id, st));
            }
        } else {
            p.text(
                pill.center(),
                Align2::CENTER_CENTER,
                val_text,
                FontId::monospace(val_fs),
                if opts.enabled { theme::TEXT } else { theme::TEXT_MUTED },
            );
        }
    }
    if opts.enabled {
        focus_ring(ui, &resp);
    }
}

/// Analog VU needle sweep [0..1] calibrated so -18 dBFS = 0 VU sits at 0.72.
pub fn vu_needle_norm(rms: f32) -> f32 {
    if rms <= 1e-6 {
        return 0.0;
    }
    let vu_db = 20.0 * rms.log10() + 18.0;
    const PTS: [(f32, f32); 6] = [
        (-24.0, 0.0),
        (-20.0, 0.08),
        (-10.0, 0.30),
        (-5.0, 0.50),
        (0.0, 0.72),
        (3.0, 1.0),
    ];
    if vu_db <= PTS[0].0 {
        return 0.0;
    }
    for w in PTS.windows(2) {
        let (x0, y0) = w[0];
        let (x1, y1) = w[1];
        if vu_db <= x1 {
            return emath::lerp(y0..=y1, (vu_db - x0) / (x1 - x0));
        }
    }
    1.0
}

/// Text under a VU meter: dB relative to 0 VU (-18 dBFS).
pub fn vu_text(rms: f32) -> String {
    if rms <= 1e-3 {
        return String::from("-- VU");
    }
    format!("{:+.1} VU", 20.0 * rms.log10() + 18.0)
}

pub fn headroom_readout(peak_ratio: f32, clip_lit: bool) -> (f32, String) {
    if clip_lit || peak_ratio >= 1.0 {
        return (1.0, String::from("CLIP"));
    }
    if peak_ratio <= 0.015 {
        return (0.0, String::from("-- dB"));
    }
    let db = 20.0 * peak_ratio.log10();
    let fill = ((db + 36.0) / 36.0).clamp(0.0, 1.0);
    (fill, format!("{db:+.1} dB"))
}

/// Dark-glass VU meter with a backlit centre, printed scale and a needle, as on the bx_console meters.
pub fn analog_vu_meter(ui: &mut Ui, rms: f32, peak_ratio: f32, clip_lit: bool, bus_mode: bool) {
    let (bezel, _) = ui.allocate_exact_size(vec2(ui.available_width(), 112.0), Sense::hover());
    if !ui.is_rect_visible(bezel) {
        return;
    }
    let p = ui.painter();
    p.rect_filled(bezel.translate(vec2(1.5, 2.0)), 6.0, Color32::from_black_alpha(120));
    p.rect_filled(bezel, 6.0, Color32::from_rgb(18, 19, 21));
    p.rect_stroke(bezel, 6.0, Stroke::new(1.0_f32, Color32::from_rgb(96, 99, 106)), StrokeKind::Middle);

    let win = Rect::from_min_max(
        pos2(bezel.left() + 6.0, bezel.top() + 6.0),
        pos2(bezel.right() - 6.0, bezel.bottom() - 28.0),
    );
    p.rect_filled(win, 3.0, theme::VU_FACE);

    // Soft backlight: a lamp glow near the top of the window fading toward the edges.
    let lamp = pos2(win.center().x, win.top() + win.height() * 0.3);
    let rim = [
        win.left_top(),
        pos2(win.center().x, win.top()),
        win.right_top(),
        pos2(win.right(), win.center().y),
        win.right_bottom(),
        pos2(win.center().x, win.bottom()),
        win.left_bottom(),
        pos2(win.left(), win.center().y),
    ];
    let ring: Vec<(Pos2, Color32)> = rim.iter().map(|&pt| (pt, theme::VU_VIGNETTE)).collect();
    fill_fan(p, lamp, theme::VU_LAMP, &ring);
    p.rect_stroke(win, 3.0, Stroke::new(1.0_f32, theme::VU_FACE_EDGE), StrokeKind::Inside);

    let pivot = pos2(win.center().x, win.bottom() + 48.0);
    let arc_r = 102.0_f32;
    let sweep_ang = |t: f32| (-48.0_f32 + 96.0 * t).to_radians();
    let arc_pt = |t: f32, r: f32| {
        let a = sweep_ang(t);
        pivot + vec2(a.sin(), -a.cos()) * r
    };

    let black_pts: Vec<Pos2> = (0..=20).map(|i| arc_pt((i as f32 / 20.0) * 0.72, arc_r)).collect();
    p.add(Shape::line(black_pts, Stroke::new(1.4_f32, theme::VU_INK)));
    let red_pts: Vec<Pos2> =
        (0..=10).map(|i| arc_pt(0.72 + (i as f32 / 10.0) * 0.28, arc_r)).collect();
    p.add(Shape::line(red_pts, Stroke::new(3.0_f32, theme::VU_RED)));

    for (label, t, red) in [
        ("-20", 0.08, false),
        ("-10", 0.30, false),
        ("-5", 0.50, false),
        ("-3", 0.59, false),
        ("0", 0.72, false),
        ("+1", 0.82, true),
        ("+3", 1.00, true),
    ] {
        let col = if red { theme::VU_RED } else { theme::VU_INK };
        p.line_segment([arc_pt(t, arc_r - 2.0), arc_pt(t, arc_r + 5.5)], Stroke::new(1.3_f32, col));
        p.text(arc_pt(t, arc_r + 13.0), Align2::CENTER_CENTER, label, theme::font_silk_bold(10.0), col);
    }
    p.text(
        pos2(win.center().x, win.bottom() - 16.0),
        Align2::CENTER_CENTER,
        "VU",
        theme::font_silk_bold(theme::FS_LABEL + 1.5),
        theme::VU_INK.gamma_multiply(0.7),
    );

    // Needle with a small offset shadow, clipped to the window.
    let needle_t = vu_needle_norm(rms);
    let tip = arc_pt(needle_t, arc_r + 3.0);
    let cp = p.with_clip_rect(win);
    cp.line_segment(
        [pivot + vec2(1.5, 2.0), tip + vec2(1.5, 2.0)],
        Stroke::new(2.0_f32, Color32::from_black_alpha(90)),
    );
    cp.line_segment([pivot, tip], Stroke::new(1.6_f32, theme::VU_INK));
    let cap_c = pos2(win.center().x, win.bottom());
    cp.circle_filled(cap_c, 8.0, Color32::from_rgb(58, 60, 66));
    cp.circle_filled(cap_c + vec2(-1.5, -2.0), 2.5, Color32::from_white_alpha(40));

    let bar_y = (win.bottom() + bezel.bottom()) * 0.5;
    silkscreen_text(
        p,
        pos2(win.left() + 2.0, bar_y),
        Align2::LEFT_CENTER,
        "0 VU = -18 dBFS",
        theme::font_silk(theme::FS_CAPTION),
        theme::TEXT_MUTED,
    );
    p.text(
        pos2(win.center().x + 12.0, bar_y),
        Align2::CENTER_CENTER,
        vu_text(rms),
        FontId::monospace(theme::FS_LABEL),
        theme::TEXT,
    );
    if bus_mode {
        let (hf, htext) = headroom_readout(peak_ratio, clip_lit);
        let ctx = ui.ctx();
        let hf = ctx.animate_value_with_time(egui::Id::new("headroom_fill"), hf, glide(ui, 0.08));
        let clip_led = ctx.animate_bool_with_time(egui::Id::new("clip_led"), clip_lit, glide(ui, 0.15));
        let hr = Rect::from_min_size(pos2(win.right() - 116.0, bar_y - 4.0), vec2(52.0, 8.0));
        p.rect_filled(hr, 2.0, theme::TRACK_BG);
        if hf > 0.0 {
            let mut f = hr;
            f.set_width(hr.width() * hf);
            p.rect_filled(f, 2.0, if clip_lit { theme::RED } else { theme::ACCENT });
        }
        p.rect_stroke(hr, 2.0, Stroke::new(0.8_f32, theme::CONTROL_BORDER), StrokeKind::Middle);
        p.text(
            pos2(win.right() - 18.0, bar_y),
            Align2::RIGHT_CENTER,
            htext,
            FontId::monospace(theme::FS_CAPTION),
            if clip_lit { theme::RED } else { theme::TEXT_DIM },
        );
        draw_jewel_led(p, pos2(win.right() - 7.0, bar_y), 3.4, clip_led, theme::RED);
    } else {
        silkscreen_text(
            p,
            pos2(win.right() - 2.0, bar_y),
            Align2::RIGHT_CENTER,
            "PRE-ENCODER",
            theme::font_silk(theme::FS_CAPTION),
            theme::TEXT_DIM,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segments_fade_in_order_and_match_the_old_flip_at_rest() {
        // Unipolar: lit up to the value, dark above, a partial value in between while moving.
        assert_eq!(segment_cover(0.5, 0.3, false), 1.0);
        assert_eq!(segment_cover(0.5, 0.5, false), 1.0);
        assert_eq!(segment_cover(0.5, 0.6, false), 0.0);
        let mid = segment_cover(0.49, 0.5, false);
        assert!(mid > 0.0 && mid < 1.0, "mid={mid}");
        // Bipolar: fills outward from the centre on the side of the value only.
        assert_eq!(segment_cover(0.5, 0.5, true), 1.0);
        assert_eq!(segment_cover(0.8, 0.7, true), 1.0);
        assert_eq!(segment_cover(0.8, 0.3, true), 0.0);
        assert_eq!(segment_cover(0.2, 0.3, true), 1.0);
    }

    #[test]
    fn vu_zero_sits_at_minus_18_dbfs() {
        let rms = 10f32.powf(-18.0 / 20.0);
        assert!((vu_needle_norm(rms) - 0.72).abs() < 1e-4, "needle {}", vu_needle_norm(rms));
        assert_eq!(vu_text(rms), "+0.0 VU");
        assert_eq!(vu_needle_norm(0.0), 0.0);
        assert_eq!(vu_needle_norm(1.0), 1.0);
    }
}
