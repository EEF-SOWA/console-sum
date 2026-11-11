mod dsp;
mod editor;
mod hysteresis;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use nih_plug::prelude::*;
use nih_plug_egui::EguiState;

use dsp::{BusFeed, Console, Mode as DspMode, Settings};

#[derive(Enum, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Channel,
    Bus,
}

impl From<Mode> for DspMode {
    fn from(m: Mode) -> Self {
        match m {
            Mode::Channel => DspMode::Channel,
            Mode::Bus => DspMode::Bus,
        }
    }
}

#[derive(Params)]
pub struct ConsoleSumParams {
    #[persist = "editor-state"]
    editor_state: Arc<EguiState>,

    #[id = "summing"]
    pub summing: FloatParam,
    #[id = "drive"]
    pub drive: FloatParam,
    #[id = "channels"]
    pub channels: IntParam,
    #[id = "seed"]
    pub seed: IntParam,
    #[id = "mode"]
    pub mode: EnumParam<Mode>,
    #[id = "trim"]
    pub trim: FloatParam,
    #[id = "bleed"]
    pub bleed: FloatParam,
    #[id = "load"]
    pub load_amt: FloatParam,
}

fn pct(v: f32) -> String {
    format!("{:.0} %", v * 100.0)
}

fn pct_arc() -> Arc<dyn Fn(f32) -> String + Send + Sync> {
    Arc::new(pct)
}

impl Default for ConsoleSumParams {
    fn default() -> Self {
        Self {
            editor_state: EguiState::from_size(420, 260),
            summing: FloatParam::new("Summing", 0.35, FloatRange::Linear { min: 0.0, max: 1.0 })
                // DSP quantizes to 1/32 so channel and bus agree; show the same steps.
                .with_step_size(1.0 / 32.0)
                .with_value_to_string(pct_arc()),
            drive: FloatParam::new("Drive", 0.30, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_value_to_string(pct_arc()),
            channels: IntParam::new("Channels", 16, IntRange::Linear { min: 1, max: 48 })
                .with_unit(" ch"),
            seed: IntParam::new("Random", 0, IntRange::Linear { min: 0, max: 65535 }),
            mode: EnumParam::new("Mode", Mode::Channel),
            trim: FloatParam::new("Output", 0.0, FloatRange::Linear { min: -12.0, max: 12.0 })
                .with_unit(" dB")
                .with_smoother(SmoothingStyle::Linear(20.0)),
            bleed: FloatParam::new("Bleed", 0.0, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_value_to_string(pct_arc()),
            load_amt: FloatParam::new("Load", 0.0, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_value_to_string(pct_arc()),
        }
    }
}

pub struct ConsoleSum {
    params: Arc<ConsoleSumParams>,
    dsp: Console,
    /// Bus input reached the clamp; the editor reads and clears it.
    clip: Arc<AtomicBool>,
}

impl Default for ConsoleSum {
    fn default() -> Self {
        Self {
            params: Arc::new(ConsoleSumParams::default()),
            dsp: Console::new(48000.0),
            clip: Arc::new(AtomicBool::new(false)),
        }
    }
}

impl Plugin for ConsoleSum {
    const NAME: &'static str = "Console Sum";
    const VENDOR: &'static str = "sungha";
    const URL: &'static str = "";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(2),
            main_output_channels: NonZeroU32::new(2),
            // Sidechain: route another bus here and Bleed pulls from it instead of from this
            // bus's own opposite channel.
            aux_input_ports: &[new_nonzero_u32(2)],
            ..AudioIOLayout::const_default()
        },
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(1),
            main_output_channels: NonZeroU32::new(1),
            aux_input_ports: &[new_nonzero_u32(1)],
            ..AudioIOLayout::const_default()
        },
    ];

    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        editor::create(self.params.clone(), self.clip.clone())
    }

    fn initialize(
        &mut self,
        _layout: &AudioIOLayout,
        buffer_config: &BufferConfig,
        _context: &mut impl InitContext<Self>,
    ) -> bool {
        self.dsp.set_sample_rate(buffer_config.sample_rate);
        true
    }

    fn reset(&mut self) {
        self.dsp.reset();
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        aux: &mut AuxiliaryBuffers,
        _context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        // shortcut: block-rate params, upgrade to per-sample smoothing if zipper noise shows up.
        self.dsp.set(Settings {
            summing: self.params.summing.value(),
            drive: self.params.drive.value(),
            channels: self.params.channels.value().max(1) as u32,
            seed: self.params.seed.value().max(0) as u64,
        });
        let mode = self.params.mode.value().into();

        let bleed = self.params.bleed.value();
        let load = self.params.load_amt.value();
        // Unrouted sidechains still hand us a buffer; it is all zeroes, so the test is on the knobs.
        let wanted = bleed > 0.0 || load > 0.0;
        let sc_l: &[f32] = match aux.inputs.first() {
            Some(b) if wanted => b.as_slice_immutable().first().map(|c| &c[..]).unwrap_or(&[]),
            _ => &[],
        };
        let sc_r: &[f32] = match aux.inputs.first() {
            Some(b) if wanted => {
                let ch = b.as_slice_immutable();
                if ch.len() > 1 {
                    &ch[1][..]
                } else {
                    sc_l
                }
            }
            _ => &[],
        };
        let feed = BusFeed {
            bleed,
            load,
            sc: if sc_l.is_empty() { None } else { Some((sc_l, sc_r)) },
        };

        let slices = buffer.as_slice();
        if slices.is_empty() {
            return ProcessStatus::Normal;
        }
        let frames = slices[0].len();
        if slices.len() == 1 {
            let empty: &mut [f32] = &mut [];
            self.dsp.process_sc(mode, slices[0], empty, feed);
        } else {
            let (l, r) = slices.split_at_mut(1);
            self.dsp.process_sc(mode, l[0], r[0], feed);
        }

        if self.dsp.take_clip() {
            self.clip.store(true, Ordering::Relaxed);
        }

        // Output trim last, so it also absorbs the level a preset changed.
        for i in 0..frames {
            let g = util::db_to_gain(self.params.trim.smoothed.next());
            for ch in slices.iter_mut() {
                ch[i] *= g;
            }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for ConsoleSum {
    const CLAP_ID: &'static str = "com.sungha.console-sum";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Analog console summing");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Stereo];
}

impl Vst3Plugin for ConsoleSum {
    const VST3_CLASS_ID: [u8; 16] = *b"ConsoleSumSungha";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Fx, Vst3SubCategory::Stereo];
}

nih_export_clap!(ConsoleSum);
nih_export_vst3!(ConsoleSum);
