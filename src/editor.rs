use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use nih_plug::prelude::{Editor, Param, ParamSetter};
use nih_plug_egui::{create_egui_editor, egui, widgets::ParamSlider};

use super::{ConsoleSumParams, Mode};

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
            let lit = last_clip.map_or(false, |t| t.elapsed() < CLIP_HOLD);
            // The audio thread cannot wake the UI, so poll while the LED may change.
            ctx.request_repaint_after(Duration::from_millis(100));

            let bus = params.mode.value() == Mode::Bus;
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.add(ParamSlider::for_param(&params.mode, setter));
                ui.add(ParamSlider::for_param(&params.summing, setter));
                // Drive, Channels, Bleed and Load only exist on the bus path.
                if bus {
                    ui.add(ParamSlider::for_param(&params.drive, setter));
                    ui.add(ParamSlider::for_param(&params.channels, setter));
                }
                ui.add(ParamSlider::for_param(&params.trim, setter));

                ui.horizontal(|ui| {
                    if ui.button("Random").clicked() {
                        set(setter, &params.seed, (params.seed.value() + 1) % 65536);
                    }
                    ui.label(format!("Unit #{}", params.seed.value()));
                    if bus {
                        // Starting points. They leave Summing alone: it has to match the channels.
                        if ui.button("4K").clicked() {
                            set(setter, &params.drive, 0.35);
                            set(setter, &params.channels, 32);
                        }
                        if ui.button("80").clicked() {
                            set(setter, &params.drive, 0.55);
                            set(setter, &params.channels, 24);
                        }
                        let color = if lit {
                            egui::Color32::from_rgb(230, 50, 50)
                        } else {
                            egui::Color32::from_gray(70)
                        };
                        ui.label(egui::RichText::new("●").color(color))
                            .on_hover_text("Bus input is hitting the soft clamp: lower the channel levels");
                        ui.label("Clip");
                    }
                });

                if bus {
                    egui::CollapsingHeader::new("Advanced").show(ui, |ui| {
                        ui.add(ParamSlider::for_param(&params.bleed, setter));
                        ui.add(ParamSlider::for_param(&params.load_amt, setter));
                        ui.label(
                            egui::RichText::new(
                                "Bleed and Load read the sidechain: route another bus into it.",
                            )
                            .small()
                            .weak(),
                        );
                    });
                }

                ui.label(
                    egui::RichText::new("Summing must match on the channel and bus instances.")
                        .small()
                        .weak(),
                );
            });
        },
    )
}

fn set<P: Param>(setter: &ParamSetter, param: &P, v: P::Plain) {
    // The gesture wrapper is what makes hosts record the change for undo and automation.
    setter.begin_set_parameter(param);
    setter.set_parameter(param, v);
    setter.end_set_parameter(param);
}
