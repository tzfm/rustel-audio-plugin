mod editor;
mod engine;
mod pattern;
mod playback;
mod settings;

use std::sync::Arc;

use nice_plug::prelude::*;
use nice_plug_egui::EguiEditor;
use pattern::{Controls, Monitor};
use playback::Player;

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
        main_output_channels: NonZeroU32::new(2),
        ..AudioIOLayout::const_default()
    }];
    const SAMPLE_ACCURATE_AUTOMATION: bool = true;

    type Editor = EguiEditor<editor::Panel>;
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        Arc::clone(&self.controls) as _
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
        if let Some(player) = &mut self.player {
            player.reset();
        }
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        _: &mut AuxiliaryBuffers,
        context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        let Some(player) = &mut self.player else {
            return ProcessStatus::Error("Rustel is inactive");
        };
        player.render(buffer, context.transport(), &self.controls, &self.monitor);
        ProcessStatus::KeepAlive
    }

    fn deactivate(&mut self) {
        self.player = None;
        self.monitor.stop();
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

nice_export_vst3!(Rustel);
