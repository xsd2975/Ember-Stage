//! Run the main preamp and cabinet at the measured DSP clock without
//! delaying the host signal. The quiet leading edge is processed immediately
//! at the host rate. Its complementary response starts d samples later,
//! making room for the input sinc. The first W taps of that response are
//! folded into the output interpolator, the rest run W frames early.
use super::{CLOCK, PI};

const W: usize = 24;
const N: usize = W * 2;
const RING: usize = 256;
const P: usize = 64;
const HP: usize = 128;
const INPUT: usize = 512;

// Keep the low latency branch away from the notches of the full response.
// Fix the first d samples and minimize the relative energy of the rest.
fn leading(ir: &[f64], d: usize, rate: f64) -> Vec<f64> {
    let m = if rate > CLOCK { 48 } else { 24 };
    let mut r = vec![0.; d + m];
    let n = 512;
    for k in 0..n {
        let w = (k as f64 + 0.5) * PI / n as f64;
        if w * rate > 40000. * PI {
            break;
        }
        let t = 2. * w.cos();
        let (mut a, mut b) = (0., 0.);
        for &x in ir {
            (a, b) = (x + t * a - b, a);
        }
        let magnitude = (a * a + b * b - t * a * b).max(0.).sqrt();
        let weight = (magnitude + 0.002).powi(-2) / (n as f64);
        let (mut a, mut b) = (1., t * 0.5);
        for v in &mut r {
            *v += a * weight;
            (a, b) = (b, t * b - a);
        }
    }
    r[0] += 30.;
    // Cholesky solve of the regularized, spectrum-weighted least squares
    // problem. Only the loader builds these matrices.
    let mut a = vec![0.; m * m];
    let mut x = ir[..d].to_vec();
    for i in 0..m {
        let mut b = -(0..d).map(|k| ir[k] * r[d + i - k]).sum::<f64>();
        for j in 0..=i {
            let v = r[i - j] - (0..j).map(|k| a[m * i + k] * a[m * j + k]).sum::<f64>();
            if j == i {
                a[m * i + i] = v.sqrt();
            } else {
                a[m * i + j] = v / a[m * j + j];
                b -= x[d + j] * a[m * i + j];
            }
        }
        x.push(b / a[m * i + i]);
    }
    for i in (0..m).rev() {
        x[d + i] =
            (x[d + i] - ((i + 1)..m).map(|j| x[d + j] * a[m * j + i]).sum::<f64>()) / a[m * i + i];
    }
    x
}

struct Front {
    host: f64,
    taps: usize,
    table: Vec<f32>,
    quick: Vec<f32>,
}

fn sinc(x: f64, radius: f64, cutoff: f64) -> f64 {
    if x.abs() >= radius {
        return 0.;
    }
    let a = x * PI;
    let w = a / radius;
    (if x == 0. {
        cutoff
    } else {
        (cutoff * a).sin() / a
    }) * (0.42 + 0.5 * w.cos() + 0.08 * (2. * w).cos())
}
impl Front {
    fn new(rate: f64, host: f64, d: usize, early: &[f64]) -> Self {
        let step = rate / host;
        let mid = d as f64 / step;
        let taps = ((mid * 2. + 1.).ceil() as usize).next_multiple_of(8);
        assert!(taps <= INPUT);
        let mut table = Vec::with_capacity((HP + 1) * taps);
        for i in 0..=HP {
            let lag = mid + i as f64 / HP as f64;
            let mut row = (0..taps)
                .map(|k| sinc(k as f64 - lag, mid, step.min(1.)))
                .collect::<Vec<_>>();
            // Conserve DC and match three polynomial moments. Tiny errors
            // here create periodic sidebands before the nonlinear stage.
            let mut rem = [1., 0., 0., 0.];
            for (k, &v) in row.iter().enumerate() {
                let mut c = v;
                for g in &mut rem {
                    *g -= c;
                    c *= k as f64 - lag;
                }
            }
            let radius = (mid * 0.28).round().max(1.) as usize;
            let k = (lag.round() as usize).max(2 * radius);
            let ids = [k - 2 * radius, k - radius, k + radius, k + 2 * radius];
            for j in ids {
                let mut h = [1., 0., 0., 0.];
                for l in ids {
                    if j == l {
                        continue;
                    }
                    for m in (0..4).rev() {
                        h[m] = (h[m] * (lag - l as f64) + if m == 0 { 0. } else { h[m - 1] })
                            / (j as f64 - l as f64);
                    }
                }
                row[j] += h.into_iter().zip(rem).map(|(a, b)| a * b).sum::<f64>();
            }
            table.extend(row.iter().map(|&v| v as f32));
        }
        let cutoff = step.recip().min(1.);
        let count = (((early.len() + W) as f64 / step).ceil() as usize).next_multiple_of(8);
        assert!(count <= INPUT);
        let quick = (0..count)
            .map(|i| {
                let t = i as f64 * step;
                (step
                    * early
                        .iter()
                        .enumerate()
                        .map(|(j, &h)| h * sinc(t - j as f64, W as f64, cutoff))
                        .sum::<f64>()) as f32
            })
            .collect();
        Self {
            host,
            taps,
            table,
            quick,
        }
    }

    fn sample(&self, input: &[f32], lag: f64) -> f32 {
        let f = (lag * HP as f64).clamp(0., HP as f64);
        let i = (f as usize).min(HP - 1);
        let h = &self.table[i * self.taps..];
        let a = dot(input, &h[..self.taps]);
        let b = dot(input, &h[self.taps..2 * self.taps]);
        a + (b - a) * (f - i as f64) as f32
    }
}

struct Row {
    direct: [f32; N],
    delayed: [f32; N],
}

fn bank(fir: &[f64], cutoff: f64) -> Vec<Row> {
    (0..=P)
        .map(|p| {
            let offset = p as f64 / P as f64;
            let mut w: [f64; N] = std::array::from_fn(|i| {
                let a = (i as f64 - W as f64 + offset) * PI;
                let v = if a == 0. {
                    cutoff
                } else {
                    (a * cutoff).sin() / a
                };
                let t = a / W as f64;
                v * (0.42 + 0.5 * t.cos() + 0.08 * (2. * t).cos())
            });
            let sum = w.iter().sum::<f64>();
            for x in &mut w {
                *x /= sum;
            }
            let mut head = [0.; N];
            for (lag, &h) in fir[..W].iter().enumerate() {
                for (i, &v) in w.iter().enumerate() {
                    let j = (lag + i).saturating_sub(W);
                    head[j] += h * v;
                }
            }
            Row {
                direct: head.map(|x| x as f32),
                delayed: w.map(|x| x as f32),
            }
        })
        .collect()
}

pub(in super::super) struct Model {
    pub(super) impulse: Vec<f64>,
    body: Vec<f32>,
    delay: usize,
    poles: Vec<[f64; 5]>,
    gain: f64,
    rate: f64,
    banks: Vec<(f64, Vec<Row>)>,
    front: Vec<Front>,
}
impl Model {
    pub(super) fn new(
        impulse: Vec<f64>,
        delay: usize,
        d: usize,
        poles: Vec<[f64; 5]>,
        gain: f64,
        synth: bool,
    ) -> Self {
        let rate = if synth { 2. * CLOCK } else { CLOCK };
        let early = leading(&impulse, d, rate);
        let mut late = impulse[d..delay].to_vec();
        for (v, e) in late.iter_mut().zip(&early[d..]) {
            *v -= e;
        }
        let front = super::RATES
            .iter()
            .filter(|&&sr| sr >= 32000.)
            .map(|&sr| Front::new(rate, sr, d, &early))
            .collect();
        let delay = delay - d;
        let mut body = late[W..delay].iter().map(|&x| x as f32).collect::<Vec<_>>();
        body.resize(body.len().next_multiple_of(8), 0.);
        let banks = [32000., CLOCK, 44100., 48000., 64000., 2. * CLOCK]
            .into_iter()
            .filter(|&x| x <= rate)
            .map(|x| (x, bank(&late, x / rate)))
            .collect();
        Self {
            impulse,
            body,
            delay,
            poles,
            gain,
            rate,
            banks,
            front,
        }
    }
    pub(super) fn path(&self, sr: f32) -> Option<Path<'_>> {
        let host = sr as f64;
        let front = self.front.iter().find(|f| (f.host - host).abs() < 0.01)?;
        let rows = &self.banks.iter().rev().find(|(r, _)| *r <= host + 0.01)?.1;
        Some(Path {
            model: self,
            rows,
            step: self.rate / host,
            front,
        })
    }
}

#[derive(Clone, Copy)]
pub(in super::super) struct Path<'a> {
    model: &'a Model,
    rows: &'a [Row],
    step: f64,
    front: &'a Front,
}

impl Path<'_> {
    pub(in super::super) fn rate(&self) -> f32 {
        self.model.rate as f32
    }
}

struct Line {
    raw: [f32; RING * 2],
    tail: [f32; RING * 2],
    memories: [[f64; 2]; 12],
    input: [f32; INPUT * 2],
    ahead: [f32; INPUT * 2],
}
impl Default for Line {
    fn default() -> Self {
        Self {
            raw: [0.; RING * 2],
            tail: [0.; RING * 2],
            memories: [[0.; 2]; 12],
            input: [0.; INPUT * 2],
            ahead: [0.; INPUT * 2],
        }
    }
}

#[derive(Default)]
pub(in super::super) struct Stream {
    excited: bool,
    lines: Box<[Line; 2]>,
    current: usize,
    pos: usize,
    phase: f64,
    pub(in super::super) active: bool,
}

fn dot(x: &[f32], taps: &[f32]) -> f32 {
    let mut lanes = [0.; 8];
    for (a, b) in x.chunks_exact(8).zip(taps.chunks_exact(8)) {
        for i in 0..8 {
            lanes[i] += a[i] * b[i];
        }
    }
    lanes.iter().sum()
}

impl Line {
    fn update(&mut self, model: &Model, at: usize, x: f32) {
        self.raw[at] = x;
        self.raw[at + RING] = x;
        let body = dot(&self.raw[at..], &model.body);
        let mut y = self.raw[at + model.delay - W] as f64 * model.gain;
        for (&[b0, b1, b2, a1, a2], z) in model.poles.iter().zip(&mut self.memories) {
            let t = y * b0 + z[0];
            z[0] = y * b1 - t * a1 + z[1];
            z[1] = y * b2 - t * a2;
            y = t;
        }
        let v = body + y as f32;
        self.tail[at] = v;
        self.tail[at + RING] = v;
    }

    fn interpolate(&self, at: usize, a: &Row, b: &Row, frac: f32) -> f32 {
        let d = &self.raw[at..at + N];
        let t = &self.tail[at..at + N];
        let mut lanes = [0.; 8];
        for i in 0..N {
            let tap = |x: f32, y: f32| x + frac * (y - x);
            lanes[i % 8] +=
                d[i] * tap(a.direct[i], b.direct[i]) + t[i] * tap(a.delayed[i], b.delayed[i]);
        }
        lanes.iter().sum()
    }
}

impl Stream {
    pub(in super::super) fn reset(&mut self) {
        if self.active {
            self.excited = false;
            *self.lines = Default::default();
            self.current = 0;
            self.pos = 0;
            self.phase = 0.;
            self.active = false;
        }
    }

    pub(in super::super) fn pristine(&self) -> bool {
        !self.excited
    }

    pub(in super::super) fn silent_clock(&mut self, path: Path<'_>, mut front: impl FnMut()) {
        // The circular buffers contain only zeros until first excitation.
        // Still advance the preamp controls and fractional DSP clock.
        self.active = true;
        while self.phase <= 1e-10 {
            front();
            self.phase += 1.;
        }
        self.phase -= path.step;
    }

    pub(in super::super) fn process(
        &mut self,
        path: Path<'_>,
        frame: &mut [f32; 2],
        early: [f32; 2],
        mut front: impl FnMut(&mut [f32; 2]),
    ) {
        self.active = true;
        self.excited = true;
        self.current = self.current.wrapping_sub(1) & (INPUT - 1);
        for (c, line) in self.lines.iter_mut().enumerate() {
            line.input[self.current] = frame[c];
            line.input[self.current + INPUT] = frame[c];
            line.ahead[self.current] = early[c];
            line.ahead[self.current + INPUT] = early[c];
        }
        // phase is the signed time until the next DSP frame, in DSP frames.
        while self.phase <= 1e-10 {
            let mut x = std::array::from_fn(|i| {
                path.front.sample(
                    &self.lines[i].input[self.current..],
                    -self.phase / path.step,
                )
            });
            front(&mut x);
            self.pos = self.pos.wrapping_sub(1) & (RING - 1);
            for (line, v) in self.lines.iter_mut().zip(x) {
                line.update(path.model, self.pos, v);
            }
            self.phase += 1.;
        }
        let offset = (1. - self.phase).clamp(0., 1.) * P as f64;
        let row = (offset as usize).min(P - 1);
        let frac = (offset - row as f64) as f32;
        for (v, line) in frame.iter_mut().zip(self.lines.iter()) {
            *v = line.interpolate(self.pos, &path.rows[row], &path.rows[row + 1], frac)
                + dot(&line.ahead[self.current..], &path.front.quick);
        }
        self.phase -= path.step;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_lost_subframe_transients_and_no_channel_bleed() {
        for doubled in [false, true] {
            let mut h = vec![0.; 1024];
            h[45] = 0.22;
            h[70] = -0.08;
            let model = Model::new(h, 105, if doubled { 8 } else { 4 }, Vec::new(), 0., doubled);
            assert!(model.path(22050.).is_none());
            let mut state = Stream::default();
            for &sr in super::super::RATES.iter().filter(|&&v| v >= 32000.) {
                let path = model.path(sr as f32).unwrap();
                for shift in 0..8 {
                    state.reset();
                    let mut sum = 0.;
                    let mut peak = (0., 0);
                    for j in 0..900 {
                        let input = [(j == shift) as u8 as f32, 0.];
                        let mut x = input;
                        state.process(path, &mut x, input, |_| {});
                        assert_eq!(x[1], 0.);
                        if j < shift {
                            assert_eq!(x[0], 0.);
                        }
                        sum += x[0];
                        if x[0] > peak.0 {
                            peak = (x[0], j);
                        }
                    }
                    let arrival = shift as f64 + 45. * sr / model.rate;
                    assert!(
                        (peak.1 as f64 - arrival).abs() < 1.1,
                        "{sr} {peak:?} {arrival}"
                    );
                    assert!((sum - 0.14).abs() < 0.003, "{sr} {shift} {sum}");
                }
            }
        }
    }

    #[test]
    fn filters_and_direct_terms_survive_bank_reset() {
        let mut h = vec![0.; 1024];
        h[0] = 0.0004;
        h[19] = 0.25;
        h[105] = 0.03;
        let model = Model::new(h, 105, 4, vec![[1., 0., 0., -0.5, 0.]], 0.03, false);
        let path = model.path(CLOCK as f32).unwrap();
        let mut state = Stream::default();
        for _ in 0..3 {
            state.reset();
            for n in 0..768 {
                let input = if n == 0 { [1., -0.5] } else { [0.; 2] };
                let mut x = input;
                state.process(path, &mut x, input, |_| {});
                let goal = match n {
                    0 => 0.0004,
                    19 => 0.25,
                    105.. => 0.03 * 0.5_f32.powi(n - 105),
                    _ => 0.,
                };
                assert!((x[0] - goal).abs() < 1e-6, "{n} {x:?}");
                assert!(x[1] == -0.5 * x[0] || x[0].abs() < 1e-20);
            }
        }
    }
}
