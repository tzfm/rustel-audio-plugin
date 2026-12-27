use std::ops::Range;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
};

use nice_plug::prelude::*;
use rustel_engine::audio::MAX_ORBITS;
use serde::{Deserialize, Serialize};

pub(crate) const SLOTS: usize = 16;

#[derive(Default, Serialize, Deserialize)]
pub(crate) struct Pattern {
    pub name: String,
    pub source: String,
    // A saved draft may be invalid. Keep the sound the host last played.
    pub playing: Arc<str>,
}

#[derive(Params)]
pub(crate) struct Controls {
    #[id = "pattern"]
    pub pattern: IntParam,
    #[id = "sync"]
    pub sync: BoolParam,
    #[id = "tempo"]
    pub tempo: FloatParam,
    #[id = "gain"]
    pub gain: FloatParam,
    #[id = "bypass"]
    pub bypass: BoolParam,
    #[persist = "patterns"]
    pub bank: Mutex<[Pattern; SLOTS]>,
}

impl Default for Controls {
    fn default() -> Self {
        let mut bank = std::array::from_fn(|_| Pattern::default());
        let first = r#"$: note("c3 [g3 eb4] bb3 [g3 d4]")
  .s("triangle")
  .decay(0.24).sustain(0)
  .gain(0.55)

$: s("bd ~ bd ~").gain(0.65)"#;
        bank[0] = Pattern {
            name: "First light".into(),
            source: first.into(),
            playing: first.into(),
        };
        Self {
            pattern: IntParam::new(
                "Pattern",
                1,
                IntRange::Linear {
                    min: 1,
                    max: SLOTS as i32,
                },
            ),
            sync: BoolParam::new("Host sync", true),
            tempo: FloatParam::new(
                "Tempo",
                120.,
                FloatRange::Linear {
                    min: 20.,
                    max: 400.,
                },
            )
            .with_step_size(0.1)
            .with_unit(" BPM"),
            gain: FloatParam::new("Output", -6., FloatRange::Linear { min: -60., max: 6. })
                .with_step_size(0.1)
                .with_unit(" dB")
                .with_smoother(SmoothingStyle::Linear(12.)),
            bypass: BoolParam::new("Bypass", false).make_bypass(),
            bank: Mutex::new(bank),
        }
    }
}

impl Controls {
    pub fn slot(&self) -> usize {
        self.pattern.value().clamp(1, SLOTS as i32) as usize - 1
    }
}

pub(crate) struct Highlight {
    pub time: Range<f64>,
    pub ranges: Vec<Range<usize>>,
}

#[derive(Default)]
pub(crate) struct Feedback {
    pub requests: Vec<crate::settings::Permission>,
    pub orbits: [bool; MAX_ORBITS],
    pub checked: Arc<str>,
    pub error: Option<String>,
    pub loading: bool,
    pub range: Option<Range<usize>>,
    pub highlights: Vec<Highlight>,
}

#[derive(Default)]
pub(crate) struct Report {
    pub slots: [Feedback; SLOTS],
    pub sounds: Vec<(String, usize)>,
    pub failure: Option<String>,
}

#[derive(Default)]
pub(crate) struct Monitor {
    pub report: Mutex<Report>,
    pub running: AtomicBool,
    pub cycle: AtomicU64,
    pub bpm: AtomicU64,
    pub peaks: [AtomicU32; 2],
    pub orbits: [AtomicU32; MAX_ORBITS],
}

impl Monitor {
    pub fn stop(&self) {
        self.running.store(false, Ordering::Relaxed);
        for peak in self.peaks.iter().chain(&self.orbits) {
            peak.store(0, Ordering::Relaxed);
        }
    }

    pub fn position(&self) -> f64 {
        f64::from_bits(self.cycle.load(Ordering::Relaxed))
    }

    pub fn tempo(&self) -> f64 {
        let bpm = f64::from_bits(self.bpm.load(Ordering::Relaxed));
        if bpm > 0. { bpm } else { 120. }
    }
}
