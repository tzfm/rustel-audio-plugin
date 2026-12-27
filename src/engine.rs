mod permissions;

use std::ops::Range;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crossbeam_queue::ArrayQueue;
use rustel_engine::{
    QUERY_WORKER_STACK_BYTES, Session,
    audio::{
        CompactKabelControls, DecodedSample, OnsetEvent, SampleId,
        reverb::{OrbitReverb, ReverbParams},
    },
    fraction::Fraction,
    transpiler::Language,
    voice::{self, SampleLookup, VoiceError},
};
use rustel_runtime::{
    lint::{self, Level},
    samples::{SampleLibrary, SoundOrigin},
};

use crate::pattern::{Controls, Feedback, Highlight, Monitor, Pattern, Report, SLOTS};
use crate::settings::{self, Library};

const LOOKAHEAD: i64 = 128;
const MAX_NOTES: usize = 2048;
const POLL: Duration = Duration::from_millis(25);

pub(super) struct Note {
    pub cycle: f64,
    pub voice: usize,
}

pub(super) struct Window {
    pub span: Range<f64>,
    pub cps: f64,
    pub notes: Vec<Note>,
    pub voices: Vec<OnsetEvent<CompactKabelControls>>,
    pub rooms: Vec<(usize, Option<Box<OrbitReverb>>)>,
}

pub(super) struct Update {
    pub slot: usize,
    pub window: Option<Window>,
    pub samples: Vec<(SampleId, Option<Box<DecodedSample>>)>,
}

struct Link {
    ready: [ArrayQueue<Update>; SLOTS],
    retired: ArrayQueue<Update>,
    stop: AtomicBool,
    primed: AtomicBool,
}

impl Link {
    fn send(&self, mut update: Update) {
        // A suspended host need not drain edits. Keep only the latest version of each slot.
        let queue = &self.ready[update.slot];
        if let Some(older) = queue.pop()
            && update.window.is_some()
        {
            for (id, pcm) in older.samples {
                if !update.samples.iter().any(|(new, _)| *new == id) {
                    update.samples.push((id, pcm));
                }
            }
        }
        assert!(queue.push(update).is_ok(), "sole pattern producer");
    }
}

pub(super) struct Worker {
    link: Arc<Link>,
    handle: Option<JoinHandle<()>>,
}

impl Worker {
    pub fn start(
        rate: u32,
        controls: Arc<Controls>,
        monitor: Arc<Monitor>,
    ) -> Result<Self, String> {
        let link = Arc::new(Link {
            ready: std::array::from_fn(|_| ArrayQueue::new(1)),
            retired: ArrayQueue::new(SLOTS),
            stop: AtomicBool::new(false),
            primed: AtomicBool::new(false),
        });
        let sender = Arc::clone(&link);
        let handle = thread::Builder::new()
            .name("rustel-patterns".into())
            .stack_size(QUERY_WORKER_STACK_BYTES)
            .spawn(move || run(rate, &controls, &monitor, &sender))
            .map_err(|e| e.to_string())?;
        Ok(Self {
            link,
            handle: Some(handle),
        })
    }

    pub fn primed(&self) -> bool {
        self.link.primed.load(Ordering::Acquire)
            || self.handle.as_ref().is_none_or(JoinHandle::is_finished)
    }

    pub fn receive(&self, mut apply: impl FnMut(&mut Update)) {
        // Only the worker frees replaced notes, samples and impulse responses.
        for queue in &self.link.ready {
            if self.link.retired.is_full() {
                break;
            }
            let Some(mut update) = queue.pop() else {
                continue;
            };
            apply(&mut update);
            assert!(
                self.link.retired.push(update).is_ok(),
                "sole return producer"
            );
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.link.stop.store(true, Ordering::Release);
        if let Some(handle) = self.handle.take() {
            handle.thread().unpark();
            let _ = handle.join();
        }
    }
}

#[derive(Default)]
struct Draft {
    checked: Option<Arc<str>>,
    pending: Option<(Arc<str>, Instant)>,
    coverage: Range<i64>,
    loading: bool,
}

impl Draft {
    fn request(&mut self, pattern: &Pattern, refresh: bool) -> Option<Arc<str>> {
        let source = pattern.source.as_str();
        if self.checked.is_none() && source.is_empty() {
            self.checked = Some(Arc::from(""));
        }
        if let Some(checked) = &self.checked
            && &**checked == source
        {
            self.pending = None;
            return (refresh && !source.is_empty()).then(|| Arc::clone(checked));
        }
        if self.checked.is_none() || source == &*pattern.playing || source.is_empty() {
            self.pending = None;
            return Some(Arc::from(source));
        }
        if let Some((text, since)) = &self.pending
            && &**text == source
        {
            if since.elapsed() >= Duration::from_millis(240) {
                return self.pending.take().map(|(text, _)| text);
            }
        } else {
            self.pending = Some((Arc::from(source), Instant::now()));
        }
        refresh.then(|| Arc::clone(&pattern.playing))
    }
}

fn run(rate: u32, controls: &Controls, monitor: &Monitor, link: &Link) {
    let mut options = settings::current();
    while !link.stop.load(Ordering::Acquire) {
        match Compiler::new(rate, &options.library) {
            Ok(mut compiler) => {
                monitor.report.lock().expect("report").failure = None;
                compiler.serve(&options.library, controls, monitor, link);
            }
            Err(message) => {
                monitor.report.lock().expect("report").failure = Some(message);
                link.primed.store(true, Ordering::Release);
                while !link.stop.load(Ordering::Acquire)
                    && settings::current().library == options.library
                {
                    thread::park_timeout(POLL);
                }
            }
        }
        if !link.stop.load(Ordering::Acquire) {
            // A new library can reuse the old sample IDs.
            for slot in 0..SLOTS {
                link.send(Update {
                    slot,
                    window: None,
                    samples: Vec::new(),
                });
            }
            *monitor.report.lock().expect("report") = Report::default();
            options = settings::current();
        }
    }
}

struct Compiler {
    rate: u32,
    session: Session,
    local: Option<SampleLibrary>,
    has_scripts: bool,
}

impl Compiler {
    fn new(rate: u32, library: &Library) -> Result<Self, String> {
        let (config, has_scripts) = library.config(rate)?;
        let mut local = None;
        if !library.banks
            && let Some(folder) = &config.set_folder
        {
            let samples = SampleLibrary::load_default_sources_async(Some(&[]))?;
            samples.set_render_rate(rate);
            samples.adopt_set_folder(folder)?;
            local = Some(samples);
        }
        let mut session = Session::with_config(config).map_err(|e| e.to_string())?;
        session.set_pattern_tempo(false);
        if library.banks {
            session
                .enable_default_samples()
                .map_err(|e| e.to_string())?;
        }
        Ok(Self {
            rate,
            session,
            local,
            has_scripts,
        })
    }

    fn library(&self) -> Option<&SampleLibrary> {
        self.session
            .sample_library()
            .map(AsRef::as_ref)
            .or(self.local.as_ref())
    }

    fn serve(&mut self, options: &Library, controls: &Controls, monitor: &Monitor, link: &Link) {
        let mut drafts: [Draft; SLOTS] = std::array::from_fn(|_| Draft::default());
        let mut previous = None;
        let mut epoch = None;
        loop {
            while link.retired.pop().is_some() {}
            if link.stop.load(Ordering::Acquire) || &settings::current().library != options {
                return;
            }
            let position = monitor.position().floor() as i64;
            let bpm = monitor.tempo();
            let now = (bpm * 10.).round() as u32;
            let settled = self.library().map(SampleLibrary::settled_epoch);
            let refresh_all = previous != Some(now) || settled != epoch;
            if previous.is_none() || settled != epoch {
                let mut sounds: Vec<_> = self
                    .library()
                    .map(|s| {
                        s.catalogue()
                            .into_iter()
                            .filter(|entry| entry.origin != SoundOrigin::Input)
                            .map(|entry| (entry.name, entry.variants))
                            .collect()
                    })
                    .unwrap_or_else(|| {
                        voice::NATIVE_SYNTH_SOUNDS
                            .iter()
                            .map(|s| ((*s).to_owned(), 1))
                            .collect()
                    });
                if !sounds.iter().any(|(name, _)| name == "bd") {
                    sounds.push(("bd".into(), 1));
                }
                sounds.sort_unstable();
                monitor.report.lock().expect("report").sounds = sounds;
            }
            epoch = settled;
            previous = Some(now);
            let active = controls.slot();
            for index in 0..SLOTS {
                if link.stop.load(Ordering::Acquire) {
                    return;
                }
                let slot = (active + index) % SLOTS;
                let draft = &mut drafts[slot];
                let refresh = refresh_all || !draft.coverage.contains(&position);
                let (source, playing) = {
                    let bank = controls.bank.lock().expect("patterns");
                    let pattern = &bank[slot];
                    let Some(source) = draft.request(pattern, refresh) else {
                        continue;
                    };
                    (source, Arc::clone(&pattern.playing))
                };
                // Keep recent bars for short loops and transport restarts.
                let history =
                    if draft.coverage.contains(&position) || draft.coverage.end == position {
                        (draft.coverage.end - draft.coverage.start) / 2
                    } else {
                        0
                    };
                let start = (position - history).max(0).min(position);
                let end = start + LOOKAHEAD;
                let cps = bpm / 240.;
                let mut feedback = Feedback {
                    checked: Arc::clone(&source),
                    ..Feedback::default()
                };
                let result = self.prepare(&source, start..end, cps, &mut feedback, &link.stop);
                draft.loading = feedback.loading;
                let window = match result {
                    Ok(window) if draft.pending.is_some() => Some(window),
                    Ok(window) => {
                        let mut bank = controls.bank.lock().expect("patterns");
                        if bank[slot].source != *source {
                            continue;
                        }
                        bank[slot].playing = Arc::clone(&source);
                        Some(window)
                    }
                    Err(message) => {
                        feedback.error = Some(message);
                        if source == playing {
                            None
                        } else {
                            let mut fallback = Feedback::default();
                            let window = self
                                .prepare(&playing, start..end, cps, &mut fallback, &link.stop)
                                .ok();
                            draft.loading |= fallback.loading;
                            window
                        }
                    }
                };
                if draft.pending.is_none() {
                    draft.checked = Some(source);
                    monitor.report.lock().expect("report").slots[slot] = feedback;
                }
                if let Some(window) = window {
                    let limit = window.span.end as i64;
                    if limit <= position {
                        draft.coverage = 0..0;
                        continue;
                    }
                    draft.coverage = start..(position + ((limit - position) / 2).max(1));
                    link.send(self.update(slot, window));
                } else if refresh {
                    draft.coverage = position..position + 1;
                }
            }
            if !drafts.iter().any(|d| d.loading) {
                link.primed.store(true, Ordering::Release);
            }
            thread::park_timeout(if monitor.running.load(Ordering::Relaxed) {
                Duration::from_millis(5)
            } else {
                POLL
            });
        }
    }

    fn prepare(
        &mut self,
        source: &str,
        span: Range<i64>,
        cps: f64,
        feedback: &mut Feedback,
        stop: &AtomicBool,
    ) -> Result<Window, String> {
        let mut window = Window {
            span: span.start as f64..span.end as f64,
            cps,
            notes: Vec::new(),
            voices: Vec::new(),
            rooms: Vec::new(),
        };
        if source.trim().is_empty() {
            return Ok(window);
        }
        feedback.requests = permissions::requested(source, self.session.config(), self.has_scripts);
        if !feedback.requests.is_empty() {
            return Err("Permission needed".into());
        }
        let banks = self.library().filter(|s| s.knows("bd"));
        if let Some(issue) = lint::lint(source, Language::Strudel, banks)
            .into_iter()
            .find(|issue| issue.level != Level::Note)
        {
            feedback.range = Some(issue.from..issue.to);
            return Err(issue.message);
        }
        self.session.retime(0., cps, 0.);
        self.session.take_diagnostics();
        let evaluated = self
            .session
            .evaluate_playable_cancellable(source, Language::Strudel, stop);
        permissions::refused_samples(
            &self.session.config().score_sample_access,
            &mut feedback.requests,
        );
        if let Err(error) = evaluated {
            if let rustel_engine::RuntimeError::UntrustedImport { origin } = &error {
                feedback
                    .requests
                    .push(crate::settings::Permission::Script(origin.clone()));
            }
            return Err(error.to_string());
        }
        if let Some(issue) = self
            .session
            .take_diagnostics()
            .into_iter()
            .find(|d| d.kind == "samples-failed")
        {
            return Err(issue.message);
        }
        self.session.retime(0., cps, 0.);
        let bundled_kick = self.library().is_some_and(|s| !s.knows("bd"));
        let lookup: &dyn SampleLookup = match self.library() {
            Some(library) => library,
            None => &voice::BundledOnly,
        };
        let span_start = span.start;
        for cycle in span {
            if stop.load(Ordering::Relaxed) {
                return Err("Stopped".into());
            }
            let begin = Fraction::new(i128::from(cycle), 1);
            let end = Fraction::new(i128::from(cycle + 1), 1);
            let report = self
                .session
                .played_query_report(begin, end)
                .map_err(|e| e.to_string())?;
            if let Some(message) = report.query_threw.or(report.failed_in_part) {
                return Err(message);
            }
            let count = report.haps.iter().filter(|hap| hap.has_onset).count();
            if window.notes.len() + count > MAX_NOTES {
                if cycle == span_start {
                    return Err("Too many notes in one cycle".into());
                }
                window.span.end = cycle as f64;
                break;
            }
            for hap in report.haps.into_iter().filter(|hap| hap.has_onset) {
                let span = hap.whole.as_ref().unwrap_or(&hap.part);
                let at = span.begin.parse::<Fraction>().map_err(|e| e.to_string())?;
                let until = span.end.parse::<Fraction>().map_err(|e| e.to_string())?;
                let duration = (until - at).to_f64();
                let at = at.to_f64();
                let rustel_runtime::ValueJson::Raw(value) = hap.value else {
                    return Err("Expected a sound or note".into());
                };
                let samples =
                    if bundled_kick && value.get("s").and_then(|s| s.as_str()) == Some("bd") {
                        &voice::BundledOnly
                    } else {
                        lookup
                    };
                let event = match voice::resolve_voice_with_samples_detailed(
                    &value,
                    window.notes.len() as u64,
                    duration / cps,
                    (at - window.span.start) / cps,
                    at,
                    self.rate,
                    cps,
                    samples,
                ) {
                    Ok(event) => event,
                    Err(VoiceError::SampleLoading(_)) => {
                        feedback.loading = true;
                        continue;
                    }
                    Err(e) => {
                        feedback.range = hap.context.first().map(|&(a, b)| a..b);
                        return Err(e.to_string());
                    }
                };
                let mut voice = event.into_prepared();
                if let Some(assigned) = feedback.orbits.get_mut(usize::from(voice.controls.orbit)) {
                    *assigned = true;
                }
                voice.onset_frame = 0;
                voice.onset_lead = 0.;
                // Repeated notes share controls, but each has its own onset.
                let index = window
                    .voices
                    .iter()
                    .enumerate()
                    .rev()
                    .take(32)
                    .find(|(_, v)| **v == voice)
                    .map(|(i, _)| i)
                    .unwrap_or_else(|| {
                        window.voices.push(voice);
                        window.voices.len() - 1
                    });
                window.notes.push(Note {
                    cycle: at,
                    voice: index,
                });
                feedback.highlights.push(Highlight {
                    time: at..at + duration.max(0.04 * cps),
                    ranges: hap.context.into_iter().map(|(a, b)| a..b).collect(),
                });
            }
        }
        if feedback.loading {
            return Err("Loading samples…".into());
        }
        window.notes.sort_by(|a, b| a.cycle.total_cmp(&b.cycle));
        Ok(window)
    }

    fn update(&self, slot: usize, mut window: Window) -> Update {
        for voice in &window.voices {
            let controls = &voice.controls;
            let Some(room) = controls.reverb else {
                continue;
            };
            let orbit = usize::from(controls.orbit);
            let params = ReverbParams {
                ir: room.ir,
                size_secs: room.size_secs,
                fade_secs: room.fade_secs,
                lp_start_hz: room.lp_start_hz,
                lp_end_hz: room.lp_end_hz,
            };
            if window.rooms.iter().any(|(saved, _)| *saved == orbit) {
                continue;
            }
            window.rooms.push((
                orbit,
                Some(Box::new(OrbitReverb::generate_streaming(self.rate, params))),
            ));
        }
        let samples = self
            .library()
            .into_iter()
            .flat_map(SampleLibrary::take_ready)
            .map(|(id, sample)| (id, Some(Box::new(sample))))
            .collect();
        Update {
            slot,
            window: Some(window),
            samples,
        }
    }
}
