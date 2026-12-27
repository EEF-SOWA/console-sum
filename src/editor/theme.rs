use std::sync::Arc;

use nih_plug_egui::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Stroke,
    TextStyle, Visuals,
};

/// Rack frame and the black gaps around the faceplate.
pub const BG: Color32 = Color32::from_rgb(9, 10, 11);
/// RAF blue-grey faceplate, the paint of the Neve 80-series modules.
pub const PANEL_BG: Color32 = Color32::from_rgb(68, 80, 92);
pub const SUBPANEL_BG: Color32 = Color32::from_rgb(48, 57, 67);
pub const PANEL_BORDER: Color32 = Color32::from_rgb(22, 26, 31);
/// Interactive control outlines: at least 3:1 against the panels and the track.
pub const CONTROL_BORDER: Color32 = Color32::from_rgb(168, 174, 182);
pub const TRACK_BG: Color32 = Color32::from_rgb(12, 13, 15);
pub const CONTROL_BG: Color32 = Color32::from_rgb(40, 41, 46);
/// Lit upper edge of the black plastic knob cap.
pub const KNOB_CAP: Color32 = Color32::from_rgb(52, 54, 60);
/// Unlit scale segments around a knob.
pub const SCALE_DIM: Color32 = Color32::from_rgb(40, 47, 55);

/// VU meter: backlit cream face with black printing, red from 0 VU.
pub const VU_LAMP: Color32 = Color32::from_rgb(248, 234, 192);
pub const VU_FACE: Color32 = Color32::from_rgb(228, 208, 152);
pub const VU_VIGNETTE: Color32 = Color32::from_rgb(190, 162, 106);
pub const VU_FACE_EDGE: Color32 = Color32::from_rgb(52, 44, 32);
pub const VU_INK: Color32 = Color32::from_rgb(24, 22, 20);
pub const VU_RED: Color32 = Color32::from_rgb(160, 28, 22);

/// Amber lamp: the one saturated colour, used for lit and selected states.
pub const ACCENT: Color32 = Color32::from_rgb(255, 176, 64);
/// Green lamp for secondary states.
pub const LED_GREEN: Color32 = Color32::from_rgb(150, 236, 120);
pub const RED: Color32 = Color32::from_rgb(255, 84, 70);

/// Silkscreen ink.
pub const TEXT: Color32 = Color32::from_rgb(244, 244, 240);
pub const TEXT_DIM: Color32 = Color32::from_rgb(226, 229, 232);
/// Secondary text: at least 4.5:1 against PANEL_BG (the lightest surface).
pub const TEXT_MUTED: Color32 = Color32::from_rgb(212, 216, 221);

/// Spacing scale. Gaps, margins and insets use only these steps.
pub const S1: f32 = 4.0;
pub const S2: f32 = 8.0;
pub const S3: f32 = 12.0;
pub const S4: f32 = 16.0;

/// Type scale, four sizes in all. Nothing smaller than FS_CAPTION for labels and values.
pub const FS_CAPTION: f32 = 12.0;
pub const FS_LABEL: f32 = 13.0;
pub const FS_VALUE: f32 = 16.0;
/// The lit channel count.
pub const FS_LAMP: f32 = 30.0;

/// Knob cap tops per model, coded by function: (level, amount, aux).
/// Neve and SSL follow their desks (Neve red/blue, SSL Bus+ black and orange, API blue anodised,
/// Dangerous brushed silver). Harrison's colours are a design choice: no source was found.
pub fn caps(model: crate::Model) -> (Color32, Color32, Color32) {
    use crate::Model::*;
    let steel = Color32::from_rgb(98, 102, 110);
    match model {
        Neutral | Neve => (Color32::from_rgb(196, 58, 50), Color32::from_rgb(52, 104, 190), steel),
        Ssl => (Color32::from_rgb(206, 112, 40), Color32::from_rgb(30, 31, 34), steel),
        Api => (Color32::from_rgb(196, 58, 50), Color32::from_rgb(40, 92, 210), Color32::from_rgb(168, 172, 180)),
        Harrison => (Color32::from_rgb(208, 172, 60), Color32::from_rgb(70, 140, 95), steel),
        Dangerous => (Color32::from_rgb(172, 176, 184), Color32::from_rgb(172, 176, 184), Color32::from_rgb(60, 62, 66)),
    }
}

/// Smallest hit height for any control.
pub const HIT: f32 = 32.0;

pub fn font_silk(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("silk".into()))
}

pub fn font_silk_bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("silk_bold".into()))
}

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    for (name, bytes) in [
        ("inter", &include_bytes!("../../assets/fonts/Inter-Medium.ttf")[..]),
        ("jbmono", &include_bytes!("../../assets/fonts/JetBrainsMono-Medium.ttf")[..]),
        ("silk", &include_bytes!("../../assets/fonts/BarlowCondensed-SemiBold.ttf")[..]),
        ("silk_bold", &include_bytes!("../../assets/fonts/BarlowCondensed-Bold.ttf")[..]),
    ] {
        fonts.font_data.insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
    }
    fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "inter".to_owned());
    fonts.families.entry(FontFamily::Monospace).or_default().insert(0, "jbmono".to_owned());
    fonts.families.insert(FontFamily::Name("silk".into()), vec!["silk".to_owned(), "inter".to_owned()]);
    fonts.families.insert(FontFamily::Name("silk_bold".into()), vec!["silk_bold".to_owned(), "silk".to_owned()]);
    ctx.set_fonts(fonts);
}

pub fn apply(ctx: &egui::Context) {
    install_fonts(ctx);
    let mut style = (*ctx.style()).clone();
    let mut v = Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = BG;
    v.extreme_bg_color = TRACK_BG;
    v.override_text_color = Some(TEXT);
    v.widgets.noninteractive.bg_fill = PANEL_BG;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, PANEL_BORDER);
    v.widgets.inactive.bg_fill = CONTROL_BG;
    v.widgets.inactive.weak_bg_fill = CONTROL_BG;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, CONTROL_BORDER);
    v.widgets.inactive.corner_radius = CornerRadius::same(4);
    v.widgets.hovered.bg_fill = Color32::from_rgb(54, 56, 62);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(54, 56, 62);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, TEXT_DIM);
    v.widgets.hovered.corner_radius = CornerRadius::same(4);
    v.widgets.active.bg_fill = Color32::from_rgb(64, 66, 72);
    v.widgets.active.weak_bg_fill = Color32::from_rgb(64, 66, 72);
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    v.widgets.active.corner_radius = CornerRadius::same(4);
    v.selection.stroke = Stroke::new(2.0_f32, TEXT);
    style.visuals = v;
    style.text_styles = [
        (TextStyle::Small, font_silk(FS_CAPTION)),
        (TextStyle::Body, font_silk(FS_LABEL)),
        (TextStyle::Button, font_silk(FS_LABEL)),
        (TextStyle::Monospace, FontId::monospace(FS_LABEL)),
        (TextStyle::Heading, font_silk_bold(FS_VALUE)),
    ]
    .into();
    style.spacing.item_spacing = egui::vec2(S2, S1);
    style.spacing.button_padding = egui::vec2(S2, S1);
    ctx.set_style(style);
}

pub fn subpanel_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(SUBPANEL_BG)
        .stroke(Stroke::new(1.0_f32, PANEL_BORDER))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(Margin::symmetric(S2 as i8, S1 as i8))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lin(c: u8) -> f64 {
        let s = c as f64 / 255.0;
        if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
    }

    fn lum(c: Color32) -> f64 {
        0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
    }

    fn contrast(a: Color32, b: Color32) -> f64 {
        let (x, y) = (lum(a), lum(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    /// The rubric's hard gates: 4.5:1 text, 3:1 control edges.
    #[test]
    fn palette_meets_contrast_gates() {
        for text in [TEXT, TEXT_DIM, TEXT_MUTED] {
            assert!(contrast(text, PANEL_BG) >= 4.5, "{text:?} on panel");
            assert!(contrast(text, SUBPANEL_BG) >= 4.5, "{text:?} on subpanel");
            assert!(contrast(text, TRACK_BG) >= 4.5, "{text:?} on track");
        }
        assert!(contrast(CONTROL_BORDER, PANEL_BG) >= 3.0, "control border on panel");
        assert!(contrast(CONTROL_BORDER, SUBPANEL_BG) >= 3.0, "control border on subpanel");
        assert!(contrast(CONTROL_BORDER, TRACK_BG) >= 3.0, "control border on track");
        assert!(contrast(VU_INK, VU_FACE) >= 4.5, "vu ink on face");
        assert!(contrast(VU_RED, VU_FACE) >= 4.5, "vu red on face");
        assert!(contrast(ACCENT, PANEL_BG) >= 4.5, "accent on panel");
        assert!(contrast(ACCENT, TRACK_BG) >= 4.5, "accent on track");
    }
}
