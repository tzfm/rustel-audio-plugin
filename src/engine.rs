mod audition;
mod locations;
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
        CompactKabelControls, DecodedSample, MAX_INSERT_BUSES, OnsetEvent, OrbitInsert, SampleId,
        reverb::{OrbitReverb, ReverbParams},
    },
    fraction::Fraction,
    transpiler::Language,
    voice::{self, SampleLookup, VoiceError},
};
use rustel_runtime::{
    lint::{self, Level},
    samples::SampleLibrary,
};

use crate::midi;
use crate::pattern::{
    Controls, Feedback, Highlight, Monitor, Pattern, Report, Routes, SLOTS, Score,
};
use crate::settings::{self, Library};

const LOOKAHEAD: i64 = 128;
const MAX_NOTES: usize = 2048;
const POLL: Duration = Duration::from_millis(25);
const EDIT_DELAY: Duration = Duration::from_millis(650);

pub(super) struct Note {
    pub cycle: f64,
    pub voice: usize,
}

pub(super) struct Window {
    pub revision: u64,
    pub source: Arc<str>,
    pub span: Range<f64>,
    pub cps: f64,
    pub notes: Vec<Note>,
    pub messages: Vec<midi::Message>,
    pub routes: Arc<Routes>,
    pub voices: Vec<OnsetEvent<CompactKabelControls>>,
    pub rooms: Vec<(usize, Option<Box<OrbitReverb>>)>,
    pub instruments: Vec<Option<Box<dyn OrbitInsert>>>,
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
    checked: Option<Score>,
    pending: Option<(Score, Instant)>,
    coverage: Range<i64>,
    loading: bool,
    failed: bool,
}

impl Draft {
    fn request(&mut self, pattern: &Pattern, refresh: bool, restored: bool) -> Option<Score> {
        if self.checked.is_none()
            && pattern.source.is_empty()
            && pattern.language == Language::Strudel
            && !restored
        {
            self.checked = Some(Score::edited(pattern));
            return None;
        }
        if let Some(checked) = &self.checked
            && checked.matches(pattern)
            && !restored
        {
            self.pending = None;
            return (refresh && !checked.text.is_empty()).then(|| checked.clone());
        }
        if restored
            || self.checked.is_none()
            || (pattern.language == pattern.playing_language && pattern.source == *pattern.playing)
        {
            self.pending = None;
            return Some(Score::edited(pattern));
        }
        if let Some((score, since)) = &self.pending
            && score.matches(pattern)
        {
            if since.elapsed() >= EDIT_DELAY {
                return self.pending.take().map(|(score, _)| score);
            }
        } else {
            self.pending = Some((Score::edited(pattern), Instant::now()));
        }
        refresh.then(|| Score::playing(pattern))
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
        let mut audition = audition::Audition::default();
        let mut scenes = crate::visuals::Scenes::default();
        let mut pending = None;
        let mut previous = None;
        let mut loaded = controls.bank.revision.load(Ordering::Acquire);
        let mut epoch = None;
        loop {
            while link.retired.pop().is_some() {}
            if link.stop.load(Ordering::Acquire) || &settings::current().library != options {
                return;
            }
            monitor.preview.next(&mut pending);
            if let Some(request) = &pending {
                let result = audition.render(
                    &request.name,
                    request.variant,
                    self.rate,
                    self.lookup(Some(&request.name)),
                    self.library(),
                );
                if !matches!(result, Ok(None)) || request.since.elapsed() >= Duration::from_secs(20)
                {
                    monitor.report.lock().expect("report").preview_error = match result {
                        Ok(Some(pcm)) => {
                            monitor.preview.publish(request, pcm);
                            None
                        }
                        Ok(None) => Some((request.id, "Sample preview timed out".into())),
                        Err(error) => Some((request.id, error)),
                    };
                    pending = None;
                }
            }
            let position = monitor.position().floor() as i64;
            let bpm = monitor.tempo();
            let now = (bpm * 10.).round() as u32;
            let settled = self.library().map(SampleLibrary::settled_epoch);
            let refresh_all = previous != Some(now);
            let samples_changed = settled != epoch;
            if previous.is_none() || samples_changed {
                let sounds = crate::catalog::sections(self.library());
                monitor.report.lock().expect("report").sounds = sounds;
            }
            epoch = settled;
            previous = Some(now);
            let revision = controls.bank.revision.load(Ordering::Acquire);
            let restored = loaded != revision;
            let active = controls.slot();
            for index in 0..SLOTS {
                if link.stop.load(Ordering::Acquire) {
                    return;
                }
                let slot = (active + index) % SLOTS;
                let draft = &mut drafts[slot];
                let refresh = refresh_all
                    || (samples_changed && (draft.loading || draft.failed))
                    || !draft.coverage.contains(&position);
                let (source, playing) = {
                    let bank = controls.bank.slots();
                    let pattern = &bank[slot];
                    let Some(source) = draft.request(pattern, refresh, restored) else {
                        continue;
                    };
                    (source, Score::playing(pattern))
                };
                // Keep recent bars for short loops and transport restarts.
                let history =
                    if draft.coverage.contains(&position) || draft.coverage.end == position {
                        (draft.coverage.end - draft.coverage.start) / 2
                    } else {
                        0
                    };
                let start = if restored && (0..LOOKAHEAD).contains(&position) {
                    0
                } else {
                    (position - history).max(0).min(position)
                };
                let end = start + LOOKAHEAD;
                let cps = bpm / 240.;
                let mut feedback = Feedback {
                    checked: source.clone(),
                    ..Feedback::default()
                };
                let result = self.prepare(&source, start..end, cps, &mut feedback, &link.stop);
                draft.loading = feedback.loading;
                draft.failed = result.is_err();
                let window = match result {
                    Ok(window) if draft.pending.is_some() => Some(window),
                    Ok(window) => {
                        let mut bank = controls.bank.slots();
                        if !source.matches(&bank[slot]) {
                            continue;
                        }
                        bank[slot].playing = Arc::clone(&source.text);
                        bank[slot].playing_language = source.language;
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
                if window.is_some() {
                    scenes.record(slot, &mut self.session);
                } else if restored {
                    scenes.clear(slot);
                }
                if draft.pending.is_none() {
                    draft.checked = Some(source);
                    let mut report = monitor.report.lock().expect("report");
                    if let Some(window) = &window {
                        feedback.routes = Arc::clone(&window.routes);
                    } else if !restored {
                        feedback.routes = Arc::clone(&report.slots[slot].routes);
                    }
                    report.slots[slot] = feedback;
                }
                if let Some(mut window) = window {
                    window.revision = revision;
                    let limit = window.span.end as i64;
                    if limit <= position {
                        draft.coverage = 0..0;
                    } else {
                        draft.coverage = start..(position + ((limit - position) / 2).max(1));
                    }
                    let update = self.update(slot, window);
                    for (id, sample) in &update.samples {
                        if let Some(sample) = sample {
                            audition.remember(*id, sample);
                        }
                    }
                    link.send(update);
                } else if restored || refresh {
                    if restored {
                        link.send(Update {
                            slot,
                            window: None,
                            samples: Vec::new(),
                        });
                    }
                    draft.coverage = position..position + 1;
                }
            }
            loaded = revision;
            scenes.tick(active, monitor);
            if !drafts.iter().any(|d| d.loading) {
                controls.bank.prepared.store(revision, Ordering::Release);
                link.primed.store(true, Ordering::Release);
            }
            thread::park_timeout(if monitor.running.load(Ordering::Relaxed) {
                Duration::from_millis(5)
            } else {
                POLL
            });
        }
    }

    fn lookup(&self, name: Option<&str>) -> &dyn SampleLookup {
        match self.library() {
            Some(library) if name != Some("bd") || library.knows("bd") => library,
            _ => &voice::BundledOnly,
        }
    }

    fn prepare(
        &mut self,
        score: &Score,
        span: Range<i64>,
        cps: f64,
        feedback: &mut Feedback,
        stop: &AtomicBool,
    ) -> Result<Window, String> {
        let source = &*score.text;
        let language = score.language;
        self.session.take_pending_hydra();
        let mut window = Window {
            revision: 0,
            source: Arc::clone(&score.text),
            span: span.start as f64..span.end as f64,
            cps,
            notes: Vec::new(),
            messages: Vec::new(),
            routes: Arc::default(),
            voices: Vec::new(),
            rooms: Vec::new(),
            instruments: Vec::new(),
        };
        if source.trim().is_empty() {
            return Ok(window);
        }
        if language == Language::Strudel {
            feedback.requests =
                permissions::requested(source, self.session.config(), self.has_scripts);
            if !feedback.requests.is_empty() {
                return Err("Permission needed".into());
            }
        }
        let banks = self.library().filter(|s| s.knows("bd"));
        let context = lint::LintContext {
            input_channels: Some(crate::TRACK_CHANNELS),
            ..Default::default()
        };
        if let Some(issue) = lint::lint_with(source, language, banks, &context)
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
            .evaluate_playable_cancellable(source, language, stop);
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
        let synths = self.session.supercollider_preset_names();
        let locations = locations::Locations::new(score, &synths);
        let span_start = span.start;
        let routes = Arc::get_mut(&mut window.routes).expect("unpublished routes");
        let mut pitched = false;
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
            if feedback.highlights.len() + count > MAX_NOTES {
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
                let ranges = || locations.ranges(&hap.context, &value);
                feedback.highlights.push(Highlight {
                    time: at..at + duration.max(0.04 * cps),
                    ranges: ranges().collect(),
                });
                if let Some(port) = value.get("midiport") {
                    let channel = midi::plan(&mut window.messages, &value, at, duration, cps)?;
                    routes.channels[channel].get_or_insert_with(|| {
                        port.as_str()
                            .filter(|name| !name.is_empty() && *name != "0")
                            .unwrap_or("Note Output")
                            .to_owned()
                    });
                    continue;
                }
                let name = value.get("s").and_then(|sound| sound.as_str());
                let samples = self.lookup(name);
                let lookup = (!synths.is_empty()).then(|| self.session.instrument_lookup(samples));
                let event = match voice::resolve_voice_with_samples_detailed(
                    &value,
                    window.notes.len() as u64,
                    duration / cps,
                    0.,
                    at,
                    self.rate,
                    cps,
                    lookup.as_ref().map_or(samples, |lookup| lookup),
                ) {
                    Ok(event) => event,
                    Err(VoiceError::SampleLoading(_)) => {
                        feedback.loading = true;
                        continue;
                    }
                    Err(e) => {
                        feedback.range = ranges().next();
                        return Err(e.to_string());
                    }
                };
                let mut voice = event.into_prepared();
                if let Some(insert) = voice.controls.instrument {
                    // Session keys grow across edits. Reuse a fixed pool of backend chains.
                    let copies = &mut window.instruments;
                    let slot = copies
                        .iter()
                        .flatten()
                        .position(|s| s.key() == insert.key)
                        .unwrap_or(copies.len());
                    if slot == copies.len() {
                        if slot == MAX_INSERT_BUSES {
                            return Err("Too many instruments in one pattern".into());
                        }
                        let synth = self
                            .session
                            .supercollider_insert(insert.key)
                            .ok_or("Could not prepare instrument")?;
                        copies.push(Some(synth));
                    }
                    voice.controls.insert_chain = Some(voice::sc_chain_id(slot as u32));
                }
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
                let orbit = usize::from(voice.controls.orbit);
                match voice.synth {
                    Some(rustel_engine::audio::SynthSource::Bus { bus }) => {
                        routes.orbits[orbit].get_or_insert_with(|| format!("Bus {bus}"));
                    }
                    Some(rustel_engine::audio::SynthSource::Input { channel }) => {
                        if usize::from(channel) >= crate::TRACK_CHANNELS {
                            feedback.range = ranges().next();
                            return Err(format!(
                                "Use in:0 through in:{}",
                                crate::TRACK_CHANNELS - 1
                            ));
                        }
                        routes.orbits[orbit]
                            .get_or_insert_with(|| crate::input_name(usize::from(channel)));
                    }
                    _ if voice
                        .controls
                        .instrument
                        .is_some_and(|i| i.note().is_none()) =>
                    {
                        routes.orbits[orbit].get_or_insert_with(|| "SuperCollider".into());
                    }
                    _ => {
                        let has_pitch = value.get("note").is_some();
                        if routes.preferred.is_none() || (has_pitch && !pitched) {
                            routes.preferred = Some(orbit);
                            pitched = has_pitch;
                            routes.keys[orbit] = None;
                        }
                        if routes.keys[orbit].is_none() {
                            routes.keys[orbit] = Some(index);
                            let synth = value
                                .get("sc_synth")
                                .and_then(|id| id.as_f64())
                                .and_then(|id| synths.get(id as usize))
                                .map(String::as_str)
                                .or_else(|| value.get("scsynth").and_then(|s| s.as_str()));
                            routes.orbits[orbit] =
                                Some(synth.or(name).unwrap_or("triangle").into());
                        }
                    }
                }
            }
        }
        if feedback.loading {
            return Err("Loading samples…".into());
        }
        window.notes.sort_by(|a, b| a.cycle.total_cmp(&b.cycle));
        window.messages.sort_by(|a, b| a.cycle.total_cmp(&b.cycle));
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
