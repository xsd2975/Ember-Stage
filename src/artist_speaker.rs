//! Cabinet models for the three pairs of Amp modes. One bank per loaded
//! library. Only the user's local Stage 4 OS archive supplies the coefficients.
//! Measurement and rate conversion assumptions are in Cabinet-calibration.md.
use std::f64::consts::PI;
#[path = "artist_cab_clock.rs"]
mod time;
pub(super) use time::Stream;

const CLOCK: f64 = 43402.34375;
const RATES: &[f64] = &[
    8000.,
    11025.,
    12000.,
    16000.,
    22050.,
    24000.,
    32000.,
    CLOCK,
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
// Ordinary host rates use the clocked model. Keep a compact direct FIR
// for 8 through 24 kHz, and exercise the full-length FIR in lab tests.
const HISTORY: usize = if cfg!(test) { 4096 } else { 1024 };
const DURATION: f64 = 0.018;

struct Source {
    fir: usize,
    gain: usize,
    sections: usize,
    delay: usize,
    lead: usize,
}

// v1.68 CODE offsets. Piano and organ use signed fixed point with a
// separate exponent per numerator. Synth uses 32-bit floating point.
const SOURCES: [Source; 6] = [
    Source {
        fir: 0x53dcf4,
        gain: 0x205688,
        sections: 12,
        delay: 105,
        lead: 4,
    },
    Source {
        fir: 0x53ba14,
        gain: 0x205698,
        sections: 10,
        delay: 130,
        lead: 7,
    },
    Source {
        fir: 0x53dfb8,
        gain: 0x205690,
        sections: 12,
        delay: 99,
        lead: 14,
    },
    Source {
        fir: 0x4428f4,
        gain: 0x205630,
        sections: 12,
        delay: 114,
        lead: 8,
    },
    Source {
        fir: 0x4420cc,
        gain: 0x205634,
        sections: 12,
        delay: 114,
        lead: 14,
    },
    Source {
        fir: 0x442bdc,
        gain: 0x205614,
        sections: 12,
        delay: 121,
        lead: 28,
    },
];

impl Source {
    fn model(&self, image: &[u8], synth: bool) -> Option<time::Model> {
        let word = |at: usize| Some(u32::from_le_bytes(image.get(at..at + 4)?.try_into().ok()?));
        let scalar = |at: usize| {
            let bits = word(at)?;
            let x = if synth {
                f32::from_bits(bits) as f64
            } else {
                if bits >> 24 != 0 {
                    return None;
                }
                ((bits << 8) as i32 as f64) / 2147483648.
            };
            // The Small cascade includes a numerator coefficient near -233.
            (x.abs() <= 256.).then_some(x)
        };
        let mut h = vec![0.; if synth { 2048 } else { 1024 }];
        for (i, s) in h[..self.delay].iter_mut().enumerate() {
            *s = scalar(self.fir + 4 * i)?;
        }
        let gain = scalar(self.gain)?;
        let mut sos = Vec::with_capacity(self.sections);
        h[self.delay] = gain;
        for section in 0..self.sections {
            let (base, scale, pole) = if synth {
                (self.fir - 0x120 + section * 20, 1., 1.)
            } else {
                let base = self.fir + 4 * self.delay + section * 24;
                let exponent = word(base + 20)?;
                if exponent > 4 {
                    return None;
                }
                (base, (1 << exponent) as f64, 2.)
            };
            let b0 = scalar(base)? * scale;
            let b1 = scalar(base + 4)? * scale;
            let b2 = scalar(base + 12)? * scale;
            let a1 = scalar(base + 8)? * pole;
            let a2 = scalar(base + 16)?;
            if a2.abs() >= 1. || a1.abs() >= 1. + a2 {
                return None;
            }
            sos.push([b0, b1, b2, a1, a2]);
            let (mut d1, mut d2) = (0., 0.);
            for s in &mut h[self.delay..] {
                let input = *s;
                *s = b0 * input + d1;
                d1 = b1 * input - a1 * *s + d2;
                d2 = b2 * input - a2 * *s;
            }
        }
        // Reject misidentified layouts and unstable or corrupt responses.
        let energy = h.iter().map(|x| x * x).sum::<f64>();
        (0.01..0.5)
            .contains(&energy)
            .then(|| time::Model::new(h, self.delay, self.lead, sos, gain, synth))
    }
}

// Symmetric windowed sinc for offline IR conversion. Zero time remains
// sample zero. Compensate for the changed impulse density, not peak height.
const PHASES: usize = 512;
const LOBES: usize = 32;
fn sinc_table() -> Vec<f64> {
    (0..=PHASES * LOBES)
        .map(|i| {
            if i == 0 {
                return 1.;
            }
            let a = PI * i as f64 / PHASES as f64;
            let w = a / LOBES as f64;
            (a.sin() / a) * (0.42 + 0.5 * w.cos() + 0.08 * (2. * w).cos())
        })
        .collect()
}

fn resample(h: &[f64], source: f64, host: f64, table: &[f64]) -> Box<[f32]> {
    let count = ((host * DURATION).ceil() as usize).next_multiple_of(8);
    let stride = source / host;
    let cutoff = (1. / stride).min(1.);
    let radius = LOBES as f64 / cutoff;
    let mut out = vec![0.; count];
    for (i, value) in out.iter_mut().enumerate() {
        let t = i as f64 * stride;
        let first = (t - radius).ceil().max(0.) as usize;
        let last = ((t + radius).floor() as usize + 1).min(h.len());
        let mut sum = 0.;
        for (j, &tap) in h[first..last].iter().enumerate() {
            let phase = ((first + j) as f64 - t).abs() * cutoff * PHASES as f64;
            let k = (phase as usize).min(table.len() - 2);
            sum += tap * (table[k] + (phase - k as f64) * (table[k + 1] - table[k]));
        }
        *value = (sum * stride * cutoff) as f32;
    }
    out.into_boxed_slice()
}

pub(super) struct Bank {
    responses: Vec<[Box<[f32]>; 6]>,
    models: Vec<time::Model>,
}

impl Bank {
    pub(super) fn read(code: &[u8]) -> Option<Self> {
        let models = SOURCES
            .iter()
            .enumerate()
            .map(|(i, s)| s.model(code, i >= 3))
            .collect::<Option<Vec<_>>>()?;
        let table = sinc_table();
        let responses = RATES
            .iter()
            .take_while(|&&rate| cfg!(test) || rate <= 48000.)
            .map(|&sr| {
                std::array::from_fn(|i| {
                    let rate = if i >= 3 { CLOCK * 2. } else { CLOCK };
                    resample(&models[i].impulse, rate, sr, &table)
                })
            })
            .collect();
        Some(Self { responses, models })
    }

    pub(super) fn clock(&self, sr: f32, synth: bool, kind: u8) -> Option<time::Path<'_>> {
        if !(1..=6).contains(&kind) || !(32_000.0..=192_000.0).contains(&sr) {
            return None;
        }
        let n = (kind as usize - 1) / 2 + if synth { 3 } else { 0 };
        self.models[n].path(sr)
    }

    pub(super) fn kernel(&self, sr: f32, synth: bool, kind: u8) -> Option<&[f32]> {
        if !(1..=6).contains(&kind) {
            return None;
        }
        let index = RATES.iter().position(|&x| (sr - x as f32).abs() < 1.)?;
        let family = (kind as usize - 1) / 2 + if synth { 3 } else { 0 };
        Some(&self.responses.get(index)?[family])
    }
}

pub(super) struct State {
    data: [Vec<f32>; 2],
    pos: usize,
    family: Option<u8>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            data: std::array::from_fn(|_| vec![0.; 2 * HISTORY]),
            pos: 0,
            family: None,
        }
    }
}

impl State {
    #[cfg(test)]
    pub(super) fn active(&self) -> bool {
        self.family.is_some()
    }
    pub(super) fn reset(&mut self) {
        if self.family.take().is_some() {
            self.data[0].fill(0.);
            self.data[1].fill(0.);
            self.pos = 0;
        }
    }

    pub(super) fn push(&mut self, kind: u8, frame: [f32; 2]) {
        let family = (kind - 1) / 2;
        if self.family != Some(family) {
            self.reset();
            self.family = Some(family);
        }
        self.pos = self.pos.wrapping_sub(1) & (HISTORY - 1);
        for (sample, buf) in frame.into_iter().zip(&mut self.data) {
            buf[self.pos] = sample;
            buf[self.pos + HISTORY] = sample;
        }
    }

    pub(super) fn tick(&mut self, kind: u8, h: &[f32], x: &mut [f32; 2]) {
        self.push(kind, *x);
        for (sample, buf) in x.iter_mut().zip(&self.data) {
            // Keep each lane in temporal order and leave SIMD contraction
            // to the compiler. Kernels are padded to whole groups of eight.
            let mut lanes = [0.; 8];
            let y = &buf[self.pos..self.pos + h.len()];
            for (history, taps) in y.chunks_exact(8).zip(h.chunks_exact(8)) {
                for j in 0..8 {
                    lanes[j] += history[j] * taps[j];
                }
            }
            *sample = lanes.iter().sum();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_bad_image_and_handles_all_rates() {
        assert!(Bank::read(&[]).is_none());
        assert!(Bank::read(&vec![0; 0x540000]).is_none());
        assert!(RATES.iter().all(|sr| sr * DURATION < (HISTORY - 8) as f64));
    }

    #[test]
    fn speaker_history_wrap_reset_and_isolation() {
        let mut s = State::default();
        for n in 0..HISTORY + 20 {
            let mut x = [(n == HISTORY - 3) as u8 as f32, 0.];
            s.tick(1, &[1., 2., 3., 4., 5., 6., 7., 8.], &mut x);
            let d = n as i32 - (HISTORY - 3) as i32;
            assert_eq!(
                x,
                [
                    if (0..8).contains(&d) {
                        (d + 1) as f32
                    } else {
                        0.
                    },
                    0.
                ]
            );
        }
        let mut x = [1., -1.];
        s.tick(1, &[1.; 8], &mut x);
        x.fill(0.);
        s.tick(3, &[1.; 8], &mut x);
        assert_eq!(x, [0.; 2]);
    }
}
