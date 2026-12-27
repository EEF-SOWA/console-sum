#[cfg(test)]
mod render;
mod theme;
mod widgets;

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use nih_plug::prelude::{Editor, Param};
use nih_plug_egui::{create_egui_editor, egui, resizable_window::ResizableWindow};

use super::{link, publish_summing, ConsoleSumParams, Mode};
use widgets::{KnobOptions, KnobSize};

/// How long the clip LED stays lit after the last hit, so a single peak is visible.
const CLIP_HOLD: Duration = Duration::from_millis(600);
const PEAK_DECAY_TAU: f32 = 0.25;
/// Readout smoothing under the meter: 300 ms rise, 1 s fall.
const VU_RISE: f32 = 0.3;
const VU_FALL: f32 = 1.0;
/// Needle movement: a damped spring that reaches a step in 300 ms and overshoots about 1.3 %,
/// inside the 1 to 1.5 % the VU standard allows.
const NEEDLE_W: f32 = 14.3;
const NEEDLE_ZETA: f32 = 0.81;
/// Height of the bottom nameplate strip.
const PLATE_H: f32 = 32.0;
/// Meter heights. The taller Channel meter fills the row the console bank takes on the bus, so the
/// main knobs stay put when the mode changes.
const VU_H_BUS: f32 = 116.0;
const VU_H_CHANNEL: f32 = VU_H_BUS + theme::S2 + theme::HIT;
/// How far controls fade while Clean takes them out of the signal path. They stay editable.
const INERT: f32 = 0.45;
/// Set by the standalone binary before it starts.
pub static STANDALONE: AtomicBool = AtomicBool::new(false);
/// Smallest window the corner drag can shrink to (the body scrolls vertically).
const MIN_SIZE: (f32, f32) = (384.0, 360.0);

pub struct EditorState {
    last_clip: Option<Instant>,
    peak_hold: f32,
    ch_vu: f32,
    bus_vu: f32,
    /// Needle position and velocity on the 0..1 scale.
    needle: (f32, f32),
    last_frame: Instant,
    chassis_tex: Option<egui::TextureHandle>,
}

impl Default for EditorState {
    fn default() -> Self {
        Self {
            last_clip: None,
            peak_hold: 0.0,
            ch_vu: 0.0,
            bus_vu: 0.0,
            needle: (0.0, 0.0),
            last_frame: Instant::now(),
            chassis_tex: None,
        }
    }
}

/// One-pole toward the target with different attack and release times.
pub(crate) fn vu_step(prev: f32, target: f32, dt: f32) -> f32 {
    let tau = if target > prev { VU_RISE } else { VU_FALL };
    prev + (target - prev) * (1.0 - (-dt / tau).exp())
}

/// Moves the needle toward `target` like a meter movement: mass on a damped spring.
pub(crate) fn needle_step((mut pos, mut vel): (f32, f32), target: f32, dt: f32) -> (f32, f32) {
    // Small fixed steps keep the integration stable when a frame is late.
    let n = (dt / 0.002).ceil().max(1.0);
    let h = dt / n;
    for _ in 0..n as u32 {
        vel += (NEEDLE_W * NEEDLE_W * (target - pos) - 2.0 * NEEDLE_ZETA * NEEDLE_W * vel) * h;
        pos += vel * h;
    }
    (pos, vel)
}

pub fn create(
    params: Arc<ConsoleSumParams>,
    clip: Arc<AtomicBool>,
    bus_peak: Arc<AtomicU32>,
    channel_rms: Arc<AtomicU32>,
    bus_rms: Arc<AtomicU32>,
) -> Option<Box<dyn Editor>> {
    let state = params.editor_state.clone();
    create_egui_editor(
        state.clone(),
        EditorState::default(),
        |ctx, _state| theme::apply(ctx),
        move |ctx, setter, ui_state| {
            let clipped = clip.swap(false, Ordering::Relaxed);
            let raw_peak = f32::from_bits(bus_peak.swap(0, Ordering::Relaxed));
            let ch_rms = f32::from_bits(channel_rms.load(Ordering::Relaxed));
            let bus_rms = f32::from_bits(bus_rms.load(Ordering::Relaxed));
            let bus = params.mode.value() == Mode::Bus;
            let lit = update_meter(ui_state, clipped, raw_peak, ch_rms, bus_rms, bus, Instant::now());
            let draw = |ui: &mut egui::Ui| draw_panel(ui, setter, &params, ui_state, lit);
            // The baseview standalone window ignores the resize request: a corner drag there
            // moves the mouse and nothing else. Only hosts get the corner.
            if STANDALONE.load(Ordering::Relaxed) {
                egui::CentralPanel::default().frame(egui::Frame::new().fill(theme::BG)).show(ctx, draw);
            } else {
                ResizableWindow::new("console-sum-resize")
                    .min_size(egui::vec2(MIN_SIZE.0, MIN_SIZE.1))
                    .show(ctx, &state, draw);
            }
        },
    )
}

/// The whole front panel, apart from its window, so the tests can draw it without one. Returns how
/// many pixels of content do not fit and need scrolling.
fn draw_panel(
    ui: &mut egui::Ui,
    setter: &nih_plug::prelude::ParamSetter,
    params: &ConsoleSumParams,
    ui_state: &mut EditorState,
    lit: bool,
) -> f32 {
    let bus = params.mode.value() == Mode::Bus;
    let tex = ui_state.chassis_tex.get_or_insert_with(|| widgets::bake_chassis_texture(ui.ctx()));
    let chassis = ui.max_rect().shrink(8.0);
    widgets::draw_chassis(ui.painter(), chassis, tex);
    let plate = egui::Rect::from_min_max(
        egui::pos2(chassis.left(), chassis.bottom() - PLATE_H),
        chassis.right_bottom(),
    );
    widgets::draw_bottom_plate(ui.painter(), plate, plate_tag(bus));
    let body = egui::Rect::from_min_max(
        chassis.left_top() + egui::vec2(theme::S3, theme::S2),
        egui::pos2(chassis.right() - theme::S3, plate.top() - theme::S2),
    );

    ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
        let area = egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(theme::S2, 0.0);
            draw_header(ui, setter, params);
            ui.add_space(theme::S2);

            let (vu, vu_h) = if bus { (ui_state.bus_vu, VU_H_BUS) } else { (ui_state.ch_vu, VU_H_CHANNEL) };
            widgets::analog_vu_meter(ui, vu_h, ui_state.needle.0, vu, ui_state.peak_hold, lit, bus);
            ui.add_space(theme::S2);

            if bus {
                inert_when(ui, params.clean.value(), |ui| widgets::model_bank(ui, setter, &params.model));
                ui.add_space(theme::S2);
            }
            draw_hero_knobs(ui, setter, params, bus);
            ui.add_space(theme::S2);

            if bus {
                draw_bus_presets(ui, setter, params);
                ui.add_space(theme::S2);
                draw_bus_utilities(ui, setter, params);
            } else {
                draw_channel_guide(ui);
            }
            // The switch bay sits on the bottom edge of the panel in both modes.
            ui.add_space((ui.available_height() - theme::HIT).max(theme::S2));

            draw_bottom_bay(ui, setter, params);
        });
        area.content_size.y - area.inner_rect.height()
    })
    .inner
}

/// Fades controls that Clean takes out of the signal path.
fn inert_when<R>(ui: &mut egui::Ui, clean: bool, body: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.scope(|ui| {
        if clean {
            ui.multiply_opacity(INERT);
        }
        body(ui)
    })
    .inner
}

fn draw_header(ui: &mut egui::Ui, setter: &nih_plug::prelude::ParamSetter, params: &ConsoleSumParams) {
    let row = egui::vec2(ui.available_width(), theme::HIT + 2.0);
    ui.allocate_ui_with_layout(row, egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.add_space(theme::S3);
        widgets::segmented_mode(ui, setter, &params.mode);
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.add_space(theme::S3);
            let (text, on) = link_status(link::SHARED.channels(), params.clean.value());
            widgets::status_lamp(ui, &text, on);
        });
    });
}

/// Header status: what this instance is linked to, or that only the cubic pair is running.
pub(crate) fn link_status(channels: u32, clean: bool) -> (String, bool) {
    match (clean, channels) {
        (true, _) => (String::from("CLEAN: PAIR ONLY"), true),
        (_, 0) => (String::from("NO CHANNELS LINKED"), false),
        (_, 1) => (String::from("1 CHANNEL LINKED"), true),
        (_, n) => (format!("{n} CHANNELS LINKED"), true),
    }
}

fn plate_tag(bus: bool) -> &'static str {
    if bus { "EON AUDIO · MIX BUS" } else { "EON AUDIO · CHANNEL" }
}

fn draw_hero_knobs(
    ui: &mut egui::Ui,
    setter: &nih_plug::prelude::ParamSetter,
    params: &ConsoleSumParams,
    bus: bool,
) {
    let (level_cap, amount_cap, _) = theme::caps(params.model.value());
    let (eff_summing, remote_diff) = effective_summing(params.summing.value(), link::SHARED.step());
    let summing_str = params.summing.normalized_value_to_string(eff_summing, false);
    let badge = Some((if remote_diff { "SYNC" } else { "LINK" }, theme::LED_GREEN));

    let avail = ui.available_width();
    let gap = theme::S3;
    let (hero_w, side_w) = hero_columns(avail, gap);

    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        if bus {
            inert_when(ui, params.clean.value(), |ui| {
                widgets::rotary_knob(
                    ui,
                    setter,
                    &params.drive,
                    KnobOptions {
                        label: "DRIVE",
                        badge: None,
                        accent: theme::ACCENT,
                        cap: amount_cap,
                        size: KnobSize::Hero,
                        bipolar: false,
                        unity_norm: None,
                        enabled: true,
                        override_norm: None,
                        override_text: None,
                    },
                    hero_w,
                    |_| {},
                );
            });
        } else {
            widgets::rotary_knob(
                ui,
                setter,
                &params.fader,
                KnobOptions {
                    label: "FADER",
                    badge: None,
                    accent: theme::ACCENT,
                    cap: level_cap,
                    size: KnobSize::Hero,
                    bipolar: false,
                    unity_norm: Some(params.fader.preview_normalized(0.0)),
                    enabled: true,
                    override_norm: None,
                    override_text: None,
                },
                hero_w,
                |_| {},
            );
        }
        ui.add_space(gap);
        widgets::rotary_knob(
            ui,
            setter,
            &params.summing,
            KnobOptions {
                label: "SUMMING",
                badge,
                accent: theme::LED_GREEN,
                cap: amount_cap,
                size: KnobSize::Standard,
                bipolar: false,
                unity_norm: None,
                enabled: true,
                override_norm: remote_diff.then_some(eff_summing),
                override_text: remote_diff.then_some(summing_str.as_str()),
            },
            side_w,
            |new_plain| publish_summing(params, link::step_of(new_plain)),
        );
    });
}

/// Widths of the main knob's column and the Summing column next to it.
pub(crate) fn hero_columns(avail: f32, gap: f32) -> (f32, f32) {
    let side = ((avail - gap) * 0.41).floor();
    (avail - gap - side, side)
}

/// Subpanel card with the well bevel drawn around its laid-out rect.
fn subpanel(ui: &mut egui::Ui, body: impl FnOnce(&mut egui::Ui)) {
    let r = theme::subpanel_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        body(ui);
    });
    widgets::draw_well_bevel(ui.painter(), r.response.rect, 4.0);
}

/// Channel mode's lower card: how many instances are linked, and how to stage the gain.
fn draw_channel_guide(ui: &mut egui::Ui) {
    // Fills the space down to the switch bay, less the card's own margins and border.
    let h = (ui.available_height() - theme::HIT - theme::S2 - 2.0 * theme::S1 - 2.0).max(92.0);
    subpanel(ui, |ui| {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = theme::S4;
            widgets::link_count(ui, link::SHARED.channels(), h);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = theme::S2;
                ui.add_space(theme::S3);
                for (line, font, color) in [
                    ("GAIN STAGING", theme::font_silk_bold(theme::FS_LABEL), theme::TEXT),
                    ("INSERT BEFORE THE DAW FADER", theme::font_silk(theme::FS_LABEL), theme::TEXT_MUTED),
                    ("KEEP THE DAW FADER AT 0 dB", theme::font_silk(theme::FS_LABEL), theme::TEXT_MUTED),
                    ("AIM FOR PEAKS NEAR 0 VU", theme::font_silk(theme::FS_LABEL), theme::TEXT_MUTED),
                ] {
                    ui.label(egui::RichText::new(line).font(font).color(color));
                }
            });
        });
    });
}

fn draw_bus_presets(
    ui: &mut egui::Ui,
    setter: &nih_plug::prelude::ParamSetter,
    params: &ConsoleSumParams,
) {
    let (hero_w, _) = hero_columns(ui.available_width(), theme::S3);
    let chip_w = ((hero_w - 2.0 * theme::S1) / 3.0).floor();
    let clean = params.clean.value();
    ui.horizontal(|ui| {
        if clean {
            ui.multiply_opacity(INERT);
        }
        ui.spacing_mut().item_spacing.x = theme::S1;
        for (label, drive, channels) in [("ZERO", 0.0, 0), ("LIGHT", 0.35, 32), ("HEAVY", 0.55, 24)]
        {
            let on = (params.drive.value() - drive).abs() < 1e-3;
            if widgets::chip(ui, label, on, theme::ACCENT, chip_w).clicked() {
                widgets::set(setter, &params.drive, drive);
                if channels > 0 {
                    widgets::set(setter, &params.channels, channels);
                }
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            widgets::pill_toggle(ui, setter, &params.auto_ch, "AUTO CH", theme::LED_GREEN);
        });
    });
}

fn draw_bus_utilities(
    ui: &mut egui::Ui,
    setter: &nih_plug::prelude::ParamSetter,
    params: &ConsoleSumParams,
) {
    let (level_cap, _, aux_cap) = theme::caps(params.model.value());
    let live = link::SHARED.channels();
    let auto_active = params.auto_ch.value() && live > 0;
    let live_clamped = live.clamp(1, 48) as i32;
    let ch_badge = if auto_active {
        Some(("AUTO", theme::LED_GREEN))
    } else if params.auto_ch.value() {
        Some(("IDLE", theme::TEXT_MUTED))
    } else {
        Some(("SET", theme::TEXT_MUTED))
    };
    let clean = params.clean.value();

    subpanel(ui, |ui| {
        let avail = ui.available_width();
        let gap = theme::S2;
        let util_w = ((avail - 3.0 * gap) / 4.0).floor();

        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            inert_when(ui, clean, |ui| {
                widgets::led_channel_panel(
                    ui,
                    setter,
                    &params.channels,
                    KnobOptions {
                        label: "CHANNELS",
                        badge: ch_badge,
                        accent: if auto_active { theme::LED_GREEN } else { theme::ACCENT },
                        cap: aux_cap,
                        size: KnobSize::Utility,
                        bipolar: false,
                        unity_norm: None,
                        enabled: !auto_active,
                        override_norm: None,
                        override_text: None,
                    },
                    if auto_active { live_clamped } else { params.channels.value() },
                    util_w,
                );
            });
            ui.add_space(gap);
            widgets::rotary_knob(
                ui,
                setter,
                &params.trim,
                KnobOptions {
                    label: "OUTPUT",
                    badge: None,
                    accent: theme::ACCENT,
                    cap: level_cap,
                    size: KnobSize::Utility,
                    bipolar: true,
                    unity_norm: None,
                    enabled: true,
                    override_norm: None,
                    override_text: None,
                },
                util_w,
                |_| {},
            );
            ui.add_space(gap);
            inert_when(ui, clean, |ui| {
                widgets::rotary_knob(
                    ui,
                    setter,
                    &params.bleed,
                    KnobOptions {
                        label: "BLEED",
                        badge: None,
                        accent: theme::ACCENT,
                        cap: aux_cap,
                        size: KnobSize::Utility,
                        bipolar: false,
                        unity_norm: None,
                        enabled: true,
                        override_norm: None,
                        override_text: None,
                    },
                    util_w,
                    |_| {},
                );
            });
            ui.add_space(gap);
            inert_when(ui, clean, |ui| {
                widgets::rotary_knob(
                    ui,
                    setter,
                    &params.load_amt,
                    KnobOptions {
                        label: "LOAD",
                        badge: None,
                        accent: theme::ACCENT,
                        cap: aux_cap,
                        size: KnobSize::Utility,
                        bipolar: false,
                        unity_norm: None,
                        enabled: true,
                        override_norm: None,
                        override_text: None,
                    },
                    util_w,
                    |_| {},
                );
            });
        });
    });
}

fn draw_bottom_bay(
    ui: &mut egui::Ui,
    setter: &nih_plug::prelude::ParamSetter,
    params: &ConsoleSumParams,
) {
    let seed = params.seed.value();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = theme::S1;
        widgets::pill_toggle(ui, setter, &params.clean, "CLEAN", theme::LED_GREEN)
            .on_hover_text("Cubic pair only: no transformer, EQ tolerance, crosstalk or noise");

        // Which console unit this instance is: a stepper, like a channel-number selector.
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            // Clean skips this unit's tolerances too.
            if params.clean.value() {
                ui.multiply_opacity(INERT);
            }
            if widgets::chip(ui, "RND", false, theme::ACCENT, 44.0)
                .on_hover_text("Pick a random unit: slightly different EQ, gain, harmonics and noise")
                .clicked()
            {
                widgets::set(setter, &params.seed, random_seed());
            }
            if widgets::chip(ui, ">", false, theme::ACCENT, 32.0).on_hover_text("Next unit").clicked() {
                widgets::set(setter, &params.seed, next_seed(seed, 1));
            }
            let unit = if seed == 0 {
                String::from("CAL")
            } else if seed < UNITS {
                format!("{seed:02}")
            } else {
                seed.to_string()
            };
            if widgets::chip(ui, &unit, seed == 0, theme::LED_GREEN, 40.0)
                .on_hover_text("This instance's console unit. Click to return to the calibrated unit (CAL)")
                .clicked()
                && seed != 0
            {
                widgets::set(setter, &params.seed, 0);
            }
            if widgets::chip(ui, "<", false, theme::ACCENT, 32.0).on_hover_text("Previous unit").clicked() {
                widgets::set(setter, &params.seed, next_seed(seed, -1));
            }
            ui.label(egui::RichText::new("UNIT").font(theme::font_silk(theme::FS_LABEL)).color(theme::TEXT_DIM));
        });
    });
}

pub(crate) fn update_meter(
    state: &mut EditorState,
    clipped: bool,
    raw_peak: f32,
    ch_rms: f32,
    bus_rms: f32,
    bus: bool,
    now: Instant,
) -> bool {
    let dt = now.saturating_duration_since(state.last_frame).as_secs_f32().min(0.5);
    state.last_frame = now;
    if clipped {
        state.last_clip = Some(now);
    }
    let decayed = state.peak_hold * (-dt / PEAK_DECAY_TAU).exp();
    state.peak_hold = decayed.max(raw_peak.max(0.0));
    state.ch_vu = vu_step(state.ch_vu, ch_rms.max(0.0), dt);
    state.bus_vu = vu_step(state.bus_vu, bus_rms.max(0.0), dt);
    let target = widgets::vu_needle_norm(if bus { bus_rms } else { ch_rms });
    state.needle = needle_step(state.needle, target, dt);
    state.last_clip.is_some_and(|t| now.saturating_duration_since(t) < CLIP_HOLD)
}

/// Effective Summing shown on the control without mutating the host parameter.
pub(crate) fn effective_summing(
    own_summing: f32,
    shared_step: Option<u8>,
) -> (f32, bool) {
    match shared_step {
        Some(step) => (step as f32 / link::STEPS as f32, link::step_of(own_summing) != step),
        None => (own_summing, false),
    }
}

/// Units shown on the panel: CAL (0) and 1..=99. The parameter itself still accepts 0..=65535.
const UNITS: i32 = 100;

pub(crate) fn next_seed(seed: i32, delta: i32) -> i32 {
    // Sessions saved before the unit display can hold seeds above 99; step those one by one
    // instead of jumping into the unit range.
    let stepped = seed + delta;
    if (0..UNITS).contains(&seed) {
        stepped.rem_euclid(UNITS)
    } else {
        stepped.clamp(0, 65535)
    }
}

/// Uniform seed for the RND button, so each roll lands on a different unit.
pub(crate) fn random_seed() -> i32 {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    let mut h = RandomState::new().build_hasher();
    h.write_u64(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0),
    );
    (h.finish() % (UNITS as u64 - 1)) as i32 + 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linked_summing_reads_shared_without_writing_own() {
        assert_eq!(effective_summing(0.35, Some(20)), (20.0 / 32.0, true));
        assert_eq!(effective_summing(0.35, Some(11)), (11.0 / 32.0, false));
        assert_eq!(effective_summing(0.35, None), (0.35, false));
    }

    #[test]
    fn header_status_names_the_link_and_clean() {
        assert_eq!(link_status(0, false), (String::from("NO CHANNELS LINKED"), false));
        assert_eq!(link_status(1, false), (String::from("1 CHANNEL LINKED"), true));
        assert_eq!(link_status(16, false), (String::from("16 CHANNELS LINKED"), true));
        // Clean wins: it changes what you hear, the count does not.
        assert_eq!(link_status(16, true), (String::from("CLEAN: PAIR ONLY"), true));
    }

    #[test]
    fn hero_columns_fill_the_row_and_favour_the_main_knob() {
        for avail in [344.0, 500.0, 801.0] {
            let (hero, side) = hero_columns(avail, 12.0);
            assert_eq!(hero + side + 12.0, avail);
            // 108 px readout plus the badge row's margins.
            assert!(hero > side * 1.3 && side >= 116.0, "{hero} / {side}");
        }
    }

    #[test]
    fn headroom_readout_maps_db_and_clip() {
        let (fill0, text0) = widgets::headroom_readout(0.0, false);
        assert_eq!((fill0, text0.as_str()), (0.0, "-- dB"));

        let (fill_half, text_half) = widgets::headroom_readout(0.5, false);
        assert!(fill_half > 0.8 && fill_half < 0.85, "fill={fill_half}");
        assert_eq!(text_half, "-6.0 dB");

        let (fill_clip, text_clip) = widgets::headroom_readout(0.2, true);
        assert_eq!((fill_clip, text_clip.as_str()), (1.0, "CLIP"));
    }

    #[test]
    fn vu_rises_faster_than_it_falls() {
        let up = vu_step(0.0, 0.5, 0.1) - 0.0;
        let start = 0.5;
        let down = start - vu_step(start, 0.0, 0.1);
        assert!(up > down * 2.0, "rise {up} vs fall {down}");
        assert!(vu_step(0.2, 0.2, 0.1) == 0.2);
    }

    #[test]
    fn meter_holds_clip_and_decays_peak() {
        let t0 = Instant::now();
        let mut s = EditorState {
            last_clip: None,
            peak_hold: 0.0,
            ch_vu: 0.0,
            bus_vu: 0.0,
            needle: (0.0, 0.0),
            last_frame: t0,
            chassis_tex: None,
        };
        assert!(update_meter(&mut s, true, 1.2, 0.0, 0.0, true, t0));
        assert!((s.peak_hold - 1.2).abs() < 1e-6);

        let t1 = t0 + Duration::from_millis(250);
        assert!(update_meter(&mut s, false, 0.0, 0.0, 0.0, true, t1));
        assert!(s.peak_hold < 0.5 && s.peak_hold > 0.4, "peak={}", s.peak_hold);

        let t2 = t0 + Duration::from_millis(650);
        assert!(!update_meter(&mut s, false, 0.0, 0.0, 0.0, true, t2));
    }

    #[test]
    fn needle_reaches_a_step_in_300_ms_with_a_small_overshoot() {
        let (mut n, mut peak, mut at_300) = ((0.0, 0.0), 0.0_f32, 0.0);
        for i in 1..=120 {
            n = needle_step(n, 1.0, 1.0 / 60.0);
            peak = peak.max(n.0);
            if i == 18 {
                at_300 = n.0;
            }
        }
        assert!(at_300 > 0.97, "at 300 ms: {at_300}");
        assert!(peak > 1.005 && peak < 1.02, "overshoot peak {peak}");
        assert!((n.0 - 1.0).abs() < 1e-3, "settled at {}", n.0);
    }

    #[test]
    fn seed_navigation_wraps_cleanly() {
        assert_eq!(next_seed(0, -1), 99);
        assert_eq!(next_seed(99, 1), 0);
        assert_eq!(next_seed(41, 1), 42);
        assert_eq!(next_seed(3586, 1), 3587);
        assert_eq!(next_seed(65535, 1), 65535);
    }

    #[test]
    fn random_seed_avoids_the_calibrated_unit() {
        for _ in 0..64 {
            assert!((1..=99).contains(&random_seed()));
        }
    }

    #[test]
    fn typed_values_follow_the_readout_unit() {
        assert_eq!(widgets::parse_typed("35 %", "42"), Some(0.42));
        assert_eq!(widgets::parse_typed("0.0 dB", "-3.5"), Some(-3.5));
        assert_eq!(widgets::parse_typed("0.0 dB", "1,5"), Some(1.5));
        assert_eq!(widgets::parse_typed("35 %", "abc"), None);
    }
}
