//! Quarter notes are the shared time base. Never wrap the master position at
//! a bar line: a five-cell pattern can cross multiple bars.
#[derive(Default)]
pub(super) struct Clock {
    pub beat: f64,
    pub jump: bool,
    pub host_bpm: f32,
    host_next: Option<f64>,
    midi: MidiClock,
    resume: Option<f64>,
    keys: [Keys; 3],
}

struct Keys {
    down: [u16; 128],
    caught: [u16; 128],
    ringing: [u16; 128],
    sostenuto: bool,
    count: usize,
    idle: f64,
}
impl Default for Keys {
    fn default() -> Self {
        Self {
            down: [0; 128],
            caught: [0; 128],
            ringing: [0; 128],
            sostenuto: false,
            count: 0,
            idle: 2.,
        }
    }
}

impl Clock {
    pub fn forget_layer(&mut self, layer: usize) {
        self.keys[layer] = Keys::default();
    }
    pub fn follow_transport(&mut self, previous: &Self) {
        self.beat = previous.beat;
        self.host_bpm = previous.host_bpm;
        self.host_next = previous.host_next;
        self.midi = previous.midi;
        self.resume = previous.resume;
        self.jump = true;
    }
    pub fn host(&mut self, ppq: f64, playing: bool, sr: f32) {
        if !playing || !ppq.is_finite() || ppq.abs() > 1e10 {
            self.host_next = None;
            return;
        }
        // Account for rounding of host sample offsets but never keep an old
        // keyboard origin across a locate, loop boundary or play start.
        if let Some(expected) = self
            .host_next
            .filter(|&v| (ppq - v).abs() <= 2. * self.host_bpm.max(120.) as f64 / (60. * sr as f64))
        {
            self.beat += ppq - expected;
        } else {
            self.locate(ppq);
        }
        self.midi = Default::default();
        self.resume = None;
        self.host_next = Some(ppq);
    }
    fn locate(&mut self, beat: f64) {
        self.midi.next_tick = None;
        self.midi.correction = 0.;
        self.midi.phase_errors = [0.; 3];
        self.beat = beat;
        self.jump = true;
    }
    pub fn tempo(&self, internal: f32) -> (u32, f32) {
        if self.host_next.is_none() && self.midi.bpm > 0. {
            (2, self.midi.bpm)
        } else if self.host_bpm > 0. {
            (1, self.host_bpm)
        } else {
            (0, internal)
        }
    }
    // Compute one phase velocity for the whole audio span. Keep the displayed
    // BPM and Delay time independent of short-term clock jitter.
    pub fn grid_bpm(&self, bpm: f32) -> f32 {
        bpm * (1. + self.midi.correction as f32)
    }
    pub fn advance(&mut self, n: usize, sr: f32, bpm: f32) {
        let delta = n as f64 * self.grid_bpm(bpm) as f64 / (60. * sr as f64);
        self.beat += delta;
        self.jump = false;
        if let Some(next) = &mut self.host_next {
            *next += delta;
        }
        for layer in &mut self.keys {
            if layer.count == 0 {
                layer.idle += delta;
            }
        }
        self.midi.elapsed += n as f64 / sr as f64;
        if self.midi.elapsed > 0.5 && self.midi.seen {
            self.midi = Default::default();
        }
    }
    pub fn midi(&mut self, status: u8, lo: u8, hi: u8) {
        if self.host_next.is_some() {
            return;
        }
        match status {
            0xfa => {
                self.resume = None;
                self.midi.start = Some(0.);
            }
            0xfb => {
                self.midi.start = self.midi.start.or(self.resume.take());
            }
            0xfc => {
                self.resume = Some(self.beat);
                self.midi = Default::default();
            }
            0xf2 => self.midi.start = Some(((hi as u16) << 7 | lo as u16) as f64 / 4.),
            0xf8 => {
                if let Some(pos) = self.midi.start.take() {
                    self.locate(pos);
                }
                let was_locked = self.midi.bpm > 0.;
                self.midi.pulse();
                let tick = self.midi.next_tick.unwrap_or(self.beat);
                if self.midi.bpm > 0. {
                    if !was_locked {
                        // The first interval ran at the old Program tempo.
                        self.beat = tick;
                    }
                    // Steer phase over a quarter note without double-firing
                    // grid crossings when an individual tick is late.
                    self.midi.phase_errors.rotate_left(1);
                    self.midi.phase_errors[2] = tick - self.beat;
                    let mut errors = self.midi.phase_errors;
                    errors.sort_unstable_by(f64::total_cmp);
                    self.midi.correction = errors[1].clamp(-0.04, 0.04);
                }
                self.midi.next_tick = Some(tick + 1. / 24.);
            }
            _ => {}
        }
    }
    pub fn key(&mut self, layer: usize, key: u8, ch: u8, on: bool, sustain: bool, mode: u8) {
        let keys = &mut self.keys[layer];
        let bit = 1u16 << ch;
        let i = key as usize;
        let fresh = on && keys.count == 0;
        let ringing = keys.ringing[i] & bit != 0;
        if on {
            keys.down[i] |= bit;
            if !ringing {
                keys.ringing[i] |= bit;
                keys.count += 1;
            }
        } else {
            keys.down[i] &= !bit;
            if ringing && !sustain && keys.caught[i] & bit == 0 {
                keys.ringing[i] &= !bit;
                keys.count -= 1;
                if keys.count == 0 {
                    keys.idle = 0.;
                }
            }
        }
        if fresh && (mode == 2 || mode == 1 && keys.idle > 1. + 1e-10) {
            self.locate(0.);
        }
    }
    pub fn pedal(&mut self, layer: usize, cc: u8, down: bool, sustain: bool) {
        let keys = &mut self.keys[layer];
        if cc == 66 && down != keys.sostenuto {
            keys.sostenuto = down;
            keys.caught = if down { keys.down } else { [0; 128] };
        }
        if down || sustain || keys.count == 0 {
            return;
        }
        keys.count = 0;
        for i in 0..128 {
            keys.ringing[i] = keys.down[i] | keys.caught[i];
            keys.count += keys.ringing[i].count_ones() as usize;
        }
        if keys.count == 0 {
            keys.idle = 0.;
        }
    }
}

// MIDI timing clocks are 24 pulses/quarter. Estimate from elapsed audio
// samples, not callback arrival time. A single late tick must not swing BPM.
#[derive(Default, Clone, Copy)]
struct MidiClock {
    elapsed: f64,
    seen: bool,
    bpm: f32,
    recent: [f32; 3],
    start: Option<f64>,
    next_tick: Option<f64>,
    correction: f64,
    phase_errors: [f64; 3],
}
impl MidiClock {
    fn pulse(&mut self) {
        let instant = (2.5 / self.elapsed) as f32;
        if self.seen && (25.0..=397.).contains(&instant) {
            if self.bpm == 0. {
                self.bpm = instant;
                self.recent.fill(instant);
            } else {
                self.recent.rotate_left(1);
                self.recent[2] = instant;
                let mut v = self.recent;
                v.sort_unstable_by(f32::total_cmp);
                if v[2] - v[0] < v[1] * 0.01 && (self.bpm - v[1]).abs() > v[1] * 0.03 {
                    self.bpm = v[1];
                } else {
                    self.bpm += 0.04 * (v[1] - self.bpm);
                }
            }
        }
        self.seen = true;
        self.elapsed = 0.;
    }
}

// Seek a full-period LCG without replaying an
// arbitrarily long host timeline. The generator repeats every 2^32 steps.
pub(super) fn random_at(mut seed: u32, mut a: u32, mut b: u32, step: i64) -> u32 {
    let mut n = step as u32;
    while n != 0 {
        if n & 1 != 0 {
            seed = seed.wrapping_mul(a).wrapping_add(b);
        }
        b = b.wrapping_mul(a.wrapping_add(1));
        a = a.wrapping_mul(a);
        n >>= 1;
    }
    seed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transport_locates_and_retains_keyboard_offset_through_tempo_changes() {
        let mut c = Clock::default();
        c.host_bpm = 120.;
        c.host(-0.75, true, 48000.);
        assert!(c.jump);
        assert_eq!(c.beat, -0.75);
        c.midi(0xfa, 0, 0);
        c.midi(0xf8, 0, 0);
        assert_eq!(c.beat, -0.75);
        c.key(1, 61, 2, true, false, 2);
        c.advance(12000, 48000., 120.);
        c.host_bpm = 60.;
        c.host(-0.25, true, 48000.);
        assert!(!c.jump);
        assert_eq!(c.beat, 0.5);
        c.advance(12000, 48000., 60.);
        c.host(0., true, 48000.);
        assert_eq!(c.beat, 0.75);
        c.host(-0.75, true, 48000.);
        assert!(c.jump);
        assert_eq!(c.beat, -0.75);
        c.host(f64::NAN, false, 48000.);
        c.advance(12000, 48000., 60.);
        assert_eq!(c.beat, -0.5);
        c.host(-0.5, true, 48000.);
        assert!(c.jump);
    }

    #[test]
    fn kbs_waits_for_layer_release_including_captured_and_sustained_notes() {
        let mut c = Clock::default();
        c.beat = 4.;
        c.key(0, 60, 0, true, false, 0);
        assert_eq!(c.beat, 4.);
        c.key(1, 60, 0, true, false, 1);
        assert_eq!(c.beat, 0.);
        c.advance(12000, 48000., 120.);
        c.pedal(1, 66, true, false);
        c.key(1, 60, 1, true, false, 2);
        c.pedal(1, 66, true, false);
        c.key(1, 60, 1, false, false, 2);
        c.key(1, 60, 0, false, false, 2);
        assert_eq!(c.keys[1].count, 1);
        c.pedal(1, 66, false, true);
        c.key(1, 61, 0, true, true, 2);
        assert_eq!(c.beat, 0.5);
        c.key(1, 61, 0, false, true, 2);
        c.pedal(1, 64, false, false);
        c.advance(24000, 48000., 120.);
        c.key(1, 61, 0, true, false, 1);
        assert_eq!(c.beat, 1.5);
        c.key(1, 61, 0, false, false, 1);
        c.advance(24001, 48000., 120.);
        c.key(1, 61, 0, true, false, 1);
        assert_eq!(c.beat, 0.);
        c.key(1, 61, 0, false, false, 1);
        c.advance(100, 48000., 120.);
        c.key(1, 61, 0, true, false, 2);
        assert_eq!(c.beat, 0.);
    }

    #[test]
    fn jitter_keeps_the_display_stable_and_phase_independent_of_block_size() {
        let run = |n| {
            let mut c = Clock::default();
            c.midi(0xfa, 0, 0);
            c.midi(0xf8, 0, 0);
            for interval in [1000, 1000, 1000, 1010, 990, 1000, 1000, 1000, 1000] {
                let mut left = interval;
                while left > 0 {
                    let frames = left.min(n);
                    c.advance(frames, 48000., c.tempo(97.).1);
                    left -= frames;
                }
                c.midi(0xf8, 0, 0);
                assert_eq!(c.tempo(97.), (2, 120.));
            }
            c.beat
        };
        assert!((run(127) - run(512)).abs() < 1e-9);
        assert!((run(127) - 9. / 24.).abs() < 0.00001);
    }

    #[test]
    fn midi_follows_24_ppqn_start_continue_spp_and_timeout() {
        for interval in [1000, 2000] {
            let mut c = Clock::default();
            c.beat = 9.;
            c.midi(0xfa, 0, 0);
            c.midi(0xf8, 0, 0);
            assert_eq!(c.beat, 0.);
            for _ in 0..24 {
                c.advance(interval, 48000., c.tempo(97.).1);
                c.midi(0xf8, 0, 0);
            }
            assert!((c.beat - 1.).abs() < 1e-9);
            assert_eq!(c.tempo(97.), (2, 120000. / interval as f32));
            c.midi(0xfc, 0, 0);
            c.advance(12000, 48000., 97.);
            c.midi(0xfb, 0, 0);
            c.midi(0xf8, 0, 0);
            assert!((c.beat - 1.).abs() < 1e-9);
            c.midi(0xf2, 3, 1);
            c.midi(0xfb, 0, 0);
            c.advance(interval, 48000., 97.);
            c.midi(0xf8, 0, 0);
            assert_eq!(c.beat, 32.75);
            c.advance(24001, 48000., 60.);
            assert_eq!(c.tempo(97.), (0, 97.));
        }
    }
}
