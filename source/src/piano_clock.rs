//! Render piano voices and the twelve SMP filter sections at their source
//! rate. Only the stereo mix passes through the final sample-rate converter.
use super::{Engine, Sample};
use crate::piano::FS;
use std::f64::consts::PI;
use std::sync::OnceLock;

const TAPS: usize = 48;
pub(super) const LATENCY: u16 = (TAPS / 2) as u16;
pub(super) const RECENT: usize = 16;
const PHASES: usize = 256;
const RATES: [f64; 6] = [FS, 32000., 24000., 22050., 16000., 8000.];

pub(super) struct Kernels {
    recording: [[i32; 6]; 256],
    output: [Vec<[f32; TAPS]>; 6],
}

fn sinc(x: f64) -> f64 {
    if x.abs() < 1e-12 {
        1.
    } else {
        x.sin() / x
    }
}

pub(super) fn prepare() -> &'static Kernels {
    static KERNELS: OnceLock<Kernels> = OnceLock::new();
    KERNELS.get_or_init(|| {
        // Measured six-sample Hamming interpolator, 256 phases. Distribute
        // DC error evenly before quantizing the multiplier coefficients.
        let recording = std::array::from_fn(|p| {
            let h: [f64; 6] = std::array::from_fn(|i| {
                let x = PI * (i as f64 - 2. - p as f64 / 256.);
                sinc(x) * (0.54 + 0.46 * (x / 3.).cos())
            });
            let dc = (1. - h.iter().sum::<f64>()) / 6.;
            h.map(|v| ((v + dc) * 8388608.).round().min(8388607.) as i32)
        });
        let output = RATES.map(|rate| {
            let cutoff = rate / FS;
            (0..=PHASES)
                .map(|i| {
                    let phase = i as f64 / PHASES as f64;
                    let w: [f64; TAPS] = std::array::from_fn(|j| {
                        let x = PI * (j as f64 - (TAPS / 2) as f64 + phase);
                        let a = x / (TAPS / 2) as f64;
                        cutoff * sinc(x * cutoff) * (0.42 + 0.5 * a.cos() + 0.08 * (2. * a).cos())
                    });
                    let total = w.iter().sum::<f64>();
                    w.map(|x| (x / total) as f32)
                })
                .collect()
        });
        Kernels { recording, output }
    })
}

impl Kernels {
    #[inline]
    pub(super) fn read(
        &self,
        s: &Sample,
        channels: usize,
        total: usize,
        index: isize,
        phase: f32,
        wrapped: bool,
    ) -> [f32; 2] {
        let h = &self.recording[((phase * 256.) as usize).min(255)];
        let mut a = 0i64;
        let mut b = 0i64;
        let end = if s.end == 0 { total } else { s.end };
        let first = if wrapped { s.start } else { 0 };
        if index >= (first + 2) as isize && index + 3 < end as isize {
            let j = index as usize;
            if channels == 2 {
                // One bounds check for all six interleaved stereo taps.
                let slice = &s.data[(j - 2) * 2..][..12];
                for k in 0..6 {
                    a += h[k] as i64 * slice[2 * k] as i64;
                    b += h[k] as i64 * slice[2 * k + 1] as i64;
                }
            } else {
                let slice = &s.data[(j - 2) * channels..(j + 4) * channels];
                for (&w, &v) in h.iter().zip(slice) {
                    a += w as i64 * v as i64;
                }
                b = a;
            }
        } else {
            for (k, &w) in h.iter().enumerate() {
                let mut n = index + k as isize - 2;
                if s.end > 0 && (n >= end as isize || (wrapped && n < s.start as isize)) {
                    n = s.start as isize
                        + (n - s.start as isize).rem_euclid((end - s.start) as isize);
                }
                if n < 0 || n >= total as isize {
                    continue;
                }
                let j = n as usize * channels;
                a += w as i64 * s.data[j] as i64;
                b += w as i64 * s.data[j + channels - 1] as i64;
            }
        }
        [a, b].map(|x| ((x + (1 << 22)) >> 23) as f32)
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Clock {
    phase: f64,
    ptr: usize,
    history: [[f32; 2]; 64],
}
impl Default for Clock {
    fn default() -> Self {
        Self {
            phase: 1.,
            ptr: 0,
            history: [[0.; 2]; 64],
        }
    }
}
impl Clock {
    // Number of native frames already evaluated after this host event.
    pub(super) fn ahead(&self) -> u16 {
        (f64::from(LATENCY) - (self.phase - 1.).floor()) as u16
    }

    pub(super) fn correct(&mut self, ago: usize, channel: usize, value: f32) {
        debug_assert!((1..=RECENT).contains(&ago));
        self.history[(self.ptr + ago - 1) & 63][channel] += value;
    }

    // Schedule relative to the last host event, accounting for both the
    // sinc's group delay and the current fractional native frame. Never
    // delay a host buffer to make up for the converter.
    pub(super) fn wait(&self, frames: u16) -> u16 {
        frames.saturating_sub(self.ahead())
    }
    fn needed(&self, n: usize, step: f64) -> usize {
        let mut phase = self.phase;
        let mut samples = 0;
        for _ in 0..n {
            while phase >= 1. {
                phase -= 1.;
                samples += 1;
            }
            phase += step;
        }
        samples
    }
    #[inline]
    fn sample(
        &mut self,
        h: &[[f32; TAPS]],
        step: f64,
        mut next: impl FnMut() -> [f32; 2],
    ) -> [f32; 2] {
        while self.phase >= 1. {
            self.phase -= 1.;
            self.ptr = self.ptr.wrapping_sub(1) & 63;
            self.history[self.ptr] = next();
        }
        let p = self.phase * PHASES as f64;
        let i = (p as usize).min(PHASES - 1);
        let t = (p - i as f64) as f32;
        self.phase += step;
        let mut y = [0.; 2];
        for j in 0..TAPS {
            let w = h[i][j] + (h[i + 1][j] - h[i][j]) * t;
            let [a, b] = self.history[(self.ptr + j) & 63];
            y[0] += w * a;
            y[1] += w * b;
        }
        y
    }
}

impl Engine {
    pub(super) fn render_piano(&mut self, left: &mut [f32], right: &mut [f32]) {
        let host = self.sr.clamp(8000., 384000.);
        let step = FS / host;
        let bank = RATES
            .iter()
            .position(|&r| r <= host)
            .unwrap_or(RATES.len() - 1);
        let kernels = prepare();
        let h = &kernels.output[bank];
        let mut buf = [[0f32; 512]; 2];
        let [a, b] = &mut buf;
        // Do not synthesize beyond the current MIDI event. The same history
        // and phase survive even one-frame host blocks and held panel edits.
        for (l, r) in left.chunks_mut(64).zip(right.chunks_mut(64)) {
            let n = self.piano.clock.needed(l.len(), step);
            if n != 0 {
                self.render_source(&mut a[..n], &mut b[..n], None, None, None, Some(kernels));
            }
            let mut k = 0;
            for (x, y) in l.iter_mut().zip(r) {
                [*x, *y] = self.piano.clock.sample(h, step, || {
                    let pair = [a[k], b[k]];
                    k += 1;
                    pair
                });
            }
            debug_assert_eq!(k, n);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn white() -> Engine {
        let data = std::fs::read("../test-fixtures/White Grand M 6.3.npno").unwrap();
        let mut e = Engine::load(&data).unwrap();
        e.piano.active = true;
        e.piano.unison = 2;
        e.piano.set_rate(FS, 1);
        e
    }

    #[test]
    #[ignore = "requires separately supplied instruments in ../test-fixtures"]
    fn calibrated_clock_blocks_reset_and_pending_notes() {
        let original = white();
        for rate in [8000., 32000., 44100., 48000., 96000., 192000.] {
            let mut e = original.clone();
            e.sr = rate;
            let run = |e: &mut Engine, block: usize| {
                let mut left = vec![0.; 4750];
                let mut right = left.clone();
                e.event(60, 100);
                let mut waits = e.voices.iter().filter(|v| v.held).map(|v| v.wait);
                assert_eq!(waits.next(), Some(83));
                assert_eq!(waits.next(), Some(132));
                for (a, b) in [(0, 2153), (2153, 4750)] {
                    if a > 0 {
                        e.event(60, 0);
                    }
                    for (l, r) in left[a..b]
                        .chunks_mut(block)
                        .zip(right[a..b].chunks_mut(block))
                    {
                        e.render(l, r);
                    }
                }
                assert!(left.iter().any(|&v| v.abs() > 1e-4));
                assert!(left.iter().chain(&right).all(|v| v.is_finite()));
                (left, right)
            };
            let y = run(&mut e, 4750);
            assert_eq!(
                y,
                run(
                    &mut {
                        let mut q = original.clone();
                        q.sr = rate;
                        q
                    },
                    1
                )
            );
            e.event(129, 0);
            e.event(60, 90);
            e.event(60, 0);
            let mut l = [0.; 2048];
            let mut r = [0.; 2048];
            e.render(&mut l, &mut r);
            assert_eq!(l, [0.; 2048]);
            assert_eq!(r, [0.; 2048]);
            e.event(60, 100);
            e.event(60, 100);
            assert_eq!(e.voices.iter().filter(|v| v.level > 0.).count(), 2);
        }
    }

    #[test]
    fn dc_and_phase_symmetry() {
        let k = prepare();
        for (p, h) in k.recording.iter().enumerate() {
            assert!((h.iter().sum::<i32>() - 8388608).abs() <= 2);
            if p > 0 {
                for j in 0..6 {
                    assert_eq!(h[j], k.recording[256 - p][5 - j]);
                }
            }
        }
        for bank in &k.output {
            for h in bank {
                assert!((h.iter().sum::<f32>() - 1.).abs() < 1e-6);
            }
        }
    }
}
