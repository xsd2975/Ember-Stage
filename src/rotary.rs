//! One cabinet per Program, fed by the post-fader layer sends.
//! Signal paths and verification are described in Rotary-calibration.md.
use super::{delayed, Tab, N, TAU};
use std::sync::Arc;

#[cfg(test)]
#[path = "../rotary_probe.rs"]
mod probe;

const CLOCK: f64 = 43402.34375;
const TAPS: usize = 402;
const LEN: usize = 512;
const POLE: f64 = 0.99078_f32 as f64;

type Weights = [f64; 5];
type Stereo = [f32; 2];

struct Response {
    fir: [f32; TAPS],
    filters: [Weights; 4],
    gain: f64,
    delay: usize,
}

fn verified(image: &[u8], at: usize, n: usize, check: u32) -> Option<&[u8]> {
    let bytes = image.get(at..at + n * 4)?;
    let signature = bytes.iter().fold(0x811c9dc5u32, |v, b| {
        (v ^ *b as u32).wrapping_mul(0x01000193)
    });
    (signature == check).then_some(bytes)
}

fn floats<const SIZE: usize>(code: &[u8], at: usize, check: u32) -> Option<[f32; SIZE]> {
    let bytes = verified(code, at, SIZE, check)?;
    let mut dst = [0.; SIZE];
    for (v, src) in dst.iter_mut().zip(bytes.chunks_exact(4)) {
        *v = f32::from_le_bytes(src.try_into().ok()?);
    }
    Some(dst)
}

impl Response {
    fn read(code: &[u8], horn: bool, data_shift: usize, gain_shift: usize) -> Option<Self> {
        let (at, delay, fir_id, poles_id, gain_at, gain_id) = if horn {
            (0x53cc3c, 398, 0x4550b49a, 0xb21a67dd, 0x2055f0, 0x7db4697c)
        } else {
            (0x53bfa4, 363, 0xd820cc4f, 0x8a0a9091, 0x205600, 0x869728e9)
        };
        let at = at + data_shift;
        let q = |raw: &[u8]| i32::from_le_bytes(raw[..4].try_into().unwrap()) as f64 / 8388608.;
        let mut fir = [0.; TAPS];
        let bytes = verified(code, at, delay, fir_id)?;
        for (dst, src) in fir.iter_mut().zip(bytes.chunks_exact(4)) {
            *dst = q(src) as f32;
        }
        let gain = q(verified(code, gain_at + gain_shift, 2, gain_id)?);
        let mut filters = [[0.; 5]; 4];
        let bytes = verified(code, at + delay * 4, 24, poles_id)?;
        for (section, raw) in filters.iter_mut().zip(bytes.chunks_exact(24)) {
            let k = 2f64.powi(raw[20] as i32);
            *section = [
                q(raw) * k,
                q(&raw[4..]) * k,
                q(&raw[12..]) * k,
                q(&raw[8..]) * 2.,
                q(&raw[16..]),
            ];
        }
        Some(Self {
            fir,
            filters,
            gain,
            delay,
        })
    }
}

/// Read-only data shared by all Programs using the same local update.
/// Validate the complete tables, including the signed fixed-point IIR tail.
pub(crate) struct RotaryBank {
    responses: [Response; 2],
    drum: [[f32; 65]; 16],
    horn: [[f32; 65]; 7],
    gain: [f32; 387],
    curve: [f32; 1025],
    pre: Weights,
    bass: Weights,
    mic: [Weights; 2],
    clocks: Clocks,
}

impl RotaryBank {
    pub(crate) fn new(code: &[u8]) -> Option<Self> {
        // ARM CODE relocations in v1.68 and v1.66, respectively.
        let (shift, gain_shift, drum_at) = if verified(code, 0x53c344, 363, 0xd820cc4f).is_some() {
            (0x3a0, 0x54, 0x2799e4)
        } else {
            (0, 0, 0x27967c)
        };
        let drum_raw = floats::<1024>(code, drum_at, 0xc02ce92e)?;
        // Only 1024 words are installed at boot. The last row has a zero tail.
        let mut drum = [[0.; 65]; 16];
        for (dst, src) in drum.iter_mut().zip(drum_raw.chunks(65)) {
            dst[..src.len()].copy_from_slice(src);
        }

        // Fit to 65 equally spaced angles at the end of boot. Three delays,
        // followed by a normal and close response for each of the two EQs.
        let mut horn = [[0.; 65]; 7];
        horn[4] = floats(code, 0x442e08 + shift, 0x9c9b82d3)?;
        for j in 0..=64 {
            let x = j.min(64 - j) as f64 / 32.;
            let g = 0.5 * x + 0.25 * (1. - (std::f64::consts::PI * x).cos());
            for (p, (start, range)) in [(1552., 3906.), (23725., -5468.), (15077., 312.)]
                .into_iter()
                .enumerate()
            {
                horn[p][j] = ((start + range * g).floor() / 128.) as f32;
            }
            horn[3][j] = (0.375 + 0.7578125 * g.powf(987. / 127.)).min(1.) as f32;
            horn[5][j] = (0.5234375 + 0.1796875 * g.powf(537. / 127.)) as f32;
            horn[6][j] = g.powf(337. / 127.) as f32;
        }
        // At the falling midpoint the second path rounds down one more step.
        horn[1][48] -= 1. / 128.;
        let front = floats::<14>(code, 0x47ed20 + shift, 0x358be755)?;
        let mic = floats::<10>(code, 0x47ee40 + shift, 0x8fc71b91)?;
        let coeff = |s: &[f32]| std::array::from_fn(|i| s[i] as f64);
        Some(Self {
            responses: [
                Response::read(code, false, shift, gain_shift)?,
                Response::read(code, true, shift, gain_shift)?,
            ],
            drum,
            horn,
            gain: floats(code, 0x454454 + shift, 0x3c75cbfa)?,
            curve: floats(code, 0x48abc8 + shift, 0xc7a855b9)?,
            pre: coeff(&front),
            bass: coeff(&front[9..]),
            mic: [coeff(&mic), coeff(&mic[5..])],
            clocks: Clocks::new(),
        })
    }

    fn drive(&self, x: f32, knob: f64) -> [f32; 2] {
        let k = (knob * 128.).min(127.999999);
        let i = k as usize;
        let f = (k - i as f64) as f32;
        let gain = |j| mix(self.gain[j], self.gain[j + 1], f);
        let shape = |v: f32| {
            // Preserve very small samples near the centre of the curve.
            // Adding the 512-point table offset in f32 quantizes the decay.
            let t = 512. + 512. * v.clamp(-1., 1.) as f64;
            let j = (t as usize).min(1023);
            mix(self.curve[j], self.curve[j + 1], (t - j as f64) as f32)
        };
        // At the drum input the two lowest gain values are interpolated at
        // every step. Only the horn traverses the full 129-point range.
        [
            shape(x * gain(0)) * gain(258 + i),
            shape(x * gain(i)) * gain(129 + i),
        ]
    }
}

fn mix(a: f32, b: f32, x: f32) -> f32 {
    a + (b - a) * x
}

#[derive(Default, Clone, Copy)]
struct Section {
    s: [f64; 2],
}
impl Section {
    fn step(&mut self, x: f64, [b0, b1, b2, a1, a2]: Weights) -> f64 {
        let y = x * b0 + self.s[0];
        self.s[0] = x * b1 - y * a1 + self.s[1];
        self.s[1] = x * b2 - y * a2;
        y
    }
}

struct Filter {
    data: [f32; LEN * 2],
    memory: [Section; 4],
}
impl Default for Filter {
    fn default() -> Self {
        Self {
            data: [0.; LEN * 2],
            memory: Default::default(),
        }
    }
}
impl Filter {
    fn push(&mut self, x: f32, r: &Response, at: usize, skip: usize) -> f32 {
        self.data[at] = x;
        self.data[at + LEN] = x;
        let input = &self.data[at..];
        let mut sum = [0.; 8];
        for (a, b) in input.chunks_exact(8).zip(r.fir[skip..].chunks_exact(8)) {
            for k in 0..8 {
                sum[k] += a[k] * b[k];
            }
        }
        // Both responses are zero-padded from tap 398 at the latest.
        let mut tail = input[r.delay - skip] as f64 * r.gain;
        for (m, &c) in self.memory.iter_mut().zip(&r.filters) {
            tail = m.step(tail, c);
        }
        sum.iter().sum::<f32>() + tail as f32
    }
}

#[derive(Default, Clone, Copy)]
struct Air {
    band: f32,
    low: f32,
}
impl Air {
    fn step(&mut self, x: f32, rate: f32, damping: f32) -> (f32, f32) {
        self.low += rate * self.band;
        let high = x - self.low - damping * self.band;
        self.band = (self.band + rate * high).clamp(-1., 1.);
        (self.low, high - damping * self.band)
    }
}

#[derive(Clone, Copy)]
struct Aim {
    index: usize,
    fraction: f64,
}
impl Aim {
    fn at(phase: u32) -> Self {
        Self {
            index: (phase >> 26) as usize,
            fraction: ((phase & 0x3ffffff) as f64) / 67108864.,
        }
    }
    fn value(self, table: &[f32; 65]) -> f64 {
        let x = table[self.index] as f64;
        x + (table[self.index + 1] as f64 - x) * self.fraction
    }
}

const SPACE: usize = 256;
fn read(line: &[f32; SPACE], at: usize, d: f32) -> f32 {
    let i = (at + d as usize) & (SPACE - 1);
    -mix(line[i], line[(i + 1) & (SPACE - 1)], d.fract())
}

/// The two mechanical sections run independently. Their nominal rates are
/// stepped by the control processor at 100 Hz and quantized before transfer.
#[derive(Default)]
struct Motors {
    nominal: [f64; 2],
    phase: [u32; 3],
    words: [u32; 3],
    elapsed: f64,
    started: bool,
}

#[derive(Clone, Copy)]
struct Control {
    target: [f64; 2],
    steps: [[f64; 2]; 2],
    angle: Option<u32>,
    balance: Stereo,
    drive: f64,
    mic: f64,
}
impl Control {
    fn new(fast: f32, stop: Option<u8>, drive: u8, close: bool, settings: [i8; 5]) -> Self {
        let [balance, ds, da, hs, ha] = settings;
        let choice = |raw: i8| (raw.clamp(-1, 1) + 1) as usize;
        let drum = [[0.65, 5.7], [0.73, 6.4], [0.76, 6.65]][choice(ds)];
        let horn = [[0.74, 6.5], [0.80, 7.0], [0.86, 7.5]][choice(hs)];
        let rotor = [[0.006, 0.012], [0.01, 0.0218], [0.02, 0.024]][choice(da)];
        let accel = [0.03, 0.06, 0.12][choice(ha)];
        let travel = fast.clamp(0., 1.) as f64;
        let speed = if stop.is_some() {
            127. * travel
        } else {
            64. + 63. * travel
        };
        let target = [drum, horn].map(|[slow, high]| {
            if speed <= 64. {
                slow * speed / 64.
            } else {
                slow + (high - slow) * (speed - 64.) / 63.
            }
        });
        // The six numbered presets are in the DSP's absolute frame. Free
        // and the menu's 'All' entry do not send a detent.
        let angle = match stop {
            Some(p @ 1..=6) => Some([56u32, 72, 40, 104, 8, 120][p as usize - 1] << 25),
            _ => None,
        };
        Self {
            target,
            steps: [rotor, [accel, accel]],
            angle,
            // The panel percentages are not two linear gain controls.
            balance: [
                [1.10, 0.60],
                [1.05, 0.77],
                [1., 1.],
                [0.84, 1.14],
                [0.70, 1.30],
            ][(balance.clamp(-2, 2) + 2) as usize],
            drive: (drive.min(127) as f32 / 127.) as f64,
            mic: close as u8 as f64,
        }
    }
}
impl Motors {
    fn set_words(&mut self) {
        let [d, h] = self
            .nominal
            .map(|v| ((v as f32 as f64) * 8388607. / 11025.) as u32);
        self.words = [d << 8, h << 8, ((2. * h as f64 * 0.2876212) as u32) << 8];
    }
    fn rates(&self) -> [f32; 2] {
        [self.words[0], self.words[1]].map(|v| (v as f64 * CLOCK / 8589934592.) as f32)
    }
    fn update(&mut self, control: &Control, dt: f64) {
        if !self.started {
            self.nominal = control.target;
            if let Some(angle) = control.angle {
                if self.nominal == [0.; 2] {
                    self.phase[..2].fill(angle);
                }
            }
            self.started = true;
            self.set_words();
        } else if self.elapsed >= 0.01 - 1e-12 {
            self.elapsed -= 0.01;
            for j in 0..2 {
                let [up, down] = control.steps[j];
                let delta = control.target[j] - self.nominal[j];
                if delta.abs() <= (if delta >= 0. { up } else { down }) + 1e-10 {
                    self.nominal[j] = control.target[j];
                } else {
                    self.nominal[j] += delta.clamp(-down, up);
                }
            }
            self.set_words();
        }
        self.elapsed += dt;
    }
    fn advance(&mut self, control: &Control) {
        self.update(control, 2. / CLOCK);
        for (p, w) in self.phase.iter_mut().zip(self.words) {
            *p = p.wrapping_add(w);
        }
        // The rest angles are known. The travel to a newly chosen stop
        // remains a short eased move to avoid a discontinuous delay jump.
        if let Some(aim) = control.angle {
            for j in 0..2 {
                if self.words[j] == 0 && control.target[j] == 0. {
                    let delta = aim.wrapping_sub(self.phase[j]) as i32;
                    let step = if delta.unsigned_abs() < 2200 {
                        delta
                    } else {
                        (delta as f64 * 20. / CLOCK) as i32
                    };
                    self.phase[j] = self.phase[j].wrapping_add(step as u32);
                }
            }
        }
    }
}

#[derive(Default)]
struct Mic {
    drum: [Air; 4],
    horn: [Air; 3],
    colour: [Section; 2],
}
impl Mic {
    fn drum(&mut self, line: &[f32; SPACE], at: usize, phase: u32, bank: &RotaryBank) -> f32 {
        let aim = Aim::at(phase);
        let mut y = 0.;
        for (s, path) in self.drum.iter_mut().zip(bank.drum.chunks_exact(4)) {
            let v = read(line, at, aim.value(&path[0]) as f32);
            let (lo, hi) = s.step(v, 0.06985497, 1.089082);
            y += v * aim.value(&path[1]) as f32
                + lo * aim.value(&path[2]) as f32
                + hi * aim.value(&path[3]) as f32;
        }
        y * 8.324999
    }
    fn horn(
        &mut self,
        line: &[f32; SPACE],
        at: usize,
        phase: u32,
        side: usize,
        bank: &RotaryBank,
        close: f32,
        follower: f32,
        advance: usize,
    ) -> f32 {
        let aim = Aim::at(phase);
        let mut y = 0.4375 * follower;
        for (k, s) in self.horn.iter_mut().enumerate() {
            let rate = [[10., 11.], [14., 13.], [75., 76.]][k][side] / 256.;
            let damp = [[60., 64.], [176., 172.], [324., 324.]][k][side] / 256.;
            let lag = aim.value(&bank.horn[k]) as f32 - advance as f32;
            let (lo, hi) = s.step(read(line, at, lag), rate, damp);
            y += [0.828125, 0.9921875, 0.578125][k] * (lo + hi);
        }
        for (j, m) in self.colour.iter_mut().enumerate() {
            let normal = aim.value(&bank.horn[3 + 2 * j]) as f32;
            let near = aim.value(&bank.horn[4 + 2 * j]) as f32;
            y = mix(
                m.step(y as f64, bank.mic[j]) as f32,
                y,
                mix(normal, near, close),
            );
        }
        y * 19.175997
    }
}

struct Acoustic {
    drive: f64,
    close: f64,
    balance: Stereo,
    filter: [Filter; 2],
    pre: Section,
    bass: Section,
    line: [[f32; SPACE]; 2],
    mic: [Mic; 2],
    at: usize,
    preview: Preview,
}
impl Default for Acoustic {
    fn default() -> Self {
        Self {
            drive: 0.,
            close: 0.,
            balance: [1.; 2],
            filter: Default::default(),
            pre: Default::default(),
            bass: Default::default(),
            line: [[0.; SPACE]; 2],
            mic: Default::default(),
            at: 0,
            preview: Default::default(),
        }
    }
}
impl Acoustic {
    fn process(
        &mut self,
        x: f32,
        instant: Option<Stereo>,
        bank: &RotaryBank,
        motors: &mut Motors,
        c: &Control,
    ) -> Stereo {
        let ahead = if instant.is_some() { ADVANCE } else { 0 };
        if !motors.started {
            self.balance = c.balance;
        }
        if self.at & 1 == 0 {
            self.drive = c.drive + POLE * (self.drive - c.drive);
            self.close = c.mic + POLE * (self.close - c.mic);
            motors.advance(c);
        }
        for (now, target) in self.balance.iter_mut().zip(c.balance) {
            *now += (target - *now) / (CLOCK as f32 * 0.015);
        }
        self.at = self.at.wrapping_sub(1) & (LEN - 1);
        let at = self.at & (SPACE - 1);
        let drive = if let Some(latest) = instant {
            self.preview.push(latest, self.drive, bank, self.at)
        } else {
            self.drive
        };
        let [d, h] = bank.drive(self.pre.step(x as f64, bank.pre) as f32, drive);
        let mut bottom = self.filter[0].push(d, &bank.responses[0], self.at, ahead);
        if ahead > 0 {
            bottom += self
                .preview
                .leading(0, self.at, ADVANCE, &bank.responses[0]);
        }
        self.line[0][at] = self.bass.step(bottom as f64, bank.bass) as f32;
        self.line[1][at] = self.filter[1].push(h, &bank.responses[1], self.at, 0);

        std::array::from_fn(|side| {
            let shifted = |j: usize, offset: u32| {
                motors.phase[j]
                    .wrapping_add(if side == 1 { offset } else { 0 })
                    .wrapping_add(motors.words[j] * (if ahead > 0 { BACK as u32 / 2 } else { 0 }))
            };
            let drum = shifted(0, 0x19000000);
            let horn = shifted(1, 0x22000000);
            let flutter = shifted(2, 0x22000000) as i32;
            let lag = 0.0078125 + (flutter as f64 / 33554432.).abs() as f32;
            let follower = if lag < ahead as f32 {
                self.preview.early(
                    lag,
                    &self.filter[1],
                    &self.line[1],
                    self.at,
                    &bank.responses[1],
                )
            } else {
                read(&self.line[1], at, lag - ahead as f32)
            };

            let a = self.mic[side].drum(&self.line[0], at, drum, bank);
            let b = self.mic[side].horn(
                &self.line[1],
                at,
                horn,
                side,
                bank,
                self.close as f32,
                follower,
                ahead,
            );
            1.6 * (self.balance[0] * a + self.balance[1] * b)
        })
    }
}

// In host mode 8 native frames of input lookahead and 2 of output lookahead
// come from the physical path delays. Only the very first drum taps and a
// short part of the fourth horn sweep can see the edge of that window.
const FRONT: usize = 8;
const BACK: usize = 2;
const ADVANCE: usize = FRONT + BACK;
const RECENT: usize = 16;

#[derive(Default)]
struct Preview {
    pre: [Section; 2],
    knob: [f64; RECENT],
    data: [[f32; 2]; RECENT],
}
impl Preview {
    fn push(&mut self, instant: Stereo, drive: f64, bank: &RotaryBank, at: usize) -> f64 {
        let at = at % RECENT;
        self.knob[at] = drive;
        for (i, x) in instant.into_iter().enumerate() {
            let j = (at + 2 * i) % RECENT;
            self.data[j] = bank.drive(self.pre[i].step(x as f64, bank.pre) as f32, self.knob[j]);
        }
        self.knob[(at + FRONT) % RECENT]
    }
    fn leading(&self, band: usize, at: usize, ahead: usize, r: &Response) -> f32 {
        let mut y = 0.;
        for j in 0..ahead {
            let i = (at + (FRONT + j).saturating_sub(ahead)) % RECENT;
            y += r.fir[j] * self.data[i][band];
        }
        y
    }
    fn early(
        &self,
        lag: f32,
        filter: &Filter,
        line: &[f32; SPACE],
        at: usize,
        r: &Response,
    ) -> f32 {
        let ahead = ADVANCE - lag as usize;
        let sample = |n: usize| {
            if n == 0 {
                return line[at % SPACE];
            }
            let input = &filter.data[at..];
            let mut accum = [0.; 8];
            for (j, &tap) in r.fir[n..].iter().enumerate() {
                accum[j % 8] += tap * input[j];
            }
            let mut memory = filter.memory;
            let mut tail = 0.;
            for k in 1..=n {
                tail = input[r.delay - k] as f64 * r.gain;
                for (m, &c) in memory.iter_mut().zip(&r.filters) {
                    tail = m.step(tail, c);
                }
            }
            accum.iter().sum::<f32>() + self.leading(1, at, n, r) + tail as f32
        };
        -mix(sample(ahead), sample(ahead - 1), lag.fract())
    }
}

const PHASES: usize = 128;
const HISTORY: usize = 128;
const OUTPUT: usize = 16;
struct Kernel {
    rate: f32,
    input: Vec<Vec<f32>>,
}
struct Clocks {
    kernels: Vec<Kernel>,
    output: Vec<[f32; OUTPUT]>,
}

fn sinc(t: f64) -> f64 {
    if t.abs() < 1e-10 {
        1.
    } else {
        let v = t * std::f64::consts::PI;
        v.sin() / v
    }
}

impl Clocks {
    fn new() -> Self {
        let rates = [
            32000.,
            44100.,
            48000.,
            64000.,
            CLOCK * 2.,
            88200.,
            96000.,
            128000.,
            176400.,
            192000.,
        ];
        let kernels = rates
            .into_iter()
            .map(|rate| {
                let step = CLOCK / rate;
                let radius = FRONT as f64 / step;
                let taps = (2. * radius + 1.).ceil() as usize;
                let input = (0..=PHASES)
                    .map(|p| {
                        let mut row = (0..taps)
                            .map(|j| {
                                let t = j as f64 - radius - p as f64 / PHASES as f64;
                                if t.abs() > radius {
                                    0.
                                } else {
                                    let w = std::f64::consts::PI * t / radius;
                                    sinc(step.min(1.) * t)
                                        * (0.42 + 0.5 * w.cos() + 0.08 * (2. * w).cos())
                                }
                            })
                            .collect::<Vec<_>>();
                        let sum = row.iter().sum::<f64>();
                        row.iter_mut().for_each(|x| *x /= sum);
                        row.into_iter().map(|x| x as f32).collect()
                    })
                    .collect();
                Kernel {
                    rate: rate as f32,
                    input,
                }
            })
            .collect();

        // Causal fractional delay with two future frames. The weighted fit
        // prioritizes the cabinet passband, with an exact DC constraint.
        let mut matrix = [[0.; OUTPUT]; OUTPUT];
        let mut rows = vec![[0.; OUTPUT]; PHASES + 1];
        for i in 0..256 {
            let f = (i as f64 + 0.5) / 256.;
            let w = f * std::f64::consts::PI;
            let weight = 1. / (1. + (f / 0.395).powi(12));
            for j in 0..OUTPUT {
                for k in 0..OUTPUT {
                    matrix[j][k] += weight * (w * (j as f64 - k as f64)).cos();
                }
                for (p, row) in rows.iter_mut().enumerate() {
                    let dx = j as f64 - BACK as f64 + p as f64 / PHASES as f64;
                    row[j] += weight * (w * dx).cos();
                }
            }
        }
        for i in 0..OUTPUT {
            let scale = matrix[i][i];
            for v in &mut matrix[i] {
                *v /= scale;
            }
            for row in &mut rows {
                row[i] /= scale;
            }
            for j in 0..OUTPUT {
                if j == i {
                    continue;
                }
                let scale = matrix[j][i];
                for k in 0..OUTPUT {
                    matrix[j][k] -= scale * matrix[i][k];
                }
                for row in &mut rows {
                    row[j] -= scale * row[i];
                }
            }
        }
        let output = rows
            .into_iter()
            .map(|mut row| {
                row[BACK] += 1. - row.iter().sum::<f64>();
                row.map(|v| v as f32)
            })
            .collect();
        Self { kernels, output }
    }
    fn at(&self, sr: f32) -> Option<&Kernel> {
        self.kernels.iter().find(|k| (k.rate - sr).abs() < 0.01)
    }
}

struct Stream {
    input: [f32; HISTORY * 2],
    output: [Stereo; OUTPUT],
    phase: f64,
    at: usize,
    out: usize,
}
impl Default for Stream {
    fn default() -> Self {
        Self {
            input: [0.; HISTORY * 2],
            output: [[0.; 2]; OUTPUT],
            phase: 0.,
            at: 0,
            out: 0,
        }
    }
}
impl Stream {
    fn sample(
        &mut self,
        x: f32,
        bank: &RotaryBank,
        kernel: &Kernel,
        mut render: impl FnMut(f32, Stereo) -> Stereo,
    ) -> Stereo {
        let step = CLOCK / kernel.rate as f64;
        self.at = self.at.wrapping_sub(1) % HISTORY;
        self.input[self.at] = x;
        self.input[self.at + HISTORY] = x;
        let history = &self.input[self.at..];
        while self.phase <= 1e-10 {
            let offset = (-self.phase / step).clamp(0., 1.);
            let v = offset * PHASES as f64;
            let p = (v as usize).min(PHASES - 1);
            let f = (v - p as f64) as f32;
            let mut native = 0.;
            for (i, (&a, &b)) in kernel.input[p].iter().zip(&kernel.input[p + 1]).enumerate() {
                native += mix(a, b, f) * history[i];
            }
            let instant = mix(history[0], history[1], offset as f32);
            // Refine the preview after two more frames arrive. A centred
            // six-point interpolation keeps its high-frequency phase.
            let lag = offset + 2. / step;
            let i = (lag as usize).max(2);
            let f = (lag - i as f64) as f32;
            let mut recent = 0.;
            for j in -2..=3isize {
                let mut w = 1.;
                for k in -2..=3isize {
                    if k != j {
                        w *= (f - k as f32) / (j - k) as f32;
                    }
                }
                recent += w * history[(i as isize + j) as usize];
            }
            self.out = self.out.wrapping_sub(1) % OUTPUT;
            self.output[self.out] = render(native, [instant, recent]);
            self.phase += 1.;
        }
        let v = (1. - self.phase).clamp(0., 1.) * PHASES as f64;
        let p = (v as usize).min(PHASES - 1);
        let f = (v - p as f64) as f32;
        let (a, b) = (&bank.clocks.output[p], &bank.clocks.output[p + 1]);
        let mut result = [0.; 2];
        for i in 0..OUTPUT {
            let k = mix(a[i], b[i], f);
            let frame = self.output[(self.out + i) % OUTPUT];
            result[0] += k * frame[0];
            result[1] += k * frame[1];
        }
        self.phase -= step;
        result
    }
}
pub(crate) struct Cabinet {
    bank: Option<Arc<RotaryBank>>,
    motors: Motors,
    acoustic: Acoustic,
    stream: Stream,
    phase: [f64; 2],
    cabinet: [Tab; 2],
    delay: [[f32; N]; 2],
    low: f32,
    proximity: f32,
    drive: f32,
    balance: Stereo,
    at: usize,
    sr: f32,
    tail: usize,
}
impl Default for Cabinet {
    fn default() -> Self {
        Self {
            bank: None,
            motors: Default::default(),
            acoustic: Default::default(),
            stream: Default::default(),
            phase: [0.; 2],
            cabinet: Default::default(),
            delay: [[0.; N]; 2],
            low: 0.,
            proximity: 0.,
            drive: 0.,
            balance: [1.; 2],
            at: 0,
            sr: 0.,
            tail: 0,
        }
    }
}
impl Cabinet {
    pub(crate) fn has_bank(&self) -> bool {
        self.bank.is_some()
    }

    pub(crate) fn set_bank(&mut self, bank: Option<Arc<RotaryBank>>) {
        self.bank = bank;
        self.reset();
    }

    pub(crate) fn reset(&mut self) {
        *self = Self {
            bank: self.bank.take(),
            ..Default::default()
        };
    }

    // A silent, connected instrument still spins up and coasts down.
    pub fn running(&mut self, connected: bool, n: usize, sr: f32) -> bool {
        if connected {
            self.tail = (sr * 0.15) as usize;
        } else if self.tail == 0 {
            return false;
        } else {
            self.tail = self.tail.saturating_sub(n);
        }
        true
    }

    pub fn process(
        &mut self,
        send: &[f32],
        l: &mut [f32],
        r: &mut [f32],
        sr: f32,
        fast: f32,
        stop: Option<u8>,
        drive: u8,
        close: bool,
        settings: [i8; 5],
    ) {
        if !sr.is_finite() || !(8000.0..=384000.).contains(&sr) {
            return;
        }
        let control = Control::new(fast, stop, drive, close, settings);
        if self.sr != sr {
            if self.sr != 0. {
                let tail = self.tail;
                self.reset();
                self.tail = tail;
            }
            self.sr = sr;
            self.cabinet[0].tune(sr, 75., 0.707);
            self.cabinet[1].tune(sr, 1250., 1.);
            self.drive = drive as f32 / 127.;
            self.balance = control.balance;
            if let Some(angle) = control.angle {
                if control.target == [0.; 2] {
                    self.phase.fill(angle as f64 / 4294967296.);
                }
            }
        }
        if let Some(bank) = &self.bank {
            let kernel = bank.clocks.at(sr);
            let host = (sr as f64 - CLOCK).abs() > 0.01;
            if !host || kernel.is_some() {
                for ((left, right), &sample) in l.iter_mut().zip(&mut *r).zip(send) {
                    let out = if let Some(k) = kernel {
                        self.stream.sample(sample, bank, k, |x, preview| {
                            self.acoustic.process(
                                x,
                                Some(preview),
                                bank,
                                &mut self.motors,
                                &control,
                            )
                        })
                    } else {
                        self.acoustic
                            .process(sample, None, bank, &mut self.motors, &control)
                    };
                    *left += out[0];
                    *right += out[1];
                }
                return;
            }
        }

        // Without a compatible update, keep the analytic speaker approximation.
        let crossover = 1. - (-TAU * 800. / sr).exp();
        for ((left, right), &sample) in l.iter_mut().zip(r).zip(send) {
            self.motors.update(&control, 1. / sr as f64);
            let speeds = self.motors.rates();
            let write = self.at;
            self.at = (write + 1) % N;
            self.drive += (drive as f32 / 127. - self.drive) / (sr * 0.006);
            for (now, target) in self.balance.iter_mut().zip(control.balance) {
                *now += (target - *now) / (sr * 0.015);
            }
            let balance = self.balance;
            // The shared preamp sees the sum including Swell and layer levels.
            let dry = (sample * (1. + 12. * self.drive)).tanh() / (1. + 7. * self.drive);
            // The raw two-way simulation lacks the acoustic rolloff of
            // the cabinet below the bass rotor, and the horn's midrange peak.
            let (bass, band) = self.cabinet[0].split(dry);
            let hp = dry - bass - band / 0.707;
            // Compensate the mid boost (+1.7 dB on held B3 chords).
            let cabinet = 0.82 * (hp + 1.4 * self.cabinet[1].split(hp).1);
            self.low += crossover * (cabinet - self.low);
            self.delay[0][write] = self.low;
            self.delay[1][write] = cabinet - self.low;
            self.proximity += (close as u8 as f32 - self.proximity) / (0.02 * sr);
            let mut stereo = [0.; 2];
            for band in 0..2 {
                self.phase[band] = (self.phase[band] + speeds[band] as f64 / sr as f64).fract();
                if let Some(angle) = control.angle {
                    if speeds[band] == 0. {
                        let aim = angle as f64 / 4294967296.;
                        let error = (aim - self.phase[band] + 0.5).rem_euclid(1.) - 0.5;
                        self.phase[band] += error * 10. / sr as f64;
                    }
                }
                let pan = (TAU * self.phase[band] as f32).sin();
                let radius = if band == 0 { 0.00022 } else { 0.00053 };
                let mut pickup = [0.; 2];
                for (side, x) in pickup.iter_mut().enumerate() {
                    let direction = if side == band { pan } else { -pan };
                    let lag = (0.0016 + radius * direction) * sr;
                    *x = balance[band]
                        * delayed(&self.delay[band], write, lag)
                        * (1. + 0.27 * direction);
                }
                if band == 1 {
                    // Approximate the angular pickup change without
                    // moving the delay taps. The third harmonic of the
                    // rotor angle also matters for the measured AM depth.
                    let mid = (pickup[0] + pickup[1]) * 0.5;
                    let lobe = pan * (0.75 - pan * pan); // 0.25 sin(3θ)
                    for (v, angle) in pickup.iter_mut().zip([-lobe, lobe]) {
                        *v += self.proximity * ((angle - 0.188) * *v + 0.046 * mid);
                    }
                }
                for (out, x) in stereo.iter_mut().zip(pickup) {
                    *out += x;
                }
            }

            *left += stereo[0];
            *right += stereo[1];
        }
    }
    #[cfg(test)]
    pub(crate) fn speeds(&self) -> [f32; 2] {
        self.motors.rates()
    }
}
