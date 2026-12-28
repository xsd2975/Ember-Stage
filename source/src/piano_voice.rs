//! The V6 path keeps the recording's level relative to the other strikes.
//! Input trim and note-off noise come from the sound and its keys.
use super::*;

#[derive(Clone, Copy, Default, PartialEq)]
pub(super) enum Part {
    #[default]
    Solo,
    UnisonMain,
    UnisonPartner(usize),
    KeyUp,
}

// Sample-DSP stop commands act on pairs of frames. During an EQ
// crossfade, or when the held samples are themselves crossfading, ease
// the small pending gain correction in over eight native frames.
#[derive(Clone, Copy, Default)]
pub(super) struct Lead {
    remaining: u8,
    factor: f32,
    paired: bool,
    skip: bool,
    switch: u8,
    stop: f32,
}

impl Lead {
    fn new(
        damper: &mut piano::Damping,
        start: u16,
        ahead: u16,
        second: bool,
    ) -> (Self, [f32; piano_clock::RECENT], f32) {
        let mut gain = 1.;
        let mut delta = [0.; piano_clock::RECENT];
        let mut lead = Self {
            paired: true,
            ..Self::default()
        };
        let first = ahead - piano_clock::RECENT as u16;
        for n in start..=ahead {
            if n == start {
                // F16 on the first tick is a, then a+b, a*(a+b)+b ...
                // The single-bank Unison partner receives a+b immediately.
                gain = if let piano::Damping::Shape { a, b, .. } = damper {
                    if second {
                        (*a + *b) as f32
                    } else {
                        *a as f32
                    }
                } else {
                    damper.advance(1.) * damper.advance(1.)
                };
                lead.skip = true;
            } else {
                gain *= lead.tick(damper, 1.);
            }
            if (first..ahead).contains(&n) {
                delta[(n - first) as usize] = gain - 1.;
            }
        }
        (lead, delta, gain)
    }

    fn ease(&mut self, gain: f32) {
        self.remaining = 8;
        self.factor = gain.sqrt().sqrt().sqrt();
    }

    #[inline]
    fn tick(&mut self, damper: &mut piano::Damping, pressure: f32) -> f32 {
        if self.switch > 0 {
            self.switch -= 1;
            if self.switch == 0 {
                *damper = piano::Damping::Exponential(self.stop);
                self.skip = false;
            }
        }
        let g = if !self.paired {
            damper.advance(pressure)
        } else if self.skip {
            self.skip = false;
            1.
        } else {
            self.skip = true;
            damper.advance(pressure) * damper.advance(pressure)
        };
        if self.remaining == 0 {
            return g;
        }
        self.remaining -= 1;
        g * self.factor
    }
}

#[derive(Clone, Copy)]
pub(super) struct Companion {
    id: usize,
    pos: f64,
    wrapped: bool,
    level: f32,
    decay: f32,
    intro_decay: f32,
    pub(super) damper: piano::Damping,
    lead: Lead,
    pub(super) release: Option<piano::Release>,
    bank: bool,
    weights: [f32; 2],
    target: [f32; 2],
    step: [f32; 2],
}

impl Companion {
    pub(super) fn dry(&self) -> bool {
        self.weights == [1., 0.] && self.target == self.weights
    }

    #[cfg(test)]
    pub(super) fn probe(self) -> (usize, f32, f32) {
        (self.id, self.level, self.intro_decay)
    }

    pub(super) fn change(&mut self, piano: &piano::Piano, key: u8, before: u8, after: u8) {
        let weights = piano.pedal_weights(key, self.bank, before, after);
        for (i, [limit, rise]) in weights.into_iter().enumerate() {
            self.target[i] = limit;
            // The falling ramp uses the current live weight and a longer
            // interval than the ramp up. Both are whole Q21 units per
            // pair of frames. Halving the step interpolates at audio rate.
            self.step[i] = if self.weights[i] > limit {
                let ticks = if after > before { 25725. } else { 18375. };
                -(((self.weights[i] - limit) * 2097152. / ticks)
                    .floor()
                    .max(1.))
                    / 4194304.
            } else {
                rise
            };
            // Rise starts 7–8 frames after the pedal event, fall at 4.
            let frames = if self.step[i] < 0. { 20. } else { 16. };
            let w = self.weights[i] + self.step[i] * frames;
            self.weights[i] = if self.step[i] < 0. {
                w.max(limit)
            } else {
                w.min(limit)
            };
        }
    }

    #[inline]
    fn tick(&mut self) -> [f32; 2] {
        let weights = self.weights;
        if weights != self.target {
            for (i, start) in weights.into_iter().enumerate() {
                let stop = self.target[i];
                self.weights[i] = if self.step[i] < 0. {
                    (start + self.step[i]).max(stop)
                } else {
                    (start + self.step[i]).min(stop)
                };
            }
        }
        weights
    }
}

impl Voice {
    pub(super) fn piano_damp(
        &mut self,
        piano: &piano::Piano,
        time: f32,
        half: bool,
        deferred: bool,
        stereo: bool,
        reuse: bool,
    ) -> ([f32; piano_clock::RECENT], f32) {
        // The second sample keeps its own natural decay but closes using
        // the original strike's damper, even if the next root differs.
        let (id, partner) = match self.part {
            Part::UnisonPartner(id) => (id, true),
            _ => (self.id, false),
        };
        self.damper = piano.release(self.key, id, piano::FS, time, half, false);
        let primary = self.part == Part::UnisonMain && !half && !deferred;
        let dual = matches!(piano.class, 1..=3 | 5 | 6);
        if primary && !dual {
            self.damper = piano.quick_damper();
        }
        let shape = matches!(self.damper, piano::Damping::Shape { .. });
        let ramp = matches!(self.damper, piano::Damping::Ramp { .. });
        // First changed gain at the SMP output, relative to note-off.
        let start = match (self.companion.is_some(), shape || ramp, deferred) {
            (true, _, _) if half => 10,
            (false, _, _) if primary => 10,
            (false, short, _) if partner && dual => {
                if short {
                    18
                } else {
                    20
                }
            }
            (false, short, _) if partner => {
                if short {
                    12
                } else {
                    14
                }
            }
            (true, true, true) => 12,
            (true, _, true) => 14,
            (true, true, _) => 14,
            (true, false, _) => 16,
            (false, true, _) => 10,
            (false, false, _) => 12,
        };
        let ahead = piano.clock.ahead();
        let (mut lead, deltas, gain) = Lead::new(&mut self.damper, start, ahead, partner && !dual);
        if primary && dual && !reuse {
            if let piano::Damping::Exponential(f) = piano.quick_damper() {
                lead.switch = ((if stereo { 68 } else { 62 }) - ahead) as u8;
                lead.stop = f;
            }
        }
        self.lead = lead;
        if let Some(c) = &mut self.companion {
            // With the pedal down at the strike this recording can carry
            // the entire audible signal. Apply the instrument's release
            // even if the key was released before the pedal.
            c.damper = piano.release(self.key, c.id, piano::FS, time, half, true);
            let (mut lead, _, gain) = Lead::new(&mut c.damper, start - 4, ahead, false);
            lead.ease(gain);
            c.lead = lead;
        }
        (deltas, gain)
    }

    pub(super) fn piano_stop_gain(&mut self, gain: f32, corrected: bool) {
        if corrected {
            self.level *= gain;
        } else {
            self.lead.ease(gain);
        }
    }

    pub(super) fn piano_key_up(
        &mut self,
        sound: &piano::Sound,
        deferred: bool,
    ) -> Option<(u8, piano::Release)> {
        let release = self.release_sample.take()?;
        if self.part == Part::UnisonMain && self.companion.is_none() && !deferred {
            return None;
        }
        let weights = self.companion.as_ref().map_or([1., 0.], |c| c.weights);
        let main = sound.meter(self.id, self.pos, self.level * weights[0]);
        if let Some(c) = &mut self.companion {
            if let Some(other) = c.release.take() {
                let extra = sound.meter(c.id, c.pos, c.level * weights[1]);
                // The auxiliary slot precedes the primary for equal readings.
                if !deferred && extra <= main {
                    return Some((extra, other));
                }
            }
        }
        Some((main, release))
    }

    pub(super) fn strength(&self) -> f32 {
        self.companion.as_ref().map_or(self.level, |c| {
            self.level.max(c.level * c.weights[1].max(c.target[1]))
        })
    }

    // A dormant damper recording follows the key's entire phase and natural
    // decay, including loop wraps. Only read audio if its weight is nonzero.
    #[inline]
    pub(super) fn piano_frame(
        &mut self,
        samples: &[Sample],
        channels: usize,
        kernel: &piano_clock::Kernels,
        step: f64,
        fade: f32,
        pressure: f32,
    ) -> [f32; 2] {
        let read = |id: usize,
                    pos: &mut f64,
                    wrapped: &mut bool,
                    level: &mut f32,
                    intro: f32,
                    decay: f32,
                    damper: &mut piano::Damping,
                    lead: &mut Lead,
                    weight: f32| {
            if *level < 0.00001 {
                *level = 0.;
                return [0.; 2];
            }
            let s = &samples[id];
            if s.end > 0 && *pos >= s.end as f64 {
                *wrapped = true;
                *pos = s.start as f64 + (*pos - s.end as f64) % (s.end - s.start) as f64;
            }
            // Only the pre-roll can be negative. Truncation is floor for
            // all subsequent frames, including the first pass through a loop.
            let j = if *pos < 0. { pos.floor() } else { *pos } as isize;
            let frames = if channels == 2 {
                s.data.len() / 2
            } else {
                s.data.len() / channels
            };
            if j >= frames as isize {
                *level = 0.;
                return [0.; 2];
            }
            let y = if weight > 0. {
                let g = *level * weight;
                kernel
                    .read(s, channels, frames, j, (*pos - j as f64) as f32, *wrapped)
                    .map(|x| x * g)
            } else {
                [0.; 2]
            };
            *level *= if s.end > 0 && j >= s.start as isize {
                decay
            } else {
                intro
            };
            *level *= fade;
            if pressure > 0. {
                *level *= lead.tick(damper, pressure);
            }
            *pos += step;
            y
        };
        let [a, b] = self.companion.as_mut().map_or([1., 0.], Companion::tick);
        let mut pair = read(
            self.id,
            &mut self.pos,
            &mut self.wrapped,
            &mut self.level,
            self.intro_decay,
            self.decay,
            &mut self.damper,
            &mut self.lead,
            a,
        );
        if let Some(c) = &mut self.companion {
            let wet = read(
                c.id,
                &mut c.pos,
                &mut c.wrapped,
                &mut c.level,
                c.intro_decay,
                c.decay,
                &mut c.damper,
                &mut c.lead,
                b,
            );
            pair[0] += wet[0];
            pair[1] += wet[1];
        }
        pair
    }
}

impl Engine {
    // Measured dispatch delays for isolated MIDI notes, in SMP frames.
    // The decoder's lead-in is in *source samples* and depends on pitch.
    fn piano_offsets(&self) -> (u16, u16) {
        let double = matches!(self.piano.class, 1..=3 | 5 | 6);
        let (normal, partner) = match (double, self.ch == 2) {
            (true, true) => (99, 156),
            (true, false) => (93, 144),
            (false, true) => (56, 103),
            (false, false) => (54, 97),
        };
        let extra = if self.piano.unison == 0 {
            0
        } else if double {
            8
        } else {
            4
        };
        (normal + extra, partner)
    }

    fn piano_release_offset(&self) -> u16 {
        let double = matches!(self.piano.class, 1..=3 | 5 | 6);
        match (double, self.ch == 2, self.piano.unison > 0) {
            (true, stereo, unison) => (if stereo { 51 } else { 45 }) + if unison { 4 } else { 0 },
            (false, true, true) => 48,
            (false, false, true) => 42,
            (false, true, false) => 45,
            (false, false, false) => 41,
        }
    }

    fn place_piano(
        &mut self,
        hit: piano::Note,
        key: u8,
        vel: u8,
        channel: u8,
        gain: f32,
        pan: [f32; 2],
        rate: f64,
        decay_key: usize,
        part: Part,
        delay: u16,
    ) {
        let up = part == Part::KeyUp;
        let secondary = matches!(part, Part::UnisonPartner(_));
        let Some(index_voice) = self.voice_slot(secondary, up) else {
            return;
        };
        let slot = &mut self.voices[index_voice];
        let s = &self.samples[hit.id];
        let index = (1 + decay_key as i32 - key as i32).clamp(0, npno::DECAYS as i32 - 1) as usize;
        if let Some(recent) = self.piano.recent.get_mut(index_voice) {
            *recent = Default::default();
        }
        // Per-record decay is a Q23 loss every second native frame.
        let multiplier = |db: f32| {
            let units = (db as f64 / npno::DECAY_PER_UNIT).round();
            (1. - units / 8388608.).max(0.).sqrt() as f32
        };
        let step = rate / piano::FS;
        // The six taps straddle a point four decoded samples behind
        // the data head. Negative indices read zero until the attack.
        let initial = -4.;
        let depth = self
            .mechanics
            .as_ref()
            .map_or(if self.pedal { 127 } else { 0 }, |m| m.depth);
        let companion = hit.companion.map(|other| {
            let sample = &self.samples[other.id];
            let weights = piano::initial_mix(depth, other.bank);
            Companion {
                id: other.id,
                // The auxiliary recording is dispatched one sample earlier.
                pos: initial + step,
                wrapped: false,
                level: other.level,
                decay: multiplier(sample.decay),
                intro_decay: multiplier(sample.ladder[index]),
                damper: piano::Damping::Free,
                lead: Lead::default(),
                release: other.release,
                bank: other.bank,
                weights,
                target: weights,
                step: [0.; 2],
            }
        });
        *slot = Voice {
            strike_id: self.strike_id,
            secondary,
            part,
            pan,
            channel,
            gain,
            key,
            vel,
            up,
            id: hit.id,
            pos: initial,
            ramp: 1.,
            level: hit.level,
            wait: self.piano.clock.wait(delay),
            held: !up,
            fade: 1.,
            step,
            decay: multiplier(s.decay),
            intro_decay: multiplier(s.ladder[index]),
            release_sample: hit.release,
            companion,
            ..Voice::default()
        };
    }

    pub(super) fn play_piano(&mut self, key: u8, vel: u8, channel: u8, gain: f32) {
        let (root, rate) = self.keys[key as usize];
        let pedals = self
            .mechanics
            .as_ref()
            .map_or(piano::Pedals::default(), |m| piano::Pedals {
                depth: m.depth,
                soft: m.soft,
            });
        let Some(main) = self.piano.note(
            key,
            vel,
            self.p[1],
            self.resonance,
            pedals,
            &self.map[3 * root..3 * root + 3],
            &self.samples,
        ) else {
            return;
        };
        let shift = self.string_dispatch();
        if self.sympathetic && !self.strike_strings(key, vel, gain) {
            if let Some(m) = &mut self.mechanics {
                m.strike(key, main.level * gain, &self.voices, piano::FS as f32);
            }
        }
        let u = self.piano.unison_cents(key);
        let (delay, partner_delay) = self.piano_offsets();
        let pitch = if u > 0 {
            self.piano.sound.as_ref().unwrap().detuned(
                key as usize,
                root,
                key as usize,
                i32::from(u),
            )
        } else {
            rate
        };
        // The two Clavinet lanes are pickups, mixed down to mono.
        let pan = if u == 0 || self.piano.class == 4 {
            [1.; 2]
        } else {
            [90. / 112., 38. / 112.]
        };
        self.place_piano(
            main,
            key,
            vel,
            channel,
            gain,
            pan,
            pitch,
            root,
            if u > 0 { Part::UnisonMain } else { Part::Solo },
            delay.saturating_add_signed(shift),
        );
        if u > 0 {
            let other = (root + 1..128)
                .find(|j| !self.map[j * 3].is_empty())
                .unwrap_or(root);
            let Some(mut partner) = self.piano.note(
                other as u8,
                vel,
                self.p[1],
                false,
                pedals,
                &self.map[3 * other..3 * other + 3],
                &self.samples,
            ) else {
                return;
            };
            partner.companion = None;
            let pitch = self.piano.sound.as_ref().unwrap().detuned(
                key as usize,
                other,
                other,
                -i32::from(u),
            );
            // The partner takes the next recording's own natural decay,
            // even though we play it transposed to the originating key.
            self.place_piano(
                partner,
                key,
                vel,
                channel,
                gain,
                [pan[1], pan[0]],
                pitch,
                key as usize,
                Part::UnisonPartner(main.id),
                partner_delay,
            );
        }
    }

    pub(super) fn piano_noise(
        &mut self,
        key: u8,
        vel: u8,
        channel: u8,
        gain: f32,
        up: (usize, f32),
        deferred: bool,
    ) {
        let (root, rate) = self.keys[key as usize];
        let level = up.1 * (self.p[5] / 0.22);
        if level <= 0. {
            return;
        }
        self.place_piano(
            piano::Note {
                id: up.0,
                level,
                release: None,
                companion: None,
            },
            key,
            vel,
            channel,
            gain,
            [1.; 2],
            rate,
            root,
            Part::KeyUp,
            if deferred {
                if self.ch == 2 {
                    49
                } else {
                    43
                }
            } else {
                self.piano_release_offset()
                    .saturating_add_signed(self.string_release_dispatch(key))
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stop_ticks_and_smoothing_keep_their_native_frame_positions() {
        for partner in [false, true] {
            let mut damper = piano::Damping::Shape {
                a: 0.5,
                b: 0.25,
                coefficient: 1.,
                phase: 0.,
                step: 0.5,
            };
            let (mut lead, history, gain) = Lead::new(&mut damper, 10, 24, partner);
            let first = if partner { 0.75 } else { 0.5 };
            assert_eq!(&history[..2], &[0.; 2]);
            assert_eq!(&history[2..4], &[first - 1.; 2]);
            assert_eq!(&history[4..6], &[first * 0.75 - 1.; 2]);
            assert_eq!(&history[6..8], &[first * 0.75 * 0.625 - 1.; 2]);
            assert!(gain < history[15] + 1.);
            assert_eq!(lead.tick(&mut damper, 1.), 1.);
            assert!(lead.tick(&mut damper, 1.) < 1.);

            let mut fade = Lead::default();
            fade.ease(gain);
            let mut free = piano::Damping::Free;
            let product: f32 = (0..8).map(|_| fade.tick(&mut free, 1.)).product();
            assert!((product - gain).abs() < 1e-6);
            assert_eq!(fade.tick(&mut free, 1.), 1.);
        }
    }

    #[test]
    #[ignore = "requires separately supplied instruments in ../test-fixtures"]
    fn unison_closes_both_recordings_on_the_original_key() {
        let data = std::fs::read("../test-fixtures/White Grand M 6.3.npno").unwrap();
        let mut e = Engine::load(&data).unwrap();
        e.piano.active = true;
        e.piano.unison = 2;
        e.piano.set_rate(piano::FS, 0);
        e.event(60, 90);
        e.event(64, 90);
        e.render(&mut [0.; 4096], &mut [0.; 4096]);
        e.event(60, 0);
        let main = &e.voices[0];
        let partner = &e.voices[1];
        assert!(partner.part == Part::UnisonPartner(main.id));
        assert_ne!(main.id, partner.id);
        match (main.damper, partner.damper) {
            (piano::Damping::Exponential(a), piano::Damping::Exponential(b)) => assert_eq!(a, b),
            other => panic!("expected two damped recordings, got {other:?}"),
        }
        assert_eq!(u16::from(main.lead.switch) + e.piano.clock.ahead(), 68);
        assert_eq!(partner.lead.switch, 0);
        assert_eq!(e.voices.iter().filter(|v| v.up).count(), 1);
        e.event(64, 0);
        assert!(e.voices[2].part == Part::UnisonMain);
        assert_eq!(e.voices[2].lead.switch, 0);
    }

    #[test]
    #[ignore = "requires separately supplied instruments in ../test-fixtures"]
    fn pedal_lift_preserves_the_wet_release_and_a_held_restrike() {
        let data = std::fs::read("../test-fixtures/White Grand M 6.3.npno").unwrap();
        let mut e = Engine::load(&data).unwrap();
        e.piano.active = true;
        e.mechanics = Some(Box::default());
        e.piano.set_rate(e.sr, 0);
        let play = |e: &mut Engine| e.render(&mut [0.; 2048], &mut [0.; 2048]);
        e.event(128, 127);
        e.event(60, 95);
        play(&mut e);
        e.event(60, 0);
        play(&mut e);
        e.event(60, 100);
        play(&mut e);
        let before = e.voices[0].companion.unwrap();
        assert_eq!(before.weights, [0., 1.]);
        e.event(128, 0);
        play(&mut e);
        let wet = e.voices[0].companion.unwrap();
        assert!(wet.level > before.level * 0.05 && wet.level < before.level);
        assert!(e.voices.iter().any(|v| v.key == 60 && v.vel == 100 && v.held));
        e.event(60, 0);
        assert!(e.voices.iter().all(|v| !v.held && !v.pedal));
        for _ in 0..40 {
            play(&mut e);
        }
        assert!(e.voices.iter().all(|v| v.up || v.strength() < 0.001));
    }

    #[test]
    #[ignore = "requires separately supplied instruments in ../test-fixtures"]
    fn pedal_does_not_restart_a_strike_or_duplicate_its_release() {
        let data = std::fs::read("../test-fixtures/White Grand M 6.3.npno").unwrap();
        let mut e = Engine::load(&data).unwrap();
        e.piano.active = true;
        e.mechanics = Some(Box::default());
        e.piano.touch = 1;
        e.piano.set_rate(e.sr, 0);
        let play = |e: &mut Engine| e.render(&mut [0.; 2048], &mut [0.; 2048]);
        e.event(60, 90);
        play(&mut e);
        let before = e.voices[0].companion.unwrap();
        assert_eq!(before.weights, [1., 0.]);
        assert!(before.pos > 1000.);
        e.event(128, 127);
        play(&mut e);
        let moving = e.voices[0].companion.unwrap();
        assert!(moving.weights[1] > 0. && moving.weights[1] < moving.target[1]);
        assert_eq!(moving.id, before.id);
        assert!(moving.pos > before.pos);
        e.event(60, 0);
        play(&mut e);
        assert!(!e.voices.iter().any(|v| v.up));
        e.event(128, 0);
        e.event(128, 0);
        let noises: Vec<_> = e.voices.iter().filter(|v| v.up).collect();
        assert_eq!(noises.len(), 1);
        assert!(e.map[3 * e.keys[60].0 + 2].contains(&noises[0].id));
        assert!(noises[0].level > 0. && noises[0].level < 1.);
        e.event(129, 0);
        e.event(128, 127);
        e.event(60, 90);
        let initial = e.voices[0].companion.unwrap();
        assert_eq!(initial.weights, [0., 1.]);
        e.event(128, 0);
        let mut returning = e.voices[0].companion.unwrap();
        assert_eq!(returning.target, [1., 0.]);
        assert_eq!(returning.step[1], -114. / 4194304.);
        assert_eq!(returning.tick()[1], 1. - 20. * 114. / 4194304.);
        for _ in 0..40000 {
            returning.tick();
        }
        assert!(returning.dry());
        e.event(60, 0);
        assert!(e.voices.iter().all(|v| v.strength() == 0.));
    }
}
