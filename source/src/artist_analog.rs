//! Analog voice kernels in cycles. Numerical references: nd-matrix-1's
//! synth-stage-models, synth-p-writer, synth-pure-waves and synth-shape-saw
//! measurements. Host-rate anti-aliasing and voice allocation are approximate.
use super::{advance, saw, shape::edge_fade, wave::Tuning, SUPER_START};
use std::f32::consts::{FRAC_1_SQRT_2, PI, TAU};

// Flat, dry C4 at velocity 100 in the isolated Saw and FM-I probes.
pub(super) const GAIN: f32 = 0.344;

// Fitted to falling zero crossings of dry Pure saws on 48 successive
// channels, ascending and descending MIDI 40..87. The kernel includes
// the first channel's tuning, so only the relative offset is needed.
pub(super) fn relative_cents(channel: usize) -> f32 {
    const CENTS: [f32; super::CHANNELS] = [
        0.913, -0.530, 0.217, -0.028, 0.794, 0.531, -0.086, -0.950, 0.652, -0.110, 0.234, 0.592,
        0.855, 0.483, -0.639, -0.186, 0.884, 0.846, -0.177, 0.799, -0.871, -0.290, 0.635, -0.968,
        -0.713, -0.586, -0.594, 0.211, -0.449, -0.594, -0.956, 0.501, -0.108, 0.875, -0.067,
        -0.161, 0.702, 0.051, -0.587, 0.349, 0.686, -0.948, 0.368, -0.238, 0.673, 0.006, 0.425,
        -0.140,
    ];
    CENTS[channel] - CENTS[0]
}

// The 16-channel phase ramp repeats on the other two DSPs. With Unison
// off, center and hard left read the first lane, hard right the second.
pub(super) fn pure_phases(channel: usize, lane: u8, unison: u8) -> [f32; 16] {
    let k = (channel % 16) as f32;
    let (a, b) = (k * 0.095775, k * 0.243385);
    let mut phases = [0.; 16];
    for (i, v) in [a, b, -a, -b].into_iter().enumerate() {
        phases[2 * i] = v.rem_euclid(1.);
    }
    if unison == 0 && lane == 2 {
        phases[0] = phases[2];
    }
    phases
}

#[inline]
fn parabola(x: f32, width: f32, amplitude: f32) -> f32 {
    let p = x.rem_euclid(1.);
    let corner = (1. - p.min(1. - p) / width).max(0.);
    (2. * p - 1.).powi(2) - amplitude * corner.powi(3)
}

#[inline]
fn triangle(t: f32, width: f32, bend: f32) -> f32 {
    let shift = 0.5 * (1. - bend);
    let a = width * (4. / 3.);
    (parabola(t, width, a) - parabola(t + shift, width, a * (4. / 3.))) / (1. - bend * bend)
}

#[inline]
fn pulse(x: f32, a: f32, width: f32) -> f32 {
    saw((x + 1. - width).fract(), a) - saw(x, a)
}

#[inline]
fn shaped(wave: u8, x: f32, a: f32, ctrl: f32) -> f32 {
    let gain = edge_fade(a);
    let y = match wave {
        0 => triangle(x, a, ctrl * (1. - 1.5 * a).max(0.)),
        1 => -0.5 * (saw(x, a) + saw((x + 1. - 0.5 * ctrl).fract(), a)),
        2 => {
            let skew = ctrl.min((1. - 5.5 * a).max(0.));
            0.7 * pulse((1. - x).fract(), a, 0.5 * (1. - skew))
        }
        3 => {
            // Variable width half-cosine pulse with its analytic mean removed.
            let w = (2. + 14. * ctrl * ctrl).min((0.1815 / a).max(2.));
            let x = x.min(1. - x);
            let corner = (1. - (x - 0.5 / w).abs() / a).max(0.).powi(3);
            2. * ((PI * (w * x).min(0.5)).cos() - 2. / (PI * w) + PI * w * a * corner / 6.)
        }
        _ => {
            let r = a * (4. / 3.);
            let sum = parabola(x, a, r) + parabola(x - 0.5 * ctrl, a, r);
            (sum - (2. / 3.) * (1. - a * a)) / (1. - ctrl + 0.25 * ctrl * ctrl)
        }
    };
    y * gain
}

// A smooth gate around a half-cycle boundary. Width is the active fraction of
// the cycle, with separate edges for sync resets and slave oscillator wraps.
#[inline]
fn gate(x: f32, width: f32, a: f32) -> f32 {
    let distance = (x - x.round()).abs() - 0.5 * width;
    let edge = (distance / a.min(0.25)).clamp(-1., 1.);
    0.5 + edge * (0.5 * edge.abs() - 1.)
}

// The 128-step control position spans 127 useful intervals, with
// the top one clamped. A geometric step is interpolated linearly.
#[inline]
fn sync_ratio(ctrl: f32) -> f32 {
    let u = (128. * ctrl).clamp(0., 127.);
    (u.floor() * (4. / 127.)).exp2() * (1. + 0.02207145 * u.fract())
}

#[inline]
fn sync(wave: u8, x: f32, a: f32, ctrl: f32) -> f32 {
    let h = match wave {
        7 => 2. * sync_ratio(ctrl),
        8 => 2. * sync_ratio(0.75 * ctrl),
        _ => sync_ratio(ctrl),
    };
    let slave = a * h;
    let gain = edge_fade(slave);
    let master_gain = edge_fade(a);
    let reset_width = (2. * a).min(0.5);
    let away_from_reset = 1. - gate(x, reset_width, a);
    let p = x - x.round();
    match wave {
        0 | 1 => {
            let amp = 0.5 + 0.5 * (TAU * p).cos();
            if wave == 0 {
                let mean = if h < 1.0001 {
                    0.25
                } else {
                    (PI * h).sin() / (TAU * h * (1. - h * h))
                };
                gain * (mean - amp * (TAU * p * h).cos())
            } else {
                gain * amp * triangle(p * h, slave, 0.)
            }
        }
        2 => {
            // At a partial tooth, limit the correction to the last
            // completed wrap. A separate edge handles the master reset.
            let t = (x * h).fract();
            let ramp = if x * h >= h.floor() && t >= 0.5 {
                2. * t - 1.
            } else {
                saw(t, slave.min(0.5))
            };
            let frac = h.fract();
            let reset = (1. - p.abs() / a).max(0.).powi(2);
            let y = if p >= 0. {
                ramp - (1. - frac) * reset
            } else {
                ramp - frac * reset
            };
            y * gain
        }
        3..=5 => {
            let duty: f32 = [0.5, 1. / 3., 0.1][(wave - 3) as usize];
            let limit = (2. * slave).min(0.5);
            let width = duty.max(limit);
            let high = gate(x * h - 0.5 * duty, width, slave);
            let active = 1. - (1. - high) * away_from_reset;
            let scale = [0.7, 0.8, 1.][(wave - 3) as usize];
            2. * scale * gain * master_gain * (active - width) * (duty / width)
        }
        6 | 7 => {
            let mut carrier = 1. + gain * (1. - 2. * gate(x * h, 0.5, slave));
            if wave == 7 {
                // Chop Saw 2 opens two middle half-cycles, then skips two.
                let group = gate(x * h * 0.25 - 0.25, 0.5, slave * 0.25);
                carrier *= 0.5 + edge_fade(slave * 0.25) * (group - 0.5);
            }
            let level = 0.5 + master_gain * (0.5 - x);
            let bias = 0.25 * reset_width / (1. - reset_width) - 0.5;
            (level * carrier * away_from_reset + bias) * master_gain
        }
        _ => {
            let open = 1. - gate(x + 0.25 - a, 0.5, a);
            let carrier = 1. - 2. * gate(x * h, 0.5, slave);
            ((1. + gain * carrier) * open - 0.5) * master_gain
        }
    }
}

#[inline]
fn sub(wave: u8, phase: f32, a: f32, ctrl: f32) -> f32 {
    let octaves = if wave == 1 { 4. } else { 2. };
    let root = -saw((phase * octaves).fract(), a) * edge_fade(a);
    let step = a / octaves;
    let (bottom, trim) = match wave {
        0 => (pulse(phase, step, 0.5) * edge_fade(step), 0.3),
        1 => (pulse(phase, step, 0.75) * edge_fade(step), 0.15),
        _ => ((TAU * phase).sin(), 0.),
    };
    (root + (bottom - root) * ctrl) * (1. - ctrl * trim)
}

#[inline]
fn pitched(cat: u8, wave: u8, phase: &mut [f32], d: f32, a: f32, ctrl: f32) -> f32 {
    let x = advance(phase[0] + if cat == 1 { 0. } else { a * 0.5 });
    let mut increment = d;
    let y = match cat {
        0 => match wave {
            0 => (TAU * x).sin() * edge_fade(a * 0.5),
            1 => triangle(x, a, 0.) * edge_fade(a),
            2 => -saw(x, a) * edge_fade(a),
            _ => {
                let i = (wave - 3).min(2) as usize;
                pulse(x, a, [0.5, 1. / 3., 0.1][i]) * [0.7, 0.8, 1.][i] * edge_fade(a)
            }
        },
        1 => {
            increment *= if wave == 1 { 0.25 } else { 0.5 };
            let offset = a * if wave == 1 { 0.125 } else { 0.25 };
            sub(wave, (x + offset).fract(), a, ctrl)
        }
        2 => sync(wave, x, a, ctrl),
        3 => shaped(wave, x, a, ctrl),
        _ => {
            // Misc Bell. The second oscillator is a cubed amplitude envelope.
            let ratio = sync_ratio(ctrl) * 0.5;
            let bell = (0.5 - 0.5 * (TAU * (phase[1] + a * 0.5 * ratio)).cos()).powi(3);
            phase[1] = (phase[1] + d * ratio).fract();
            -1.5 * (TAU * x).cos() * edge_fade(a) * (0.25 + edge_fade(a * ratio) * (bell - 0.25))
        }
    };
    phase[0] = advance(phase[0] + increment);
    y
}

// Each Multi stack uses two detuned lanes. The third oscillator in the
// three-pitch stacks remains on the fundamental. Selector order differs
// from the numerical oscillator IDs in the OS.
fn multi(
    wave: u8,
    level: u8,
    phases: &mut [f32; 16],
    tuning: &Tuning,
    d: f32,
    a: f32,
    ctrl: f32,
) -> [f32; 2] {
    let pitches = match wave {
        0 => [1., 1., 0.],
        1 => [1., 2., 0.],
        2 => [1., 1.5, 0.],
        3 => [1., 3., 0.],
        4 => [2., 4., 1.],
        _ => [2., 6., 1.],
    };
    let triple = pitches[2] != 0.;
    let weights = [if triple { 0.9 } else { 1. }, 0.85, 1.];
    let scale = if triple {
        1. / 3f32.sqrt()
    } else {
        FRAC_1_SQRT_2
    };
    let mut lanes = [0.; 2];
    for (j, value) in lanes.iter_mut().enumerate() {
        if j == 1 && level == 0 && !triple {
            break;
        }
        let base = tuning.ratios().get(j).copied().unwrap_or(1.);
        let detune = 1. + [0.008702, -0.008627][j] * ctrl;
        for (i, pitch) in pitches.iter().enumerate() {
            if *pitch == 0. || (level == 0 && (i == 2) != (j == 1)) {
                continue;
            }
            let ratio = base * pitch * if i == 0 { 1. } else { detune };
            let p = &mut phases[i * 2 + j];
            *value -= weights[i] * edge_fade(a * ratio) * saw(*p, (a * ratio).min(0.5));
            *p = (*p + d * ratio).fract();
        }
    }
    if level == 0 {
        return [scale * (lanes[0] + lanes[1]), 0.];
    }
    let (own, cross) = match level {
        1 => (FRAC_1_SQRT_2, FRAC_1_SQRT_2),
        2 => (0.8160883, 0.5770615),
        _ => (0.9126883, 0.407431),
    };
    [
        0.5 * scale * (own + cross) * (lanes[0] + lanes[1]),
        0.5 * scale * (own - cross) * (lanes[0] - lanes[1]),
    ]
}

pub(super) fn start_phases() -> [f32; 16] {
    // Reuse the six innermost pitches estimated from the Super saw peaks.
    let mut phases = [0.; 16];
    for (out, i) in phases.iter_mut().zip([7, 8, 9, 6, 5, 10]) {
        *out = SUPER_START[i];
    }
    phases
}

#[derive(Clone, Copy, Default)]
struct Noise {
    seed: u32,
    low: f32,
    rows: [f32; 10],
    sum: f32,
    count: u32,
}

impl Noise {
    fn white(&mut self) -> f32 {
        self.seed = self.seed.wrapping_mul(0x0bb38435).wrapping_add(0x3619636b);
        self.seed as i32 as f32 / 2147483648.
    }
    fn sample(&mut self, color: u8) -> f32 {
        let white = self.white();
        match color {
            0 => white,
            1 => {
                self.count = self.count.wrapping_add(1);
                if self.count & 1 == 0 {
                    let index = (self.count.trailing_zeros() - 1).min(9) as usize;
                    self.sum += white - self.rows[index];
                    self.rows[index] = white;
                }
                let out = 0.2 * (self.sum + self.white()) - self.low;
                self.low += 0.0015 * out;
                out
            }
            _ => {
                self.low += (white - self.low) * 0.0005;
                self.low * 64.
            }
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Noises {
    rng: [Noise; 2],
    converter: super::source::Converter,
}
impl Noises {
    pub(super) fn prepare() -> Box<[Self; super::CHANNELS]> {
        super::source::Converter::prepare();
        Box::new(std::array::from_fn(Self::new))
    }
    pub(super) fn new(slot: usize) -> Self {
        Self {
            rng: std::array::from_fn(|j| Noise {
                seed: 5 + (2 * slot + j) as u32,
                ..Noise::default()
            }),
            ..Self::default()
        }
    }

    fn sample(&mut self, color: u8, stereo: bool, sr: f32) -> [f32; 2] {
        self.converter.render(sr, stereo, || {
            let l = self.rng[0].sample(color);
            if stereo {
                let r = self.rng[1].sample(color);
                [0.6532815 * (l + r), 0.27059805 * (l - r)]
            } else {
                [l, 0.]
            }
        })
    }
}

pub(super) fn render(
    cat: u8,
    wave: u8,
    level: u8,
    phases: &mut [f32; 16],
    noise: Option<&mut Noises>,
    tuning: &Tuning,
    hz: f32,
    sr: f32,
    ctrl: f32,
) -> [f32; 2] {
    // The isolated firmware renders have their held saw at 261.7634 Hz.
    let hz = hz * 1.000527;
    let d = (hz / sr).clamp(1e-6, 0.45);
    let a = (hz / sr.min(super::wave::SY)).clamp(1e-6, 0.45);
    let out = if cat == 0 && wave < 6 && level == 0 {
        [pitched(0, wave, phases, d, a, ctrl), 0.]
    } else if cat == 5 {
        multi(wave, level, phases, tuning, d, a, ctrl)
    } else if (cat == 0 && wave == 6) || (cat == 7 && wave < 2) {
        let color = if cat == 0 { 0 } else { wave + 1 };
        noise.map_or([0.; 2], |n| n.sample(color, level != 0, sr))
    } else {
        let mut samples = [0.; 4];
        for (i, &ratio) in tuning.ratios().iter().enumerate() {
            samples[i] = pitched(cat, wave, &mut phases[2 * i..], d * ratio, a * ratio, ctrl);
        }
        tuning.mix(samples)
    };
    out.map(|v| v * GAIN)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waveform_matrix_is_distinct_and_finite() {
        for (cat, count) in [(0, 7), (1, 3), (2, 9), (3, 5), (5, 6), (7, 3)] {
            for level in 0..=3 {
                let tuning = Tuning::new(level);
                let mut group = vec![];
                for wave in 0..count {
                    let mut phase = if cat == 5 { start_phases() } else { [0.; 16] };
                    let mut noise = Noises::new(0);
                    let signal: Vec<_> = (0..4096)
                        .map(|_| {
                            render(
                                cat,
                                wave,
                                level,
                                &mut phase,
                                Some(&mut noise),
                                &tuning,
                                261.63,
                                48000.,
                                0.617,
                            )
                        })
                        .collect();
                    assert!(signal
                        .iter()
                        .flatten()
                        .all(|v| v.is_finite() && v.abs() < 3.));
                    assert!(signal.iter().any(|v| v[0].abs() > 1e-3));
                    assert_eq!(
                        signal.iter().all(|v| v[1] == 0.),
                        level == 0 || (cat == 5 && level == 1),
                        "category {cat}, wave {wave}, Unison {level}"
                    );
                    assert!(!group.contains(&signal), "category {cat}, wave {wave}");
                    group.push(signal);
                    for sr in [44100., 48000., 96000.] {
                        for hz in [8.2, 261.63, 4186., 12544., 29200.] {
                            for pos in 0..=127 {
                                let y = render(
                                    cat,
                                    wave,
                                    level,
                                    &mut phase,
                                    Some(&mut noise),
                                    &tuning,
                                    hz,
                                    sr,
                                    pos as f32 / 127.,
                                );
                                assert!(
                                    y.iter().all(|v| v.is_finite() && v.abs() < 3.),
                                    "{cat}:{wave} {y:?}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn sync_pitch_and_shape_edges() {
        assert_eq!(sync_ratio(0.), 1.);
        assert!((sync_ratio(64. / 127.) - 4.088881).abs() < 2e-6);
        assert_eq!(sync_ratio(127. / 128.), 16.);
        assert_eq!(sync_ratio(1.), 16.);
        let a = 1. / 1024.;
        assert!((shaped(1, 0.125, a, 0.) - 0.75).abs() < 1e-5);
        assert!((shaped(2, 0.875, a, 0.5) - 1.05).abs() < 1e-5);
        assert!((shaped(2, 0.125, a, 0.5) + 0.35).abs() < 1e-5);
    }

    #[test]
    fn noise_follows_source_clock_at_every_rate() {
        use super::super::source::SOURCE;
        for color in 0..3 {
            for sr in [SOURCE, 2. * SOURCE, 44100., 48000., 96000.] {
                let mut bank = Noises::new(0);
                let mut reference = bank.rng[0];
                for i in 0..4096 {
                    let y = bank.sample(color, false, sr as f32);
                    if sr == SOURCE || (sr == 2. * SOURCE && i % 2 == 0) {
                        assert_eq!(y, [reference.sample(color), 0.]);
                    }
                }
            }
        }
    }

    #[test]
    fn saw_octave_and_sub_registers() {
        // At the top of Shape Saw's control range identical half-cycles
        // cancel every odd harmonic of the original pitch.
        let a = 1. / 1024.;
        let mut half = [0., 0.];
        for i in 0..512 {
            let x = i as f32 * a;
            for (k, diff) in half.iter_mut().enumerate() {
                *diff += (shaped(1, x, a, k as f32) - shaped(1, x + 0.5, a, k as f32)).abs();
            }
        }
        assert!(half[0] > 500. && half[1] < 1e-5);
        for (w, divisor) in [(0, 2.), (1, 4.), (2, 2.)] {
            let mut phases = [0.; 2];
            let block: Vec<_> = (0..4096)
                .map(|_| pitched(1, w, &mut phases, a, a, 1.))
                .collect();
            let period = (1024. * divisor) as usize;
            assert!(block[..period / 2]
                .iter()
                .zip(&block[period / 2..])
                .any(|(a, b)| (a - b).abs() > 0.1));
            assert_eq!(&block[..4096 - period], &block[period..]);
            assert_eq!(phases[0], 0.);
        }
    }

    #[test]
    fn noise_colors_are_ordered_by_brightness() {
        let brightness: Vec<_> = (0..3)
            .map(|color| {
                let mut noise = Noise::default();
                let mut prev = 0.;
                let mut diff = 0.;
                let mut power = 0.;
                for _ in 0..48000 {
                    let x = noise.sample(color);
                    diff += (x - prev).powi(2);
                    power += x * x;
                    prev = x;
                }
                diff / power
            })
            .collect();
        assert!(brightness[0] > 1.8 && brightness[1] < 0.55 && brightness[1] > 0.05);
        assert!(brightness[2] < 0.02);
    }
}
