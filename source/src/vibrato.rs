//! Synth vibrato, independent of the assignable LFO. Each layer has one
//! continuously running oscillator. Each key starts its own delay and fade.
use std::f64::consts::TAU;

// Older programs stored four presets in the two bits following the mode.
// Convert them to the newer zero-based tenths-of-a-second selector.
pub(crate) fn delay_setting(schema: u32, current: u8, mode_byte: u8) -> u8 {
    if matches!(schema, 304 | 308 | 309) && current == 0 {
        [1, 6, 11, 19][((mode_byte >> 3) & 3) as usize]
    } else {
        current
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Vibrato {
    pub mode: u8,
    rate: f64,
    depth: f32,
    delay: f32,
    fade: f32,
    phase: f64,
}

impl Vibrato {
    pub fn new(mode: u8, rate: u8, amount: u8, delay: u8) -> Self {
        let delay = (delay.min(29) + 1) as f32 * 0.1;
        // Approximate the measured fade on the 0.1–3 s settings.
        let fade = 0.149994 + delay * (0.235313 + delay * (0.0788671 - 0.0265078 * delay));
        let step = (rate.min(127) as u32 * 60 + 63) / 127;
        let ticks = 1546 + 76 * step + (step + 4) / 23;
        Self {
            mode,
            rate: ticks as f64 * (21701.171875 / 16777216.),
            depth: amount.min(50) as f32 / 50.,
            delay,
            fade,
            phase: 0.,
        }
    }

    pub fn reset(&mut self) {
        self.phase = 0.;
    }

    fn scale(&self, cc: [f32; 3], pedal: bool) -> f32 {
        match self.mode {
            1 | 2 => self.depth,
            3 => cc[0],
            4 => cc[1] * self.depth,
            5 if pedal => self.depth,
            _ => 0.,
        }
    }

    // Shared oscillator phase and controller depth, before per-note delay.
    pub fn display_state(&self, cc: [f32; 3], pedal: bool) -> u32 {
        let depth = self.scale(cc, pedal).clamp(0., 1.);
        (self.phase * 65535.) as u32 | (((depth * 65535.) as u32) << 16)
    }

    pub fn block(&mut self, sr: f32, n: usize, cc: [f32; 3], pedal: bool) -> Option<Block> {
        if !(1..=5).contains(&self.mode) {
            return None;
        }
        let scale = self.scale(cc, pedal);
        let step = self.rate / sr as f64;
        let depth = (scale.clamp(0., 1.) * 127. + 0.0001).floor() / (128. * 12.);
        if depth == 0. {
            self.phase = (self.phase + n as f64 * step).fract();
            return None;
        }
        let mut block = Block {
            values: [0.; 512],
            start: (self.delay * sr).round() as u32,
            slope: if self.mode == 2 {
                1. / (self.fade * sr)
            } else {
                0.
            },
        };
        for v in &mut block.values[..n] {
            let octaves = (self.phase * TAU).sin() as f32 * depth;
            // Only delayed vibrato needs to scale depth per note.
            *v = if block.slope == 0. {
                octaves.exp2()
            } else {
                octaves
            };
            self.phase = (self.phase + step).fract();
        }
        Some(block)
    }
}

pub(crate) struct Block {
    values: [f32; 512],
    start: u32,
    slope: f32,
}

impl Block {
    pub fn ratio(&self, i: usize, age: &mut u32) -> f32 {
        if self.slope == 0. {
            return self.values[i];
        }
        let elapsed = age.saturating_sub(self.start);
        *age = age.saturating_add(1);
        if elapsed == 0 {
            return 1.;
        }
        (self.values[i] * (elapsed as f32 * self.slope).min(1.)).exp2()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn immediate_ratio_matches_per_note_formula_without_aging_keys() {
        let mut vib = Vibrato::new(1, 74, 25, 0);
        let mut age = 42;
        let mut phase = 0f64;
        for n in [256, 13, 512] {
            let b = vib.block(48000., n, [0.; 3], false).unwrap();
            for i in 0..n {
                let expected = ((phase * TAU).sin() as f32 * (63. / (128. * 12.))).exp2();
                assert_eq!(b.ratio(i, &mut age).to_bits(), expected.to_bits());
                phase = (phase + vib.rate / 48000.).fract();
            }
        }
        assert_eq!(age, 42);
    }

    #[test]
    fn vibrato_display_follows_controller_and_phase() {
        for (mode, expected) in [(0, 0.), (1, 0.5), (2, 0.5), (3, 0.75), (4, 0.25), (5, 0.)] {
            let mut vib = Vibrato::new(mode, 64, 25, 6);
            let cc = [0.75, 0.5, 0.];
            vib.block(48000., 128, cc, false);
            let state = vib.display_state(cc, false);
            assert_eq!(state >> 16, (expected * 65535.) as u32);
            assert_eq!(state & 65535 != 0, mode != 0);
            if mode == 5 {
                assert_eq!(vib.display_state(cc, true) >> 16, 32767);
            }
        }
    }

    #[test]
    fn legacy_delay_bits_and_vibrato_range() {
        for s in [304, 308, 309] {
            for (i, delay) in [1, 6, 11, 19].into_iter().enumerate() {
                let flags = 0b01000111 | ((i as u8) << 3);
                assert_eq!(delay_setting(s, 0, flags), delay);
                assert_eq!(delay_setting(313, 0, flags), 0);
                assert_eq!(delay_setting(313, 25, flags), 25);
            }
        }
        let slow = Vibrato::new(1, 0, 50, 0);
        let mut fast = Vibrato::new(1, 127, 50, 0);
        assert!((slow.rate - 1.9997).abs() < 0.0001);
        assert!((fast.rate - 7.9006).abs() < 0.0001);
        let mut peak = 0f32;
        for _ in 0..4 {
            let b = fast.block(48000., 512, [0.; 3], false).unwrap();
            for i in 0..512 {
                peak = peak.max(1200. * b.ratio(i, &mut 0).log2());
            }
        }
        assert!((peak - 99.21875).abs() < 0.01);
    }
    #[test]
    fn delayed_start_is_per_note_and_schema_dependent() {
        for rate in [44100., 48000., 96000.] {
            for (schema, raw, delay) in [
                (304, 0, 0.7),
                (308, 0, 0.7),
                (309, 0, 0.7),
                (313, 0, 0.1),
                (313, 11, 1.2),
            ] {
                let mut v = Vibrato::new(2, 74, 25, delay_setting(schema, raw, 0x48));
                let b = v.block(rate, 512, [0.; 3], false).unwrap();
                assert_eq!(b.start, (delay * rate).round() as u32);
                let mut old = rate as u32 * 2;
                let mut new = b.start - 10;
                assert_ne!(b.ratio(200, &mut old), 1.);
                assert_eq!(b.ratio(200, &mut new), 1.);
                assert_eq!(new, b.start - 9);
                assert!((v.rate - 5.44).abs() < 0.01);
            }
        }
    }
    #[test]
    fn controllers_do_not_leak_into_each_other() {
        for (mode, cc, pedal) in [
            (3, [1., 0., 0.], false),
            (4, [0., 1., 0.], false),
            (5, [0.; 3], true),
        ] {
            let mut v = Vibrato::new(mode, 74, 25, 0);
            assert!(v.block(48000., 512, [0., 0., 1.], false).is_none());
            let b = v.block(48000., 512, cc, pedal).unwrap();
            assert_ne!(b.ratio(30, &mut 0), 1.);
            v.reset();
            assert_eq!(v.phase, 0.);
        }
    }
}
