//! Fixed-rate AMP, Filter and Oscillator control envelopes. The rates
//! and the short-attack plateau are measured in Synth-motion-calibration.md.
pub(crate) const CLOCK: f64 = 21701.171875;

// Positive values only. The control DSP truncates intermediate single
// precision results. Round-to-nearest changes long ramps by many milliseconds.
#[inline]
fn trunc32(value: f64) -> f32 {
    let y = value as f32;
    f32::from_bits(y.to_bits() - ((y as f64 > value) as u32))
}

fn coeff(knob: u8, attack: bool) -> f32 {
    // Each knob interpolates eighth roots between its minimum and 45 s.
    // 21701 Hz is used in the fit, while the DSP runs at CLOCK above.
    let start: f64 = if attack { 0.0005 } else { 0.003 };
    let range = (45. / start).sqrt().sqrt().sqrt() - 1.;
    let cycles = 21701. * start * (1. + knob.min(127) as f64 * (range / 127.)).powi(8);
    let k = if attack {
        1. / cycles
    } else {
        (-2. * std::f64::consts::LN_10 / cycles).exp()
    };
    trunc32((k * 1e8).round() / 1e8)
}

#[cfg(test)]
pub(super) fn adr_seconds(knob: u8, attack: bool) -> f32 {
    let k = coeff(knob, attack) as f64;
    (1. / (CLOCK * if attack { k } else { -k.ln() })) as f32
}

#[cfg(test)]
pub(super) fn adr_multiplier(knob: u8, sr: f32, hold: bool) -> f32 {
    if hold && knob == 127 {
        1.
    } else {
        (-1. / (sr * adr_seconds(knob, false))).exp()
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Adr {
    step: f64,
    attack: f32,
    decay: f32,
    release: f32,
    limit: f32,
    floor: f32,
}
impl Adr {
    pub(crate) fn amp(a: u8, d: u8, r: u8, sr: f32) -> Self {
        // The AMP integrator can exceed unity for fast A+D, but the
        // coefficient actually multiplied into the signal is capped at 1.
        let push = 15u8.saturating_sub(a).saturating_sub(d);
        Self {
            limit: 1. + 0.2 * push as f32,
            ..Self::filter(a, d, r, sr)
        }
    }
    pub(crate) fn filter(a: u8, d: u8, r: u8, sr: f32) -> Self {
        Self {
            step: CLOCK / sr.max(1.) as f64,
            attack: coeff(a, true),
            decay: coeff(d, false),
            release: coeff(r, false),
            limit: 1.,
            floor: if d == 127 { 0.9999945 } else { 0.000005454 },
        }
    }
    pub(super) fn osc(a: u8, d: u8, r: u8, sr: f32) -> Self {
        let mut p = Self::filter(a, d, r, sr);
        if a == 0 {
            p.attack = 1.;
        }
        p
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Envelope {
    frac: f64,
    value: f32,
    peaked: bool,
    released: bool,
}
impl Envelope {
    pub(crate) fn retrigger(&mut self) {
        self.peaked = false;
        self.released = false;
    }
    pub(crate) fn level(&self) -> f32 {
        self.value.min(1.)
    }
    pub(crate) fn finished(&self) -> bool {
        self.released && self.value < 1e-6
    }
    #[inline]
    pub(crate) fn tick(&mut self, p: &Adr, gate: bool) -> f32 {
        self.frac += p.step;
        while self.frac >= 1. {
            self.frac -= 1.;
            self.released = !gate;
            if !gate {
                self.value = trunc32(self.value as f64 * p.release as f64);
            } else if self.peaked {
                self.value = trunc32(self.value as f64 * p.decay as f64).max(p.floor);
            } else {
                self.value = trunc32(self.value as f64 + p.attack as f64).min(p.limit);
                self.peaked = self.value >= p.limit;
            }
        }
        // A zero OSC attack begins immediately, unlike Filter or AMP.
        if gate && p.attack == 1. && !self.peaked {
            return 1.;
        }
        self.level()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn short_amp_has_a_clipped_plateau_and_zero_osc_is_immediate() {
        let mut env = [Envelope::default(); 3];
        let sr = CLOCK as f32;
        let p = [
            Adr::amp(0, 0, 0, sr),
            Adr::filter(0, 0, 0, sr),
            Adr::osc(0, 0, 0, sr),
        ];
        let mut plateau = 0;
        for j in 0..128 {
            let [amp, filter, osc]: [f32; 3] = std::array::from_fn(|i| env[i].tick(&p[i], true));
            if j == 0 {
                assert!((amp - 0.09216165).abs() < 1e-7);
                assert_eq!(filter, amp);
                assert_eq!(osc, 1.);
            }
            if j == 43 {
                assert_eq!(amp, 1.);
                assert!((filter - 0.096877).abs() < 1e-6);
                assert!((osc - 0.047755).abs() < 1e-6);
            }
            plateau += usize::from(amp == 1.);
        }
        assert_eq!(plateau, 53);
    }
    #[test]
    fn matched_clock_transitions_across_host_rates() {
        for sr in [22050., 44100., 48000., 88200., 96000., 192000.] {
            let p = Adr::amp(20, 57, 20, sr);
            let mut env = Envelope::default();
            let frames = (2850. * sr as f64 / CLOCK).ceil() as usize;
            for _ in 0..frames {
                env.tick(&p, true);
            }
            assert!((env.level() - 0.5503831).abs() < 1e-6, "{sr}: {:?}", env);
            for _ in 0..(sr * 0.001) as usize {
                env.tick(&p, false);
            }
            let level = env.level();
            assert!(level < 0.5 && level > 0.45);
            env.retrigger();
            assert_eq!(env.level(), level);
            assert!(!env.finished());
            for _ in 0..(sr * 0.05) as usize {
                env.tick(&p, true);
            }
            assert!(env.level() > level);
            for _ in 0..sr as usize {
                env.tick(&p, false);
            }
            assert!(env.finished());
        }
    }
    #[test]
    fn slowest_attack_accumulates_at_controller_precision() {
        let p = Adr::filter(127, 127, 127, CLOCK as f32);
        let mut env = Envelope::default();
        for _ in 0..2850 {
            env.tick(&p, true);
        }
        assert!((env.level() - 0.002906708).abs() < 1e-9);
        for _ in 0..1100000 {
            env.tick(&p, true);
        }
        assert_eq!(env.level(), 0.9999945);
        for _ in 0..100000 {
            env.tick(&p, false);
        }
        assert!((0.60..0.63).contains(&env.level()));
    }
    #[test]
    #[ignore]
    fn synth_motion_adr_taps() {
        use std::{env, fs, path::PathBuf};
        let root = PathBuf::from(env::var("EMBER_SYNTH_MOTION_LAB").unwrap());
        let mut coeffs = Vec::new();
        for k in 0..=127 {
            for mode in [true, false] {
                coeffs.extend_from_slice(&coeff(k, mode).to_le_bytes());
            }
        }
        fs::write(root.join("adr.coeff"), coeffs).unwrap();
        for line in fs::read_to_string(root.join("adr.txt")).unwrap().lines() {
            let args: Vec<_> = line.split_whitespace().collect();
            let [path, a, d, r, sr, n, gate] = args[..] else {
                panic!("{line}")
            };
            let sr: f32 = sr.parse().unwrap();
            let (a, d, r) = (a.parse().unwrap(), d.parse().unwrap(), r.parse().unwrap());
            let p = [
                Adr::amp(a, d, r, sr),
                Adr::filter(a, d, r, sr),
                Adr::osc(a, d, r, sr),
            ];
            let mut env = [Envelope::default(); 3];
            let gate: usize = gate.parse().unwrap();
            let mut out = Vec::new();
            for j in 0..n.parse::<usize>().unwrap() {
                for i in 0..3 {
                    let value = env[i].tick(&p[i], j < gate);
                    out.extend_from_slice(&value.to_le_bytes());
                }
            }
            fs::write(root.join(path), out).unwrap();
        }
    }
}
