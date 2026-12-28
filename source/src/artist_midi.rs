// Stage 4 manual pp. 43–44, 54–56, 58, 61–62. Public masks and channel
// lists use the panel order (Pno A/B, Syn A, Org A/B, Syn B/C).
const EXTERN_KIND: u8 = 255;
const LOCAL_INPUT: usize = 16;
const OMNI: u8 = 17;

#[derive(Clone, Copy, PartialEq)]
struct MidiRouting {
    aux_mask: u8,
    aux_curve: u8,
    global: u8,
    aux: u8,
    layers: [u8; 7],
    transpose_out: bool,
}
impl Default for MidiRouting {
    fn default() -> Self {
        Self {
            aux_mask: 0,
            aux_curve: 1,
            global: OMNI, // Preserve existing projects without explicit channels.
            aux: 16,
            layers: [0; 7],
            transpose_out: false,
        }
    }
}

#[derive(Clone, Copy)]
struct MidiTargets {
    global: bool,
    aux: u8,
    direct: u8,
}
impl MidiRouting {
    fn targets(self, src: usize) -> MidiTargets {
        let channel = src as u8 + 1;
        let aux = if self.aux == channel {
            self.aux_mask
        } else {
            0
        };
        let mut direct = 0;
        for (i, &assignment) in self.layers.iter().enumerate() {
            if assignment == channel {
                direct |= 1 << i;
            }
        }
        // Omni yields dedicated inputs to their assigned layers. A specific
        // Global channel can intentionally overlap Aux or Layer channels.
        let global = src == LOCAL_INPUT
            || if self.global == OMNI {
                aux == 0 && direct == 0
            } else {
                self.global == channel
            };
        MidiTargets {
            global,
            aux,
            direct,
        }
    }
    fn velocity(self, v: u8) -> u8 {
        // The manual names the three curves but gives no breakpoints.
        // Keep Note Off and both velocity endpoints identical.
        let delta = ((u16::from(v.saturating_sub(1)) * (127 - v) as u16 + 126) / 252) as u8;
        match self.aux_curve {
            0 => v + delta,
            2 => v - delta,
            _ => v,
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Devices {
    pedals: [u8; 3], // CC64, 66, 67
    bend: f32,
}

struct MidiInput {
    routing: MidiRouting,
    global_transpose: i16,
    fine_semitones: f32,
    devices: [Devices; 17],
    bend: [f32; 7],
    pedals: [[u8; 3]; 7],
    // Actual output pitch for each accepted (channel, key), by layer.
    // This is allocated when preparing the Program, never on a key event.
    pitches: Box<[[[u8; 128]; 16]; 7]>,
}
impl Default for MidiInput {
    fn default() -> Self {
        Self {
            routing: MidiRouting::default(),
            global_transpose: 0,
            fine_semitones: 0.,
            devices: Default::default(),
            bend: [0.; 7],
            pedals: [[0; 3]; 7],
            pitches: Box::new([[[u8::MAX; 128]; 16]; 7]),
        }
    }
}
impl MidiInput {
    fn reset(&mut self) {
        self.devices.fill(Devices::default());
        self.bend.fill(0.);
        self.pedals.fill([0; 3]);
        self.pitches.fill([[u8::MAX; 128]; 16]);
    }

    fn down(&self, i: usize) -> bool {
        self.pedals[i][0] >= 64
    }
}

impl Artist {
    fn forget_input(&mut self, i: usize) {
        self.midi.pitches[i].fill([u8::MAX; 128]);
        self.midi.pedals[i] = [0; 3];
        if i >= 4 {
            self.clock.forget_layer(i - 4);
        }
    }

    fn midi_key(&mut self, src: usize, ch: u8, key: u8, vel: u8) {
        let routing = self.midi.routing;
        let targets = routing.targets(src);
        let gains = if vel > 0 && (targets.global || targets.aux != 0) {
            self.route.gains(self.panel.scene != 0, key)
        } else {
            [0.; 7]
        };
        for (i, zone_gain) in gains.into_iter().enumerate() {
            let bit = 1 << i;
            let aux = targets.aux & (1 << i) != 0;
            let gain = if targets.direct & bit != 0 && vel > 0 {
                // A dedicated channel addresses the active layer over its
                // full range. Sect mode shares A's channel upstream.
                ((self.route.scenes[self.panel.scene as usize].layers & bit) != 0) as u8 as f32
            } else if aux || (targets.global && routing.aux_mask & bit == 0) {
                zone_gain
            } else {
                0.
            };
            let skip_transpose = src != LOCAL_INPUT && routing.transpose_out && !aux;
            let pitch = key as i16
                + self.shift[i]
                + if skip_transpose {
                    -self.transpose
                } else {
                    self.midi.global_transpose
                };
            let next = if gain > 0.
                && (0..128).contains(&pitch)
                && !matches!(self.panel.kinds[UI[i]], 0 | EXTERN_KIND)
            {
                pitch as u8
            } else {
                u8::MAX
            };
            // The release follows the original destination, even if the user
            // changed Scene, channel assignment, transpose or octave meanwhile.
            let keys = &mut self.midi.pitches[i][ch as usize];
            let old = std::mem::replace(&mut keys[key as usize], next);
            if next != u8::MAX && old != next {
                // A transpose edit can map another input onto a sounding pitch.
                // Transfer ownership so its earlier key-up cannot stop this note.
                if let Some(previous) = keys
                    .iter()
                    .enumerate()
                    .find_map(|(k, &p)| (k != key as usize && p == next).then_some(k))
                {
                    keys[previous] = u8::MAX;
                    if i >= 4 {
                        self.clock.key(i - 4, previous as u8, ch, false, false, 0);
                    }
                }
            }
            if old != u8::MAX && old != next {
                self.layer_key(i, key, old, ch, 0, 0.);
            }
            if next != u8::MAX {
                let value = if aux { routing.velocity(vel) } else { vel };
                self.layer_key(i, key, next, ch, value, gain);
            }
        }
    }

    fn layer_key(&mut self, i: usize, key: u8, pitch: u8, ch: u8, vel: u8, gain: f32) {
        if i < 2 {
            if let Some(o) = &mut self.organs[i] {
                let h = &mut self.org_hold[i][pitch as usize];
                if vel == 0 && self.midi.down(i) {
                    *h |= 1 << ch
                } else {
                    *h &= !(1 << ch);
                    o.key(pitch, ch, vel != 0)
                }
            }
        } else if i >= 4 {
            let j = i - 4;
            let a = [
                &self.p.synth_a_performance,
                &self.p.synth_b_performance,
                &self.p.synth_c_performance,
            ][j];
            let reset =
                a.arpeggiator_run_enabled && a.arp_master_clock_enabled && a.kb_sync_enabled;
            self.clock.key(
                j,
                key,
                ch,
                vel != 0,
                self.midi.down(i),
                if reset { self.kbs } else { 0 },
            );
            self.synth_key(j, pitch, vel, ch, gain);
        } else if let Some(e) = &mut self.banks[i - 2] {
            e.route(pitch as i32, vel, ch, gain)
        }
    }

    fn midi_pedal(&mut self, src: usize, cc: u8, v: u8) {
        let slot = match cc {
            64 => 0,
            66 => 1,
            _ => 2,
        };
        let pedal = &mut self.midi.devices[src].pedals[slot];
        if *pedal != v {
            *pedal = v;
            self.refresh_devices(true);
        }
    }

    fn midi_bend(&mut self, src: usize, value: f32) {
        if self.midi.devices[src].bend != value {
            self.midi.devices[src].bend = value;
            self.refresh_devices(false);
        }
    }

    fn refresh_devices(&mut self, audible: bool) {
        let stick = [
            self.p.organ_pitch_stick_enabled,
            self.p.organ_pitch_stick_enabled,
            self.p.piano_a.pitch_stick_enabled,
            self.p.piano_b.pitch_stick_enabled,
            self.p.synth_a_performance.pitch_stick_enabled,
            self.p.synth_b_performance.pitch_stick_enabled,
            self.p.synth_c_performance.pitch_stick_enabled,
        ];
        let mut pedals = [[0; 3]; 7];
        let mut bends = [0f32; 7];
        for (src, device) in self.midi.devices.iter().enumerate() {
            if device.pedals == [0; 3] && device.bend == 0. {
                continue;
            }
            let targets = self.midi.routing.targets(src);
            for i in 0..7 {
                let direct = (targets.aux | targets.direct) & (1 << i) != 0;
                if !direct && !targets.global {
                    continue;
                }
                // Aux receives its own pedal and bend independently of the
                // panel's local SUST PED / PSTICK switches (manual p. 44).
                if direct || stick[i] {
                    bends[i] += device.bend;
                }
                for (k, v) in device.pedals.into_iter().enumerate() {
                    if direct || self.sustain[i] || k == 2 {
                        pedals[i][k] = pedals[i][k].max(v);
                    }
                }
            }
        }
        self.midi.bend = bends.map(|v| v.clamp(-1., 1.));
        for (i, layer) in pedals.into_iter().enumerate() {
            for (k, value) in layer.into_iter().enumerate() {
                if self.midi.pedals[i][k] != value {
                    self.midi.pedals[i][k] = value;
                    self.layer_pedal(i, [64, 66, 67][k], value, audible);
                }
            }
        }
    }

    fn layer_pedal(&mut self, i: usize, cc: u8, value: u8, audible: bool) {
        if cc == 67 {
            if let 2..=3 = i {
                if let Some(m) = self.banks[i - 2]
                    .as_mut()
                    .and_then(|e| e.mechanics.as_mut())
                {
                    m.soft = value >= 64;
                }
            }
            return;
        }
        let down = self.midi.down(i);
        if i < 2 {
            if cc == 64 && !down {
                if let Some(o) = &mut self.organs[i] {
                    for (k, h) in self.org_hold[i].iter_mut().enumerate() {
                        while *h != 0 {
                            let c = h.trailing_zeros() as u8;
                            o.key(k as u8, c, false);
                            *h &= *h - 1;
                        }
                    }
                }
            }
            return;
        }
        if i >= 4 {
            let j = i - 4;
            self.clock.pedal(j, cc, value >= 64, down);
            if [
                &self.p.synth_a_performance,
                &self.p.synth_b_performance,
                &self.p.synth_c_performance,
            ][j]
                .arpeggiator_run_enabled
            {
                return;
            }
            if cc == 64 {
                self.synth_pedal(j, down);
                return;
            }
        }
        if let Some(e) = &mut self.banks[i - 2] {
            let enabled =
                audible && self.panel.masks[self.panel.scene as usize] & (1 << UI[i]) != 0;
            e.route(
                if cc == 64 { 128 } else { 130 },
                value,
                0,
                enabled as u8 as f32,
            )
        }
    }
}

/// # Safety
/// `layers` must point to seven readable bytes, in panel order.
#[no_mangle]
pub unsafe extern "C" fn em_midi_route(
    a: &mut Artist,
    aux_mask: u8,
    aux_curve: u8,
    global: u8,
    aux: u8,
    layers: *const u8,
    transpose_out: u8,
) {
    let channels = &*(layers as *const [u8; 7]);
    let routing = MidiRouting {
        aux_mask: UI
            .iter()
            .enumerate()
            .fold(0, |mask, (i, ui)| mask | ((aux_mask >> ui) & 1) << i),
        aux_curve,
        global,
        aux: if aux <= 16 { aux } else { 0 },
        layers: UI.map(|ui| if channels[ui] <= 16 { channels[ui] } else { 0 }),
        transpose_out: transpose_out != 0,
    };
    if routing != a.midi.routing {
        a.midi.routing = routing;
        a.refresh_devices(false);
    }
}

#[no_mangle]
pub extern "C" fn em_tuning(a: &mut Artist, semitones: i8, cents: i8) {
    a.midi.global_transpose = semitones.clamp(-6, 6) as i16;
    a.midi.fine_semitones = cents.clamp(-50, 50) as f32 / 100.;
}

#[no_mangle]
pub extern "C" fn em_local_event(a: &mut Artist, s: u8, k: u8, v: u8) {
    a.input_event(s, k & 127, v & 127, true)
}

#[cfg(test)]
#[path = "artist_midi_tests.rs"]
mod midi_tests;
