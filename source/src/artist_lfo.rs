//! Unsynced layers free-run. Synced layers share the Program beat origin.
//! See Modulation-reference.md for rate measurements and phase assumptions.
use super::{modulated, morph, ns4, raw, unit};

pub(super) struct Block {
    pub pitch: [f32; 512],  // semitones
    pub ctrl: [f32; 512],   // fraction of the Osc Ctrl range
    pub cutoff: [f32; 512], // 1.0 corresponds to 127 semitones
}

impl Default for Block {
    fn default() -> Self {
        Self {
            pitch: [0.; 512],
            ctrl: [0.; 512],
            cutoff: [0.; 512],
        }
    }
}

pub(super) struct Lfo {
    phase: f64,
    start_phase: f64,
    beats: f64,
    seed: u32,
    held: u32,
    smooth: f32,
    frac: f64,
    second: bool,
    latched: f32,
    boot: f32,
    bipolar_ctrl: bool,
}

fn advance_random(x: u32) -> u32 {
    x.wrapping_mul(0x0bb38435).wrapping_add(0x3619636b)
}

fn wave(shape: u8, phase: f32, held: u32) -> f32 {
    match shape {
        0 => 1. - 4. * ((phase + 0.25).fract() - 0.5).abs(),
        1 => 1. - 2. * phase,
        2 => 2. * phase - 1.,
        3 => {
            if phase < 0.5 {
                1.
            } else {
                -1.
            }
        }
        4 => held as i32 as f32 / 2147483648.,
        _ => 0.,
    }
}

fn free_hz(rate: u8) -> f64 {
    // Fit to measured phase increments. Quantization is audible at slow rates.
    let ticks = (22.86015 * (rate as f64 / 9.).exp2()).floor();
    ticks * (21701.171875 / 16777216.)
}

fn cycles_per_beat(rate: u8) -> f64 {
    let div = rate as u32 * 17 / 128;
    let base = (1 << (div / 2)) as f64 / 16.;
    if div % 2 == 1 {
        base * 1.5
    } else {
        base
    }
}

pub(super) fn pitch_depth(amount: u8) -> f32 {
    // A power curve below four semitones, then discrete musical intervals.
    let a = amount as f32;
    match amount {
        20 => 0.5,
        27 => 1.,
        36 => 2.,
        42 => 3.,
        0..=46 => (48. * (a / 127.).powf(2.5) * 1e5).floor() / 1e5,
        47..=59 => 4. + (a - 47.) * 0.25,
        60..=68 => 7. + (a - 59.) / 3.,
        69 => 10. + 5. / 9.,
        70..=73 => 11. + (a - 70.) / 3.,
        74 => 12.5,
        75..=78 => 13. + (a - 75.) / 3.,
        79..=88 => 14. + (a - 78.) * 0.5,
        89..=95 => 20. + (a - 89.) * 0.5,
        96..=107 => 24. + 2. * ((amount - 96) / 3) as f32 + ((amount - 96) % 3) as f32 * 0.5,
        108 => 32.,
        109..=111 => 33. + (a - 109.) * 0.5,
        112..=113 => a - 77.,
        114..=116 => 37. + (a - 114.) * 0.5,
        117..=119 => a - 78.,
        120..=122 => 42. + (a - 120.) * 0.5,
        _ => a - 79.,
    }
}

impl Lfo {
    pub(super) fn display_state(&self) -> u32 {
        let phase = (self.phase * 65535.) as u32;
        let level = ((self.latched + 1.) * 127.5) as u32;
        phase | (level << 16)
    }

    pub fn new(layer: usize, voice: &ns4::SynthVoice, version: u32) -> Self {
        let shape_cat = if version < 309 { 1 } else { 3 };
        let mut result = Self {
            phase: 0.,
            start_phase: if raw(voice.lfo_shape) == 0 { 0.25 } else { 0. },
            beats: 0.,
            seed: 0,
            held: 0,
            smooth: 0.,
            frac: 0.,
            second: false,
            latched: 0.,
            boot: wave(raw(voice.lfo_shape), 0., 0),
            bipolar_ctrl: raw(voice.analog_type_knob_1) == 0
                && raw(voice.analog_cat_knob_2) == shape_cat
                && matches!(raw(voice.analog_wave_partial_knob_3), 0 | 2),
        };
        result.reset(layer);
        result
    }

    // Retain clock and S&H state but keep the destination's oscillator routing.
    pub fn follow(&mut self, old: &Self) {
        self.phase = old.phase;
        self.beats = old.beats;
        self.seed = old.seed;
        self.held = old.held;
        self.smooth = old.smooth;
        self.frac = old.frac;
        self.second = old.second;
        self.latched = old.latched;
    }
    pub fn reset(&mut self, layer: usize) {
        self.phase = self.start_phase;
        self.beats = 0.;
        self.seed = advance_random(0x1267 + 2 * layer as u32);
        self.held = self.seed;
        self.smooth = 0.;
        self.frac = 0.;
        self.second = false;
        self.latched = self.boot;
    }

    pub fn align(&mut self, beat: f64) {
        self.beats = beat;
    }
    pub fn render(
        &mut self,
        v: &ns4::SynthVoice,
        cc: [f32; 3],
        sr: f32,
        bpm: f32,
        n: usize,
        out: &mut Block,
    ) {
        let target = raw(v.lfo_target);
        if target == 0 {
            return;
        }
        let rate = modulated(
            unit(v.lfo_rate_time),
            morph(
                v.lfo_rate_time_wheel,
                v.lfo_rate_time_aftertouch,
                v.lfo_rate_time_ctrl_pedal,
            ),
            cc,
        );
        let amount = modulated(
            unit(v.lfo_mod_amount),
            morph(
                v.lfo_mod_amount_wheel,
                v.lfo_mod_amount_aftertouch,
                v.lfo_mod_amount_ctrl_pedal,
            ),
            cc,
        );
        let rate = (127. * rate).round() as u8;
        let shape = raw(v.lfo_shape);
        let pitch = if target == 2 {
            pitch_depth((127. * amount).round() as u8)
        } else {
            0.
        };
        let sync = v.lfo_master_clock_enabled;
        let cycles = cycles_per_beat(rate);
        let beat_step = bpm as f64 / (60. * sr as f64);
        let step = if sync {
            cycles * beat_step
        } else {
            free_hz(rate) / sr as f64
        };
        // The phase accumulator advances at the voice control rate. A new
        // waveform value is latched every second pass. Only Osc Ctrl and
        // Filter pass through the single pole, which runs on *both* passes.
        let bipolar = (target == 2 && shape == 0) || (target == 1 && self.bipolar_ctrl);
        let ratio = super::voice::CONTROL_HZ / sr.max(1.) as f64;
        let rate_per_tick = step / ratio;
        let alpha = if target == 2 {
            1.
        } else {
            1. - f32::from_bits(0x3f7da3aa)
        };
        if sync && shape == 4 {
            let index = (self.beats * cycles + 1e-10).floor() as i64;
            self.held = super::clock::random_at(self.seed, 0x0bb38435, 0x3619636b, index);
        }
        for i in 0..n {
            if sync {
                self.phase = (self.beats * cycles).rem_euclid(1.);
                if self.phase > 1. - 1e-10 {
                    self.phase = 0.;
                }
                self.beats += beat_step;
            }
            self.phase += step;
            self.frac += ratio;
            while self.frac >= 1. {
                self.frac -= 1.;
                if self.second {
                    let p = self.phase - self.frac * rate_per_tick;
                    let wrap = p >= 1. || (sync && p > 1. - 1e-10);
                    let phase = if wrap { (p - 1.).max(0.) } else { p };
                    let random = if wrap {
                        advance_random(self.held)
                    } else {
                        self.held
                    };
                    self.latched = wave(shape, phase as f32, random);
                }
                self.second = !self.second;
                let value = if bipolar {
                    self.latched
                } else {
                    (self.latched + 1.) * 0.5
                };
                self.smooth = if target == 2 {
                    value
                } else {
                    self.smooth + (value - self.smooth) * alpha
                };
            }
            match target {
                1 => out.ctrl[i] = self.smooth * amount,
                2 => out.pitch[i] = self.smooth * pitch,
                3 => out.cutoff[i] = self.smooth * amount * (128. / 127.),
                _ => (),
            }
            if self.phase >= 1. || (sync && self.phase > 1. - 1e-10) {
                self.phase = (self.phase - 1.).max(0.);
                self.held = advance_random(self.held);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn voice(dest: u8, shape: u8, sync: bool, rate: u8, amount: u8) -> ns4::SynthVoice {
        let mut data = [0u8; 44];
        data[14] = dest >> 1;
        data[15] = (dest << 7) | (shape << 4) | ((sync as u8) << 3) | (rate >> 4);
        data[16] = rate << 4;
        data[19] = amount >> 3;
        data[20] = amount << 5;
        data.try_into().unwrap()
    }

    #[test]
    fn clock_seek_selects_the_correct_sample_hold_cycle() {
        let v = voice(2, 4, true, 8, 127);
        assert_eq!(cycles_per_beat(8), 3. / 32.);
        let mut lfo = Lfo::new(1, &v, 313);
        let mut block = Block::default();
        for (beat, cycle) in [(16., 1), (32., 3), (320., 30), (16., 1)] {
            lfo.align(beat);
            lfo.render(&v, [0.; 3], 48000., 120., 64, &mut block);
            assert_eq!(
                lfo.held,
                (0..cycle).fold(lfo.seed, |x, _| advance_random(x))
            );
            assert!((lfo.phase - ((beat + 64. / 24000.) * 3. / 32.).fract()).abs() < 1e-9);
        }
    }

    #[test]
    fn rate_and_pitch_knobs() {
        assert!((free_hz(0) - 0.028457).abs() < 1e-6);
        assert!((free_hz(80) - 14.0161).abs() < 0.001);
        assert!((free_hz(127) - 523.25).abs() < 0.01);
        for i in 1..=127 {
            assert!(free_hz(i) > free_hz(i - 1));
            assert!(pitch_depth(i) > pitch_depth(i - 1));
        }
        assert_eq!(cycles_per_beat(0), 1. / 16.);
        assert_eq!(cycles_per_beat(64), 1.);
        assert_eq!(cycles_per_beat(68), 1.5);
        assert_eq!(cycles_per_beat(127), 16.);
        assert_eq!(pitch_depth(36), 2.);
        assert_eq!(pitch_depth(73), 12.);
        assert_eq!(pitch_depth(127), 48.);
    }

    #[test]
    fn morph_rate_and_amount_independently() {
        let mut v = voice(2, 0, false, 64, 36);
        // A positive wheel sweep on rate and a reverse aftertouch sweep on depth.
        v.lfo_rate_time_wheel = drawbar_format::bits::Packed::from_bits(143).unwrap();
        v.lfo_mod_amount_wheel = drawbar_format::bits::Packed::from_bits(127).unwrap();
        v.lfo_rate_time_aftertouch = drawbar_format::bits::Packed::from_bits(127).unwrap();
        v.lfo_mod_amount_aftertouch = drawbar_format::bits::Packed::from_bits(91).unwrap();
        let mut lfo = Lfo::new(0, &v, 313);
        let mut block = Block::default();
        lfo.render(&v, [1., 1., 0.], 48000., 120., 512, &mut block);
        assert!((lfo.phase - (0.25 + free_hz(80) * 512. / 48000.)).abs() < 1e-9);
        let display = lfo.display_state();
        assert_eq!(display >> 24, 0);
        assert!(((display & 65535) as f64 / 65535. - lfo.phase).abs() < 1. / 65535.);
        assert!(((display >> 16) as f32 / 127.5 - 1. - lfo.latched).abs() < 1. / 127.5);
        assert_eq!(block.pitch, [0.; 512]);
        lfo.render(&v, [1., 0., 0.], 48000., 120., 512, &mut block);
        assert!(block.pitch.iter().any(|p| p.abs() > 0.5));
    }

    #[test]
    fn sync_follows_tempo_changes_and_keeps_phase() {
        let v = voice(1, 0, true, 64, 127);
        let mut lfo = Lfo::new(0, &v, 313);
        let mut block = Block::default();
        for bpm in [120., 60.] {
            for _ in 0..25 {
                lfo.render(&v, [0.; 3], 48000., bpm, 480, &mut block);
            }
        }
        assert!((lfo.phase - 0.75).abs() < 1e-8);
        assert!(block.ctrl[479] < 0.011);
        lfo.reset(0);
        lfo.bipolar_ctrl = true;
        for _ in 0..75 {
            lfo.render(&v, [0.; 3], 48000., 60., 480, &mut block);
        }
        assert!(block.ctrl[479] < -0.979);
    }

    #[test]
    fn free_pitch_polarity_and_initial_phase() {
        // V035A with sync disabled, rate 80 and depth 73. Each row comes
        // from a separate run with only the waveform selector changed.
        // Stable positions avoid measuring the transient across a jump.
        for (shape, time_ms, expected) in [
            (0, 13.24, -3.056),
            (0, 31.91, 9.488),
            (0, 59.85, -4.253),
            (1, 52.66, 9.141),
            (2, 51.82, 2.721),
            (3, 20.36, 0.),
            (3, 52.83, 12.),
            (4, 21.83, 4.365),
            (4, 52.36, 3.471),
            (4, 120.98, 7.110),
        ] {
            let v = voice(2, shape, false, 80, 73);
            let mut lfo = Lfo::new(0, &v, 313);
            let mut block = Block::default();
            // The measured audio includes ~0.25 ms of transport delay
            // from the control word to the recorded output. Remove this
            // fixed offset here without adding a pitch pole to every voice.
            let mut remaining = ((250. + time_ms - 0.25) * 48.) as usize;
            while remaining > 512 {
                lfo.render(&v, [0.; 3], 48000., 120., 512, &mut block);
                remaining -= 512;
            }
            lfo.render(&v, [0.; 3], 48000., 120., remaining, &mut block);
            let actual = block.pitch[remaining - 1];
            assert!(
                (actual - expected).abs() < 0.08,
                "shape {shape} at {time_ms} ms: {actual}"
            );
        }
    }

    #[test]
    fn synced_sample_hold_pitch_steps() {
        // Compare stable plateaus with the V035A audio from the v1.66 LLE.
        let v = voice(2, 4, true, 91, 127);
        for sr in [44100., 48000., 96000.] {
            let mut lfo = Lfo::new(0, &v, 313);
            let mut block = Block::default();
            let mut frame = 0;
            for (sec, hz) in [
                (0.30, 315.921),
                (0.45, 717.375),
                (0.55, 583.725),
                (0.645, 1352.813),
            ] {
                let stop = (sec * sr) as usize;
                let mut actual = 0.;
                while frame < stop {
                    let len = (stop - frame).min(512);
                    lfo.render(&v, [0.; 3], sr, 120., len, &mut block);
                    actual = 261.763 * (block.pitch[len - 1] / 12.).exp2();
                    frame += len;
                }
                assert!((actual / hz).log2().abs() * 1200. < 0.25, "{sec}: {actual}");
            }
        }
    }

    #[test]
    fn wave_polarity_and_seeds() {
        let phases = [0., 0.25, 0.5, 0.75];
        assert_eq!(phases.map(|p| wave(0, p, 0)), [0., 1., 0., -1.]);
        assert_eq!(phases.map(|p| wave(1, p, 0)), [1., 0.5, 0., -0.5]);
        assert_eq!(phases.map(|p| wave(2, p, 0)), [-1., -0.5, 0., 0.5]);
        assert_eq!(phases.map(|p| wave(3, p, 0)), [1., 1., -1., -1.]);
        let v = voice(1, 4, false, 64, 127);
        assert_eq!(
            [0, 1, 2].map(|i| Lfo::new(i, &v, 313).held),
            [0x8a9f4ebe, 0xa2065728, 0xb96d5f92]
        );
    }

    #[test]
    fn pitch_modulation_reaches_the_sounding_voice() {
        use super::super::voice::Osc;
        use drawbar_format::bits::Packed;
        let mut v = voice(2, 0, false, 80, 36);
        v.amp_env_decay = Packed::from_bits(127).unwrap();
        let perf = ns4::SynthPerformance::try_from([0u8; 47]).unwrap();
        let mut synth = Osc::new(&v, &perf, false);
        let mut generator = Lfo::new(0, &v, 313);
        synth.note(69, 100, 0, 1.);
        let mut crossings = Vec::new();
        let mut last = 0.;
        for chunk in 0..100 {
            let mut block = Block::default();
            generator.render(&v, [0.; 3], 48000., 120., 480, &mut block);
            let (mut l, mut r) = ([0.; 480], [0.; 480]);
            synth.render(&v, &mut l, &mut r, 48000., [0.; 3], 0., &block, None);
            for (i, sample) in l.into_iter().enumerate() {
                if last < 0. && sample >= 0. {
                    crossings.push((chunk * 480 + i) as f64 - (sample / (sample - last)) as f64);
                }
                last = sample;
            }
        }
        let trace: Vec<_> = crossings
            .windows(2)
            .map(|p| 12. * (48000. / (440. * (p[1] - p[0]))).log2())
            .collect();
        assert!((430..450).contains(&trace.len()));
        let peaks = trace
            .windows(3)
            .filter(|w| w[0] < w[1] && w[1] > w[2] && w[1] > 1.7)
            .count();
        assert!((13..=15).contains(&peaks), "{peaks} cycles");
        let span = trace.iter().copied().fold(f64::NEG_INFINITY, f64::max)
            - trace.iter().copied().fold(f64::INFINITY, f64::min);
        assert!((3.6..4.1).contains(&span), "{span} semitones");
    }

    #[test]
    fn timing_and_destinations_do_not_depend_on_buffer_size() {
        for sr in [44100., 48000., 96000.] {
            for target in 0..=3 {
                for sync in [true, false] {
                    let v = voice(target, 4, sync, 127, 36);
                    let mut a = Lfo::new(1, &v, 313);
                    let mut b = Lfo::new(1, &v, 313);
                    let mut full = Block::default();
                    let mut part = Block::default();
                    for _ in 0..8 {
                        a.render(&v, [0.; 3], sr, 140., 512, &mut full);
                        for j in (0..512).step_by(64) {
                            b.render(&v, [0.; 3], sr, 140., 64, &mut part);
                            for (t, (x, y)) in [
                                (&full.ctrl, &part.ctrl),
                                (&full.pitch, &part.pitch),
                                (&full.cutoff, &part.cutoff),
                            ]
                            .into_iter()
                            .enumerate()
                            {
                                assert_eq!(&x[j..j + 64], &y[..64]);
                                if t + 1 != target as usize {
                                    assert_eq!(&y[..64], &[0.; 64]);
                                } else {
                                    assert!(y[..64].iter().any(|z| *z != 0.));
                                }
                                if t != 1 {
                                    assert!(y[0] >= 0.);
                                }
                            }
                        }
                    }
                    assert_eq!(a.held, b.held);
                    assert_eq!(a.phase, b.phase);
                }
            }
        }
    }
    #[test]
    fn high_rate_latches_even_ticks_and_skips_pitch_smoothing() {
        let v = voice(2, 0, false, 127, 73);
        let mut lfo = Lfo::new(0, &v, 313);
        let mut block = Block::default();
        lfo.render(
            &v,
            [0.; 3],
            super::super::voice::CONTROL_HZ as f32,
            120.,
            64,
            &mut block,
        );
        assert_eq!(block.pitch[0], 0.);
        for j in (1..63).step_by(2) {
            assert_eq!(block.pitch[j], block.pitch[j + 1]);
        }
        assert!((block.pitch[29] - 12. * (-0.106604576)).abs() < 1e-5);
        assert!((block.pitch[31] - 12. * 0.08628845).abs() < 1e-5);
    }
    #[test]
    #[ignore]
    fn synth_motion_lfo_taps() {
        use std::{env, fs, path::PathBuf};
        let root = PathBuf::from(env::var("EMBER_SYNTH_MOTION_LAB").unwrap());
        for line in fs::read_to_string(root.join("lfo.txt")).unwrap().lines() {
            let args: Vec<_> = line.split_whitespace().collect();
            let [path, dest, shape, rate, sync, sr, n] = args[..] else {
                panic!("{line}")
            };
            let dest: u8 = dest.parse().unwrap();
            let sr = sr.parse().unwrap();
            let v = voice(
                dest,
                shape.parse().unwrap(),
                sync == "1",
                rate.parse().unwrap(),
                73,
            );
            let mut lfo = Lfo::new(0, &v, 313);
            let mut block = Block::default();
            let mut n = n.parse::<usize>().unwrap();
            let mut out = Vec::new();
            while n > 0 {
                let len = n.min(317);
                lfo.render(&v, [0.; 3], sr, 120., len, &mut block);
                let source = match dest {
                    1 => &block.ctrl,
                    2 => &block.pitch,
                    _ => &block.cutoff,
                };
                for x in &source[..len] {
                    out.extend_from_slice(&x.to_le_bytes());
                }
                n -= len;
            }
            fs::write(root.join(path), out).unwrap();
        }
    }
}
