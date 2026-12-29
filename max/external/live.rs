//! Max/MSP host for the same compiler, synth, tail and MIDI code as the plug-in.
//! The message thread shares only the bank, monitor and bounded MIDI queues.
//! The audio callback owns the renderer and all sample buffers.

use crate::{
    Rustel,
    pattern::{Controls, Monitor, SLOTS},
    playback::{Performance, Player},
};
use crossbeam_queue::ArrayQueue;
use nice_plug::{context::process::SendEventError, midi::MidiResult, prelude::*};
use rustel_engine::audio::MAX_ORBITS;
use std::{
    ffi::{CStr, c_char, c_long},
    panic::{AssertUnwindSafe, catch_unwind},
    ptr, slice,
    sync::{
        Arc,
        atomic::{AtomicI8, Ordering},
    },
};

const FIRST: &str = r#"note("c3 g3 eb4 bb3").s("triangle").decay(.22).sustain(0).gain(.4)"#;

struct Bank {
    params: Arc<Controls>,
    monitor: Arc<Monitor>,
    preview: AtomicI8,
    input: ArrayQueue<u8>,
    output: ArrayQueue<u8>,
}

#[repr(C)]
struct Block {
    beat: f64,
    tempo: f64,
    tail: f64,
    output: f64,
    running: i32,
    pattern: i32,
    play: i32,
    sync: i32,
    route: i32,
    loop_start: f64,
    loop_length: f64,
    loop_enabled: i32,
}

#[repr(C)]
struct Report {
    beat: f64,
    tempo: f64,
    running: i32,
    host_running: i32,
    previewing: i32,
    tailing: i32,
    count: i32,
    meters: [f32; MAX_ORBITS],
    ranges: [i32; 128],
    error: [u8; 512],
}

fn slot(index: c_long) -> usize {
    index.clamp(1, SLOTS as c_long) as usize - 1
}

#[unsafe(no_mangle)]
extern "C" fn rustel_new() -> *mut Arc<Bank> {
    catch_unwind(|| {
        let params = Arc::new(Controls::default());
        {
            let mut bank = params.bank.slots();
            bank[0].source = FIRST.into();
            bank[0].playing = FIRST.into();
        }
        Box::into_raw(Box::new(Arc::new(Bank {
            params,
            monitor: Arc::default(),
            preview: AtomicI8::default(),
            input: ArrayQueue::new(8192),
            output: ArrayQueue::new(8192),
        })))
    })
    .unwrap_or(ptr::null_mut())
}

#[unsafe(no_mangle)]
extern "C" fn rustel_free(bank: *mut Arc<Bank>) {
    if !bank.is_null() {
        // SAFETY: create returns one owned box. Only destroy releases it.
        unsafe { drop(Box::from_raw(bank)) };
    }
}

#[unsafe(no_mangle)]
extern "C" fn rustel_code(bank: &Arc<Bank>, index: c_long, text: *const c_char) {
    if !(1..=SLOTS as c_long).contains(&index) || text.is_null() {
        return;
    }
    // SAFETY: a Max symbol is NUL terminated and interned for its lifetime.
    let Ok(source) = unsafe { CStr::from_ptr(text) }.to_str() else {
        return;
    };
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let mut patterns = bank.params.bank.slots();
        let pattern = &mut patterns[slot(index)];
        if pattern.source != source {
            pattern.source = source.into();
        }
    }));
}

#[unsafe(no_mangle)]
extern "C" fn rustel_report(bank: &Arc<Bank>, index: c_long, out: &mut Report) {
    out.count = 0;
    out.error[0] = 0;
    let monitor = &bank.monitor;
    let cycle = monitor.position();
    out.beat = cycle * 4.;
    out.tempo = monitor.tempo();
    out.running = monitor.running.load(Ordering::Relaxed) as i32;
    out.host_running = monitor.host_active() as i32;
    out.previewing = monitor.previewing() as i32;
    out.tailing = monitor.tailing() as i32;
    for (meter, peak) in out.meters.iter_mut().zip(&monitor.orbits) {
        *meter = f32::from_bits(peak.swap(0, Ordering::Relaxed));
    }
    let Ok(report) = monitor.report.try_lock() else {
        return;
    };
    let index = slot(index);
    let feedback = &report.slots[index];
    // The compiler is asynchronous. Don't flash a previous draft's errors
    // or highlight byte offsets from the old source after an edit.
    if report.failure.is_none() && !feedback.checked.matches(&bank.params.bank.slots()[index]) {
        return;
    }
    if let Some(message) = report.failure.as_ref().or(feedback.error.as_ref()) {
        let len = message.floor_char_boundary(out.error.len() - 1);
        out.error[..len].copy_from_slice(&message.as_bytes()[..len]);
        out.error[len] = 0;
    }
    if out.running != 0 && feedback.error.is_none() {
        let active = feedback
            .highlights
            .iter()
            .filter(|h| h.time.contains(&cycle))
            .flat_map(|h| &h.ranges);
        for (pair, range) in out.ranges.as_chunks_mut::<2>().0.iter_mut().zip(active) {
            pair[0] = range.start as i32;
            pair[1] = range.end as i32;
            out.count += 2;
        }
    }
}

// A one-shot command, never a stored parameter. Consume it on the next
// vector so that a simultaneous host start always wins.
#[unsafe(no_mangle)]
extern "C" fn rustel_preview(bank: &Arc<Bank>, start: i32) {
    // Ignore a click during host playback even when the *next* vector is
    // already stopped. The callback also checks for a simultaneous start.
    if bank.monitor.host_active() {
        return;
    }
    bank.preview
        .store(if start != 0 { 1 } else { -1 }, Ordering::Relaxed);
}

#[unsafe(no_mangle)]
extern "C" fn rustel_midi(bank: &Arc<Bank>, byte: u8) {
    let _ = bank.input.push(byte);
}

#[unsafe(no_mangle)]
extern "C" fn rustel_midi_out(bank: &Arc<Bank>) -> i32 {
    bank.output.pop().map_or(-1, i32::from)
}

struct Host<'a> {
    bank: &'a Bank,
    time: &'a Transport,
    midi: &'a mut Midi,
}

#[derive(Default)]
struct Midi {
    message: [u8; 3],
    used: usize,
}

fn message_length(status: u8) -> usize {
    if matches!(status, 0xc0..=0xdf) { 2 } else { 3 }
}

impl ProcessContext<Rustel> for Host<'_> {
    fn plugin_api(&self) -> PluginApi {
        PluginApi::Standalone
    }
    fn execute_background(&self, _: ()) {}
    fn execute_gui(&self, _: ()) {}
    fn set_latency_samples(&self, _: u32) {}
    fn request_restart(&self) {}
    fn set_current_voice_capacity(&self, _: u32) {}
    fn transport(&self) -> &Transport {
        self.time
    }

    fn next_event(&mut self) -> Option<NoteEvent<()>> {
        while let Some(byte) = self.bank.input.pop() {
            match byte {
                0xf8.. => continue,
                0xf0..=0xf7 => self.midi.used = 0,
                0x80..=0xef => {
                    self.midi.message[0] = byte;
                    self.midi.used = 1;
                }
                _ if self.midi.used > 0 => {
                    self.midi.message[self.midi.used] = byte;
                    self.midi.used += 1;
                    let len = message_length(self.midi.message[0]);
                    if self.midi.used == len {
                        self.midi.used = 1;
                        if let Ok(event) = NoteEvent::from_midi(0, &self.midi.message[..len]) {
                            return Some(event);
                        }
                    }
                }
                _ => {}
            }
        }
        None
    }

    fn try_send_event(
        &mut self,
        event: NoteEvent<()>,
    ) -> Result<(), (NoteEvent<()>, SendEventError)> {
        let Some(MidiResult::Basic(bytes)) = event.as_midi() else {
            return Err((
                event,
                SendEventError::InvalidEvent {
                    midi_output_config: MidiConfig::MidiCCs,
                },
            ));
        };
        let len = message_length(bytes[0]);
        let queue = &self.bank.output;
        if queue.capacity() - queue.len() < len {
            return Err((event, SendEventError::HostBufferFull));
        }
        for &byte in &bytes[..len] {
            let _ = queue.push(byte);
        }
        Ok(())
    }
}

// The wrapper allocates channel storage and slice vectors once at DSP setup.
// Every call borrows them only until the stereo pair is copied into MSP.
struct Ports {
    buffers: [Buffer<'static>; MAX_ORBITS + 1],
    data: Vec<f32>,
    capacity: usize,
}

impl Ports {
    fn new(capacity: usize) -> Self {
        Self {
            buffers: std::array::from_fn(|_| {
                let mut buffer = Buffer::default();
                // SAFETY: no sample references are stored during reservation.
                unsafe { buffer.set_slices(0, |v| v.reserve_exact(2)) };
                buffer
            }),
            data: vec![0.; (MAX_ORBITS + 1) * 2 * capacity],
            capacity,
        }
    }

    fn bind(&mut self, frames: usize) -> &mut [Buffer<'_>] {
        // SAFETY: the array belongs to self. Shorten the stored slice lifetime
        // to this exclusive borrow. Only bind can inspect these buffers, and
        // each channel is replaced before the next use. The data never moves.
        let views = unsafe {
            slice::from_raw_parts_mut(
                self.buffers.as_mut_ptr().cast::<Buffer<'_>>(),
                self.buffers.len(),
            )
        };
        for (buffer, pair) in views
            .iter_mut()
            .zip(self.data.chunks_exact_mut(self.capacity * 2))
        {
            let (l, r) = pair.split_at_mut(self.capacity);
            // SAFETY: disjoint slices with the same frame count, bounded at entry.
            unsafe {
                buffer.set_slices(frames, |s| {
                    s.clear();
                    s.push(&mut l[..frames]);
                    s.push(&mut r[..frames]);
                });
            }
        }
        views
    }
}

/// A phasor rounded independently for each vector can leave an onset between
/// two adjacent blocks. Advance by exactly the number of rendered samples.
/// Re-anchor on transport starts, loops, seeks and larger tempo corrections.
#[derive(Default)]
struct BeatClock {
    next: Option<f64>,
    span: f64,
    seconds: f64,
    ppq: f64,
}

impl BeatClock {
    // Live can deliver the tempo message one vector after the signal has
    // changed speed. Trust a consistent phase ramp for that vector only.
    fn tempo(phase: &[f64], rate: f64, reported: f64) -> f64 {
        if phase.len() < 3 {
            return reported;
        }
        let first = (phase[1] - phase[0]).rem_euclid(1.);
        let step = (phase[phase.len() - 1] - phase[0]).rem_euclid(1.) / (phase.len() - 1) as f64;
        let bpm = step * 60. * rate;
        if (step - first).abs() < 1e-9
            && (20.0..=999.).contains(&bpm)
            && (bpm - reported).abs() > 1e-5
        {
            (bpm * 1e6).round() / 1e6
        } else {
            reported
        }
    }

    fn advance(&mut self, block: &Block, phase: &[f64], time: &mut Transport, bpm: f64) {
        let rate = f64::from(time.sample_rate);
        let bpm = Self::tempo(phase, rate, bpm);
        let step = bpm / 60. / rate;
        let start = phase[0];
        let moving = phase.last().is_some_and(|&last| last != start);
        let running = moving || block.running != 0;
        let previous = self.next;
        // plugsync~ may publish one PPQ report for several MSP vectors.
        let hint = if self.ppq == block.beat {
            previous.unwrap_or(block.beat)
        } else {
            block.beat
        };
        let vector = phase.len() as f64 * step;
        // A flat phasor can hold the last stopped position during export
        // and freeze. On starts and seeks, PPQ is valid one vector late.
        let measured = if moving {
            (hint - start).round() + start
        } else if running {
            hint + vector
        } else {
            block.beat
        };
        // A held ramp at a fractional beat boundary can be off by a
        // complete vector. Treating it as a seek resets sounding voices.
        // Cover one vector of phase jitter and one of PPQ latency.
        let tolerance = 2. * self.span.max(vector);
        let (beat, seconds) = match previous {
            Some(next) if running && (measured - next).abs() <= tolerance => (next, self.seconds),
            _ => {
                let beat = if (measured - measured.round()).abs() <= 1.5 * step {
                    measured.round()
                } else {
                    measured
                };
                (beat, beat * 60. / bpm)
            }
        };
        // With Sync off the engine uses elapsed seconds, independent of BPM.
        time.pos_seconds = Some(seconds);
        self.seconds = seconds + phase.len() as f64 / rate;
        self.ppq = block.beat;
        self.span = vector;
        self.next = running.then_some(beat + vector);
        time.playing = running;
        time.pos_beats = Some(beat);
        time.tempo = Some(bpm);
    }
}

struct Audio {
    player: Player,
    clock: BeatClock,
    bank: Arc<Bank>,
    time: Transport,
    midi: Midi,
    ports: Ports,
    gain: f32,
    preview_tail: bool,
    failed: bool,
}

impl Audio {
    fn new(bank: &Arc<Bank>, rate: f32, capacity: usize) -> Result<Self, String> {
        if !(8000.0..=768000.0).contains(&rate) || !(1..=65536).contains(&capacity) {
            return Err("unsupported DSP configuration".into());
        }
        let config = BufferConfig {
            sample_rate: rate,
            min_buffer_size: None,
            max_buffer_size: capacity as u32,
            process_mode: ProcessMode::Realtime,
        };
        let player = Player::start(&config, Arc::clone(&bank.params), Arc::clone(&bank.monitor))?;
        bank.params.gain.smoothed.reset(-6.);
        Ok(Self {
            player,
            clock: BeatClock::default(),
            bank: Arc::clone(bank),
            time: Transport::new(rate),
            midi: Midi::default(),
            ports: Ports::new(capacity),
            gain: -6.,
            preview_tail: false,
            failed: false,
        })
    }

    fn render(
        &mut self,
        block: &Block,
        phase: &[f64],
        outputs: &[*mut f64],
    ) -> Result<(), &'static str> {
        let time = &mut self.time;
        let rate = f64::from(time.sample_rate);
        let bpm = match block.tempo {
            x if x > 800. => rate * 60. / x,
            x if x > 0. => x,
            _ => 120.,
        };
        self.clock.advance(block, phase, time, bpm);
        let bank = &self.bank;
        let monitor = &bank.monitor;
        let request = bank.preview.swap(0, Ordering::Relaxed);
        // An audition release must not bleed into a muted export.
        if self.preview_tail && (time.playing || !monitor.tailing()) {
            if time.playing && monitor.tailing() {
                self.player.reset();
            }
            self.preview_tail = false;
        }
        if request != 0 && !time.playing {
            monitor.transport(false, true);
            match request {
                1 if !monitor.previewing() => monitor.toggle_preview(),
                -1 if monitor.previewing() => {
                    monitor.cancel_preview();
                    self.preview_tail = true;
                }
                -1 if monitor.tailing() => monitor.cut_tail(),
                _ => {}
            }
        }
        if block.output as f32 != self.gain {
            self.gain = block.output as f32;
            bank.params
                .gain
                .smoothed
                .set_target(time.sample_rate, self.gain);
        }
        // Live reports a wrap only on the vector *after* crossing the
        // boundary. If the downbeat falls inside this vector, scheduling it
        // against the old timeline and resetting next vector chops the note.
        // Split at the first sample belonging to the new loop iteration.
        if time.playing && block.sync != 0 && block.loop_enabled != 0 {
            let step = time.tempo.unwrap_or(bpm) / (60. * rate);
            let start = time.pos_beats.unwrap_or_default();
            let remaining = block.loop_start + block.loop_length - start;
            let split = (remaining / step - 1e-6).ceil() as usize;
            if remaining > 0.
                && split < phase.len()
                && block.loop_length > step * phase.len() as f64
            {
                if split > 0 {
                    self.segment(block, outputs, 0, split)?;
                }
                let wrapped = block.loop_start + (split as f64 * step - remaining).max(0.);
                self.time.pos_beats = Some(wrapped);
                self.clock.next = Some(wrapped + (phase.len() - split) as f64 * step);
                return self.segment(block, outputs, split, phase.len() - split);
            }
        }
        self.segment(block, outputs, 0, phase.len())
    }

    fn segment(
        &mut self,
        block: &Block,
        outputs: &[*mut f64],
        offset: usize,
        frames: usize,
    ) -> Result<(), &'static str> {
        let time = &self.time;
        let bank = &self.bank;
        let monitor = &bank.monitor;
        let performance = Performance {
            slot: slot(block.pattern.into()),
            play: block.play != 0,
            sync: block.sync != 0 || (!time.playing && monitor.previewing()),
            tail: block.tail as f32,
        };
        let (mix, orbits) = self
            .ports
            .bind(frames)
            .split_first_mut()
            .ok_or("missing audio")?;
        for channel in mix.as_slice() {
            channel.fill(0.);
        }
        let mut aux = AuxiliaryBuffers {
            inputs: &mut [],
            outputs: orbits,
        };
        let mut host = Host {
            bank,
            time,
            midi: &mut self.midi,
        };
        self.player.render_block(
            mix,
            &mut aux,
            &mut host,
            &bank.params,
            &bank.monitor,
            performance,
        )?;
        for (bus, pair) in outputs.as_chunks::<2>().0.iter().enumerate() {
            let source = if bus == 0 { block.route as usize } else { bus };
            let audio = if source == 0 {
                &*mix
            } else {
                &aux.outputs[source - 1]
            };
            for (channel, &pointer) in audio.as_slice_immutable().iter().zip(pair) {
                // SAFETY: Max supplies a writable signal vector for each outlet.
                // Write one at a time in case disconnected outputs share memory.
                let output = unsafe { slice::from_raw_parts_mut(pointer.add(offset), frames) };
                for (x, &y) in output.iter_mut().zip(channel.iter()) {
                    *x = f64::from(y);
                }
            }
        }
        Ok(())
    }
}

#[unsafe(no_mangle)]
extern "C" fn rustel_prepare(bank: &Arc<Bank>, rate: f64, frames: c_long) -> *mut Audio {
    catch_unwind(AssertUnwindSafe(|| {
        Audio::new(bank, rate as f32, frames as usize)
    }))
    .ok()
    .and_then(Result::ok)
    .map_or(ptr::null_mut(), |audio| Box::into_raw(Box::new(audio)))
}

#[unsafe(no_mangle)]
extern "C" fn rustel_release(audio: *mut Audio) {
    if !audio.is_null() {
        // SAFETY: called with the active DSP handle after MSP has stopped it.
        let audio = unsafe { Box::from_raw(audio) };
        audio.bank.preview.store(0, Ordering::Relaxed);
        audio.bank.monitor.stop();
    }
}

#[unsafe(no_mangle)]
extern "C" fn rustel_render(
    audio: &mut Audio,
    block: &Block,
    phase: *const f64,
    outputs: *const *mut f64,
    channels: c_long,
    frames: c_long,
) -> i32 {
    let n = frames as usize;
    if audio.failed
        || phase.is_null()
        || outputs.is_null()
        || n == 0
        || n > audio.ports.capacity
        || !(2..=(MAX_ORBITS as c_long + 1) * 2).contains(&channels)
        || channels % 2 != 0
        || !(0..=MAX_ORBITS as i32).contains(&block.route)
    {
        return -1;
    }
    // SAFETY: MSP's Z_NO_INPLACE callback receives the input phase and
    // a separate output pointer array. No host memory escapes the call.
    let result = catch_unwind(AssertUnwindSafe(|| unsafe {
        audio.render(
            block,
            slice::from_raw_parts(phase, n),
            slice::from_raw_parts(outputs, channels as usize),
        )
    }));
    match result {
        Ok(Ok(())) => i32::from(!audio.bank.output.is_empty()),
        Ok(Err(_)) => -1,
        Err(_) => {
            audio.failed = true;
            -1
        }
    }
}
