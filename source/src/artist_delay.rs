//! Delay line, stereo feedback and the post-delay modulation stage.
use super::{modulation, Line, TAU};

pub(super) fn seconds(index: f32, sync: bool, bpm: f32) -> f32 {
    let index = index.clamp(0., 127.);
    if sync {
        let beats = [
            2.,
            1.5,
            4. / 3.,
            1.16,
            1.,
            0.75,
            2. / 3.,
            0.58,
            0.5,
            0.375,
            1. / 3.,
            0.29,
            0.25,
            1. / 6.,
            0.125,
            1. / 12.,
            0.0625,
        ];
        return (60. / bpm.max(1.) * beats[index as usize * 17 / 128])
            .clamp(0.020, 61438. / UNIT_HZ);
    }
    let raw = (index as f64 * 128.).round();
    if raw >= 16256. {
        return 0.020;
    }
    // The control sets a succession of tempos. Adjacent integer settings
    // interpolate in milliseconds. The fractional bits address a second
    // interpolation between the rounded thresholds of adjacent milliseconds.
    let key = (raw / 128.).floor();
    let a = knob_ms(key);
    let b = knob_ms(key + 1.);
    let ms = (a + (b - a) * (raw / 128. - key)).floor();
    let hi = threshold(ms);
    let lo = threshold(ms + 1.);
    ((ms + (hi - raw) / (hi - lo)) / 1000.).min(61438. / UNIT_HZ as f64) as f32
}

const UNIT_HZ: f32 = 43402.34375;
// Breaks in the rate of change of BPM per coarse knob step.
const TEMPO: [(u8, u16); 20] = [
    (0, 40),
    (10, 60),
    (14, 72),
    (16, 80),
    (31, 110),
    (61, 140),
    (71, 160),
    (81, 200),
    (86, 240),
    (89, 276),
    (90, 304),
    (101, 480),
    (105, 576),
    (107, 640),
    (119, 1600),
    (121, 1920),
    (122, 2000),
    (125, 2480),
    (126, 2720),
    (127, 3000),
];

fn knob_ms(key: f64) -> f64 {
    let i = TEMPO
        .partition_point(|&(n, _)| (n as f64) < key)
        .clamp(1, TEMPO.len() - 1);
    let (a, t) = TEMPO[i - 1];
    let (b, u) = TEMPO[i];
    let bpm = t as f64 + (key - a as f64) * (u - t) as f64 / (b - a) as f64;
    60000. / bpm
}

fn threshold(ms: f64) -> f64 {
    if ms >= 1500. {
        return 0.;
    }
    let bpm = 60000. / ms;
    let i = TEMPO
        .partition_point(|&(_, t)| (t as f64) < bpm)
        .clamp(1, TEMPO.len() - 1);
    let (a, t) = TEMPO[i - 1];
    let (b, u) = TEMPO[i];
    let key = (a as f64 + (bpm - t as f64) * (b - a) as f64 / (u - t) as f64).floor();
    let start = knob_ms(key);
    ((key + (start - ms) / (start - knob_ms(key + 1.))) * 128.).round()
}

// Interpolate the poles at the unit rate and then move them to the host rate.
// This also preserves the different mappings of the two bus clocks.
fn pole(hz: f32, sr: f32) -> f32 {
    let w = (0.5 * TAU * (hz / sr).min(0.49)).tan();
    (1. - w) / (1. + w)
}

fn filter_poles(mode: u8, effect: u8, feedback: f32, native: f32, sr: f32) -> [f32; 2] {
    let (low, high) = match effect {
        2 | 3 => ([30., 30.], [7500., 7500.]),
        6 => ([30., 30.], [5000., 5000.]),
        7 => ([30., 125.], [5000., 5000.]),
        11 => ([10., 10.], [8000., 10000.]),
        _ => ([10., 10.], [15000., 15000.]),
    };
    let hp = match mode {
        2 => [175., 125.],
        3 if effect != 7 => [175., 100.],
        3 => [175., 125.],
        _ => low,
    };
    let lp = if mode & 1 != 0 { [1500., 2000.] } else { high };
    [hp, lp].map(|[a, b]| {
        let start = pole(a, native);
        let y = start + feedback * (pole(b, native) - start);
        if native == sr {
            y
        } else {
            let hz = ((1. - y) / (1. + y)).atan() * native * (2. / TAU);
            pole(hz, sr)
        }
    })
}

// A short-float round trip has an absolute floor and 11 fraction bits above it.
#[inline]
pub(super) fn stored(v: f32) -> f32 {
    if v.abs() < 1. / 64. {
        (v * 131072.).round() * (1. / 131072.)
    } else {
        f32::from_bits((v.to_bits() + 2048) & !4095)
    }
}

// Offline least-squares fit of the asymmetric Analog transfer curve, constrained
// to cross zero. The low pass on playback is separate from the record curve.
#[inline]
fn shape(v: f32) -> f32 {
    let t = (v * 0.3).clamp(-0.99993, 0.99993);
    let z = t * t;
    let odd = 0.91999486 + z * (-0.09264329 + z * (0.011907048 - z * 0.000924983));
    let even = -0.17200856 + z * (0.010322221 + z * (0.000061073 - z * 0.000040693));
    3.56506 * t * (odd + t * even)
}

#[derive(Clone, Copy, Default, PartialEq)]
struct Controls {
    dry: f32,
    direct: f32,
    mono: f32,
    // Left-to-left, right-to-right, right-to-left, left-to-right.
    feedback: [f32; 4],
    poles: [f32; 2],
    color: f32,
    active: f32,
}

impl Controls {
    fn approach(&mut self, target: &Self, speed: f32) {
        let glide = |v: &mut f32, t: f32| {
            let d = t - *v;
            *v = if d.abs() < 0.000004 {
                t
            } else {
                *v + speed * d
            };
        };
        glide(&mut self.dry, target.dry);
        glide(&mut self.direct, target.direct);
        glide(&mut self.mono, target.mono);
        glide(&mut self.color, target.color);
        glide(&mut self.active, target.active);
        for i in 0..4 {
            glide(&mut self.feedback[i], target.feedback[i]);
        }
        for i in 0..2 {
            glide(&mut self.poles[i], target.poles[i]);
        }
    }
}

pub(super) struct Params {
    sr: f32,
    time: f32,
    lag: f32,
    ret: f32,
    analog: bool,
    effect: u8,
    feedback: f32,
    filter: u8,
    controls: Controls,
    motion: f32,
    flam: f32,
    damping: f32,
    slew: f32,
    step: f32,
    call: usize,
    block: usize,
    peak_decay: f32,
    gain_step: f32,
    synth: bool,
    mod_effect: modulation::Params,
}

impl Params {
    pub fn for_bus(mut self, synth: bool) -> Self {
        if self.call != 0 && synth == self.synth {
            return self;
        }
        self.synth = synth;
        let native = if synth { 2. * UNIT_HZ } else { UNIT_HZ };
        let scale = self.sr / native;
        self.block = (2. * scale).round().clamp(1., 16.) as usize;
        self.call = (2. * self.sr / UNIT_HZ).round().clamp(1., 32.) as usize;
        // The preceding send is recorded one call later. The feedback matrix
        // reads the preceding stereo pair, adding two more native frames.
        // Avoid losing a frame on the seconds -> samples round trip at an
        // integer boundary (868 / 43402.34375 is one float step short).
        let tap = (self.time * native).next_up().floor();
        self.lag = ((tap + if synth { 4. } else { 2. }) * scale).round() - self.call as f32;
        self.ret = (2. * scale).round().max(1.);
        let decay = 0.99979997_f32;
        self.peak_decay = decay.powf(self.block as f32 / (2. * scale));
        self.gain_step = 1. - decay.powf(self.call as f32 * UNIT_HZ / (2. * self.sr));
        self.controls.poles =
            filter_poles(self.filter, self.effect, self.feedback, native, self.sr);
        self.motion = 1. - 0.99078_f32.powf(self.call as f32 * UNIT_HZ / (2. * self.sr));
        let size = if self.effect == 9 { 3592. } else { 1796. };
        self.flam = ((size * (native / UNIT_HZ) - 2.) * scale).round();
        self.mod_effect = self.mod_effect.for_bus(synth);
        self
    }

    pub fn new(
        sr: f32,
        seconds: f32,
        analog: bool,
        ping: bool,
        effect: u8,
        mix: f32,
        fb: f32,
        filter: u8,
    ) -> Self {
        let mix = mix.clamp(0., 1.) * 127. / 64.;
        let fb = fb.clamp(0., 1.);
        let send = mix.powi(2).min(1.);
        let return_l = if matches!(effect, 8 | 9) && !ping {
            let dt = if effect == 8 { 0.0414 } else { 0.0828 };
            (fb * 0.99999)
                .max(0.00001)
                .powf(1. + dt / seconds.max(0.020))
        } else {
            fb
        };
        let controls = Controls {
            dry: (2. - mix).powi(2).min(1.),
            direct: if ping { 0. } else { send },
            mono: if ping { 0.5 * send } else { 0. },
            feedback: if ping {
                [0., 0., fb, 1.]
            } else {
                [return_l, fb, 0., 0.]
            },
            poles: [0.; 2],
            color: if analog { 1. } else { 0. },
            active: (mix * 64.).min(1.),
        };
        let (mode, amount, rate) = match effect {
            2 => (8, 32. - (22. * fb).ceil(), 64.),
            3 => (8, 60. - (30. * fb).ceil(), 96.),
            6 => (4, 64. - (32. * fb).ceil(), 32.),
            7 => (5, 100. - (68. * fb).ceil(), 85.),
            _ => (4, 0., 0.),
        };
        Self {
            sr,
            time: seconds,
            lag: 0.,
            ret: 0.,
            analog,
            effect,
            feedback: fb,
            filter,
            controls,
            motion: 0.,
            flam: 0.,
            damping: pole(4920., sr),
            slew: 1. - (8190_f32 / 8192.).powf(UNIT_HZ / sr),
            step: 15. * UNIT_HZ / (32768. * sr),
            call: 0,
            block: 0,
            peak_decay: 0.,
            gain_step: 0.,
            synth: false,
            mod_effect: modulation::Params::new(mode, amount / 127., rate / 127., sr),
        }
        .for_bus(false)
    }
}
// Linked gain compensation follows the peaks before and after the filters.
// Sending a frame, filtering it and playing it back are three distinct events.
struct Record {
    pending: [[f32; 2]; 32],
    frame: usize,
    meter_frame: usize,
    input_peak: f32,
    output_peak: f32,
    gain: f32,
    hp: [f32; 2],
    lp: [f32; 2],
}

impl Default for Record {
    fn default() -> Self {
        Self {
            pending: [[0.; 2]; 32],
            frame: 0,
            meter_frame: 0,
            input_peak: 0.,
            output_peak: 0.,
            gain: 1.,
            hp: [0.; 2],
            lp: [0.; 2],
        }
    }
}

impl Record {
    fn write(&mut self, p: &Params, controls: &Controls, send: [f32; 2]) -> [f32; 2] {
        if self.frame == 0 {
            let gain = self.input_peak.clamp(0.01, 1.) / self.output_peak.max(0.01);
            self.gain = if matches!(p.effect, 8 | 9) {
                1.
            } else {
                (self.gain + p.gain_step * (gain - self.gain)).clamp(0.25, 1.5)
            };
        }
        if self.meter_frame == 0 {
            self.input_peak *= p.peak_decay;
            self.output_peak *= p.peak_decay;
        }
        self.meter_frame += 1;
        if self.meter_frame >= p.block {
            self.meter_frame = 0;
        }
        let previous = std::mem::replace(&mut self.pending[self.frame], send);
        self.frame += 1;
        if self.frame >= p.call {
            self.frame = 0;
        }

        let [a, b] = controls.poles;
        let mut write = [0.; 2];
        for c in 0..2 {
            let v = previous[c] * (0.5 + 0.5 * a);
            let high = v + self.hp[c];
            self.hp[c] = a * high - v;
            let v = high * (0.5 - 0.5 * b);
            let band = v + self.lp[c];
            self.lp[c] = b * band + v;
            self.input_peak = self.input_peak.max(send[c].abs());
            self.output_peak = self.output_peak.max(band.abs());
            let y = self.gain * band;
            let colored = if controls.color == 0. {
                y
            } else if controls.color == 1. {
                shape(y)
            } else {
                y + controls.color * (shape(y) - y)
            };
            write[c] = stored(colored.clamp(-4., 4.));
        }
        write
    }
}

#[derive(Default)]
struct Vibe {
    phase: u32,
    at: usize,
    coefficients: [f32; 2],
    sections: [[[f32; 2]; 3]; 2],
}
impl Vibe {
    fn tick(&mut self, p: &Params, x: &mut [f32; 2]) {
        let (center, spread, damping, native) = if p.synth {
            (0.0401, 0.0322, 1.5073, 2. * UNIT_HZ)
        } else {
            (0.0781, 0.0625, 1.4844, UNIT_HZ)
        };
        if self.at == 0 {
            let var = p.effect == 5;
            let step = if var { 332800. } else { 640000. };
            self.phase = self
                .phase
                .wrapping_add((step * (p.call as f32 * UNIT_HZ / (2. * p.sr))).round() as u32);
            let depth = (70. - (30. * p.feedback).ceil()) / 128.;
            for c in 0..2 {
                let phase = self.phase ^ if var && c == 1 { 1 << 31 } else { 0 };
                let t = phase as i32 as f32 * (1. / 2147483648.);
                let lfo = (t * t * 3.1406503).min(2.) - 1.;
                self.coefficients[c] =
                    ((center + lfo * spread * depth) * (native / p.sr)).min(0.45);
            }
        }
        self.at += 1;
        if self.at >= p.call {
            self.at = 0;
        }
        for c in 0..2 {
            let a = self.coefficients[c];
            for [band, low] in &mut self.sections[c] {
                *low += a * *band;
                let high = (x[c] - *low) - damping * *band;
                *band += a * high;
                x[c] = *low + high - damping * *band;
            }
        }
    }
}

// 1.416 s at 192 kHz, with headroom for the return tap. The shorter FX
// lines use power-of-two sizes, which would cost 4 MiB per long line here.
struct EchoLine {
    data: Vec<[f32; 2]>,
    at: usize,
}

impl EchoLine {
    const SIZE: usize = 272384;
    fn new() -> Self {
        Self {
            data: vec![[0.; 2]; Self::SIZE],
            at: 0,
        }
    }

    fn reset(&mut self) {
        self.data.fill([0.; 2]);
        self.at = 0;
    }

    #[inline]
    fn tap(&self, frames: f32) -> [f32; 2] {
        let d = frames.clamp(1., (Self::SIZE - 2) as f32);
        let mut i = self.at + Self::SIZE - d as usize;
        if i >= Self::SIZE {
            i -= Self::SIZE;
        }
        let x = self.data[i];
        let f = d.fract();
        if f == 0. {
            return x;
        }
        let y = self.data[if i == 0 { Self::SIZE - 1 } else { i - 1 }];
        [x[0] + f * (y[0] - x[0]), x[1] + f * (y[1] - x[1])]
    }

    #[inline]
    fn push(&mut self, frame: [f32; 2]) {
        self.data[self.at] = frame;
        self.at += 1;
        if self.at == Self::SIZE {
            self.at = 0;
        }
    }
}

pub(super) struct Delay {
    excited: bool,
    line: EchoLine,
    effect: modulation::Mod2,
    diffusion: [Line; 4],
    vibe: Vibe,
    record: Record,
    controls: Controls,
    wet: [f32; 2],
    old: f32,
    // At 192 kHz the glide's sample increment can fall below one f32
    // spacing hundreds of frames before reaching a long tap.
    lag: f64,
    fade: f32,
    post_mode: u8,
}
impl Delay {
    pub fn new() -> Self {
        Self {
            excited: false,
            line: EchoLine::new(),
            effect: modulation::Mod2::new(),
            diffusion: std::array::from_fn(|i| Line::new(if i == 0 { 16384 } else { 4096 })),
            vibe: Vibe::default(),
            record: Record::default(),
            controls: Controls::default(),
            wet: [0.; 2],
            old: 0.,
            lag: 0.,
            fade: 1.,
            post_mode: 0,
        }
    }
    pub fn reset(&mut self) {
        self.excited = false;
        self.line.reset();
        self.effect.reset();
        for line in &mut self.diffusion {
            line.reset()
        }
        self.vibe = Vibe::default();
        self.record = Record::default();
        self.controls = Controls::default();
        self.wet = [0.; 2];
        self.old = 0.;
        self.lag = 0.;
        self.fade = 1.;
        self.post_mode = 0;
    }

    fn post(&mut self, p: &Params, x: &mut [f32; 2]) {
        if self.post_mode != p.effect {
            match self.post_mode {
                2 | 3 | 6 | 7 => self.effect.reset(),
                4 | 5 => self.vibe = Vibe::default(),
                8..=11 => {
                    for line in &mut self.diffusion {
                        line.reset();
                    }
                }
                _ => (),
            }
            self.post_mode = p.effect;
        }
        match p.effect {
            2 | 3 | 6 | 7 => self.effect.tick(x, &p.mod_effect),
            4 | 5 => self.vibe.tick(p, x),
            8 | 9 => {
                // Both the isolated routine and the full synth chain hold
                // back the first channel. See the discrepancy with the manual.
                let late = self.diffusion[0].tap(p.flam, 0);
                self.diffusion[0].push([stored(x[0]), 0.]);
                x[0] = late;
            }
            10 | 11 => {
                let original = *x;
                let lengths = [[228., 244.], [556., 576.], [440., 428.], [344., 320.]];
                for (line, length) in self.diffusion.iter_mut().zip(lengths) {
                    let mut write = [0.; 2];
                    for c in 0..2 {
                        let input = x[c];
                        let tap = (length[c] * (p.sr / UNIT_HZ)).round();
                        x[c] = line.tap(tap, c) + 0.7 * input;
                        write[c] = stored(input - 0.7 * x[c]);
                    }
                    line.push(write);
                }
                if p.effect == 10 {
                    for c in 0..2 {
                        x[c] = (original[c] + x[c]) * 0.707;
                    }
                }
            }
            _ => (),
        }
    }

    pub fn tick(&mut self, p: &Params, x: &mut [f32; 2]) {
        let dry = *x;
        if self.lag == 0. {
            self.controls = p.controls;
        } else if self.record.frame == 0 && self.controls != p.controls {
            self.controls.approach(&p.controls, p.motion);
        }
        let target = p.lag as f64;
        if self.lag == 0. {
            self.lag = target;
        } else if p.analog {
            self.lag += (target - self.lag) * p.slew as f64;
        } else if self.fade >= 1. && target != self.lag {
            self.old = self.lag as f32;
            self.lag = target;
            self.fade = 0.;
        }
        // No previous writes: the input and output peak meters are zero,
        // record gain is unity, and neither diffusion nor the taps can ring.
        // Keep animated post effects and all parameter clocks running.
        if !self.excited && *x == [0.; 2] {
            self.fade = (self.fade + p.step).min(1.);
            self.record.frame += 1;
            if self.record.frame >= p.call {
                self.record.frame = 0;
            }
            self.record.meter_frame += 1;
            if self.record.meter_frame >= p.block {
                self.record.meter_frame = 0;
            }
            if self.post_mode != p.effect || matches!(p.effect, 2..=7) {
                self.post(p, x);
            }
            return;
        }
        self.excited = true;
        let read = |extra| {
            let mut now = self.line.tap(self.lag as f32 + extra);
            if self.fade < 1. {
                let prev = self.line.tap(self.old + extra);
                for c in 0..2 {
                    now[c] += (1. - self.fade) * (prev[c] - now[c]);
                }
            }
            now
        };
        let echo = read(0.);
        let back = read(p.ret);
        self.fade = (self.fade + p.step).min(1.);
        let k = &self.controls;
        let [ll, rr, rl, lr] = k.feedback;
        let send = [
            k.direct * x[0] + k.mono * (x[0] + x[1]) + ll * back[0] + rl * back[1],
            k.direct * x[1] + rr * back[1] + lr * back[0],
        ];
        self.line.push(self.record.write(p, k, send));
        for c in 0..2 {
            let wet = if k.color > 0. {
                let z = (0.5 - 0.5 * p.damping) * echo[c];
                let out = z + self.wet[c];
                self.wet[c] = z + p.damping * out;
                if k.color == 1. {
                    out
                } else {
                    echo[c] + k.color * (out - echo[c])
                }
            } else {
                self.wet[c] = 0.;
                echo[c]
            };
            x[c] = k.dry * x[c] + wet;
        }
        self.post(p, x);
        // The zero-mix endpoint stays a dry wire, including post effects.
        if self.controls.active < 1. {
            for c in 0..2 {
                x[c] = dry[c] + self.controls.active * (x[c] - dry[c]);
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn initial_silence_preserves_echo_clocks() {
        for effect in 0..=11 {
            let mut fast = Delay::new();
            let mut reference = Delay::new();
            reference.excited = true;
            for (n, amount) in [(137, 0.3), (301, 0.7), (12000, 0.4)] {
                let p = Params::new(48000., 0.05, true, true, effect, amount, 0.7, 3);
                for i in 0..n {
                    let mut x = if n == 12000 && i == 0 {
                        [0.6, -0.2]
                    } else {
                        [0.; 2]
                    };
                    let mut y = x;
                    fast.tick(&p, &mut x);
                    reference.tick(&p, &mut y);
                    assert_eq!(x, y, "effect {effect}, frame {i}");
                }
            }
        }
    }
    #[test]
    #[ignore = "offline comparison against local SHARC FX captures"]
    fn delay_taps() {
        let dir = std::path::PathBuf::from(
            std::env::var("EMBER_LLE").unwrap_or_else(|_| ".".to_string()),
        )
        .join("target/delay_lab");
        let tag = std::env::var("EMBER_DELAY_TAG").unwrap_or_else(|_| "dsp".to_string());
        for job in std::fs::read_to_string(dir.join("jobs.txt"))
            .unwrap()
            .lines()
        {
            let mut fields = job.split_whitespace();
            let name = fields.next().unwrap();
            let cfg: Vec<u32> = fields.map(|s| s.parse().unwrap()).collect();
            let sr = 43402.34375 * cfg[0] as f32;
            let params = Params::new(
                sr,
                cfg[1] as f32 / sr,
                cfg[8] != 0,
                cfg[5] != 0,
                cfg[9] as u8,
                cfg[7] as f32 / 127.,
                cfg[6] as f32 / 127.,
                cfg[4] as u8,
            )
            .for_bus(cfg[0] == 2);
            let source = std::fs::read(dir.join(format!("{name}.input"))).unwrap();
            let mut render = Vec::with_capacity(source.len());
            let mut delay = Delay::new();
            for frame in source.chunks_exact(8) {
                let mut x = [
                    f32::from_le_bytes(frame[..4].try_into().unwrap()),
                    f32::from_le_bytes(frame[4..].try_into().unwrap()),
                ];
                delay.tick(&params, &mut x);
                for v in x {
                    assert!(v.is_finite(), "{name}");
                    render.extend_from_slice(&v.to_le_bytes());
                }
            }
            std::fs::write(dir.join(format!("{name}.{tag}")), render).unwrap();
        }
        let mut sweep = Vec::new();
        for raw in 0..16384 {
            sweep.extend_from_slice(&seconds(raw as f32 / 128., false, 120.).to_le_bytes());
        }
        std::fs::write(dir.join(format!("time.{tag}")), sweep).unwrap();
    }
    #[test]
    fn direction_clock_and_ping() {
        assert!((seconds(127., false, 90.) - 0.020).abs() < 1e-5);
        assert!((seconds(96., false, 90.) - 0.150).abs() < 1e-5);
        assert_eq!(seconds(64., true, 120.), 0.25);
        // At the piano clock the 150 ms setting gives 6510 line frames,
        // plus two for the first output and a further two for the return.
        for (sr, expected) in [
            (44100., [6617, 13236]),
            (48000., [7202, 14406]),
            (96000., [14404, 28812]),
        ] {
            let mut delay = Delay::new();
            let p = Params::new(sr, 0.15, false, true, 0, 1., 0.5, 0);
            let mut hits = [0usize; 2];
            for i in 0..sr as usize / 2 {
                let mut y = [if i == 0 { 1. } else { 0. }; 2];
                delay.tick(&p, &mut y);
                for c in 0..2 {
                    if hits[c] == 0 && y[c].abs() > 0.01 {
                        hits[c] = i
                    }
                }
            }
            assert_eq!(hits, expected);
        }
    }

    #[test]
    fn full_knob_is_monotone_and_fits_the_long_line() {
        let mut last = 1.416;
        for raw in 0..16384 {
            let t = seconds(raw as f32 / 128., false, 120.);
            assert!(t >= 0.020 && t <= last, "{raw} {last} {t}");
            last = t;
        }
        assert!((seconds(1., false, 120.) - 61438. / UNIT_HZ).abs() < 1e-6);
        assert!((seconds(81., false, 120.) - 0.300).abs() < 1e-6);
        for synth in [false, true] {
            let p = Params::new(
                192000.,
                seconds(0., false, 120.),
                false,
                false,
                0,
                1.,
                0.,
                0,
            )
            .for_bus(synth);
            assert!(p.lag + p.ret < (EchoLine::SIZE - 2) as f32);
            let mut line = EchoLine::new();
            line.at = EchoLine::SIZE - 1;
            line.push([1., -1.]);
            assert_eq!(line.tap(1.25), [0.75, -0.75]);
            for _ in 1..p.lag as usize {
                line.push([0., 0.]);
            }
            assert_eq!(line.tap(p.lag), [1., -1.]);
        }
    }

    #[test]
    fn ping_returns_at_unity_even_at_zero_feedback() {
        for (rate, left, right) in [(1, 0.19745, 0.13556), (2, 0.11349, 0.04695)] {
            let sr = UNIT_HZ * rate as f32;
            let p = Params::new(sr, 0.020, false, true, 0, 64. / 127., 0., 0).for_bus(rate == 2);
            let mut d = Delay::new();
            let first = 870 * rate;
            let second = 2 * first + 2;
            for n in 0..=second {
                let mut z = [
                    if n == 0 { 0.6 } else { 0. },
                    if n == 139 * rate { -0.4 } else { 0. },
                ];
                d.tick(&p, &mut z);
                if n == first {
                    assert!((z[0] - left).abs() < 0.0001);
                }
                if n > 139 * rate && n < second {
                    assert_eq!(z[1], 0.);
                }
                if n == second {
                    assert!((z[1] - right).abs() < 0.0001);
                }
            }
        }
    }

    #[test]
    fn flam_uses_the_measured_channel_and_zero_mix_is_dry() {
        for (synth, rate) in [(false, 1), (true, 2)] {
            let sr = UNIT_HZ * rate as f32;
            let mut d = Delay::new();
            for (typ, words) in [(8, 1796), (9, 3592)] {
                d.reset();
                let p = Params::new(sr, 0.150, false, false, typ, 64. / 127., 0., 0).for_bus(synth);
                let lag = words * rate - 2;
                for n in 0..=lag {
                    let mut z = [if n == 0 { 0.5 } else { 0. }; 2];
                    d.tick(&p, &mut z);
                    assert_eq!(
                        z,
                        [
                            if n == lag { 0.5 } else { 0. },
                            if n == 0 { 0.5 } else { 0. }
                        ]
                    );
                }
            }
            for typ in 0..12 {
                d.reset();
                let p = Params::new(sr, 0.020, false, false, typ, 0., 0.7, 1).for_bus(synth);
                let mut z = [0.75, -0.5];
                d.tick(&p, &mut z);
                assert_eq!(z, [0.75, -0.5]);
            }
        }
    }

    #[test]
    fn live_gains_move_by_one_control_step_and_glide_converges() {
        let mut d = Delay::new();
        let mut zero = [0.; 2];
        let a = Params::new(192000., 0.020, false, false, 0, 0., 0., 0);
        let b = Params::new(192000., 1.4, true, true, 0, 1., 1., 3);
        for _ in 0..a.call {
            d.tick(&a, &mut zero);
        }
        d.tick(&b, &mut zero);
        assert!((d.controls.color - b.motion).abs() < 1e-6);
        assert!((d.controls.dry - 1.).abs() < 0.02);
        assert!(d.lag > a.lag as f64 && d.lag < b.lag as f64);
        for _ in 0..384000 {
            d.tick(&b, &mut zero);
        }
        assert!((d.lag - b.lag as f64).abs() < 0.005);
        assert_eq!(zero, [0.; 2]);
    }

    #[test]
    fn maximum_feedback_is_bounded_and_reset_clears_the_line() {
        let mut d = Delay::new();
        for (sr, synth, analog, mode) in [
            (44100., false, false, 0),
            (48000., true, true, 1),
            (96000., false, true, 2),
            (192000., true, false, 3),
        ] {
            d.reset();
            let p = Params::new(sr, 0.020, analog, true, 0, 1., 1., mode).for_bus(synth);
            for n in 0..sr as usize * 2 {
                let mut z = if n < 1000 {
                    [0.55 * (n as f32 * 0.125).sin(), 0.05]
                } else {
                    [0.; 2]
                };
                d.tick(&p, &mut z);
                assert!(z.iter().all(|v| v.is_finite() && v.abs() < 4.1));
            }
            d.reset();
            for _ in 0..(sr * 0.05) as usize {
                let mut z = [0.; 2];
                d.tick(&p, &mut z);
                assert_eq!(z, [0., 0.]);
            }
        }
    }
}
