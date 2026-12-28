//! Sample Synth. SY reads the compressed recording at its native clock,
//! PNO2 applies the instrument's velocity response and doubles the rate.
//! The MIDI/host boundary uses the same converter as the oscillator sources.
use super::{artist, nsmp::Zone, vibrato, Engine, Sample, Voice};
use std::sync::OnceLock;

const SY: f64 = 43402.34375;
const CLOCK: f64 = SY * 0.5;
const PHASES: usize = 256;
type Bank = Vec<[f32; 12]>;

fn bessel0(x: f64) -> f64 {
    let mut y = 1.;
    let mut term = 1.;
    for n in 1..24 {
        term *= (x / (2. * n as f64)).powi(2);
        y += term;
    }
    y
}

fn kernels() -> &'static [Bank; 6] {
    static TABLE: OnceLock<[Bank; 6]> = OnceLock::new();
    TABLE.get_or_init(|| {
        let norm = bessel0(8.5).recip();
        [1.1, 1.05, 1., 0.96, 0.925, 0.895].map(|cut| {
            (0..PHASES)
                .map(|p| {
                    std::array::from_fn(|i| {
                        let t = i as f64 - 5. - p as f64 / PHASES as f64;
                        let x = t * std::f64::consts::PI * cut;
                        let sinc = if x == 0. { 1. } else { x.sin() / x };
                        let window = bessel0(8.5 * (1. - (t / 6.).powi(2)).sqrt());
                        (sinc * window * norm) as f32
                    })
                })
                .collect()
        })
    })
}

fn pitch(key: u8) -> f64 {
    440. / CLOCK * ((key as f64 - 69.) / 12.).exp2()
}

fn zone_word(z: &Zone, detune: f64) -> f64 {
    let tune = (3072. * (z.rate / SY).log2()).trunc() / 256.;
    let freq = pitch(z.root) * (-tune / 12.).exp2() / detune;
    (freq * 8388608.).floor().max(1.) / 8388608.
}

fn step(pitch: f64, zone: f64) -> f64 {
    // The note frequency has 12 significant bits and a minimum unit of 2^-17.
    let raw = (pitch * 131072.).clamp(1., 1048576.);
    let shift = ((raw.to_bits() >> 52) as i32 - 1023 - 11).max(0);
    let quantum = (1 << shift) as f64;
    let word = (raw / quantum).round() * quantum;
    (word * 128. / zone).trunc().min(67108863.) / 16777216.
}

#[derive(Clone, Default)]
struct Reader {
    zone: f64,
    position: f64,
    next: usize,
    index: usize,
    offset: usize,
    history: [[f32; 2]; 16],
    gain: f32,
    phase: u64,
    fast: bool,
    tail: u16,
    decaying: bool,
    band: usize,
}

impl Reader {
    fn new(z: &Zone, detune: f64, fast: bool, key: u8, level: u32) -> Self {
        let offset = if fast { z.alternate } else { 0 };
        Self {
            zone: zone_word(z, detune),
            position: 2.5,
            index: offset,
            offset,
            gain: ((u64::from(z.mantissa) * u64::from(level)) >> 20) as f32 * z.unit,
            fast,
            band: (key as usize / 12).saturating_sub(3).min(5),
            ..Default::default()
        }
    }

    fn frame(&mut self, s: &Sample, z: &Zone, one_shot: bool, step: f64) -> [f32; 2] {
        let base = self.position as usize;
        let phase = ((self.position - base as f64) * PHASES as f64) as usize;
        let ch = z.channels;
        let looped = s.end > 0 && !one_shot;
        // Pre-emphasis lives in source time. Adjacent read heads can reuse
        // taps, skip samples or cross the loop, without filtering PCM twice.
        while self.next <= base + 6 {
            if looped && self.index == s.end {
                self.index = s.start;
            }
            let mut p = [0.; 2];
            let j = self.index * ch;
            if j < s.data.len() {
                p = [s.data[j] as f32, s.data[j + ch - 1] as f32];
            }
            let prev = self.history[self.next.wrapping_sub(1) & 15];
            for i in 0..2 {
                p[i] += z.pole * (prev[i] - p[i]);
            }
            self.history[self.next & 15] = p;
            self.next += 1;
            self.index += 1;
        }
        let row = &kernels()[self.band][phase];
        let mut pair = [0.; 2];
        for (t, c) in row.iter().enumerate() {
            let [l, r] = self.history[(base + t).wrapping_sub(5) & 15];
            pair[0] += c * l;
            pair[1] += c * r;
        }
        let tick = self.phase / 2;
        let mut scale = self.gain;
        if self.fast && tick < 22 {
            scale *= 1.
                - (1. - (tick + 1) as f32 / (CLOCK as f32 * 0.001))
                    .max(0.)
                    .powi(2);
        }
        if looped && z.sustain < 1. && self.phase & 1 == 1 {
            // SY starts the tail as its source buffer reaches the loop
            // marker, ahead of the audible wrap. The first change was on
            // pass 1 mod 4 in the observed single-head traces.
            if self.phase % 8 == 3 && self.offset + base + 72 >= s.start {
                self.decaying = true;
            }
            if self.decaying {
                // Round to a 32-bit significand, then truncate to 24 bits
                // on write-back. This matters over thousands of passes.
                let y = self.gain as f64 * z.sustain as f64;
                self.gain = f64::from_bits((y.to_bits() + (1 << 20)) & !((1 << 29) - 1)) as f32;
            }
        }
        if !looped {
            let left = (s.data.len() / ch) as f64 - self.offset as f64 - self.position;
            // The plug-in's optional One Shot override can cut a sustain
            // loop at a non-zero sample. Keep its original 25 ms exit.
            if one_shot && s.end > 0 {
                scale *= (left / (0.025 * SY * step).max(1.)).clamp(0., 1.) as f32;
            }
            if left < -6. {
                self.tail = self.tail.saturating_add(1);
            }
        }
        self.phase += 1;
        self.position += step;
        [pair[0] * scale, pair[1] * scale]
    }
}

// Rational model of the measured two output phases, estimated jointly
// from transparent mono and stereo instruments. Use f64 for the feedback.
#[derive(Clone, Default)]
struct Doubler {
    delay: [f64; 6],
    bright: [f64; 6],
}
impl Doubler {
    fn process(&mut self, mut x: f64, bright: bool, channel: usize) -> [f32; 2] {
        // Keep the colour filter warm across live edits. Even with mono
        // recordings Bright introduces a consistent 0.2 dB L/R difference.
        let b = &mut self.bright;
        b.rotate_right(1);
        b[0] = x + 1.924728719309437 * b[1] - 0.261271944940465 * b[2] - 1.219392003157754 * b[3]
            + 0.513686895574517 * b[4]
            + 0.042227148116601 * b[5];
        if bright {
            x = (2.334915248487508 * b[0] - 5.381790615726916 * b[1]
                + 2.249106853071547 * b[2]
                + 2.647137523064809 * b[3]
                - 2.183299805220219 * b[4]
                + 0.333937680308986 * b[5])
                * [1.01157945426, 0.98855309466][channel];
        }
        let b = &mut self.delay;
        b.rotate_right(1);
        b[0] = x - 2.09622666 * b[1] - 1.5444633 * b[2] - 0.438936952 * b[3] - 0.029918645 * b[4]
            + 0.002157075 * b[5];
        [
            (0.039579748 * b[0]
                + 0.462571064 * b[1]
                + 1.11747941 * b[2]
                + 0.937845597 * b[3]
                + 0.253197370 * b[4]
                - 0.000116800 * b[5]) as f32,
            (0.177629005 * b[0]
                + 0.830113287 * b[1]
                + 1.16142475 * b[2]
                + 0.576030883 * b[3]
                + 0.063662217 * b[4]
                - 0.007198534 * b[5]) as f32,
        ]
    }
}

// In sustained zones the style may move the source pitch, level and a
// single low-pass pole together. The clock starts before the loop marker.
// Only crossings after the reader has reached that marker draw a target.
#[derive(Clone, Default)]
struct LoopMotion {
    increment: u32,
    phase: u32,
    seed: u32,
    enabled: bool,
    from: f32,
    to: f32,
    pitch_depth: f32,
    gain_depth: f32,
    pole_depth: f32,
    pitch: f32,
    pending: f32,
    gain: f32,
    pole: f32,
    history: [f32; 2],
}

impl LoopMotion {
    fn advance(&mut self) {
        // Both source frames in this tick read the previous pitch control.
        self.pitch = self.pending;
        self.seed = self.seed.wrapping_mul(0x0bb38435).wrapping_add(0x3619636b);
        let old = self.phase;
        self.phase = self.phase.wrapping_add(self.increment);
        if self.enabled && old < 0x80000000 && self.phase >= 0x80000000 {
            self.from = self.to;
            self.to = self.seed as i32 as f32 / 2147483648.;
        }
        // Hold the old value during the negative half-cycle, then ramp.
        let t = (self.phase as i32).max(0) as f32 / 2147483648.;
        let value = self.from + t * (self.to - self.from);
        self.pending = self.pitch_depth * value;
        self.gain = 1. + self.gain_depth * value;
        self.pole = self.pole_depth * value.max(0.);
    }

    fn process(&mut self, pair: [f32; 2]) -> [f32; 2] {
        std::array::from_fn(|i| {
            self.history[i] = pair[i] + self.pole * (self.history[i] - pair[i]);
            self.gain * self.history[i]
        })
    }
}

#[derive(Clone, Default)]
struct State {
    reader: Reader,
    tuning: (i8, f64),
    converter: artist::Converter,
    up: [Doubler; 2],
    next: Option<[f32; 2]>,
    delay: u8,
    filter: Response,
    motion: Option<LoopMotion>,
    attack: Option<([u8; 3], u32, artist::Adr)>,
}

#[derive(Clone)]
pub(super) struct Player {
    states: Vec<State>,
    style: Style,
    levels: [u32; 128],
    same_recording: bool,
    pub amp: [u8; 3],
    pub bright: bool,
    pub fine: i8,
    pub coarse: i8,
}

impl Player {
    pub(super) fn new(style: &[u8], levels: [u32; 128], same_recording: bool, n: usize) -> Self {
        kernels();
        artist::Converter::prepare();
        Self {
            states: vec![State::default(); n],
            style: Style::new(style),
            levels,
            same_recording,
            amp: [0, 127, 0],
            bright: false,
            fine: 0,
            coarse: 0,
        }
    }

    pub(super) fn inherit(&mut self, prior: &mut Self) {
        // Voice indices migrate on the audio thread. Keep each reader,
        // partial pair, converter and filter together, without allocating.
        std::mem::swap(&mut self.states, &mut prior.states);
    }

    pub(super) fn start(
        &mut self,
        voices: &mut [Voice],
        s: &Sample,
        sr: f64,
        mode: u8,
        id: usize,
        key: u8,
        vel: u8,
        channel: u8,
        gain: f32,
        pan: [f32; 2],
        ratio: f64,
        layer: usize,
        source_key: u8,
        unison: u8,
    ) {
        let Some(z) = &s.zone else { return };
        let (i, v) = voices
            .iter_mut()
            .enumerate()
            .min_by(|(_, a), (_, b)| a.level.total_cmp(&b.level))
            .unwrap();
        // Fine tune alters the recording's reference word. Applying it
        // to the quantized key frequency causes a velocity-independent beat.
        let detune = ratio * (self.fine as f64 / 1200.).exp2();
        let reader = Reader::new(
            z,
            detune,
            mode >= 2 && self.style.fast,
            key,
            self.levels[source_key as usize],
        );
        let gain = if self.same_recording && unison == 0 {
            1.3 * gain
        } else {
            gain
        };
        *v = Voice {
            id,
            key,
            vel,
            channel,
            gain,
            pan,
            held: true,
            pos: reader.offset as f64,
            step: step(pitch(key), reader.zone) * SY / sr,
            ramp: 1.,
            level: 1.,
            fade: 1.,
            decay: 1.,
            intro_decay: 1.,
            ..Default::default()
        };
        self.states[i] = State {
            reader,
            tuning: (self.fine, ratio),
            // SY starts adjacent recordings at different source phases.
            delay: [0, 4, 10][layer],
            filter: self.style.response(key, vel, mode & 1 != 0, self.coarse),
            motion: if s.end > 0 {
                self.style.motion(key, self.coarse)
            } else {
                None
            },
            ..Default::default()
        };
    }
}

impl Engine {
    pub(super) fn render_samples(
        &mut self,
        l: &mut [f32],
        r: &mut [f32],
        vibrato: Option<&vibrato::Block>,
        filter: Option<artist::filter::Sweep>,
        modulation: Option<(&[f32], &[f32])>,
    ) {
        l.fill(0.);
        r.fill(0.);
        let player = self.sample_player.as_mut().unwrap();
        let sr = self.sr as f32;
        for (v, state) in self.voices.iter_mut().zip(&mut player.states) {
            if v.level <= 0. {
                continue;
            }
            let s = &self.samples[v.id];
            let z = s.zone.as_ref().unwrap();
            if state.tuning.0 != player.fine {
                state.tuning.0 = player.fine;
                let detune = state.tuning.1 * (player.fine as f64 / 1200.).exp2();
                state.reader.zone = zone_word(z, detune);
            }
            let sweep = filter.map(|p| p.note(v.key, artist::velocity::envelope(v.vel)));
            let velocity = self
                .synth_adr
                .map_or(1., |(_, setting)| artist::velocity::amp(setting, v.vel));
            let mut adr = self.synth_adr.map(|(params, _)| params);
            if adr.is_some() && self.mode & 1 == 0 && player.style.attack.is_some() {
                // Legato and live edits can change the effective attack
                // while the three panel controls remain unchanged.
                let [a, d, r] = player.amp;
                let value = player.style.attack_knob(v.key, v.vel, player.coarse, a);
                let knobs = [value, d, r];
                if state.attack.as_ref().map(|a| (a.0, a.1)) != Some((knobs, sr.to_bits())) {
                    state.attack = Some((knobs, sr.to_bits(), artist::Adr::amp(value, d, r, sr)));
                }
                adr = state.attack.map(|a| a.2);
            }
            let base = pitch(v.key) * self.pitch_ratio;
            let gated = v.held || v.pedal;
            let skip = usize::from(v.wait).min(l.len());
            v.wait -= skip as u16;
            for i in skip..l.len() {
                if v.level < 0.00001 || state.reader.tail > 128 || state.reader.gain < 1e-12 {
                    v.level = 0.;
                    break;
                }
                if let Some(params) = &adr {
                    v.ramp = v.envelope.tick(params, gated);
                    if v.envelope.finished() {
                        v.level = 0.;
                        break;
                    }
                }
                let bend = vibrato.map_or(1., |b| b.ratio(i, &mut v.vib_frames) as f64);
                let pitch =
                    base * bend * modulation.map_or(1., |(p, _)| (p[i] as f64 / 12.).exp2());
                let inc = step(pitch, state.reader.zone);
                let pair = state.converter.render(sr, true, || {
                    if let Some(second) = state.next.take() {
                        return second;
                    }
                    if state.delay > 0 {
                        state.delay -= 1;
                        state.next = Some([0.; 2]);
                        return [0.; 2];
                    }
                    let reader = &mut state.reader;
                    let x = if let Some(motion) = &mut state.motion {
                        if reader.phase & 1 == 0 {
                            if !self.one_shot
                                && s.end > 0
                                && reader.phase % 8 == 4
                                && reader.offset + reader.position as usize + 72 >= s.start
                            {
                                motion.enabled = true;
                            }
                            motion.advance();
                        }
                        let speed = if motion.pitch == 0. {
                            inc
                        } else {
                            step(pitch * (1. + motion.pitch as f64), reader.zone)
                        };
                        motion.process(reader.frame(s, z, self.one_shot, speed))
                    } else {
                        reader.frame(s, z, self.one_shot, inc)
                    };
                    let [l, r] = state.filter.process(x);
                    let [a, b] = state.up[0].process(l, player.bright, 0);
                    let [c, d] = state.up[1].process(r, player.bright, 1);
                    state.next = Some([b, d]);
                    [a, c]
                });
                let scale = v.gain / artist::filter::VOICE_SCALE;
                let mut frame = [pair[0] * v.pan[0] * scale, pair[1] * v.pan[1] * scale];
                let amp = velocity * v.level * v.ramp;
                if let Some(p) = &sweep {
                    v.filter.process(
                        p,
                        gated,
                        modulation.map_or(0., |(_, cut)| cut[i]),
                        amp,
                        &mut frame,
                    );
                } else {
                    frame[0] *= amp;
                    frame[1] *= amp;
                }
                if v.lane != 2 {
                    l[i] += frame[0];
                }
                if v.lane != 1 {
                    r[i] += frame[1];
                }
                v.level *= v.fade;
                v.pos += inc * SY / self.sr;
                if !self.one_shot && s.end > 0 && v.pos >= s.end as f64 {
                    v.wrapped = true;
                    v.pos = s.start as f64 + (v.pos - s.end as f64) % (s.end - s.start) as f64;
                }
            }
        }
    }
}

#[derive(Clone, Default)]
struct Style {
    fast: bool,
    mode: u8,
    eq: u8,
    cut: [f64; 3],
    attack: Option<[f64; 3]>,
    invert: bool,
    motion: Option<[u8; 4]>,
    motion_filter: [f64; 3],
    freq: [f64; 3],
    low: [f64; 3],
    high: [f64; 3],
}
fn curve(a: [f64; 3], key: f64) -> f64 {
    let slope = if key < 64. { a[1] - a[0] } else { a[2] - a[1] };
    a[1] + slope * (key - 64.) / 24.
}

fn cutoff(n: f64) -> f64 {
    let w = std::f64::consts::PI * 440. * ((n.min(116.) - 60.) / 12.).exp2() / CLOCK;
    let t = 1. - w.cos();
    let c = (t * t + 2. * t).sqrt() - t;
    c + (n - 116.).max(0.) * (1. - c) / 12.
}

impl Style {
    fn new(data: &[u8]) -> Self {
        if data.len() < 92 {
            return Self {
                cut: [127.; 3],
                fast: true,
                mode: 6,
                ..Default::default()
            };
        }
        let read = |i: usize| i32::from_be_bytes(data[i..i + 4].try_into().unwrap()) as f64;
        Self {
            fast: data[1] != 1,
            mode: data[4],
            eq: data[89].min(2),
            invert: data[10] != 0,
            motion: (data[31] != 0 && data[32] != 0)
                .then(|| [32, 33, 34, 38].map(|i| data[i].min(127))),
            motion_filter: std::array::from_fn(|i| data[22 + i] as f64),
            cut: std::array::from_fn(|i| data[85 + i] as f64),
            attack: (data[88] == 1).then(|| std::array::from_fn(|i| data[82 + i] as f64)),
            freq: std::array::from_fn(|i| read(43 + 12 * i).clamp(65., 8000.).ln()),
            low: std::array::from_fn(|i| read(47 + 12 * i) / 10.),
            high: std::array::from_fn(|i| read(51 + 12 * i) / 10.),
        }
    }

    fn motion(&self, key: u8, coarse: i8) -> Option<LoopMotion> {
        let [rate, depth, level, colour] = self.motion?;
        let key = (key as f64 + 4. + coarse as f64).clamp(0., 127.);
        let note = key - 13. + 72. / 127. * curve(self.motion_filter, key);
        let pole = (1. - cutoff(note.clamp(0., 128.))).clamp(0., 1.);
        let mut m = LoopMotion {
            increment: ((rate as u32) << 16) + 1937,
            seed: 0x709af874,
            pitch_depth: 0.000113869595 * depth as f32 * if self.invert { -1. } else { 1. },
            gain_depth: level as f32 * (0.1 / 127.),
            pole_depth: colour as f32 * (pole as f32 / 127.),
            ..Default::default()
        };
        // The first audible pair uses the twelfth control update.
        for _ in 0..11 {
            m.advance();
        }
        Some(m)
    }

    fn attack_knob(&self, key: u8, vel: u8, coarse: i8, panel: u8) -> u8 {
        let Some(points) = self.attack else {
            return panel;
        };
        let key = (key as f64 + 4. + coarse as f64).clamp(0., 127.);
        let soft = curve(points, key).floor().clamp(panel as f64, 127.);
        let weight = artist::velocity::envelope(vel) as f64;
        (soft + weight * (panel as f64 - soft)) as u8
    }

    fn response(&self, key: u8, vel: u8, fixed: bool, coarse: i8) -> Response {
        let key = (key as f64 + 4. + coarse as f64).clamp(0., 127.);
        let w = if fixed {
            1.
        } else {
            artist::velocity::envelope(vel) as f64
        };
        let base = curve(self.cut, key).floor().clamp(0., 127.);
        let n = (base + (128. - base) * w).floor().min(127.);
        let pole = cutoff(n);
        // STY byte 4 selects the circuit. The same key/velocity curve can
        // feed the two integrators, zero to two prefilter poles or neither.
        let mut out = Response {
            c: if matches!(self.mode, 0 | 2 | 4 | 5) {
                pole
            } else {
                1.
            },
            d: if matches!(self.mode, 0 | 4) { pole } else { 1. },
            ..Default::default()
        };
        if self.mode <= 1 {
            out.low = true;
            out.k = pole;
            out.l = pole - 2.;
        } else if matches!(self.mode, 3..=5) {
            let level = |a| {
                let db = curve(a, key.clamp(40., 88.)).clamp(-20., 20.);
                let x = (db + 20.) * 127. / 40.;
                let sample = |i: f64| 10f64.powf((40. * i / 127. - 20.) / 20.);
                let a = sample(x.floor());
                let b = sample(x.ceil());
                let y = (a + (b - a) * x.fract()) as f32;
                y.to_bits() & !4095
            };
            let min = level(self.low);
            let max = level(self.high);
            let gain = f32::from_bits((min as f64 + (max as f64 - min as f64) * w) as u32) as f64;
            let hz = curve(self.freq, key).exp().clamp(65., 8000.);
            let x = hz / 8000.;
            let j = if gain < 1. { 3 } else { 0 };
            let model = &BAND[self.eq as usize];
            let poly = |i: usize| model[j + i].iter().rev().fold(0., |y, a| y * x + a);
            out.k = x * poly(0);
            out.l = poly(1);
            out.r = poly(2) * (gain - 1.);
        }
        out
    }
}

// Smooth fits to 49 synthetic, log-spaced STY frequencies per bandwidth.
// Rows describe k/x, damping, band gain for boosts, then for cuts.
// x=f/8 kHz. These are regressions, not a firmware lookup table.
#[rustfmt::skip]
const BAND:[[[f64;6];6];3]=[
    [
        [1.1594734, -0.2628878, 0.1062239, -0.1889638, 0.0634814, 0.0267434],
        [-0.6871056, 0.1177556, 0.0420147, -0.1337809, 0.0726896, -0.0028744],
        [0.6791240, -0.1165587, -0.1261237, 0.1019802, -0.0150998, -0.0217333],
        [1.1575201, -2.2404305, 4.9931158, -7.5471642, 6.1435636, -1.9936708],
        [-3.8211065, 7.1816228, -15.1820765, 22.0089083, -17.3035147, 5.4646925],
        [3.8127329, -7.1676247, 15.0797496, -21.9223812, 17.2477141, -5.4498514],
    ],
    [
        [1.1578943, -0.1269067, 0.0826445, -0.4178200, 0.4607013, -0.1638554],
        [-0.3440101, 0.0303758, 0.0255210, -0.1400601, 0.1614953, -0.0614419],
        [0.3496541, -0.0325209, -0.0701120, 0.1289081, -0.1489715, 0.0571278],
        [1.1577313, -1.1991966, 1.7543948, -2.3092735, 1.8928253, -0.6426364],
        [-1.9603957, 1.9899375, -2.4142395, 2.1053064, -0.9455224, 0.1435840],
        [1.9657690, -1.9942362, 2.3609521, -2.0480033, 0.8943168, -0.1266894],
    ],
    [
        [1.1581086, -0.0642288, 0.0308894, -0.2386096, 0.1998420, -0.0454782],
        [-0.1719587, 0.0079819, 0.0025279, -0.0357714, 0.0354449, -0.0113192],
        [0.1818370, -0.0090976, -0.0343596, 0.0527914, -0.0546320, 0.0185309],
        [1.1581370, -0.6297440, 0.5528018, -0.6795566, 0.6014801, -0.2156644],
        [-1.0128444, 0.5453938, -0.2875120, -0.0095868, 0.1719409, -0.0809543],
        [1.0224787, -0.5503653, 0.2590239, 0.0369776, -0.1998774, 0.0915364],
    ],
];

#[derive(Clone, Default)]
struct Response {
    c: f64,
    d: f64,
    k: f64,
    l: f64,
    low: bool,
    r: f64,
    state: [[f64; 4]; 2],
}

impl Response {
    fn process(&mut self, pair: [f32; 2]) -> [f64; 2] {
        std::array::from_fn(|i| {
            let [a, b, lp, bp] = &mut self.state[i];
            *a += self.c * (pair[i] as f64 - *a);
            *b += self.d * (*a - *b);
            *bp += self.k * (*b - *lp + self.l * *bp);
            let y = if self.low { *lp } else { *b + self.r * *bp };
            *lp += self.k * *bp;
            y
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use drawbar_format::formats::nsmp::zone::VelocityWindow;

    fn tone() -> Sample {
        let data: Vec<_> = (0..256)
            .flat_map(|i| [i * 97 - 12000, 9000 - i * 47])
            .collect();
        Sample {
            data: std::sync::Arc::new(data),
            start: 144,
            end: 256,
            decay: 0.,
            peak: 1.,
            threshold: 0,
            layer: 0,
            ladder: [0.; drawbar_format::formats::npno::DECAYS],
            zone: Some(Zone {
                root: 69,
                rate: SY,
                channels: 2,
                velocity: VelocityWindow::FULL,
                alternate: 42,
                mantissa: 1 << 20,
                unit: 1. / 524288.,
                pole: 0.5725,
                sustain: 1.,
            }),
        }
    }

    #[test]
    fn frequency_words_and_step_limit() {
        let s = tone();
        let zone = zone_word(s.zone.as_ref().unwrap(), 1.);
        assert_eq!(zone * 8388608., 170082.);
        for (key, expected) in [(69, 16780175), (81, 33560350), (96, 67108863)] {
            assert_eq!((step(pitch(key), zone) * 16777216.) as u32, expected);
        }
    }

    #[test]
    fn style_attack_uses_key_velocity_and_panel_floor() {
        let mut data = [0u8; 92];
        data[82..85].fill(31);
        assert_eq!(Style::new(&data).attack_knob(60, 32, 0, 9), 9);
        data[88] = 1;
        let style = Style::new(&data);
        // Four single-control sweeps of a soft brass note.
        assert_eq!(
            [0, 9, 25, 62].map(|n| style.attack_knob(60, 32, 0, n)),
            [29, 29, 30, 62]
        );
        assert_eq!(style.attack_knob(60, 127, 0, 0), 0);
        data[82..85].copy_from_slice(&[4, 16, 28]);
        let style = Style::new(&data);
        assert_eq!(style.attack_knob(60, 1, -12, 0), 10);
        assert_eq!(style.attack_knob(60, 1, 12, 0), 22);
    }

    #[test]
    fn all_style_paths_have_stable_independent_channels() {
        let mut style = Style {
            cut: [73.; 3],
            low: [-12.; 3],
            high: [12.; 3],
            freq: [1500_f64.ln(); 3],
            ..Default::default()
        };
        for mode in 0..=7 {
            style.mode = mode;
            for eq in 0..=2 {
                style.eq = eq;
                for vel in [1, 127] {
                    let mut filter = style.response(60, vel, false, 0);
                    assert_eq!(filter.low, mode < 2);
                    assert_eq!(filter.c < 1., matches!(mode, 0 | 2 | 4 | 5));
                    assert_eq!(filter.d < 1., matches!(mode, 0 | 4));
                    assert_eq!(filter.r != 0., matches!(mode, 3..=5));
                    let mut total = 0.;
                    for i in 0..2048 {
                        let x = f32::from(i == 0);
                        let [y, z] = filter.process([x, 0.]);
                        assert_eq!(z, 0.);
                        if mode >= 6 {
                            assert_eq!(y, x as f64);
                        }
                        total += y;
                    }
                    assert!(
                        (total - 1.).abs() < 1e-8,
                        "mode {mode} eq {eq} vel {vel}: {total}"
                    );
                }
            }
        }
    }

    #[test]
    fn bright_preserves_warm_state_and_stereo_difference() {
        let mut filters = [Doubler::default(), Doubler::default()];
        let mut last = [[0.; 2]; 2];
        for n in 0..12000 {
            for ch in 0..2 {
                last[ch] = filters[ch].process(1., n >= 11000, ch);
                // Allow the downstream two-phase stage to settle after
                // switching. A cold Bright stage would still be ringing.
                if n >= 11100 {
                    assert!(last[ch].iter().all(|v| (0.175..0.183).contains(v)));
                }
            }
        }
        for phase in 0..2 {
            let db = 20. * (last[0][phase] / last[1][phase]).log10();
            assert!((db - 0.2).abs() < 1e-4);
        }
    }

    #[test]
    fn loop_motion_waits_for_a_crossing_and_delays_pitch_one_tick() {
        let mut data = [0; 92];
        data[22..25].copy_from_slice(&[82, 56, 34]);
        data[32] = 25;
        data[33] = 10;
        data[38] = 51;
        assert!(Style::new(&data).motion(106, 0).is_none());
        data[31] = 127;
        let mut m = Style::new(&data).motion(106, 0).unwrap();
        assert_eq!(m.increment, 1640337);
        for tick in 1100..=12871 {
            m.enabled = tick >= 7738;
            let previous = m.pending;
            m.advance();
            assert_eq!(m.pitch, previous);
            assert_eq!(m.gain, 1.);
            if tick < 10253 {
                assert_eq!(m.to, 0.);
            } else if tick < 12871 {
                assert!((m.to - 0.163588).abs() < 1e-7);
            }
            if tick < 11562 {
                assert_eq!(m.pole, 0.);
            } else {
                assert!(m.pole > 0.);
            }
        }
        assert!((m.pending - 0.000186277).abs() < 1e-9);
        assert!((m.pole - 0.0294503).abs() < 2e-6);
    }

    #[test]
    fn loop_motion_changes_polarity_but_only_positive_values_darken_the_tone() {
        let mut data = [0; 92];
        data[10] = 127;
        data[22..25].copy_from_slice(&[100, 78, 44]);
        data[31..35].copy_from_slice(&[127, 83, 15, 13]);
        data[38] = 51;
        let mut m = Style::new(&data).motion(104, 0).unwrap();
        for tick in 1100..=5430 {
            m.enabled = tick >= 4002;
            m.advance();
        }
        assert!((m.gain - 1.0079391).abs() < 1e-6);
        assert!((m.pending + 0.00132474).abs() < 1e-8);
        assert!((m.pole - 0.1451734).abs() < 1e-5);
        let [x, y] = m.process([1., 0.]);
        assert!((x - (1. - m.pole) * m.gain).abs() < 1e-6);
        assert_eq!(y, 0.);
        for _ in 5430..6220 {
            m.advance();
        }
        assert!((m.gain - 0.99214746).abs() < 1e-6);
        assert!(m.pending > 0.);
        assert_eq!(m.pole, 0.);
        assert_eq!(m.process([0., 1.]), [0., m.gain]);
        data[32] = 0;
        assert!(Style::new(&data).motion(104, 0).is_none());
    }

    #[test]
    fn loop_decay_starts_on_control_pass_and_keeps_gain_precision() {
        let mut s = tone();
        let z = s.zone.as_mut().unwrap();
        z.sustain = f32::from_bits(3212834840).abs();
        let z = s.zone.as_ref().unwrap();
        let mut head = Reader::new(z, 1., false, 69, 3);
        assert_eq!(head.gain, 3. / 524288.);
        // A captured scalar transition, independent of the recording.
        let gain = f32::from_bits(1104255296) / 524288.;
        head.gain = gain;
        for _ in 0..75 {
            head.frame(&s, z, false, 1.);
        }
        assert_eq!(head.gain, gain);
        for _ in 0..19999 {
            head.frame(&s, z, false, 1.);
        }
        assert_eq!(head.gain * 524288., f32::from_bits(1090176946));
    }

    #[test]
    fn held_sample_survives_irregular_blocks_and_live_edits() {
        let mut e = Engine::empty(1);
        e.samples.push(tone());
        e.keys[69] = (69, 1.);
        e.map[69 * 3].push(0);
        e.mode = 2;
        let mut data = [0u8; 92];
        data[4] = 6;
        data[31..35].copy_from_slice(&[127, 127, 15, 25]);
        data[38] = 51;
        data[82..85].copy_from_slice(&[4, 16, 28]);
        data[88] = 1;
        for sr in [44100., 48000., 96000.] {
            e.sr = sr;
            e.event(129, 0);
            e.synth_adr = Some((artist::Adr::amp(0, 127, 0, sr as f32), 0));
            e.sample_player = Some(Box::new(Player::new(&data, [1; 128], true, e.voices.len())));
            e.event(69, 32);
            assert_eq!(e.voices[0].gain, 1.3);
            assert_eq!(e.voices[0].pos, 42.);
            let mut whole = e.clone();
            let (mut a, mut b) = ([0.; 4096], [0.; 4096]);
            let (mut l, mut r) = ([0.; 4096], [0.; 4096]);
            whole.render(&mut a, &mut b);
            let mut from = 0;
            for to in [1, 4, 11, 96, 191, 329, 673, 1024, 1217, 2553, 4096] {
                e.render(&mut l[from..to], &mut r[from..to]);
                let mut next = Player::new(&data, [1; 128], true, e.voices.len());
                next.inherit(e.sample_player.as_mut().unwrap());
                e.sample_player = Some(Box::new(next));
                from = to;
            }
            assert_eq!((a, b), (l, r));
            assert_ne!(l, r);
            let player = e.sample_player.as_mut().unwrap();
            assert_ne!(player.states[0].motion.as_ref().unwrap().pending, 0.);
            let previous = player.states[0].attack.unwrap().0;
            player.coarse = -12;
            e.render(&mut l, &mut r);
            let updated = e.sample_player.as_ref().unwrap().states[0]
                .attack
                .unwrap()
                .0;
            assert!(updated[0] < previous[0]);
        }
    }
}
