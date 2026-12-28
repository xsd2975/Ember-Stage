//! Piano mechanics. The recorded pedal-down bank and the sympathetic
//! response of already raised strings are separate parts of String Res.
use super::Voice;
use std::f32::consts::TAU;

#[derive(Default, Clone, Copy)]
struct Mode {
    key: u8,
    phase: [f32; 2],
    rotation: [f32; 2],
    decay: f32,
    pan: f32,
}

#[derive(Clone, Default)]
pub(crate) struct Mechanics {
    pub(crate) strings: crate::piano::ResonanceBank,
    modes: [Mode; 32],
    pub depth: u8,
    pub soft: bool,
    movement: f32,
    noise: f32,
    impact: f32,
    phase: f32,
    body: f32,
    felt: f32,
    seed: u32,
}

impl Mechanics {
    pub fn pedal(&mut self, value: u8, audible: bool) {
        let delta = value.abs_diff(self.depth) as f32 / 127.;
        // Accumulate travel over the last few milliseconds. A controller
        // sending many small increments can still produce a firm stroke.
        self.movement = (self.movement + delta).min(1.);
        if (self.depth >= 64) != (value >= 64) && audible {
            let force = 0.12 + 0.88 * self.movement;
            self.noise = (self.noise + force).min(1.5);
            self.impact =
                (self.impact + if value >= 64 { force } else { -0.75 * force }).clamp(-1.5, 1.5);
        }
        self.depth = value;
    }

    pub fn strike(&mut self, key: u8, amp: f32, voices: &[Voice], sr: f32) {
        // A struck partial excites a coincident partial on another open
        // string. Deduplicate unison voices and overlapping MIDI channels.
        let mut seen = 0u128;
        for v in voices {
            if v.key == key
                || v.up
                || !(v.held || v.pedal)
                || v.strength() <= 0.
                || seen & (1u128 << v.key) != 0
            {
                continue;
            }
            seen |= 1u128 << v.key;
            let ratio = ((key as f32 - v.key as f32) / 12.).exp2();
            let fundamental = 440. * ((v.key as f32 - 69.) / 12.).exp2();
            for h in 1..=6 {
                let partial = h as f32 * ratio;
                let n = partial.round();
                let hz = fundamental * n;
                if !(1.0..=8.0).contains(&n) || hz > sr * 0.42 {
                    continue;
                }
                let detuning = (partial / n - 1.).abs();
                if detuning > 0.012 {
                    continue;
                }
                let weight = (1. - detuning / 0.012) / (n * h as f32).sqrt();
                let slot = self
                    .modes
                    .iter_mut()
                    .min_by(|a, b| {
                        let power = |m: &Mode| m.phase[0] * m.phase[0] + m.phase[1] * m.phase[1];
                        power(a).total_cmp(&power(b))
                    })
                    .unwrap();
                let angle = TAU * hz / sr;
                let energy = 0.026 * amp * weight;
                if slot.phase[0].abs() + slot.phase[1].abs() < energy {
                    *slot = Mode {
                        key: v.key,
                        phase: [slot.phase[0], energy],
                        rotation: [angle.cos(), angle.sin()],
                        decay: (-(2.8 + hz * 0.001) / sr).exp(),
                        pan: ((v.key as f32 - 60.) / 140.).clamp(-0.3, 0.3),
                    };
                }
                break;
            }
        }
    }

    pub fn mix(&mut self, l: &mut [f32], r: &mut [f32], sr: f32, open: u128, levels: [f32; 2]) {
        let damp = (-95. / sr).exp();
        for m in &mut self.modes {
            if m.phase == [0.; 2] {
                continue;
            }
            let decay = if open & (1u128 << m.key) != 0 {
                m.decay
            } else {
                damp
            };
            let [c, s] = m.rotation;
            let [mut x, mut y] = m.phase;
            for (a, b) in l.iter_mut().zip(r.iter_mut()) {
                if x.abs() + y.abs() < 1e-7 {
                    x = 0.;
                    y = 0.;
                    break;
                }
                *a += x * (1. - m.pan) * levels[0];
                *b += x * (1. + m.pan) * levels[0];
                (x, y) = ((c * x + s * y) * decay, (c * y - s * x) * decay);
            }
            m.phase = [x, y];
        }
        self.movement *= (-65. * l.len() as f32 / sr).exp();
        if self.noise == 0. {
            return;
        }
        let slow = (-27. / sr).exp();
        let quick = (-185. / sr).exp();
        let body = 1. - (-TAU * 155. / sr).exp();
        let felt = 1. - (-TAU * 2100. / sr).exp();
        for (a, b) in l.iter_mut().zip(r) {
            self.seed = self.seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let white = (self.seed as i32 as f32) / 2147483648.;
            self.phase = (self.phase + TAU * 88. / sr) % TAU;
            self.body += body * (white * self.noise + self.impact * self.phase.sin() - self.body);
            self.felt += felt * (white * self.noise - self.felt);
            let x = (self.body * 0.056 + self.felt * 0.012) * levels[1];
            *a += x;
            *b += x;
            self.impact *= quick;
            self.noise *= slow;
            if self.noise < 1e-6 {
                self.noise = 0.;
                self.impact = 0.;
                self.body = 0.;
                self.felt = 0.;
                break;
            }
        }
    }
}
