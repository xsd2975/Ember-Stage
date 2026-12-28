// See Mod2-calibration.md for measured transfer and stereo regressions.
// Mod 2 has one control tick per two base-clock samples. All delay lengths
// below are in native frames until the final conversion to host samples.
const FX_HZ: f32 = 43402.34375;
const GLIDE: f32 = 0.99078;

fn shaped_sine(t: f32) -> f32 {
    let v = t * t;
    t * (1.570325 + v * (-0.641942 + 0.071614 * v))
}

fn pole_at(corner: f32, sr: f32) -> f32 {
    let v = (0.5 * TAU * (corner / sr).min(0.45)).tan();
    (1. - v) / (1. + v)
}

#[derive(Default)]
struct Crossover {
    delayed: [f32; 2],
    direct: [f32; 2],
}

impl Crossover {
    fn split(&mut self, input: f32, tap: f32, poles: [f32; 2]) -> f32 {
        // Keep the low and high bands direct. The return is band-limited
        // independently, with the polarity change before the crossover.
        fn low(x: f32, mem: &mut f32, pole: f32) -> f32 {
            let v = (x - *mem) * (0.5 - pole * 0.5);
            let y = *mem + v;
            *mem += 2. * v;
            y
        }
        let [a, b] = poles;
        let bass = low(input, &mut self.direct[0], a);
        let treble = input - low(input, &mut self.direct[1], b);
        let mid = tap - low(tap, &mut self.delayed[0], a);
        bass + treble + low(mid, &mut self.delayed[1], b)
    }
}

fn ensemble_lfo(phase: u32) -> f32 {
    // Measured harmonics 4 and 34. Recreate the interpolated motion without
    // embedding samples of the original control signal in the plug-in.
    use std::sync::OnceLock;
    static WAVE: OnceLock<[f32; 1024]> = OnceLock::new();
    let wave = WAVE.get_or_init(|| {
        std::array::from_fn(|i| {
            let w = std::f64::consts::TAU * (i + 1) as f64 / 1024.;
            (108.15430 * (4. * w).sin() + 29.20166 * (34. * w).sin()) as f32
        })
    });
    let index = (phase >> 22) as usize;
    let fraction = (phase & 0x3fffff) as f32 * (1. / 4194304.);
    wave[index] + fraction * (wave[(index + 1) & 1023] - wave[index])
}

fn approach(current: &mut f32, target: f32, pole: f32) {
    *current = target + pole * (*current - target);
}

pub(super) struct Params {
    mode: u8,
    amount: f32,
    rate: f32,
    sr: f32,
    native: f32,
    scale: f32,
    step: u32,
    increment: f64,
    poles: [f32; 2],
    spin_pole: f32,
    // Fractional one-frame phase mapping for the two phaser feedback paths.
    shift: f32,
}

impl Params {
    pub fn new(mode: u8, amount: f32, rate: f32, sr: f32) -> Self {
        let amount = amount.clamp(0., 1.);
        let rate = rate.clamp(0., 1.);
        let r = 127. * rate;
        let step = match mode {
            0 => 10191.48 + 2439541.5 * rate.powi(4),
            1 => 6400. + 256. * (r * r * 0.25).floor(),
            2 | 3 => 19790.84 + 2355176.84 * rate * rate,
            4 => 12800. + 4096. * r,
            5 => 98956.5 + 1484355.1 * rate * rate,
            6 | 7 => 12800. + 512. * (0.25 * r * r).floor(),
            8 | 9 => 12800. + 512. * r,
            _ => 0.,
        };
        Self {
            mode: mode.min(11),
            amount,
            rate,
            sr,
            shift: (FX_HZ - sr) / (FX_HZ + sr),
            native: FX_HZ,
            scale: sr / FX_HZ,
            step: step.round() as u32,
            increment: 0.5 * FX_HZ as f64 / sr as f64,
            spin_pole: pole_at(if mode == 10 { 600. } else { 1200. }, sr),
            poles: [pole_at(300., sr), pole_at(1300., sr)],
        }
    }
    pub fn for_bus(mut self, synth: bool) -> Self {
        self.native = if synth { 2. * FX_HZ } else { FX_HZ };
        self.scale = self.sr / self.native;
        self.shift = (self.native - self.sr) / (self.native + self.sr);
        self
    }
}

#[derive(Default)]
struct Motion {
    phase: u32,
    speed: u32,
    rotor: [f32; 2],
    spread: [f32; 2],
    return_gain: [f32; 2],
    level: [f32; 2],
    due: f64,
    motion: f32,
    lengths: [f32; 3],
    taps: [[f32; 2]; 3],
    mix: [f32; 2],
    dry: [f32; 2],
}

impl Motion {
    fn start(&mut self, mode: u8) {
        *self = Self::default();
        match mode {
            0 => self.lengths = [35., 85., 0.],
            4 => {
                self.lengths = [359., 312., 0.];
                self.mix = [1., 1.];
                self.dry = [0.74, 0.74];
            }
            5 => {
                self.lengths = [35., 359., 0.];
                self.dry = [0.74, 0.74];
            }
            8 | 9 => self.lengths = [0.5, 0.5, 0.],
            10 | 11 => self.mix = [0.707, 0.707],
            _ => {}
        }
    }

    fn clock(&mut self, p: &Params) {
        self.due += 1.;
        self.phase = self.phase.wrapping_add(p.step);
        let triangle = |t: u32| (t as i32 as f32).abs() * (1. / 2147483648.);
        let amount = p.amount;
        let unit = p.native / FX_HZ;
        match p.mode {
            0 => {
                let v = amount * 127.;
                let t = triangle(self.phase);
                let top = 92.839256 + 0.25928295 * v;
                let start = 3.4130685
                    + if v >= 64. {
                        0.8892638 * (v - 64.)
                    } else {
                        0.264726 * (64. - v)
                    };
                let end = 78.71385 + 0.0653282 * v;
                // The endpoints latch independently at the two turning points.
                if self.phase <= p.step {
                    self.lengths[1] = top;
                }
                if self.phase.wrapping_sub(1 << 31) < p.step {
                    self.lengths[0] = start + (end - start) * p.rate;
                }
                let index = self.lengths[0] + t * (self.lengths[1] - self.lengths[0]);
                let branch = |i: f32| {
                    let f = 10.47128 * (0.05504618 * i).exp();
                    ((0.5 * TAU * (f / p.sr).min(0.44)).tan() * 1e6).round() * 1e-6
                };
                let z = branch(index.floor());
                let w = z + (branch(index.floor() + 1.) - z) * index.fract();
                approach(&mut self.motion, w, GLIDE);
                approach(&mut self.mix[0], v / 128., GLIDE);
                let strength = self.mix[0] * (2. - self.mix[0]);
                let pole = (self.motion - 1.) / (self.motion + 1.);
                let fb = 0.85 * strength;
                // Bilinear transform of the single-pole feedback integrator.
                let direct = 0.25 + 0.375 * p.shift / (1. - 0.5 * p.shift);
                self.taps[0] = [pole, 1. / (1. - direct * fb * pole.powi(4))];
                self.taps[1] = [fb, 1.5 - 0.793 * strength];
                self.taps[2] = [self.motion / (10. + self.motion), (2. * strength).min(1.)];
            }
            1 => {
                let t = 2. * triangle(self.phase) - 1.;
                let f = (0.5 + 0.3125 * shaped_sine(t)) / unit;
                let b = p.shift;
                let k = 1.484376;
                // Change the clock of the second-order all-pass denominator.
                let gain = (1. + b * (f * f + k * f - 2. + b * (1. - k * f))).sqrt();
                self.motion = f * (1. + b) / gain;
                self.dry[0] = k * (1. - b) / gain;
                self.mix[0] =
                    0.99523 * self.mix[0] + 0.0047684 * (0.8828125 * amount * 127. / 128.);
            }
            2 | 3 => {
                let excursion = unit * (10. + 40. * (1. - p.rate).powi(2)) * (amount / 0.7).min(1.);
                approach(&mut self.lengths[0], excursion, GLIDE);
                approach(&mut self.lengths[1], 100. * unit - excursion, GLIDE);
                approach(
                    &mut self.mix[0],
                    0.85 * ((amount - 0.3) / 0.7).max(0.),
                    GLIDE,
                );
                let t = triangle(self.phase);
                self.taps[0] = [t, if p.mode == 2 { 1. - t } else { t }]
                    .map(|s| (self.lengths[1] + 2. * self.lengths[0] * s - 2.) * p.scale);
            }
            4 => {
                let b = (amount * 2. - 1.).max(0.);
                let first = triangle(self.phase);
                let second = triangle(self.phase.wrapping_sub(1 << 30));
                for (i, (base, swing, wave, level)) in [
                    (35., 117. + 39. * b, first, (2. * amount).min(1.)),
                    (62., 171. + 9. * b, second, b),
                ]
                .into_iter()
                .enumerate()
                {
                    approach(&mut self.lengths[i], unit * swing, GLIDE);
                    approach(&mut self.mix[i], 0.707 * level, GLIDE);
                    approach(&mut self.dry[i], 1. - 0.293 * amount, GLIDE);
                    self.taps[i] = [wave, 1. - wave]
                        .map(|v| (base * unit + self.lengths[i] * v - 3.) * p.scale);
                }
            }
            5 => {
                let excursion = (12. + 108. * amount) * (1. - 0.5 * p.rate);
                approach(
                    &mut self.motion,
                    triangle(self.phase),
                    0.9998 - 0.0028 * p.rate,
                );
                approach(&mut self.lengths[0], unit * (125. - excursion), GLIDE);
                approach(&mut self.lengths[1], unit * (2. * excursion), GLIDE);
                self.taps[0][0] = (self.lengths[0] + self.motion * self.lengths[1] - 3.) * p.scale;
                approach(&mut self.dry[0], 0., GLIDE);
            }
            6 | 7 => {
                let (base, spread) = if unit == 2. {
                    (0.0401, 0.0322)
                } else {
                    (0.0781, 0.0625)
                };
                let t = triangle(self.phase);
                let depth = if amount >= 1. {
                    1.
                } else {
                    amount * 127. / 128.
                };
                let lfo = (3.1406503 * t * t).min(2.) - 1.;
                self.motion = ((base + spread * depth * lfo) / p.scale).min(0.48);
            }
            8 | 9 => {
                let depth = amount * 127. / 256. * unit;
                for (i, offset) in [0u32, 0x2ac00000, 0xd5400000].into_iter().enumerate() {
                    let d = if i == 2 { depth * 0.8 } else { depth };
                    approach(&mut self.lengths[i], d, 0.99);
                    let v = ensemble_lfo(self.phase.wrapping_add(offset));
                    self.taps[i] = [v, if p.mode == 8 { -v } else { v }].map(|lfo| {
                        let frames = (167. - lfo) * self.lengths[i] - 1.;
                        // Very low depths request future samples in the two-frame
                        // processor. Stay causal and use the latest input instead.
                        frames.max(0.) * p.scale
                    });
                }
                approach(&mut self.mix[0], 0.33 * (1. + amount * 127. / 128.), 0.99);
            }
            10 | 11 => {
                // Zero brakes the rotor. Positive values set acceleration limits.
                let ceiling = if p.rate == 0. {
                    1246858
                } else {
                    (138539. + 1108319. * p.rate).round() as u32
                };
                if p.rate == 0. {
                    self.speed = self.speed.saturating_sub(22).max(138539);
                } else {
                    self.speed = (self.speed + 42).clamp(138539, ceiling);
                }
                self.phase = self.phase.wrapping_add(self.speed);
                let top = (amount - 0.5).max(0.);
                let z = amount - 0.7 * top;
                approach(&mut self.mix[0], z * (2. - z), GLIDE);
                approach(&mut self.mix[1], 1. - z * z, GLIDE);
                approach(
                    &mut self.dry[0],
                    1. + (if p.mode == 10 { 1.2 } else { 0.8 }) * amount + 0.4 * top,
                    GLIDE,
                );
                approach(&mut self.dry[1], 1. - amount + 0.2 * top, GLIDE);
                for c in 0..2 {
                    let alpha = triangle(self.phase.wrapping_add((c as u32) << 30));
                    let value = shaped_sine(2. * alpha - 1.);
                    approach(&mut self.rotor[c], value, GLIDE);
                    let t = 0.5 + 0.5 * self.rotor[c];
                    self.taps[0][c] = ((45. + 50. * t) * unit - 3.) * p.scale;
                    self.taps[1][c] = ((52. + 36. * t) * unit - 3.) * p.scale;
                    self.taps[2][c] = ((95. - 50. * t) * unit - 2.) * p.scale;
                    self.spread[c] = 0.707 + 0.293 * t;
                    self.return_gain[c] = 0.707 * (1. - t);
                    self.level[c] = self.dry[0] * (self.dry[1] + (1. - self.dry[1]) * t.powi(4));
                }
            }
            _ => {}
        }
    }
}

#[derive(Default)]
struct Channel {
    crossover: Crossover,
    feedback: f32,
    allpass: [f32; 4],
    lag: f32,
    damping: f32,
    pole: f32,
    stages: [[f32; 2]; 3],
}

impl Channel {
    fn phaser(&mut self, x: f32, m: &Motion, shift: f32) -> f32 {
        // Four all-passes with a blended instantaneous and smoothed
        // feedback path. Solve the instantaneous loop before advancing state.
        let [pole, correction] = m.taps[0];
        let [resonance, trim] = m.taps[1];
        let [dc, mix] = m.taps[2];
        let input = (x + self.feedback) * correction;
        let mut y = input;
        let mut predicted = 0.;

        let k = pole + 1.;
        for state in &mut self.allpass {
            let diff = y - *state;
            let filtered = *state + self.pole * diff;
            *state = filtered;
            predicted = predicted * pole + filtered;
            y = filtered - diff;
            self.pole = k;
        }
        let s = 1. / (1. - 0.5 * shift);
        let direct = 0.25 + 0.375 * shift * s;
        self.lag = 0.5 * s * y + (0.5 - shift) * s * self.lag;
        let memorized = 0.75 * (1. - shift * shift) * s * self.lag;
        self.feedback = resonance * (direct * (1. - pole) * predicted + memorized);
        let sum = (input + y) * 0.5;
        let low = (sum - self.damping) * dc;
        let dc_value = self.damping + low;
        self.damping = dc_value + low;
        trim * (sum - mix * dc_value)
    }

    fn phase_variation(&mut self, mut x: f32, f: f32, k: f32) -> f32 {
        for [velocity, position] in &mut self.stages {
            *position += *velocity * f;
            let high = x - *position - k * *velocity;
            *velocity = (*velocity + f * high).clamp(-1., 1.);
            x = *position + high - k * *velocity;
        }
        x
    }
    fn vibe(&mut self, mut x: f32, f: f32, damping: f32) -> f32 {
        // Three identical swept all-pass sections.
        for pair in &mut self.stages {
            let [velocity, position] = *pair;
            let position = position + f * velocity;
            let acceleration = x - position - damping * velocity;
            let velocity = velocity + f * acceleration;
            *pair = [velocity, position];
            x = position + acceleration - damping * velocity;
        }
        x
    }
}

pub(super) struct Mod2 {
    mode: u8,
    line: Line,
    control: Motion,
    channels: [Channel; 2],
    echo: Line,
    previous: [[f32; 2]; 2],
    cursor: usize,
}

impl Mod2 {
    pub fn new() -> Self {
        ensemble_lfo(0);
        Self {
            mode: 255,
            line: Line::new(4096),
            control: Motion::default(),
            channels: Default::default(),
            echo: Line::new(2048),
            previous: [[0.; 2]; 2],
            cursor: 0,
        }
    }
    pub fn reset(&mut self) {
        self.line.reset();
        self.channels = Default::default();
        self.control = Motion::default();
        self.mode = 255;
        self.echo.reset();
        self.previous = [[0.; 2]; 2];
        self.cursor = 0;
    }
    pub fn tick(&mut self, x: &mut [f32; 2], p: &Params) {
        if self.mode != p.mode {
            if self.mode != 255 {
                self.reset();
            }
            self.mode = p.mode;
            self.control.start(p.mode);
        }

        let m = &mut self.control;
        while m.due <= 0. {
            m.clock(p);
        }
        m.due -= p.increment;
        let mut input = *x;
        let mut wet = [0.; 2];
        if matches!(p.mode, 10 | 11) {
            // Independently moving horn and drum taps feed a cross-channel
            // return and a first-order crossover. Variation swaps its bands.
            let at = self.cursor;
            for c in 0..2 {
                let read = |lag| self.line.tap(lag, c);
                let horn = (read(m.taps[0][c]) + read(m.taps[1][c])) * 0.707 * m.spread[c];
                let drum = read(m.taps[2][c]) * m.spread[c];
                let other = 1 - c;
                let send = self
                    .echo
                    .tap((150. * p.native / FX_HZ - 2.) * p.scale, other);
                let cross = -m.return_gain[other] * send;
                wet[c] = horn + self.previous[at][c];
                self.previous[at][c] = 0.9 * cross;
                let dry = m.mix[1] * input[c];
                let high = (dry + (horn + cross) * m.mix[0]) * m.level[c];
                let low = dry + (drum + cross) * m.mix[0];
                let (upper, lower) = if p.mode == 10 {
                    (high, low)
                } else {
                    (low, high)
                };
                let ch = &mut self.channels[c];
                let pole = p.spin_pole;
                let v = 0.5 * (1. - pole) * (lower - upper - ch.damping);
                x[c] = upper + ch.damping + v;
                ch.damping += 2. * v;
            }
            self.cursor = (self.cursor + 1) % self.previous.len();
            self.echo.push(wet);
            self.line.push(input);
            return;
        }
        // Phaser variation broadcasts the previous left value to both inputs.
        // At other rates solve the direct part using a copy of the integrators.
        let mut feedback = self.channels[0].feedback;
        if p.mode == 1 && p.shift != 0. {
            let k = m.dry[0];
            let f = m.motion;
            let mut probe = Channel {
                stages: self.channels[0].stages,
                ..Default::default()
            };
            let free = probe.phase_variation(input[0], f, k);
            let direct = (1. - k * f).powi(3);
            feedback = (feedback + p.shift * free) / (1. - p.shift * direct * m.mix[0]);
        }
        for c in 0..2 {
            let dry = input[c];
            let read = |lag: f32| {
                if lag < 1. {
                    dry + lag.max(0.) * (self.line.tap(1., c) - dry)
                } else {
                    self.line.tap(lag, c)
                }
            };
            let ch = &mut self.channels[c];
            let sign = if c == 0 { 1. } else { -1. };
            x[c] = match p.mode {
                0 => ch.phaser(dry, m, p.shift),
                1 => {
                    let wet = ch.phase_variation(dry + feedback * m.mix[0], m.motion, m.dry[0]);
                    ch.feedback = wet - p.shift * feedback;
                    -0.73 * dry - 0.7 * wet
                }
                2 | 3 => {
                    let wet = read(m.taps[0][c]);
                    // Feedback trails the audible tap by one native frame.
                    let returned = if p.scale == 1. {
                        ch.feedback
                    } else {
                        read(m.taps[0][c] + p.scale)
                    };
                    input[c] += m.mix[0] * returned;
                    ch.feedback = wet;
                    0.72 * dry + 0.774 * wet
                }
                4 => m.dry[c] * dry + m.mix[0] * read(m.taps[0][c]) + m.mix[1] * read(m.taps[1][c]),
                5 => m.dry[0] * dry + ch.crossover.split(dry, sign * read(m.taps[0][0]), p.poles),
                6 | 7 => {
                    let damping = if p.native > FX_HZ { 1.5073 } else { 1.4844 };
                    let y = ch.vibe(dry, m.motion, damping);
                    input[c] = y;
                    if p.mode == 7 {
                        y
                    } else {
                        ch.crossover.split(y, sign * read(298. * p.scale), p.poles)
                    }
                }
                8 | 9 => m.mix[0] * (read(m.taps[0][c]) + read(m.taps[1][c]) + read(m.taps[2][c])),
                _ => unreachable!(),
            };
        }
        self.line.push(input);
    }
}

#[cfg(test)]
mod mod2_tests {
    use super::*;
    use std::{env, fs, path::PathBuf};

    #[test]
    fn individual_mod2_taps_and_cross_channel_peaks() {
        // Cold state followed by 2048 silent frames. One left-only impulse
        // through a piano unit, Rate and Amount both at 64. No gain fit.
        let expected = [
            (1.036250, 1, 0.197581, 0.),
            (-0.954597, 1, 0.477363, 0.153063),
            (0.72, 93, 0.397731, 0.),
            (0.72, 93, 0.397731, 0.),
            (0.852335, 48, 0.535030, 0.),
            (0.935075, 86, 0.138636, 0.),
            (0.730183, 1, -0.451562, 0.),
            (0.780929, 1, -0.386068, 0.),
            (0., 63, 0.378287, 0.),
            (0., 63, 0.378287, 0.),
            (0.603825, 43, 0.164427, 0.146163),
            (0.730686, 92, 0.313031, 0.152679),
        ];
        for (mode, (direct, at, peak, cross)) in expected.into_iter().enumerate() {
            let p = Params::new(mode as u8, 64. / 127., 64. / 127., FX_HZ);
            let mut effect = Mod2::new();
            for _ in 0..2048 {
                effect.tick(&mut [0.; 2], &p);
            }
            let mut right = 0f32;
            for n in 0..640 {
                let mut x = [if n == 0 { 0.25 } else { 0. }, 0.];
                effect.tick(&mut x, &p);
                if n == 0 {
                    assert!((4. * x[0] - direct).abs() < 0.001, "{mode}: {x:?}");
                }
                if n == at {
                    assert!((4. * x[0] - peak).abs() < 0.002, "{mode}: {x:?}");
                }
                right = right.max(4. * x[1].abs());
            }
            assert!((right - cross).abs() < 0.001, "{mode}: {right}");
        }
    }

    #[test]
    fn unison_modulation_can_link_taps_without_mixing_stereo_input() {
        for mode in [2, 3, 4, 5, 6, 7, 8, 9, 10, 11] {
            let p = Params::new(mode, 0.75, 0.5, 48000.).for_bus(true);
            let mut fx = Mod2::new();
            let mut side = 0f32;
            for n in 0..16000 {
                let mut x = [0.1 * (0.133 * n as f32).sin(); 2];
                fx.tick(&mut x, &p);
                if n > 4096 {
                    side = side.max((x[0] - x[1]).abs());
                }
            }
            if matches!(mode, 3 | 7 | 9) {
                assert_eq!(side, 0.);
            } else {
                assert!(side > 0.005, "{mode}: {side}");
            }
            fx.reset();
            for _ in 0..2048 {
                let mut x = [0.; 2];
                fx.tick(&mut x, &p);
                assert_eq!(x, [0.; 2]);
            }
        }
    }

    #[test]
    fn full_amount_and_rate_sweeps_stay_bounded() {
        let mut fx = Mod2::new();
        for sr in [8000., 22050., 44100., 48000., 96000., 192000.] {
            for synth in [true, false] {
                for mode in 0..=11 {
                    for rate in [1., 0., 0.43] {
                        let p = Params::new(mode, 1., rate, sr).for_bus(synth);
                        for n in 0..16000 {
                            let mut x = [
                                0.25 * (0.199 * n as f32).sin(),
                                if n & 128 == 0 { 0.1 } else { -0.1 },
                            ];
                            fx.tick(&mut x, &p);
                            assert!(
                                x.iter().all(|v| v.abs() < 10.),
                                "{sr} {synth} {mode} {n}: {x:?}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    #[ignore]
    fn mod2_taps() {
        let path = PathBuf::from(env::var("EMBER_MOD2_LAB").unwrap());
        for line in fs::read_to_string(path.join("ember.txt")).unwrap().lines() {
            let args: Vec<_> = line.split_whitespace().collect();
            let [source, dest, kind, rate, amount, unit, hz] = args[..] else {
                panic!("{line}")
            };
            let params = Params::new(
                kind.parse().unwrap(),
                amount.parse::<f32>().unwrap() / 127.,
                rate.parse::<f32>().unwrap() / 127.,
                hz.parse().unwrap(),
            )
            .for_bus(unit == "0");
            let mut effect = Mod2::new();
            let input = fs::read(path.join(source)).unwrap();
            let mut stereo = Vec::with_capacity(input.len());
            for sample in input.chunks_exact(8) {
                let mut x = [
                    f32::from_le_bytes(sample[0..4].try_into().unwrap()),
                    f32::from_le_bytes(sample[4..8].try_into().unwrap()),
                ];
                effect.tick(&mut x, &params);
                for y in x {
                    assert!(y.is_finite(), "{dest}");
                    stereo.extend(y.to_le_bytes());
                }
            }
            fs::write(path.join(dest), stereo).unwrap();
        }
    }
}
