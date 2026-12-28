//! FM algorithms A–E. Operator offsets, control law and band limits were
//! checked on single dry notes. See Synth-oscillator-calibration.md.
use super::{
    analog::GAIN,
    source::{Converter, SOURCE},
    wave::Tuning,
};
use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy)]
pub(super) struct Fm {
    pub ratio: f32,
    algorithm: u8,
    // Initial operator phases, in turns. A and E use two pairs; in
    // B/C/D the second modulator is silent and the last two form a cascade.
    phases: [f32; 4],
}

#[derive(Clone, Copy, Default)]
pub(super) struct Player {
    converter: Converter,
    phase: [f64; 8],
    hz: f32,
    bands: [f32; 3],
}

impl Player {
    pub(super) fn prepare() -> Box<[Self; super::CHANNELS]> {
        Converter::prepare();
        Box::new([Self::default(); super::CHANNELS])
    }
}

impl Fm {
    pub fn new(kind: u8, algorithm: u8, partial: u8) -> Self {
        let ratio = if kind == 2 {
            ((partial.min(60) as f32 - 12.) / 12.).exp2()
        } else {
            (partial.min(24) as f32).max(0.5)
        };
        // The reset pattern selected by the FM-I bank differs from the
        // FM-H one even when both select the same numerical ratio.
        let reset = if kind == 2 {
            match partial {
                0 => 1,
                12 => 2,
                24 => 4,
                _ => 7,
            }
        } else {
            partial
        };
        let phases = match (algorithm, reset) {
            (0, 0) => [0., 0., -1. / 16., 0.],
            (0, 1) => [0., 0., 1. / 8., 0.],
            (0, 2) => [0., 0., -0.25, 0.],
            (1 | 3, 0) => [0., 0., -7. / 16., -5. / 16.],
            (1 | 3, 1) | (2, 4) => [0., 0., 1. / 8., 0.],
            (1 | 3, _) => [0., 0., 0., 3. / 8.],
            (2, 2 | 5) => [0., 0., -0.25, 0.],
            (2, 3) => [0., 0., -3. / 8., 0.25],
            (2, 6) => [0., 0., 0.5, 0.],
            (4, 0) => [0., 7. / 16., 1. / 16., 5. / 16.],
            (4, 1) => [0., 0.25, -1. / 8., -3. / 8.],
            (4, 2) => [0., 3. / 8., 0.5, -0.25],
            (4, _) => [0., 0., 0., 0.25],
            _ => [0.185; 4],
        };
        Self {
            ratio,
            algorithm,
            phases,
        }
    }

    // Two semitones per control interval. Work in half-turns so the
    // modulation index in radians is obtained with a single factor of pi.
    fn band(self, octave: f32) -> [f32; 3] {
        let r = self.ratio;
        let key_gain = (1. - 0.2 * octave).max(0.);
        let reciprocal = (7. - octave).exp2();
        let serial = matches!(self.algorithm, 1..=3);
        let middle = if self.algorithm == 2 { 3. } else { 1. };
        let scale = match self.algorithm {
            0 => key_gain / r,
            3 => key_gain / (0.9 + 0.1 * r),
            _ => key_gain,
        };
        let guard = 1.3 / PI;
        let span = if serial { 0.75 } else { 1.5 };
        let first = ((span * reciprocal - middle) / (TAU * r) - guard).max(0.);
        let width = if serial {
            // Reserve the bandwidth of the intermediate oscillator and
            // all the sidebands that survive the first depth limit.
            let drive = if self.algorithm == 3 { 0.06 } else { 0.39 };
            middle / TAU + r * (guard + (drive * scale).min(first))
        } else {
            1.
        };
        let second = ((1.5 * reciprocal - 1.) / (TAU * width) - guard).max(0.);
        [scale, first, second]
    }

    fn bands(self, hz: f32) -> [f32; 3] {
        let pos = (6. * (hz / 440.).log2() + 2.5).clamp(-46., 42.);
        let lo = pos.floor();
        let a = self.band(lo / 6.);
        let b = self.band((lo + 1.) / 6.);
        std::array::from_fn(|i| a[i] + (pos - lo) * (b[i] - a[i]))
    }

    #[inline]
    fn depth(self, amount: f32, [gain, first, second]: [f32; 3]) -> [f32; 2] {
        let power = amount * amount;
        let [a, b] = match self.algorithm {
            0 => [13. * power, 0.],
            1 | 2 => [0.39, 2.3 * power],
            3 => [0.06, 13. * power],
            _ => [1.7856 * power, 0.4464 + 1.7856 * power],
        };
        [PI * first.min(gain * a), PI * second.min(gain * b)]
    }

    #[inline]
    fn sample(self, base: f32, modulator: f32, phase: [f32; 4], [a, b]: [f32; 2]) -> f32 {
        let m = a * (TAU * (modulator + phase[0])).cos();
        let middle = if self.algorithm == 2 { 3. * base } else { base };
        let carrier = -(TAU * (middle + phase[2]) - m).cos();
        match self.algorithm {
            0 => carrier,
            1..=3 => -(TAU * (base + phase[3]) + b * carrier).cos(),
            _ => {
                let fixed = b * (TAU * (base + phase[1])).cos();
                0.488 * carrier - (TAU * (base + phase[3]) - fixed).cos()
            }
        }
    }

    pub fn render(
        self,
        player: &mut Player,
        tuning: &Tuning,
        hz: f32,
        sr: f32,
        ctrl: f32,
    ) -> [f32; 2] {
        if player.hz != hz {
            player.hz = hz;
            player.bands = self.bands(hz);
        }
        let depth = self.depth(ctrl, player.bands);
        let stereo = tuning.ratios().len() > 1;
        let start = if stereo { [0.; 4] } else { self.phases };
        let d = (hz as f64 / SOURCE).clamp(1e-6, 0.45);
        player.converter.render(sr, stereo, || {
            let mut voices = [0.; 4];
            for (i, &ratio) in tuning.ratios().iter().enumerate() {
                let step = d * ratio as f64;
                let pair = &mut player.phase[2 * i..];
                pair[0] = (pair[0] + step).fract();
                pair[1] = (pair[1] + step * self.ratio as f64).fract();
                voices[i] = self.sample(pair[0] as f32, pair[1] as f32, start, depth);
            }
            tuning.mix(voices).map(|v| v * GAIN)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unison_detunes_both_operators_and_preserves_stereo() {
        for kind in [1, 2] {
            for alg in 0..5 {
                let fm = Fm::new(kind, alg, 9);
                for level in 0..=3 {
                    let mut player = Player::default();
                    let tuning = super::super::wave::Tuning::new(level);
                    let mut side = 0.;
                    for _ in 0..1024 {
                        let [mid, diff] = fm.render(
                            &mut player,
                            &tuning,
                            SOURCE as f32 / 1024.,
                            SOURCE as f32,
                            0.35,
                        );
                        assert!(mid.is_finite() && diff.is_finite());
                        side += diff * diff;
                    }
                    assert_eq!(side == 0., level == 0);
                    for (i, &r) in tuning.ratios().iter().enumerate() {
                        let error = |v: f64| (v - v.round()).abs();
                        let frames = 1056. / 1024.;
                        assert!(error(player.phase[2 * i] - frames * r as f64) < 5e-5);
                        assert!(
                            error(player.phase[2 * i + 1] - frames * r as f64 * fm.ratio as f64)
                                < 5e-5
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn partial_and_semitone_selection() {
        for (item, hz) in [(0, 0.5), (1, 1.), (6, 6.), (13, 13.), (24, 24.)] {
            assert_eq!(Fm::new(1, 0, item).ratio, hz);
        }
        for (item, hz) in [(0, 0.5), (12, 1.), (24, 2.), (60, 16.)] {
            assert_eq!(Fm::new(2, 0, item).ratio, hz);
        }
    }

    #[test]
    fn routing_and_limits() {
        for alg in 0..5 {
            let f = Fm::new(1, alg, 8);
            for hz in [8.2, 200., 1356., 12000.] {
                for control in [0., 0.2, 1.] {
                    let v = f.sample(0.17, 0.36, f.phases, f.depth(control, f.bands(hz)));
                    assert!(v.is_finite() && v.abs() <= 1.4881);
                }
            }
            let voice = |op: Fm, amount| {
                op.sample(0.17, 0.36, op.phases, op.depth(amount, op.bands(261.63)))
            };
            let dry = voice(f, 0.);
            let offset = if alg == 0 { f.phases[2] } else { f.phases[3] };
            assert_eq!((dry + ((0.17 + offset) * TAU).cos()).abs() < 1e-5, alg != 4);
            let a = voice(f, 0.24);
            for other in 0..alg {
                let b = voice(Fm::new(1, other, 8), 0.24);
                assert!((a - b).abs() > 0.001);
            }
        }
    }

    #[test]
    fn ratio_reset_and_key_slope() {
        let fm = Fm::new(1, 0, 1);
        let fm_i = Fm::new(2, 0, 12);
        assert_eq!(fm.ratio, fm_i.ratio);
        assert_ne!(fm.phases, fm_i.phases);
        let c4 = 440. * 2f32.powf(-9. / 12.);
        let index = |hz| fm.depth(0.25, fm.bands(hz))[0];
        assert!((index(c4) / index(c4 * 2.) - 16. / 13.).abs() < 1e-5);
        let high = Fm::new(1, 1, 16);
        assert!((high.depth(0.5, high.bands(c4 * 2.))[0] - 0.55864).abs() < 0.0001);
        assert_eq!(high.depth(0.5, high.bands(c4 * 4.))[0], 0.);
    }
}
