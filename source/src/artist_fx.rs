use super::*;
#[path = "artist_amp.rs"]
mod amp;
#[path = "artist_comp.rs"]
mod comp;
#[path = "artist_delay.rs"]
mod delay;
#[cfg(test)]
#[path = "artist_mix_tests.rs"]
mod mix_tests;
#[path = "artist_mod.rs"]
mod modulation;
#[path = "artist_room.rs"]
mod room;
#[cfg(test)]
#[path = "artist_fx_tests.rs"]
mod tests;
use room::{Room, RoomParams};
use std::f32::consts::TAU;

// The cursor addresses the next write. A delay of one sample reads the last
// completed frame, with fractional interpolation toward the older frame.
struct Line {
    data: Vec<[f32; 2]>,
    at: usize,
}
impl Line {
    fn new(size: usize) -> Self {
        assert!(size.is_power_of_two());
        Self {
            data: vec![[0.; 2]; size],
            at: 0,
        }
    }
    fn reset(&mut self) {
        self.data.fill([0.; 2]);
        self.at = 0;
    }
    fn tap(&self, samples: f32, c: usize) -> f32 {
        let mask = self.data.len() - 1;
        let d = samples.clamp(1., (mask - 1) as f32);
        let i = self.at.wrapping_sub(d as usize);
        let first = self.data[i & mask][c];
        first + d.fract() * (self.data[i.wrapping_sub(1) & mask][c] - first)
    }
    fn push(&mut self, x: [f32; 2]) {
        self.data[self.at] = x;
        self.at = (self.at + 1) & (self.data.len() - 1);
    }
}

pub(super) struct Bus {
    pub synth: bool,
    pub grid: Option<(f64, f32)>,
    mod1: modulation::Mod1,
    mod2: modulation::Mod2,
    delay: delay::Delay,
    cabinet: amp::Amp,
    amp_path: Option<(u8, bool, u32, bool)>,
    pub(super) speakers: Option<std::sync::Arc<speaker::Bank>>,
    convolution: speaker::State,
    stream: speaker::Stream,
    amp_front: amp::Amp,
    room: Room,
    compressor: comp::Compressor,
    // Source calibration is independent of the fader and its mute sentinel.
    pub scale: f32,
    pub mono: bool,
    gain: f32,
    control: StripControl,
}

#[derive(Default)]
struct StripControl {
    phase: f64,
    gains: Option<[f32; 3]>,
}

impl StripControl {
    // Positive DSP state words truncate when stored to single precision.
    // The rounding direction matters over hundreds of feedback iterations.
    fn store(v: f64) -> f32 {
        if v < 1e-30 {
            return 0.;
        }
        let y = v as f32;
        f32::from_bits(y.to_bits() - u32::from(y as f64 > v))
    }
    fn target(pan: f32, mono: bool) -> [f32; 3] {
        if mono {
            // The synth and piano DSPs collapse to the left lane before
            // processing. The output matrix selects that lane for 1..4.
            [0.5, 0., 1.]
        } else {
            [
                (1. - pan) * (1. + pan / 3.),
                (1. + pan) * (1. - pan / 3.),
                0.,
            ]
        }
    }

    // One tick is 2 piano frames or 4 synth frames. Keep both stages on
    // this timebase across arbitrary host block boundaries.
    fn process(
        &mut self,
        gain: &mut f32,
        level: f32,
        target: [f32; 3],
        tick: f64,
        [l, r]: [f32; 2],
    ) -> [f32; 2] {
        const C: f64 = 0.99499994_f32 as f64;
        let pan = self.gains.get_or_insert_with(|| {
            // Program recall has already settled by the first note.
            *gain = level;
            target
        });
        while self.phase <= 0. {
            let v = if level > 0. { level } else { -0.05 };
            *gain = Self::store(*gain as f64 * C + v as f64 * (1. - C));
            if *pan != target {
                for i in 0..3 {
                    pan[i] = Self::store(pan[i] as f64 * C + target[i] as f64 * 0.005_f32 as f64);
                }
            }
            self.phase += 1.;
        }
        self.phase -= tick;
        [(l + r * pan[2]) * pan[0], (r + l * pan[2]) * pan[1]]
    }
}

impl Bus {
    pub fn trigger_pump(&mut self, f: &ns4::FxChain) {
        if f.mod_1_enabled && raw(f.mod_1_mode) == 11 {
            self.mod1.trigger_pump();
        }
    }
    pub fn new() -> Self {
        Self {
            synth: false,
            grid: None,
            mod1: Default::default(),
            mod2: modulation::Mod2::new(),
            delay: delay::Delay::new(),
            cabinet: Default::default(),
            amp_path: None,
            speakers: None,
            convolution: Default::default(),
            stream: Default::default(),
            amp_front: Default::default(),
            room: Room::new(),
            compressor: Default::default(),
            scale: 1.,
            mono: false,
            gain: 0.,
            control: Default::default(),
        }
    }
    pub fn reset(&mut self) {
        self.grid = None;
        self.mod1 = Default::default();
        self.mod2.reset();
        self.delay.reset();
        self.cabinet = Default::default();
        self.amp_path = None;
        self.convolution.reset();
        self.stream.reset();
        self.amp_front = Default::default();
        self.room.reset();
        self.compressor = Default::default();
        self.scale = 1.;
        self.mono = false;
        self.gain = 0.;
        self.control = Default::default();
    }
    pub fn dry(&mut self, l: &mut [f32], r: &mut [f32], level: f32, pan: f32, sr: f32) {
        let target = StripControl::target(pan, self.mono);
        let tick = 21701.171875 / sr.max(1.) as f64;
        for (x, y) in l.iter_mut().zip(r) {
            let [l, r] = self
                .control
                .process(&mut self.gain, level, target, tick, [*x, *y]);
            let gain = self.gain * self.scale;
            *x = l * gain;
            *y = r * gain;
        }
    }
    pub fn mix(
        &mut self,
        f: &ns4::FxChain,
        cc: [f32; 3],
        sr: f32,
        l: &mut [f32],
        r: &mut [f32],
        level: f32,
        pan: f32,
        space: f32,
        bpm: f32,
    ) {
        macro_rules! value {
            ($base:ident,$wheel:ident,$touch:ident,$pedal:ident) => {
                modulated(unit(f.$base), morph(f.$wheel, f.$touch, f.$pedal), cc)
            };
        }
        if !f.mod_1_enabled {
            self.mod1.clear_pedal();
        }
        let mod1 = f.mod_1_enabled.then(|| {
            self.mod1.synth = self.synth;
            let mode = raw(f.mod_1_mode);
            let rate = value!(
                mod_1_rate,
                mod_1_rate_wheel,
                mod_1_rate_aftertouch,
                mod_1_rate_ctrl_pedal
            );
            let hz = modulation::mod1_rate(mode, rate, f.mod_1_master_clock_enabled, bpm);
            self.mod1.sync_step = None;
            if f.mod_1_master_clock_enabled && matches!(mode, 0..=3 | 8 | 10) {
                if let Some((beat, grid_bpm)) = self.grid {
                    let cycles = modulation::mod1_rate(mode, rate, true, 60.);
                    self.mod1.sync_step = Some(cycles as f64 * grid_bpm as f64 / (60. * sr as f64));
                    self.mod1.align(beat * cycles as f64);
                }
            }
            (
                mode,
                hz,
                value!(
                    mod_1_amount,
                    mod_1_amount_wheel,
                    mod_1_amount_aftertouch,
                    mod_1_amount_ctrl_pedal
                ),
            )
        });
        let mod2 = f.mod_2_enabled.then(|| {
            modulation::Params::new(
                raw(f.mod_2_mode),
                value!(
                    mod_2_amount,
                    mod_2_amount_wheel,
                    mod_2_amount_aftertouch,
                    mod_2_amount_ctrl_pedal
                ),
                value!(
                    mod_2_rate,
                    mod_2_rate_wheel,
                    mod_2_rate_aftertouch,
                    mod_2_rate_ctrl_pedal
                ),
                sr,
            )
            .for_bus(self.synth)
        });
        let kind = raw(f.amp_sim_eq_mode);
        let bank = self
            .speakers
            .as_ref()
            .filter(|_| f.amp_sim_eq_enabled && (1..=6).contains(&kind));
        let clock = bank.and_then(|b| b.clock(sr, self.synth, kind));
        let params = |rate| {
            amp::Params::new(
                f,
                value!(
                    amp_sim_eq_freq,
                    amp_sim_eq_freq_wheel,
                    amp_sim_eq_freq_aftertouch,
                    amp_sim_eq_freq_ctrl_pedal
                ),
                value!(
                    amp_sim_eq_drive,
                    amp_sim_eq_drive_wheel,
                    amp_sim_eq_drive_aftertouch,
                    amp_sim_eq_drive_ctrl_pedal
                ),
                rate,
                self.synth,
            )
        };
        let amp = f
            .amp_sim_eq_enabled
            .then(|| params(clock.map_or(sr, |c| c.rate())));
        let fast = clock.map(|_| params(sr));

        let path = amp
            .as_ref()
            .map(|_| (kind, self.synth, sr.to_bits(), bank.is_some()));
        if self.amp_path != path {
            // A disabled or different amp must not resume a frozen tail.
            self.cabinet = Default::default();
            self.convolution.reset();
            self.stream.reset();
            self.amp_front = Default::default();
            self.amp_path = path;
        }
        let kernel = bank.filter(|_| sr < 32000.).and_then(|bank| {
            let rate = if self.synth { 2. * sr } else { sr };
            bank.kernel(rate, self.synth, kind)
        });
        let delay = f.delay_enabled.then(|| {
            // drawbar exposes the high seven bits and preserves the low seven.
            let bytes: [u8; 52] = f.into();
            let index = raw(f.delay_tempo) as f32 + (bytes[30] & 127) as f32 / 128.;
            let offset = morph(
                f.delay_tempo_wheel,
                f.delay_tempo_aftertouch,
                f.delay_tempo_ctrl_pedal,
            )
            .iter()
            .zip(cc)
            .map(|(a, b)| a * b)
            .sum::<f32>();
            let seconds = delay::seconds(
                index + offset * 127.,
                f.delay_tempo_master_clock_enabled,
                bpm,
            );
            delay::Params::new(
                sr,
                seconds,
                raw(f.delay_normal_analog) != 0,
                f.delay_ping_pong_enabled,
                raw(f.delay_effects),
                value!(
                    delay_mix,
                    delay_mix_wheel,
                    delay_mix_aftertouch,
                    delay_mix_ctrl_pedal
                ),
                value!(
                    delay_feedback,
                    delay_feedback_wheel,
                    delay_feedback_aftertouch,
                    delay_feedback_ctrl_pedal
                ),
                raw(f.delay_filter_type),
            )
            .for_bus(self.synth)
        });
        let compressor = f
            .comp_enabled
            .then(|| comp::Params::new(unit(f.comp_amount), raw(f.comp_response) != 0, sr));
        if compressor.is_none() {
            self.compressor = Default::default();
        }
        let wet = value!(
            reverb_amount,
            reverb_amount_wheel,
            reverb_amount_aftertouch,
            reverb_amount_ctrl_pedal
        ) * space;
        let room = f.reverb_enabled.then(|| {
            RoomParams::new(sr, raw(f.reverb_type), raw(f.reverb_dark_bright)).for_bus(self.synth)
        });
        let target = StripControl::target(pan, self.mono);
        let tick = 21701.171875 / sr.max(1.) as f64;
        for (left, right) in l.iter_mut().zip(r) {
            let mut x = self
                .control
                .process(&mut self.gain, level, target, tick, [*left, *right]);
            let gain = self.gain * self.scale;
            if let Some((mode, hz, amount)) = mod1 {
                self.mod1.tick(&mut x, mode, hz, amount, sr, cc[2]);
            }
            if let Some(p) = &mod2 {
                self.mod2.tick(&mut x, p);
            }
            if let Some(p) = &amp {
                if let (Some(c), Some(params)) = (clock, fast.as_ref()) {
                    if self.stream.pristine() && x == [0.; 2] {
                        self.amp_front.silent_preamp(params);
                        self.stream.silent_clock(c, || self.cabinet.silent_preamp(p));
                    } else {
                        let mut early = x;
                        self.amp_front.preamp(params, &mut early);
                        self.stream.process(c, &mut x, early, |sample| {
                            self.cabinet.preamp(p, sample);
                        });
                    }
                } else if let Some(h) = kernel {
                    if let Some(mid) = self.cabinet.preamp(p, &mut x) {
                        self.convolution.push(kind, mid);
                    }
                    self.convolution.tick(kind, h, &mut x);
                } else {
                    self.cabinet.tick(p, &mut x);
                }
            }
            if let Some(p) = &delay {
                self.delay.tick(p, &mut x);
            }
            if let Some(p) = &compressor {
                self.compressor.tick(p, &mut x);
            }
            if let Some(p) = &room {
                self.room.tick(p, &mut x, wet);
            }
            *left = x[0] * gain;
            *right = x[1] * gain;
        }
    }
}
