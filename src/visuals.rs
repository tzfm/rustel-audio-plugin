use std::sync::{
    Mutex,
    atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering},
};
use std::time::{Duration, Instant};

use rustel_engine::{Session, jsruntime::HydraCandidate};
use rustel_hydra::{HydraEvent, HydraFrames, HydraProgram, HydraStatement};
use rustel_runtime::{
    HydraBridge, HydraUpdate,
    hydra::HydraFrameRequest,
    hydra_audio_frame,
    ui_analysis::{ANALYSIS_INPUT_SAMPLES, UiAudioAnalyzer},
};

use crate::pattern::{Monitor, SLOTS};

const HISTORY: usize = 2 * ANALYSIS_INPUT_SAMPLES;
const BACKDROP: &str = "osc(32, 0.025, 0).rotate(1.57)
    .modulate(noise(2, 0.06), () => 0.22 + a.fft[0] * 0.08)
    .luma(0.9, 0.12).color(0.07, 0.55, 0.64).out()";

pub(super) struct Visuals {
    resolution: AtomicU32,
    pub has_scene: AtomicBool,
    output: Mutex<Option<Result<HydraFrames, String>>>,
    listening: AtomicBool,
    editor_open: AtomicBool,
    sample_rate: AtomicU32,
    written: AtomicUsize,
    samples: Box<[AtomicU64]>,
}

impl Default for Visuals {
    fn default() -> Self {
        Self {
            resolution: AtomicU32::new(0),
            has_scene: AtomicBool::new(false),
            output: Mutex::default(),
            listening: AtomicBool::new(false),
            editor_open: AtomicBool::new(false),
            sample_rate: AtomicU32::new(0),
            written: AtomicUsize::new(0),
            samples: (0..HISTORY).map(|_| AtomicU64::new(0)).collect(),
        }
    }
}

impl Visuals {
    pub fn show(&self, width: u16, height: u16) {
        self.resolution.store(
            (u32::from(width) << 16) | u32::from(height),
            Ordering::Relaxed,
        );
    }

    pub fn hide(&self) {
        self.resolution.store(0, Ordering::Relaxed);
    }

    pub fn take_frame(&self) -> Option<(u16, u16, Vec<u8>)> {
        let output = self.output.lock().expect("visuals");
        output.as_ref()?.as_ref().ok()?.take()
    }

    pub fn status(&self) -> Option<String> {
        match self.output.lock().expect("visuals").as_ref() {
            Some(Ok(frames)) if frames.wanted() => None,
            Some(Err(message)) => Some(message.clone()),
            _ => Some("Start playback to see visuals".into()),
        }
    }

    pub fn set_editor_open(&self, open: bool) {
        self.editor_open.store(open, Ordering::Relaxed);
    }

    pub fn set_sample_rate(&self, rate: u32) {
        self.sample_rate.store(rate, Ordering::Relaxed);
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate.load(Ordering::Relaxed)
    }

    pub fn audio(&self, left: &[f32], right: &[f32]) {
        if !self.editor_open.load(Ordering::Relaxed) && !self.listening.load(Ordering::Relaxed) {
            return;
        }
        let mut at = self.written.load(Ordering::Relaxed);
        for (&l, &r) in left.iter().zip(right) {
            let pair = u64::from(l.to_bits()) | (u64::from(r.to_bits()) << 32);
            self.samples[at % HISTORY].store(pair, Ordering::Relaxed);
            at = at.wrapping_add(1);
        }
        self.written.store(at, Ordering::Release);
    }

    pub fn cursor(&self) -> usize {
        self.written.load(Ordering::Acquire)
    }

    pub fn stereo(&self, first: usize, end: usize) -> impl ExactSizeIterator<Item = [f32; 2]> {
        let count = end.wrapping_sub(first).min(ANALYSIS_INPUT_SAMPLES);
        (0..count).map(move |i| {
            let at = end.wrapping_sub(count - i) % HISTORY;
            let pair = self.samples[at].load(Ordering::Relaxed);
            [
                f32::from_bits(pair as u32),
                f32::from_bits((pair >> 32) as u32),
            ]
        })
    }

    fn analyse(&self, first: usize, analyzer: &mut UiAudioAnalyzer, bridge: &HydraBridge) {
        let samples = self.stereo(first, self.cursor());
        let count = samples.len();
        let mut mono = [0.; ANALYSIS_INPUT_SAMPLES];
        for (sample, [l, r]) in mono.iter_mut().zip(samples) {
            *sample = l * 0.5 + r * 0.5;
        }
        let frame = analyzer.analyze(&mono[..count]);
        let power = frame.scope.iter().map(|s| s * s).sum::<f32>() / frame.scope.len() as f32;
        bridge.audio(&hydra_audio_frame(power.sqrt(), &frame.spectrum));
    }
}

#[derive(Default)]
pub(super) struct Scenes {
    slots: [Option<Box<HydraCandidate>>; SLOTS],
    active: Option<usize>,
    changed: bool,
    bridge: Option<HydraBridge>,
    analyzer: Option<UiAudioAnalyzer>,
    first: usize,
    resolution: u32,
    next: Option<Instant>,
}

impl Scenes {
    pub fn record(&mut self, slot: usize, session: &mut Session) {
        let scene = session
            .take_pending_hydra()
            .filter(|scene| !scene.is_empty());
        if scene.is_some() || self.slots[slot].is_some() {
            self.clear(slot);
            self.slots[slot] = scene;
        }
    }

    pub fn clear(&mut self, slot: usize) {
        self.slots[slot] = None;
        self.changed |= self.active == Some(slot);
    }

    pub fn tick(&mut self, slot: usize, monitor: &Monitor) {
        let visuals = &monitor.visuals;
        visuals
            .has_scene
            .store(self.slots[slot].is_some(), Ordering::Relaxed);
        let resolution = visuals.resolution.load(Ordering::Relaxed);
        let visible = resolution != 0;
        if !visible || !monitor.running.load(Ordering::Relaxed) {
            if self.active.take().is_some() {
                visuals.listening.store(false, Ordering::Relaxed);
                *visuals.output.lock().expect("visuals") = None;
                if let Some(bridge) = &mut self.bridge {
                    bridge.set_drawing(false);
                }
            }
            if !visible {
                self.bridge = None;
            } else if let Some(bridge) = &self.bridge {
                bridge.take_events();
            }
            return;
        }
        let now = Instant::now();
        if self.changed || self.active != Some(slot) {
            self.active = Some(slot);
            self.changed = false;
            self.next = None;
            let bridge = self.bridge.get_or_insert_with(HydraBridge::new);
            bridge.set_drawing(false);
            bridge.take_events();
            self.resolution = 0;
            let result = scene(self.slots[slot].as_deref()).and_then(|update| bridge.apply(update));
            if let Err(message) = result {
                self.fail(visuals, message);
                return;
            }
            self.first = visuals.cursor();
            visuals
                .listening
                .store(bridge.wants_audio(), Ordering::Relaxed);
            bridge.set_drawing(true);
            *visuals.output.lock().expect("visuals") = Some(Ok(bridge.frames()));
        }
        let Some(bridge) = &mut self.bridge else {
            return;
        };
        if self.resolution != resolution {
            self.resolution = resolution;
            bridge.set_frames_wanted(HydraFrameRequest {
                score: ((resolution >> 16) as u16, resolution as u16),
                preview: (0, 0),
                smoothing: false,
            });
        }
        if self.next.is_some_and(|next| now < next) {
            return;
        }
        self.next = Some(now + Duration::from_millis(33));
        for event in bridge.take_events() {
            if let HydraEvent::Failed { message } = event {
                self.fail(visuals, message);
                return;
            }
        }
        if let Err(message) = bridge.tick(now, monitor.position(), monitor.tempo() / 240.) {
            self.fail(visuals, message);
            return;
        }
        if bridge.wants_audio() {
            let analyzer = self.analyzer.get_or_insert_with(UiAudioAnalyzer::new);
            visuals.analyse(self.first, analyzer, bridge);
        }
    }

    fn fail(&mut self, visuals: &Visuals, message: String) {
        visuals.listening.store(false, Ordering::Relaxed);
        *visuals.output.lock().expect("visuals") = Some(Err(message));
        self.bridge = None;
    }
}

fn scene(candidate: Option<&HydraCandidate>) -> Result<HydraUpdate, String> {
    let Some(candidate) = candidate else {
        return Ok(HydraUpdate {
            program: HydraProgram::from_source(BACKDROP),
            signals: Vec::new(),
            explicit_resolution: None,
        });
    };
    let update = HydraUpdate::from_candidate(candidate)?;
    if update
        .program
        .statements
        .iter()
        .any(|s| matches!(s, HydraStatement::ConfigureSource { .. }))
    {
        return Err("External images, videos and cameras are disabled".into());
    }
    Ok(update)
}
