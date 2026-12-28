//! Conversion from the doubled SY voice clock to a host frame.
//! Noise, FM and Wave can generate their own samples ahead of the current host
//! frame. No host input is read ahead. Changes in modulation reach the
//! centre tap after at most 32 source frames (0.37 ms).
pub(super) const SOURCE: f64 = 86804.6875;
const PHASES: usize = 256;
const TAPS: usize = 64;
const CENTRE: usize = TAPS / 2 - 1;

type Kernel = Vec<[f32; TAPS]>;
fn kernels() -> &'static [Kernel; 5] {
    static FILTERS: std::sync::OnceLock<[Kernel; 5]> = std::sync::OnceLock::new();
    FILTERS.get_or_init(|| {
        [1., 0.54, 0.50, 0.35, 0.2].map(|cut: f64| {
            (0..PHASES)
                .map(|i| {
                    let mut row = std::array::from_fn(|j| {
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
                    row
                })
                .collect()
        })
    })
}

#[derive(Clone, Copy)]
pub(crate) struct Converter {
    ring: [[f32; 2]; TAPS],
    head: usize,
    time: f64,
}

impl Default for Converter {
    fn default() -> Self {
        Self {
            ring: [[0.; 2]; TAPS],
            head: 0,
            time: (TAPS - CENTRE) as f64,
        }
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
            self.ring[self.head] = generate();
            self.head = (self.head + 1) & (TAPS - 1);
            self.time -= 1.;
        }
        let bank = if sr >= SOURCE as f32 {
            0
        } else if sr >= 48000. {
            1
        } else if sr >= 44100. {
            2
        } else if sr >= 32000. {
            3
        } else {
            4
        };
        let phase = (self.time * PHASES as f64) as usize;
        self.time += SOURCE / sr.max(8000.) as f64;
        if bank == 0 && phase == 0 {
            return self.ring[(self.head + CENTRE) & (TAPS - 1)];
        }
        let kernel = &kernels()[bank][phase];
        let mut value = [0.; 2];
        for (i, k) in kernel.iter().enumerate() {
            let pair = self.ring[(self.head + i) & (TAPS - 1)];
            value[0] += k * pair[0];
            if stereo {
                value[1] += k * pair[1];
            }
        }
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
