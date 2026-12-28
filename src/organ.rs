//! Shared, free-running organ generators. The registration is separate from
//! the 12-byte panel ABI. Local OS tables enable the calibrated paths.
use std::f32::consts::TAU;
use std::sync::Arc;
#[path = "organ_farfisa.rs"]
mod farfisa;
#[path = "organ_pipes.rs"]
mod pipes;
#[cfg(test)]
#[path = "../organ_probe.rs"]
mod probe;
#[path = "organ_registration.rs"]
mod registration;
#[path = "organ_vox.rs"]
mod vox;
#[path = "organ_wheels.rs"]
mod wheels;
pub(crate) use registration::Weights;
use registration::{Model, Registration};
const RANKS: [i32; 9] = [-12, 7, 0, 12, 19, 24, 28, 31, 36];
const WHEELS: usize = 91;
const N: usize = 2048;

// Two edges of a 2/3-duty divider pulse, band limited around each transition.
fn pulse(phase: f32, step: f32) -> f32 {
    fn edge(t: f32, dt: f32) -> f32 {
        if t < dt {
            -(1. - t / dt).powi(2)
        } else if t > 1. - dt {
            (1. + (t - 1.) / dt).powi(2)
        } else {
            0.
        }
    }
    if !(0.0..0.46).contains(&step) || step == 0. {
        return 0.;
    }
    let p = phase.fract();
    let dc_free = if p < 2. / 3. { 2. / 3. } else { -4. / 3. };
    dc_free + edge(p, step) - edge((p + 1. / 3.).fract(), step)
}

// State-variable sections used by the Farfisa registers and rotating cabinet.
#[derive(Default, Clone, Copy)]
struct Tab {
    a: f32,
    b: f32,
    c: f32,
    s1: f32,
    s2: f32,
}
impl Tab {
    fn tune(&mut self, sr: f32, hz: f32, q: f32) {
        let g = (0.5 * TAU * (hz / sr).min(0.45)).tan();
        self.a = 1. / (1. + g * (g + 1. / q));
        self.b = g * self.a;
        self.c = g * self.b;
    }
    fn split(&mut self, x: f32) -> (f32, f32) {
        let delta = x - self.s2;
        let band = self.a * self.s1 + self.b * delta;
        let base = self.s2 + self.b * self.s1 + self.c * delta;
        self.s1 = 2. * band - self.s1;
        self.s2 = 2. * base - self.s2;
        (base, band)
    }
}

fn delayed(buffer: &[f32; N], write: usize, lag: f32) -> f32 {
    let lag = lag.min((N - 2) as f32);
    let i = (write + N - lag as usize) % N;
    buffer[i] + (buffer[(i + N - 1) % N] - buffer[i]) * lag.fract()
}

#[path = "rotary.rs"]
mod rotary;
pub(crate) use rotary::{Cabinet, RotaryBank};
// Preserve arrival order until the next render call, including simultaneous
// releases and retriggers. The held masks remain authoritative on overflow.
struct KeyChanges {
    edges: [u8; 256],
    n: usize,
}
impl KeyChanges {
    fn record(&mut self, key: u8, down: bool) {
        if self.n < self.edges.len() {
            self.edges[self.n] = key | if down { 0x80 } else { 0 };
            self.n += 1;
        }
    }
    fn changes(&self) -> impl Iterator<Item = (usize, bool)> + '_ {
        self.edges[..self.n]
            .iter()
            .map(|&v| ((v & 127) as usize, v >= 128))
    }
}
pub struct Organ {
    reg: Registration,
    weights: Option<Arc<Weights>>,
    wheels: Option<Box<wheels::Engine>>,
    pipes: Option<Box<pipes::Engine>>,
    combo: Option<Box<vox::Engine>>,
    farfisa: Option<Box<farfisa::Engine>>,
    table: [f32; N],
    inc: [f64; WHEELS],
    detune: [f64; WHEELS],
    amplitude: [f32; WHEELS],
    attack: [f32; WHEELS],
    env: f64,
    struck: [bool; 128],
    poly: bool,
    tonewheel: wheels::Settings,
    swell: f32,
    expression: f32,
    mellow: f32,
    key_env: [f64; 128],
    time: f64,
    lfo: f32,
    scanner: [f32; N],
    tabs: [Tab; 9],
    transistor: Tab,
    bias: f32,
    divider: [[f32; 4]; WHEELS],
    discharge: [[f32; 4]; WHEELS],
    vox: [f32; 2],
    clock: u32,
    held: [u16; 128],
    changes: KeyChanges,
    previous: Option<Model>,
    gain: f32,
    sr: f32,
}
impl Organ {
    pub(super) fn reset(&mut self) {
        if let Some(engine) = self.wheels.as_mut() {
            engine.reset();
        }
        if let Some(engine) = self.pipes.as_mut() {
            **engine = Default::default();
        }
        if let Some(engine) = self.combo.as_mut() {
            **engine = Default::default();
        }
        if let Some(engine) = self.farfisa.as_mut() {
            **engine = Default::default();
        }
        self.attack.fill(0.);
        self.struck.fill(false);
        self.key_env.fill(0.);
        self.swell = 1.;
        self.expression = 1.;
        self.mellow = 0.;
        self.env = 0.;
        self.time = 0.;
        self.lfo = 0.;
        self.scanner.fill(0.);
        self.vox.fill(0.);
        self.divider.fill([0.; 4]);
        self.bias = 0.;
        self.transistor.s1 = 0.;
        self.transistor.s2 = 0.;
        for tab in self.tabs.iter_mut() {
            tab.s1 = 0.;
            tab.s2 = 0.;
        }
        self.held.fill(0);
        self.changes.n = 0;
        self.previous = None;
        self.amplitude.fill(0.);
        self.gain = 0.;
        self.clock = 0;
    }
    #[cfg(test)]
    pub fn new() -> Self {
        Self::with_weights(None)
    }
    pub(crate) fn with_weights(weights: Option<Arc<Weights>>) -> Self {
        Self {
            reg: Registration::default(),
            wheels: weights.as_ref().map(|_| Box::default()),
            pipes: weights
                .as_ref()
                .and_then(|v| v.pipes.as_ref())
                .map(|_| Box::default()),
            combo: weights
                .as_ref()
                .and_then(|v| v.vox.as_ref())
                .map(|_| Box::default()),
            farfisa: weights
                .as_ref()
                .and_then(|v| v.farfisa.as_ref())
                .map(|_| Box::default()),
            weights,
            table: std::array::from_fn(|i| (TAU * i as f32 / N as f32).sin()),
            inc: [0.; WHEELS],
            detune: [0.; WHEELS],
            amplitude: [0.; WHEELS],
            attack: [0.; WHEELS],
            env: 0.,
            struck: [false; 128],
            poly: false,
            tonewheel: wheels::Settings::default(),
            swell: 1.,
            expression: 1.,
            mellow: 0.,
            key_env: [0.; 128],
            time: 0.,
            lfo: 0.,
            scanner: [0.; N],
            tabs: [Tab::default(); 9],
            transistor: Tab::default(),
            bias: 0.,
            divider: [[0.; 4]; WHEELS],
            discharge: [[0.; 4]; WHEELS],
            vox: [0.; 2],
            clock: 0,
            held: [0; 128],
            changes: KeyChanges {
                edges: [0; 256],
                n: 0,
            },
            previous: None,
            gain: 0.,
            sr: 0.,
        }
    }
    pub(crate) fn options(&mut self, poly: bool, swell: f32) {
        self.poly = poly;
        self.swell = swell;
    }
    pub(crate) fn tonewheel(&mut self, mode: u8, high: bool) {
        self.tonewheel = wheels::Settings {
            mode: mode.min(2),
            high,
        };
    }
    pub fn key(&mut self, key: u8, ch: u8, on: bool) {
        if ch >= 16 || key >= 128 {
            return;
        }
        let mask = 1 << ch;
        let i = key as usize;
        let was_on = self.held[i] != 0;
        if on {
            // Keep key ages even when a panel edit changes modes mid-note.
            self.key_env[i] = 1.;
            // Simultaneous key-downs before the next sample form one
            // attack. No retrigger or new percussive voice during legato.
            if self.held.iter().all(|h| *h == 0) {
                self.env = 1.;
                self.attack.fill(0.);
            }
            if self.env == 1. {
                self.struck[i] = true;
            }
            self.held[i] |= mask;
        } else {
            self.held[i] &= !mask;
            if self.held[i] == 0 {
                self.struck[i] = false;
            }
        }
        if was_on != (self.held[i] != 0) {
            self.changes.record(key, on);
        }
    }
    fn tune(&mut self, sr: f32) {
        self.sr = sr;
        self.inc = std::array::from_fn(|i| {
            let hz = 440. * 2f64.powf((i as f64 + 24. - 69.) / 12.);
            if hz >= sr as f64 * 0.48 {
                0.
            } else {
                hz / sr as f64
            }
        });
        // Independent, stable mistuning per pipe, within +/-2.5 cents.
        self.detune = std::array::from_fn(|i| {
            let cents = ((i * 53 + 19) % 91) as f64 / 18. - 2.5;
            self.inc[i] * 2f64.powf(cents / 1200.)
        });
        // Falling edges of the transistor divider decay over roughly
        // 8% of a period. Rising edges charge the next stage immediately.
        self.discharge = std::array::from_fn(|i| {
            [1., 2., 4., 6.].map(|n| (-12.56 * n * self.inc[i]).exp() as f32)
        });
        self.transistor.tune(sr, 2350., 0.85);
        for (tab, (hz, q)) in self.tabs.iter_mut().zip([
            (220., 0.7),
            (1550., 2.),
            (580., 0.7),
            (1300., 4.),
            (2000., 4.),
            (2200., 1.5),
            (1100., 0.7),
            (3000., 1.5),
            (3800., 1.2),
        ]) {
            tab.tune(sr, hz, q);
        }
    }
    fn sine(&self, phase: f32) -> f32 {
        let p = phase.fract() * N as f32;
        let i = p as usize % N;
        self.table[i] + (self.table[(i + 1) % N] - self.table[i]) * p.fract()
    }
    pub(super) fn render(
        &mut self,
        l: &mut [f32],
        r: &mut [f32],
        sr: f32,
        params: &[u8],
        volume: f32,
    ) {
        if !(8000.0..=384000.).contains(&sr) || l.is_empty() || r.is_empty() {
            return;
        }
        if self.previous.is_some_and(|model| model != self.reg.model) {
            // A new model has no residual scanner, contact or filter state.
            // Carry across keys held on any MIDI channel, plus expression.
            let held = self.held;
            let swell = self.swell;
            self.reset();
            self.held = held;
            self.swell = swell;
            for (i, &mask) in held.iter().enumerate() {
                if mask != 0 {
                    self.key_env[i] = 1.;
                    self.env = 1.;
                    self.struck[i] = true;
                }
            }
        }
        self.previous = Some(self.reg.model);
        // The Artist mixer trims the analytic organ bus by 15 dB.
        // The measured PNO slot already includes its own output scaling.
        const SLOT_TO_LAYER: f32 = 1. / 0.177828;
        let level = volume * params[11] as f32 * 0.01 * SLOT_TO_LAYER;
        if self.reg.model == Model::Farfisa && self.farfisa.is_some() {
            let bars = self.bars(params);
            self.farfisa.as_mut().unwrap().render(
                self.weights.as_ref().unwrap().farfisa.as_ref().unwrap(),
                self.reg,
                bars,
                &self.held,
                &self.changes,
                self.swell,
                sr,
                l,
                r,
                level,
            );
            self.changes.n = 0;
            return;
        }
        if self.reg.model == Model::Vox && self.combo.is_some() {
            let bars = self.bars(params);
            self.combo.as_mut().unwrap().render(
                self.weights.as_ref().unwrap().vox.as_ref().unwrap(),
                self.reg,
                bars,
                &self.held,
                &self.changes,
                self.swell,
                sr,
                l,
                r,
                level,
            );
            self.changes.n = 0;
            return;
        }
        if matches!(self.reg.model, Model::Pipe1 | Model::Pipe2) && self.pipes.is_some() {
            let bars = self.bars(params);
            self.pipes.as_mut().unwrap().render(
                self.weights.as_ref().unwrap().pipes.as_ref().unwrap(),
                self.reg,
                bars,
                &self.held,
                &self.changes,
                self.swell,
                sr,
                l,
                r,
                level,
            );
            self.changes.n = 0;
            return;
        }
        if matches!(self.reg.model, Model::B3 | Model::Bass) && self.wheels.is_some() {
            let bars = self.bars(params);
            let engine = self.wheels.as_mut().unwrap();
            engine.render(
                self.weights.as_ref().unwrap(),
                self.reg,
                bars,
                &self.held,
                &self.changes,
                self.poly,
                self.tonewheel,
                self.swell,
                sr,
                l,
                r,
                level,
            );
            self.changes.n = 0;
            return;
        }
        self.changes.n = 0;
        if sr != self.sr {
            self.tune(sr)
        }
        let reg = self.reg;
        let target = self.draw(params);
        let b3 = matches!(reg.model, Model::B3 | Model::Bass);
        let tone = 1. - (-TAU * 980. / sr).exp();
        let contact = 1. - (-700. / sr).exp();
        let dc = 1. - (-TAU * 25. / sr).exp();
        // Bass, Flute 8' and Flute 4' share a single register path.
        // Divide that path between the active footages. The string tabs
        // also share their voiced filter.
        let shared = |stops: &[usize]| {
            1. / stops
                .iter()
                .filter(|&&j| target.bars[j] >= 4)
                .count()
                .max(1) as f32
        };
        let flutes = shared(&[0, 1, 2, 6]);
        let strings = shared(&[5, 7]);
        let vox_poles = [340., 1100.].map(|hz| 1. - (-TAU * hz / sr).exp());
        let (dark, bright) = [
            (1., 0.),
            (1., 0.0414),
            (0.6668, 0.0811),
            (0.6668, 0.17),
            (0.6668, 0.2506),
            (0.4524, 0.2506),
            (0.301, 0.2506),
            (0.2158, 0.2506),
            (0., 0.3758),
        ][target.bars[8]];
        let transpose = 2f64.powf(reg.bend as f64 / 6.);
        let (rate, depth, chorus) = match (reg.model, reg.vibrato) {
            (Model::Vox, Some(v)) => (5.94, [0.007, 0.0115, 0.0176][v as usize], 0.),
            (Model::Farfisa, Some(v)) => (
                if v & 1 == 0 { 5. } else { 5.8 },
                if v & 2 == 0 { 0.0107 } else { 0.0216 },
                0.,
            ),
            (Model::B3 | Model::Bass, Some(v)) => (
                6.85,
                [5.2, 9.7, 14.3][v as usize / 2] / 880.,
                if v & 1 == 0 {
                    0.
                } else if reg.model == Model::Bass {
                    1.
                } else {
                    0.7
                },
            ),
            _ => (0., 0., 0.),
        };
        let scan = matches!(reg.model, Model::B3 | Model::Bass) && rate > 0.;
        let scan_span = if scan { depth * sr / (TAU * rate) } else { 0. };
        let (k, offset) = if reg.fast {
            (2.607, 0.91)
        } else {
            (0.4345, 2.29)
        };
        let decay = (-k / sr as f64).exp();
        let perc_gain = if reg.soft { 0.3337 } else { 1. } * if reg.fast { 1.45 } else { 1. };
        let mut active = [0; WHEELS];
        let mut count = 0;
        for i in 0..WHEELS {
            if self.amplitude[i] > 1e-6
                || target.main[i] > 0.
                || self.attack[i] > 1e-6
                || target.attack[i] > 0.
            {
                active[count] = i;
                count += 1;
            } else {
                self.amplitude[i] = 0.;
                self.attack[i] = 0.;
            }
        }
        // Only advance live key envelopes. A percussion ring never folds
        // back, so each wheel has a single source key for either harmonic.
        let mut decaying = [0usize; 128];
        let mut keys = 0;
        for (key, &e) in self.key_env.iter().enumerate() {
            if e > 0. {
                decaying[keys] = key;
                keys += 1;
            }
        }
        let output = volume * params[11] as f32 * 0.01;
        for (left, right) in l.iter_mut().zip(r) {
            let write = self.clock as usize % N;
            let lfo = self.lfo.sin();
            let step = transpose * if scan { 1. } else { 1. + (depth * lfo) as f64 };
            self.lfo += TAU * rate / sr;
            if self.lfo >= TAU {
                self.lfo -= TAU;
            }
            let mut mix = 0.;
            let mut percussion = 0.;
            let mut footages = [0.; 4];
            for &i in &active[..count] {
                self.amplitude[i] += (target.main[i] - self.amplitude[i]) * contact;
                let level = self.amplitude[i];
                let phase = (self.inc[i] * self.time).fract() as f32;
                let dt = (self.inc[i] * step) as f32;
                if dt >= 0.48 {
                    continue;
                }
                match reg.model {
                    Model::Farfisa => {
                        for (k, (dest, h)) in footages.iter_mut().zip([1., 2., 4., 6.]).enumerate()
                        {
                            if dt * h >= 0.46 || dt == 0. {
                                continue;
                            }
                            let sample = pulse(phase * h, dt * h);
                            let last = &mut self.divider[i][k];
                            *last = sample + (*last - sample).max(0.) * self.discharge[i][k];
                            // Remove mean of the added exponential tail.
                            *dest += level * (*last - 0.157);
                        }
                    }
                    Model::Vox => {
                        let mut y = self.sine(phase);
                        if 3. * dt < 0.46 {
                            y += 0.15 * self.sine(phase * 3.);
                        }
                        if 5. * dt < 0.46 {
                            y += 0.05 * self.sine(phase * 5.);
                        }
                        mix += level * y;
                    }
                    Model::Pipe1 | Model::Pipe2 => {
                        let mut y = self.sine(phase);
                        if reg.vibrato.is_some() {
                            y = 0.5 * (y + self.sine((self.detune[i] * self.time).fract() as f32));
                        }
                        if reg.model == Model::Pipe2 {
                            for (h, a) in [(2., 0.42), (3., 0.25), (4., 0.13), (5., 0.08)] {
                                if h * dt < 0.46 {
                                    y += a * self.sine(phase * h);
                                }
                            }
                        }
                        mix += level * y;
                    }
                    Model::B3 | Model::Bass => {
                        let y = self.sine(phase);
                        self.attack[i] += (target.attack[i] - self.attack[i]) * contact;
                        let mut attack = self.attack[i] * y;
                        if self.poly {
                            let key = i + 12 - if reg.third { 7 } else { 0 };
                            attack *= self.key_env[key].powi(2) as f32;
                        }
                        percussion += attack;
                        mix += level * y;
                    }
                }
            }
            self.time += step;
            if reg.model == Model::Farfisa {
                for (i, bank) in [0, 0, 1, 1, 1, 1, 2, 2, 3].into_iter().enumerate() {
                    let signal = if target.bars[i] >= 4 {
                        footages[bank]
                    } else {
                        0.
                    };
                    let (base, band) = self.tabs[i].split(signal);
                    mix += match i {
                        0 | 2 | 6 => flutes * base,
                        5 | 7 => strings * band,
                        _ => band,
                    };
                }
                // AC coupling removes residual pulse bias as release width
                // changes with the played octave and the sample rate.
                self.bias += dc * (mix - self.bias);
                mix = self.transistor.split(mix - self.bias).0;
            } else if reg.model == Model::Vox {
                self.vox[0] += vox_poles[0] * (mix - self.vox[0]);
                self.vox[1] += vox_poles[1] * (self.vox[0] - self.vox[1]);
                mix = dark * self.vox[1] + bright * mix;
            } else if scan {
                self.scanner[write] = mix;
                let wet = delayed(&self.scanner, write, scan_span * (1. + lfo));
                mix = (wet + chorus * mix) / (1. + chorus);
            }
            mix += percussion
                * perc_gain
                * if self.poly {
                    1.
                } else {
                    (self.env * self.env) as f32
                };
            for &key in &decaying[..keys] {
                self.key_env[key] = ((self.key_env[key] + offset) * decay - offset).max(0.);
            }
            self.env = ((self.env + offset) * decay - offset).max(0.);
            self.expression += (self.swell - self.expression) / (sr * 0.006);
            let mut expression = self.expression;
            if b3 {
                self.mellow += tone * (mix - self.mellow);
                mix += (self.mellow - mix) * (1. - expression) * 0.55;
                expression = 0.10 + 0.90 * expression;
            }
            self.gain += (output - self.gain) * contact;
            let dry = self.gain * (mix * 0.14 * expression).tanh();
            *left += dry;
            *right += dry;
            self.clock = self.clock.wrapping_add(1);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    const BARS: [u8; 12] = [8, 6, 8, 4, 3, 6, 6, 0, 2, 1, 30, 100];
    fn play(o: &mut Organ, bars: &[u8], n: usize, block: usize) -> Vec<f32> {
        let mut l = vec![0.; n];
        let mut r = l.clone();
        for (x, y) in l.chunks_mut(block).zip(r.chunks_mut(block)) {
            o.render(x, y, 48000., bars, 1.);
        }
        assert!(l.iter().chain(&r).all(|x| x.is_finite()));
        l
    }
    #[test]
    fn organ_morph_and_family_vibrato() {
        use drawbar_format::{bits::Packed, formats::ns4::OrganLayer};
        let mut reg = OrganLayer::try_from([0u8; 29]).unwrap();
        reg.preset_enabled = true;
        reg.vib_chorus_enabled = true;
        reg.percussion_enabled = true;
        reg.drawbar_2_wheel = Packed::from_bits(5).unwrap();
        reg.drawbar_2_aftertouch = Packed::from_bits(11).unwrap();
        reg.drawbar_2_ctrl_pedal = Packed::from_bits(10).unwrap();
        let mut o = Organ::new();
        for (model, v) in [(0, 5), (1, 2), (2, 1)] {
            reg.model = Packed::from_bits(model).unwrap();
            o.registration(&reg, 89, [1., 0., 0.], 0.);
            assert_eq!(o.reg.vibrato, Some(v));
            assert_eq!(o.reg.percussion, model == 0);
            assert_eq!(o.draw(&BARS).bars[1], 3);
            o.registration(&reg, 89, [1., 1., 0.5], 0.);
            assert_eq!(o.draw(&BARS).bars[1], 7);
            o.registration(&reg, 89, [0., 1., 1.], 0.);
            assert_eq!(o.draw(&BARS).bars[1], 8);
            reg.preset_enabled = false;
            o.registration(&reg, 89, [0., 1., 1.], 0.);
            assert_eq!(o.draw(&BARS).bars[1], BARS[1] as usize);
            reg.preset_enabled = true;
        }
    }
    #[test]
    fn b3_fold_and_bass_stops() {
        let mut o = Organ::new();
        o.key(43, 0, true);
        let mut bars = [0; 9];
        bars[0] = 8;
        let t = o.draw(&bars);
        assert!(t.main[19] > 0.);
        assert_eq!(t.main[7], 0.);
        o.reg.model = Model::Bass;
        let t = o.draw(&bars);
        assert!(t.main[7] > 0.);
        bars[0] = 0;
        bars[2..].fill(8);
        assert_eq!(o.draw(&bars).main, [0.; WHEELS]);
        bars[1] = 8;
        assert_eq!(o.draw(&bars).main.iter().filter(|x| **x > 0.).count(), 6);
        assert!(Weights::read(&[]).is_none());
    }
    #[test]
    fn single_trigger_percussion() {
        let mut o = Organ::new();
        o.reg.percussion = true;
        o.reg.third = true;
        o.key(60, 0, true);
        o.key(62, 0, true);
        let t = o.draw(&BARS);
        assert!(t.attack[55] > 0. && t.attack[57] > 0.);
        play(&mut o, &BARS, 10320, 128);
        assert!((o.env.powi(2) - 0.50).abs() < 0.015);
        let before = o.env;
        o.key(64, 0, true);
        assert_eq!(o.env, before);
        assert_eq!(o.draw(&BARS).attack[59], 0.);
        for key in [60, 62, 64] {
            o.key(key, 0, false);
        }
        o.key(60, 0, true);
        assert_eq!(o.env, 1.);
        o.reg.fast = true;
        play(&mut o, &BARS, 3072, 128);
        assert!((o.env.powi(2) - 0.50).abs() < 0.015);
        play(&mut o, &BARS, 12000, 128);
        assert_eq!(o.env, 0.);
    }
    #[test]
    fn legato_percussion_is_independent_for_each_key() {
        for third in [false, true] {
            for poly in [false, true] {
                let mut o = Organ::new();
                o.reg.percussion = true;
                o.reg.fast = true;
                o.reg.third = third;
                o.options(poly, 1.);
                let mut bars = [0; 12];
                bars[11] = 100;
                o.key(60, 0, true);
                play(&mut o, &bars, 16000, 127);
                assert_eq!(o.key_env[60], 0.);
                o.key(64, 0, true);
                let x = play(&mut o, &bars, 2048, 128);
                let peak = x.iter().map(|v| v.abs()).fold(0., f32::max);
                assert_eq!(peak > 0.01, poly);
                assert_eq!(o.key_env[60], 0.);
                assert!(o.key_env[64] > 0.);
                o.reset();
                assert_eq!(o.key_env, [0.; 128]);
            }
        }
    }
    #[test]
    fn close_mic_changes_only_rotary_output() {
        let run = |rotary, close| {
            let mut o = Organ::new();

            o.key(69, 0, true);
            let mut bars = BARS;
            bars[9] = rotary;
            let mut l = vec![0.; 48000];
            let mut r = l.clone();
            o.render(&mut l, &mut r, 48000., &bars, 1.);
            if rotary != 0 {
                let mono = l.clone();
                l.fill(0.);
                r.fill(0.);
                Cabinet::default().process(
                    &mono,
                    &mut l,
                    &mut r,
                    48000.,
                    (rotary == 2) as u8 as f32,
                    None,
                    30,
                    close,
                    [0; 5],
                );
            }
            (l, r)
        };
        assert!(run(0, false) == run(0, true));
        let field = |(l, r): (Vec<f32>, Vec<f32>)| {
            let power = |sign: f32| {
                l.iter()
                    .zip(&r)
                    .skip(4800)
                    .map(|(a, b)| (a + sign * b).powi(2))
                    .sum::<f32>()
            };
            (power(-1.), power(1.))
        };
        for speed in [1, 2] {
            let (side, mid) = field(run(speed, false));
            let (close_side, close_mid) = field(run(speed, true));
            assert!(close_side > 0. && close_side < side * 0.90);
            assert!(close_mid > 0. && close_mid < mid);
            assert!(close_side / close_mid < side / mid);
        }
    }
    #[test]
    fn farfisa_tabs_and_vox_tone() {
        let mut o = Organ::new();
        let mut bars = [3; 12];
        bars[9..].copy_from_slice(&[0, 0, 100]);
        o.reg.model = Model::Farfisa;
        o.key(69, 0, true);
        assert!(play(&mut o, &bars, 1024, 64).iter().all(|x| *x == 0.));
        bars[3] = 4;
        let a = play(&mut o, &bars, 1024, 64);
        assert!(a.iter().any(|x| x.abs() > 0.02));
        o.reg.model = Model::Vox;
        let [dark, bright] = [0, 8].map(|mode| {
            o.reset();
            o.key(69, 0, true);
            bars[..9].fill(0);
            bars[2] = 8;
            bars[8] = mode;
            let y = play(&mut o, &bars, 4800, 128);
            let high = y[500..]
                .windows(2)
                .map(|p| (p[1] - p[0]).powi(2))
                .sum::<f32>();
            let power = y[500..].iter().map(|s| s * s).sum::<f32>();
            assert!(power > 0.);
            high / power
        });
        assert!(bright > 1.1 * dark, "{dark} -> {bright}");
    }
    #[test]
    fn models_reset_and_block_boundaries() {
        let mut o = Organ::new();
        let mut results = Vec::new();
        for model in [
            Model::B3,
            Model::Bass,
            Model::Vox,
            Model::Farfisa,
            Model::Pipe1,
            Model::Pipe2,
        ] {
            o.reg.model = model;
            o.reg.vibrato = Some(1);
            o.reg.bend = -0.5;
            let mut render = |block| {
                o.reset();
                for k in [43, 60, 76] {
                    o.key(k, 0, true);
                }
                play(&mut o, &BARS, 10240, block)
            };
            let y = render(64);
            assert_eq!(y, render(237));
            assert!(y.iter().any(|x| x.abs() > 0.001));
            assert!(!results.contains(&y));
            results.push(y);
        }
    }
    #[test]
    fn closed_swell_retains_only_tonewheel_models() {
        for model in [
            Model::B3,
            Model::Bass,
            Model::Vox,
            Model::Farfisa,
            Model::Pipe1,
            Model::Pipe2,
        ] {
            let mut o = Organ::new();
            o.reg.model = model;
            o.key(55, 0, true);
            let bars = [8; 12];
            let peak = |y: Vec<f32>| y[10000..].iter().map(|s| s.abs()).fold(0., f32::max);
            let full = peak(play(&mut o, &bars, 16000, 127));
            o.options(false, 0.);
            let closed = peak(play(&mut o, &bars, 16000, 127));
            assert!(full > 1e-5 && closed < 0.2 * full);
            assert_eq!(closed > 1e-6, matches!(model, Model::B3 | Model::Bass));
        }
    }

    #[test]
    fn brake_and_pitch_stick() {
        let mut o = Organ::new();
        let mut cab = Cabinet::default();
        o.reg.bend = 1.;
        let bars = [0, 0, 8, 0, 0, 0, 0, 0, 0, 1, 0, 100];
        o.key(69, 0, true);
        let y = play(&mut o, &bars, 48000, 512);
        let mut l = vec![0.; 48000];
        let mut r = l.clone();
        cab.process(&y, &mut l, &mut r, 48000., 0., Some(0), 0, false, [0; 5]);
        assert_eq!(cab.speeds(), [0.; 2]);
        let count = y.windows(2).filter(|x| x[0] <= 0. && x[1] > 0.).count();
        assert!(count.abs_diff(494) <= 2);
        cab.process(&y, &mut l, &mut r, 48000., 1., Some(0), 0, false, [0; 5]);
        assert!(cab.speeds()[1] > 0.);
    }
    #[test]
    #[ignore]
    fn local_organ_reference() {
        use crate::artist::*;
        let root = std::path::PathBuf::from(std::env::var("EMBER_LIBRARY").unwrap());
        let fixture = std::path::PathBuf::from(std::env::var("EMBER_ORGAN_FIXTURES").unwrap());
        let mut cache = Cache::default();
        let params = [0.68, 0.5, 0.4, 0.5, 0.16, 0.22];
        let manifest = std::fs::read_to_string(fixture.join("manifest.csv")).unwrap();
        for row in manifest.lines().skip(1) {
            let fields: Vec<_> = row.split(',').collect();
            if !matches!(fields[3], "oa" | "ob" | "oa+ob") {
                continue;
            }
            let name = root.join("Artist Programs").join(fields[1]);
            let name = std::ffi::CString::new(name.to_str().unwrap()).unwrap();
            let mut panel = Panel::default();
            let mut left = vec![0f32; 38400];
            let mut right = left.clone();
            unsafe {
                let p = em_program(name.as_ptr(), &mut cache, &mut panel);
                assert!(!p.is_null());
                let art = &mut *p;
                em_program_config(art, &panel, 48000., params.as_ptr(), 120.);
                let mut i = 0;
                for end in [12000, 31200, 38400] {
                    while i < end {
                        let n = (end - i).min(128);
                        em_program_mix(
                            art,
                            left[i..].as_mut_ptr(),
                            right[i..].as_mut_ptr(),
                            n,
                            params[0],
                            params[4],
                        );
                        i += n;
                    }
                    if i < 38400 {
                        for key in [43, 60, 76] {
                            em_program_event(art, if i == 12000 { 144 } else { 128 }, key, 100);
                        }
                    }
                }
                em_drop_program(p);
            }
            assert!(left.iter().any(|x| x.abs() > 1e-5));
            assert!(left.iter().chain(&right).all(|x| x.is_finite()));
            let data = left
                .into_iter()
                .zip(right)
                .flat_map(|(a, b)| [a, b])
                .flat_map(f32::to_le_bytes)
                .collect::<Vec<_>>();
            std::fs::write(fixture.join(format!("{}.organ.f32", fields[0])), data).unwrap();
        }
    }
    #[test]
    fn ranks_and_cabinet() {
        let mut o = Organ::new();
        let mut bars = [0, 0, 8, 0, 0, 0, 0, 0, 0, 0, 0, 100];
        o.key(69, 0, true);
        let mut l = vec![0.; 48000];
        let mut r = l.clone();
        o.render(&mut l, &mut r, 48000., &bars, 1.);
        assert_eq!(l, r);
        let cycles = l.windows(2).filter(|v| v[0] <= 0. && v[1] > 0.).count();
        assert!(cycles.abs_diff(440) <= 1);
        bars[9] = 2;
        o.render(&mut l, &mut r, 48000., &bars, 1.);
        let mut cab = Cabinet::default();
        let mono = l.clone();
        l.fill(0.);
        r.fill(0.);
        cab.process(&mono, &mut l, &mut r, 48000., 1., None, 0, false, [0; 5]);
        assert!(cab.speeds()[1] > cab.speeds()[0]);
        assert!(l.iter().zip(&r).any(|(x, y)| (x - y).abs() > 0.01));
        o.key(69, 0, false);
        l.fill(0.);
        r.fill(0.);
        o.render(&mut l, &mut r, 48000., &bars, 1.);
        assert!(l[47000..].iter().all(|x| x.abs() < 1e-6));
    }
}
