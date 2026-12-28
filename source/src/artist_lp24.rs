//! Four-pole filters for the Amp section. See Filter-calibration.md.
use std::f32::consts::PI;

#[derive(Default, Clone, Copy)]
struct Integrator {
    low: f32,
    band: f32,
    previous: f32,
}

#[derive(Default, Clone, Copy)]
pub(super) struct State {
    stages: [Integrator; 2],
    history: [f32; 3],
    current: Option<Tuning>,
}

#[derive(Clone, Copy, PartialEq)]
struct Tuning {
    g: f32,
    k: f32,
    lp_gain: f32,
}

impl Tuning {
    fn glide(&mut self, target: Self, rate: f32) {
        for (now, goal) in [
            (&mut self.g, target.g),
            (&mut self.k, target.k),
            (&mut self.lp_gain, target.lp_gain),
        ] {
            let diff = goal - *now;
            let next = *now + diff * rate;
            *now = if next == *now { goal } else { next };
        }
    }
}

pub(super) struct Filter {
    target: Tuning,
    glide: f32,
    double: bool,
    settled: Coefficients,
}

#[derive(Clone, Copy)]
struct Coefficients {
    high: bool,
    feed: f32,
    damping: f32,
    step: f32,
}

impl Filter {
    pub(super) fn new(sr: f32, freq: f32, mid: f32, high: bool, synth: bool) -> Self {
        // The cutoff word encodes tan(pi * f / F) truncated to 19 fractional
        // bits. On the synth bus the same index spans twice as many Hz.
        let double = synth && sr < 65000.;
        let bus_rate = if synth { 86804.69 } else { 43402.344 };
        let local_rate = if double { sr * 2. } else { sr };
        let unit = PI * 440. / 43402.344 * ((127. * freq - 60.) / 12.).exp2();
        let native = ((unit.tan() * 524288.).floor() / 524288.).min(4.);
        let g = if local_rate == bus_rate {
            native
        } else {
            (native.atan() * bus_rate / local_rate)
                .min(4f32.atan())
                .tan()
        };
        // A quadratic damping law crosses a linear branch just below 30%.
        // The second half stops short of zero damping at the highest setting.
        let r = ((mid + 15.) / 30.).clamp(0., 1.);
        let k = (2. * (1. - r).powi(2))
            .max((1. - r + (r - 0.5).max(0.) / 64.) * std::f32::consts::SQRT_2);
        let target = Tuning {
            g,
            k,
            lp_gain: (1.4 * k).min(1.),
        };
        Self {
            target,
            double,
            glide: 1. - (-201. / sr).exp(),
            settled: Coefficients::new(target, high),
        }
    }

    pub(super) fn tick(&self, state: &mut State, x: f32) -> f32 {
        // Smooth tuning, not arbitrary feedback coefficients, to keep the
        // sweep stable. First use represents a recalled, settled preset.
        let now = state.current.get_or_insert(self.target);
        let c = if *now == self.target {
            self.settled
        } else {
            now.glide(self.target, self.glide);
            Coefficients::new(*now, self.settled.high)
        };
        if self.double {
            // Causal cubic Lagrange sample at n-1/2. Keep the integer output
            // rather than adding a host-rate sample of interpolation delay.
            let [a, b, d] = state.history;
            c.run(state, (5. * x + 15. * a - 5. * b + d) * (1. / 16.));
            state.history = [x, a, b];
        }
        c.run(state, x)
    }
}

impl Coefficients {
    fn new(tuning: Tuning, high: bool) -> Self {
        let Tuning { g, k, lp_gain } = tuning;
        let norm = (1. + g * (g + k)).sqrt().recip();
        Self {
            high,
            feed: if high { norm * norm } else { lp_gain },
            damping: k * norm,
            step: 2. * g * norm,
        }
    }

    fn run(&self, state: &mut State, mut x: f32) -> f32 {
        if self.high {
            for (i, s) in state.stages.iter_mut().enumerate() {
                s.low += self.step * s.band;
                let top = self.feed * x - s.low;
                let delta = top - self.damping * s.band;
                s.band = (s.band + self.step * delta).clamp(-1., 1.);
                x = if i == 0 { delta } else { top };
            }
        } else {
            x *= self.feed;
            for s in &mut state.stages {
                let input = 0.5 * (x + s.previous);
                s.previous = x;
                let advance = self.step * s.band;
                x = s.low + 0.5 * advance;
                s.low += advance;
                s.band =
                    (s.band + self.step * (input - s.low - self.damping * s.band)).clamp(-1., 1.);
            }
        }
        x
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{env, fs, path::PathBuf};

    #[test]
    fn response_at_880_hz() {
        // Complex response derived from independent SHARC impulse captures.
        for (high, real, imag) in [(false, -1.11037, -1.88813), (true, -1.03343, -0.48592)] {
            for sr in [44100., 48000., 86804.69, 96000.] {
                let p = Filter::new(sr, 64. / 127., 0., high, true);
                let mut state = State::default();
                let mut h = [0.; 2];
                for n in 0..2048 {
                    let y = p.tick(&mut state, if n == 0 { 1. / 1024. } else { 0. }) * 1024.;
                    let (sin, cos) = (-2. * PI * 880. * n as f32 / sr).sin_cos();
                    h[0] += y * cos;
                    h[1] += y * sin;
                }
                let tolerance = if sr == 86804.69 { 0.001 } else { 0.05 };
                assert!(
                    (h[0] - real).hypot(h[1] - imag) < tolerance,
                    "{sr} {high} {h:?}"
                );
            }
        }
    }

    #[test]
    fn abrupt_sweeps_stay_finite() {
        for sr in [44100., 48000., 96000.] {
            for synth in [false, true] {
                for high in [false, true] {
                    let mut state = State::default();
                    for i in 0..64 {
                        let p = Filter::new(sr, (i % 2) as f32, 15., high, synth);
                        for j in 0..128 {
                            let output = p.tick(&mut state, 0.2 * (j as f32).sin());
                            assert!(output.is_finite() && output.abs() < 10.);
                        }
                    }
                }
            }
        }
    }

    #[test]
    #[ignore]
    fn amp_impulses() {
        let path = PathBuf::from(env::var("EMBER_FILTER_LAB").unwrap());
        for line in fs::read_to_string(path.join("cases.txt")).unwrap().lines() {
            let v: Vec<f32> = line
                .split_whitespace()
                .map(|n| n.parse().unwrap())
                .collect();
            let p = Filter::new(v[2], v[4] / 127., v[5] / 4., v[3] != 0., true);
            let mut s = State::default();
            let mut r = State::default();
            let mut result = Vec::new();
            for frame in 0..v[6] as usize {
                let x = if frame == 0 { v[7] } else { 0. };
                let y = p.tick(&mut s, x);
                let z = p.tick(&mut r, -0.5 * x);
                assert!((y + 2. * z).abs() < 1e-10);
                result.extend(y.to_le_bytes());
            }
            fs::write(path.join(format!("out-{}-{}.f32", v[0], v[1])), result).unwrap();
        }
    }
}
