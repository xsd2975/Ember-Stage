//! Per-note stereo filter and post-envelope Drive. Calibration, reference
//! boundaries and host-rate caveats are in Synth-filter-calibration.md.
use super::*;
use std::f32::consts::PI;

const CLOCK: f32 = 86804.6875;
// PURE square is 0.7 of the saw. Convert the normalized Ember oscillator
// peak into the 0.175 measured on the DSP, retaining the existing voice mix.
pub(crate) const VOICE_SCALE: f32 = 0.25 / (0.344 * 0.18 * (0.35 + 100. / 195.));

#[derive(Clone, Copy, Default)]
pub(crate) struct Filter {
    env: voice::Envelope,
    stereo: bool,
    state: [[f32; 8]; 2],
    history: [[f32; 3]; 2],
    dc: [f32; 2],
}

fn cutoff_word(knob: f32) -> f32 {
    // One semitone per step, then 1.7 per step. The final step opens
    // beyond the audio band, including when key tracking is negative.
    knob - 52. + (knob - 117.).max(0.) * 0.7 + (knob - 126.).max(0.) * 24.
}

#[derive(Clone, Copy)]
pub(crate) struct Sweep {
    mode: u8,
    drive: usize,
    base: f32,
    track: f32,
    velocity: bool,
    depth: f32,
    resonance: f32,
    curve: voice::Adr,
    sr: f32,
    last: Option<(f32, Circuit)>,
    ladder: Option<(f32, Ladder, Ladder)>,
    makeup: Option<f32>,
}
impl Sweep {
    pub(crate) fn new(v: &ns4::SynthVoice, sr: f32, cc: [f32; 3]) -> Option<Self> {
        if !v.filter_enabled {
            return None;
        }
        let cut = modulated(
            unit(v.filter_freq),
            morph(
                v.filter_freq_wheel,
                v.filter_freq_aftertouch,
                v.filter_freq_ctrl_pedal,
            ),
            cc,
        );
        let amount = modulated(
            unit(v.filter_env_amount),
            morph(
                v.filter_env_amount_wheel,
                v.filter_env_amount_aftertouch,
                v.filter_env_amount_ctrl_pedal,
            ),
            cc,
        );
        let resonance = modulated(
            unit(v.filter_resonance_freq_hp),
            morph(
                v.filter_resonance_wheel,
                v.filter_resonance_aftertouch,
                v.filter_resonance_ctrl_pedal,
            ),
            cc,
        );
        let knob = cut * 127.;
        Some(Self {
            mode: raw(v.filter_type),
            drive: raw(v.filter_drive) as usize,
            base: cutoff_word(knob),
            track: raw(v.filter_track) as f32 / 3.,
            velocity: v.filter_velocity_enabled,
            depth: amount * 127.,
            resonance,
            curve: voice::Adr::filter(
                raw(v.filter_env_attack),
                raw(v.filter_env_decay),
                raw(v.filter_env_release),
                sr,
            ),
            sr,
            last: None,
            ladder: None,
            makeup: None,
        })
    }
    pub(crate) fn note(mut self, key: u8, velocity: f32) -> Self {
        self.base += (key as f32 - 60.) * self.track;
        if self.velocity {
            self.depth *= velocity;
        }
        self.last = None;
        self.makeup = (self.mode == 2).then(|| ladder_makeup(self.resonance));
        self
    }
}

// The independent saturation curves are fitted in a Chebyshev basis after
// removing the DC intercept. Evaluating y/x keeps silence exactly silent.
fn series(x: f32, c: &[f32]) -> f32 {
    series_group([x], c)[0]
}

#[inline]
fn series_group<const N: usize>(x: [f32; N], c: &[f32]) -> [f32; N] {
    let (mut h, mut l) = ([0.; N], [0.; N]);
    for &a in c[1..].iter().rev() {
        for i in 0..N {
            (h[i], l[i]) = (2. * x[i] * h[i] - l[i] + a, h[i]);
        }
    }
    std::array::from_fn(|i| c[0] + x[i] * h[i] - l[i])
}

fn drive(value: f32, ladder: bool, index: usize) -> f32 {
    if !ladder && index == 0 {
        return value;
    }
    drive_group([value], ladder, index)[0]
}

// Evaluate the same Clenshaw recurrence for independent samples in
// parallel. The nonlinear stage has no feedback into the ladder.
#[inline]
fn drive_group<const N: usize>(values: [f32; N], ladder: bool, index: usize) -> [f32; N] {
    const NORMAL: &[f32] = &[
        0.97263765,
        -0.49446907,
        -0.3992974,
        0.20444864,
        0.1142684,
        -0.061539945,
        -0.046230061,
        0.010045952,
        0.02370373,
        -0.00020884336,
        -0.010045616,
        -0.00205916,
        0.001518198,
        -4.1322989e-05,
        -0.00031381375,
        5.7103555e-05,
        1.4372068e-05,
        2.4925139e-05,
        -6.4371115e-06,
        -9.5435324e-06,
        9.8044264e-07,
        1.6880392e-06,
        2.5544318e-07,
        7.2103588e-07,
        4.5638972e-08,
        -4.4684401e-07,
    ];
    const LADDER: &[f32] = &[
        1.6192527,
        -0.041488886,
        -0.84792075,
        0.020397734,
        0.24731725,
        -0.0065000834,
        -0.045846445,
        3.6191976e-05,
        -0.007471146,
        0.0015780298,
        0.011168092,
        -0.0011408367,
        -0.0046810816,
        0.00040144951,
    ];
    let (pre, post, shape) = if ladder {
        ([0.9, 1.5, 2.5, 4.], [0.46, 0.28, 0.2, 0.16], LADDER)
    } else {
        ([0., 0.85, 1.8, 3.], [0., 1., 0.6, 0.4], NORMAL)
    };
    let x = values.map(|v| (v * VOICE_SCALE * pre[index]).clamp(-1., 1.));
    let curve = series_group(x, shape);
    std::array::from_fn(|i| x[i] * curve[i] * (post[index] / VOICE_SCALE))
}

fn ladder_makeup(q: f32) -> f32 {
    series(
        2. * q - 1.,
        &[
            1.4608172,
            0.15766934,
            -0.36399847,
            -0.096749633,
            0.013416764,
            0.084935533,
            0.021355566,
            -0.021559665,
            0.0036164731,
            0.0089400034,
            -0.01117005,
            -0.012885249,
            0.0031247099,
            0.010186723,
            0.0042124333,
            -0.001344883,
            -0.0011696013,
            -0.0012374414,
            -0.0026350973,
            -0.0012452334,
            0.0012983335,
            0.0023782185,
            0.0014944855,
            0.00079275782,
            -0.00082451546,
        ],
    )
}

fn interp(x: f32, a: f32, b: f32) -> f32 {
    a + (b - a) * x
}

#[derive(Clone, Copy)]
struct Section {
    step: f32,
    friction: f32,
}

impl Section {
    fn new(r: f32, damping: f32) -> Self {
        let n = (1. + r * (r + damping)).sqrt().recip();
        Self {
            step: 2. * r * n,
            friction: damping * n,
        }
    }
    fn feed(self) -> f32 {
        1. - self.step * (0.25 * self.step + 0.5 * self.friction)
    }
    // The LP+HP has two separate cutoffs and a different normalization.
    fn split(r: f32) -> Self {
        let x = (r * 64.).min(127.);
        let at = |x: f32| {
            let u = x / 64.;
            let f = 2. / (1. + u * (1. + 2. * u)).sqrt();
            Self {
                step: u * f,
                friction: f,
            }
        };
        let (a, b) = (at(x.floor()), at(x.ceil()));
        Self {
            step: interp(x.fract(), a.step, b.step),
            friction: interp(x.fract(), a.friction, b.friction),
        }
    }
    fn retune(self, ratio: f32) -> Self {
        if ratio == 1. {
            return self;
        }
        let inv_norm = self.feed().sqrt().recip();
        let angle = (self.step * 0.5 * inv_norm).atan() * ratio;
        Self::new(angle.min(PI * 0.45).tan(), self.friction * inv_norm)
    }
    fn high(self, mem: &mut [f32], x: f32) -> f32 {
        mem[0] += self.step * mem[1];
        let hp = x * self.feed() - mem[0] - self.friction * mem[1];
        mem[1] = (mem[1] + self.step * hp).clamp(-1., 1.);
        hp
    }
    // Clipping the integrator here, independently in each section, matters
    // at high resonance even with post-envelope Drive off.
    fn run(self, mem: &mut [f32], x: f32, mode: u8) -> f32 {
        let delta = self.step * mem[1];
        mem[0] += delta;
        let input = (x + mem[2]) * 0.5;
        mem[2] = x;
        let hp = input - mem[0] - self.friction * mem[1];
        mem[1] = (mem[1] + self.step * hp).clamp(-1., 1.);
        match mode {
            4 => mem[1],
            _ => mem[0] - delta * 0.5,
        }
    }
}

#[derive(Clone, Copy)]
struct Ladder {
    step: f32,
    lag: f32,
    feedback: f32,
    dc: f32,
}

impl Ladder {
    // At resonance w the four sections and the unit delay have to turn
    // through pi. A one-pole section with tan(w/2) prewarp plus a fractional
    // input delay of 1/(4 cos²(w/4)) has phase (w-pi)/4 exactly.
    // The cache test requires exact coefficients. Keep both calls on the
    // same exp2/tan implementation instead of folding only the reference.
    #[cfg_attr(test, inline(never))]
    fn at(index: f32, sr: f32) -> Self {
        let key = index + (index - 5.).min(0.);
        let f = 18.72891 * (key / 12.).exp2();
        let t = (PI * 0.5 * (f / sr).min(0.39)).tan();
        let q = 1. + t * t;
        let step = 4. * t / (1. + 2. * t - t * t);
        Self {
            step,
            lag: step * q * 0.25,
            feedback: 1. / (q * q),
            dc: 0.,
        }
    }
    fn new(base: f32, q: f32, sr: f32, cache: &mut Option<(f32, Ladder, Ladder)>) -> Self {
        let idx = ((0.3608301 + 0.0079301 * base) * 128.).clamp(0., 128.);
        // The sample rate is immutable within a sweep. Cache the two
        // endpoints, never the interpolated coefficients of a moving cutoff.
        let lo = idx.floor();
        let (a, b) = match *cache {
            Some((key, a, b)) if key == lo => (a, b),
            _ => {
                let a = Self::at(lo, sr);
                let b = Self::at((lo + 1.).min(128.), sr);
                *cache = Some((lo, a, b));
                (a, b)
            }
        };
        let u = idx.fract();
        Self {
            step: interp(u, a.step, b.step),
            lag: interp(u, a.lag, b.lag),
            feedback: q * interp(u, a.feedback, b.feedback),
            dc: 2. * PI * 15. / sr,
        }
    }
    fn run(self, mem: &mut [f32; 8], x: f32) -> f32 {
        let z = (mem[4] * self.feedback).clamp(-0.1582, 0.1582);
        let shaped = z * (5.988889 - 79.76176 * z * z);
        let feed = (1. - self.dc) * mem[6] + (1. - 0.5 * self.dc) * (shaped - mem[5]);
        mem[5] = shaped;
        mem[6] = feed;
        let mut y = x - feed;
        for i in 0..4 {
            let prev = mem[i];
            mem[i] = y;
            y = mem[i + 1] + self.step * (y - mem[i + 1]) + self.lag * (prev - y);
        }
        mem[4] = y;
        y
    }
}

#[derive(Clone, Copy)]
enum Circuit {
    Pair(Section, u8, f32),
    High(Section, Section, f32, f32),
    Ladder(Ladder),
    Split(Section, Section, f32),
}
impl Circuit {
    fn new(p: &mut Sweep, base: f32) -> Self {
        let (mode, q, host) = (p.mode, p.resonance, p.sr);
        let sr = if host < 65000. { 2. * host } else { host };
        if mode == 2 {
            return Self::Ladder(Ladder::new(base, q, sr, &mut p.ladder));
        }
        let angle = |k: f32| ((PI * 13.75 / CLOCK) * (k / 12.).exp2()).min(1.99f32.atan());
        let phi = angle(base + 52.);
        if mode == 3 {
            let lp = Section::split(phi.tan());
            let k = q * 128.;
            let hp_r = interp(
                k.fract(),
                angle(6. + k.floor()).tan(),
                angle(6. + k.ceil()).tan(),
            );
            let hp = Section::split(hp_r);
            let gain = (0.25 + 4.5 * lp.step).min(1.);
            return Self::Split(lp.retune(CLOCK / sr), hp.retune(CLOCK / sr), gain);
        }
        let pos = (128. * q).min(127.);
        let law = |index: f32| {
            let t = 1. - index / 128.;
            let quad = 2. * t * t;
            let p = if mode == 0 {
                quad
            } else {
                quad.max(std::f32::consts::SQRT_2 * t)
            };
            let gain = 1.98 * t;
            (p, if mode == 4 { gain } else { gain.min(1.) })
        };
        let (a, g) = law(pos.floor());
        let (b, h) = law(pos.ceil());
        let damping = interp(pos.fract(), a, b);
        let mut gain = interp(pos.fract(), g, h);
        // Above the host passband, map the slope at the useful edge.
        let warp = |limit: f32, target: f32| {
            let f = phi.min(limit);
            phi.tan() * (f * CLOCK / target).min(PI * 0.45).tan() / f.tan()
        };
        let local_r = if mode >= 4 && phi > PI * 18000. / CLOCK {
            warp(PI * 18000. / CLOCK, sr)
        } else {
            (phi * CLOCK / sr).min(PI * 0.45).tan()
        };
        let local = Section::new(local_r, damping);
        if mode == 5 && host < 65000. {
            // The interpolation image can dominate a high-pass whose corner
            // exceeds Nyquist. Move continuously to a direct host section.
            let fraction = phi * CLOCK / (PI * host);
            let f = ((fraction - 0.26) / 0.08).clamp(0., 1.);
            let anchor = (phi * 0.55).min(PI * (0.32 * host).min(15000.) / CLOCK);
            let direct = Section::new(warp(anchor, host), damping);
            return Self::High(local, direct, gain, f * f * (3. - 2. * f));
        }
        if mode == 4 && sr != CLOCK {
            // The tapped band state has a gain proportional to 1/N.
            let reference = Section::new(phi.tan(), damping);
            gain *= local.feed() / reference.feed();
        }
        Self::Pair(local, mode, gain)
    }
    #[inline]
    fn run(self, state: &mut [f32; 8], history: &mut [f32; 3], twice: bool, x: f32) -> f32 {
        // Select the circuit once for both oversampling taps.
        #[inline(always)]
        fn taps(
            history: &mut [f32; 3],
            twice: bool,
            x: f32,
            mut tick: impl FnMut(f32) -> f32,
        ) -> f32 {
            if twice {
                let [a, b, d] = *history;
                tick((5. * x + 15. * a - 5. * b + d) * (1. / 16.));
                *history = [x, a, b];
            }
            tick(x)
        }
        match self {
            Self::High(section, _, gain, _) | Self::Pair(section, 5, gain) => {
                taps(history, twice, x, |x| {
                    let a = section.high(&mut state[0..2], gain * x);
                    section.high(&mut state[2..4], a)
                })
            }
            Self::Pair(section, mode, gain) => taps(history, twice, x, |x| {
                let first = section.run(&mut state[0..3], x * gain, mode);
                if mode == 0 {
                    first
                } else {
                    section.run(&mut state[3..6], first, mode)
                }
            }),
            Self::Ladder(l) => taps(history, twice, x, |x| l.run(state, x)),
            Self::Split(lo, hi, gain) => taps(history, twice, x, |x| {
                lo.run(&mut state[0..3], x, 0) + hi.high(&mut state[3..5], x * gain)
            }),
        }
    }
}

impl Filter {
    pub(super) fn retrigger(&mut self) {
        self.env.retrigger();
    }
    pub(crate) fn process(
        &mut self,
        p: &mut Sweep,
        held: bool,
        lfo: f32,
        amp_gain: f32,
        frame: &mut [f32; 2],
    ) {
        self.tick(p, held, lfo, amp_gain, frame, false)
    }
    pub(crate) fn process_samples(
        &mut self,
        p: &mut Sweep,
        held: bool,
        cutoff: &[f32],
        amps: &[f32],
        frames: &mut [[f32; 2]],
    ) {
        if frames.len() != 8 || (p.drive == 0 && p.mode != 2) {
            for (i, frame) in frames.iter_mut().enumerate() {
                self.process(p, held, cutoff[i], amps[i], frame);
            }
            return;
        }
        // Cutoff and oversampled feedback stay in time order. Both DC
        // lanes must start together if stereo begins within this group.
        if !self.stereo {
            self.dc[1] = self.dc[0];
        }
        for (i, frame) in frames.iter_mut().enumerate() {
            self.tick(p, held, cutoff[i], amps[i], frame, true);
        }
        let x: [f32; 16] = std::array::from_fn(|i| frames[i / 2][i % 2]);
        let wet = drive_group(x, p.mode == 2, p.drive);
        let makeup = if p.mode == 2 {
            p.makeup.unwrap_or_else(|| ladder_makeup(p.resonance))
        } else {
            1.
        };
        for (pair, frame) in wet.chunks_exact(2).zip(frames) {
            for c in 0..2 {
                let value = pair[c] * makeup;
                self.dc[c] += (2. * PI * 6. / p.sr) * (value - self.dc[c]);
                frame[c] = value - self.dc[c];
            }
        }
    }
    fn tick(
        &mut self,
        p: &mut Sweep,
        held: bool,
        lfo: f32,
        amp_gain: f32,
        frame: &mut [f32; 2],
        raw: bool,
    ) {
        let env = self.env.tick(&p.curve, held);
        let twice = p.sr < 65000.;
        // Each note gets a fresh sweep per render span. The control clock
        // is slower than audio, so even moving cutoffs repeat for several
        // frames. Only reuse coefficients for exactly the same cutoff.
        let base = p.base + env * p.depth + lfo * 127.;
        let circuit = match p.last {
            Some((previous, c)) if previous == base => c,
            _ => {
                let c = Circuit::new(p, base);
                p.last = Some((base, c));
                c
            }
        };
        let makeup = if p.mode == 2 {
            p.makeup.unwrap_or_else(|| ladder_makeup(p.resonance))
        } else {
            1.
        };
        // Both lanes start in the same state. Defer the right lane only
        // until the first distinct input, even across a live patch edit.
        // Once split, matching inputs do not imply matching filter tails.
        if !self.stereo && frame[0].to_bits() != frame[1].to_bits() {
            self.state[1] = self.state[0];
            self.history[1] = self.history[0];
            self.dc[1] = self.dc[0];
            self.stereo = true;
        }
        let channels = if self.stereo { 2 } else { 1 };
        for (c, out) in frame[..channels].iter_mut().enumerate() {
            let x = *out * VOICE_SCALE;
            let state = &mut self.state[c];
            let mut wet = circuit.run(state, &mut self.history[c], twice, x);
            if let Circuit::High(_, direct, gain, mix) = circuit {
                let b = direct.high(&mut state[4..6], x * gain);
                let top = direct.high(&mut state[6..8], b);
                wet = interp(mix, wet, top);
            }
            let y = wet * (amp_gain / VOICE_SCALE);
            if raw || p.drive == 0 && p.mode != 2 {
                *out = y;
                continue;
            }
            let wet = drive(y, p.mode == 2, p.drive) * makeup;
            self.dc[c] += (2. * PI * 6. / p.sr) * (wet - self.dc[c]);
            *out = wet - self.dc[c];
        }
        if !self.stereo {
            frame[1] = frame[0];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn moving_ladder_matches_direct_endpoint_evaluation() {
        for sr in [88200., 96000., 192000.] {
            let sr = std::hint::black_box(sr);
            let mut cache = None;
            for i in -2000..4000 {
                let base = i as f32 / 32.;
                let actual = Ladder::new(base, 0.83, sr, &mut cache);
                let idx = ((0.3608301 + 0.0079301 * base) * 128.).clamp(0., 128.);
                let a = Ladder::at(idx.floor(), sr);
                let b = Ladder::at(idx.ceil(), sr);
                let u = idx.fract();
                assert_eq!(actual.step, interp(u, a.step, b.step));
                assert_eq!(actual.lag, interp(u, a.lag, b.lag));
                assert_eq!(actual.feedback, 0.83 * interp(u, a.feedback, b.feedback));
            }
        }
    }

    #[test]
    fn settled_reference_at_1800_hz() {
        // Independent, low-level impulse measurements, cutoff 82, resonance 64.
        for (mode, (re, im)) in [
            (-0.908521, -1.210689),
            (-0.691428, 1.110918),
            (-0.345985, 0.171173),
            (0.297670, 0.044154),
            (1.312694, -1.231501),
            (-1.659607, 1.556958),
        ]
        .into_iter()
        .enumerate()
        {
            for sr in [CLOCK, 44100., 48000., 96000.] {
                let mut p = params(mode as u8, sr);
                p.base = cutoff_word(82.);
                p.resonance = 64. / 127.;
                let mut p = p.note(60, 1.);
                let mut state = Filter::default();
                let mut h = [0f64; 2];
                for i in 0..(sr * 0.37) as usize {
                    let mut frame = [if i == 0 { 1. / (32. * VOICE_SCALE) } else { 0. }, 0.];
                    state.tick(&mut p, true, 0., 1., &mut frame, true);
                    assert_eq!(frame[1], 0.);
                    let y = (frame[0] * 32. * VOICE_SCALE) as f64;
                    let (s, c) = (-std::f64::consts::TAU * 1800. * i as f64 / sr as f64).sin_cos();
                    h[0] += c * y;
                    h[1] += s * y;
                }
                let tolerance = if sr == CLOCK { 0.0004 } else { 0.05 };
                assert!(
                    (h[0] - re).hypot(h[1] - im) < tolerance,
                    "{mode} {sr} {h:?}"
                );
            }
        }
    }

    #[test]
    fn asymmetric_drive_harmonics() {
        // A pure sine should acquire the even harmonics of the LP drive
        // without turning the nearly symmetric ladder drive into a rectifier.
        for is_ladder in [false, true] {
            let mut h = [0f32; 2];
            for i in 0..1024 {
                let phase = 2. * PI * i as f32 / 1024.;
                let wet = drive(0.05 * phase.sin(), is_ladder, 1);
                h[0] += phase.sin() * wet;
                h[1] += (2. * phase).cos() * wet;
            }
            let second = 20. * (h[1] / h[0]).abs().log10();
            if is_ladder {
                assert!(second < -35., "{second}");
            } else {
                assert!((-25. ..-19.).contains(&second), "{second}");
            }
        }
    }

    #[test]
    fn ladder_resonates_but_releases_with_amp() {
        for sr in [44100., 48000., 96000.] {
            for raw in [80, 96, 112, 127] {
                let mut f = Filter::default();
                let mut p = params(2, sr);
                p.resonance = raw as f32 / 127.;
                let mut peak = 0f32;
                let mut prev = 0.;
                let mut cycles = 0;
                for j in 0..sr as usize {
                    let mut x = [if j == 0 { 0.2 } else { 0. }, 0.];
                    let t = j as f32 / sr;
                    let held = t < 0.8;
                    f.process(&mut p, held, 0., if held { 1. } else { 0. }, &mut x);
                    assert!(x[0].abs() < 0.5 && x[1] == 0.);
                    if t >= 0.6 && held {
                        peak = peak.max(x[0].abs());
                        if prev < 0. && x[0] >= 0. {
                            cycles += 1;
                        }
                    }
                    prev = x[0];
                }
                if raw == 80 {
                    assert!(peak < 1e-5, "{peak}");
                } else {
                    assert!(peak > 0.01, "{raw}: {peak}");
                    assert!((170..=180).contains(&cycles), "{raw}: {cycles}");
                }
                assert!(prev.abs() < 1e-5);
            }
        }
    }
    fn params(mode: u8, sr: f32) -> Sweep {
        Sweep {
            mode,
            drive: 0,
            base: 20.,
            track: 1.,
            velocity: true,
            depth: 0.,
            resonance: 0.,
            curve: voice::Adr::filter(6, 127, 0, sr),
            sr,
            last: None,
            ladder: None,
            makeup: None,
        }
    }
    #[test]
    fn grouped_drive_matches_scalar_through_stereo_transition() {
        for sr in [44100., 96000.] {
            for mode in 0..6 {
                for drive in 0..4 {
                    let mut p = params(mode, sr);
                    p.drive = drive;
                    p.resonance = 0.62;
                    p.depth = 18.;
                    let mut q = p;
                    let (mut a, mut b) = (Filter::default(), Filter::default());
                    let mut start = 0;
                    for n in [8, 3, 8, 8, 7, 8, 1] {
                        let held = start < 24;
                        let mut frames = [[0.; 2]; 8];
                        let mut cutoff = [0.; 8];
                        let mut amps = [0.; 8];
                        for i in 0..n {
                            let t = (start + i) as f32;
                            let x = (t * 0.51).sin() * 0.13;
                            frames[i] = [x, if t < 15. { x } else { -x * 0.4 }];
                            cutoff[i] = t * 0.005;
                            amps[i] = 1. - t * 0.018;
                        }
                        let mut expected = frames;
                        for i in 0..n {
                            a.process(&mut p, held, cutoff[i], amps[i], &mut expected[i]);
                        }
                        b.process_samples(&mut q, held, &cutoff, &amps, &mut frames[..n]);
                        assert_eq!(
                            frames.map(|f| f.map(f32::to_bits)),
                            expected.map(|f| f.map(f32::to_bits))
                        );
                        start += n;
                    }
                }
            }
        }
    }

    #[test]
    fn cutoff_slopes() {
        let mut response = [0.; 6];
        for (i, r) in response.iter_mut().enumerate() {
            let mut filter = Filter::default();
            let mut params = params(i as u8, 48000.);
            for j in 0..4800 {
                let mut x = [(PI * 2. * 3000. * j as f32 / 48000.).sin() * 0.001; 2];
                filter.process(&mut params, true, 0., 1., &mut x);
                if j >= 2400 {
                    *r += x[0] * x[0];
                }
            }
        }
        assert!(response[5] > response[0] * 20. && response[0] > response[1] * 40.);
        assert!(response[4] > response[1] && response[3] > response[1]);
    }

    #[test]
    fn shared_filter_matches_uncached_stereo_across_a_pan_change() {
        for sr in [44100., 96000.] {
            for mode in 0..6 {
                let mut p = params(mode, sr);
                p.drive = 2;
                p.depth = 36.;
                let mut shared = Filter::default();
                let mut separate = Filter {
                    stereo: true,
                    ..Filter::default()
                };
                for i in 0..300 {
                    let x = (i as f32 * 0.1).sin() * 0.03;
                    let mut a = [x, if i == 143 { -x } else { x }];
                    let mut b = a;
                    let lfo = (i / 17) as f32 * 0.01;
                    let mut uncached = p;
                    uncached.last = None;
                    uncached.ladder = None;
                    shared.process(&mut p, i < 210, lfo, 1., &mut a);
                    separate.process(&mut uncached, i < 210, lfo, 1., &mut b);
                    assert_eq!(a.map(f32::to_bits), b.map(f32::to_bits));
                }
            }
        }
    }
    #[test]
    fn sweep_extremes_and_release() {
        for sr in [44100., 48000., 96000.] {
            for mode in 0..6 {
                let mut f = Filter::default();
                let mut p = params(mode, sr);
                p.resonance = 1.;
                p.drive = 3;
                p.depth = 127.;
                assert!(p.note(72, 0.4).depth < p.note(60, 1.).depth);
                assert_eq!(p.note(72, 1.).base, 32.);
                for i in 0..12000 {
                    let mut x = [(i as f32 * 0.13).sin(), 0.];
                    f.process(&mut p, i < 6000, (i as f32 * 0.004).sin(), 1., &mut x);
                    assert!(x[0].abs() < 3. && x[1] == 0.);
                }
                assert!(f.env.level() < 0.00001)
            }
        }
    }
    #[test]
    #[ignore]
    fn synth_filter_taps() {
        use std::{env, fs, path::PathBuf};
        let path = PathBuf::from(env::var("EMBER_SYNTH_FILTER_LAB").unwrap());
        for line in fs::read_to_string(path.join("ember.txt")).unwrap().lines() {
            let args: Vec<_> = line.split_whitespace().collect();
            let [source, dest, kind, cut, res, drive_index, sr, tap] = args[..] else {
                panic!("{line}")
            };
            let mut p = params(kind.parse().unwrap(), sr.parse().unwrap());
            p.base = cutoff_word(cut.parse().unwrap());
            p.resonance = res.parse::<f32>().unwrap() / 127.;
            p.drive = drive_index.parse().unwrap();
            let mut p = p.note(60, 1.);
            let input = fs::read(path.join(source)).unwrap();
            let mut output = Vec::with_capacity(input.len());
            let mut filter = Filter::default();
            for frame in input.chunks_exact(8) {
                let mut x = std::array::from_fn(|i| {
                    f32::from_le_bytes(frame[4 * i..4 * i + 4].try_into().unwrap()) / VOICE_SCALE
                });
                match tap {
                    "core" => filter.tick(&mut p, true, 0., 1., &mut x, true),
                    "drive" => {
                        x = x.map(|v| {
                            drive(v, p.mode == 2, p.drive)
                                * if p.mode == 2 {
                                    ladder_makeup(p.resonance)
                                } else {
                                    1.
                                }
                        })
                    }
                    "chain" => filter.process(&mut p, true, 0., 1., &mut x),
                    _ => panic!("{line}"),
                }
                for v in x {
                    assert!(v.is_finite(), "{dest}");
                    output.extend((v * VOICE_SCALE).to_le_bytes());
                }
            }
            fs::write(path.join(dest), output).unwrap();
        }
    }
}
