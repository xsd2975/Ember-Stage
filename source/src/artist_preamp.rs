//! Twin, JC and Small preamps. See Preamp-calibration.md for signal units.
//! Coefficients are common to both channels, while filter histories
//! belong to the channel. The amp cabinet runs separately on the output.
use super::{drive, Section};
use std::f32::consts::PI;

#[derive(Default)]
struct Channel {
    input: super::State,
    output: super::State,
    bias: [f32; 2],
    history: [f32; 3],
}

#[derive(Default)]
pub(super) struct State {
    channels: [Channel; 2],
    drive: Option<f32>,
    kind: u8,
}

// Describe each voicing by its pole frequency, damping and a real linear
// combination of the low-, band- and high-pass branches of one TPT section.
struct Tone {
    split: Section,
    levels: [f32; 3],
}
impl Tone {
    fn new(rate: f32, hz: f32, damping: f32, levels: [f32; 3]) -> Self {
        Self {
            split: Section::new(rate, hz, damping),
            levels,
        }
    }
    fn tick(&self, state: &mut super::State, x: f32) -> f32 {
        let [l, b, h] = self.split.split(state, x);
        let [lo, mid, hi] = self.levels;
        lo * l + mid * b + hi * h
    }
}

pub(super) struct Params {
    kind: u8,
    input: Option<Tone>,
    output: Option<Tone>,
    blocker: f32,
    drive: f32,
    gain: drive::Gains,
    slew: f32,
    double: bool,
}

fn gain(kind: u8, drive: f32) -> drive::Gains {
    // All speaker models share the clean drive's input law and asymmetric
    // curve. JC II uses the opposite slope for wet gain compensation.
    let mut g = drive::gains(drive);
    let slope = if kind == 4 { -3. } else { 16. };
    g.post *= (10. + slope * drive) / (8. + 16. * drive);
    g
}

impl Params {
    pub fn new(sr: f32, kind: u8, drive: f32, synth: bool) -> Self {
        let double = synth && sr < 65000.;
        let rate = if double { 2. * sr } else { sr };
        let tone = |f, k, levels| Some(Tone::new(rate, f, k, levels));
        let (input, output) = match kind {
            1 => (
                tone(
                    if synth { 2663.44 } else { 2652.74 },
                    std::f32::consts::SQRT_2,
                    [1., 1.77828, 3.162278],
                ),
                tone(800., 8.434, [4., 0.224936, 4.]),
            ),
            2 => (None, tone(640., 3.9424, [3.5, 0.278016, 3.5])),
            3 => (
                tone(
                    if synth { 4084.23 } else { 4018.67 },
                    1.76452,
                    [0.9, 3.79527, 16.0045],
                ),
                tone(
                    if synth { 55.01685 } else { 55.02345 },
                    0.11853,
                    [0.7, 12.4472, 0.7],
                ),
            ),
            4 => (
                tone(175.015, 1.08647, [1., 0.501187, 1.]),
                tone(500., 2.37138, [3.5, 0.6224, 3.5]),
            ),
            6 => (
                tone(400., 1. / 0.7, [0., 0., 1.7]),
                tone(4000., 1. / 0.7, [1., 0., 0.]),
            ),
            _ => (None, None),
        };
        let g = (PI * 25. / rate).tan();
        Self {
            kind,
            input,
            output,
            blocker: g / (1. + g),
            drive,
            gain: gain(kind, drive),
            slew: 1. - (-201. / sr).exp(),
            double,
        }
    }

    fn high_pass(&self, x: f32, mean: &mut f32) -> f32 {
        let d = x - *mean;
        let v = self.blocker * d;
        *mean += 2. * v;
        d - v
    }

    fn sample(&self, ch: &mut Channel, g: drive::Gains, x: f32) -> f32 {
        let dry = self.input.as_ref().map_or(x, |f| f.tick(&mut ch.input, x));
        let ac = self.high_pass(g.pre * dry, &mut ch.bias[0]);
        let wet = g.post * drive::shape(ac);
        let mixed = dry + g.mix * (wet - dry);
        let y = self
            .output
            .as_ref()
            .map_or(mixed, |f| f.tick(&mut ch.output, mixed));
        self.high_pass(2. * y, &mut ch.bias[1])
    }
}

impl State {
    #[cfg(test)]
    pub fn tick(&mut self, p: &Params, frame: &mut [f32; 2]) {
        let _ = self.tick_pair(p, frame);
    }

    pub(super) fn advance(&mut self, p: &Params) -> drive::Gains {
        if self.kind != p.kind {
            self.channels = Default::default();
            self.kind = p.kind;
        }
        let d = self.drive.get_or_insert(p.drive);
        if (*d - p.drive).abs() < 0.00001 {
            *d = p.drive;
            p.gain
        } else {
            *d += p.slew * (p.drive - *d);
            gain(p.kind, *d)
        }
    }

    /// On the 2x path expose the processed half-step immediately preceding
    /// the current output to the cabinet's decimation filter.
    pub fn tick_pair(&mut self, p: &Params, frame: &mut [f32; 2]) -> Option<[f32; 2]> {
        let g = self.advance(p);
        let mut half_step = [0.; 2];
        for ((x, ch), midpoint) in frame.iter_mut().zip(&mut self.channels).zip(&mut half_step) {
            if p.double {
                let [a, b, c] = ch.history;
                let half = (5. * *x + 15. * a - 5. * b + c) / 16.;
                *midpoint = p.sample(ch, g, half);
                ch.history = [*x, a, b];
            }
            *x = p.sample(ch, g, *x);
        }
        p.double.then_some(half_step)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{env, fs, path::PathBuf};

    #[test]
    fn preamp_fundamental_and_even_harmonic() {
        // SHARC reference, synth unit, drive 64, -18 dBFS at F/64 Hz.
        // H1 is gain relative to input. H2 is in dBc relative to H1.
        let expected = [
            (-7.439, -13.692),
            (-6.776, -6.503),
            (0.857, -21.308),
            (-2.194, -12.192),
            (3.789, -19.832),
            (3.866, -23.846),
        ];
        for (i, (gain, h2)) in expected.into_iter().enumerate() {
            let p = Params::new(86804.69, i as u8 + 1, 64. / 127., true);
            let mut state = State::default();
            let mut bins = [[0f64; 2]; 2];
            let peak = 10f32.powf(-18. / 20.);
            for n in 0..5120 {
                let t = (n % 128) as f64 * std::f64::consts::TAU / 128.;
                let mut x = [peak * t.sin() as f32, 0.];
                state.tick(&p, &mut x);
                assert_eq!(x[1], 0.);
                if n >= 3072 {
                    let w = 0.5 - 0.5 * ((n - 3072) as f64 * std::f64::consts::TAU / 2047.).cos();
                    for (j, pair) in bins.iter_mut().enumerate() {
                        let theta = (j + 1) as f64 * t;
                        pair[0] += w * x[0] as f64 * theta.cos();
                        pair[1] += w * x[0] as f64 * theta.sin();
                    }
                }
            }
            let [a, b] = bins.map(|[s, c]| s.hypot(c) * 4. / 2047.);
            let observed = 20. * (a / peak as f64).log10();
            let even = 20. * (b / a).log10();
            assert!((observed - gain).abs() < 0.03, "{i}: {observed}");
            assert!((even - h2).abs() < 0.05, "{i}: {even}");
        }
    }

    #[test]
    fn preamp_drive_and_voicing_changes_remain_finite() {
        for sr in [8000., 22050., 44100., 48000., 96000., 192000.] {
            for synth in [false, true] {
                let mut state = State::default();
                for kind in 1..=6 {
                    for knob in [0., 1., 0.2] {
                        let p = Params::new(sr, kind, knob, synth);
                        for n in 0..2048 {
                            let mut x = [0.2 * (n as f32 * 0.1).sin(); 2];
                            state.tick(&p, &mut x);
                            assert!(x[0].is_finite());
                            assert_eq!(x[0], x[1]);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn preamp_pair_is_ordered_like_the_native_two_frames() {
        let p = Params::new(48000., 4, 0.5, true);
        let full = Params::new(96000., 4, 0.5, true);
        let mut doubled = State::default();
        let mut native = State::default();
        let mut hist = [[0.; 2]; 3];
        for i in 0..1024 {
            let input = [0.1 * (i as f32 * 0.1).sin(), -0.03];
            let mut half = std::array::from_fn(|c| {
                (5. * input[c] + 15. * hist[0][c] - 5. * hist[1][c] + hist[2][c]) / 16.
            });
            hist = [input, hist[0], hist[1]];
            let mut end = input;
            assert!(native.tick_pair(&full, &mut half).is_none());
            native.tick(&full, &mut end);
            let mut x = input;
            assert_eq!(doubled.tick_pair(&p, &mut x), Some(half));
            assert_eq!(end, x);
        }
    }

    #[test]
    #[ignore]
    fn preamp_taps() {
        let root = PathBuf::from(env::var("EMBER_PREAMP_LAB").unwrap());
        for line in fs::read_to_string(root.join("jobs.txt")).unwrap().lines() {
            let mut words = line.split_whitespace();
            let input = words.next().unwrap();
            let output = words.next().unwrap();
            let rate = words.next().unwrap().parse::<f32>().unwrap();
            let kind = words.next().unwrap().parse::<u8>().unwrap();
            let drive = words.next().unwrap().parse::<f32>().unwrap() / 127.;
            let synth = words.next().unwrap() == "0";
            let p = Params::new(rate, kind, drive, synth);
            let mut state = State::default();
            let bytes = fs::read(root.join(input)).unwrap();
            let mut out = Vec::with_capacity(bytes.len());
            for stereo in bytes.chunks_exact(8) {
                let mut frame = [
                    f32::from_le_bytes(stereo[..4].try_into().unwrap()),
                    f32::from_le_bytes(stereo[4..].try_into().unwrap()),
                ];
                state.tick(&p, &mut frame);
                for ch in frame {
                    out.extend(ch.to_le_bytes());
                }
            }
            fs::write(root.join(output), out).unwrap();
        }
    }
}
