use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use nih_plug::prelude::{BoolParam, Editor, Param, ParamSetter};
use nih_plug_egui::{create_egui_editor, egui, widgets::ParamSlider};

use super::{link, ConsoleSumParams, Mode};

/// How long the clip LED stays lit after the last hit, so a single peak is visible.
const CLIP_HOLD: Duration = Duration::from_millis(600);

pub fn create(params: Arc<ConsoleSumParams>, clip: Arc<AtomicBool>) -> Option<Box<dyn Editor>> {
    let state = params.editor_state.clone();
    create_egui_editor(
        state,
        None::<Instant>,
        |_ctx, _state| {},
        move |ctx, setter, last_clip| {
            if clip.swap(false, Ordering::Relaxed) {
                *last_clip = Some(Instant::now());
            }
            let lit = last_clip.is_some_and(|t| t.elapsed() < CLIP_HOLD);
            // The audio thread cannot wake the UI, so poll for the LED and the linked values.
            ctx.request_repaint_after(Duration::from_millis(100));

            // Show the linked Summing on the slider too; the DSP already follows it.
            if params.link.value() {
                if let Some(step) = link::SHARED.step() {
                    if link::step_of(params.summing.value()) != step {
                        set(setter, &params.summing, step as f32 / link::STEPS as f32);
                    }
                }
            }

            let bus = params.mode.value() == Mode::Bus;
            egui::CentralPanel::default().show(ctx, |ui| {
                // Scrolls instead of clipping if a mode shows more than the window fits.
                egui::ScrollArea::vertical().show(ui, |ui| {
                ui.add(ParamSlider::for_param(&params.mode, setter));
                ui.add(ParamSlider::for_param(&params.summing, setter));
                ui.horizontal(|ui| {
                    toggle(ui, setter, &params.link, "Link Summing");
                    toggle(ui, setter, &params.clean, "Clean");
                });

                if bus {
                    ui.add(ParamSlider::for_param(&params.drive, setter));
                    let live = link::SHARED.channels();
                    ui.horizontal(|ui| {
                        if params.auto_ch.value() && live > 0 {
                            ui.label(format!("Channels: {live} ch (counted)"));
                        } else {
                            ui.add(ParamSlider::for_param(&params.channels, setter));
                        }
                        toggle(ui, setter, &params.auto_ch, "Auto");
                    });
                    ui.add(ParamSlider::for_param(&params.trim, setter));
                } else {
                    ui.add(ParamSlider::for_param(&params.fader, setter));
                }

                ui.horizontal(|ui| {
                    if ui.button("Random").clicked() {
                        set(setter, &params.seed, (params.seed.value() + 1) % 65536);
                    }
                    ui.label(format!("Unit #{}", params.seed.value()));
                    if bus {
                        // Starting points. They leave Summing alone: it has to match the channels.
                        if ui.button("Light").clicked() {
                            set(setter, &params.drive, 0.35);
                            set(setter, &params.channels, 32);
                        }
                        if ui.button("Heavy").clicked() {
                            set(setter, &params.drive, 0.55);
                            set(setter, &params.channels, 24);
                        }
                        let color = if lit {
                            egui::Color32::from_rgb(230, 50, 50)
                        } else {
                            egui::Color32::from_gray(70)
                        };
                        ui.label(egui::RichText::new("●").color(color)).on_hover_text(
                            "Bus input is hitting the soft clamp: lower the channel levels",
                        );
                        ui.label("Clip");
                    }
                });

                if bus {
                    egui::CollapsingHeader::new("Advanced").show(ui, |ui| {
                        ui.add(ParamSlider::for_param(&params.bleed, setter));
                        ui.add(ParamSlider::for_param(&params.load_amt, setter));
                        ui.label(
                            egui::RichText::new(
                                "Sidechain 1 feeds Bleed and Load; sidechain 2 only adds to Load.",
                            )
                            .small()
                            .weak(),
                        );
                    });
                } else {
                    ui.label(
                        egui::RichText::new("Keep the DAW fader at unity and mix with Fader.")
                            .small()
                            .weak(),
                    );
                }
                });
            });
        },
    )
}

fn toggle(ui: &mut egui::Ui, setter: &ParamSetter, param: &BoolParam, label: &str) {
    let mut on = param.value();
    if ui.checkbox(&mut on, label).changed() {
        set(setter, param, on);
    }
}

fn set<P: Param>(setter: &ParamSetter, param: &P, v: P::Plain) {
    // The gesture wrapper is what makes hosts record the change for undo and automation.
    setter.begin_set_parameter(param);
    setter.set_parameter(param, v);
    setter.end_set_parameter(param);
}
