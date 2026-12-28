// Preview oscillators with optional factory Wave cycles.
use super::*;
#[path = "artist_adr.rs"]
mod adr;
pub(super) use adr::CLOCK as CONTROL_HZ;
#[cfg(test)]
use adr::{adr_multiplier, adr_seconds};
pub(crate) use adr::{Adr, Envelope};
#[path = "artist_analog.rs"]
mod analog;
#[path = "artist_fm.rs"]
mod fm;
#[path = "artist_shape.rs"]
mod shape;
#[path = "artist_source.rs"]
mod source;
use fm::Fm;
pub(crate) use source::{Converter, Stereo as SampleConverter, WIDTH as SAMPLE_WIDTH};
use std::f32::consts::TAU;

// A poly synth layer can use all 48 channels when the others are idle.
// The physical channel determines the tuning and initial phase of a Pure
// oscillator. Mono/Legato use their own pitch path.
const CHANNELS: usize = 48;

#[derive(Clone, Copy, Default)]
struct Note {
    age: u64,
    vib_frames: u32,
    velocity: f32,
    output_gain: f32,
    gain_from: [f32; 2],
    lane: u8,
    lane_gain: [f32; 2],
    gain_remaining: f32,
    osc: Envelope,
    dc: [f32; 2],
    bank_phase: [f32; 16],
    filter: filter::Filter,
    key: u8,
    ch: u8,
    held: bool,
    pedal: bool,
    phase: f32,
    amp: f32,
    env: Envelope,
    last: [f32; 2],
}
impl Note {
    fn lane_target(&self) -> [f32; 2] {
        match self.lane {
            1 => [1., 0.],
            2 => [0., 1.],
            _ => [1., 1.],
        }
    }
    // On a reused mono voice the measured L/R gains take 23 ms per
    // e-fold. Other voices retain their own lane through the release.
    fn lanes(&mut self, target: [f32; 2], step: f32) -> [f32; 2] {
        if self.lane_gain != target {
            for (v, goal) in self.lane_gain.iter_mut().zip(target) {
                *v += (goal - *v) * step;
                if (goal - *v).abs() < 0.0001 {
                    *v = goal;
                }
            }
        }
        self.lane_gain
    }
    fn gains(&self) -> [f32; 2] {
        if self.gain_remaining <= 0. {
            return [self.amp, self.output_gain];
        }
        [
            self.amp + (self.gain_from[0] - self.amp) * self.gain_remaining,
            self.output_gain + (self.gain_from[1] - self.output_gain) * self.gain_remaining,
        ]
    }
}
pub(super) struct Osc {
    pub(super) table: Option<std::sync::Arc<wave::Table>>,
    wave_players: Option<Box<[wave::Player; CHANNELS]>>,
    noise_players: Option<Box<[analog::Noises; CHANNELS]>>,
    fm_players: Option<Box<[fm::Player; CHANNELS]>>,
    tuning: wave::Tuning,
    notes: Box<[Note; CHANNELS]>,
    stolen: CutTail,
    amp_velocity: u8,
    pedal: bool,
    kind: u8,
    fm: Fm,
    cat: u8,
    wave: u8,
    mono: bool,
    legato: bool,
    unison: u8,
    super_pan: [(f32, f32); 16],
}

// Gather channel ownership from live layers. Keeping the age with the
// voice also transfers the order through a panel edit, and dropping a
// layer cannot leave phantom reservations. Only scan on a new attack.
fn allocate<'a>(layers: impl Iterator<Item = (usize, &'a Osc)>) -> (usize, Option<usize>, u64) {
    let mut owners = [(0, 0, None); CHANNELS];
    let mut age = 0;
    for (j, synth) in layers.filter(|(_, synth)| !synth.mono) {
        for (owner, note) in owners.iter_mut().zip(synth.notes.iter()) {
            if note.age == 0 {
                continue;
            }
            debug_assert!(owner.2.is_none());
            age = age.max(note.age);
            // Prefer unused channels. After that prefer finished notes,
            // then released notes (including sustained notes), then held
            // notes. Within a class use the oldest attack, not key order.
            let rank = if note.amp == 0. {
                1
            } else if note.held {
                3
            } else {
                2
            };
            *owner = (rank, note.age, Some(j));
        }
    }
    let (slot, owner) = owners
        .iter()
        .enumerate()
        .min_by_key(|(_, v)| (v.0, v.1))
        .unwrap();
    (slot, owner.2, age.saturating_add(1))
}

fn channel(layers: &[Option<Osc>; 3]) -> (usize, Option<usize>, u64) {
    allocate(
        layers
            .iter()
            .enumerate()
            .filter_map(|(i, s)| s.as_ref().map(|s| (i, s))),
    )
}

// A silent KB Sync pickup only advances the idle channel order. Never
// displace a sounding, sustained or releasing note to accommodate it.
pub(super) fn reserve_idle(layers: &mut [Option<Osc>; 3], layer: usize) {
    if !matches!(&layers[layer], Some(s) if !s.mono) {
        return;
    }
    let (slot, previous, age) = channel(layers);
    let owner = layers[previous.unwrap_or(layer)].as_mut().unwrap();
    let n = &mut owner.notes[slot];
    if n.amp == 0. {
        if n.age == 0 {
            // A future reuse must see the original center-lane phase.
            n.bank_phase = analog::pure_phases(slot, 0, owner.unison);
        }
        n.age = age;
    }
}

pub(super) fn poly_lane(
    layers: &mut [Option<Osc>; 3],
    layer: usize,
    k: u8,
    vel: u8,
    ch: u8,
    gain: f32,
    lane: u8,
) {
    let Some(synth) = &mut layers[layer] else {
        return;
    };
    debug_assert!(!synth.mono);
    synth.release(k, ch);
    if vel == 0 || gain == 0. {
        return;
    }
    let (slot, previous, age) = channel(layers);
    if let Some(other) = previous.filter(|&j| j != layer) {
        let prior = layers[other].as_mut().unwrap();
        let old = std::mem::take(&mut prior.notes[slot]);
        if old.amp > 0. {
            prior.stolen.add(old.last);
        }
    }
    layers[layer]
        .as_mut()
        .unwrap()
        .start(slot, age, k, vel, ch, gain, lane);
}
// A normalized phase and a sub-cycle increment need at most one wrap.
#[inline]
fn advance(x: f32) -> f32 {
    if x >= 1. {
        x - 1.
    } else {
        x
    }
}

#[inline]
fn saw(t: f32, d: f32) -> f32 {
    let mut y = 2. * t - 1.;
    if t < d {
        y += (1. - t / d).powi(2)
    } else if t > 1. - d {
        y -= (1. + (t - 1.) / d).powi(2)
    }
    y
}
fn pure(k: u8, x: f32, d: f32, noise: f32) -> f32 {
    match k {
        0 => (TAU * x).sin(),
        1 => 1. - 4. * (x - 0.5).abs(),
        2 => saw(x, d),
        3..=5 => {
            let w = [0.5, 1. / 3., 0.1][(k - 3) as usize];
            saw(x, d) - saw((x + w).fract(), d)
        }
        _ => noise,
    }
}
fn osc_modulation(depth: f32, level: f32) -> f32 {
    // An inverted envelope opens as the level decays.
    if depth < 0. {
        -depth * (1. - level)
    } else {
        depth * level
    }
}

// Both pitch destinations share one amount law. Interpolate morphs.
fn osc_pitch_semitones(depth: f32, level: f32) -> f32 {
    let u = depth.clamp(-1., 1.);
    let pos = u.abs() * 127.;
    let i = (pos as usize).min(126);
    let a = lfo::pitch_depth(i as u8);
    let b = lfo::pitch_depth(i as u8 + 1);
    let value = a + (b - a) * (pos - i as f32);
    value.copysign(u) * level
}

// Initial phase estimates from the slopes across adjacent high harmonics
// of two isolated Super Saw notes. Keep the voices spread at note-on.
const SUPER_START: [f32; 16] = [
    0.669, 0.432, 0.721, 0.730, 0.107, 0.077, 0.909, 0.648, 0.708, 0.528, 0.762, 0.413, 0.152,
    0.661, 0.124, 0.162,
];

// Pan thirds inferred from the complex L/R ratios of resolved Super Saw
// partials. The upper eight voices mirror the lower bank in reverse order.
fn super_pan(level: u8) -> [(f32, f32); 16] {
    let lower = match level {
        0 => [0; 8],
        1 => [-1, 0, -1, 0, -2, 0, -1, 0],
        2 => [-2, 1, -2, 1, -3, 1, -2, 1],
        _ => [-3, 2, -3, 1, -3, 2, -3, 2],
    };
    std::array::from_fn(|i| {
        let pan = if i < 8 { lower[i] } else { -lower[15 - i] } as f32 / 3.;
        let left = (1. + pan).sqrt();
        let right = (1. - pan).sqrt();
        ((left + right) * 0.5, (left - right) * 0.5)
    })
}

// Centre spacing in thousandths of the root frequency. The isolated U3
// sweep follows the same fourth-power control law as the other Super waves.
fn super_spacing(ctrl: f32) -> f32 {
    let t = ctrl + 0.06;
    2.0231 * (t + 2. * t.powi(4))
}

fn super_steps(d: f32, ctrl: f32) -> [f32; 16] {
    let spacing = super_spacing(ctrl);
    std::array::from_fn(|i| {
        let index = i as f32 - 7.5;
        d * (1.000527 + spacing * 0.001 * index * (1. + 0.00287 * index))
    })
}

fn super_saw(phases: &mut [f32; 16], steps: &[f32; 16], pan: &[(f32, f32); 16]) -> (f32, f32) {
    let mut sum = 0.;
    let mut side = 0.;
    for i in 0..16 {
        let voice = -saw(phases[i], steps[i]);
        sum += voice * pan[i].0;
        side += voice * pan[i].1;
    }
    // Vectorize the phase updates independently of the ordered stereo sum.
    for i in 0..16 {
        phases[i] = advance(phases[i] + steps[i]);
    }
    (sum * 0.0859, side * 0.0859)
}

// Ascending pitches match the phase and pan estimates above. Square uses
// seven pairs, the table oscillators use the four innermost pairs.
fn super_bank(
    phases: &mut [f32; 16],
    pan: &[(f32, f32); 16],
    d: f32,
    ctrl: f32,
    square: bool,
    mut sample: impl FnMut(f32, f32) -> f32,
) -> [f32; 2] {
    let t = ctrl + 0.06;
    let spread = (t + 2. * t.powi(4)) * if square { 0.35 } else { 0.75 };
    let trim = if square { 1 } else { 4 };
    let gain = if square {
        0.064
    } else {
        1.056 * std::f32::consts::FRAC_1_SQRT_2 * 0.5
    };
    let mut out = [0.; 2];
    for i in trim..16 - trim {
        let cents = (i as f32 - 7.5) * 10.;
        let detune = spread * ((cents / 1200.).exp2() - 1.);
        let step = if square {
            d * (1.000527 + detune)
        } else {
            d * 1.000527 * (1. + detune)
        };
        let read = if square {
            phases[i]
        } else {
            (phases[i] + step).fract()
        };
        let value = sample(read, step) * gain;
        out[0] += pan[i].0 * value;
        out[1] += pan[i].1 * value;
        phases[i] = (phases[i] + step).fract();
    }
    out
}

fn super_fallback(w: u8, phase: f32, step: f32) -> f32 {
    // With no local OS, keep the three table voices distinct.
    let fundamental = (TAU * phase).sin();
    match w {
        2 => {
            [1., 0.55, 0.42, 0.36, 0., 0.33, 0., 0.25]
                .iter()
                .enumerate()
                .take_while(|(i, _)| (*i + 1) as f32 * step < 0.48)
                .map(|(i, g)| g * (TAU * phase * (i + 1) as f32).sin())
                .sum::<f32>()
                * 0.4
        }
        3 => 0.75 * saw(phase, step) + 0.18 * fundamental,
        _ => 0.48 * pure(3, phase, step, 0.) + 0.16 * fundamental,
    }
}

// Pre-309 stores Bell and Noise in separate categories.
fn legacy_analog(cat: u8, wave: u8) -> (u8, u8) {
    match (cat, wave) {
        (6, _) => (7, 2),
        (7, 0) => (0, 6),
        (7, 2) => (7, 1),
        (7, _) => (7, 0),
        _ => ([0, 3, 4, 5, 6, 2][cat as usize], wave),
    }
}

impl Osc {
    pub(super) fn super_table_id(&self) -> Option<usize> {
        match (self.kind, self.cat, self.wave) {
            (0, 6, 2) => Some(8),
            (0, 6, 3) => Some(24),
            (0, 6, 4) => Some(25),
            _ => None,
        }
    }
    pub fn new(v: &ns4::SynthVoice, a: &ns4::SynthPerformance, old: bool) -> Self {
        let cat = raw(v.analog_cat_knob_2);
        let kind = raw(v.analog_type_knob_1);
        let wave = raw(v.analog_wave_partial_knob_3);
        let (cat, wave) = if old && kind == 0 {
            legacy_analog(cat, wave)
        } else {
            (cat, wave)
        };
        let needs_table = kind == 3 || matches!((kind, cat, wave), (0, 6, 2..=4));
        Self {
            table: None,
            wave_players: needs_table.then(|| Box::new([wave::Player::default(); CHANNELS])),
            noise_players: matches!((kind, cat, wave), (0, 0, 6) | (0, 7, 0..=1))
                .then(analog::Noises::prepare),
            fm_players: matches!(kind, 1 | 2).then(fm::Player::prepare),
            tuning: wave::Tuning::new(raw(a.unison_level)),
            notes: Box::new([Note::default(); CHANNELS]),
            stolen: CutTail::default(),
            amp_velocity: raw(v.amp_env_velocity),
            pedal: false,
            kind,
            fm: Fm::new(kind, cat, wave),
            cat,
            wave,
            mono: a.mono_enabled || a.legato_enabled,
            legato: a.legato_enabled,
            unison: raw(a.unison_level),
            super_pan: super_pan(raw(a.unison_level)),
        }
    }
    pub fn inherit(&mut self, old: &mut Self) {
        self.pedal = old.pedal;
        std::mem::swap(&mut self.notes, &mut old.notes);
        self.stolen = std::mem::take(&mut old.stolen);
        if (self.kind, self.cat, self.wave, self.unison)
            == (old.kind, old.cat, old.wave, old.unison)
        {
            std::mem::swap(&mut self.wave_players, &mut old.wave_players);
            std::mem::swap(&mut self.noise_players, &mut old.noise_players);
            std::mem::swap(&mut self.fm_players, &mut old.fm_players);
        }
    }
    pub fn reset(&mut self) {
        self.notes.fill(Note::default());
        self.stolen = CutTail::default();
        self.pedal = false;
    }
    pub fn pedal(&mut self, on: bool) {
        self.pedal = on;
        if !on {
            for n in self.notes.iter_mut() {
                n.pedal = false
            }
        }
    }
    pub fn note(&mut self, k: u8, vel: u8, ch: u8, gain: f32) {
        self.note_lane(k, vel, ch, gain, 0);
    }
    pub fn note_lane(&mut self, k: u8, vel: u8, ch: u8, gain: f32, lane: u8) {
        self.release(k, ch);
        if vel != 0 && gain != 0. {
            let (slot, _, age) = if self.mono {
                (0, None, 0)
            } else {
                // Standalone oscillator probes have just one layer.
                allocate(std::iter::once((0, &*self)))
            };
            self.start(slot, age, k, vel, ch, gain, lane);
        }
    }
    fn release(&mut self, k: u8, ch: u8) {
        for n in self.notes.iter_mut() {
            if n.key == k && n.ch == ch && n.held {
                n.held = false;
                n.pedal = self.pedal
            }
        }
    }
    fn start(&mut self, i: usize, age: u64, k: u8, vel: u8, ch: u8, gain: f32, lane: u8) {
        let n = &mut self.notes[i];
        if self.mono && n.amp > 0. && (n.held || n.env.level() > 0.) {
            // A full-length arp step can switch accent or split gain
            // while the mono oscillator is near its peak.
            n.gain_from = n.gains();
            n.gain_remaining = 1.;
            if !self.legato || !n.held {
                // Mono restarts from the current envelope values. Legato
                // skips that restart while two physical keys overlap.
                n.env.retrigger();
                n.osc.retrigger();
                n.filter.retrigger();
            }
        } else {
            if n.amp > 0. {
                self.stolen.add(n.last);
            }
            if let Some(players) = &mut self.wave_players {
                players[i] = wave::Player::default();
            }
            if let Some(players) = &mut self.noise_players {
                players[i] = analog::Noises::new(i);
            }
            if let Some(players) = &mut self.fm_players {
                players[i] = fm::Player::default();
            }
            let pure = !self.mono && self.kind == 0 && self.cat == 0 && self.wave < 6;
            *n = Note {
                age,
                bank_phase: match (self.kind, self.cat) {
                    _ if pure => {
                        let mut start = analog::pure_phases(i, lane, self.unison);
                        if n.age > 0 {
                            let old = analog::pure_phases(i, n.lane, self.unison);
                            for j in [0, 2, 4, 6] {
                                start[j] = (n.bank_phase[j] + start[j] - old[j]).rem_euclid(1.);
                            }
                        }
                        // Pure Sine restarts its first two oscillators. The
                        // second pair (Unison 2/3) retains its phase offsets.
                        if self.wave == 0 {
                            start[0] = 0.;
                            start[2] = 0.;
                        }
                        start
                    }
                    (0, 5) => analog::start_phases(),
                    (0, 6) if self.wave >= 2 => {
                        // Fitted to the three isolated Super Table voices at C4.
                        // Their FIR takes an advanced phase, unlike the saw.
                        let mut p = SUPER_START;
                        p[4..12].copy_from_slice(&[
                            0.10341, 0.07378, 0.90551, 0.64526, 0.70457, 0.52498, 0.75879, 0.40980,
                        ]);
                        p
                    }
                    (0, 6) => SUPER_START,
                    _ => [0.; 16],
                },
                ..Note::default()
            }
        }
        n.key = k;
        n.lane = lane;
        if n.gain_remaining == 0. {
            n.lane_gain = n.lane_target();
        }
        n.vib_frames = 0;
        n.velocity = velocity::envelope(vel);
        n.ch = ch;
        // Preserve drive calibration at the Saw fixture's AMP VEL 1, MIDI 100.
        // Apply velocity between the filter and the output drive stage.
        n.amp = gain * (0.35 + 100. / 195.);
        n.output_gain = velocity::amp(self.amp_velocity, vel) / velocity::amp(1, 100);
        n.held = true;
        n.pedal = false;
    }
    pub fn render(
        &mut self,
        v: &ns4::SynthVoice,
        l: &mut [f32],
        r: &mut [f32],
        sr: f32,
        cc: [f32; 3],
        pitch: f32,
        modulation: &lfo::Block,
        vibrato: Option<&crate::vibrato::Block>,
    ) {
        let amp_adr = Adr::amp(
            raw(v.amp_env_attack),
            raw(v.amp_env_decay),
            raw(v.amp_env_release),
            sr,
        );
        let sweep = filter::Sweep::new(v, sr, cc);
        let osc_morph = morph(
            v.osc_env_amount_wheel,
            v.osc_env_amount_aftertouch,
            v.osc_env_amount_ctrl_pedal,
        );
        let depth = (signed(raw(v.osc_env_amount), 7) as f32 / 60.
            + osc_morph.iter().zip(cc).map(|(a, b)| a * b).sum::<f32>() * 2.)
            .clamp(-1., 1.);
        let pitch_env = v.osc_env_to_pitch_enabled;
        let hold_pitch = pitch_env && raw(v.osc_env_decay) == 127;
        let pitch_amount = osc_pitch_semitones(depth, 1.);
        let osc_adr = Adr::osc(
            raw(v.osc_env_attack),
            raw(v.osc_env_decay),
            raw(v.osc_env_release),
            sr,
        );
        // Phase modulation and gated waves can carry a large constant term.
        let dc_alpha = 1. - (-TAU * 12. / sr).exp();
        let shape_dc = if matches!((self.kind, self.cat, self.wave), (0, 4, 4) | (0, 2, 3..=5)) {
            shape::dc_rate(sr)
        } else {
            0.
        };
        let block_dc = matches!(self.kind, 1 | 2)
            || matches!(
                (self.kind, self.cat, self.wave),
                (0, 2, 2 | 6..=8) | (0, 7, 2)
            );
        let base_ctrl = modulated(
            unit(v.osc_ctrl),
            morph(
                v.osc_ctrl_wheel,
                v.osc_ctrl_aftertouch,
                v.osc_ctrl_ctrl_pedal,
            ),
            cc,
        );
        let lane_step = if self.mono {
            (1. - 0.998_f64.powf(CONTROL_HZ / sr as f64)) as f32
        } else {
            1.
        };
        self.stolen.mix(l, r, sr);
        let w = self.wave;
        let pure = !self.mono && self.kind == 0 && self.cat == 0 && w < 6;
        // Glide and pitch LFO are shared by every note in this layer.
        // Keep the multiplication order with per-note vibrato unchanged.
        let mut ratios = [1.; 512];
        let ratios = &mut ratios[..l.len()];
        for (ratio, &semitones) in ratios.iter_mut().zip(&modulation.pitch) {
            if semitones != 0. {
                *ratio = (semitones / 12.).exp2();
            }
        }
        for (slot, n) in self.notes.iter_mut().enumerate() {
            if n.amp <= 0. {
                continue;
            }
            let lane_target = n.lane_target();
            let mut sweep = sweep.map(|p| p.note(n.key, n.velocity));
            let velocity_scale = if v.osc_env_velocity_enabled {
                n.velocity
            } else {
                1.
            };
            let env_depth = depth * velocity_scale;
            let pitch_octaves = pitch_amount * velocity_scale / 12.;
            let detune = if pure {
                0.01 * analog::relative_cents(slot)
            } else {
                0.
            };
            let hz = 440. * 2f32.powf((n.key as f32 - 69. + pitch + detune) / 12.);
            let mut saw_steps = [0.; 16];
            let mut last_saw = (0., 0.);
            for i in 0..l.len() {
                let mut actual_hz = hz * vibrato.map_or(1., |b| b.ratio(i, &mut n.vib_frames));
                actual_hz *= ratios[i];
                let mut ctrl = (base_ctrl + modulation.ctrl[i]).clamp(0., 1.);
                // Keep time even at zero amount so a later morph cannot retrigger attack.
                {
                    let osc_level = n.osc.tick(&osc_adr, n.held || n.pedal);
                    if pitch_env && pitch_octaves != 0. {
                        // Hold anchors the END of the attack at the played pitch.
                        let level = if hold_pitch {
                            osc_level - 1.
                        } else {
                            osc_level
                        };
                        actual_hz *= (pitch_octaves * level).exp2();
                    } else if !pitch_env && env_depth != 0. {
                        ctrl = (ctrl + osc_modulation(env_depth, osc_level)).clamp(0., 1.);
                    }
                }
                let d = (actual_hz / sr).clamp(0.000001, 0.45);
                let x = n.phase;
                let mut stereo = None;
                let sample = match self.kind {
                    1 | 2 => {
                        let [mid, side] = self.fm.render(
                            &mut self.fm_players.as_mut().expect("FM voice bank")[slot],
                            &self.tuning,
                            actual_hz,
                            sr,
                            ctrl,
                        );
                        stereo = Some(side);
                        mid
                    }
                    3 => {
                        if let (Some(table), Some(players)) = (&self.table, &mut self.wave_players)
                        {
                            let [mid, side] =
                                players[slot].render(table, &self.tuning, actual_hz, sr);
                            let (mid, side) = (mid * 1.056, side * 1.056);
                            stereo = Some(side);
                            mid
                        } else {
                            let partial = 2. + (w % 7) as f32;
                            (TAU * x).sin() * 0.6
                                + 0.26 * (TAU * x * partial).sin()
                                + 0.14 * (TAU * x * (partial + 1.) + ctrl * 3.).sin()
                        }
                    }
                    _ => match self.cat {
                        4 => {
                            // Shape and Super never share a note. Reuse the phase bank,
                            // starting all Shape voices together at phase zero.
                            let mut voices = [0.; 4];
                            for (j, ratio) in self.tuning.ratios().iter().enumerate() {
                                let hz = actual_hz * 1.000527 * ratio;
                                let phase = &mut n.bank_phase[j];
                                voices[j] = shape::sample(
                                    w,
                                    (*phase + hz / 86804.6875).fract(),
                                    hz / sr.min(wave::SY),
                                    ctrl,
                                );
                                *phase = (*phase + (hz / sr).min(0.49)).fract();
                            }
                            let [mid, side] = self.tuning.mix(voices);
                            stereo = Some(0.344 * side);
                            0.344 * mid
                        }
                        6 if w == 0 => {
                            // d is strictly positive. Refresh on the first
                            // frame and every change in pitch or detune.
                            if last_saw != (d, ctrl) {
                                saw_steps = super_steps(d, ctrl);
                                last_saw = (d, ctrl);
                            }
                            let (mid, side) =
                                super_saw(&mut n.bank_phase, &saw_steps, &self.super_pan);
                            stereo = Some(side);
                            mid
                        }
                        6 => {
                            let [mid, side] = if w == 1 {
                                let clock = (sr / wave::SY).max(1.);
                                let fade = shape::edge_fade(actual_hz / sr.min(wave::SY));
                                super_bank(
                                    &mut n.bank_phase,
                                    &self.super_pan,
                                    d,
                                    ctrl,
                                    true,
                                    |p, step| shape::square(p, step * clock) * fade,
                                )
                            } else if let (Some(table), Some(players)) =
                                (&self.table, &mut self.wave_players)
                            {
                                players[slot].render_super(table, actual_hz, sr, |read, dt| {
                                    super_bank(
                                        &mut n.bank_phase,
                                        &self.super_pan,
                                        dt,
                                        ctrl,
                                        false,
                                        |p, _| read(p),
                                    )
                                })
                            } else {
                                super_bank(
                                    &mut n.bank_phase,
                                    &self.super_pan,
                                    d,
                                    ctrl,
                                    false,
                                    |p, step| super_fallback(w, p, step),
                                )
                            };
                            stereo = Some(side);
                            mid
                        }
                        _ => {
                            let [mid, side] = analog::render(
                                self.cat,
                                w,
                                self.unison,
                                &mut n.bank_phase,
                                self.noise_players.as_mut().map(|bank| &mut bank[slot]),
                                &self.tuning,
                                actual_hz,
                                sr,
                                ctrl,
                            );
                            if pure && self.unison != 0 && n.lane != 0 {
                                // Hard panning uses equal weights on all unison
                                // oscillators, before the per-note filter.
                                mid * 1.0823922
                            } else {
                                stereo = Some(side);
                                mid
                            }
                        }
                    },
                };
                n.phase = advance(x + d);
                let env = n.env.tick(&amp_adr, n.held || n.pedal);
                if n.env.finished() {
                    n.amp = 0.;
                    break;
                }
                let [gain, velocity_gain] = n.gains();
                let lanes = n.lanes(lane_target, lane_step);
                n.gain_remaining = (n.gain_remaining - 1. / (sr * 0.002)).max(0.);
                let amp = gain * 0.18;
                // A resonating ladder can keep ringing with no input. Gate
                // the output of the poles, then apply the drive curve.
                let output_gain = velocity_gain * env;
                let side = stereo.unwrap_or(0.);
                let mut frame = [sample + side, sample - side];
                if shape_dc > 0. {
                    for (sample, dc) in frame.iter_mut().zip(&mut n.dc) {
                        *sample -= *dc;
                        *dc += shape_dc * *sample;
                    }
                } else if block_dc {
                    for (sample, dc) in frame.iter_mut().zip(&mut n.dc) {
                        *dc += dc_alpha * (*sample - *dc);
                        *sample -= *dc;
                    }
                }
                frame[0] *= amp;
                frame[1] *= amp;
                if let Some(params) = &mut sweep {
                    n.filter.process(
                        params,
                        n.held || n.pedal,
                        modulation.cutoff[i],
                        output_gain,
                        &mut frame,
                    );
                } else {
                    frame[0] *= output_gain;
                    frame[1] *= output_gain;
                }
                frame[0] *= lanes[0];
                frame[1] *= lanes[1];
                n.last = frame;
                l[i] += frame[0];
                r[i] += frame[1];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn poly_releases_precede_held_notes_and_feed_the_original_fade() {
        let mut layers = [Some(synth(2, 0)), Some(synth(2, 0)), Some(synth(2, 0))];
        for i in 0..CHANNELS {
            poly_lane(&mut layers, i % 3, 30 + i as u8, 100, 0, 1., 0);
            let n = &layers[i % 3].as_ref().unwrap().notes[i];
            assert_eq!((n.key, n.age), (30 + i as u8, (i + 1) as u64));
        }
        let first = layers[0].as_mut().unwrap();
        first.pedal(true);
        first.notes[6].last = [0.15, -0.25];
        poly_lane(&mut layers, 0, 36, 0, 0, 0., 0);
        assert!(layers[0].as_ref().unwrap().notes[6].pedal);
        poly_lane(&mut layers, 1, 88, 95, 1, 1., 0);
        let first = layers[0].as_ref().unwrap();
        assert_eq!(first.notes[6].age, 0);
        assert_eq!(first.stolen.value, [0.15, -0.25]);
        assert_eq!(layers[1].as_ref().unwrap().notes[6].key, 88);
        poly_lane(&mut layers, 2, 98, 95, 1, 1., 0);
        assert_eq!(layers[2].as_ref().unwrap().notes[0].key, 98);
        assert_eq!(layers[0].as_ref().unwrap().notes[0].age, 0);
        assert_eq!(
            layers
                .iter()
                .flatten()
                .flat_map(|s| s.notes.iter())
                .filter(|n| n.amp > 0.)
                .count(),
            CHANNELS
        );
    }

    #[test]
    fn pickup_advances_idle_channels_without_triggering_or_stealing_voices() {
        let mut mono = synth(2, 0);
        mono.mono = true;
        let mut layers = [Some(synth(2, 0)), None, Some(mono)];
        reserve_idle(&mut layers, 1);
        reserve_idle(&mut layers, 2);
        assert_eq!(channel(&layers), (0, None, 1));
        layers[1] = Some(synth(2, 0));
        poly_lane(&mut layers, 0, 40, 100, 0, 1., 1);
        reserve_idle(&mut layers, 1);
        let n = &layers[1].as_ref().unwrap().notes[1];
        assert_eq!((n.age, n.amp, n.held, n.pedal), (2, 0., false, false));
        assert_eq!(n.bank_phase, analog::pure_phases(1, 0, 0));
        assert_eq!(channel(&layers), (2, None, 3));
        for i in 2..CHANNELS {
            poly_lane(&mut layers, i % 2, 40 + i as u8, 100, 0, 1., 0);
        }
        assert_eq!(channel(&layers), (1, Some(1), 49));
        poly_lane(&mut layers, 1, 41, 100, 0, 1., 2);
        let n = &layers[1].as_ref().unwrap().notes[1];
        assert!((n.bank_phase[0] - 0.243385).abs() < 1e-6);
        for release in [None, Some(true), Some(false)] {
            if let Some(pedal) = release {
                layers[0].as_mut().unwrap().pedal(pedal);
                poly_lane(&mut layers, 0, 40, 0, 0, 0., 0);
            }
            let before = channel(&layers);
            reserve_idle(&mut layers, 1);
            assert_eq!(channel(&layers), before);
            let first = layers[0].as_ref().unwrap();
            assert!(first.notes[0].amp > 0.);
            assert_eq!(first.notes[0].held, release.is_none());
            assert_eq!(first.notes[0].pedal, release == Some(true));
            assert_eq!(first.stolen.value, [0., 0.]);
        }
        layers[0].as_mut().unwrap().notes[0].amp = 0.;
        reserve_idle(&mut layers, 1);
        assert_eq!(channel(&layers), (0, Some(0), 51));
    }
    fn synth(wave: u64, unison: u64) -> Osc {
        use drawbar_format::bits::Packed;
        let mut v = ns4::SynthVoice::try_from([0u8; 44]).unwrap();
        let mut a = ns4::SynthPerformance::try_from([0u8; 47]).unwrap();
        v.analog_wave_partial_knob_3 = Packed::from_bits(wave).unwrap();
        a.unison_level = Packed::from_bits(unison).unwrap();
        Osc::new(&v, &a, false)
    }

    #[test]
    fn poly_keeps_channel_order_through_edits_and_skips_mono() {
        let mut primary = synth(2, 0);
        primary.note(60, 100, 0, 1.);
        primary.notes[0].amp = 0.;
        primary.notes[0].held = false;
        let mut edit = synth(2, 0);
        edit.inherit(&mut primary);
        let mut mono = synth(2, 0);
        mono.mono = true;
        mono.note(24, 91, 0, 1.);
        let mut layers = [Some(edit), Some(mono), Some(synth(2, 0))];
        poly_lane(&mut layers, 0, 62, 100, 0, 1., 2);
        let n = &layers[0].as_ref().unwrap().notes[1];
        assert_eq!((n.age, n.key), (2, 62));
        assert!((n.bank_phase[0] - 0.243385).abs() < 1e-6);
        poly_lane(&mut layers, 2, 64, 100, 0, 1., 1);
        assert_eq!(layers[2].as_ref().unwrap().notes[2].age, 3);
        layers[0].as_mut().unwrap().reset();
        poly_lane(&mut layers, 2, 65, 100, 0, 1., 1);
        assert_eq!(layers[2].as_ref().unwrap().notes[0].age, 4);
        assert_eq!(layers[1].as_ref().unwrap().notes[0].key, 24);
    }

    #[test]
    fn pure_phases_follow_voice_pan_and_sine_restart() {
        for k in 0..16 {
            let a = analog::pure_phases(k, 1, 0);
            let b = analog::pure_phases(k + 16, 2, 0);
            let u = analog::pure_phases(k + 32, 2, 3);
            assert_eq!(a[0], u[0]);
            assert_eq!(b[0], u[2]);
            for j in [0, 2] {
                assert!(((u[j] + u[j + 4]) % 1.).abs() < 1e-6);
            }
        }
        assert_eq!(analog::relative_cents(0), 0.);
        assert!((analog::relative_cents(1) + 1.443).abs() < 1e-6);
        let mut sine = synth(0, 3);
        sine.note(60, 100, 0, 1.);
        sine.note(61, 100, 0, 1.);
        let phases = sine.notes[1].bank_phase;
        assert_eq!((phases[0], phases[2]), (0., 0.));
        assert!((phases[4] - 0.904225).abs() < 1e-6);
        assert!((phases[6] - 0.756615).abs() < 1e-6);
    }

    #[test]
    fn distinct_shape_sines_and_super_banks() {
        let mut waves = Vec::new();
        for mode in 0..7 {
            let cycle: Vec<_> = (0..1024)
                .map(|i| shape::sample(mode, i as f32 / 1024., 0.006, 0.63))
                .collect();
            assert!(cycle.iter().all(|v| v.is_finite()));
            if mode != 4 {
                assert!(
                    cycle.iter().sum::<f32>().abs() / 1024. < 0.001,
                    "mode {mode}"
                );
            }
            assert!(!waves.contains(&cycle));
            waves.push(cycle);
        }
        for level in 0..=3 {
            for w in 1..=4 {
                let mut phases = SUPER_START;
                let pan = super_pan(level);
                let mut peak = [0f32; 2];
                for _ in 0..512 {
                    let y = super_bank(&mut phases, &pan, 0.006, 0.75, w == 1, |p, d| {
                        if w == 1 {
                            shape::square(p, d)
                        } else {
                            super_fallback(w, p, d)
                        }
                    });
                    for i in 0..2 {
                        assert!(y[i].is_finite());
                        peak[i] = peak[i].max(y[i].abs());
                    }
                }
                assert!(peak[0] > 0.01);
                assert_eq!(peak[1] == 0., level == 0);
                assert_eq!(phases[0], SUPER_START[0]);
                assert_ne!(phases[1] == SUPER_START[1], w == 1);
            }
        }
    }
    #[test]
    fn adr_timing() {
        for k in 1..=127 {
            for attack in [true, false] {
                assert!(adr_seconds(k, attack) > adr_seconds(k - 1, attack));
            }
        }
        assert!((adr_seconds(57, true) - 0.58635).abs() < 0.001);
        assert!((adr_seconds(59, false) - 0.22898).abs() < 0.001);
        assert_eq!(adr_multiplier(127, 48000., true), 1.);
        assert!(adr_multiplier(127, 48000., false) < 1.);
    }
    #[test]
    fn legacy_noise_and_bell() {
        assert_eq!(legacy_analog(6, 0), (7, 2));
        assert_eq!(legacy_analog(7, 0), (0, 6));
        assert_eq!(legacy_analog(7, 1), (7, 0));
        assert_eq!(legacy_analog(7, 2), (7, 1));
    }
    #[test]
    fn envelope_polarity() {
        for level in [0., 0.125, 0.75, 1.] {
            assert_eq!(
                osc_modulation(0.5, level) + osc_modulation(-0.5, level),
                0.5
            );
        }
        assert_eq!(osc_modulation(-0.5, 1.), 0.);
        assert_eq!(osc_modulation(-0.5, 0.), 0.5);
        assert!((osc_pitch_semitones(1., 1.) - 48.).abs() < 1e-5);
        assert!((osc_pitch_semitones(-1., 0.5) + 24.).abs() < 1e-5);
        assert!(osc_pitch_semitones(33. / 60., 1.) > 10.);
        assert!(osc_pitch_semitones(33. / 60., 1.) < 11.);
    }

    #[test]
    fn super_saw_detune_curve() {
        for (dial, spacing) in [
            (0, 0.1217),
            (48, 1.0352),
            (76, 2.0926),
            (108, 4.6211),
            (127, 7.2525),
        ] {
            assert!((super_spacing(dial as f32 / 127.) - spacing).abs() < 0.001);
        }
    }

    #[test]
    fn super_saw_panning() {
        for level in 0..=3 {
            let pan = super_pan(level);
            for (i, &(mid, side)) in pan.iter().enumerate() {
                assert!((mid * mid + side * side - 1.).abs() < 1e-6);
                assert_eq!(pan[15 - i], (mid, -side));
            }
            let (m, s) = pan[0];
            let ratio = [0., -0.171573, -0.381966, -1.][level as usize];
            assert!((s / m - ratio).abs() < 1e-5);
        }
    }

    #[test]
    fn saw_bank() {
        let mut phases = SUPER_START;
        for knob in 0..=127 {
            let ctrl = knob as f32 / 127.;
            for step in [0.0002, 0.005, 0.1, 0.45] {
                let (mid, side) = super_saw(&mut phases, &super_steps(step, ctrl), &super_pan(0));
                assert!(mid.is_finite() && side == 0.);
                assert!(phases.iter().all(|p| (0.0..1.).contains(p)));
            }
        }
        assert!(phases.windows(2).all(|p| p[0] != p[1]));
    }
}

#[cfg(test)]
#[path = "artist_osc_probe.rs"]
mod osc_probe;
