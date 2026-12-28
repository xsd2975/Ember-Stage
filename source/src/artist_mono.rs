//! Per-layer keyboard priority and portamento. Held keys are shared by
//! the sampled and oscillator paths, including arpeggiator events.
use super::*;

#[derive(Clone, Copy, Default)]
struct Key {
    note: u8,
    channel: u8,
    velocity: u8,
    gain: f32,
    lane: u8,
    sustained: bool,
}

impl Key {
    fn same(self, other: Self) -> bool {
        self.note == other.note && self.channel == other.channel
    }
}

#[derive(Default)]
pub(super) struct Mono {
    stack: Vec<Key>,
    priority: u8,
    legato: bool,
    pedal: bool,
    rate: f64,
    pitch: Option<f64>,
    target: f64,
    speed: f64,
    glide_wait: f64,
    first_age: Option<f64>,
    pending: Option<(Key, f64)>,
    detached_chord: bool,
    muted: bool,
}

/// Semitones per PNO2 pass before the interval-dependent multiplier.
pub(super) fn glide_rate(raw: u8) -> f64 {
    if raw == 0 {
        return 0.;
    }
    0.005094088104029441 * 1.0350483349340645_f64.powi(64 - i32::from(raw))
}

impl Mono {
    pub fn new(a: &ns4::SynthPerformance) -> Option<Self> {
        (a.mono_enabled || a.legato_enabled)
            .then(|| Self::configured(raw(a.voice_priority), a.legato_enabled, raw(a.glide)))
    }

    fn configured(priority: u8, legato: bool, glide: u8) -> Self {
        Self {
            stack: Vec::with_capacity(128 * 16),
            legato,
            priority,
            rate: glide_rate(glide),
            ..Self::default()
        }
    }

    pub fn inherit(&mut self, old: &mut Self) {
        std::mem::swap(&mut self.stack, &mut old.stack);
        self.pedal = old.pedal;
        self.pitch = old.pitch;
        self.target = old.target;
        self.speed = old.speed;
        self.glide_wait = old.glide_wait;
        self.first_age = old.first_age;
        self.pending = old.pending;
        self.detached_chord = old.detached_chord;
        self.muted = old.muted;
    }
    pub fn reset(&mut self) {
        self.stack.clear();
        self.pitch = None;
        self.pedal = false;
        self.glide_wait = 0.;
        self.first_age = None;
        self.pending = None;
        self.detached_chord = false;
        self.muted = false;
    }

    fn sounding(&self) -> Option<Key> {
        self.stack.last().copied().filter(|_| !self.muted)
    }

    fn change(&mut self, key: Key) -> bool {
        if key.velocity != 0 && key.gain <= 0. {
            return false;
        }
        let before = self.sounding();
        if key.velocity != 0
            && self.stack.last().is_some_and(|top| match self.priority {
                1 => key.note > top.note,
                2 => key.note < top.note,
                _ => false,
            })
        {
            // In the LO probe a suppressed high note never reappears
            // when the low key is released, even if still held.
            return false;
        }
        if let Some(i) = self.stack.iter().position(|k| k.same(key)) {
            if key.velocity != 0 && !self.stack[i].sustained {
                // A second down on an already depressed key doesn't
                // move it to the top of the last-note priority stack.
                return false;
            }
            if self.pedal && key.velocity == 0 {
                self.stack[i].sustained = true;
                return false;
            }
            self.stack.remove(i);
        }
        if key.velocity != 0 {
            self.stack.push(key);
            self.muted = false;
            true
        } else if let Some(prev) = before.filter(|k| k.same(key)) {
            // At the audio output LO/HI stop on physical key-up. In
            // last-note mode a returning pitch keeps the latest velocity.
            self.muted = self.priority != 0;
            if let Some(next) = self.stack.last_mut().filter(|_| !self.muted) {
                next.velocity = prev.velocity;
            }
            true
        } else {
            false
        }
    }

    fn retarget(&mut self, overlap: bool) {
        let Some(key) = self.sounding() else { return };
        self.target = key.note as f64;
        if self.rate == 0. || (self.legato && !overlap) {
            self.pitch = Some(self.target);
        }
        let from = *self.pitch.get_or_insert(self.target);
        // The pitch slope is constant during a transition. Measurements
        // at 1..36 semitones show a nonzero intercept versus distance.
        let step = self.rate * (0.47 + 0.03 * (self.target - from).abs());
        self.speed = (step * 16777216.).floor() * (voice::CONTROL_HZ / 16777216.);
        // Intersecting the measured ramp with the prior pitch puts its
        // onset two PNO2 control periods after each voice update.
        self.glide_wait = 2. / voice::CONTROL_HZ;
    }

    pub fn render(&mut self, sr: f32, pitch: &mut [f32]) {
        let Some(value) = &mut self.pitch else { return };
        self.detached_chord = false;
        let dt = pitch.len() as f64 / sr as f64;
        if let Some(age) = &mut self.first_age {
            *age += dt;
        }
        if let Some((_, time)) = &mut self.pending {
            *time -= dt;
        }
        let clock = 1. / sr as f64;
        for x in pitch {
            if *value == self.target {
                break;
            }
            *x += (*value - self.target) as f32;
            let active_time = (clock - self.glide_wait).max(0.);
            self.glide_wait = (self.glide_wait - clock).max(0.);
            let step = self.speed * active_time;
            *value += (self.target - *value).clamp(-step, step);
        }
    }

    pub fn span(
        &mut self,
        frames: usize,
        sr: f32,
        bank: &mut Option<Box<Engine>>,
        osc: &mut Option<voice::Osc>,
    ) -> usize {
        if let Some((initial, seconds)) = self.pending {
            let n = (seconds * sr as f64 - 1e-6).ceil() as usize;
            if n > 0 {
                return frames.min(n);
            }
            self.pending = None;
            self.publish(Some(initial), bank, osc);
        }
        frames
    }

    fn publish(
        &mut self,
        before: Option<Key>,
        bank: &mut Option<Box<Engine>>,
        osc: &mut Option<voice::Osc>,
    ) {
        let after = self.sounding();
        let mut before = before;
        if let Some((initial, _)) = self.pending {
            if let Some(next) = after {
                // A third key replaces the destination of the same slide.
                if next.same(initial) {
                    self.pending = None;
                }
                return;
            }
            self.pending = None;
            before = Some(initial);
        }
        if self.pitch.is_none() {
            self.first_age = Some(0.);
        } else if self
            .first_age
            .take()
            .is_some_and(|age| age >= 1. / voice::CONTROL_HZ)
            && osc.is_some()
            && after.is_some()
        {
            if let Some(initial) = before {
                // Only the first overlap on a newly allocated oscillator
                // waits 5 ms. Simultaneous keys and later changes don't.
                self.pending = Some((initial, 0.005));
                return;
            }
        }
        if before.is_none() && self.pitch.is_some() {
            self.detached_chord = true;
        }
        self.retarget(before.is_some() && !self.detached_chord);
        if let Some(s) = osc {
            if let Some(k) = after {
                s.note_lane(k.note, k.velocity, k.channel, k.gain, k.lane);
            } else if let Some(k) = before {
                s.note(k.note, 0, k.channel, 0.);
            }
        }
        if let Some(e) = bank {
            if let Some(k) = after {
                let mut retuned = false;
                for v in &mut e.voices {
                    if v.level <= 0. || v.up {
                        continue;
                    }
                    if self.legato && before.is_some() && v.held {
                        v.step *= ((k.note as f64 - v.key as f64) / 12.).exp2();
                        v.key = k.note;
                        v.channel = k.channel;
                        v.lane = k.lane;
                        retuned = true;
                    } else {
                        v.held = false;
                        v.pedal = false;
                        v.captured = false;
                        v.fade = 0.975;
                    }
                }
                if !retuned {
                    sample_key(e, k.note, k.velocity, k.channel, k.gain, k.lane)
                }
            } else if let Some(k) = before {
                e.route(k.note as i32, 0, k.channel, 0.);
            }
        }
    }

    pub fn pedal(
        &mut self,
        down: bool,
        bank: &mut Option<Box<Engine>>,
        osc: &mut Option<voice::Osc>,
    ) {
        self.pedal = down;
        if !down {
            let before = self.sounding();
            self.stack.retain(|k| !k.sustained);
            if before.is_some_and(|k| k.sustained) {
                self.publish(before, bank, osc)
            }
        }
    }
}

/// At a full-length arp boundary the off and on are one voice update.
/// Publish only the final state, keeping the original voice for Legato.
#[derive(Default)]
pub(super) struct Step(Option<Option<Key>>);

impl Step {
    pub fn push(&mut self, m: &mut Mono, note: u8, velocity: u8, channel: u8, gain: f32, lane: u8) {
        let before = m.sounding();
        if m.change(Key {
            note,
            velocity,
            channel,
            gain,
            lane,
            sustained: false,
        }) {
            self.0.get_or_insert(before);
        }
    }

    pub fn finish(
        self,
        m: &mut Mono,
        bank: &mut Option<Box<Engine>>,
        osc: &mut Option<voice::Osc>,
    ) {
        if let Some(before) = self.0 {
            m.publish(before, bank, osc);
        }
    }
}

fn sample_key(bank: &mut Engine, note: u8, velocity: u8, channel: u8, gain: f32, lane: u8) {
    bank.route(note as i32, velocity, channel, gain);
    if velocity != 0 && lane != 0 {
        // route() releases a prior hit on this key before allocating the
        // new one. Leave its release tail attached to the old lane.
        for v in &mut bank.voices {
            if v.held && !v.up && v.key == note && v.channel == channel {
                v.lane = lane;
            }
        }
    }
}

pub(super) fn route(
    mono: &mut Option<Mono>,
    bank: &mut Option<Box<Engine>>,
    oscillators: &mut [Option<voice::Osc>; 3],
    layer: usize,
    note: u8,
    velocity: u8,
    channel: u8,
    gain: f32,
) {
    if let Some(m) = mono {
        let before = m.sounding();
        if m.change(Key {
            note,
            velocity,
            channel,
            gain,
            lane: 0,
            sustained: false,
        }) {
            m.publish(before, bank, &mut oscillators[layer]);
        }
    } else {
        poly_lane(bank, oscillators, layer, note, velocity, channel, gain, 0);
    }
}

pub(super) fn poly_lane(
    bank: &mut Option<Box<Engine>>,
    oscillators: &mut [Option<voice::Osc>; 3],
    layer: usize,
    note: u8,
    velocity: u8,
    channel: u8,
    gain: f32,
    lane: u8,
) {
    if let Some(e) = bank {
        sample_key(e, note, velocity, channel, gain, lane);
    }
    voice::poly_lane(oscillators, layer, note, velocity, channel, gain, lane);
}

#[cfg(test)]
mod tests {
    use super::*;
    fn key(m: &mut Mono, note: u8, on: bool) {
        let before = m.sounding();
        if m.change(Key {
            note,
            velocity: if on { 100 } else { 0 },
            gain: 1.,
            ..Key::default()
        }) {
            m.publish(before, &mut None, &mut None);
        }
    }
    #[test]
    fn priority_and_pedal() {
        for (mode, expected) in [(0, 60), (1, 48), (2, 72)] {
            let mut m = Mono::configured(mode, false, 0);
            for n in [48, 72, 60] {
                key(&mut m, n, true)
            }
            assert_eq!(m.target, expected as f64);
            m.pedal(true, &mut None, &mut None);
            key(&mut m, expected, false);
            assert_eq!(m.stack.last().unwrap().note, expected);
            m.pedal(false, &mut None, &mut None);
            assert_eq!(
                m.stack.last().map(|k| k.note),
                match mode {
                    0 => Some(72),
                    1 => None,
                    _ => Some(48),
                }
            );
        }
    }
    #[test]
    fn held_key_ignores_repeat_and_last_note_keeps_velocity_on_return() {
        for legato in [true, false] {
            let mut m = Mono::configured(0, legato, 0);
            key(&mut m, 60, true);
            key(&mut m, 72, true);
            let next = Key {
                note: 48,
                velocity: 73,
                gain: 1.,
                ..Key::default()
            };
            assert!(m.change(next));
            key(&mut m, 60, true);
            for expected in [48, 72, 60] {
                let top = m.sounding().unwrap();
                assert_eq!((top.note, top.velocity), (expected, 73));
                key(&mut m, expected, false);
            }
            assert!(m.sounding().is_none());
        }
    }
    #[test]
    fn priority_stops_on_release_even_if_an_older_key_is_down() {
        for (priority, other) in [(1, 48), (2, 72)] {
            let mut m = Mono::configured(priority, false, 0);
            key(&mut m, 60, true);
            key(&mut m, other, true);
            assert_eq!(m.sounding().unwrap().note, other);
            key(&mut m, other, false);
            key(&mut m, 60, true);
            assert!(m.sounding().is_none());
            key(&mut m, 60, false);
            key(&mut m, 60, true);
            assert_eq!(m.sounding().unwrap().note, 60);
        }
    }
    #[test]
    fn simultaneous_chord_and_rate() {
        for (v, rate) in [(50, 261.35), (97, 51.78), (127, 18.4)] {
            let mut m = Mono::configured(0, true, v);
            for n in [43, 60, 76] {
                key(&mut m, n, true)
            }
            let mut x = [0.; 4800];
            for block in x.chunks_mut(113) {
                m.render(48000., block)
            }
            assert_eq!(x[0], -33.);
            assert!((x[4799] + 33. - rate * 0.1).abs() < 0.09);
        }
    }
    #[test]
    fn detached_legato_resets_pitch() {
        for legato in [false, true] {
            let mut m = Mono::configured(0, legato, 64);
            key(&mut m, 48, true);
            key(&mut m, 48, false);
            key(&mut m, 72, true);
            assert_eq!(m.pitch, Some(if legato { 72. } else { 48. }));
            m.reset();
            assert!(m.stack.is_empty() && m.pitch.is_none());
        }
    }
}
