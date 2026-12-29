use std::ops::Range;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering},
};

use nice_plug::{params::persist::PersistentField, prelude::*};
use rustel_engine::{audio::MAX_ORBITS, transpiler::Language};
use serde::{Deserialize, Serialize};

pub(crate) const SLOTS: usize = 16;
pub(super) const NATURAL_TAIL: f32 = 8001.;
pub(super) const DEFAULT_TAIL_MS: f32 = 100.;

#[derive(Default, Serialize, Deserialize)]
pub(crate) struct Pattern {
    pub name: String,
    #[serde(default, with = "language")]
    pub language: Language,
    pub source: String,
    // A saved draft may be invalid. Keep the sound the host last played.
    #[serde(default, with = "language")]
    pub playing_language: Language,
    pub playing: Arc<str>,
}

mod language {
    use super::Language;
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    pub fn serialize<S: Serializer>(language: &Language, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(language.extension())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Language, D::Error> {
        String::deserialize(deserializer)?
            .parse()
            .map_err(D::Error::custom)
    }
}

#[derive(Clone, Default, PartialEq)]
pub(crate) struct Score {
    pub language: Language,
    pub text: Arc<str>,
}

impl Score {
    pub fn edited(pattern: &Pattern) -> Self {
        Self {
            language: pattern.language,
            text: Arc::from(pattern.source.as_str()),
        }
    }

    pub fn playing(pattern: &Pattern) -> Self {
        Self {
            language: pattern.playing_language,
            text: Arc::clone(&pattern.playing),
        }
    }

    pub fn matches(&self, pattern: &Pattern) -> bool {
        self.language == pattern.language && *self.text == pattern.source
    }
}

type Slots = [Pattern; SLOTS];

#[derive(Default)]
pub(super) struct Bank {
    slots: Mutex<Slots>,
    pub revision: AtomicU64,
}

impl Bank {
    pub fn slots(&self) -> std::sync::MutexGuard<'_, Slots> {
        self.slots.lock().expect("patterns")
    }
}

impl PersistentField<'_, Slots> for Bank {
    fn set(&self, slots: Slots) {
        *self.slots() = slots;
        self.revision.fetch_add(1, Ordering::Release);
    }

    fn map<F: Fn(&Slots) -> R, R>(&self, f: F) -> R {
        f(&self.slots())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Hydra {
    Collapsed,
    Docked,
    Floating,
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
    #[id = "keys"]
    pub keys: IntParam,
    #[id = "play"]
    pub play: BoolParam,
    #[id = "tail"]
    pub tail: FloatParam,
    #[persist = "patterns"]
    pub bank: Bank,
    #[persist = "hydra-view"]
    hydra_view: AtomicU8,
    #[persist = "hydra-pinned"]
    pub hydra_pinned: AtomicBool,
    #[persist = "hydra-size"]
    pub hydra_size: AtomicU64,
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
            ..Pattern::default()
        };
        Self {
            hydra_view: AtomicU8::new(Hydra::Collapsed as u8),
            hydra_pinned: AtomicBool::new(false),
            hydra_size: AtomicU64::new((640 << 32) | 360),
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
            keys: IntParam::new(
                "MIDI input",
                -1,
                IntRange::Linear {
                    min: -2,
                    max: MAX_ORBITS as i32 - 1,
                },
            )
            .with_value_to_string(Arc::new(input_name)),
            play: BoolParam::new("Play/Stop", true)
                .with_value_to_string(Arc::new(|on| if on { "Play" } else { "Stop" }.into())),
            tail: FloatParam::new(
                "Tail",
                DEFAULT_TAIL_MS,
                FloatRange::Skewed {
                    min: 0.,
                    max: NATURAL_TAIL,
                    factor: 1. / 3.,
                },
            )
            .with_step_size(1.)
            .with_value_to_string(Arc::new(|ms| {
                if ms == NATURAL_TAIL {
                    "∞".into()
                } else {
                    format!("{ms:.0} ms")
                }
            }))
            .with_string_to_value(Arc::new(|text| {
                let value = text.trim();
                if value == "∞" || value.eq_ignore_ascii_case("inf") {
                    Some(NATURAL_TAIL)
                } else {
                    value
                        .trim_end_matches("ms")
                        .trim()
                        .parse::<f32>()
                        .ok()
                        .filter(|ms| ms.is_finite() && (0.0..NATURAL_TAIL).contains(ms))
                }
            })),
            bank: Bank {
                slots: Mutex::new(bank),
                ..Bank::default()
            },
        }
    }
}

pub(super) fn input_name(value: i32) -> String {
    match value {
        -2 => "Off".into(),
        -1 => "Auto".into(),
        orbit => format!("Orbit {orbit}"),
    }
}

impl Controls {
    pub fn hydra(&self) -> Hydra {
        match self.hydra_view.load(Ordering::Relaxed) {
            n if n == Hydra::Docked as u8 => Hydra::Docked,
            n if n == Hydra::Floating as u8 => Hydra::Floating,
            _ => Hydra::Collapsed,
        }
    }

    pub fn set_hydra(&self, view: Hydra) {
        self.hydra_view.store(view as u8, Ordering::Relaxed);
    }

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
    pub routes: Arc<Routes>,
    pub checked: Score,
    pub error: Option<String>,
    pub loading: bool,
    pub range: Option<Range<usize>>,
    pub highlights: Vec<Highlight>,
}

#[derive(Default)]
pub(super) struct Routes {
    pub orbits: [Option<String>; MAX_ORBITS],
    pub channels: [Option<String>; 16],
    pub keys: [Option<usize>; MAX_ORBITS],
    pub preferred: Option<usize>,
}

impl Routes {
    pub fn input(&self, setting: i32) -> Option<usize> {
        match setting {
            -1 => self.preferred,
            orbit if orbit >= 0 && self.keys.get(orbit as usize)?.is_some() => Some(orbit as usize),
            _ => None,
        }
    }
}

#[derive(Default)]
pub(crate) struct Report {
    pub slots: [Feedback; SLOTS],
    pub sounds: Vec<crate::catalog::Section>,
    pub failure: Option<String>,
    pub preview_error: Option<(u64, String)>,
}

const UNAVAILABLE: u8 = 0;
const READY: u8 = 1;
const PREVIEWING: u8 = 2;
const HOST: u8 = 3;

#[derive(Default)]
pub(crate) struct Monitor {
    pub cache: crate::settings::samples::Cache,
    pub visuals: crate::visuals::Visuals,
    pub preview: crate::preview::Preview,
    pub last_key: AtomicU32,
    pub report: Mutex<Report>,
    pub running: AtomicBool,
    pattern_preview: AtomicU8,
    pub releasing: AtomicBool,
    cut: AtomicBool,
    pub cycle: AtomicU64,
    pub bpm: AtomicU64,
    pub peaks: [AtomicU32; 2],
    pub orbits: [AtomicU32; MAX_ORBITS],
    pub inputs: [[AtomicU32; 2]; crate::TRACK_PAIRS],
    pub detected: AtomicU64,
    input_revision: AtomicU64,
}

impl Monitor {
    pub fn can_preview(&self) -> bool {
        matches!(
            self.pattern_preview.load(Ordering::Relaxed),
            READY | PREVIEWING
        )
    }

    pub fn host_active(&self) -> bool {
        self.pattern_preview.load(Ordering::Relaxed) == HOST
    }

    pub fn tailing(&self) -> bool {
        self.releasing.load(Ordering::Relaxed)
    }

    pub fn cut_tail(&self) {
        self.cut.store(true, Ordering::Release);
    }

    pub fn take_cut(&self) -> bool {
        self.cut.swap(false, Ordering::AcqRel)
    }

    pub fn previewing(&self) -> bool {
        self.pattern_preview.load(Ordering::Relaxed) == PREVIEWING
    }

    pub fn toggle_preview(&self) {
        let current = self.pattern_preview.load(Ordering::Relaxed);
        let next = match current {
            READY => PREVIEWING,
            PREVIEWING => READY,
            _ => return,
        };
        let _ = self.pattern_preview.compare_exchange(
            current,
            next,
            Ordering::Relaxed,
            Ordering::Relaxed,
        );
    }

    pub fn cancel_preview(&self) {
        let _ = self.pattern_preview.compare_exchange(
            PREVIEWING,
            READY,
            Ordering::Relaxed,
            Ordering::Relaxed,
        );
    }

    pub fn transport(&self, host: bool, preview: bool) {
        let next = if host {
            HOST
        } else if preview {
            if self.can_preview() {
                return;
            }
            READY
        } else {
            UNAVAILABLE
        };
        self.pattern_preview.store(next, Ordering::Relaxed);
    }

    pub fn stop(&self) {
        self.transport(false, false);
        self.releasing.store(false, Ordering::Relaxed);
        self.cut.store(false, Ordering::Relaxed);
        self.running.store(false, Ordering::Relaxed);
        self.clear_peaks();
    }

    pub fn clear_peaks(&self) {
        for peak in self
            .peaks
            .iter()
            .chain(&self.orbits)
            .chain(self.inputs.iter().flatten())
        {
            peak.store(0, Ordering::Relaxed);
        }
    }

    pub fn input_peaks(&self, revision: u64, peaks: &[f32; crate::TRACK_CHANNELS]) {
        let mut detected = 0;
        for (i, (meter, &peak)) in self.inputs.iter().flatten().zip(peaks).enumerate() {
            if peak > 0. {
                meter.fetch_max(peak.to_bits(), Ordering::Relaxed);
            }
            if peak > 1e-5 {
                detected |= 1 << i;
            }
        }
        if self.input_revision.load(Ordering::Relaxed) != revision {
            self.input_revision.store(revision, Ordering::Relaxed);
            self.detected.store(detected, Ordering::Relaxed);
        } else if detected != 0 {
            self.detected.fetch_or(detected, Ordering::Relaxed);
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
