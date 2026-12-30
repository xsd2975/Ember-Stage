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
    action: crate::pedal::Action,
}

impl Mechanics {
    pub fn pedal(&mut self, value: u8, audible: bool, class: u8) {
        self.action.travel(self.depth, value, audible, class);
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
        self.action.mix(l, r, sr, levels[1]);
    }
}
