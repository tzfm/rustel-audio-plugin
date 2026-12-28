use nice_plug::prelude::{NoteEvent, ProcessContext};
use rustel_engine::{core::util::note_to_midi, voice::numeric};
use rustel_midi::{MidiControls, MidiMessage};
use serde_json::Value;

use crate::Rustel;

pub(super) struct Message {
    pub cycle: f64,
    wire: MidiMessage,
    release: Option<Release>,
}

#[derive(Clone, Copy)]
struct Release {
    cycle: f64,
    wire: MidiMessage,
}

fn pitch(value: &Value) -> Option<f64> {
    if let Some(name) = value.as_str() {
        let name = name.trim();
        name.parse().ok().or_else(|| note_to_midi(name, 3).ok())
    } else {
        value.as_f64()
    }
}

pub(super) fn plan(
    messages: &mut Vec<Message>,
    value: &Value,
    at: f64,
    duration: f64,
    cps: f64,
) -> Result<usize, String> {
    let number = |key: &str| value.get(key).and_then(numeric);
    let option = |key: &str| value.get("midiopts")?.get(key).and_then(numeric);
    let controls = MidiControls {
        note: value.get("note").and_then(pitch),
        gain: number("gain").or_else(|| option("gain")),
        velocity: number("velocity").or_else(|| option("velocity")),
        midichan: number("midichan").or_else(|| option("midichannel")),
        ccn: number("ccn").or_else(|| number("ctlNum")),
        ccv: number("ccv"),
        prog_num: number("progNum"),
        midibend: number("midibend"),
        miditouch: number("miditouch"),
        is_controller: option("isController").is_some_and(|n| n != 0.),
        note_offset_ms: option("noteOffsetMs"),
        ..MidiControls::default()
    };
    let events = rustel_midi::plan(&controls, duration / cps);
    let Some((_, first)) = events.first() else {
        return Err("MIDI needs a note, CC pair, program, pitch bend or channel pressure".into());
    };
    let channel = usize::from(first.as_slice()[0] & 15);
    let mut onset: Option<usize> = None;
    for (offset, wire) in events {
        let cycle = at + offset * cps;
        if matches!(wire.as_slice(), [0x80..=0x8f, ..]) {
            if let Some(note) = onset.take() {
                messages[note].release = Some(Release { cycle, wire });
            }
            continue;
        }
        if matches!(wire.as_slice(), [0x90..=0x9f, ..]) {
            onset = Some(messages.len());
        }
        messages.push(Message {
            cycle,
            wire,
            release: None,
        });
    }
    Ok(channel)
}

fn send(context: &mut impl ProcessContext<Rustel>, offset: usize, wire: MidiMessage) -> bool {
    NoteEvent::<()>::from_midi(offset as u32, wire.as_slice())
        .is_ok_and(|event| context.try_send_event(event).is_ok())
}

pub(super) struct Output {
    pending: Vec<Release>,
    pedals: u16,
    phase: Phase,
}

#[derive(PartialEq, Eq)]
enum Phase {
    Flushing,
    Chase,
    Running,
}

impl Default for Output {
    fn default() -> Self {
        Self {
            pending: Vec::with_capacity(16 * 128),
            pedals: 0,
            phase: Phase::Chase,
        }
    }
}

impl Output {
    pub fn flush(&mut self, context: &mut impl ProcessContext<Rustel>) {
        self.phase = Phase::Flushing;
        while self.pedals != 0 {
            let channel = self.pedals.trailing_zeros() as u8 + 1;
            if !send(context, 0, MidiMessage::control_change(channel, 64, 0)) {
                return;
            }
            self.pedals &= self.pedals - 1;
        }
        if self.release_through(context, 0, |_| 0) {
            self.phase = Phase::Chase;
        }
    }

    fn release_through(
        &mut self,
        context: &mut impl ProcessContext<Rustel>,
        through: usize,
        offset: impl Fn(f64) -> usize,
    ) -> bool {
        while let Some(release) = self.pending.last() {
            let time = offset(release.cycle);
            if time > through {
                break;
            }
            if !send(context, time, release.wire) {
                return false;
            }
            self.pending.pop();
        }
        true
    }

    fn chase(
        &mut self,
        context: &mut impl ProcessContext<Rustel>,
        messages: &[Message],
        start: f64,
        step: f64,
        offset: usize,
    ) {
        let boundary = start + step * 1e-6;
        let end = messages.partition_point(|m| m.cycle <= boundary);
        let mut seen = [0_u128; 16];
        for message in messages[..end].iter().rev() {
            let &[status, key, _] = message.wire.as_slice() else {
                continue;
            };
            let channel = &mut seen[usize::from(status & 15)];
            if message.wire.ends_sound() {
                *channel = u128::MAX;
                continue;
            }
            let Some(off) = message.release else {
                continue;
            };
            let bit = 1_u128 << key;
            if *channel & bit != 0 {
                continue;
            }
            // Even an expired retrigger supersedes the previous note on this key.
            *channel |= bit;
            if message.cycle >= start || off.cycle <= boundary {
                continue;
            }
            if !send(context, offset, message.wire) {
                break;
            }
            self.pending.push(off);
        }
        self.pending
            .sort_unstable_by(|a, b| b.cycle.total_cmp(&a.cycle));
    }

    pub fn render(
        &mut self,
        context: &mut impl ProcessContext<Rustel>,
        messages: &[Message],
        start: f64,
        step: f64,
        frames: std::ops::Range<usize>,
    ) {
        if frames.is_empty() {
            return;
        }
        if self.phase == Phase::Flushing {
            self.flush(context);
            if self.phase == Phase::Flushing {
                return;
            }
        }
        let offset = |cycle: f64| {
            frames
                .start
                .saturating_add(((cycle - start) / step - 1e-6).ceil().max(0.) as usize)
        };
        let first = if self.phase == Phase::Chase {
            if messages.is_empty() {
                return;
            }
            self.phase = Phase::Running;
            self.chase(context, messages, start, step, frames.start);
            messages.partition_point(|m| m.cycle < start)
        } else {
            messages.partition_point(|m| m.cycle <= start - step + step * 1e-6)
        };
        for message in &messages[first..] {
            let time = offset(message.cycle);
            if time >= frames.end {
                break;
            }
            if message.release.is_some_and(|off| off.cycle <= start) {
                continue;
            }
            if !self.release_through(context, time, offset) {
                return;
            }
            if let Some(off) = message.release
                && let Some(index) = self.pending.iter().position(|old| old.wire == off.wire)
            {
                self.pending.remove(index);
                if !send(context, time, off.wire) {
                    self.pending.push(Release {
                        cycle: f64::NEG_INFINITY,
                        wire: off.wire,
                    });
                    return;
                }
            }
            if !send(context, time, message.wire) {
                return;
            }
            if let &[status @ 0xb0..=0xbf, 64, value] = message.wire.as_slice() {
                let bit = 1 << (status & 15);
                if value >= 64 {
                    self.pedals |= bit;
                } else {
                    self.pedals &= !bit;
                }
            }
            if let Some(off) = message.release {
                let index = self.pending.partition_point(|old| old.cycle > off.cycle);
                self.pending.insert(index, off);
            }
        }
        self.release_through(context, frames.end - 1, offset);
    }
}
