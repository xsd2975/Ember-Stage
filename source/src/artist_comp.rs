//! Linked peak compressor. See Comp-calibration.md for signal units and timing.

// One gain update per four stereo frames at twice the instrument clock.
// The layer bus is rendered at the host rate, including when a block splits
// a gain interval. Keep the fractional clock alive across mix() calls.
const HZ: f32 = 43402.344 * 0.5;

pub(super) struct Params {
    period: f32,
    threshold: f32,
    makeup: f32,
    attack: f32,
    release: f32,
}

impl Params {
    pub fn new(amount: f32, response: bool, sr: f32) -> Self {
        // Response 1 has a *slower* attack but a much shorter recovery.
        let (attack, release) = if response {
            (0.022776842, 0.002301395)
        } else {
            (0.102071345, 0.0004606843)
        };
        Self {
            period: (sr / HZ).max(0.25),
            threshold: -36. * amount,
            makeup: 1. + 5.72 * amount * amount,
            attack,
            release,
        }
    }
}

// Linear interpolation within each octave, in units of 6 per octave.
// Using a true logarithm here shifts the gain noticeably between powers of 2.
fn db(x: f32) -> f32 {
    let relative = x.max(1e-10).to_bits() as i32 - 1.0f32.to_bits() as i32;
    relative as f32 * (6. / 8388608.)
}

fn attenuation(reduction: f32) -> f32 {
    let oct = (reduction / 6.).min(16.);
    let base = f32::from_bits((127 - oct as u32) << 23);
    base * (1. - 0.5 * oct.fract())
}

#[derive(Default)]
struct Detector {
    peak: f32,
    over: f32,
}

impl Detector {
    fn update(&mut self, peak: f32, threshold: f32, attack: f32, release: f32) -> f32 {
        self.peak = peak.max(self.peak + release * (peak - self.peak));
        let target = (db(self.peak) - threshold).max(0.);
        let weight = if target > self.over { attack } else { release };
        self.over += weight * (target - self.over);
        if self.peak < 1e-15 {
            self.peak = 0.;
        }
        if self.over < 1e-10 {
            self.over = 0.;
        }
        self.over
    }
}

#[derive(Default)]
pub(super) struct Compressor {
    main: Detector,
    limiter: Detector,
    makeup: f32,
    threshold: f32,
    until_tick: f32,
    pending_peak: f32,
    gain: f32,
}

impl Compressor {
    pub fn tick(&mut self, p: &Params, frame: &mut [f32; 2]) {
        let peak = frame[0].abs().max(frame[1].abs());
        self.pending_peak = self.pending_peak.max(peak);
        if self.makeup == 0. {
            self.makeup = p.makeup;
            self.threshold = p.threshold;
        }
        // No look-ahead: include intervening transients on the next tick.
        // Over-range inputs trigger the secondary detector immediately.
        while self.until_tick <= 0. {
            self.until_tick += p.period;
            self.makeup += (p.makeup - self.makeup) * 0.00922;
            self.threshold += (p.threshold - self.threshold) * 0.00922;
            let x = self.pending_peak.max(peak);
            self.pending_peak = 0.;
            let main = self.main.update(x, self.threshold, p.attack, p.release);
            let limit = self.limiter.update(x, 0., 1., 0.04);
            self.gain = self.makeup * attenuation((main * 0.75).max(limit));
        }
        self.until_tick -= 1.;
        if peak > 1. {
            self.gain = self.gain.min(self.makeup * attenuation(db(peak)));
        }
        frame[0] *= self.gain;
        frame[1] *= self.gain;
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use std::{fs, path::PathBuf};

    #[test]
    fn response_controls_both_time_constants_at_host_rates() {
        for sr in [44100., 48000., 96000., 192000.] {
            for (fast, attack, release) in [(false, 0.979, 358.01), (true, 4.574, 71.57)] {
                let mut comp = super::Compressor::default();
                let p = super::Params::new(95. / 127., fast, sr);
                let mut process = |v: f32| {
                    let mut frame = [v, -1. / 256.];
                    comp.tick(&p, &mut frame);
                    assert_eq!(frame[0] / v, frame[1] * -256.);
                    20. * (frame[0] / v).log10()
                };
                let low = process(1. / 128.);
                assert!((low - 12.4663).abs() < 0.002);
                let high = -2.77355;
                let seconds = (sr * 0.6) as usize;
                let mut rise = None;
                for i in 0..seconds / 4 {
                    if process(0.5) <= high + (low - high) * 0.1 {
                        rise.get_or_insert(i);
                    }
                }
                assert!((process(0.5) - high).abs() < 0.002);
                let fall = (0..seconds).find(|_| process(1. / 128.) >= low - (low - high) * 0.1);
                assert!((rise.unwrap() as f32 * 1000. / sr - attack).abs() < 0.12);
                assert!((fall.unwrap() as f32 * 1000. / sr - release).abs() < 0.2);
            }
        }
    }

    #[test]
    fn zero_amount_is_unity_below_full_scale_and_links_overs() {
        let p = super::Params::new(0., false, 48000.);
        let mut compressor = super::Compressor::default();
        for level in [0., 0.02, -0.5, 1.] {
            let mut x = [level, -level];
            compressor.tick(&p, &mut x);
            assert_eq!(x, [level, -level]);
        }
        let mut x = [0.25, -2.];
        compressor.tick(&p, &mut x);
        assert_eq!(x, [0.125, -1.]);
    }

    #[test]
    #[ignore = "run via comp_lab.py"]
    fn comp_taps() {
        let dir = PathBuf::from(std::env::var("EMBER_COMP_LAB").unwrap());
        let src: Vec<_> = fs::read(dir.join("input.f32"))
            .unwrap()
            .chunks_exact(4)
            .map(|w| f32::from_le_bytes(w.try_into().unwrap()))
            .collect();
        let mut bus = Bus::new();
        for amount in [0, 32, 64, 95, 127] {
            for response in 0..=1 {
                let mut data = [0; 52];
                data[27] = 1;
                data[28] = (amount << 1) | response;
                let fx = ns4::FxChain::try_from(data).unwrap();
                assert!(fx.comp_enabled && raw(fx.comp_amount) == amount);
                let mut l: Vec<_> = src.iter().step_by(2).copied().collect();
                let mut r: Vec<_> = src.iter().skip(1).step_by(2).copied().collect();
                bus.reset();
                bus.synth = true;
                bus.gain = 1.;
                for (a, b) in l.chunks_mut(127).zip(r.chunks_mut(127)) {
                    bus.mix(&fx, [0.; 3], 43402.344, a, b, 1., 0., 1., 120.);
                }
                let bytes: Vec<_> = l
                    .into_iter()
                    .zip(r)
                    .flat_map(|(a, b)| [a, b])
                    .flat_map(f32::to_le_bytes)
                    .collect();
                fs::write(dir.join(format!("native-{amount}-{response}.f32")), bytes).unwrap();
            }
        }
    }
}
