use std::collections::HashMap;

use rustel_engine::{
    audio::{AudioBackend, BUNDLED_BD_SAMPLE_ID, DecodedSample, SampleId, ScalarBackend},
    voice::{SampleLookup, VoiceError, resolve_voice_with_samples_detailed},
};
use rustel_runtime::samples::SampleLibrary;

#[derive(Default)]
pub(super) struct Audition {
    retained: HashMap<SampleId, DecodedSample>,
    backend: Option<Box<ScalarBackend>>,
}

impl Audition {
    pub(super) fn remember(&mut self, id: SampleId, sample: &DecodedSample) {
        self.retained.insert(id, sample.clone());
    }

    pub(super) fn render(
        &mut self,
        name: &str,
        variant: usize,
        rate: u32,
        lookup: &dyn SampleLookup,
        library: Option<&SampleLibrary>,
    ) -> Result<Option<Box<[f32]>>, String> {
        if name == "in" {
            return Err("Live input cannot be previewed".into());
        }
        let sound = serde_json::json!({"s": name, "n": variant, "clip": 1., "gain": 0.5});
        let voice =
            match resolve_voice_with_samples_detailed(&sound, 0, 2., 0., 0., rate, 0.5, lookup) {
                Ok(voice) => voice,
                Err(VoiceError::SampleLoading(_)) => return Ok(None),
                Err(error) => return Err(error.to_string()),
            };
        let backend = if let Some(backend) = &mut self.backend {
            backend.reset_at(0);
            backend
        } else {
            self.backend
                .insert(Box::new(ScalarBackend::prepared(rate, 1)?))
        };
        let sample = voice
            .sample
            .map(|s| s.sample)
            .or_else(|| voice.wavetable.map(|w| w.table))
            .filter(|id| *id != BUNDLED_BD_SAMPLE_ID);
        if let Some(id) = sample {
            let unavailable = || format!("Sample {name} is unavailable");
            let library = library.ok_or_else(unavailable)?;
            let decoded = library
                .peek_ready_sample(id)
                .or_else(|| self.retained.get(&id).cloned())
                .filter(|pcm| library.decoded_identity(id) == Some(pcm.identity()))
                .ok_or_else(unavailable)?;
            backend
                .install_sample(id, Box::new(decoded))
                .map_err(|_| format!("Cannot load {name} for preview"))?;
        }
        backend.note(voice);
        let frames = rate as usize * 2;
        let mut pcm = vec![0.; frames * 2];
        for block in pcm.chunks_mut(256) {
            backend.process_block(block, block.len() / 2);
        }
        if let Some(id) = sample {
            backend.clear_sample(id);
        }
        if let Some(last) = pcm
            .as_chunks::<2>()
            .0
            .iter()
            .rposition(|pair| *pair != [0., 0.])
        {
            pcm.truncate((last + 1) * 2);
        }
        let start = pcm.len().saturating_sub(2 * (rate as usize / 200));
        crate::preview::fade_out(&mut pcm[start..]);
        Ok(Some(pcm.into_boxed_slice()))
    }
}
