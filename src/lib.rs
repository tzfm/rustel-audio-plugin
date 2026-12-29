mod catalog;
mod editor;
mod engine;
#[cfg(rustel_max)]
#[path = "../max/external/live.rs"]
mod live;
mod midi;
mod pattern;
mod playback;
mod preview;
mod settings;
mod visuals;

use std::sync::Arc;

use nice_plug::prelude::*;
use nice_plug_egui::EguiEditor;
use pattern::{Controls, Monitor};
use playback::Player;
use rustel_engine::audio::MAX_ORBITS;

const TRACK_CHANNELS: usize = rustel_engine::audio::input::MAX_INPUT_CHANNELS;
const TRACK_PAIRS: usize = TRACK_CHANNELS / 2;

fn input_name(channel: usize) -> String {
    format!("in:{channel}")
}

#[derive(Default)]
struct Rustel {
    controls: Arc<Controls>,
    monitor: Arc<Monitor>,
    player: Option<Player>,
}

impl Plugin for Rustel {
    const NAME: &'static str = "Rustel";
    const VENDOR: &'static str = "tzfm";
    const URL: &'static str = env!("CARGO_PKG_REPOSITORY");
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");
    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[AudioIOLayout {
        main_input_channels: NonZeroU32::new(2),
        main_output_channels: NonZeroU32::new(2),
        aux_input_ports: &[new_nonzero_u32(2); TRACK_PAIRS - 1],
        aux_output_ports: &[new_nonzero_u32(2); MAX_ORBITS],
        names: PortNames {
            main_input: Some("Input 1/2"),
            aux_inputs: &[
                "Input 3/4",
                "Input 5/6",
                "Input 7/8",
                "Input 9/10",
                "Input 11/12",
                "Input 13/14",
                "Input 15/16",
                "Input 17/18",
                "Input 19/20",
                "Input 21/22",
                "Input 23/24",
                "Input 25/26",
                "Input 27/28",
                "Input 29/30",
                "Input 31/32",
                "Input 33/34",
            ],
            main_output: Some("Mix"),
            aux_outputs: &[
                "Orbit 0", "Orbit 1", "Orbit 2", "Orbit 3", "Orbit 4", "Orbit 5", "Orbit 6",
                "Orbit 7", "Orbit 8", "Orbit 9", "Orbit 10", "Orbit 11", "Orbit 12", "Orbit 13",
                "Orbit 14", "Orbit 15",
            ],
            ..PortNames::const_default()
        },
    }];
    const SAMPLE_ACCURATE_AUTOMATION: bool = true;
    const MIDI_INPUT: MidiConfig = MidiConfig::MidiCCs;
    const MIDI_OUTPUT: MidiConfig = MidiConfig::MidiCCs;

    type Editor = EguiEditor<editor::Panel>;
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        Arc::clone(&self.controls) as _
    }

    fn filter_state(state: &mut PluginState) {
        use nice_plug::plugin::ParamValue;

        state
            .params
            .entry("play".into())
            .or_insert(ParamValue::Bool(true));
        state
            .params
            .entry("tail".into())
            .or_insert(ParamValue::F32(pattern::DEFAULT_TAIL_MS));
    }

    fn editor(&mut self, _: AsyncExecutor<Self>) -> Option<Self::Editor> {
        editor::create(Arc::clone(&self.controls), Arc::clone(&self.monitor))
    }

    fn activate(
        &mut self,
        _: &AudioIOLayout,
        config: &BufferConfig,
        _: &mut impl ActivateContext<Self>,
    ) -> bool {
        self.monitor.stop();
        self.player = None;
        match Player::start(
            config,
            Arc::clone(&self.controls),
            Arc::clone(&self.monitor),
        ) {
            Ok(player) => {
                self.player = Some(player);
                true
            }
            Err(message) => {
                self.monitor.report.lock().expect("report").failure = Some(message);
                false
            }
        }
    }

    fn reset(&mut self) {
        self.monitor.stop();
        self.monitor.preview.cancel();
        if let Some(player) = &mut self.player {
            player.reset();
        }
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        aux: &mut AuxiliaryBuffers,
        context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        let Some(player) = &mut self.player else {
            return ProcessStatus::Error("Rustel is inactive");
        };
        match player.render(buffer, aux, context, &self.controls, &self.monitor) {
            Ok(()) => ProcessStatus::KeepAlive,
            Err(message) => ProcessStatus::Error(message),
        }
    }

    fn deactivate(&mut self) {
        self.player = None;
        self.monitor.stop();
    }
}

impl ClapPlugin for Rustel {
    const CLAP_ID: &'static str = "cc.rustel.clap";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Live coding in your DAW");
    const CLAP_MANUAL_URL: Option<&'static str> = Some(Self::URL);
    const CLAP_SUPPORT_URL: Option<&'static str> =
        Some(concat!(env!("CARGO_PKG_REPOSITORY"), "/issues"));
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::Instrument,
        ClapFeature::Synthesizer,
        ClapFeature::Sampler,
    ];

    fn remote_controls(&self, context: &mut impl RemoteControlsContext) {
        let controls = &self.controls;
        context.add_section("Rustel", |section| {
            section.add_page("Performance", |page| {
                page.add_param(&controls.pattern);
                page.add_param(&controls.play);
                page.add_param(&controls.tail);
                page.add_param(&controls.gain);
                page.add_param(&controls.sync);
                page.add_param(&controls.tempo);
                page.add_param(&controls.keys);
                page.add_param(&controls.bypass);
            });
        });
    }
}

impl Vst3Plugin for Rustel {
    const VST3_CLASS_ID: [u8; 16] = *b"tzfmRustelSynth1";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[
        Vst3SubCategory::Instrument,
        Vst3SubCategory::Synth,
        Vst3SubCategory::Sampler,
    ];
}

#[cfg(not(rustel_max))]
nice_export_vst3!(Rustel);
#[cfg(not(rustel_max))]
nice_export_clap!(Rustel);
