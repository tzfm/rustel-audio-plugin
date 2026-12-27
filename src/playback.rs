use std::{
    mem,
    sync::{Arc, atomic::Ordering},
    thread,
    time::{Duration, Instant},
};

use nice_plug::prelude::*;
use rustel_engine::audio::{AudioBackend, ScalarBackend};

use crate::engine::{Window, Worker};
use crate::pattern::{Controls, Monitor, SLOTS};

pub(super) struct Player {
    worker: Worker,
    windows: [Option<Window>; SLOTS],
    backend: Box<ScalarBackend>,
    frame: u64,
    next: Option<f64>,
    last_slot: usize,
    manual_next: Option<i64>,
}

impl Player {
    pub fn start(
        config: &BufferConfig,
        controls: Arc<Controls>,
        monitor: Arc<Monitor>,
    ) -> Result<Self, String> {
        let rate = config.sample_rate.round() as u32;
        let worker = Worker::start(rate, controls, monitor)?;
        let mut backend = Box::new(ScalarBackend::prepared(rate, 64)?);
        backend.forbid_inline_reverb();
        let mut player = Self {
            worker,
            backend,
            windows: std::array::from_fn(|_| None),
            frame: 0,
            next: None,
            last_slot: 0,
            manual_next: None,
        };
        let deadline = Instant::now() + Duration::from_secs(1);
        while !player.worker.primed() && Instant::now() < deadline {
            player.receive();
            thread::sleep(Duration::from_millis(1));
        }
        player.receive();
        Ok(player)
    }

    fn receive(&mut self) {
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
                }
                if let Some(window) = current {
                    window.swap_rooms(&mut self.backend);
                }
            }
            if let (Some(previous), Some(incoming)) = (current.as_mut(), update.window.as_mut()) {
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
                window.swap_rooms(&mut self.backend);
            }
            mem::swap(current, &mut update.window);
        });
    }

    pub fn reset(&mut self) {
        self.backend.reset_at(0);
        self.frame = 0;
        self.next = None;
        self.manual_next = None;
    }

    pub fn render(
        &mut self,
        buffer: &mut Buffer,
        transport: &Transport,
        controls: &Controls,
        monitor: &Monitor,
    ) {
        self.receive();
        let rate = f64::from(transport.sample_rate);
        let synced = controls.sync.value();
        let bpm = if synced {
            transport
                .tempo
                .filter(|v| v.is_finite() && *v > 0.)
                .unwrap_or(120.)
        } else {
            f64::from(controls.tempo.value().clamp(20., 400.))
        };
        let cps = bpm / 240.;
        let per_frame = cps / rate;
        let samples = transport.pos_samples();
        let position = if synced {
            transport
                .pos_beats()
                .map(|beats| beats / 4.)
                .or_else(|| transport.pos_seconds().map(|seconds| seconds * cps))
        } else if self.manual_next.is_some() && samples == self.manual_next {
            self.next
        } else {
            transport.pos_seconds().map(|seconds| seconds * cps)
        };
        let start = position
            .filter(|v| v.is_finite() && v.abs() < 1e10)
            .or(self.next)
            .unwrap_or(0.);
        monitor.bpm.store(bpm.to_bits(), Ordering::Relaxed);
        monitor.cycle.store(start.to_bits(), Ordering::Relaxed);
        if !transport.playing || controls.bypass.value() {
            if self.next.is_some() {
                self.reset();
            }
            monitor.stop();
            for channel in buffer.as_slice() {
                channel.fill(0.);
            }
            return;
        }
        let slot = controls.slot();
        if self.last_slot != slot
            || self
                .next
                .is_some_and(|end| (start - end).abs() > per_frame * 1.5)
        {
            self.reset();
        }
        if self.last_slot != slot {
            if let Some(window) = &mut self.windows[self.last_slot] {
                window.swap_rooms(&mut self.backend);
            }
            if let Some(window) = &mut self.windows[slot] {
                window.swap_rooms(&mut self.backend);
            }
            self.last_slot = slot;
        }
        monitor.running.store(true, Ordering::Relaxed);
        let frames = buffer.samples();
        let [left, right] = buffer.as_slice() else {
            return;
        };
        let mut peaks = [0_f32; 2];
        let mut stereo = [0_f32; 256];
        for offset in (0..frames).step_by(128) {
            let count = (frames - offset).min(128);
            let cycle = start + offset as f64 * per_frame;
            if let Some(window) = &self.windows[slot] {
                window.schedule(&mut self.backend, self.frame, cycle, count, cps, per_frame);
            }
            self.backend.process_block(&mut stereo[..count * 2], count);
            let mut peak_gain = 0_f32;
            for (index, pair) in stereo.as_chunks::<2>().0.iter().take(count).enumerate() {
                let db = controls.gain.smoothed.next().clamp(-60., 6.);
                let gain = if db <= -60. { 0. } else { util::db_to_gain(db) };
                peak_gain = peak_gain.max(gain);
                let l = pair[0] * gain;
                let r = pair[1] * gain;
                left[offset + index] = if l.is_finite() { l } else { 0. };
                right[offset + index] = if r.is_finite() { r } else { 0. };
                peaks[0] = peaks[0].max(l.abs());
                peaks[1] = peaks[1].max(r.abs());
            }
            for (meter, peak) in monitor.orbits.iter().zip(self.backend.take_orbit_peaks()) {
                if peak > 0. {
                    meter.fetch_max((peak * peak_gain).to_bits(), Ordering::Relaxed);
                }
            }
            self.frame += count as u64;
        }
        for (meter, peak) in monitor.peaks.iter().zip(peaks) {
            meter.fetch_max(peak.to_bits(), Ordering::Relaxed);
        }
        self.next = Some(start + frames as f64 * per_frame);
        self.manual_next = samples
            .filter(|_| !synced)
            .and_then(|pos| pos.checked_add(frames as i64));
    }
}

impl Window {
    fn swap_rooms(&mut self, backend: &mut ScalarBackend) {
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
        step: f64,
    ) {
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
            backend.arm_duck_at(event.onset_frame, event.controls.duck);
            backend.try_note_prepared(event);
        }
    }
}
