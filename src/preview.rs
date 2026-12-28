use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use crossbeam_queue::ArrayQueue;

pub(super) struct Request {
    pub name: String,
    pub variant: usize,
    pub since: Instant,
    pub id: u64,
}

#[derive(Default)]
pub(super) struct Clip {
    pcm: Box<[f32]>,
    remaining: Range<usize>,
    id: u64,
}

impl Clip {
    pub fn playing(&self) -> bool {
        !self.remaining.is_empty()
    }

    pub fn stop(&mut self) {
        self.remaining = 0..0;
    }

    pub fn mix(&mut self, block: &mut [f32]) {
        let samples = &self.pcm[self.remaining.clone()];
        for (out, sample) in block.iter_mut().zip(samples) {
            *out += sample;
        }
        self.remaining.start += block.len().min(samples.len());
    }

    fn fade(&mut self) {
        self.remaining.end = self.remaining.end.min(self.remaining.start + 256);
        fade_out(&mut self.pcm[self.remaining.clone()]);
    }
}

pub(super) fn fade_out(samples: &mut [f32]) {
    let frames = samples.as_chunks_mut::<2>().0;
    let count = frames.len() as f32;
    for (i, pair) in frames.iter_mut().rev().enumerate() {
        let gain = i as f32 / count;
        pair[0] *= gain;
        pair[1] *= gain;
    }
}

pub(super) struct Preview {
    id: AtomicU64,
    requests: ArrayQueue<Request>,
    ready: ArrayQueue<Clip>,
    retired: ArrayQueue<Clip>,
}

impl Default for Preview {
    fn default() -> Self {
        Self {
            id: AtomicU64::new(0),
            requests: ArrayQueue::new(1),
            ready: ArrayQueue::new(1),
            retired: ArrayQueue::new(1),
        }
    }
}

impl Preview {
    pub fn play(&self, name: &str, variant: usize) {
        self.requests.force_push(Request {
            name: name.into(),
            variant,
            since: Instant::now(),
            id: self.id.fetch_add(1, Ordering::Relaxed) + 1,
        });
    }

    pub fn cancel(&self) {
        self.id.fetch_add(1, Ordering::Relaxed);
    }

    pub fn current(&self, id: u64) -> bool {
        id == self.id.load(Ordering::Relaxed)
    }

    pub fn next(&self, pending: &mut Option<Request>) {
        self.retired.pop();
        if let Some(request) = self.requests.pop() {
            *pending = Some(request);
        }
        if pending.as_ref().is_some_and(|r| !self.current(r.id)) {
            *pending = None;
        }
    }

    pub fn publish(&self, request: &Request, pcm: Box<[f32]>) {
        self.ready.force_push(Clip {
            remaining: 0..pcm.len(),
            pcm,
            id: request.id,
        });
    }

    pub fn receive(&self, clip: &mut Clip) {
        if clip.playing() {
            let id = self.id.load(Ordering::Relaxed);
            if clip.id != id {
                clip.id = id;
                clip.fade();
            }
            return;
        }
        if !self.retired.is_full()
            && let Some(next) = self.ready.pop()
        {
            let old = std::mem::replace(clip, next);
            assert!(self.retired.push(old).is_ok(), "sole preview consumer");
            if !self.current(clip.id) {
                clip.stop();
            }
        }
    }
}
