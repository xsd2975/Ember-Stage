//! Native-clock sympathetic strings. Tests compare the ARM's actual sample
//! starts and gain ramps, separately from the recorded pedal-down companion.
use super::{level, select, Damping, Piano, FS, Q};
use crate::{npno, piano_clock::Kernels, Engine, Voice};

#[cfg(test)]
#[path = "../piano_resonance_probe.rs"]
mod probe;

const PARTIALS: usize = 11;
const ONE: i64 = 1 << 23;

#[derive(Clone, Copy, Default)]
struct Interval {
    partial: usize,
    weight: i32,
}
#[derive(Clone, Copy, Default)]
struct Partial {
    semitones: u8,
    cents: i32,
    rise: u16,
}

pub(crate) struct Tables {
    interval: [Interval; 255],
    partial: [Partial; PARTIALS],
    pitch_weight: [f64; 128],
    normalizer: [i64; 32],
}

impl Tables {
    /// Read only the user's Stage 4 v1.68 CODE image. Reject an unknown
    /// layout here without disabling the other piano playback tables.
    pub(super) fn read(code: &[u8]) -> Option<Self> {
        const START: usize = 0x2a77a0;
        let words = code.get(START..START + (31 * 3 + PARTIALS * 4) * 4)?;
        let mut words = words
            .chunks_exact(4)
            .map(|s| i32::from_le_bytes(s.try_into().unwrap()));
        let mut interval = [Interval::default(); 255];
        let mut last = -128;
        for _ in 0..31 {
            let (delta, index, weight) = (words.next()?, words.next()?, words.next()?);
            if delta <= last
                || !(-48..=28).contains(&delta)
                || delta == 0
                || !(0..PARTIALS as i32).contains(&index)
                || !(1..=1 << 23).contains(&weight)
            {
                return None;
            }
            interval[(127 + delta) as usize] = Interval {
                partial: index as usize,
                weight,
            };
            last = delta;
        }
        let mut partial = [Partial::default(); PARTIALS];
        last = -1;
        for item in &mut partial {
            let (shift, cents, rise, tail) =
                (words.next()?, words.next()?, words.next()?, words.next()?);
            if shift <= last
                || shift > 48
                || !(-20..=20).contains(&cents)
                || !(1..=600).contains(&rise)
                || !(1..=1000).contains(&tail)
            {
                return None;
            }
            *item = Partial {
                semitones: shift as u8,
                cents,
                rise: rise as u16,
            };
            last = shift;
        }
        Some(Self {
            interval,
            partial,
            pitch_weight: std::array::from_fn(|k| 10f64.powf((k as f64 - 60.) / 80.)),
            normalizer: std::array::from_fn(|n| (Q / (n.max(1) as f64).sqrt()) as i64),
        })
    }

    fn term(&self, strike: u8, held: usize) -> Interval {
        self.interval[127 + held - strike as usize]
    }

    fn amount(&self, strike: u8, mut mask: u128, gain: i64) -> i64 {
        // The ARM normalizes the *sum* of contributions by sqrt(N).
        // Integer truncations matter when a chord loses a contributor.
        let scale = self.normalizer[mask.count_ones().min(31) as usize];
        let mut sum = 0;
        while mask != 0 {
            let k = mask.trailing_zeros() as usize;
            mask &= mask - 1;
            sum += (f64::from(self.term(strike, k).weight) * self.pitch_weight[k]) as i64;
        }
        let power = (sum * scale) >> 23;
        ((((power * 3) >> 4) * gain) >> 23).min(ONE - 1)
    }
}

#[derive(Clone, Copy, Default)]
struct StringVoice {
    playback: Voice,
    contributors: u128,
    strike: u8,
    partial_gain: Option<i64>,
    timbre: i64,
    target: i32,
    increment: f32,
    // The two main stereo voices can reclaim an earlier sympathetic
    // recording. Taper its last samples instead of truncating an open wave.
    retire: u16,
    #[cfg(test)]
    request: (u8, i32, u16, u16),
}

impl StringVoice {
    fn reusable(&self) -> bool {
        self.retire == 0
            && self.contributors != 0
            && self.playback.level > 0.
            && self.playback.wait == 0
            && self.playback.ramp > 0.
    }

    fn retarget(&mut self, amount: i64, rise: u16) {
        self.target = (((amount * self.timbre) >> 23) & !3) as i32;
        let ticks = i32::from(rise) * 2205 / 100;
        self.increment = (self.target / ticks) as f32 * 0.5;
        if self.playback.ramp > self.target as f32 {
            self.increment = (self.target as f32 - self.playback.ramp) / (2 * ticks) as f32;
        }
    }

    fn render(
        &mut self,
        e: &[crate::Sample],
        channels: usize,
        pitch: f64,
        kernel: &Kernels,
        l: &mut [f32],
        r: &mut [f32],
    ) {
        let v = &mut self.playback;
        let skip = usize::from(v.wait).min(l.len());
        v.wait -= skip as u16;
        let step = v.step * pitch;
        let pressure = if self.contributors == 0 { 1. } else { 0. };
        // The main piano path already includes the 1/4 SMP voice gain.
        let scale = v.gain * 4. / (8192. * Q as f32);
        let end = self.target as f32;
        for i in skip..l.len() {
            if v.level < 0.00001 {
                v.level = 0.;
                break;
            }
            let pair = v.piano_frame(e, channels, kernel, step, 1., pressure);
            let mut gain = v.ramp * scale;
            if self.retire != 0 {
                gain *= (f32::from(self.retire) / 20.).min(1.);
                self.retire -= 1;
                if self.retire == 0 {
                    v.level = 0.;
                }
            }
            l[i] += pair[0] * gain;
            r[i] += pair[1] * gain;
            if self.increment < 0. {
                v.ramp = (v.ramp + self.increment).max(end);
            } else {
                v.ramp = (v.ramp + self.increment).min(end);
            }
        }
    }
}

struct Strike {
    key: u8,
    vel: u8,
    gain: f32,
    held: u128,
}

#[derive(Clone, Default)]
pub(crate) struct Bank {
    slots: [StringVoice; 32],
    // Keys that contributed to the most recent directly struck partials.
    // Retain the mask after damping, when the next release can reuse a slot.
    last: Option<(u8, u128)>,
}

impl Bank {
    fn reusable(&self) -> u16 {
        self.slots.iter().filter(|s| s.reusable()).take(2).count() as u16
    }
}

impl Engine {
    /// Offset from a single isolated key, before allocating this strike.
    /// On the stereo SMP bus a further live key costs six frames, while
    /// reusing each prior string slot saves five, up to the two main slots.
    pub(crate) fn string_dispatch(&self) -> i16 {
        if self.ch != 2
            || !matches!(self.piano.class, 5 | 6)
            || self.piano.unison != 0
            || !self
                .voices
                .iter()
                .any(|v| !v.up && v.held && v.wait == 0 && v.strength() > 0.)
        {
            return 0;
        }
        let reused = self
            .mechanics
            .as_ref()
            .filter(|_| self.sympathetic)
            .map_or(0, |m| m.strings.reusable());
        6 - 5 * reused as i16
    }

    /// Measured relative to an isolated stereo key-up. Only apply the
    /// two/three-key cases with consecutive releases of distinct notes.
    pub(crate) fn string_release_dispatch(&self, key: u8) -> i16 {
        if self.ch != 2 || !matches!(self.piano.class, 5 | 6) || self.piano.unison != 0 {
            return 0;
        }
        let mut prior = 0u128;
        let mut sounding = 0u128;
        for v in self
            .voices
            .iter()
            .filter(|v| v.wait == 0 && v.strength() > 0.)
        {
            let mask = if v.up { &mut prior } else { &mut sounding };
            let bit = 1u128 << v.key;
            if *mask & bit != 0 {
                return 0;
            }
            *mask |= bit;
        }
        let bit = 1u128 << key;
        if prior & bit != 0 || !(2..=3).contains(&(sounding | prior).count_ones()) {
            return 0;
        }
        if let Some(strings) = self
            .mechanics
            .as_ref()
            .filter(|_| self.sympathetic)
            .map(|m| &m.strings)
        {
            if let Some((strike, held)) = strings.last {
                if prior == 0
                    && strike == key
                    && strings
                        .slots
                        .iter()
                        .any(|s| s.strike == key && s.partial_gain.is_some() && s.reusable())
                {
                    return 1;
                }
                if prior & (1u128 << strike) != 0 && held & bit != 0 {
                    // A quiet strike on this key still occupies a recording.
                    // Otherwise the damped partial's slot can be reused.
                    return if strings
                        .slots
                        .iter()
                        .any(|s| s.playback.key == key && s.partial_gain.is_none() && s.reusable())
                    {
                        0
                    } else {
                        -4
                    };
                }
            }
        }
        // No partial. The first key-up uses a fresh slot. The second
        // does too, while the third reuses an earlier one.
        match prior.count_ones() {
            1 => 2,
            2 => -4,
            _ => 0,
        }
    }

    pub(crate) fn strike_strings(&mut self, key: u8, vel: u8, gain: f32) -> bool {
        if !matches!(self.piano.class, 5 | 6)
            || self
                .piano
                .tables
                .as_ref()
                .and_then(|t| t.resonance.as_ref())
                .is_none()
            || !self.piano.sound.as_ref().is_some_and(|s| s.strings)
        {
            return false;
        }
        let Some(m) = self.mechanics.as_mut() else {
            return false;
        };
        m.strings.last = None;
        // At full depth, each main voice already has a pedal recording.
        // With live SMP feedback, lifting under two held keys crossfades
        // those recordings without starting any extra partial. Depth 126
        // still triggers the usual resonance job at key-down.
        if m.depth == 127 {
            return true;
        }
        let mut held = 0u128;
        for v in &self.voices {
            if v.key != key && !v.up && (v.held || v.captured) && v.strength() > 0. {
                held |= 1u128 << v.key;
            }
        }
        if held == 0 {
            return true;
        }
        self.start_strings(Strike {
            key,
            vel,
            gain,
            held,
        });
        true
    }

    fn start_strings(&mut self, strike: Strike) {
        let (Some(file), Some(tables), Some(m)) =
            (&self.piano.sound, &self.piano.tables, &mut self.mechanics)
        else {
            return;
        };
        let Some(t) = &tables.resonance else { return };
        // A busy ARM meter suppressed new strings. Keep the primary voice
        // allocator isolated and approximate that gate by the live SMP count.
        let primary = self
            .voices
            .iter()
            .filter(|v| v.strength() > 0.)
            .map(|v| 1 + usize::from(v.companion.is_some()))
            .sum::<usize>();
        let active = m
            .strings
            .slots
            .iter()
            .filter(|s| s.playback.level > 0.)
            .count();
        let mut capacity = 114usize.saturating_sub(primary + active);
        if capacity == 0 {
            return;
        }
        let reused = if self.ch == 2 && self.piano.unison == 0 {
            // Third strokes over one and two active strings respectively
            // displaced the old SMP taps around frames 47 and 43/67.
            let count = m.strings.reusable();
            for (i, s) in m
                .strings
                .slots
                .iter_mut()
                .filter(|s| s.reusable())
                .take(2)
                .enumerate()
            {
                let end = if count == 1 { 47 } else { 43 + 24 * i as u16 };
                s.retire = self.piano.clock.wait(end).max(1);
            }
            count
        } else {
            0
        };
        let mut free = m
            .strings
            .slots
            .iter_mut()
            .filter(|s| s.playback.level <= 0.);
        let velocity = Piano::velocity(strike.vel, self.p[1]);
        let soft = self.piano.mode == 25;
        let mut touch = self.piano.position(velocity);
        if soft {
            touch += 40u16.saturating_sub(touch >> 1);
        }
        if m.soft {
            touch += 20;
        }
        let position = touch - touch / 3 + 75;
        let trim = f64::from(file.resonance_db) - if soft { 3. } else { 0. };
        let menu = (Q * f64::from(self.acoustic_levels[0]) * 10f64.powf(trim / 20.))
            .clamp(0., (1u32 << 31) as f64) as i64;
        let mut masks = [0u128; PARTIALS];
        let mut held = strike.held;
        while held != 0 {
            let k = held.trailing_zeros() as usize;
            held &= held - 1;
            let term = t.term(strike.key, k);
            if term.weight != 0 && k < file.undamped as usize {
                masks[term.partial] |= 1u128 << k;
            }
        }
        // On the native stereo bus the first sympathetic voice follows
        // the main one by 53 frames. Further requests arrive 41 frames
        // apart. Mono retains the initial six-frame dispatch difference.
        let mut dispatch = if self.ch == 2 { 158 - 5 * reused } else { 152 };
        let mut partial_keys = 0;
        let mut start = |key: u8,
                         cents: i32,
                         pos: u16,
                         gain: f32,
                         amount: i64,
                         rise: u16,
                         contributors: u128,
                         partial_gain: Option<i64>| {
            if capacity == 0 || key >= 128 {
                return;
            }
            let (root, _) = self.keys[key as usize];
            if root >= 128 {
                return;
            }
            let Some(id) = select(&self.samples, &self.map[3 * root], pos) else {
                return;
            };
            let Some(slot) = free.next() else { return };
            capacity -= 1;
            let s = &self.samples[id];
            let index = (1 + root as i32 - key as i32).clamp(0, npno::DECAYS as i32 - 1) as usize;
            let multiplier = |db: f32| {
                let loss = (db as f64 / npno::DECAY_PER_UNIT).round();
                (1. - loss / Q).max(0.).sqrt() as f32
            };
            let loss = 60 + i32::from(file.records[id].trim) + 2 * i32::from(pos)
                - file.keys[key as usize].trim;
            let requested_key = if partial_gain.is_some() {
                partial_keys |= contributors;
                strike.key
            } else {
                key
            };
            *slot = StringVoice {
                playback: Voice {
                    key,
                    id,
                    gain,
                    pos: -4.,
                    wait: self.piano.clock.wait(dispatch),
                    step: file.detuned(key as usize, root, key as usize, cents) / FS,
                    level: level(loss),
                    decay: multiplier(s.decay),
                    intro_decay: multiplier(s.ladder[index]),
                    ..Default::default()
                },
                contributors,
                strike: strike.key,
                partial_gain,
                timbre: (tables.timbre(self.piano.mode, requested_key, Some(velocity)) * Q as f32)
                    as i64,
                #[cfg(test)]
                request: (requested_key, cents, pos, rise),
                ..Default::default()
            };
            slot.retarget(amount, rise);
            dispatch += 41;
        };
        for (p, mask) in t.partial.iter().zip(masks) {
            let key = strike.key.saturating_add(p.semitones);
            if mask != 0 && key < file.undamped {
                let amount = t.amount(strike.key, mask, menu);
                start(
                    key,
                    p.cents,
                    position,
                    strike.gain,
                    amount,
                    p.rise,
                    mask,
                    Some(menu),
                );
            }
        }
        // Separate quiet strikes on the held strings have a velocity-squared
        // envelope. The menu dB and Dyn Comp do not scale this branch.
        let v = i64::from(tables.velocity[velocity.round() as usize]);
        let amount = v * v * 8192 / (127 * 127) * 256;
        let mut held = strike.held;
        while held != 0 {
            let k = held.trailing_zeros() as u8;
            held &= held - 1;
            if k < file.undamped.saturating_sub(1).min(strike.key.max(64)) {
                let gain = self
                    .voices
                    .iter()
                    .find(|v| v.key == k && !v.up && (v.held || v.captured) && v.strength() > 0.)
                    .map_or(strike.gain, |v| v.gain);
                start(k, 0, 210, gain, amount, 100, 1u128 << k, None);
            }
        }
        if partial_keys != 0 {
            m.strings.last = Some((strike.key, partial_keys));
        }
    }

    pub(crate) fn mix_strings(
        &mut self,
        l: &mut [f32],
        r: &mut [f32],
        kernel: &Kernels,
        open: u128,
    ) {
        let (Some(m), Some(tables)) = (&mut self.mechanics, &self.piano.tables) else {
            return;
        };
        let Some(t) = &tables.resonance else { return };
        for s in &mut m.strings.slots {
            if s.playback.level <= 0. {
                continue;
            }
            // The resonant partial has two independent ways to stop. A
            // released strike drops fast (about 2.2 ms), but removing just
            // one contributor can leave a quieter partial behind. A quiet
            // held-string recording follows only its own key.
            let strike_off = s.partial_gain.is_some() && open & (1u128 << s.strike) == 0;
            if s.contributors != 0 && (strike_off || s.contributors & !open != 0) {
                s.contributors &= if strike_off { 0 } else { open };
                if s.contributors == 0 {
                    let v = &mut s.playback;
                    if v.wait != 0 || v.ramp <= 0. {
                        v.level = 0.;
                        continue;
                    }
                    s.increment = 0.;
                    v.damper = if s.partial_gain.is_some() {
                        let code = if strike_off { 20 } else { 40 };
                        Damping::Exponential(tables.release[code].sqrt() as f32)
                    } else {
                        self.piano.release(v.key, v.id, FS, self.p[2], false, false)
                    };
                } else if let Some(gain) = s.partial_gain {
                    s.retarget(t.amount(s.strike, s.contributors, gain), 100);
                }
            }
            s.render(&self.samples, self.ch, self.pitch_ratio, kernel, l, r);
        }
    }
}
