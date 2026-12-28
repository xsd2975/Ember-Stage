//! Conversion from the doubled SY voice clock to a host frame.
//! Noise, FM and Wave can generate their own samples ahead of the current host
//! frame. No host input is read ahead. Changes in modulation reach the
//! centre tap after at most 32 source frames (0.37 ms).
pub(super) const SOURCE: f64 = 86804.6875;
const PHASES: usize = 256;
const TAPS: usize = 64;
const CENTRE: usize = TAPS / 2 - 1;

const PAD: usize = 16;
type Kernel = Vec<[f32; TAPS + 2 * PAD]>;
fn kernels() -> &'static [Kernel; 5] {
    static FILTERS: std::sync::OnceLock<[Kernel; 5]> = std::sync::OnceLock::new();
    FILTERS.get_or_init(|| {
        [1., 0.54, 0.50, 0.35, 0.2].map(|cut: f64| {
            (0..PHASES)
                .map(|i| {
                    let mut row: [f32; TAPS] = std::array::from_fn(|j| {
                        let t = j as f64 - CENTRE as f64 - i as f64 / PHASES as f64;
                        let x = std::f64::consts::PI * t;
                        let a = x * 2. / TAPS as f64;
                        let window = 0.42 + 0.5 * a.cos() + 0.08 * (2. * a).cos();
                        (window * if t == 0. { cut } else { (x * cut).sin() / x }) as f32
                    });
                    let gain = row.iter().sum::<f32>().recip();
                    for v in &mut row {
                        *v *= gain;
                    }
                    let mut padded = [0.; TAPS + 2 * PAD];
                    padded[PAD..PAD + TAPS].copy_from_slice(&row);
                    padded
                })
                .collect()
        })
    })
}

#[derive(Clone, Copy)]
pub(crate) struct Converter {
    // Mirror the ring so all 64 taps are contiguous even across a wrap.
    ring: [[f32; 2]; TAPS * 2],
    head: usize,
    time: f64,
}

impl Default for Converter {
    fn default() -> Self {
        Self {
            ring: [[0.; 2]; TAPS * 2],
            head: 0,
            time: (TAPS - CENTRE) as f64,
        }
    }
}

fn band(sr: f32) -> usize {
    if sr >= SOURCE as f32 {
        0
    } else if sr >= 48000. {
        1
    } else if sr >= 44100. {
        2
    } else if sr >= 32000. {
        3
    } else {
        4
    }
}

impl Converter {
    pub(crate) fn prepare() {
        kernels();
    }

    pub(crate) fn render(
        &mut self,
        sr: f32,
        stereo: bool,
        mut generate: impl FnMut() -> [f32; 2],
    ) -> [f32; 2] {
        while self.time >= 1. {
            let pair = generate();
            self.ring[self.head] = pair;
            self.ring[self.head + TAPS] = pair;
            self.head = (self.head + 1) & (TAPS - 1);
            self.time -= 1.;
        }
        let bank = band(sr);
        let phase = (self.time * PHASES as f64) as usize;
        self.time += SOURCE / sr.max(8000.) as f64;
        if bank == 0 && phase == 0 {
            return self.ring[(self.head + CENTRE) & (TAPS - 1)];
        }
        let kernel = &kernels()[bank][phase][PAD..PAD + TAPS];
        let mut value = [0.; 2];
        for (k, pair) in kernel.iter().zip(&self.ring[self.head..][..TAPS]) {
            value[0] += k * pair[0];
            if stereo {
                value[1] += k * pair[1];
            }
        }
        value
    }
}

// Sample playback can generate several host frames before the per-note
// filter. Keep only the exact source samples requested by the host clock.
pub(crate) const WIDTH: usize = 8;
const ROWS: usize = TAPS + PAD;
const PRIME: usize = TAPS - CENTRE;

#[derive(Clone)]
pub(crate) struct Stereo {
    time: f64,
    // Initial priming and at most ceil(SOURCE / 8000) new pairs per frame.
    data: [[f32; 2]; TAPS + PRIME + WIDTH * 11],
    used: usize,
    end: [usize; WIDTH],
    phase: [u8; WIDTH],
}

impl Default for Stereo {
    fn default() -> Self {
        Self {
            time: PRIME as f64,
            data: [[0.; 2]; TAPS + PRIME + WIDTH * 11],
            used: 0,
            end: [0; WIDTH],
            phase: [0; WIDTH],
        }
    }
}

// Each SIMD lane sums one output from oldest to newest, exactly as in
// Converter::render. No horizontal reduction or fused multiply-add.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx")]
unsafe fn dot8(rows: [&[f32; ROWS]; WIDTH], samples: &[[f32; 2]; ROWS]) -> [[f32; 2]; WIDTH] {
    use std::arch::x86_64::*;
    let mut l = _mm256_setzero_ps();
    let mut r = _mm256_setzero_ps();
    // Transpose eight phase kernels at a time. Zero padding aligns
    // different start positions on a common source-sample axis.
    for (chunk, pairs) in samples.chunks_exact(WIDTH).enumerate() {
        let base = chunk * WIDTH;
        // SAFETY: ROWS is a multiple of eight and all rows are that long.
        let a = rows.map(|row| unsafe { _mm256_loadu_ps(row.as_ptr().add(base)) });
        let mut u = [_mm256_setzero_ps(); WIDTH];
        let mut t = u;
        for i in [0, 2, 4, 6] {
            u[i] = _mm256_unpacklo_ps(a[i], a[i + 1]);
            u[i + 1] = _mm256_unpackhi_ps(a[i], a[i + 1]);
        }
        for i in [0, 4] {
            t[i] = _mm256_shuffle_ps::<0x44>(u[i], u[i + 2]);
            t[i + 1] = _mm256_shuffle_ps::<0xee>(u[i], u[i + 2]);
            t[i + 2] = _mm256_shuffle_ps::<0x44>(u[i + 1], u[i + 3]);
            t[i + 3] = _mm256_shuffle_ps::<0xee>(u[i + 1], u[i + 3]);
        }
        for i in 0..4 {
            u[i] = _mm256_permute2f128_ps::<0x20>(t[i], t[i + 4]);
            u[i + 4] = _mm256_permute2f128_ps::<0x31>(t[i], t[i + 4]);
        }
        for (k, pair) in u.into_iter().zip(pairs) {
            l = _mm256_add_ps(l, _mm256_mul_ps(k, _mm256_set1_ps(pair[0])));
            r = _mm256_add_ps(r, _mm256_mul_ps(k, _mm256_set1_ps(pair[1])));
        }
    }
    let mut left = [0.; WIDTH];
    let mut right = [0.; WIDTH];
    // SAFETY: both arrays have exactly eight writable elements.
    unsafe {
        _mm256_storeu_ps(left.as_mut_ptr(), l);
        _mm256_storeu_ps(right.as_mut_ptr(), r);
    }
    std::array::from_fn(|i| [left[i], right[i]])
}

impl Stereo {
    #[inline]
    pub(crate) fn push(&mut self, sr: f32, i: usize, mut generate: impl FnMut() -> [f32; 2]) {
        while self.time >= 1. {
            self.data[TAPS + self.used] = generate();
            self.used += 1;
            self.time -= 1.;
        }
        self.end[i] = self.used;
        self.phase[i] = (self.time * PHASES as f64) as u8;
        self.time += SOURCE / sr.max(8000.) as f64;
    }

    pub(crate) fn finish(&mut self, sr: f32, n: usize) -> [[f32; 2]; WIDTH] {
        let bank = band(sr);
        let result = self.convolve(bank, n);
        self.data.copy_within(self.used..self.used + TAPS, 0);
        self.used = 0;
        result
    }

    fn convolve(&mut self, bank: usize, n: usize) -> [[f32; 2]; WIDTH] {
        #[cfg(target_arch = "x86_64")]
        if n == WIDTH
            && self.used - self.end[0] <= PAD
            && (bank != 0 || !self.phase.contains(&0))
            && is_x86_feature_detected!("avx")
        {
            let table = &kernels()[bank];
            let rows = std::array::from_fn(|i| {
                let start = PAD - (self.end[i] - self.end[0]);
                table[self.phase[i] as usize][start..start + ROWS]
                    .try_into()
                    .unwrap()
            });
            // The last vector may extend past the final tap. Never generate
            // future source samples just to fill these extra SIMD lanes.
            let end = self.end[0] + ROWS;
            self.data[self.used + TAPS..end].fill([0.; 2]);
            let samples = self.data[self.end[0]..end].try_into().unwrap();
            // SAFETY: checked AVX above. Both dimensions are fixed by the types.
            return unsafe { dot8(rows, samples) };
        }
        let mut out = [[0.; 2]; WIDTH];
        for (i, y) in out[..n].iter_mut().enumerate() {
            let pos = self.end[i];
            if bank == 0 && self.phase[i] == 0 {
                *y = self.data[pos + CENTRE];
                continue;
            }
            let k = &kernels()[bank][self.phase[i] as usize][PAD..PAD + TAPS];
            for (w, x) in k.iter().zip(&self.data[pos..pos + TAPS]) {
                y[0] += w * x[0];
                y[1] += w * x[1];
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batched_stereo_matches_every_scalar_frame() {
        fn next(seed: &mut u32) -> [f32; 2] {
            std::array::from_fn(|_| {
                *seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                *seed as i32 as f32 / 2147483648.
            })
        }
        let mut scalar = Converter::default();
        let mut batch = Stereo::default();
        let (mut a, mut b) = (1, 1);
        // Include the direct centre tap, changing rates with history, odd
        // partial groups, and a clock too slow for the padded AVX window.
        for sr in [
            48000.,
            44100.,
            32000.,
            8000.,
            96000.,
            192000.,
            86000.,
            48000.,
            SOURCE as f32,
        ] {
            for block in 0..512 {
                let count = if block % 3 == 0 {
                    1 + block % WIDTH
                } else {
                    WIDTH
                };
                let mut expected = [[0.; 2]; WIDTH];
                for (i, out) in expected[..count].iter_mut().enumerate() {
                    *out = scalar.render(sr, true, || next(&mut a));
                    batch.push(sr, i, || next(&mut b));
                }
                let result = batch.finish(sr, count);
                assert_eq!(a, b, "source read ahead at {sr}, block {block}");
                assert_eq!(
                    result.map(|x| x.map(f32::to_bits)),
                    expected.map(|x| x.map(f32::to_bits)),
                    "{sr}, block {block}"
                );
            }
        }
    }

    #[test]
    fn converter_follows_clock_without_delaying_first_sample() {
        for sr in [SOURCE, 2. * SOURCE, 44100., 48000., 96000.] {
            let mut bank = Converter::default();
            let mut count = 0;
            for i in 0..4096 {
                let y = bank.render(sr as f32, false, || {
                    count += 1;
                    [count as f32, 0.]
                });
                if sr == SOURCE || (sr == 2. * SOURCE && i % 2 == 0) {
                    assert_eq!(y, [(1. + i as f64 * SOURCE / sr) as f32, 0.]);
                }
            }
            assert_eq!(
                count,
                TAPS - CENTRE + (4095. * SOURCE / sr).floor() as usize
            );
        }
    }

    #[test]
    fn rejects_high_sidebands() {
        for sr in [44100., 48000.] {
            let mut bank = Converter::default();
            let mut step = 0.;
            let mut energy = [0.; 2];
            for i in 0..2200 {
                let y = bank.render(sr, true, || {
                    let t: f64 = step * std::f64::consts::TAU / SOURCE;
                    step += 1.;
                    [(18000. * t).sin() as f32, (29000. * t).sin() as f32]
                });
                if i >= 200 {
                    for j in 0..2 {
                        energy[j] += y[j] * y[j];
                    }
                }
            }
            assert!((energy[0] - 1000.).abs() < 8.);
            assert!(energy[1] < 0.001);
        }
    }
}
