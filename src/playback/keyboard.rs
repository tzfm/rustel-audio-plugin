use crate::pattern::Monitor;
use nice_plug::prelude::NoteEvent;
use rustel_engine::{
    audio::{CompactKabelControls, OnsetEvent, ScalarBackend},
    core::util::midi_to_freq,
};

type Voice = OnsetEvent<CompactKabelControls>;

#[derive(Default)]
pub(super) struct Keyboard {
    channels: [Channel; 16],
    pending: bool,
}

#[derive(Default)]
struct Channel {
    held: u128,
    release: u128,
    pedal: bool,
}

// Keep the keyboard's choke groups outside the ordinary sample cut numbers.
fn group(channel: usize, key: u8) -> f32 {
    -65536. - (channel * 128 + usize::from(key)) as f32
}

impl Keyboard {
    pub fn handle(
        &mut self,
        event: NoteEvent<()>,
        instrument: Option<&Voice>,
        backend: &mut ScalarBackend,
        frame: u64,
        rate: f64,
        monitor: &Monitor,
    ) {
        match event {
            NoteEvent::NoteOn {
                channel,
                key,
                velocity,
                ..
            } if velocity > 0. => {
                let (Some(ch), Some(key)) = (channel.number(), key.number()) else {
                    return;
                };
                monitor.last_key.store(
                    (u32::from(ch) + 1) << 8 | u32::from(key),
                    std::sync::atomic::Ordering::Relaxed,
                );
                let Some(voice) = instrument else { return };
                let channel = usize::from(ch);
                let mut note = *voice;
                note.onset_frame = frame;
                note.onset_lead = 0.;
                note.freq_hz = midi_to_freq(f64::from(key)) as f32;
                if let Some(sample) = &mut note.sample {
                    sample.playback_rate *= note.freq_hz / midi_to_freq(60.) as f32;
                }
                if let Some(insert) = &mut note.controls.instrument
                    && let Some(mut gate) = insert.note()
                {
                    gate.pitch = f32::from(key);
                    gate.velocity *= velocity.min(1.);
                    *insert = insert.with_note(gate);
                }
                note.controls.velocity *= velocity.min(1.);
                note.cut = Some(group(channel, key));
                note.duration_secs = f32::INFINITY;
                super::place_gates(&mut note, rate);
                if backend.try_note_prepared(note) {
                    let state = &mut self.channels[channel];
                    state.held |= 1 << key;
                    state.release &= !(1 << key);
                }
            }
            NoteEvent::NoteOff { channel, key, .. }
            | NoteEvent::NoteOn { channel, key, .. }
            | NoteEvent::Choke { channel, key, .. } => {
                for (i, state) in self.channels.iter_mut().enumerate() {
                    if channel.number().is_some_and(|n| usize::from(n) != i) {
                        continue;
                    }
                    let mask = key.number().map_or(u128::MAX, |n| 1 << n);
                    state.release |= state.held & mask;
                    state.held &= !mask;
                    if matches!(event, NoteEvent::Choke { .. }) {
                        state.pedal = false;
                    }
                    self.pending |= !state.pedal;
                }
            }
            NoteEvent::MidiCC {
                channel,
                cc: cc @ (64 | 120 | 123),
                value,
                ..
            } => {
                let i = usize::from(channel);
                let state = &mut self.channels[i];
                if cc != 64 {
                    state.release |= state.held;
                    state.held = 0;
                }
                state.pedal = cc == 64 && value >= 0.5;
                self.pending |= !state.pedal;
            }
            _ => {}
        }
    }

    pub fn take_releasing(&mut self) -> Self {
        let mut keys = std::mem::take(self);
        for channel in &mut keys.channels {
            channel.release |= channel.held;
            channel.held = 0;
            channel.pedal = false;
        }
        keys.pending = true;
        keys
    }

    pub fn release(&mut self, backend: &mut ScalarBackend, frame: u64) {
        if self.pending {
            self.pending = false;
            for (i, channel) in self.channels.iter_mut().enumerate() {
                if !channel.pedal {
                    self.pending |= !channel.drain(i, backend, frame);
                }
            }
        }
    }
}

impl Channel {
    fn drain(&mut self, channel: usize, backend: &mut ScalarBackend, frame: u64) -> bool {
        while self.release != 0 {
            let key = self.release.trailing_zeros() as u8;
            let mut release = Voice::new(frame, 0., 0., 0.);
            release.cut = Some(group(channel, key));
            release.controls.choke_only = true;
            if !backend.try_note_prepared(release) {
                return false;
            }
            self.release &= self.release - 1;
        }
        true
    }
}
