//! Piano layer controls, note dynamics and the stereo sample-DSP cascade.
#[path = "piano_dynamics.rs"]
mod dynamics;
#[path = "piano_fits.rs"]
mod fits;
use crate::piano_clock::RECENT;
pub(crate) use dynamics::resonance::Bank as ResonanceBank;
pub(crate) use dynamics::{initial_mix, Damping, Note, Pedals, Release, Sound, Tables, FS};
use std::f64::consts::PI;
use std::sync::Arc;

// PCM -> SMP bus: 2 * 0.25 ramp * 0.875 pan. The dry full-fader
// bus gain was measured independently at 0.53260.
pub(super) const TRIM: f32 = 0.4375 * 0.53260 / (0.68 * 0.54 * 0.273842);

#[derive(Clone, Copy, Default)]
pub(super) struct Recent {
    input: [[f32; 2]; RECENT],
    next: usize,
}

impl Recent {
    #[inline]
    pub(super) fn append(&mut self, pair: [f32; 2]) {
        self.input[self.next] = pair;
        self.next = (self.next + 1) % RECENT;
    }
}

#[derive(Clone, Copy, Default)]
struct Section {
    b: [f64; 3],
    a: [f64; 2],
    z: [[f64; 2]; 2],
}

impl Section {
    fn from_words([b0, b1, a1, b2, a2]: [f64; 5]) -> Self {
        Self {
            b: [b0, b1, b2],
            a: [-a1, -a2],
            ..Self::default()
        }
    }
    fn new((kind, hz, q, db): (u8, f64, f64, f64), sr: f64) -> Self {
        let k = (PI * (hz / sr).min(0.46)).tan();
        let g = 10f64.powf(db / 40.);
        // Coefficients in increasing powers of s. Prewarp and apply the
        // bilinear transform at the host rate, separately for every stage.
        let (num, den) = match kind {
            0 => ([1., g / q, 1.], [1., 1. / (g * q), 1.]),
            1 => ([1., g / q, g * g], [1., 1. / (g * q), 1. / (g * g)]),
            _ => ([1., 0., 0.], [1., 1. / q, 1.]),
        };
        let bilinear = |[c, d, e]: [f64; 3]| {
            [
                c * k * k + d * k + e,
                2. * (c * k * k - e),
                c * k * k - d * k + e,
            ]
        };
        let [scale, a1, a2] = bilinear(den);
        Self {
            b: bilinear(num).map(|v| v / scale),
            a: [a1 / scale, a2 / scale],
            ..Self::default()
        }
    }
    fn step(&mut self, x: f64, ch: usize) -> f64 {
        let z = &mut self.z[ch];
        let y = x * self.b[0] + z[0];
        z[0] = x * self.b[1] + z[1] - self.a[0] * y;
        z[1] = x * self.b[2] - self.a[1] * y;
        y
    }
}

#[derive(Clone, Copy, Default)]
struct Color {
    gain: f64,
    sections: [Section; 11],
    count: usize,
}

impl Color {
    #[inline]
    fn step(&mut self, mut x: f64, ch: usize) -> f64 {
        if self.count > 0 {
            x *= self.gain;
            for stage in &mut self.sections[..self.count] {
                x = stage.step(x, ch);
            }
        }
        x
    }
}

// Allocate with the bank, never in the render or edit path. Both channels
// use one interpolation clock. A second edit during a fade replaces the
// queued target and leaves the two running cascades undisturbed.
#[derive(Clone, Copy, Default)]
struct Timbre {
    active: Color,
    previous: Color,
    pending: Option<Color>,
    duration: u32,
    remaining: u32,
    audible: u32,
}

impl Timbre {
    fn select(&mut self, color: Color, sr: f64) {
        if self.audible == 0 {
            self.remaining = 0;
            self.pending = None;
            self.active = color;
        } else if self.remaining != 0 {
            self.pending = Some(color);
        } else {
            self.previous = self.active;
            self.active = color;
            self.duration = (sr * 0.004).round().max(1.) as u32;
            self.remaining = self.duration;
        }
    }

    fn reset(&mut self) {
        if let Some(latest) = self.pending.take() {
            self.active = latest;
        }
        self.remaining = 0;
        self.audible = 0;
        for s in &mut self.active.sections {
            s.z = [[0.; 2]; 2];
        }
    }

    #[inline]
    fn step(&mut self, x: f64, ch: usize) -> f32 {
        let mut y = self.active.step(x, ch);
        if self.remaining != 0 {
            let prev = self.previous.step(x, ch);
            let t = 1. - self.remaining as f64 / self.duration as f64;
            y = prev + (y - prev) * t * t * (3. - 2. * t);
            if ch == 1 {
                self.remaining -= 1;
                if self.remaining == 0 {
                    if let Some(next) = self.pending.take() {
                        self.previous = self.active;
                        self.active = next;
                        self.remaining = self.duration;
                    }
                }
            }
        }
        if x.abs() > 1e-8 || y.abs() > 1e-8 {
            self.audible = 256;
        } else if ch == 1 {
            self.audible = self.audible.saturating_sub(1);
        }
        y as f32
    }
}

#[derive(Clone, Default)]
pub(crate) struct Piano {
    pub class: u8,
    pub pedal_model: crate::pedal::Model,
    pub file_version: u16,
    pub v6: bool,
    pub emphasis: u8,
    pub active: bool,
    pub touch: u8,
    pub comp: u8,
    pub unison: u8,
    pub variation: u8,
    pub soft_release: bool,
    pub sound: Option<Arc<Sound>>,
    pub tables: Option<Arc<Tables>>,
    pickup: Option<Pickup>,
    mode: u8,
    sr: f64,
    pole: f64,
    low: [f64; 2],
    trim: [f32; 9],
    head: Option<Section>,
    timbre: Box<Timbre>,
    pub(crate) clock: crate::piano_clock::Clock,
    pub(super) recent: Vec<Recent>,
}

// The D6 bank contains two simultaneous recordings of the same string.
// In P0184, lane 1 has the brighter attack. The lane order and -6 dB
// summing gain are inferred; the A/B/C/D wiring follows manual p. 24.
#[derive(Clone, Copy)]
pub(crate) struct Pickup {
    from: [f32; 2],
    target: [f32; 2],
    elapsed: usize,
    duration: usize,
}

impl Pickup {
    fn weights(&self, at: usize) -> [f32; 2] {
        let i = self.elapsed + at;
        if i >= self.duration {
            return self.target;
        }
        let t = i as f32 / self.duration as f32;
        std::array::from_fn(|c| self.from[c] + t * (self.target[c] - self.from[c]))
    }
    #[inline]
    pub fn mix(&self, at: usize, neck: f32, bridge: f32) -> f32 {
        let [a, b] = self.weights(at);
        neck * a + bridge * b
    }
}

impl Piano {
    pub fn inherit(&mut self, old: &Self) {
        // Keep a partial ramp and the EQ state during an edit of a held note.
        self.pickup = old.pickup;
        self.low = old.low;
        self.head = old.head;
        *self.timbre = *old.timbre;
        self.clock = old.clock;
        if self.recent.len() == old.recent.len() {
            self.recent.copy_from_slice(&old.recent);
        }
        self.mode = old.mode;
        self.sr = old.sr;
        self.trim = old.trim;
        self.pole = old.pole;
    }
    pub fn pickup(&mut self, channels: usize, frames: usize) -> Option<Pickup> {
        if !self.active || self.class != 4 || channels != 2 {
            return None;
        }
        let target = [[1., 0.], [0., 1.], [0.5, 0.5], [0.5, -0.5]][usize::from(self.variation & 3)];
        let state = self.pickup.get_or_insert(Pickup {
            target,
            from: target,
            elapsed: 0,
            duration: 0,
        });
        if state.target != target {
            state.from = state.weights(0);
            state.target = target;
            state.duration = (self.sr * 0.004).round() as usize;
            state.elapsed = 0;
        }
        let block = *state;
        state.elapsed = (state.elapsed + frames).min(state.duration);
        Some(block)
    }
    pub fn from_header(class: u8, emphasis: u8, v6: bool, file_version: u16) -> Self {
        Self {
            class,
            file_version,
            emphasis,
            v6,
            ..Self::default()
        }
    }
    pub fn set_rate(&mut self, sr: f64, timbre: u8) {
        let sr = if self.sound.is_some() { FS } else { sr };
        let mode = match (self.class, timbre) {
            (_, 0) => 0,
            (4, t) => [0, 1, 4, 5, 8, 9, 12, 15][(t & 7) as usize],
            (2 | 3, t) => match t % if self.v6 { 6 } else { 4 } {
                0 => 0,
                u => 18 + u,
            },
            (5 | 6, t) if t & 3 == 1 => 25,
            (_, t) => [0, 16, 17, 18][(t & 3) as usize],
        };
        if sr == self.sr && self.mode == mode {
            return;
        }
        if sr != self.sr {
            self.timbre.reset();
            self.head = None;
        }
        self.sr = sr;
        self.mode = mode;
        self.trim = [0.; 9];
        let mut color = Color {
            gain: 1.,
            ..Default::default()
        };
        if let Some(t) = self.tables.as_ref().filter(|_| self.sound.is_some()) {
            self.pole = 0.;
            let &head = t
                .emphasis
                .get(self.emphasis as usize)
                .unwrap_or(&t.emphasis[0]);
            // The de-emphasis stage is common to all timbres of a file.
            if head != [1., 0., 0., 0., 0.] {
                self.head.get_or_insert_with(|| Section::from_words(head));
            }
            for &coeff in &t.filters[mode as usize] {
                if coeff == [1., 0., 0., 0., 0.] {
                    continue;
                }
                color.sections[color.count] = Section::from_words(coeff);
                color.count += 1;
            }
            self.timbre.select(color, sr);
            return;
        }
        self.pole = match self.emphasis {
            1 => 0.63515f64,
            2 => 0.73673,
            _ => 0.,
        }
        .powf(43402.34375 / sr);
        if let Some((_, db, trim, stages)) = fits::FITS.iter().find(|x| x.0 == mode) {
            self.trim = *trim;
            color.gain = 10f64.powf(db / 20.);
            color.sections[..3].copy_from_slice(&stages.map(|s| Section::new(s, sr)));
            color.count = 3;
        }
        self.timbre.select(color, sr);
    }
    pub fn reset(&mut self) {
        self.pickup = None;
        self.recent.fill(Recent::default());
        self.clock = Default::default();
        self.low = [0.; 2];
        if let Some(s) = &mut self.head {
            s.z = [[0.; 2]; 2];
        }
        self.timbre.reset();
    }
    pub fn filter(&mut self, sample: f32, ch: usize) -> f32 {
        self.low[ch] += (1. - self.pole) * (sample as f64 - self.low[ch]);
        let mut x = self.low[ch];
        if let Some(s) = &mut self.head {
            x = s.step(x, ch);
        }
        self.timbre.step(x, ch)
    }

    // A short stop starts before the sinc converter's group delay has
    // elapsed. Pass the *difference* through a zero-state copy of the
    // linear filter and add its state back. This corrects only unplayed
    // history. Other voices and the host clock stay where they are.
    pub(super) fn correct_stop(
        &mut self,
        slot: usize,
        deltas: &[f32; RECENT],
        tone: &mut [f32; 2],
        treble: f32,
        gain: f32,
    ) -> bool {
        let Some(recent) = self.recent.get(slot) else {
            return false;
        };
        if self.timbre.remaining != 0 {
            return false;
        }
        let mut head = self.head;
        let mut color = self.timbre.active;
        for stage in head.iter_mut().chain(&mut color.sections[..color.count]) {
            stage.z = [[0.; 2]; 2];
        }
        let b = 1. - (-7500. / FS as f32).exp();
        let mut low = [0.; 2];
        let mut delta = [0.; 2];
        for (i, &weight) in deltas.iter().enumerate() {
            let input = recent.input[(recent.next + i) % RECENT];
            for ch in 0..2 {
                low[ch] += (1. - self.pole) * (f64::from(input[ch] * weight) - low[ch]);
                let mut x = low[ch];
                if let Some(s) = &mut head {
                    x = s.step(x, ch);
                }
                let y = color.step(x, ch) as f32;
                delta[ch] += b * (y - delta[ch]);
                let change = (delta[ch] + (y - delta[ch]) * 2. * treble) * gain;
                self.clock.correct(RECENT - i, ch, change * TRIM);
            }
        }
        for ch in 0..2 {
            tone[ch] += delta[ch];
            self.low[ch] += low[ch];
        }
        let active = &mut self.timbre.active;
        let dest = self
            .head
            .iter_mut()
            .chain(&mut active.sections[..active.count]);
        let source = head.iter().chain(&color.sections[..color.count]);
        for (stage, d) in dest.zip(source) {
            for ch in 0..2 {
                stage.z[ch][0] += d.z[ch][0];
                stage.z[ch][1] += d.z[ch][1];
            }
        }
        true
    }
    fn touch_position(&self, vel: f32) -> u16 {
        // Without the optional OS image, interpolate the measured landmarks.
        const V: [f32; 8] = [1., 10., 33., 64., 90., 100., 120., 127.];
        const T: [[f32; 8]; 3] = [
            [200., 192., 143., 88., 49., 35., 8., 0.],
            [200., 178., 131., 78., 40., 27., 2., 0.],
            [200., 163., 118., 68., 32., 19., 0., 0.],
        ];
        let i = V.partition_point(|v| *v < vel).clamp(1, 7);
        let frac = (vel - V[i - 1]) / (V[i] - V[i - 1]);
        let points = T[self.touch.min(2) as usize];
        (points[i - 1] * (1. - frac) + points[i] * frac).round() as u16
    }
    fn trim_db(&self, key: u8, vel: f32) -> f32 {
        let v = ((vel - 80.) / 47.).clamp(0., 1.);
        let lo = ((vel - 30.) / 50.).clamp(0., 1.);
        let at = |i: usize| {
            (1. - lo) * self.trim[i] + (lo - v) * self.trim[i + 1] + v * self.trim[i + 2]
        };
        let k = ((key as f32 - 24.) / 36.).clamp(0., 2.);
        if k < 1. {
            at(0) * (1. - k) + at(3) * k
        } else {
            at(3) * (2. - k) + at(6) * (k - 1.)
        }
    }
    fn velocity(velocity: u8, sensitivity: f32) -> f32 {
        let vel = (velocity.min(127) as f32 / 127.).powf(0.55 + 0.9 * sensitivity) * 127.;
        vel.clamp(1., 127.)
    }
    pub fn strike(&self, key: u8, velocity: u8, sensitivity: f32) -> (u16, f32) {
        let vel = Self::velocity(velocity, sensitivity);
        let t = self.touch_position(vel);
        let comp = if self.v6 && self.class != 7 {
            self.comp.min(3) as u16
        } else {
            0
        };
        let index = 5 * comp + ((109 - 19 * comp) * t >> 7);
        let trim = self.trim_db(key, vel);
        let gain = 10f32.powf(trim / 20. - index as f32 / 100.);
        (
            if self.mode == 25 {
                t + 40u16.saturating_sub(t >> 1)
            } else {
                t
            },
            gain,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn held_timbre_edits_keep_both_channels_and_the_last_queued_selection() {
        let mut p = Piano::from_header(1, 1, true, 6);
        let pair = |p: &mut Piano, x: f32| [p.filter(x, 0), p.filter(-x, 1)];
        p.set_rate(48000., 1);
        p.set_rate(48000., 2);
        assert_eq!(p.timbre.remaining, 0);
        for _ in 0..256 {
            pair(&mut p, 0.25);
        }
        let mut unchanged = p.clone();
        p.set_rate(48000., 3);
        assert_eq!(p.timbre.remaining, 192);
        assert_eq!(pair(&mut p, 0.18), pair(&mut unchanged, 0.18));
        p.set_rate(48000., 0);
        p.set_rate(48000., 1);
        let mut edited = Piano::from_header(1, 1, true, 6);
        edited.inherit(&p);
        let mut cleared = p.clone();
        cleared.reset();
        let mut latest = Piano::from_header(1, 1, true, 6);
        latest.set_rate(48000., 1);
        for i in 1..=4096 {
            let x = (0.07 * i as f32).sin() * 0.2;
            let [l, r] = pair(&mut p, x);
            assert_eq!([l, r], pair(&mut edited, x));
            assert_eq!(l, -r);
            let wanted = pair(&mut latest, x);
            assert_eq!(pair(&mut cleared, x), wanted);
            if i > 3950 {
                assert!((l - wanted[0]).abs() < 1e-5);
            }
        }
        assert_eq!(p.timbre.remaining, 0);
        assert!(p.timbre.pending.is_none());
    }

    #[test]
    fn clav_pickup_lanes_and_held_edit_smoothing() {
        let mut p = Piano {
            class: 4,
            active: true,
            ..Default::default()
        };
        p.set_rate(48_000., 0);
        assert!(p.pickup(1, 16).is_none());
        for (v, y) in [0.75, 0.25, 0.5, 0.25].into_iter().enumerate() {
            p.reset();
            p.variation = v as u8;
            assert_eq!(p.pickup(2, 512).unwrap().mix(0, 0.75, 0.25), y);
        }
        p.variation = 2;
        let a = p.pickup(2, 96).unwrap();
        assert_eq!(a.mix(0, 1., 1.), 0.);
        assert_eq!(a.mix(48, 1., 1.), 0.25);
        let mut b = Piano {
            class: 4,
            active: true,
            variation: 2,
            ..Default::default()
        };
        b.inherit(&p);
        let c = b.pickup(2, 128).unwrap();
        assert_eq!(c.mix(0, 1., 1.), 0.5);
        assert_eq!(c.mix(96, 1., 1.), 1.);
        b.class = 5;
        assert!(b.pickup(2, 128).is_none());
    }

    #[test]
    #[ignore = "requires the original Clavinet D6 bank"]
    fn clav_d6_library() {
        let file = std::path::PathBuf::from(std::env::var_os("EMBER_LIBRARY").unwrap())
            .join("Piano Library/Clavinet/P0184 - Hohner Clavinet D6 S 6.1.npno");
        let engine = crate::Engine::load(&std::fs::read(file).unwrap()).unwrap();
        assert_eq!((engine.ch, engine.piano.class), (2, 4));
        let mut captures = Vec::<Vec<f32>>::new();
        for v in 0..4 {
            let mut e = engine.clone();
            e.piano.active = true;
            e.piano.variation = v;
            e.piano.set_rate(e.sr, 0);
            e.event(60, 105);
            let mut l = vec![0.; 4096];
            let mut r = vec![0.; 4096];
            e.render(&mut l, &mut r);
            assert_eq!(l, r);
            let rms = (l.iter().map(|x| x * x).sum::<f32>() / 4096.).sqrt();
            println!("Clav model {v} RMS {rms}");
            assert!(rms > 1e-4);
            for y in &captures {
                assert!(l.iter().zip(y).any(|(a, b)| (a - b).abs() > 1e-3));
            }
            captures.push(l);
        }
        let mut e = engine;
        e.piano.active = true;
        e.piano.unison = 1;
        e.piano.set_rate(e.sr, 0);
        e.event(60, 105);
        let mut l = vec![0.; 4096];
        let mut r = vec![0.; 4096];
        e.render(&mut l, &mut r);
        // Both Unison voices keep 112:112 pan on this pickup bank.
        assert_eq!(l, r);
        assert!(l
            .iter()
            .zip(&captures[3])
            .any(|(a, b)| (a - b).abs() > 1e-3));
    }

    #[test]
    fn touch_comp_and_room_for_forte() {
        let mut p = Piano {
            v6: true,
            ..Default::default()
        };
        for (touch, t) in [35, 27, 19].into_iter().enumerate() {
            p.touch = touch as u8;
            assert_eq!(p.strike(60, 100, 0.5).0, t);
        }
        p.touch = 1;
        let soft = p.strike(60, 40, 0.5);
        let hard = p.strike(60, 127, 0.5);
        p.comp = 3;
        let boost = p.strike(60, 40, 0.5);
        assert_eq!(soft.0, boost.0);
        assert!(boost.1 > 2. * soft.1 && p.strike(60, 127, 0.5).1 < hard.1);
    }

    #[test]
    fn colors_are_stable_and_reset() {
        for sr in [32000., 44100., 48000., 96000.] {
            for class in [0, 2, 4, 6] {
                for t in 0..8 {
                    let mut p = Piano {
                        class,
                        v6: true,
                        emphasis: 1,
                        ..Default::default()
                    };
                    p.set_rate(sr, t);
                    let y = p.filter(1., 0);
                    for _ in 0..8192 {
                        assert!(p.filter(0., 0).abs() < 8.);
                        assert_eq!(p.filter(0., 1), 0.);
                    }
                    p.reset();
                    assert_eq!(p.filter(1., 0), y);
                }
            }
        }
    }
}
