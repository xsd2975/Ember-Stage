//! Dispersive, mono-excited spring with a second stereo diffusion loop.
//! See Reverb-calibration.md for the transfer-function fit.
use super::{Biquad, Echo, Frame, RATE};
use std::f64::consts::{PI, SQRT_2, TAU};

// Two coincident first-order high-pass sections.
fn rolloff(hz: f64) -> Biquad {
    let k = (PI * hz / RATE).tan();
    let g = 1. / (1. + k).powi(2);
    let p = (1. - k) / (1. + k);
    Biquad([g, -2. * g, g, 2. * p, -p * p].map(|v| v as f32))
}

// Butterworth high shelf with reciprocal pole and zero shifts at the corner.
fn shelf(hz: f64, db: f64) -> Biquad {
    let k = (PI * hz / RATE).tan();
    let stretch = 10f64.powf(db / 80.);
    let (p, z) = (k * stretch, k / stretch);
    let inv = 1. / (1. + SQRT_2 * p + p * p);
    let g = stretch.powi(4) * inv;
    Biquad(
        [
            g * (1. + SQRT_2 * z + z * z),
            2. * g * (z * z - 1.),
            g * (1. - SQRT_2 * z + z * z),
            2. * inv * (1. - p * p),
            -inv * (1. - SQRT_2 * p + p * p),
        ]
        .map(|v| v as f32),
    )
}

pub(super) struct Params {
    bass: Biquad,
    loss: Biquad,
    treble: Biquad,
    dispersion: [f32; 2],
    feedback: f32,
    diffusion: f32,
    decay: f32,
    cross: f32,
}

impl Params {
    pub fn new(kind: u8, color: u8) -> Self {
        let alt = kind == 1;
        let (radius, hz) = if alt {
            (101. / 127., 3960.661)
        } else {
            (72. / 127., 4000.032)
        };
        let tone = if alt {
            [-3.5433, -8.3622, 6.0945]
        } else {
            [0.14173, -6.37795, 6.37795]
        };
        let pole = TAU * hz / RATE;
        Self {
            bass: rolloff(if alt { 212.756 } else { 201.418 }),
            loss: if alt {
                shelf(1814.96, 0.14173)
            } else {
                shelf(4309.45, -13.1811)
            },
            treble: shelf(1296.063, tone[color as usize]),
            dispersion: [(radius * radius) as f32, (-2. * radius * pole.cos()) as f32],
            feedback: match (alt, color) {
                (true, 2) => 89. / 127.,
                (true, _) => 80. / 127.,
                _ => 31. / 127.,
            },
            diffusion: if alt { 87. / 127. } else { 83. / 127. },
            decay: if alt { 105. / 127. } else { 0.75 },
            cross: if alt { 90. / 127. } else { 110. / 127. },
        }
    }
}

pub(super) struct Spring {
    drive: Echo,
    spread: Echo,
    diffusers: [Echo; 4],
    return_path: [Frame; 2],
    filters: [Frame; 4],
    dispersion: [Frame; 88],
}

impl Spring {
    pub fn new() -> Self {
        Self {
            drive: Echo::new(4096),
            spread: Echo::new(2048),
            diffusers: std::array::from_fn(|_| Echo::new(1024)),
            return_path: [[0.; 2]; 2],
            filters: [[0.; 2]; 4],
            dispersion: [[0.; 2]; 88],
        }
    }
    pub fn reset(&mut self) {
        self.drive.reset();
        self.spread.reset();
        for line in &mut self.diffusers {
            line.reset();
        }
        self.return_path.fill([0.; 2]);
        self.filters.fill([0.; 2]);
        self.dispersion.fill([0.; 2]);
    }
    pub(super) fn silent_clock(&mut self) {
        // This cursor also determines when the dispersion states are flushed.
        self.drive.put([0.; 2]);
    }
    pub fn tick(&mut self, p: &Params, frame: Frame, advance: usize) -> Frame {
        // Advance only the initial excitation to absorb the sample-rate
        // converter's lookahead. Neither feedback path changes length.
        let input = self.drive.get(2666 - advance)[0] + p.feedback * self.drive.get(2666)[1];
        let hp = p.bass.step(&mut self.filters[0], input);
        let mut y = p.loss.step(&mut self.filters[1], hp);
        let [a, b] = p.dispersion;
        for s in &mut self.dispersion {
            // H(z) = (a + b z^-1 + z^-2) / (1 + b z^-1 + a z^-2).
            let z = a * y + s[0];
            *s = [s[1] + b * (y - z), y - a * z];
            y = z;
        }
        self.drive.put([0.5 * (frame[0] + frame[1]), y]);
        if self.drive.at & 511 == 0 {
            for v in self.dispersion.iter_mut().flatten() {
                if v.abs() < 1e-24 {
                    *v = 0.;
                }
            }
        }
        let mut echo = self.spread.get(2034);
        self.spread
            .put(self.return_path[0].map(|r| y + p.decay * r));
        // Both springs have equal total travel but different reflection
        // locations on the two sides. This preserves the narrow image.
        let lengths = [[228, 244], [556, 576], [440, 428], [344, 320]];
        for (line, length) in self.diffusers.iter_mut().zip(lengths) {
            let mut store = [0.; 2];
            for ch in 0..2 {
                let z = p.diffusion * echo[ch] + line.get(length[ch])[ch];
                store[ch] = echo[ch] - p.diffusion * z;
                echo[ch] = z;
            }
            line.put(store);
        }
        self.return_path = [self.return_path[1], echo];
        std::array::from_fn(|ch| {
            let z = (94. * y + 42. * (echo[ch] + p.cross * echo[1 - ch])) / 127.;
            p.treble.step(&mut self.filters[ch + 2], z)
        })
    }
}
