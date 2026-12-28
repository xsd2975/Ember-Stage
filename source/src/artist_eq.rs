//! Three-band layer EQ. See Eq-calibration.md for measured controls and clock.
use std::f32::consts::PI;

#[derive(Clone, Copy, PartialEq)]
struct Controls {
    bass: f32,
    bass_step: f32,
    bass_feed: f32,
    treble: f32,
    treble_step: f32,
    mid: f32,
    step: f32,
    damping: f32,
}

pub(super) struct Params {
    target: Controls,
    synth: bool,
    twice: bool,
    response: f32,
}

#[derive(Clone, Copy, Default)]
struct Channel {
    bass: f32,
    treble: f32,
    previous: f32,
    integrator: f32,
    band: f32,
    fractional: f32,
}

#[derive(Default)]
pub(super) struct State {
    current: Option<Controls>,
    channels: [Channel; 2],
}

fn gain(db: f32) -> f32 {
    10f32.powf((db - db.max(0.) / 64.) / 20.)
}

fn frequency(freq: f32) -> f32 {
    let index = 127. * freq.clamp(0., 1.);
    if index < 64. {
        200. * 5f32.powf(index / 64.)
    } else {
        1000. * ((index - 64.) / 21.).exp2()
    }
}

impl Params {
    pub(super) fn new(sr: f32, bass: f32, mid: f32, treble: f32, freq: f32, synth: bool) -> Self {
        let twice = synth && sr < 65000.;
        let rate = if twice { sr * 2. } else { sr };
        let [lo, center, hi] = [bass, mid, treble].map(gain);
        let clock = if synth { 86804.69 } else { 43402.344 };
        let ratio = clock / rate;
        // Match the native shelf's two endpoint gains at another clock. The
        // bass one-pole has feedthrough even at Nyquist, useful on large cuts.
        let b = -(-2. * PI * 100. / clock).exp_m1();
        let pole = b / ((2. - b) * lo.min(1.));
        let scaled = (pole * ratio).min(0.9);
        let wet = (lo - 1.) * (1. - pole) / (1. - scaled);
        let high = (PI * 4000. / clock).tan() * hi.min(1.);
        let h = (high.atan() * ratio).min(1.4).tan();

        // Solve for the actual mid peak and damping of the discrete
        // recurrence. The peak frequency moves on cuts. Re-map that peak,
        // not the panel frequency, to keep filter shape at host rates.
        let u = (PI * frequency(freq) / clock).tan();
        // The measured damping base is 0.7071, truncated in decimal.
        let q = 0.7071 / center.min(1.);
        let norm = (1. + u * q).sqrt().recip();
        let native = u * norm;
        let g = (native.atan() * ratio).min(1.4).tan();
        let bandwidth = (ratio * native * (1. + g * g) / (g * (1. + native * native))).sqrt();
        let k = q * norm * bandwidth;
        let scale = (1. + g * (g + k)).sqrt().recip();
        let damping = k * scale;
        Self {
            target: Controls {
                bass: wet,
                bass_feed: (lo - 1.) - wet,
                bass_step: 2. * scaled / (1. + scaled),
                treble: hi - 1.,
                treble_step: 1. / (1. + h),
                mid: (center - 1.) * damping,
                step: 2. * g * scale,
                damping,
            },
            synth,
            twice,
            response: -(-201. / sr).exp_m1(),
        }
    }
}

impl Controls {
    fn approach(&mut self, goal: Self, alpha: f32) {
        let slew = |x: f32, y: f32| {
            let n = x + (y - x) * alpha;
            if n == x || (y - n).abs() < 1e-8 {
                y
            } else {
                n
            }
        };
        self.bass = slew(self.bass, goal.bass);
        self.bass_feed = slew(self.bass_feed, goal.bass_feed);
        self.bass_step = slew(self.bass_step, goal.bass_step);
        self.treble = slew(self.treble, goal.treble);
        self.treble_step = slew(self.treble_step, goal.treble_step);
        self.mid = slew(self.mid, goal.mid);
        self.step = slew(self.step, goal.step);
        self.damping = slew(self.damping, goal.damping);
    }
}

impl Channel {
    fn low(&mut self, p: &Controls, x: f32) -> f32 {
        self.bass += p.bass_step * (x - self.bass);
        x + (p.bass * self.bass + p.bass_feed * x)
    }
    fn high(&mut self, p: &Controls, x: f32) -> f32 {
        let diff = p.treble_step * x - self.treble;
        self.treble = p.treble_step * x + (1. - 2. * p.treble_step) * diff;
        x + p.treble * diff
    }
    fn peak(&mut self, p: &Controls, x: f32, history: f32) -> f32 {
        self.integrator += p.step * self.band;
        let error = 0.5 * (self.previous + x) - self.integrator;
        self.previous = history;
        self.band = (self.band + p.step * (error - p.damping * self.band)).clamp(-1., 1.);
        x + p.mid * self.band
    }
    fn process(&mut self, p: &Controls, x: f32, synth: bool) -> f32 {
        if synth {
            let input = self.high(p, x);
            let peak = self.peak(p, input, input);
            self.low(p, peak)
        } else {
            let input = self.low(p, x);
            // The slower path averages the previous pre-shelf sample with
            // the current shelf output. This matters when bass and mid interact.
            let peak = self.peak(p, input, x);
            self.high(p, peak)
        }
    }
}
impl State {
    pub(super) fn advance(&mut self, p: &Params) {
        let coeff = self.current.get_or_insert(p.target);
        if *coeff != p.target {
            coeff.approach(p.target, p.response);
        }
    }
    pub(super) fn tick(&mut self, p: &Params, x: &mut [f32; 2]) {
        self.advance(p);
        let coeff = self.current.as_ref().unwrap();
        for (c, v) in self.channels.iter_mut().zip(x) {
            if p.twice {
                // Near-half-sample all-pass interpolation, no extra delay
                // on the dry signal and unity magnitude on the half step.
                let half = c.fractional + 0.34 * *v;
                c.fractional = *v - 0.34 * half;
                c.process(coeff, half, p.synth);
            }
            *v = c.process(coeff, *v, p.synth);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{env, fs, path::PathBuf};

    #[test]
    fn native_response_follows_the_selected_bus() {
        // Complex response read from the isolated SHARC impulses.
        for (synth, expected) in [
            (
                false,
                [(0.12459, 0.09948), (5.29288, -0.88104), (3.07718, 0.04152)],
            ),
            (
                true,
                [(0.09293, -0.01220), (5.46360, 0.21235), (1.78273, 1.07948)],
            ),
        ] {
            let sr = if synth { 86804.69 } else { 43402.344 };
            for ((bass, mid, treble, idx, hz), (re, im)) in [
                (-15., -15., -15., 64., 1000.),
                (0., 15., 0., 127., 7200.),
                (-15., 15., 0., 0., 220.),
            ]
            .into_iter()
            .zip(expected)
            {
                let p = Params::new(sr, bass, mid, treble, idx / 127., synth);
                let mut eq = State::default();
                let (mut a, mut b) = (0., 0.);
                for n in 0..4096 {
                    let mut x = [if n == 0 { 1. / 1024. } else { 0. }, 0.];
                    eq.tick(&p, &mut x);
                    assert_eq!(x[1], 0.);
                    let t = std::f64::consts::TAU * n as f64 * hz / sr as f64;
                    a += 1024. * x[0] as f64 * t.cos();
                    b -= 1024. * x[0] as f64 * t.sin();
                }
                assert!((a - re).hypot(b - im) < 0.001, "{synth} {hz} {a} {b}");
            }
        }
    }

    #[test]
    fn flat_response_and_live_sweeps_are_stable() {
        for sr in [32000., 44100., 48000., 96000., 192000.] {
            for synth in [false, true] {
                let mut eq = State::default();
                for n in 0..128 {
                    let p = Params::new(sr, 0., 0., 0., n as f32 / 127., synth);
                    let mut x = [0.35, -0.65];
                    eq.tick(&p, &mut x);
                    assert_eq!(x, [0.35, -0.65]);
                }
                for n in 0..512 {
                    let gain = if n % 2 == 0 { 15. } else { -15. };
                    let p =
                        Params::new(sr, -gain, gain, -gain, (n * 61 % 128) as f32 / 127., synth);
                    for _ in 0..64 {
                        let mut x = [0.125, -0.125];
                        eq.tick(&p, &mut x);
                        assert!(x[0].is_finite() && x[0].abs() < 10.);
                        assert!(x[1].is_finite() && x[1].abs() < 10.);
                    }
                }
            }
        }
    }

    #[test]
    #[ignore]
    fn eq_impulses() {
        let path = PathBuf::from(env::var("EMBER_EQ_LAB").unwrap());
        for line in fs::read_to_string(path.join("jobs.txt")).unwrap().lines() {
            let (name, args) = line.split_once(' ').unwrap();
            let a = args
                .split_whitespace()
                .map(|f| f.parse::<f32>().unwrap())
                .collect::<Vec<_>>();
            let p = Params::new(
                a[0],
                a[1] / 4.,
                a[2] / 4.,
                a[3] / 4.,
                a[4] / 127.,
                a[5] != 0.,
            );
            let mut eq = State::default();
            let mut bytes = Vec::new();
            for n in 0..a[6] as usize {
                let mut x = if n == 0 { [a[7], -a[7] * 0.5] } else { [0.; 2] };
                eq.tick(&p, &mut x);
                assert!(x[0].is_finite());
                assert!((x[1] + x[0] * 0.5).abs() < 1e-12);
                bytes.extend(x[0].to_le_bytes());
            }
            fs::write(path.join(name), bytes).unwrap();
        }
    }
}
