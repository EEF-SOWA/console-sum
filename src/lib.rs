mod dsp;
mod editor;
mod hysteresis;
mod link;

pub use editor::STANDALONE;

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;

use nih_plug::prelude::*;
use nih_plug_egui::EguiState;

use dsp::{BusFeed, Console, Mode as DspMode, Settings};
use link::SHARED;

#[derive(Enum, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Channel,
    Bus,
}

/// Console model on the bus side; the order is the index into `dsp::PROFILES`.
#[derive(Enum, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Model {
    Neutral,
    Neve,
    #[name = "SSL"]
    Ssl,
    #[name = "API"]
    Api,
    Harrison,
    Dangerous,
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
    #[id = "model"]
    pub model: EnumParam<Model>,
    #[id = "trim"]
    pub trim: FloatParam,
    #[id = "bleed"]
    pub bleed: FloatParam,
    #[id = "load"]
    pub load_amt: FloatParam,
    /// Bypasses everything except the cubic pair, so the single-channel null can be checked.
    #[id = "clean"]
    pub clean: BoolParam,
    /// Channel-mode level before the encoder. Keep the DAW fader at unity and mix with this.
    #[id = "fader"]
    pub fader: FloatParam,
    /// Unused: every instance now follows the shared Summing. Kept so saved sessions still load.
    #[id = "link"]
    pub link: BoolParam,
    /// Bus uses the number of live Channel instances instead of the Channels knob.
    #[id = "autoch"]
    pub auto_ch: BoolParam,
    /// Packed (stamp, step) of this instance's last Summing change; decides who wins on reload.
    #[persist = "link-state"]
    pub(crate) link_state: Arc<AtomicU64>,
}

/// RMS over every channel of a block, for the meters. A non-finite result reads as silence.
fn block_rms(slices: &[&mut [f32]]) -> f32 {
    let frames = slices.first().map_or(0, |ch| ch.len());
    let ms: f64 = slices.iter().flat_map(|ch| ch.iter()).map(|&x| (x as f64) * (x as f64)).sum();
    let rms = (ms / (frames * slices.len()) as f64).sqrt() as f32;
    if rms.is_finite() { rms } else { 0.0 }
}

fn pct(v: f32) -> String {
    format!("{:.0} %", v * 100.0)
}

fn pct_arc() -> Arc<dyn Fn(f32) -> String + Send + Sync> {
    Arc::new(pct)
}

type StringToValue = Arc<dyn Fn(&str) -> Option<f32> + Send + Sync>;

fn pct_parse(s: &str) -> Option<f32> {
    s.trim().trim_end_matches('%').trim().parse::<f32>().ok().map(|v| (v / 100.0).clamp(0.0, 1.0))
}

fn pct_parse_arc() -> StringToValue {
    Arc::new(pct_parse)
}

impl Default for ConsoleSumParams {
    fn default() -> Self {
        Self {
            editor_state: EguiState::from_size(384, 624),
            summing: FloatParam::new("Summing", 0.35, FloatRange::Linear { min: 0.0, max: 1.0 })
                // DSP quantizes to 1/32 so channel and bus agree; show the same steps.
                .with_step_size(1.0 / 32.0)
                .with_value_to_string(pct_arc())
                .with_string_to_value(pct_parse_arc()),
            drive: FloatParam::new("Drive", 0.30, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_value_to_string(pct_arc())
                .with_string_to_value(pct_parse_arc()),
            channels: IntParam::new("Channels", 16, IntRange::Linear { min: 1, max: 48 })
                .with_unit(" ch"),
            seed: IntParam::new("Random", 0, IntRange::Linear { min: 0, max: 65535 }),
            mode: EnumParam::new("Mode", Mode::Channel),
            model: EnumParam::new("Model", Model::Neutral),
            trim: FloatParam::new("Output", 0.0, FloatRange::Linear { min: -12.0, max: 12.0 })
                .with_unit(" dB")
                .with_smoother(SmoothingStyle::Linear(20.0)),
            bleed: FloatParam::new("Bleed", 0.0, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_value_to_string(pct_arc())
                .with_string_to_value(pct_parse_arc()),
            load_amt: FloatParam::new("Load", 0.0, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_value_to_string(pct_arc())
                .with_string_to_value(pct_parse_arc()),
            clean: BoolParam::new("Clean", false),
            fader: FloatParam::new("Fader", 0.0, FloatRange::Linear { min: -60.0, max: 12.0 })
                .with_unit(" dB")
                .with_smoother(SmoothingStyle::Linear(20.0)),
            link: BoolParam::new("Link", true).hide(),
            auto_ch: BoolParam::new("Auto", true),
            link_state: Arc::new(AtomicU64::new(0)),
        }
    }
}

pub(crate) fn publish_summing(params: &ConsoleSumParams, step: u8) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |d| d.as_millis() as u64);
    let packed = link::pack(now, step);
    params.link_state.store(packed, Ordering::Relaxed);
    SHARED.publish(packed);
}

pub struct ConsoleSum {
    params: Arc<ConsoleSumParams>,
    dsp: Console,
    /// Bus input reached the clamp; the editor reads and clears it.
    clip: Arc<AtomicBool>,
    /// Highest bus input peak / clamp threshold (`f32` bits); the editor reads and clears it.
    bus_peak: Arc<AtomicU32>,
    /// Pre-encode channel RMS (`f32` bits) for the 0 VU meter.
    channel_rms: Arc<AtomicU32>,
    /// Post-decode bus RMS (`f32` bits) for the 0 VU meter.
    bus_rms: Arc<AtomicU32>,
    /// This instance is counted in `SHARED.channels`.
    counted: bool,
    /// Own Summing step at the last block; `None` before the first one.
    last_step: Option<u8>,
    /// Running mean square for the meter, so short blocks do not make the needle jitter.
    meter_ms: f32,
}

impl ConsoleSum {
    fn set_counted(&mut self, on: bool) {
        match (on, self.counted) {
            (true, false) => SHARED.channel_added(),
            (false, true) => SHARED.channel_removed(),
            _ => {}
        }
        self.counted = on;
    }

    /// Meter level: the block RMS averaged over about 30 ms, whatever the host block size.
    fn meter_rms(&mut self, block_rms: f32, frames: usize, sample_rate: f32) -> f32 {
        let k = 1.0 - (-(frames as f32) / (sample_rate * 0.03)).exp();
        self.meter_ms += (block_rms * block_rms - self.meter_ms) * k;
        self.meter_ms.sqrt()
    }

    /// The Summing every linked instance agrees on; the newest change among them wins.
    fn summing(&mut self) -> f32 {
        let own = self.params.summing.value();
        let own_step = link::step_of(own);
        if self.last_step.is_none() || SHARED.step().is_none() {
            let saved = self.params.link_state.load(Ordering::Relaxed);
            SHARED.publish(if saved != 0 { saved } else { link::pack(1, own_step) });
        } else if Some(own_step) != self.last_step && Some(own_step) != SHARED.step() {
            publish_summing(&self.params, own_step);
        }
        self.last_step = Some(own_step);
        SHARED.step().map_or(own, |step| step as f32 / link::STEPS as f32)
    }
}

impl Drop for ConsoleSum {
    fn drop(&mut self) {
        self.set_counted(false);
    }
}

/// A routed sidechain as an L/R pair; a mono bus feeds both sides.
fn pair<'a>(b: Option<&'a Buffer<'_>>) -> Option<(&'a [f32], &'a [f32])> {
    let ch = b?.as_slice_immutable();
    let l = &ch.first()?[..];
    Some((l, ch.get(1).map_or(l, |c| &c[..])))
}

impl Default for ConsoleSum {
    fn default() -> Self {
        Self {
            params: Arc::new(ConsoleSumParams::default()),
            dsp: Console::new(48000.0),
            clip: Arc::new(AtomicBool::new(false)),
            bus_peak: Arc::new(AtomicU32::new(0)),
            channel_rms: Arc::new(AtomicU32::new(0)),
            bus_rms: Arc::new(AtomicU32::new(0)),
            counted: false,
            last_step: None,
            meter_ms: 0.0,
        }
    }
}

impl Plugin for ConsoleSum {
    const NAME: &'static str = "SUMZERO";
    const VENDOR: &'static str = "EON Audio";
    const URL: &'static str = "https://github.com/EEF-SOWA/sumzero";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(2),
            main_output_channels: NonZeroU32::new(2),
            // Sidechain: route another bus here and Bleed pulls from it instead of from this
            // bus's own opposite channel. The second one only adds to Load.
            aux_input_ports: &[new_nonzero_u32(2), new_nonzero_u32(2)],
            ..AudioIOLayout::const_default()
        },
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(1),
            main_output_channels: NonZeroU32::new(1),
            aux_input_ports: &[new_nonzero_u32(1), new_nonzero_u32(1)],
            ..AudioIOLayout::const_default()
        },
    ];

    const SAMPLE_ACCURATE_AUTOMATION: bool = true;

    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        editor::create(
            self.params.clone(),
            self.clip.clone(),
            self.bus_peak.clone(),
            self.channel_rms.clone(),
            self.bus_rms.clone(),
        )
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

    fn deactivate(&mut self) {
        self.set_counted(false);
        self.last_step = None;
    }

    fn reset(&mut self) {
        self.dsp.reset();
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        aux: &mut AuxiliaryBuffers,
        context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        let sample_rate = context.transport().sample_rate;
        let mode: DspMode = self.params.mode.value().into();
        self.set_counted(mode == DspMode::Channel);

        let live = SHARED.channels();
        let channels = if self.params.auto_ch.value() && live > 0 {
            live.min(48)
        } else {
            self.params.channels.value().max(1) as u32
        };
        let summing = self.summing();
        self.dsp.set_model(self.params.model.value() as usize);
        self.dsp.set(Settings {
            summing,
            drive: self.params.drive.value(),
            channels,
            seed: self.params.seed.value().max(0) as u64,
        });

        let bleed = self.params.bleed.value();
        let load = self.params.load_amt.value();
        // Unrouted sidechains still hand us a buffer; it is all zeroes, so the test is on the knobs.
        let feed = BusFeed {
            bleed,
            load,
            sc: if bleed > 0.0 || load > 0.0 { pair(aux.inputs.first()) } else { None },
            sc_load: if load > 0.0 { pair(aux.inputs.get(1)) } else { None },
            clean: self.params.clean.value(),
        };

        let slices = buffer.as_slice();
        if slices.is_empty() {
            return ProcessStatus::Normal;
        }
        let frames = slices[0].len();
        // Channel mode mixes with the in-plugin fader, ahead of the encoder where it belongs.
        if mode == DspMode::Channel {
            for i in 0..frames {
                let g = util::db_to_gain(self.params.fader.smoothed.next());
                for ch in slices.iter_mut() {
                    ch[i] *= g;
                }
            }
            // Pre-encoder RMS: what the console sees, after the fader.
            let rms = self.meter_rms(block_rms(slices), frames, sample_rate);
            self.channel_rms.store(rms.to_bits(), Ordering::Relaxed);
        }
        if slices.len() == 1 {
            let empty: &mut [f32] = &mut [];
            self.dsp.process_sc(mode, slices[0], empty, feed);
        } else {
            let (l, r) = slices.split_at_mut(1);
            self.dsp.process_sc(mode, l[0], r[0], feed);
        }

        if mode == DspMode::Bus {
            let rms = self.meter_rms(block_rms(slices), frames, sample_rate);
            self.bus_rms.store(rms.to_bits(), Ordering::Relaxed);
        }

        if self.dsp.take_clip() {
            self.clip.store(true, Ordering::Relaxed);
        }
        if mode == DspMode::Bus {
            let ratio = self.dsp.take_peak_ratio();
            if ratio.is_finite() && ratio > 0.0 {
                self.bus_peak.fetch_max(ratio.min(100.0).to_bits(), Ordering::Relaxed);
            }
        } else {
            self.bus_peak.store(0, Ordering::Relaxed);
        }

        // Output trim only after the decoder: after the encoder it would break the pair.
        if mode == DspMode::Bus {
            for i in 0..frames {
                let g = util::db_to_gain(self.params.trim.smoothed.next());
                for ch in slices.iter_mut() {
                    ch[i] *= g;
                }
            }
        }
        ProcessStatus::Normal
    }
}

impl Vst3Plugin for ConsoleSum {
    const VST3_CLASS_ID: [u8; 16] = *b"EonSumzero000001";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Fx, Vst3SubCategory::Stereo];
}

nih_export_vst3!(ConsoleSum);
