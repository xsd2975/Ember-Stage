use super::*;
#[cfg(test)]
#[path = "artist_performance_tests.rs"]
mod performance;
#[derive(Clone, Copy, Default)]
struct Key {
    key: u8,
    ch: u8,
    vel: u8,
    gain: f32,
}
pub(super) struct Arp {
    held: [Key; 128],
    count: usize,
    playing: [Key; 128],
    voices: usize,
    step: i64,
    cursor: usize,
    tied: bool,
    running: bool,
    fresh: bool,
    level: [f32; 2],
    gate_open: bool,
    gate_gain: f32,
    period: f64,
    gate_coefficient: Option<f32>,
    freeze_release: bool,
    last: [f32; 2],
    tail: CutTail,
    next: f64,
    off: f64,
    pickup: Option<f64>,
    free_phase: f64,
    free_hz: f64,
    quantization: f64,
    grid: Option<(i64, usize)>,
    release_on_seek: bool,
    random: Draw,
    lane: u8,
}
impl Default for Arp {
    fn default() -> Self {
        Self {
            held: [Key::default(); 128],
            count: 0,
            playing: [Key::default(); 128],
            voices: 0,
            step: 0,
            cursor: 0,
            tied: false,
            running: false,
            fresh: false,
            level: [0.; 2],
            gate_open: false,
            gate_gain: 1.,
            period: 0.,
            gate_coefficient: None,
            freeze_release: false,
            last: [0.; 2],
            tail: CutTail::default(),
            next: 0.,
            off: 0.,
            pickup: None,
            free_phase: 0.,
            free_hz: 0.,
            quantization: 0.,
            grid: None,
            release_on_seek: false,
            random: Draw::default(),
            lane: 0,
        }
    }
}
fn rate_dial(a: &ns4::SynthPerformance, cc: [f32; 3]) -> usize {
    let rate = modulated(
        unit(a.arp_rate_time),
        morph(
            a.arp_rate_time_wheel,
            a.arp_rate_time_aftertouch,
            a.arp_rate_time_ctrl_pedal,
        ),
        cc,
    );
    (rate * 127.).round() as usize
}
// Steps per quarter note, from 1/2 to 1/32, with triplet subdivisions.
const DIVISIONS: [f64; 9] = [0.5, 0.75, 1., 1.5, 2., 3., 4., 6., 8.];

fn gate_duration(gate: usize) -> f64 {
    match gate {
        0 => 2. / 3.,
        3 => 0.,
        _ => 1.,
    }
}

fn range_env(a: &ns4::SynthPerformance, cc: [f32; 3]) -> f32 {
    modulated(
        unit(a.arp_range_env),
        morph(
            a.arp_range_env_wheel,
            a.arp_range_env_aftertouch,
            a.arp_range_env_ctrl_pedal,
        ),
        cc,
    )
}

// Arp and Poly accent the key velocity. Gate instead adjusts the gain of
// the sustained chord, and only if an accent is present inside the loop.
fn gate_gain(a: &ns4::SynthPerformance, length: usize, index: usize) -> f32 {
    let accents = a.arpeggiator_accent.to_bits();
    if !a.arp_pattern_enabled || accents & ((1_u64 << (2 * length)) - 1) == 0 {
        1.
    } else if (accents >> (2 * index)) & 3 == 1 {
        1.4125376 // +3 dB
    } else {
        0.70794576 // -3 dB
    }
}

// RANGE becomes the gate's single-pole coefficient in Gate mode. The ARM
// control words fit a shape-preserving cubic through four evenly spaced
// settings. Its time constant is independent of the arpeggiator tempo.
fn gate_coefficient(env: f32) -> f32 {
    const VALUES: [f64; 4] = [0.001, 0.004, 0.020, 0.070];
    const SLOPES: [f64; 4] = [
        0.,
        2. * 0.003 * 0.016 / 0.019,
        2. * 0.016 * 0.050 / 0.066,
        0.067,
    ];
    let x = env.clamp(0., 1.) as f64 * 3.;
    let i = (x as usize).min(2);
    let t = x - i as f64;
    let d = VALUES[i + 1] - VALUES[i];
    let curve = (2. * t - 3.) * -d + (t - 2.) * SLOPES[i] + (t - 1.) * SLOPES[i + 1];
    (VALUES[i] + t * (SLOPES[i] + t * curve)) as f32
}
impl Arp {
    // The cursor points at the next cell. Zero denotes no active input.
    pub(super) fn display_cursor(&self) -> u32 {
        if self.count == 0 || !self.running || self.period <= 0. {
            0
        } else {
            self.cursor as u32 + 1
        }
    }

    /// Align the next tick to the shared quarter-note clock. Recompute both
    /// deadlines so a tempo change can occur between the attack and release.
    pub fn sync_grid(
        &mut self,
        a: &ns4::SynthPerformance,
        sr: f32,
        bpm: f32,
        cc: [f32; 3],
        beat: f64,
        jump: bool,
    ) {
        let division = rate_dial(a, cc) * 9 / 128;
        let cycles = DIVISIONS[division];
        self.period = 60. * sr as f64 / (bpm as f64 * cycles);
        let pos = beat * cycles;
        // Treat floating-point roundoff at exact boundaries as zero.
        let pos = if (pos - pos.round()).abs() * self.period < 1e-4 {
            pos.round()
        } else {
            pos
        };
        let index = pos.floor() as i64;
        let phase = pos - pos.floor();
        let length = 2 + raw(a.arp_pattern_length).min(14) as i64;
        let word = if a.arp_pattern_enabled {
            a.arpeggiator_gate.to_bits()
        } else {
            0
        };
        let gate = |i: i64| ((word >> (2 * i.rem_euclid(length))) & 3) as usize;
        let seek = jump
            || !matches!(self.grid, Some((last, d))
            if d == division && (index == last || index == last.saturating_add(1)));
        // A continuous crossing may have a sub-sample overshoot. A seek
        // inside a cell must not synthesize a new off-grid attack.
        let boundary = if seek {
            phase == 0.
        } else {
            self.grid != Some((index, division))
        };
        self.grid = Some((index, division));
        if seek {
            self.release_on_seek = true;
            let upcoming = index.saturating_add(i64::from(!boundary));
            self.cursor = upcoming.rem_euclid(length) as usize;
            self.tied = upcoming != 0 && gate(upcoming - 1) == 2;
            // Count attacks, not cells. A pattern can tie across its last
            // step into the next cycle, but never into the first downbeat.
            let attacks = |end| {
                (0..end)
                    .filter(|&i| gate(i) != 3 && gate(i - 1) != 2)
                    .count() as i64
            };
            self.step = upcoming.div_euclid(length) * attacks(length)
                + attacks(upcoming.rem_euclid(length))
                + i64::from(upcoming > 0 && gate(-1) == 2 && gate(0) != 3);
            if raw(a.arp_direction) == 3 {
                self.random = Draw::at(self.step);
            }
            if (!boundary || self.tied) && raw(a.arpeggiator_mode) == 2 {
                // A tie keeps the level and output lane of the attack.
                let mut origin = index;
                for _ in 1..length {
                    if origin == 0 || gate(origin - 1) != 2 {
                        break;
                    }
                    origin -= 1;
                }
                let cell = origin.rem_euclid(length) as usize;
                self.gate_gain = gate_gain(a, length as usize, cell);
                let pan = if a.arp_pattern_enabled {
                    (a.arpeggiator_pan.to_bits() >> (2 * cell)) & 3
                } else {
                    0
                };
                self.lane = [0, 1, 2, 0][pan as usize];
            }
        }
        self.next = (if boundary { -phase } else { 1. - phase }) * self.period;
        self.off = (gate_duration(gate(index)) - phase) * self.period;
        if self.off.abs() < 1e-4 {
            self.off = 0.;
        }
    }
    // For 240 controller ticks after a free-clock attack, restarting a
    // chord with KB Sync consumes one silent oscillator channel. The ARM
    // sends its on and off in the same DSP pass. Keep MIDI and audio on
    // the ordinary step schedule. The initial empty clock has no pickup.
    pub(super) fn silent_pickup(&self, a: &ns4::SynthPerformance) -> bool {
        let Some(remaining) = self.pickup else {
            return false;
        };
        if self.count != 0
            || self.fresh
            || !a.kb_sync_enabled
            || a.arp_master_clock_enabled
            || a.extern_enabled
            || a.mono_enabled
            || a.legato_enabled
            || raw(a.arpeggiator_mode) >= 2
        {
            return false;
        }
        // A host key at the exact boundary arrives before tick().
        if self.next <= 0. {
            return !self.tied
                && (!a.arp_pattern_enabled
                    || (a.arpeggiator_gate.to_bits() >> (2 * self.cursor)) & 3 != 3);
        }
        remaining > 1e-6
    }
    pub fn note(&mut self, key: u8, vel: u8, ch: u8, gain: f32) {
        if let Some(i) = self.held[..self.count]
            .iter()
            .position(|k| k.key == key && k.ch == ch)
        {
            self.held.copy_within(i + 1..self.count, i);
            self.count -= 1;
        }
        if vel > 0 && gain > 0. && self.count < 128 {
            if self.count == 0 {
                self.fresh = true;
                self.freeze_release = false;
            }
            let i = self.held[..self.count].partition_point(|k| k.key < key);
            self.held.copy_within(i..self.count, i + 1);
            self.held[i] = Key { key, ch, vel, gain };
            self.count += 1;
        }
        if self.count == 0 {
            self.freeze_release = true;
        }
    }
    pub fn tick(
        &mut self,
        a: &ns4::SynthPerformance,
        sr: f32,
        bpm: f32,
        cc: [f32; 3],
        mut emit: impl FnMut(u8, u8, u8, f32, u8),
    ) {
        // Internal, free-running steps are dispatched on one out of
        // every 16 controller ticks. Keep Extern and transport-synced
        // events on the host's sample grid.
        self.free_hz = 24000. / sr as f64;
        let internal = !a.extern_enabled && !a.arp_master_clock_enabled;
        let start = !self.running || (self.fresh && a.kb_sync_enabled);
        if !internal || start {
            self.pickup = None;
        }
        if internal && start {
            // Inputs through tick 5 feed the update at tick 6. Arrivals
            // on tick 6 or later reach the next service interval.
            let wait = if self.free_phase + 1e-8 < 6. {
                6. - self.free_phase
            } else {
                22. - self.free_phase
            };
            self.next = wait / self.free_hz;
            self.quantization = 0.;
        }
        self.running = true;
        if !a.arp_master_clock_enabled {
            self.grid = None;
        }
        if self.fresh && a.kb_sync_enabled && self.grid.is_none() {
            if !internal {
                self.next = 0.;
            }
            self.cursor = 0;
            self.step = 0;
            self.tied = false;
        }
        self.fresh = false;
        let boundary = self.next <= 0.;
        let continuation = boundary && self.tied;
        if self.voices > 0
            && (self.release_on_seek
                || self.count == 0
                || (!self.tied && (self.off <= 0. || boundary)))
        {
            for k in &self.playing[..self.voices] {
                emit(k.key, 0, k.ch, 0., 0)
            }
            self.voices = 0;
        }
        self.release_on_seek = false;
        self.gate_coefficient =
            (raw(a.arpeggiator_mode) == 2).then(|| gate_coefficient(range_env(a, cc)));
        if !boundary {
            return;
        }
        if self.grid.is_none() {
            let dial = rate_dial(a, cc);
            self.period = if a.arp_master_clock_enabled {
                60. * sr as f64 / (bpm as f64 * DIVISIONS[dial * 9 / 128])
            } else {
                30. * sr as f64 / BPM[dial] as f64
            };
        }
        let lateness = self.next;
        self.next += self.period;
        // A pattern advances on the grid. The pitch walk advances only at
        // new attacks. Without KB Sync both keep their position through rests.
        let length = 2 + raw(a.arp_pattern_length).min(14) as usize;
        let cell = |word: u64| {
            if a.arp_pattern_enabled {
                ((word >> (2 * self.cursor)) & 3) as usize
            } else {
                0
            }
        };
        let gate = cell(a.arpeggiator_gate.to_bits());
        if internal {
            let active = self.pickup.is_some() || self.count != 0;
            self.pickup = Some(if active && !continuation && gate != 3 {
                240. / self.free_hz + lateness
            } else {
                0.
            });
        }
        let pan = cell(a.arpeggiator_pan.to_bits());
        let accent = cell(a.arpeggiator_accent.to_bits()) == 1;
        let index = self.cursor;
        self.cursor = (self.cursor + 1) % length;
        self.tied = gate == 2;
        if self.grid.is_none() {
            self.off = self.next - self.period * (1. - gate_duration(gate));
            if internal {
                // Round absolute deadlines up to the hardware grid.
                // Carry the remainder so fractional periods do not drift.
                let tick = 16. / self.free_hz;
                let late = |frames: f64| ((frames / tick - 1e-9).ceil() * tick - frames).max(0.);
                let correction = self.quantization;
                self.quantization = late(self.period - correction);
                self.next += self.quantization - correction;
                self.off += late(self.period * gate_duration(gate) - correction) - correction;
                if self.off.abs() < 1e-6 {
                    self.off = 0.;
                }
            }
        }
        if continuation || gate == 3 {
            if gate == 3 {
                for k in &self.playing[..self.voices] {
                    emit(k.key, 0, k.ch, 0., 0)
                }
                self.voices = 0;
            }
            return;
        }
        let s = self.step;
        self.step = self.step.wrapping_add(1);
        if self.gate_coefficient.is_some() {
            if !self.freeze_release {
                self.lane = [0, 1, 2, 0][pan];
                self.gate_gain = gate_gain(a, length, index);
            }
            return;
        }
        let range = range_env(a, cc);
        let oct = ((range * 127.).round() as usize / 8).min(12);
        let pool = self.count * (1 + oct / 4) + (oct % 4).min(self.count);
        let poly = raw(a.arpeggiator_mode) == 1;
        let positions = if poly { pool - self.count + 1 } else { pool };
        let direction = raw(a.arp_direction);
        if direction == 3 && (self.grid.is_some() || (self.count > 0 && (!poly || positions > 1))) {
            self.random.advance();
        }
        if self.count == 0 {
            return;
        }
        self.lane = [0, 1, 2, 0][pan];
        let offset = walk(
            s,
            positions,
            direction,
            a.arp_zigzag_enabled,
            self.random.byte(),
        );
        let voices = if poly && !a.mono_enabled && !a.legato_enabled {
            self.count
        } else {
            1
        };
        for i in 0..voices {
            // The polyphonic window raises one chord member at a time,
            // retaining each input key's channel, velocity and split gain.
            let slot = key_slot(poly, self.count, offset, i);
            let mut k = self.held[slot % self.count];
            let note = k.key as usize + 12 * (slot / self.count);
            k.key = (if note > 120 {
                108 + (note - 120) % 12
            } else {
                note
            }) as u8;
            if accent {
                k.vel = velocity::accent(k.vel);
            }
            self.playing[self.voices] = k;
            self.voices += 1;
            emit(k.key, k.vel, k.ch, k.gain, self.lane)
        }
    }
    pub fn gate(&mut self, left: &mut [f32], right: &mut [f32], sr: f32) {
        // Before the first key the free-running gate already has a phase.
        // During a released tail, keep the previous gate state so that a
        // later step cannot re-open a rest on that tail.
        if !self.freeze_release {
            self.gate_open = self.off > 0.;
        }
        let targets = match (self.gate_open, self.lane) {
            (false, _) => [0., 0.],
            (_, 1) => [self.gate_gain, 0.],
            (_, 2) => [0., self.gate_gain],
            _ => [self.gate_gain; 2],
        };
        let alpha = self.gate_coefficient.unwrap_or(0.);
        let step = (1. - (1. - alpha as f64).powf(voice::CONTROL_HZ / sr as f64)) as f32;
        for (l, r) in left.iter_mut().zip(right) {
            for (g, target) in self.level.iter_mut().zip(targets) {
                *g += (target - *g) * step;
                if *g < 1e-20 {
                    *g = 0.;
                }
            }
            *l *= self.level[0];
            *r *= self.level[1];
        }
    }
    pub fn restart_from(&mut self, old: &Self) {
        self.last = old.last;
        self.tail.add(old.last);
    }
    pub fn finish(&mut self, left: &mut [f32], right: &mut [f32], sr: f32) {
        self.tail.mix(left, right, sr);
        self.last = [left[left.len() - 1], right[right.len() - 1]];
    }
    pub fn span(&self, limit: usize) -> usize {
        let eps = if self.grid.is_some() { 1e-4 } else { 1e-6 };
        let mut n = limit.min((self.next - eps).ceil() as usize);
        if self.off > 0. && (self.count > 0 || self.gate_coefficient.is_some()) {
            n = n.min((self.off - eps).ceil() as usize);
        }
        n.max(1)
    }
    pub fn advance(&mut self, n: usize) {
        if self.running {
            self.free_phase = (self.free_phase + n as f64 * self.free_hz).rem_euclid(16.);
            self.next -= n as f64;
            self.off -= n as f64;
            if let Some(remaining) = &mut self.pickup {
                *remaining = (*remaining - n as f64).max(0.);
            }
            if self.next.abs() < 1e-6 {
                self.next = 0.;
            }
            if self.off.abs() < 1e-6 {
                self.off = 0.;
            }
        }
    }
}

// Front-panel free rate, in quarter notes per minute. See Stage-calibration.md.
#[rustfmt::skip]
const BPM: [u16;128] = [
    16,16,18,20,24,26,28,30,34,36,38,42,44,46,48,50,
    54,56,58,60,62,64,66,68,70,72,74,76,78,78,80,82,
    84,86,86,88,90,92,94,94,96,98,100,100,102,104,106,108,
    108,110,112,114,116,118,120,122,124,126,128,130,132,134,138,140,
    142,146,148,152,154,158,162,166,170,174,178,182,186,190,196,200,
    204,210,216,220,226,232,238,244,252,258,266,274,282,290,298,308,
    318,328,338,350,362,376,392,410,428,450,472,494,520,546,574,602,
    632,662,696,728,762,798,834,872,910,950,990,1030,1072,1114,1156,1200
];

// Firmware Random draws a byte by summing two counters. Keep the sequence
// local to a layer so locating the host transport is deterministic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Draw(u32, u32);

impl Default for Draw {
    fn default() -> Self {
        Self(0x9ed7f078, 0x12345678)
    }
}

impl Draw {
    const MULT: u32 = 0x0bb38435;
    const INC: u32 = 0x3619636b;
    const FEEDBACK: u32 = 0x1d872b41;

    fn byte(self) -> u8 {
        self.0.wrapping_add(self.1) as u8
    }

    fn shift(b: u32) -> u32 {
        (b << 1) ^ if b >> 31 != 0 { Self::FEEDBACK } else { 0 }
    }

    fn advance(&mut self) {
        self.0 = self.0.wrapping_mul(Self::MULT).wrapping_add(Self::INC);
        if self.0 == 0 {
            self.0 = Self::INC;
        }
        self.1 = Self::shift(self.1);
    }

    fn at(step: i64) -> Self {
        // The first counter skips zero. Draw::default() occurs 0x8c0ebbd8
        // advances after zero in the original, unshortened sequence.
        let phase = (step.rem_euclid(u32::MAX as i64) + 0x8c0ebbd8 - 1) % u32::MAX as i64 + 1;
        let a = clock::random_at(0, Self::MULT, Self::INC, phase);
        // Compose powers of the shift (or its inverse for negative beats)
        // without replaying an arbitrary number of notes on the audio thread.
        let compose = |mut x: u32, mut mask: u32| {
            let mut y = 0;
            while mask != 0 {
                if mask & 1 != 0 {
                    y ^= x;
                }
                x = Self::shift(x);
                mask >>= 1;
            }
            y
        };
        let mut b = Self::default().1;
        let mut stride = if step < 0 {
            (Self::FEEDBACK >> 1) | (1 << 31)
        } else {
            2
        };
        let mut remaining = step.unsigned_abs();
        while remaining != 0 {
            if remaining & 1 != 0 {
                b = compose(b, stride);
            }
            stride = compose(stride, stride);
            remaining >>= 1;
        }
        Self(a, b)
    }
}

fn key_slot(poly: bool, count: usize, offset: usize, voice: usize) -> usize {
    if poly {
        voice + offset.saturating_sub(voice).div_ceil(count) * count
    } else {
        offset
    }
}

fn walk(step: i64, n: usize, direction: u8, zigzag: bool, random: u8) -> usize {
    if n <= 1 {
        return 0;
    }
    let cycle = if direction == 2 {
        if zigzag {
            4 * n.saturating_sub(3).max(1)
        } else {
            2 * (n - 1)
        }
    } else {
        2 * n
    };
    let step = step.rem_euclid(cycle as i64) as usize;
    let forward = |s: usize| {
        if zigzag {
            (s / 2 + 2 * (s % 2)) % n
        } else {
            s % n
        }
    };
    match direction {
        1 => n - 1 - forward(step),
        2 if zigzag && n <= 3 => (step % 2) * (n - 1),
        2 => {
            let half = if zigzag { 2 * (n - 3) } else { n - 1 };
            let t = step % (2 * half);
            if t < half {
                forward(t)
            } else {
                n - 1 - forward(t - half)
            }
        }
        3 => (random as usize * n) / 256,
        _ => forward(step),
    }
}
#[test]
fn gates_do_not_move_with_host_block_size() {
    let events = |block: usize| {
        let p = ns4::SynthPerformance::try_from([0u8; 47]).unwrap();
        let mut arp = Arp::default();
        arp.note(60, 100, 0, 1.);
        let mut at = 0;
        let mut events = Vec::new();
        while at < 200000 {
            arp.tick(&p, 48000., 120., [0.; 3], |k, v, _, _, _| {
                events.push((at, k, v))
            });
            let n = arp.span(block.min(200000 - at));
            arp.advance(n);
            at += n;
        }
        events
    };
    assert_eq!(
        &events(512)[..4],
        &[
            (12, 60, 100),
            (60012, 60, 0),
            (90028, 60, 100),
            (150028, 60, 0)
        ]
    );
    assert_eq!(events(127), events(512));
}

#[test]
fn display_reports_active_steps_and_stops_at_note_off() {
    let p = ns4::SynthPerformance::try_from([0u8; 47]).unwrap();
    let mut arp = Arp::default();
    arp.note(60, 100, 0, 1.);
    assert_eq!(arp.display_cursor(), 0);
    arp.tick(&p, 48000., 120., [0.; 3], |_, _, _, _, _| {});
    arp.advance(12);
    arp.tick(&p, 48000., 120., [0.; 3], |_, _, _, _, _| {});
    assert_eq!(arp.display_cursor(), 2);
    arp.note(60, 0, 0, 1.);
    assert_eq!(arp.display_cursor(), 0);
}

#[test]
fn held_order_release() {
    let mut a = Arp::default();
    a.note(72, 100, 0, 1.);
    a.note(55, 110, 1, 1.);
    a.note(72, 80, 0, 1.);
    assert_eq!(a.count, 2);
    assert_eq!(a.held[0].key, 55);
    a.note(72, 0, 1, 0.);
    assert_eq!(a.count, 2);
    a.note(72, 0, 0, 0.);
    a.note(55, 0, 1, 0.);
    assert_eq!(a.count, 0);
}

#[cfg(test)]
mod grid {
    use super::*;
    fn settings(fields: &[(usize, usize, u32)]) -> ns4::SynthPerformance {
        let mut raw = [0; 47];
        for &(start, n, value) in fields {
            for i in 0..n {
                let bit = start + i;
                raw[bit / 8] |= (((value >> (n - 1 - i)) & 1) as u8) << (7 - bit % 8);
            }
        }
        ns4::SynthPerformance::try_from(raw).unwrap()
    }
    fn idle_until(a: &ns4::SynthPerformance, sr: f32, block: usize, tick: usize) -> Arp {
        let mut arp = Arp::default();
        let mut left = (tick as f64 * sr as f64 / 24000.).ceil() as usize;
        while left > 0 {
            arp.tick(a, sr, 120., [0.; 3], |_, _, _, _, _| unreachable!());
            let n = arp.span(left.min(block));
            arp.advance(n);
            left -= n;
        }
        arp
    }
    #[test]
    fn pickup_follows_the_empty_clock_and_only_the_first_chord_key() {
        for dial in [96, 100, 106, 117, 127] {
            let bpm = BPM[dial] as usize;
            let edge = 6 + 16 * (45000_usize.div_ceil(bpm));
            for mode in [0, 1] {
                let p = settings(&[(131, 1, 1), (128, 2, mode), (167, 7, dial as u32)]);
                for sr in [44100., 48000., 96000.] {
                    for block in [1, 127, 512] {
                        for t in [6, 245, edge - 1, edge, edge + 239, edge + 240, edge + 300] {
                            let mut arp = idle_until(&p, sr, block, t);
                            assert_eq!(
                                arp.silent_pickup(&p),
                                (edge..edge + 240).contains(&t),
                                "dial {dial}, sr {sr}, block {block}, tick {t}"
                            );
                            arp.note(60, 100, 0, 1.);
                            assert!(!arp.silent_pickup(&p));
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn pickup_excludes_ties_rests_and_other_clock_or_voice_modes() {
        let make = |gate| settings(&[(131, 1, 1), (167, 7, 106), (130, 1, 1), (234, 32, gate)]);
        for (gate, expected) in [(0, true), (3, true), (8, true), (2, false), (12, false)] {
            let p = make(gate);
            for t in [1542, 1612] {
                assert_eq!(idle_until(&p, 48000., 127, t).silent_pickup(&p), expected);
            }
        }
        let mut p = make(0);
        let arp = idle_until(&p, 48000., 127, 1612);
        assert!(arp.silent_pickup(&p));
        p.extern_enabled = true;
        assert!(!arp.silent_pickup(&p));
        for f in [(166, 1, 1), (69, 2, 1), (69, 2, 2), (128, 2, 2)] {
            assert!(!arp.silent_pickup(&settings(&[(131, 1, 1), f])));
        }
        assert!(!arp.silent_pickup(&settings(&[])));
    }
    #[test]
    fn pickup_restarts_for_a_released_chord_on_its_own_grid() {
        let p = settings(&[(131, 1, 1), (167, 7, 106)]);
        for t in [2229, 2230, 2469, 2470] {
            let mut arp = idle_until(&p, 48000., 127, 680);
            let mut at = 680 * 2;
            arp.note(61, 100, 0, 1.);
            for end in [1800 * 2, t * 2] {
                while at < end {
                    arp.tick(&p, 48000., 120., [0.; 3], |_, _, _, _, _| {});
                    let n = arp.span((end - at).min(127));
                    arp.advance(n);
                    at += n;
                }
                if end == 1800 * 2 {
                    arp.note(61, 0, 0, 0.);
                }
            }
            assert_eq!(arp.silent_pickup(&p), (2230..2470).contains(&t));
        }
    }
    fn play(p: &ns4::SynthPerformance, start: usize, end: usize) -> Vec<(usize, u8)> {
        let mut arp = Arp::default();
        let mut notes = Vec::new();
        let mut at = 0;
        while at < end {
            if at == start {
                for key in [48, 64, 79] {
                    arp.note(key, 100, 0, 1.);
                }
            }
            arp.tick(p, 48000., 120., [0.; 3], |key, v, _, _, _| {
                if v != 0 {
                    notes.push((at, key))
                }
            });
            let n = arp.span(127.min(if at < start { start - at } else { end - at }));
            arp.advance(n);
            at += n;
        }
        notes
    }
    #[test]
    fn master_clock_retimes_pending_attack_and_release() {
        let p = settings(&[(131, 1, 1), (166, 1, 1), (167, 7, 64)]);
        let run = |block: usize| {
            let mut arp = Arp::default();
            let mut notes = Vec::new();
            let mut at = 0;
            let mut beat = 0.125;
            arp.note(60, 100, 0, 1.);
            for (end, bpm) in [(3000, 120.), (23000, 60.), (37000, 120.)] {
                while at < end {
                    arp.sync_grid(&p, 48000., bpm, [0.; 3], beat, at == 0);
                    arp.tick(&p, 48000., bpm, [0.; 3], |_, v, _, _, _| {
                        notes.push((at, v))
                    });
                    let n = arp.span(block.min(end - at));
                    beat += n as f64 * bpm as f64 / (60. * 48000.);
                    arp.advance(n);
                    at += n;
                }
            }
            notes
        };
        // Per-layer KB Sync must not override the shared clock's decision.
        assert_eq!(run(127), [(15000, 100), (27000, 0), (31000, 100)]);
        assert_eq!(run(127), run(512));
    }
    #[test]
    fn seek_restores_pattern_step_pitch_walk_and_random_state() {
        for direction in 0..=3 {
            let p = settings(&[
                (130, 1, 1),
                (163, 2, direction),
                (166, 1, 1),
                (167, 7, 64),
                (198, 4, 2),
                (234, 32, 0x32),
            ]);
            let mut linear = Arp::default();
            let mut seek = Arp::default();
            for arp in [&mut linear, &mut seek] {
                for key in [48, 64, 79] {
                    arp.note(key, 100, 0, 1.);
                }
            }
            for i in 0..40 {
                let tick = |arp: &mut Arp, jump| {
                    let mut attack = None;
                    arp.sync_grid(&p, 48000., 120., [0.; 3], i as f64 / 2., jump);
                    arp.tick(&p, 48000., 120., [0.; 3], |k, v, _, _, _| {
                        if v > 0 {
                            attack = Some(k);
                        }
                    });
                    (attack, arp.random)
                };
                assert_eq!(tick(&mut linear, false), tick(&mut seek, true));
            }
        }
    }
    #[test]
    fn gate_tie_keeps_attack_lane_and_accent_on_seek() {
        let p = settings(&[
            (128, 2, 2),
            (130, 1, 1),
            (132, 7, 127),
            (166, 1, 1),
            (167, 7, 64),
            (202, 32, 1),
            (234, 32, 2),
            (266, 32, 9),
        ]);
        let mut arp = Arp::default();
        arp.note(60, 100, 0, 1.);
        for beat in [0., 0.5, 0.6] {
            arp.sync_grid(&p, 48000., 120., [0.; 3], beat, true);
            arp.tick(&p, 48000., 120., [0.; 3], |_, _, _, _, _| unreachable!());
            let mut left = [1.; 256];
            let mut right = left;
            arp.gate(&mut left, &mut right, 48000.);
            assert!((left[255] - 1.41254).abs() < 0.001 && right[255] == 0.);
        }
        assert!((gate_gain(&p, 2, 1) - 0.70794576).abs() < 1e-6);
        for fields in [vec![(130, 1, 1), (202, 32, 16)], vec![(202, 32, 1)]] {
            let q = settings(&fields);
            assert_eq!(gate_gain(&q, 2, 0), 1.);
            assert_eq!(gate_gain(&q, 2, 1), 1.);
        }
    }
    #[test]
    fn gate_uses_current_phase_across_seek_and_division_changes() {
        let mut arp = Arp::default();
        arp.note(60, 100, 0, 1.);
        for (beat, rate, jump, open) in [
            (-0.1, 64, true, false),
            (0., 64, false, true),
            (0.375, 64, true, false),
            (0.375, 96, false, true),
        ] {
            let p = settings(&[(128, 2, 2), (132, 7, 127), (166, 1, 1), (167, 7, rate)]);
            arp.sync_grid(&p, 48000., 120., [0.; 3], beat, jump);
            arp.tick(&p, 48000., 120., [0.; 3], |_, _, _, _, _| unreachable!());
            let mut l = [1.; 128];
            arp.gate(&mut l, &mut [1.; 128], 48000.);
            assert!((l[127] - if open { 1. } else { 0. }).abs() < 0.016);
        }
    }
    #[test]
    fn free_clock_keeps_fractional_period_across_long_runs() {
        let p = settings(&[(131, 1, 1), (167, 7, 96)]);
        for sr in [44100., 48000., 96000.] {
            let mut arp = Arp::default();
            arp.note(60, 100, 0, 1.);
            let mut now = 0usize;
            let mut step = 0usize;
            while step < 512 {
                arp.tick(&p, sr, 120., [0.; 3], |_, vel, _, _, _| {
                    let quarter = 3 * step + if vel > 0 { 0 } else { 2 };
                    let tick = (quarter * 15000).div_ceil(318);
                    let due = (6 + tick * 16) as f64 * sr as f64 / 24000.;
                    assert_eq!(now, due.ceil() as usize, "{sr} step {step}");
                    if vel == 0 {
                        step += 1;
                    }
                });
                let n = arp.span(127);
                arp.advance(n);
                now += n;
            }
        }
    }
    #[test]
    fn empty_keyboard_keeps_clock_unless_synced() {
        for (rate, expected) in [(33, 16780), (60, 21836), (62, 20908)] {
            let p = settings(&[(167, 7, rate)]);
            assert_eq!(play(&p, 12000, 25000)[0].0, expected);
            let p = settings(&[(167, 7, rate), (131, 1, 1)]);
            assert_eq!(play(&p, 12000, 25000)[0], (12012, 48));
        }
    }
    #[test]
    fn poly_inverts_one_voice_per_step() {
        let p = settings(&[(128, 2, 1), (132, 7, 47), (167, 7, 54)]);
        let keys: Vec<_> = play(&p, 0, 60013).into_iter().map(|e| e.1).collect();
        assert_eq!(
            keys,
            [48, 64, 79, 60, 64, 79, 60, 76, 79, 60, 76, 91, 72, 76, 91, 48, 64, 79]
        );
    }
    #[test]
    fn tied_step_and_rest_do_not_consume_notes() {
        // Four steps: tie into E, rest, E. New cycle starts on the third key.
        let p = settings(&[(130, 1, 1), (167, 7, 54), (198, 4, 2), (234, 32, 0x32)]);
        assert_eq!(play(&p, 0, 48013), [(12, 48), (36012, 64), (48012, 79)]);
    }
    #[test]
    fn gate_shapes_sustained_chord_without_new_note_events() {
        let p = settings(&[(128, 2, 2), (132, 7, 127), (167, 7, 54)]);
        assert!(play(&p, 0, 48000).is_empty());
        let mut arp = Arp::default();
        arp.note(60, 100, 0, 1.);
        arp.tick(&p, 48000., 120., [0.; 3], |_, _, _, _, _| unreachable!());
        assert_eq!(arp.span(128), 12);
        arp.advance(12);
        arp.tick(&p, 48000., 120., [0.; 3], |_, _, _, _, _| unreachable!());
        for expected in [1., 0.] {
            let mut l = [1.; 128];
            let mut r = [0.5; 128];
            arp.gate(&mut l, &mut r, 48000.);
            assert!((l[127] - expected).abs() < 0.016);
            assert_eq!(r[127], l[127] * 0.5);
            arp.advance(8000);
        }
    }
}
