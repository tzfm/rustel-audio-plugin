use std::mem;

use rustel_engine::audio::ScalarBackend;

use super::{Keyboard, Player};
use crate::pattern::NATURAL_TAIL;

pub(super) struct Tail {
    pub backend: Box<ScalarBackend>,
    fade: Option<Fade>,
}

struct Fade {
    slot: usize,
    envelope: Option<Envelope>,
    keys: Keyboard,
    release_at: u64,
}

struct Envelope {
    remaining: usize,
    level: f64,
    decay: f64,
}

impl Envelope {
    fn new(rate: f64, ms: f32) -> Self {
        let frames = (rate * f64::from(ms.max(3.)) / 1000.).round() as usize;
        Self {
            remaining: frames,
            level: 1.,
            decay: (-5. / frames as f64).exp(),
        }
    }
}

impl Tail {
    pub fn new(backend: Box<ScalarBackend>) -> Self {
        Self {
            backend,
            fade: None,
        }
    }

    pub fn slot(&self) -> Option<usize> {
        self.fade.as_ref().map(|fade| fade.slot)
    }

    pub fn active(&self) -> bool {
        self.fade
            .as_ref()
            .is_some_and(|fade| fade.envelope.as_ref().is_none_or(|e| e.remaining > 0))
    }

    pub fn cut(&mut self, rate: f64) {
        if let Some(fade) = &mut self.fade {
            let mut cut = Envelope::new(rate, 0.);
            if let Some(current) = &fade.envelope {
                if current.remaining <= cut.remaining {
                    return;
                }
                cut.level = current.level;
            }
            fade.envelope = Some(cut);
        }
    }

    pub fn render(
        &mut self,
        active: &mut ScalarBackend,
        output: &mut [f32],
        gains: &mut [f32],
    ) -> bool {
        let Some(fade) = &mut self.fade else {
            return false;
        };
        fade.keys.release(&mut self.backend, fade.release_at);
        let Some(fade) = &mut fade.envelope else {
            self.backend
                .process_tail(active, &mut output[..2 * gains.len()], gains.len());
            gains.fill(1.);
            return true;
        };
        let frames = gains.len().min(fade.remaining);
        self.backend
            .process_tail(active, &mut output[..frames * 2], frames);
        for gain in &mut gains[..frames] {
            *gain = fade.level as f32 * (fade.remaining as f32 / 32.).min(1.);
            fade.level *= fade.decay;
            fade.remaining -= 1;
        }
        gains[frames..].fill(0.);
        true
    }
}

impl Player {
    pub(super) fn release(&mut self, rate: f64, ms: f32) {
        self.end_tail();
        mem::swap(&mut self.backend, &mut self.tail.backend);
        self.backend.begin_pattern(&mut self.tail.backend);
        self.tail.fade = Some(Fade {
            slot: self.last_slot,
            envelope: (ms != NATURAL_TAIL).then(|| Envelope::new(rate, ms)),
            keys: self.keyboard.take_releasing(),
            release_at: self.frame,
        });
        self.frame = 0;
    }

    pub(super) fn end_tail(&mut self) {
        let Some(fade) = self.tail.fade.take() else {
            return;
        };
        self.tail.backend.reset_at(0);
        self.tail.backend.take_orbit_peaks();
        if let Some(window) = &mut self.windows[fade.slot] {
            window.swap_resources(&mut self.tail.backend);
            if fade.slot == self.last_slot {
                window.swap_resources(&mut self.backend);
            }
        }
    }
}
