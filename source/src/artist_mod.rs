//! Clocked and free-running modulation. Each effect owns its input history, independent
//! of the echo return. A separate instance handles the modulated echo sends.
use super::{Line, TAU};

const MOD1_CLOCK: f64 = 21701.171875;
const RING_STEP: f64 = 2. * MOD1_CLOCK / 16_777_216.;

pub(super) fn mod1_rate(mode: u8, rate: f32, sync: bool, bpm: f32) -> f32 {
    if sync && matches!(mode, 0..=3 | 8 | 10 | 11) {
        // Unlike delay, one cycle of the shared counter spans 32 beats.
        let i = (rate * 127.).round() as usize * 15 / 128;
        let cycles = [
            2., 3., 4., 6., 8., 12., 16., 24., 32., 48., 64., 96., 128., 192., 256.,
        ];
        return bpm * cycles[i.min(14)] / (60. * 32.);
    }
    let raw = rate * 127.;
    match mode {
        // A-Wah uses RATE for sensitivity and Wah PED for position.
        6 | 7 | 9 => rate,
        4 | 5 if raw < 0.5 => 0.,
        4 | 5 => {
            let code = (900. * (raw as f64 / 12.5).exp2()).floor();
            (code * RING_STEP) as f32
        }
        _ => ((12800. + 16384. * raw as f64) * (MOD1_CLOCK / 4294967296.)) as f32,
    }
}

include!("artist_wah.rs");

#[derive(Default)]
pub(super) struct Mod1 {
    pub synth: bool,
    phase: f64,
    pub sync_step: Option<f64>,
    mode: Option<u8>,
    clock: f64,
    motion: Motion1,
    wah: Wah,
    pump: Option<f32>,
    // Blend the modulation value, never the audio waveform, after a locate.
    last: Option<f32>,
    from: f32,
    transition: f32,
    pedal: PedalPump,
}

#[derive(Default)]
struct Motion1 {
    wave: f32,
    depth: f32,
    level: f32,
    bound: f32,
    ramp: f32,
}

impl Motion1 {
    fn control(&mut self, mode: u8, angle: f32, amount: f32, stopped: bool) {
        let glide = |state: &mut f32, target: f32, pole: f32| {
            *state = target + pole * (*state - target);
        };
        if mode < 4 {
            // Smooth the sine before clipping. Hard A-Pan starts on the
            // opposite side to soft A-Pan. Tremolo moves both sides together.
            let factor = [-1., 4., 1., 8.][mode as usize];
            glide(&mut self.wave, angle.sin(), 0.99078);
            glide(&mut self.level, 1. - 0.5 * amount, 0.99078);
            glide(&mut self.depth, factor * amount, 0.99078);
            let bound = if mode & 1 == 0 { 1. } else { amount };
            glide(&mut self.bound, bound, 0.99078);
        } else {
            glide(&mut self.depth, amount, 0.99951);
            glide(&mut self.level, 1. - amount, 0.99951);
            let step = if stopped { -0.001 } else { 0.001 };
            self.ramp = (self.ramp + step).clamp(0., 1.);
        }
    }

    fn ring(
        &self,
        x: &mut [f32; 2],
        stereo: bool,
        phase: f64,
        step: f64,
        fraction: f64,
        width: f64,
    ) {
        // A control period contains 2 or 4 carrier samples, spaced by half
        // a phase increment. Interpolate the final jump to the next period
        // at host rates that do not divide the control clock.
        let frame = fraction * width;
        let tail = (frame + 1. - width).max(0.);
        let advance = 1. + 0.5 * (1. / width - fraction + tail);
        let angle = ((phase + step * advance) as f32) * TAU;
        let (sine, cosine) = angle.sin_cos();
        let a = self.ramp * self.depth;
        let b = 1. + self.ramp * (self.level - 1.);
        x[0] *= b - a * cosine;
        x[1] *= b + a * if stereo { sine } else { -cosine };
    }
}

// Quadratic fit to the measured target, before its 0.99 control-rate pole.
fn pump_recovery(t: f32) -> f32 {
    (t * (1.161276 * t + 0.078384) - 0.011177).clamp(0., 1.)
}

#[derive(Default)]
struct PedalPump {
    phase: Option<f64>,
    recovery: f32,
}
impl PedalPump {
    fn tick(&mut self, rate: f32, sr: f32, update: bool) -> f32 {
        let Some(phase) = self.phase else {
            return 1.;
        };
        let previous = self.recovery;
        if update {
            self.recovery += 0.01 * (pump_recovery(phase as f32) - self.recovery);
        }
        let next = (phase + rate as f64 / sr as f64).min(1.);
        // Hold the endpoint until the gain has settled. Never wrap on hold.
        self.phase = (next < 1. || self.recovery < 0.999).then_some(next);
        if phase == 0. {
            previous
        } else {
            self.recovery
        }
    }
}

impl Mod1 {
    pub fn align(&mut self, cycles: f64) {
        let mut target = cycles.rem_euclid(1.);
        if target > 1. - 1e-10 {
            target = 0.;
        }
        if (target - self.phase).abs() > 1e-5 {
            if let Some(prev) = self.last {
                self.transition = 1.;
                self.from = prev;
            }
        }
        self.phase = target;
    }
    fn blend(&mut self, value: f32, sr: f32) -> f32 {
        let t = self.transition;
        self.transition = (t - 1. / (0.002 * sr)).max(0.);
        let y = value + (self.from - value) * t * t * (3. - 2. * t);
        self.last = Some(y);
        y
    }
    pub fn trigger_pump(&mut self) {
        if self.pedal.phase.is_none() {
            self.pedal.recovery = 1.;
        }
        self.pedal.phase = Some(0.);
    }
    pub fn clear_pedal(&mut self) {
        self.pedal = PedalPump::default();
    }
    pub fn tick(
        &mut self,
        x: &mut [f32; 2],
        mode: u8,
        rate: f32,
        amount: f32,
        sr: f32,
        pedal: f32,
    ) {
        if self.mode != Some(mode) {
            self.mode = Some(mode);
            self.motion = Motion1 {
                bound: if mode == 3 { 1. } else { 0. },
                ..Default::default()
            };
            self.clock = 1.;
            self.wah = Default::default();
            self.pump = None;
            self.last = None;
            self.transition = 0.;
            if mode != 11 {
                self.clear_pedal();
            }
        }
        let phase = self.phase;
        let width = if self.synth { 4. } else { 2. };
        let hz = if matches!(mode, 4 | 5) {
            // The double-rate synth bus has one fewer pitch bit. Recover
            // the integer before accumulation to avoid phase drift.
            let code = (rate as f64 / RING_STEP).round() as u32;
            (code & !u32::from(self.synth)) as f64 * RING_STEP
        } else {
            rate as f64
        };
        let step = self.sync_step.unwrap_or(hz / sr as f64);
        self.phase = (phase + step).fract();
        if self.sync_step.is_some() && self.phase > 1. - 1e-10 {
            self.phase = 0.;
        }
        let interval = MOD1_CLOCK / sr.max(8000.) as f64;
        let update = self.clock >= 1.;
        while self.clock >= 1. {
            self.clock -= 1.;
            let end = (phase + step * (1. - self.clock) / interval).rem_euclid(1.) as f32;
            match mode {
                0..=5 => self.motion.control(mode, end * TAU, amount, hz == 0.),
                6..=9 => self
                    .wah
                    .control(mode, rate, amount, end, pedal, self.synth, sr),
                10 => {
                    let gain = self.pump.get_or_insert_with(|| pump_recovery(phase as f32));
                    *gain += 0.01 * (pump_recovery(end) - *gain);
                }
                _ => {}
            }
        }
        let fraction = self.clock;
        self.clock += interval;
        match mode {
            0..=3 => {
                let m = &self.motion;
                let depth = (m.depth * m.wave).clamp(-m.bound, m.bound);
                let offset = self.blend(0.5 * depth, sr);
                x[0] *= self.motion.level + offset;
                x[1] *= self.motion.level + if mode < 2 { -offset } else { offset };
            }
            4 | 5 => self
                .motion
                .ring(x, mode == 5, phase, hz / MOD1_CLOCK, fraction, width),
            6..=9 => self.wah.process(x, mode < 8, fraction, interval),
            10 | 11 => {
                let target = if mode == 11 {
                    self.pedal.tick(rate, sr, update)
                } else {
                    self.pump.unwrap_or(1.)
                };
                // A seek just before a wrap must not stack two edge ramps.
                // Limit the actual gain, so amount changes cannot click either.
                let gain = 1. + amount * (target - 1.);
                let previous = self.last.unwrap_or(gain);
                let limit = 1.5 / (0.002 * sr);
                let gain = gain.clamp(previous - limit, previous + limit);
                self.last = Some(gain);
                for y in x {
                    *y *= gain;
                }
            }
            _ => {}
        }
    }
}

include!("artist_mod2.rs");

// Feed the isolated unit directly, without the layer gain ramp or other effects.
#[test]
#[ignore]
fn mod1_taps() {
    use std::{fs, path::PathBuf};
    let dir = PathBuf::from(std::env::var_os("EMBER_MOD1_LAB").unwrap());
    for line in fs::read_to_string(dir.join("jobs.txt")).unwrap().lines() {
        let mut cols = line.split_whitespace();
        let input = cols.next().unwrap();
        let output = cols.next().unwrap();
        let mut state = Mod1 {
            synth: cols.next().unwrap() == "synth",
            ..Default::default()
        };
        let mode = cols.next().unwrap().parse::<u8>().unwrap();
        let rate = cols.next().unwrap().parse::<f32>().unwrap() / 127.;
        let amount = cols.next().unwrap().parse::<f32>().unwrap() / 127.;
        let sr = cols.next().unwrap().parse::<f32>().unwrap();
        let trigger = cols.next().unwrap().parse::<usize>().unwrap();
        let hz = mod1_rate(mode, rate, false, 120.);
        let mut out = vec![];
        for (frame, pair) in fs::read(dir.join(input))
            .unwrap()
            .chunks_exact(8)
            .enumerate()
        {
            if frame == trigger {
                state.trigger_pump();
            }
            let mut x = [
                f32::from_le_bytes(pair[..4].try_into().unwrap()),
                f32::from_le_bytes(pair[4..].try_into().unwrap()),
            ];
            state.tick(&mut x, mode, hz, amount, sr, 0.);
            assert!(x.iter().all(|v| v.is_finite()));
            out.extend(x.into_iter().flat_map(f32::to_le_bytes));
        }
        fs::write(dir.join(output), out).unwrap();
    }
}

#[test]
fn pump_rounds_each_wrap_and_keeps_the_recovery_curve() {
    for sr in [44100., 48000., 96000.] {
        let mode = 10;
        // Measured at the first 5, 10, 25, 50, 75, 90 and 98% of a
        // cycle after starting at .99. At most one control tick of jitter.
        for (rate, reference) in [
            (
                mod1_rate(mode, 0.65, false, 120.),
                [
                    0.20434, 0.04503, 0.06297, 0.28150, 0.64595, 0.93427, 0.99472,
                ],
            ),
            (
                mod1_rate(mode, 1., true, 120.),
                [
                    0.50488, 0.25635, 0.07871, 0.24160, 0.58067, 0.85377, 0.95110,
                ],
            ),
        ] {
            let mut fx = Mod1 {
                phase: 0.99,
                ..Default::default()
            };
            let mut previous = 1.;
            let mut wraps = 0;
            let points = [0.05, 0.10, 0.25, 0.50, 0.75, 0.90, 0.98];
            let mut checked = 0;
            for _ in 0..(sr * 1.5 / rate) as usize {
                let phase = fx.phase;
                let t = phase as f32;
                let mut x = [1., -0.5];
                fx.tick(&mut x, mode, rate, 1., sr, 0.);
                assert_eq!(x[1], -0.5 * x[0]);
                assert!((x[0] - previous).abs() < 1.6 / (0.002 * sr));
                if wraps == 1 && checked < points.len() && t >= points[checked] {
                    assert!((x[0] - reference[checked]).abs() < 0.007);
                    checked += 1;
                }
                previous = x[0];
                if fx.phase < phase {
                    wraps += 1;
                }
            }
            assert_eq!(wraps, 2);
            assert_eq!(checked, points.len());
        }
    }
}

#[test]
fn pedal_pump_retriggers_smoothly_and_stops() {
    // Counter increments at the next control tick after frames 50, 90,
    // and 4000. A re-trigger restarts time without jumping back to unity.
    for (sr, first, second) in [
        (44100., 0.29049, 0.04265),
        (48000., 0.32120, 0.03953),
        (96000., 0.56960, 0.01421),
    ] {
        let mut fx = Mod1::default();
        let mut prev = 1.;
        for i in 0..sr as usize {
            if [50, 90, 4000].contains(&i) {
                fx.trigger_pump();
            }
            let mut x = [1., -0.5];
            fx.tick(&mut x, 11, 4., 1., sr, 0.);
            assert_eq!(x[1], -0.5 * x[0]);
            assert!((x[0] - prev).abs() < 1.6 / (0.002 * sr));
            if i <= 50 || i > 4000 + sr as usize / 4 {
                assert_eq!(x[0], 1.);
            }
            if i == 300 {
                assert!((x[0] - first).abs() < 0.001, "{sr} {x:?}");
            }
            if i == 4250 {
                assert!((x[0] - second).abs() < 0.002);
            }
            prev = x[0];
        }
    }
}

#[test]
fn synced_pump_wrap_and_seek_are_smooth_across_block_sizes() {
    let run = |n| {
        let mut fx = Mod1::default();
        let mut out = vec![];
        let step = 8. * 120. / (60. * 48000.);
        fx.sync_step = Some(step);
        for origin in [0., 3.998, 0., 0.375] {
            for i in 0..12000 {
                if i % n == 0 {
                    fx.align(origin + i as f64 * step);
                }
                let mut x = [1., -0.5];
                fx.tick(&mut x, 10, 16., 1., 48000., 0.);
                assert_eq!(x[1], -0.5 * x[0]);
                out.push(x[0]);
            }
        }
        for (i, pair) in out.windows(2).enumerate() {
            assert!(
                (pair[1] - pair[0]).abs() < 0.017,
                "block {n}, frame {i}, {pair:?}"
            );
        }
        out
    };
    let a = run(127);
    let b = run(512);
    assert!(a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-5));
}

#[test]
fn mod1_clock_has_its_own_divisions() {
    assert_eq!(mod1_rate(10, 0., true, 60.), 1. / 16.);
    assert_eq!(mod1_rate(2, 69. / 127., true, 126.), 2.1);
    assert_eq!(mod1_rate(0, 1., true, 120.), 16.);
    assert_eq!(mod1_rate(4, 1., true, 60.), mod1_rate(4, 1., false, 60.));
}

#[test]
fn pump_does_not_add_crossings_to_sustained_audio() {
    for mode in [10, 11] {
        for sr in [44100., 48000., 96000.] {
            let mut fx = Mod1::default();
            let mut previous = 0.;
            let mut crossings = 0;
            for n in 0..sr as usize {
                if mode == 11 && [340, 350, 6230, 12900].contains(&n) {
                    fx.trigger_pump();
                }
                let source = (TAU * (173. * n as f32 / sr + 0.09)).sin();
                let mut x = [source, -0.5 * source];
                fx.tick(&mut x, mode, 11., 0.97, sr, 0.);
                assert!(x[0] * source >= 0. && x[0].abs() <= source.abs());
                assert_eq!(x[1], -0.5 * x[0]);
                if previous * x[0] < 0. {
                    crossings += 1;
                }
                previous = x[0];
            }
            assert_eq!(crossings, 346);
        }
    }
}

#[test]
fn pan_direction_tremolo_link_and_ring_quadrature() {
    let sr = MOD1_CLOCK as f32 * 2.;
    for mode in 0..=5 {
        let mut fx = Mod1::default();
        let rate = mod1_rate(mode, 64. / 127., false, 120.);
        let mut stereo = [0.; 3];
        for n in 0..48000 {
            let mut x = [1., 1.];
            fx.tick(&mut x, mode, rate, 1., sr, 0.);
            if n == 2000 {
                match mode {
                    0 => assert!(x[0] < 0.02 && x[1] > 0.98),
                    1 => assert!(x[0] > 0.999 && x[1] < 0.001),
                    _ => {}
                }
            }
            if matches!(mode, 2..=4) {
                assert_eq!(x[0], x[1]);
            }
            if n >= 30000 {
                stereo[0] += x[0] * x[0];
                stereo[1] += x[1] * x[1];
                stereo[2] += x[0] * x[1];
            }
        }
        if mode == 5 {
            let corr = stereo[2] / (stereo[0] * stereo[1]).sqrt();
            assert!(corr.abs() < 0.01);
        }
    }
    let mut fx = Mod1::default();
    for _ in 0..48000 {
        let mut x = [0.125, -0.0625];
        fx.tick(&mut x, 5, mod1_rate(5, 0., false, 120.), 1., sr, 0.);
        assert_eq!(x, [0.125, -0.0625]);
    }
}

#[test]
fn wah_pedal_follows_last_motion_and_auto_wah_channels_are_independent() {
    let mut wah = Wah::default();
    for (rate, pedal, expected) in [
        (0.8, 0., 0.8),
        (0.8, 0.4, 0.4),
        (0.8, 0., 0.),
        (0.3, 0., 0.3),
    ] {
        wah.control(9, rate, 1., 0., pedal, false, 48000.);
        assert_eq!(wah.position, expected);
    }
    for mode in [6, 7] {
        let mut pair = Mod1::default();
        let mut single = Mod1::default();
        for n in 0..20000 {
            let pilot = 0.008 * (TAU * n as f32 / 95.).sin();
            let mut x = [if n % 32 < 16 { 0.35 } else { -0.35 }, pilot];
            let mut y = [0., pilot];
            pair.tick(&mut x, mode, 0.7, 1., 48000., 0.);
            single.tick(&mut y, mode, 0.7, 1., 48000., 0.);
            assert_eq!(x[1], y[1]);
            assert_eq!(y[0], 0.);
        }
        assert!(pair.wah.voices[0].sweep > pair.wah.voices[1].sweep + 0.5);
    }
}
