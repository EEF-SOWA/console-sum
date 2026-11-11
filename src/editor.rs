use std::sync::Arc;

use nih_plug::prelude::{Editor, Param, ParamSetter};
use nih_plug_egui::{create_egui_editor, egui, widgets::ParamSlider};

use super::ConsoleSumParams;

pub fn create(params: Arc<ConsoleSumParams>) -> Option<Box<dyn Editor>> {
    let state = params.editor_state.clone();
    create_egui_editor(
        state,
        (),
        |_ctx, _state| {},
        move |ctx, setter, _state| {
            egui::CentralPanel::default().show(ctx, |ui| {
                // Front panel: what the insert-and-roll workflow needs, Mode first.
                ui.add(ParamSlider::for_param(&params.mode, setter));
                ui.add(ParamSlider::for_param(&params.summing, setter));
                ui.add(ParamSlider::for_param(&params.drive, setter));
                ui.add(ParamSlider::for_param(&params.channels, setter));
                ui.add(ParamSlider::for_param(&params.trim, setter));

                ui.horizontal(|ui| {
                    if ui.button("Random").clicked() {
                        set(setter, &params.seed, (params.seed.value() + 1) % 65536);
                    }
                    ui.label(format!("Unit #{}", params.seed.value()));
                    // Bus starting points. They leave Summing alone: it has to match the channels.
                    if ui.button("4K").clicked() {
                        set(setter, &params.drive, 0.35);
                        set(setter, &params.channels, 32);
                    }
                    if ui.button("80").clicked() {
                        set(setter, &params.drive, 0.55);
                        set(setter, &params.channels, 24);
                    }
                });

                egui::CollapsingHeader::new("Advanced").show(ui, |ui| {
                    ui.add(ParamSlider::for_param(&params.bleed, setter));
                    ui.add(ParamSlider::for_param(&params.load_amt, setter));
                    ui.label(
                        egui::RichText::new(
                            "Bleed and Load read the sidechain: route another bus into it. \
                             Only the Bus instance uses them.",
                        )
                        .small()
                        .weak(),
                    );
                });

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
