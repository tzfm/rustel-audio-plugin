use std::{
    mem,
    sync::{Arc, atomic::Ordering},
    thread,
    time::{Duration, Instant},
};

use nice_plug::prelude::*;
use rustel_engine::audio::{
    AudioBackend, CompactKabelControls, InsertSlot, MAX_INSERT_BUSES, OnsetEvent, ScalarBackend,
    SynthSource, input::InputRing,
};
use rustel_engine::voice::sc_chain_id;

use crate::engine::{Window, Worker};
use crate::midi::Output;
use crate::pattern::{Controls, Monitor, SLOTS};
use crate::preview::Clip;
use crate::{Rustel, TRACK_CHANNELS};

mod keyboard;
use keyboard::Keyboard;

enum Clock {
    Stopped,
    Preview(f64),
    Host { cycle: f64, sample: Option<i64> },
}

impl Clock {
    fn host_position(&self, transport: &Transport, synced: bool, cps: f64) -> (f64, bool) {
        let (next, expected) = match *self {
            Self::Host { cycle, sample } => (Some(cycle), sample),
            _ => (None, None),
        };
        let timeline = transport.pos_samples.zip(expected);
        let position = if let Some(beats) = transport.pos_beats.filter(|_| synced) {
            Some(beats / 4.)
        } else if timeline.is_some_and(|(sample, next)| sample == next) {
            next
        } else {
            transport.pos_seconds().map(|seconds| seconds * cps)
        };
        let start = position
            .filter(|v| v.is_finite() && v.abs() < 1e10)
            .or(next)
            .unwrap_or(0.);
        // A tempo change can correct the beat position between contiguous audio blocks.
        let reset = match self {
            Self::Stopped => false,
            Self::Preview(_) => true,
            Self::Host { .. } if !transport.playing => true,
            Self::Host { cycle, .. } => match timeline {
                Some((sample, next)) => sample != next,
                None => (start - cycle).abs() > cps / f64::from(transport.sample_rate) * 1.5,
            },
        };
        (start, reset)
    }
}

pub(super) struct Player {
    worker: Worker,
    windows: [Option<Window>; SLOTS],
    parked: [Option<Window>; SLOTS],
    backend: Box<ScalarBackend>,
    track: Arc<InputRing>,
    preview: Option<Clip>,
    frame: u64,
    revision: u64,
    clock: Clock,
    host_bpm: f64,
    last_slot: usize,
    keyboard: Keyboard,
    midi: Output,
}

impl Player {
    pub fn start(
        config: &BufferConfig,
        controls: Arc<Controls>,
        monitor: Arc<Monitor>,
    ) -> Result<Self, String> {
        let rate = config.sample_rate.round() as u32;
        monitor.visuals.set_sample_rate(rate);
        monitor.preview.cancel();
        let worker = Worker::start(rate, controls, monitor)?;
        let mut backend = Box::new(ScalarBackend::prepared(rate, 64)?);
        let chains: [_; MAX_INSERT_BUSES] = std::array::from_fn(|i| sc_chain_id(i as u32));
        backend.set_named_insert_chains(1, &chains);
        backend.render_prepared(config.process_mode == ProcessMode::Offline);
        backend.capture_stems();
        let track = Arc::new(InputRing::new());
        track.set_channels(TRACK_CHANNELS);
        track.set_sample_rate(rate);
        backend.set_input(Some(Arc::clone(&track)));
        let mut player = Self {
            worker,
            backend,
            track,
            preview: (config.process_mode != ProcessMode::Offline).then(Clip::default),
            windows: std::array::from_fn(|_| None),
            parked: std::array::from_fn(|_| None),
            frame: 0,
            revision: 0,
            clock: Clock::Stopped,
            host_bpm: 120.,
            last_slot: 0,
            keyboard: Keyboard::default(),
            midi: Output::default(),
        };
        player.prepare()?;
        Ok(player)
    }

    // Called at activation or during an offline bounce, never from live playback.
    fn prepare(&mut self) -> Result<(), &'static str> {
        let request = self.worker.request();
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            self.receive(None);
            if self.worker.completed(request)? {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err("Timed out preparing samples");
            }
            thread::sleep(Duration::from_millis(1));
        }
    }

    fn receive(&mut self, host: Option<f64>) {
        self.worker.receive(|update| {
            for (id, sample) in &mut update.samples {
                if let Some(pcm) = sample.take() {
                    *sample = self.backend.install_sample(*id, pcm).unwrap_or_else(Some);
                }
            }
            let current = &mut self.windows[update.slot];
            let active = update.slot == self.last_slot;
            if active {
                if update.window.as_ref().is_none_or(|w| w.notes.is_empty()) {
                    self.backend.reset_at(self.frame);
                    self.keyboard = Keyboard::default();
                }
                if let Some(window) = current {
                    window.swap_resources(&mut self.backend);
                }
            }
            if let (Some(previous), Some(incoming)) = (current.as_mut(), update.window.as_mut()) {
                if Arc::ptr_eq(&previous.source, &incoming.source) {
                    for new in &mut incoming.instruments {
                        if let Some(old) = previous.instruments.iter_mut().find(|old| {
                            old.orbit == new.orbit
                                && matches!((&old.synth, &new.synth), (Some(a), Some(b)) if a.key() == b.key())
                        }) {
                            mem::swap(old, new);
                        }
                    }
                }
                for (orbit, room) in &mut incoming.rooms {
                    if let Some((_, old)) = previous.rooms.iter_mut().find(|(id, _)| id == orbit)
                        && let (Some(a), Some(b)) = (old.as_ref(), room.as_ref())
                        && a.params() == b.params()
                    {
                        mem::swap(old, room);
                    }
                }
            }
            if active && let Some(window) = &mut update.window {
                window.swap_resources(&mut self.backend);
            }
            mem::swap(current, &mut update.window);
            // Keep the DAW's prepared notes when the preview moves the worker back to zero.
            if let (Some(at), Some(old), Some(new)) = (host, &update.window, current.as_ref())
                && old.span.contains(&at)
                && !new.span.contains(&at)
                && Arc::ptr_eq(&old.source, &new.source)
            {
                mem::swap(&mut self.parked[update.slot], &mut update.window);
            }
            let parked = &mut self.parked[update.slot];
            if let (Some(active), Some(saved)) = (current, parked.as_ref())
                && active.revision == saved.revision
                && Arc::ptr_eq(&active.source, &saved.source)
            {
                return None;
            }
            parked.take()
        });
    }

    pub fn reset(&mut self) {
        self.backend.reset_at(0);
        if let Some(clip) = &mut self.preview {
            clip.stop();
        }
        self.frame = 0;
        self.clock = Clock::Stopped;
        self.keyboard = Keyboard::default();
    }

    pub fn render(
        &mut self,
        buffer: &mut Buffer,
        aux: &mut AuxiliaryBuffers,
        context: &mut impl ProcessContext<Rustel>,
        controls: &Controls,
        monitor: &Monitor,
    ) -> Result<(), &'static str> {
        let transport = context.transport();
        let bypass = controls.bypass.value();
        monitor.set_preview_available(
            self.preview.is_some() && !bypass && !transport.playing && !transport.recording,
        );
        let local = monitor.previewing();
        let playing = transport.playing || local;
        let sample = transport.pos_samples;
        let rate = f64::from(transport.sample_rate);
        let synced = controls.sync.value();
        if let Some(tempo) = transport.tempo.filter(|v| v.is_finite() && *v > 0.) {
            self.host_bpm = tempo;
        }
        let bpm = if synced {
            self.host_bpm
        } else {
            f64::from(controls.tempo.value().clamp(20., 400.))
        };
        let cps = bpm / 240.;
        let per_frame = cps / rate;
        let (host, reset) = self.clock.host_position(transport, synced, cps);
        self.receive(Some(host));
        let (start, reset) = match (&self.clock, local) {
            (Clock::Preview(cycle), true) => (*cycle, false),
            (_, true) => (0., true),
            (_, false) => (host, reset),
        };
        monitor.bpm.store(bpm.to_bits(), Ordering::Relaxed);
        monitor.cycle.store(start.to_bits(), Ordering::Relaxed);
        let slot = controls.slot();
        let revision = controls.bank.revision.load(Ordering::Acquire);
        if self.last_slot != slot
            || revision != self.revision
            || reset
            || (bypass && self.frame != 0)
        {
            self.reset();
            self.revision = revision;
            monitor.clear_peaks();
        }
        let restore = !local
            && self.parked[slot].as_ref().is_some_and(|parked| {
                parked.revision == revision
                    && parked.span.contains(&start)
                    && self.windows[slot].as_ref().is_some_and(|current| {
                        !current.span.contains(&start)
                            && Arc::ptr_eq(&current.source, &parked.source)
                    })
            });
        if self.last_slot != slot || restore {
            if let Some(window) = &mut self.windows[self.last_slot] {
                window.swap_resources(&mut self.backend);
            }
            if restore {
                mem::swap(&mut self.windows[slot], &mut self.parked[slot]);
            }
            if let Some(window) = &mut self.windows[slot] {
                window.swap_resources(&mut self.backend);
            }
            self.last_slot = slot;
        }
        monitor.running.store(playing && !bypass, Ordering::Relaxed);
        let frames = buffer.samples();
        let mut input = context.next_event();
        if let Some(clip) = &mut self.preview {
            if bypass {
                monitor.preview.cancel();
                clip.stop();
            } else {
                monitor.preview.receive(clip);
            }
        }
        let idle = !playing && self.frame == 0 && input.is_none();
        let silent = bypass || (idle && !self.preview.as_ref().is_some_and(Clip::playing));
        if bypass || idle {
            aux.outputs.iter_mut().for_each(silence);
        }
        let mut peaks = [0_f32; 2];
        let mut inputs = [0_f32; TRACK_CHANNELS];
        let mut stereo = [0_f32; 256];
        let mut gains = [0_f32; 128];
        let mut offset = 0;
        let mut end = 0;
        while offset < frames {
            let cycle = start + offset as f64 * per_frame;
            if offset == end {
                end = frames;
                if playing && !bypass && self.preview.is_none() {
                    let at = cycle + per_frame * 1e-6;
                    let covers = |w: &&Window| {
                        w.revision == revision && w.span.contains(&at) && w.cps == cps
                    };
                    if self.windows[slot].as_ref().filter(covers).is_none() {
                        monitor.cycle.store(at.to_bits(), Ordering::Relaxed);
                        self.prepare()?;
                    }
                    let window = self.windows[slot]
                        .as_ref()
                        .filter(covers)
                        .ok_or("Pattern is unavailable for offline rendering")?;
                    let boundary = ((window.span.end - start) / per_frame - 1e-6).ceil() as usize;
                    end = frames.min(boundary.max(offset + 1));
                }
                let messages = self.windows[slot]
                    .as_ref()
                    .filter(|w| {
                        w.revision == revision && w.span.contains(&(cycle + per_frame * 1e-6))
                    })
                    .map_or(&[][..], |w| w.messages.as_slice());
                if offset == 0 && (matches!(self.clock, Clock::Stopped) || messages.is_empty()) {
                    self.midi.flush(context);
                }
                if playing && !bypass {
                    self.midi
                        .render(context, messages, cycle, per_frame, offset..end);
                }
            }
            let count = (end - offset).min(128);
            let ring = (!idle && !bypass).then_some(self.track.as_ref());
            feed_track(ring, buffer, aux.inputs, offset, count, &mut inputs);
            if silent {
                offset += count;
                continue;
            }
            let window = self.windows[slot]
                .as_ref()
                .filter(|w| w.revision == revision);
            let instrument = window.and_then(|w| {
                let orbit = w.routes.input(controls.keys.value())?;
                w.voices.get(w.routes.keys[orbit]?)
            });
            if playing && let Some(window) = window {
                window.schedule(&mut self.backend, self.frame, cycle, count, cps, rate);
            }
            self.keyboard.release(&mut self.backend, self.frame);
            while let Some(event) = input {
                let timing = event.timing() as usize;
                if timing >= offset + count {
                    break;
                }
                let frame = self.frame + timing.saturating_sub(offset) as u64;
                self.keyboard
                    .handle(event, instrument, &mut self.backend, frame, rate, monitor);
                input = context.next_event();
                // A retrigger at the same sample replaces the old note itself.
                if input.is_none_or(|next| next.timing() != event.timing()) {
                    self.keyboard.release(&mut self.backend, frame);
                }
            }
            let block = &mut stereo[..count * 2];
            if idle {
                block.fill(0.);
            } else {
                let missing = self.backend.missing_sample_events();
                self.backend.process_block(block, count);
                if self.preview.is_none() && self.backend.missing_sample_events() != missing {
                    return Err("Sample unavailable during offline rendering");
                }
                self.frame += count as u64;
            }
            if let Some(clip) = &mut self.preview {
                clip.mix(block);
            }
            let mut peak_gain = 0_f32;
            let gains = &mut gains[..count];
            for gain in &mut *gains {
                let db = controls.gain.smoothed.next().clamp(-60., 6.);
                *gain = if db <= -60. { 0. } else { util::db_to_gain(db) };
                peak_gain = peak_gain.max(*gain);
            }
            write_pair(buffer, offset, &stereo, gains, Some(&mut peaks));
            if !idle && let Some(stems) = self.backend.stems() {
                for (orbit, output) in aux.outputs.iter_mut().enumerate() {
                    write_pair(output, offset, stems.orbit(orbit, count), gains, None);
                }
            }
            offset += count;
            for (meter, peak) in monitor.orbits.iter().zip(self.backend.take_orbit_peaks()) {
                if peak > 0. {
                    meter.fetch_max((peak * peak_gain).to_bits(), Ordering::Relaxed);
                }
            }
        }
        monitor.input_peaks(revision, &inputs);
        if silent {
            silence(buffer);
            return Ok(());
        }
        if playing
            && self.preview.is_some()
            && let [left, right] = buffer.as_slice_immutable()
        {
            monitor.visuals.audio(left, right);
        }
        for (meter, peak) in monitor.peaks.iter().zip(peaks) {
            meter.fetch_max(peak.to_bits(), Ordering::Relaxed);
        }
        let next = start + frames as f64 * per_frame;
        self.clock = if local {
            let waiting = start == 0.
                && self.windows[slot]
                    .as_ref()
                    .is_none_or(|w| !w.span.contains(&start));
            Clock::Preview(if waiting { 0. } else { next })
        } else if playing {
            Clock::Host {
                cycle: next,
                sample: sample.and_then(|pos| pos.checked_add(frames as i64)),
            }
        } else {
            Clock::Stopped
        };
        Ok(())
    }
}

fn feed_track(
    ring: Option<&InputRing>,
    main: &Buffer,
    aux: &[Buffer],
    offset: usize,
    count: usize,
    peaks: &mut [f32; TRACK_CHANNELS],
) {
    let mut block = [[0.; TRACK_CHANNELS]; 128];
    let frames = &mut block[..count];
    for (i, (port, pair)) in std::iter::once(main)
        .chain(aux)
        .zip(peaks.as_chunks_mut::<2>().0)
        .enumerate()
    {
        for (side, (channel, peak)) in port.as_slice_immutable().iter().zip(pair).enumerate() {
            let Some(samples) = channel.get(offset..offset + count) else {
                continue;
            };
            for (frame, &sample) in frames.iter_mut().zip(samples) {
                if sample.is_finite() {
                    frame[i * 2 + side] = sample;
                    *peak = peak.max(sample.abs());
                }
            }
        }
    }
    if let Some(ring) = ring {
        ring.write(frames.as_flattened(), TRACK_CHANNELS);
    }
}

fn silence(buffer: &mut Buffer) {
    for channel in buffer.as_slice() {
        channel.fill(0.);
    }
}

fn write_pair(
    buffer: &mut Buffer,
    offset: usize,
    stereo: &[f32],
    gains: &[f32],
    mut peaks: Option<&mut [f32; 2]>,
) {
    let [left, right] = buffer.as_slice() else {
        return;
    };
    for (i, ([l, r], gain)) in stereo.as_chunks::<2>().0.iter().zip(gains).enumerate() {
        let l = l * gain;
        let r = r * gain;
        left[offset + i] = if l.is_finite() { l } else { 0. };
        right[offset + i] = if r.is_finite() { r } else { 0. };
        if let Some(level) = &mut peaks {
            level[0] = level[0].max(l.abs());
            level[1] = level[1].max(r.abs());
        }
    }
}

impl Window {
    fn swap_resources(&mut self, backend: &mut ScalarBackend) {
        for (index, instrument) in self.instruments.iter_mut().enumerate() {
            let slot = InsertSlot::instrument(sc_chain_id(index as u32));
            instrument.synth = match instrument.synth.take() {
                Some(synth) => backend.install_insert(slot, synth),
                None => backend.take_insert(slot),
            };
        }
        for (orbit, room) in &mut self.rooms {
            *room = match room.take() {
                Some(reverb) => backend.install_reverb(*orbit, reverb),
                None => backend.clear_reverb(*orbit),
            };
        }
    }

    fn schedule(
        &self,
        backend: &mut ScalarBackend,
        frame: u64,
        start: f64,
        frames: usize,
        cps: f64,
        rate: f64,
    ) {
        let step = cps / rate;
        // The first sample at or after an onset owns the note, including at a block edge.
        let first = self
            .notes
            .partition_point(|note| note.cycle <= start - step + step * 1e-6);
        for note in &self.notes[first..] {
            let delta = (note.cycle - start) / step;
            let offset = (delta - 1e-6).ceil().max(0.) as u64;
            if offset >= frames as u64 {
                break;
            }
            let mut event = self.voices[note.voice];
            event.onset_frame = frame + offset;
            event.onset_lead = (offset as f64 - delta).clamp(0., 1.) as f32;
            event.duration_secs *= (self.cps / cps) as f32;
            if let Some(insert) = &mut event.controls.instrument
                && let Some(mut gate) = insert.note()
            {
                gate.frames = (f64::from(gate.frames) * self.cps / cps).round().max(1.) as u32;
                *insert = insert.with_note(gate);
            }
            place_gates(&mut event, rate);
            backend.arm_duck_at(event.onset_frame, event.controls.duck);
            backend.try_note_prepared(event);
        }
    }
}

// The synth and its modulators run on the backend clock, which restarts on seeks and slot changes.
fn place_gates(event: &mut OnsetEvent<CompactKabelControls>, rate: f64) {
    let start = (event.onset_frame as f64 - f64::from(event.onset_lead)) / rate;
    let gate = start + f64::from(event.duration_secs);
    let controls = &mut event.controls;
    let end = gate + f64::from(controls.modulator_release_secs);
    controls.worklet_begin_secs = start as f32;
    controls.filter_lfo_end_secs = gate as f32;
    controls.lfo_end_secs = end as f32;
    if let Some(SynthSource::Pulse {
        width_lfo: Some(lfo),
        ..
    }) = &mut event.synth
    {
        lfo.time_secs = start as f32;
    }
    let stages = controls
        .fx_stages
        .iter_mut()
        .flatten()
        .map(|s| (&mut s.kabel, &mut s.phaser));
    for (kabel, phaser) in
        std::iter::once((&mut controls.kabel, &mut controls.phaser)).chain(stages)
    {
        if let Some(kabel) = kabel {
            kabel.start_secs = start;
            kabel.gate_end_secs = gate;
            kabel.end_secs = end;
        }
        if let Some(phaser) = phaser {
            phaser.time_secs = start as f32;
        }
    }
}
