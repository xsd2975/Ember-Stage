use drawbar_format::formats::npno::{self, codec, Version};
use std::io::Cursor;
use std::sync::atomic::AtomicBool;
mod artist;
#[cfg(test)]
mod audit;
mod mechanics;
mod nsmp;
mod organ;
mod pedal;
mod piano;
mod piano_clock;
mod piano_voice;
mod sample_voice;
mod section;
pub mod stage;
mod vibrato;

#[derive(Clone)]
struct Sample {
    zone: Option<nsmp::Zone>,
    data: std::sync::Arc<Vec<i16>>,
    ladder: [f32; npno::DECAYS],
    start: usize,
    end: usize,
    decay: f32,
    peak: f32,
    threshold: u16,
    layer: u8,
}
fn word(b: &[u8], i: usize) -> u16 {
    u16::from_be_bytes([b[i], b[i + 1]])
}
// Independent recordings decode concurrently on the loading thread and at
// most seven helpers. Keep directory order for velocity layers and zone lookup.
// Small banks avoid thread creation. A failed spawn just leaves more jobs
// for the current loader thread, never the audio thread.
fn decode_recordings<J: Sync, R: Send>(
    jobs: &[J],
    file_size: usize,
    decode: impl Fn(&J) -> Option<R> + Sync,
) -> Option<Vec<R>> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::thread;
    let workers = thread::available_parallelism()
        .map_or(1, |n| n.get().div_ceil(2))
        .min(8)
        .min(jobs.len())
        .min(file_size.div_ceil(1 << 20));
    if workers < 2 {
        return jobs.iter().map(decode).collect();
    }
    let next = AtomicUsize::new(0);
    let run = || {
        let mut done = Vec::new();
        loop {
            let i = next.fetch_add(1, Ordering::Relaxed);
            let Some(job) = jobs.get(i) else { break };
            done.push((i, decode(job)?));
        }
        Some(done)
    };
    thread::scope(|scope| {
        let mut helpers = Vec::new();
        for _ in 1..workers {
            if let Ok(helper) = thread::Builder::new().spawn_scoped(scope, &run) {
                helpers.push(helper);
            }
        }
        let mut sorted: Vec<Option<R>> = (0..jobs.len()).map(|_| None).collect();
        for (i, record) in run()? {
            sorted[i] = Some(record);
        }
        for helper in helpers {
            for (i, record) in helper.join().ok()?? {
                sorted[i] = Some(record);
            }
        }
        sorted.into_iter().collect()
    })
}

// The stream consumes the low bits of big-endian 16-bit words first.
// Load a whole mono/stereo frame at once, including at word boundaries.
// The 64 unowned overlap frames leave at least 8 bytes for the final load.
#[inline(always)]
fn piano_block<const CH: usize, const ORDER: usize>(
    src: &[u8],
    width: usize,
    count: usize,
    history: &mut [[i32; 4]; CH],
    out: &mut Vec<i16>,
) -> Option<()> {
    let mut diff = history.map(|[a, b, c, d]| [d, d - c, d - 2 * c + b, d - 3 * c + 3 * b - a]);
    let mut bit = 0;
    for _ in 0..count {
        let offset = (bit >> 4) * 2;
        let mut packed = if width == 4 {
            u32::from(word(src, offset)) >> (bit & 15)
        } else if width * CH <= 16 {
            u32::from_be_bytes(src.get(offset..offset + 4)?.try_into().ok()?).rotate_left(16)
                >> (bit & 15)
        } else {
            let words = u64::from_le_bytes(src.get(offset..offset + 8)?.try_into().ok()?);
            let low = 0x00ff00ff00ff00ff;
            (((words & low) << 8 | (words >> 8) & low) >> (bit & 15)) as u32
        };
        bit += width * CH;
        let mut frame = [0i16; CH];
        for channel in 0..CH {
            let mut x = ((packed << (32 - width)) as i32) >> (32 - width);
            packed >>= width;
            for k in (0..ORDER).rev() {
                diff[channel][k] += x;
                x = diff[channel][k];
            }
            if x.abs() > 131072 {
                return None;
            }
            // A new block can change predictor order. Keep unclipped samples.
            let [_, b, c, d] = history[channel];
            history[channel] = [b, c, d, x];
            frame[channel] = x.clamp(-32768, 32767) as i16;
        }
        out.extend_from_slice(&frame);
    }
    Some(())
}

// Drawbar's documented block format. Predictor state advances only through owned frames.
fn unpack<const CH: usize>(s: &npno::Stroke, block: usize, oom: &AtomicBool) -> Option<Vec<i16>> {
    let ch = CH;
    let n = s.frames() as usize * ch;
    if n < 2 * ch || n > 12_000_000 {
        return None;
    }
    let mut out = Vec::new();
    out.try_reserve_exact(n)
        .inspect_err(|_| oom.store(true, std::sync::atomic::Ordering::Relaxed))
        .ok()?;
    let mut h = [[0i32; 4]; CH];
    for c in 0..ch {
        for i in 0..4 {
            h[c][i] = word(s.record(), 12 + c * 8 + i * 2) as i16 as i32;
        }
    }
    for b in s.audio().chunks_exact(block) {
        let code = word(b, 0);
        let w = (code & 31) as u8;
        let order = (code >> 5) & 7;
        if !(1..=16).contains(&w) {
            return None;
        }
        let count = codec::block_frames(w, block, ch).checked_sub(codec::OVERLAP)?;
        if out.len() + count * ch > n {
            return None;
        }
        let src = &b[2..];
        // Constant widths let the compiler remove shifts and branches in
        // the two most common block types on White Grand.
        match order {
            3 if w == 4 => piano_block::<CH, 3>(src, 4, count, &mut h, &mut out)?,
            2 if w == 4 => piano_block::<CH, 2>(src, 4, count, &mut h, &mut out)?,
            0 => piano_block::<CH, 0>(src, w as usize, count, &mut h, &mut out)?,
            1 => piano_block::<CH, 1>(src, w as usize, count, &mut h, &mut out)?,
            2 => piano_block::<CH, 2>(src, w as usize, count, &mut h, &mut out)?,
            3 => piano_block::<CH, 3>(src, w as usize, count, &mut h, &mut out)?,
            4 => piano_block::<CH, 4>(src, w as usize, count, &mut h, &mut out)?,
            _ => return None,
        }
    }
    (out.len() == n).then_some(out)
}
#[test]
fn piano_budget_rejects_before_decode_and_can_retry() {
    let bytes =
        include_bytes!("../../../drawbar/crates/drawbar-format/tests/fixtures/demo/drawbar-tine.npno");
    let mut requested = 0;
    assert!(Engine::load_checked(bytes, &AtomicBool::default(), |size| {
        requested = size;
        false
    })
    .is_none());
    let bank = Engine::load(bytes).unwrap();
    assert!(requested > 0);
    assert_eq!(
        requested,
        bank.samples.iter().map(|s| 2 * s.data.len()).sum::<usize>()
    );
}

#[derive(Clone, Copy, Default)]
struct Voice {
    strike_id: u64,
    secondary: bool,
    filter: artist::filter::Filter,
    envelope: artist::Envelope,
    pan: [f32; 2],
    lane: u8,
    vib_frames: u32,
    ramp: f32,
    channel: u8,
    gain: f32,
    id: usize,
    key: u8,
    pos: f64,
    wait: u16,
    wrapped: bool,
    step: f64,
    level: f32,
    fade: f32,
    decay: f32,
    held: bool,
    pedal: bool,
    vel: u8,
    up: bool,
    intro_decay: f32,
    damper: piano::Damping,
    lead: piano_voice::Lead,
    part: piano_voice::Part,
    release_sample: Option<piano::Release>,
    companion: Option<piano_voice::Companion>,
    captured: bool,
    damped: bool,
    soft: bool,
    soft_low: [f32; 2],
}
const VOICES: usize = 96;

#[derive(Clone)]
pub struct Engine {
    // Only playback copies hold this reference. The cached template never
    // points back to itself and never receives MIDI or host parameters.
    source: Option<std::sync::Arc<artist::Source>>,
    piano: piano::Piano,
    unison_map: Option<nsmp::Unison>,
    sample_player: Option<Box<sample_voice::Player>>,
    unison: u8,
    synth_adr: Option<(artist::Adr, u8)>,
    pitch_ratio: f64,
    mode: u8,
    one_shot: bool,
    resonance: bool,
    sympathetic: bool,
    pedal_noise: bool,
    mechanics: Option<Box<mechanics::Mechanics>>,
    acoustic_levels: [f32; 2],
    sostenuto: bool,
    damper_top: u8,
    key_up: [f32; 128],
    samples: Vec<Sample>,
    map: Vec<Vec<usize>>,
    keys: [(usize, f64); 128],
    ch: usize,
    strike_id: u64,
    voices: [Voice; VOICES],
    pedal: bool,
    sr: f64,
    p: [f32; 6],
    smooth: f32,
    tone: [f32; 2],
}
impl Engine {
    fn empty(ch: usize) -> Self {
        Self {
            source: None,
            piano: Default::default(),
            samples: Vec::new(),
            unison_map: None,
            sample_player: None,
            unison: 0,
            synth_adr: None,
            pitch_ratio: 1.,
            map: vec![vec![]; 384],
            keys: [(128, 1.); 128],
            ch,
            strike_id: 0,
            voices: [Voice::default(); VOICES],
            pedal: false,
            sr: 44100.,
            p: [0.7, 0.5, 0.4, 0.5, 0.1, 0.25],
            smooth: 0.,
            tone: [0.; 2],
            mode: 0,
            one_shot: false,
            resonance: true,
            sympathetic: false,
            pedal_noise: false,
            mechanics: None,
            acoustic_levels: [1.; 2],
            sostenuto: false,
            damper_top: 127,
            key_up: [1.; 128],
        }
    }
    fn load(buf: &[u8]) -> Option<Self> {
        Self::load_checked(buf, &AtomicBool::default(), |_| true)
    }
    fn load_checked(
        buf: &[u8],
        oom: &AtomicBool,
        allow: impl FnOnce(usize) -> bool,
    ) -> Option<Self> {
        // On large banks overlap checksum work with the bounded decoder.
        // Never publish a partially verified engine. Small files and failed
        // thread creation fall back to verifying synchronously.
        if buf.len() >= 8 << 20 && std::thread::available_parallelism().is_ok_and(|n| n.get() >= 4)
        {
            return std::thread::scope(|scope| {
                if let Ok(check) =
                    std::thread::Builder::new().spawn_scoped(scope, || Self::verify_piano(buf))
                {
                    let bank = Self::decode_piano(buf, oom, allow);
                    check.join().ok()??;
                    bank
                } else {
                    Self::verify_piano(buf)?;
                    Self::decode_piano(buf, oom, allow)
                }
            });
        }
        Self::verify_piano(buf)?;
        Self::decode_piano(buf, oom, allow)
    }
    fn verify_piano(buf: &[u8]) -> Option<()> {
        // V1 has a LE CRC-32 over the body. V0 only stores a trailing CRC-16.
        let valid = match buf.get(4)? {
            1 => {
                let stored = u32::from_le_bytes(buf.get(0x18..0x1c)?.try_into().ok()?);
                crc32fast::hash(buf.get(0x2c..)?) == stored
            }
            0 => {
                let (payload, trailer) = buf.split_at(buf.len().checked_sub(2)?);
                drawbar_format::crc::crc16(payload) == u16::from_le_bytes(trailer.try_into().ok()?)
            }
            _ => return None,
        };
        valid.then_some(())
    }
    fn decode_piano(
        buf: &[u8],
        oom: &AtomicBool,
        allow: impl FnOnce(usize) -> bool,
    ) -> Option<Self> {
        let lib = npno::Library::borrow(buf).ok()?;
        let ch = lib.channels() as usize;
        if !(1..=2).contains(&ch) {
            return None;
        }
        let mut samples: Vec<Sample> = vec![];
        let sound = piano::Sound::read(buf, &lib).map(std::sync::Arc::new);
        let mut map = vec![Vec::<usize>::new(); 384];
        let mut keys = [(128usize, 1.0); 128];
        for i in 0..128 {
            if let Some(root) = lib.key_root(i as u8).ok()? {
                if root >= 128 {
                    return None;
                }
                let cents = lib.fine_tune(i as u8).unwrap_or(0) as f64
                    * npno::FINE_TUNE_CENTS_PER_UNIT as f64;
                let rate = if let Some(data) = sound.as_ref() {
                    data.sample_rate(i, root as usize)
                } else {
                    codec::RATE as f64 * 2f64.powf((i as f64 - root as f64 + cents / 100.) / 12.)
                };
                keys[i] = (root as usize, rate);
            }
        }
        let mut total = 0;
        let mut jobs = Vec::new();
        for s in lib.strokes() {
            let Some(bank) = s.bank() else { continue };
            if s.root >= 128 {
                return None;
            }
            total += s.frames() as usize * ch;
            if total > 760_000_000 {
                return None;
            }
            jobs.push((s, bank));
        }
        if !allow(total * std::mem::size_of::<i16>()) {
            return None;
        }
        let block = lib.block_bytes();
        let decoded = decode_recordings(&jobs, buf.len(), |&(s, _)| {
            let data = if ch == 2 {
                unpack::<2>(s, block, oom)?
            } else {
                unpack::<1>(s, block, oom)?
            };
            let peak = data.iter().map(|v| v.unsigned_abs()).max()?.max(1) as f32;
            Some((data, peak))
        })?;
        for ((s, bank), (data, peak)) in jobs.into_iter().zip(decoded) {
            let (start, end) = s
                .sustain()
                .map(|l| (l.start() as usize, l.end() as usize))
                .unwrap_or((0, 0));
            if end > data.len() / ch || (end > 0 && start >= end) {
                return None;
            }
            let group = &mut map[s.root as usize * 3 + bank.code() as usize];
            let threshold = match lib.version() {
                Version::V6 => s.threshold() as u16,
                Version::V5 => lib
                    .version()
                    .threshold(group.last().map(|&id| samples[id].layer), s.layer()),
            };
            let decay =
                npno::LADDER_UNITY.saturating_sub(s.decay()) as f32 * npno::DECAY_PER_UNIT as f32;
            group.push(samples.len());
            samples.push(Sample {
                zone: None,
                data: data.into(),
                ladder: s.ladder().map(|k| {
                    let db =
                        npno::LADDER_UNITY.saturating_sub(k) as f32 * npno::DECAY_PER_UNIT as f32;
                    if lib.version() == Version::V5 && bank == npno::Bank::Release && db > 0. {
                        35.
                    } else {
                        db
                    }
                }),
                start,
                end,
                decay,
                peak,
                threshold,
                layer: s.layer(),
            });
        }
        if samples.is_empty() {
            return None;
        }
        let mut key_up = [1.; 128];
        if lib.version() == Version::V5 {
            for (key, gain) in key_up.iter_mut().enumerate() {
                // Approximate the measured V5 release levels at 32 and 43.
                let level = lib.release_level(key as u8).ok()?;
                *gain = if level == 0 {
                    0.
                } else {
                    let db = (-5. + (f32::from(level) - 43.) * 13. / 11.).min(0.);
                    10f32.powf(db / 20.)
                };
            }
        }
        let mut piano = piano::Piano::from_header(
            *buf.get(if buf[4] == 0 { 0x30 } else { 0x44 })?,
            *buf.get(if buf[4] == 0 { 0xa1 } else { 0xb5 })?,
            lib.version() == Version::V6,
            u16::from_le_bytes([buf[20], buf[21]]),
        );
        piano.pedal_model = pedal::Model::select(piano.class, &lib.name().0);
        piano.sound = sound;
        if piano.sound.is_some() {
            piano.recent.resize(VOICES, Default::default());
        }
        Some(Self {
            piano,
            damper_top: lib.damper_top(),
            key_up,
            samples,
            map,
            keys,
            ch,
            ..Self::empty(ch)
        })
    }
    fn start(&mut self, key: u8, vel: u8, up: bool, channel: u8, gain: f32) {
        let (root, rate) = self.keys[key as usize];
        if root == 128 {
            return;
        }
        if self.piano.active && self.piano.sound.is_some() && !up {
            self.play_piano(key, vel, channel, gain);
            return;
        }
        let base = root * 3;
        let group = &self.map[base
            + if up {
                2
            } else {
                usize::from(self.resonance && self.pedal && !self.map[base + 1].is_empty())
            }];
        let v = (vel as f32 / 127.).powf(0.55 + 0.9 * self.p[1]);
        let (soft, mut v) = if self.piano.active && !up {
            self.piano.strike(key, vel, self.p[1])
        } else {
            ((-200. * v.log10()).min(200.) as u16, v)
        };
        let Some(&id) = group
            .iter()
            .rev()
            .find(|&&i| {
                let s = &self.samples[i];
                s.zone
                    .as_ref()
                    .map_or(s.threshold <= soft, |z| z.velocity.contains(vel))
            })
            .or_else(|| group.first().filter(|&&i| self.samples[i].zone.is_none()))
        else {
            return;
        };
        if let Some(m) = &mut self.mechanics {
            if !up {
                if m.soft {
                    v *= 0.80;
                }
                if self.sympathetic {
                    m.strike(key, v * gain, &self.voices, self.sr as f32);
                }
            }
        }
        if self.piano.active && self.piano.unison > 0 && !up {
            // The second strike comes from the next recorded root and is
            // transposed back to this key, with opposite fine detuning.
            let detune = (self.piano.unison as f64 / 1200.).exp2();
            let (l, r) = (90. / 112., 38. / 112.);
            let other = (root + 1..128)
                .find(|k| !self.map[k * 3].is_empty())
                .unwrap_or(root);
            let group = &self.map[other * 3];
            let higher = group
                .iter()
                .rev()
                .find(|&&i| self.samples[i].threshold <= soft)
                .or_else(|| group.first())
                .copied()
                .unwrap_or(id);
            let step = if other == root {
                rate
            } else {
                self.keys[other].1 * ((key as f64 - other as f64) / 12.).exp2()
            };
            self.start_recording(
                id,
                key,
                vel,
                channel,
                gain,
                false,
                [l, r],
                detune,
                v,
                rate,
                false,
            );
            self.start_recording(
                higher,
                key,
                vel,
                channel,
                gain,
                false,
                [r, l],
                1. / detune,
                v,
                step,
                true,
            );
            return;
        }
        if self.sample_player.is_some() {
            if up {
                return;
            }
            let voices = if self.unison > 0 {
                self.neighbours(key, vel)
            } else {
                None
            };
            let voices = voices.unwrap_or([
                (id, [1.; 2], 1., key),
                (id, [0.; 2], 1., key),
                (id, [0.; 2], 1., key),
            ]);
            let mut secondary = false;
            for (layer, (id, pan, ratio, source_key)) in voices.into_iter().enumerate() {
                if pan != [0.; 2] && self.samples[id].zone.is_some() {
                    let Some(i) = self.voice_slot(secondary, false) else {
                        break;
                    };
                    self.sample_player.as_mut().unwrap().start(
                        &mut self.voices[i],
                        i,
                        self.strike_id,
                        secondary,
                        &self.samples[id],
                        self.sr,
                        self.mode,
                        id,
                        key,
                        vel,
                        channel,
                        gain,
                        pan,
                        ratio,
                        layer,
                        source_key,
                        self.unison,
                    );
                    secondary = true;
                }
            }
            return;
        }
        self.start_recording(id, key, vel, channel, gain, up, [1.; 2], 1., v, rate, false)
    }
    // Readers for one strike share an age. A new attack can have the
    // same initial level as every tail (or a lower one than every held
    // key), so level alone cannot decide which slot to recycle.
    fn voice_slot(&mut self, secondary: bool, up: bool) -> Option<usize> {
        if !secondary {
            self.strike_id = self.strike_id.wrapping_add(1);
        }
        let mut best = None;
        for (i, v) in self.voices.iter().enumerate() {
            if v.strength() <= 0. {
                return Some(i);
            }
            // Key-up noise must not cut the main release. Extra unison
            // readers must not displace a sustained or held primary.
            let released = !v.held && !v.pedal && !v.captured;
            if up && !(v.up || (released && v.secondary)) {
                continue;
            }
            if secondary && (v.strike_id == self.strike_id || (!released && !v.secondary)) {
                continue;
            }
            let rank = match (released, v.secondary, v.held) {
                _ if v.up => 0,
                (true, true, _) => 1,
                (true, false, _) => 2,
                (false, true, false) => 3,
                (false, true, true) => 4,
                (false, false, false) => 5,
                (false, false, true) => 6,
            };
            let score = (rank, v.strike_id, i);
            if best.is_none_or(|old| score < old) {
                best = Some(score);
            }
        }
        if let Some((_, strike, i)) = best {
            if self.voices[i].secondary {
                self.centre_strike(strike);
            }
            Some(i)
        } else {
            if secondary {
                self.centre_strike(self.strike_id);
            }
            None
        }
    }

    // A two-head unison often has opposite pans. Preserve the remaining
    // head's stereo power without biasing a saturated chord to one side.
    fn centre_strike(&mut self, strike: u64) {
        for v in &mut self.voices {
            if v.strike_id == strike && v.pan[0] != v.pan[1] {
                let [l, r] = v.pan;
                v.pan = [((l * l + r * r) * 0.5).sqrt(); 2];
            }
        }
    }

    fn start_recording(
        &mut self,
        id: usize,
        key: u8,
        vel: u8,
        channel: u8,
        gain: f32,
        up: bool,
        pan: [f32; 2],
        ratio: f64,
        v: f32,
        rate: f64,
        secondary: bool,
    ) {
        let root = self.keys[key as usize].0;
        let amp = if up {
            0.28 * self.p[5] * self.key_up[key as usize]
        } else if self.piano.active {
            v
        } else {
            v.powf(1.45)
        };
        if amp == 0. {
            return;
        }
        let Some(i) = self.voice_slot(secondary, up) else {
            return;
        };
        let s = &self.samples[id];
        self.voices[i] = Voice {
            strike_id: self.strike_id,
            secondary,
            filter: Default::default(),
            envelope: Default::default(),
            pan,
            lane: 0,
            vib_frames: 0,
            gain,
            channel,
            id,
            key,
            pos: 0.,
            wait: 0,
            wrapped: false,
            ramp: 1.,
            step: rate * ratio / self.sr,
            level: amp,
            fade: 1.,
            decay: 10f32.powf(-s.decay / (20. * self.sr as f32)),
            held: !up,
            pedal: false,
            vel,
            up,
            captured: false,
            damped: false,
            soft: !up && self.mechanics.as_ref().is_some_and(|m| m.soft),
            soft_low: [0.; 2],
            damper: Default::default(),
            lead: Default::default(),
            part: Default::default(),
            release_sample: None,
            companion: None,
            intro_decay: {
                let idx = (1 + root as i32 - key as i32).clamp(0, npno::DECAYS as i32 - 1);
                10f32.powf(-s.ladder[idx as usize] / (20. * self.sr as f32))
            },
        };
    }
    fn off(&mut self, key: u8, channel: u8, pedal_lift: bool) {
        let mut release = None;
        let mut noise = None;
        let mut min_loss = u8::MAX;
        let calibrated = self.piano.active && self.piano.sound.is_some();
        // A sounding key-up take occupies the auxiliary slot that would
        // otherwise truncate the first of two detuned takes.
        let reuse = calibrated
            && self.piano.unison != 0
            && self.voices.iter().any(|v| v.up && v.strength() > 0.);
        for (slot, v) in self.voices.iter_mut().enumerate() {
            if v.strength() > 0.
                && v.key == key
                && v.channel == channel
                // A repeated strike can be held over an older sustained note.
                // Lifting the pedal must only close the released strike.
                && if pedal_lift {
                    !v.held && v.pedal && !self.pedal && !v.captured
                } else {
                    v.held
                }
            {
                let deferred = !v.held && v.pedal;
                v.held = false;
                v.pedal = self.pedal || v.captured;
                if v.wait != 0 && !v.pedal {
                    v.level = 0.;
                    v.companion = None;
                    continue;
                }
                v.damped = self.mechanics.is_some() && !(key > self.damper_top && v.decay < 1.);
                if calibrated {
                    if key <= self.damper_top || v.decay >= 1. {
                        v.damped = true;
                        let (deltas, correction) = v.piano_damp(
                            &self.piano,
                            self.p[2],
                            self.pedal,
                            deferred,
                            self.ch == 2,
                            reuse,
                        );
                        if !v.pedal {
                            if let Some((loss, up)) =
                                v.piano_key_up(self.piano.sound.as_ref().unwrap(), deferred)
                            {
                                if loss < min_loss {
                                    min_loss = loss;
                                    noise = Some((v.vel, v.gain, up, deferred));
                                }
                            }
                        }
                        // Read the meter before applying the stop gain.
                        let dry = v.companion.as_ref().is_none_or(|c| c.dry());
                        let corrected = !deferred
                            && !v.pedal
                            && dry
                            && self.piano.correct_stop(
                                slot,
                                &deltas,
                                &mut self.tone,
                                self.p[3],
                                self.smooth,
                            );
                        v.piano_stop_gain(correction, corrected);
                    }
                    continue;
                }
                if !v.pedal {
                    // Undamped high strings ring on. Prevent infinite holds for
                    // synthetic banks that specify a unity sustain loop.
                    if key > self.damper_top && v.decay < 1. {
                        continue;
                    }
                    if self.synth_adr.is_none() {
                        v.fade = 0.001f32
                            .powf(1. / (self.sr as f32 * (0.055 + 1.35 * self.p[2] * self.p[2])));
                        release = Some((v.vel, v.gain * v.level));
                    }
                }
            }
        }
        if let Some((vel, gain, up, deferred)) = noise {
            let root = self.keys[key as usize].0;
            if let Some(hit) =
                self.piano
                    .release_record(key, up, min_loss, &self.map[3 * root + 2], &self.samples)
            {
                self.piano_noise(key, vel, channel, gain, hit, deferred);
            }
        } else if let Some((vel, gain)) = release {
            self.start(key, vel, true, channel, gain)
        }
    }
    fn event(&mut self, k: i32, val: u8) {
        self.route(k, val, 0, 1.)
    }
    fn route(&mut self, k: i32, val: u8, channel: u8, gain: f32) {
        match k {
            0..=127 if val > 0 => {
                for v in &mut self.voices {
                    if v.key == k as u8 && v.channel == channel && !v.up {
                        if self.piano.active && self.piano.sound.is_some() && self.pedal && v.pedal
                        {
                            continue;
                        }
                        v.held = false;
                        v.captured = false;
                        v.pedal = false;
                        v.damped = false;
                        if v.wait != 0 {
                            v.level = 0.;
                            v.companion = None;
                        }
                        v.fade = 0.997;
                    }
                }
                if gain > 0. {
                    self.start(k as u8, val, false, channel, gain)
                }
            }
            0..=127 => self.off(k as u8, channel, false),
            128 | 130 => {
                let down = val >= 64;
                if k == 128 {
                    let before = self
                        .mechanics
                        .as_ref()
                        .map_or(if self.pedal { 127 } else { 0 }, |m| m.depth);
                    if before.cmp(&64) != val.cmp(&64) && self.piano.active {
                        for v in &mut self.voices {
                            if v.held {
                                if let Some(c) = &mut v.companion {
                                    c.change(&self.piano, v.key, before, val);
                                }
                            }
                        }
                    }
                    if let Some(m) = &mut self.mechanics {
                        m.pedal(val, self.pedal_noise && gain > 0., self.piano.pedal_model);
                    }
                    self.pedal = down;
                } else {
                    if self.sostenuto == down {
                        return;
                    }
                    self.sostenuto = down;
                    for v in &mut self.voices {
                        v.captured = down && v.held && v.strength() > 0.;
                    }
                }
                if !down && !self.pedal {
                    for i in 0..self.voices.len() {
                        let v = self.voices[i];
                        if v.pedal && !v.captured {
                            self.off(v.key, v.channel, true);
                        }
                    }
                }
            }
            _ => {
                self.sostenuto = false;
                self.voices.fill(Voice::default());
                self.strike_id = 0;
                self.pedal = false;
                self.tone = [0.; 2];
                self.piano.reset();
                if let Some(m) = &mut self.mechanics {
                    **m = Default::default();
                }
            }
        }
    }
    #[cfg(test)]
    fn render(&mut self, l: &mut [f32], r: &mut [f32]) {
        self.render_with_vibrato(l, r, None, None, None, None)
    }
    fn render_with_vibrato(
        &mut self,
        l: &mut [f32],
        r: &mut [f32],
        vibrato: Option<&vibrato::Block>,
        filter: Option<artist::filter::Sweep>,
        modulation: Option<(&[f32], &[f32])>,
        helper: Option<&mut artist::VoiceWorker>,
    ) {
        if self.sample_player.is_some() {
            self.render_samples(l, r, vibrato, filter, modulation, helper)
        } else if self.piano.active && self.piano.sound.is_some() {
            self.render_piano(l, r)
        } else {
            self.render_source(l, r, vibrato, filter, modulation, None)
        }
    }
    fn render_source(
        &mut self,
        l: &mut [f32],
        r: &mut [f32],
        vibrato: Option<&vibrato::Block>,
        filter: Option<artist::filter::Sweep>,
        modulation: Option<(&[f32], &[f32])>,
        kernels: Option<&piano_clock::Kernels>,
    ) {
        l.fill(0.);
        r.fill(0.);
        let calibrated = kernels.is_some();
        let sr = if calibrated { piano::FS } else { self.sr } as f32;
        let depth = self
            .mechanics
            .as_ref()
            .map_or(0., |m| m.depth as f32 / 127.);
        // Legacy banks use continuous loss. V6 files have separate
        // half-pedal tables and full-pedal hold.
        let release = 0.055 + 1.35 * self.p[2] * self.p[2];
        let damper = 0.001f32.powf((1. - depth).powi(2) / (sr * release));
        let pole = 1. - (-std::f32::consts::TAU * 1450. / sr).exp();
        let pickup = self.piano.pickup(self.ch, l.len());
        let mut open = 0u128;
        for (slot, v) in self.voices.iter_mut().enumerate() {
            if v.strength() <= 0. {
                continue;
            }
            if v.held || v.pedal {
                open |= 1u128 << v.key;
            }
            let damped = v.damped && !v.captured;
            let fade = if damped && !calibrated {
                damper
            } else {
                v.fade
            };
            let pressure = if !calibrated || !damped || (v.pedal && depth > 64. / 127.) {
                0.
            } else {
                1.
            };
            let skip = usize::from(v.wait).min(l.len());
            v.wait -= skip as u16;
            if let Some(kernel) = kernels {
                let step = v.step * self.pitch_ratio;
                let gain = v.gain / 8192.;
                let mut recent = self.piano.recent.get_mut(slot).filter(|_| v.held);
                let remember = l.len().saturating_sub(piano_clock::RECENT);
                for i in skip..l.len() {
                    if v.strength() < 0.00001 {
                        v.level = 0.;
                        v.companion = None;
                        break;
                    }
                    let pair = v.piano_frame(&self.samples, self.ch, kernel, step, fade, pressure);
                    let [a, b] = if let Some(mixer) = pickup {
                        [mixer.mix(i, pair[0], pair[1]); 2]
                    } else {
                        pair
                    };
                    let pair = [a * gain * v.pan[0], b * gain * v.pan[1]];
                    if i >= remember {
                        if let Some(history) = recent.as_mut() {
                            history.append(pair);
                        }
                    }
                    l[i] += pair[0];
                    r[i] += pair[1];
                }
                continue;
            }
            let s = &self.samples[v.id];
            let mut sweep = filter.map(|p| p.note(v.key, artist::velocity::envelope(v.vel)));
            let velocity_gain = self
                .synth_adr
                .map_or(1., |(_, setting)| artist::velocity::amp(setting, v.vel));
            let ch = s.zone.as_ref().map_or(self.ch, |z| z.channels);
            let once = self.one_shot && s.zone.is_some() && s.end > 0;
            let tail_frames = (0.025 * self.sr * v.step).max(1.);
            for i in skip..l.len() {
                if v.level < 0.00001 {
                    v.level = 0.;
                    break;
                }
                if !once && s.end > 0 && v.pos >= s.end as f64 {
                    v.wrapped = true;
                    v.pos = s.start as f64 + (v.pos - s.end as f64) % (s.end - s.start) as f64;
                }
                let j = v.pos as usize;
                if j >= s.data.len() / ch {
                    v.level = 0.;
                    break;
                }
                let f = (v.pos - j as f64) as f32;
                let next = if !once && j + 1 == s.end {
                    s.start
                } else {
                    (j + 1).min(s.data.len() / ch - 1)
                };
                let read = |c| {
                    let a = s.data[j * ch + c] as f32;
                    a + f * (s.data[next * ch + c] as f32 - a)
                };
                let pair = [read(0), read(ch - 1)];
                let gated = v.held || v.pedal;
                if let Some((params, _)) = &self.synth_adr {
                    // The measured control clock can take several host frames
                    // to reach the first nonzero value. Only retire after release.
                    v.ramp = v.envelope.tick(params, gated);
                    if v.envelope.finished() {
                        v.level = 0.;
                        break;
                    }
                } else {
                    v.ramp = (v.ramp + 1. / (0.002 * sr)).min(1.);
                }
                let tail = if once {
                    ((s.end as f64 - v.pos) / tail_frames).min(1.) as f32
                } else {
                    1.
                };
                let gain = v.gain * tail / s.peak;
                let velocity_gain = velocity_gain * v.level * v.ramp;
                let mut frame = if let Some(mixer) = pickup {
                    let mono = gain * mixer.mix(i, pair[0], pair[1]);
                    [mono * v.pan[0], mono * v.pan[1]]
                } else {
                    [gain * pair[0] * v.pan[0], gain * pair[1] * v.pan[1]]
                };
                if let Some(p) = &mut sweep {
                    v.filter.process(
                        p,
                        gated,
                        modulation.map_or(0., |(_, cut)| cut[i]),
                        velocity_gain,
                        &mut frame,
                    );
                } else {
                    frame[0] *= velocity_gain;
                    frame[1] *= velocity_gain;
                }
                if v.soft {
                    for (s, low) in frame.iter_mut().zip(&mut v.soft_low) {
                        *low += pole * (*s - *low);
                        *s = 0.38 * *s + 0.62 * *low;
                    }
                }
                // Arpeggiator stereo steps select an output per voice.
                // Release tails retain the side chosen at note-on.
                if v.lane != 2 {
                    l[i] += frame[0];
                }
                if v.lane != 1 {
                    r[i] += frame[1];
                }
                v.level *= if s.end > 0 && j >= s.start {
                    v.decay
                } else {
                    v.intro_decay
                };
                v.level *= fade;
                let bend = vibrato.map_or(1., |b| b.ratio(i, &mut v.vib_frames) as f64);
                v.pos += v.step
                    * self.pitch_ratio
                    * bend
                    * modulation.map_or(1., |(p, _)| (p[i] as f64 / 12.).exp2());
            }
        }
        if let Some(kernel) = kernels {
            self.mix_strings(l, r, kernel, if self.sympathetic { open } else { 0 });
        }
        if let Some(m) = &mut self.mechanics {
            m.mix_resonance(
                l,
                r,
                sr,
                if self.sympathetic { open } else { 0 },
                self.acoustic_levels[0],
            );
        }
        if self.piano.active {
            for (x, y) in l.iter_mut().zip(r.iter_mut()) {
                *x = self.piano.filter(*x, 0);
                *y = self.piano.filter(*y, 1);
            }
        }
        // The action is full-band stereo PCM. Only .npno voices and
        // sympathetic resonance need the library's de-emphasis and timbre.
        if let Some(m) = &mut self.mechanics {
            let level = if self.pedal_noise { self.acoustic_levels[1] } else { 0. };
            m.action.mix(l, r, sr, level);
        }
        let b = 1. - (-7500. / sr).exp();
        for (x, y) in l.iter_mut().zip(r) {
            self.smooth += 0.003 * (self.p[0] * 0.54 - self.smooth);
            for (s, low) in [x, y].into_iter().zip(&mut self.tone) {
                *low += b * (*s - *low);
                let out = (*low + (*s - *low) * 2. * self.p[3]) * self.smooth;
                *s = if calibrated {
                    out * piano::TRIM
                } else {
                    out.tanh()
                };
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    // Pack residuals independently, one bit at a time. Compare all widths
    // and orders with the direct predictor, including signed stereo lanes.
    #[test]
    fn piano_block_matches_direct_predictor() {
        fn check<const CH: usize, const ORDER: usize>() {
            for width in 1..=16 {
                let mut src = [0u8; 128];
                let mut history = [[32762, 32764, 32766, 32768]; CH];
                let mut expected = history;
                let mut samples = Vec::new();
                let mut bit = 0;
                for i in 0..25 {
                    for (c, lane) in expected.iter_mut().enumerate() {
                        let r = if (i + c) % 3 == 0 {
                            -1i32
                        } else if width > 1 {
                            1
                        } else {
                            0
                        };
                        for k in 0..width {
                            let byte = (bit / 8) ^ 1;
                            src[byte] |= (((r >> k) & 1) as u8) << (bit % 8);
                            bit += 1;
                        }
                        let [a, b, c, d] = *lane;
                        let x =
                            r + [0, d, 2 * d - c, 3 * (d - c) + b, 4 * (d + b) - 6 * c - a][ORDER];
                        *lane = [b, c, d, x];
                        samples.push(x.clamp(-32768, 32767) as i16);
                    }
                }
                let mut actual = Vec::new();
                piano_block::<CH, ORDER>(&src, width, 25, &mut history, &mut actual).unwrap();
                assert_eq!(actual, samples);
                assert_eq!(history, expected);
            }
        }
        fn channels<const CH: usize>() {
            check::<CH, 0>();
            check::<CH, 1>();
            check::<CH, 2>();
            check::<CH, 3>();
            check::<CH, 4>();
        }
        channels::<1>();
        channels::<2>();
    }

    #[test]
    fn continuous_damping_and_sostenuto() {
        let mut e = Engine::load(include_bytes!(
            "../../../drawbar/crates/drawbar-format/tests/fixtures/demo/drawbar-tine.npno"
        ))
        .unwrap();
        e.mechanics = Some(Box::default());
        e.piano.active = true;
        e.resonance = false;
        e.sr = 48000.;
        let mut run = |value, capture| {
            e.event(129, 0);
            e.event(60, 100);
            if capture {
                e.event(130, 127);
            }
            e.event(128, value);
            e.event(60, 0);
            e.render(&mut [0.; 4800], &mut [0.; 4800]);
            e.voices
                .iter()
                .filter(|v| !v.up)
                .map(|v| v.level)
                .sum::<f32>()
        };
        let levels = [0, 32, 64, 96, 127].map(|x| run(x, false));
        assert!(levels.windows(2).all(|x| x[1] > x[0]), "{levels:?}");
        assert_eq!(run(32, true), levels[4]);
        e.event(130, 0);
        e.event(128, 0);
        e.render(&mut [0.; 4800], &mut [0.; 4800]);
        assert!(e.voices.iter().all(|v| v.up || v.level < levels[4] * 0.25));
    }
    #[test]
    fn pedal_capture() {
        let mut e = Engine::load(include_bytes!(
            "../../../drawbar/crates/drawbar-format/tests/fixtures/demo/drawbar-tine.npno"
        ))
        .unwrap();
        e.event(60, 100);
        e.event(130, 127);
        e.event(62, 100);
        e.event(130, 127);
        e.event(60, 0);
        e.event(62, 0);
        assert!(e
            .voices
            .iter()
            .any(|v| v.key == 60 && v.captured && v.pedal && !v.held));
        assert!(e
            .voices
            .iter()
            .all(|v| v.key != 62 || !v.pedal && !v.captured));
        e.event(128, 127);
        e.event(130, 0);
        assert!(e
            .voices
            .iter()
            .any(|v| v.key == 60 && !v.captured && v.pedal));
        e.event(128, 0);
        assert!(e.voices.iter().all(|v| !v.pedal));
        e.event(60, 100);
        e.event(130, 127);
        e.event(128, 127);
        e.event(60, 0);
        e.event(128, 0);
        assert!(e.voices.iter().any(|v| v.captured && v.pedal));
        e.event(130, 0);
        assert!(e.voices.iter().all(|v| !v.pedal && !v.captured));
        e.event(129, 0);
        assert!(!e.sostenuto && !e.pedal);
    }
    #[test]
    #[ignore = "requires separately supplied instruments in ../test-fixtures"]
    fn artist_piano_unison_tracks_the_adjacent_root_and_releases_both() {
        let bytes = std::fs::read("../test-fixtures/White Grand S 6.3.npno").unwrap();
        let mut e = Engine::load(&bytes).unwrap();
        e.piano.active = true;
        e.piano.unison = 2;
        e.piano.set_rate(e.sr, 1);
        e.event(60, 100);
        let notes: Vec<_> = e.voices.iter().filter(|v| v.held).collect();
        assert_eq!(notes.len(), 2);
        assert_ne!(notes[0].id, notes[1].id);
        assert!(notes[0].pan[0] > notes[0].pan[1] && notes[1].pan[0] < notes[1].pan[1]);
        assert!((notes[0].step * piano::FS / e.keys[60].1 - (2f64 / 1200.).exp2()).abs() < 1e-6);
        e.event(60, 0);
        assert!(e.voices.iter().all(|v| !v.held));
    }

    #[test]
    #[ignore = "requires separately supplied instruments in ../test-fixtures"]
    fn factory() {
        for (file, count) in [
            ("White Grand S 6.3", 485),
            ("White Grand M 6.3", 702),
            ("Electric Grand Gerbstedt 5.3", 74),
            ("", 0),
        ] {
            let mut b = if file.is_empty() {
                include_bytes!(
                    "../../../drawbar/crates/drawbar-format/tests/fixtures/demo/drawbar-tine.npno"
                )
                .to_vec()
            } else {
                std::fs::read(format!("../test-fixtures/{file}.npno")).unwrap()
            };
            let mut e = Engine::load(&b).expect(file);
            if count > 0 {
                assert!(Engine::load(&b[..b.len() - 100]).is_none());
                // Flip just the stored checksum. All stroke data is valid.
                let checksum = if b[4] == 1 { 0x18 } else { b.len() - 1 };
                b[checksum] ^= 1;
                assert!(Engine::load(&b).is_none());
            }
            println!("{file}: {} records", e.samples.len());
            if count > 0 {
                assert_eq!(e.samples.len(), count);
                let digest = e
                    .samples
                    .iter()
                    .flat_map(|s| s.data.iter())
                    .fold(0i32, |acc, &x| acc.wrapping_mul(31).wrapping_add(x as i32));
                println!("Decoded PCM check: {digest}");
                assert_eq!(
                    digest,
                    if count == 702 {
                        1146530282
                    } else if count == 485 {
                        -1681178387
                    } else {
                        -1460412651
                    }
                );
            }
            let mut l = vec![0.; 48000];
            let mut r = l.clone();
            if count == 702 {
                assert_eq!(
                    e.map.iter().skip(1).step_by(3).map(Vec::len).sum::<usize>(),
                    217
                );
                e.event(128, 127);
                e.event(60, 110);
                let pedal_id = e.voices.iter().find(|v| v.held).unwrap().id;
                assert!(e.map[60 * 3 + 1].contains(&pedal_id));
                e.event(129, 0);
                e.resonance = false;
                e.event(128, 127);
                e.event(60, 110);
                assert!(e.map[60 * 3].contains(&e.voices.iter().find(|v| v.held).unwrap().id));
                e.event(129, 0);
            }
            e.event(60, 110);
            println!(
                "centre velocity 110 -> record {}",
                e.voices.iter().find(|v| v.held).unwrap().id
            );
            e.render(&mut l, &mut r);
            assert!(l.iter().any(|x| x.abs() > 0.005));
            e.event(128, 127);
            e.event(60, 0);
            assert!(e.voices.iter().any(|v| v.pedal));
            e.event(128, 0);
            e.render(&mut l, &mut r);
            assert!(l.iter().all(|x| x.is_finite()));
            assert!(!e.voices.iter().any(|v| v.pedal));
            if count == 485 {
                assert!(e.voices.iter().any(|v| v.up));
                assert!(e.damper_top < 108);
                e.event(108, 100);
                e.event(108, 0);
                assert!(e
                    .voices
                    .iter()
                    .any(|v| v.key == 108 && !v.held && v.fade == 1. && v.decay < 1.));
            }
            for n in 21..=108 {
                e.event(n, 100);
            }
            e.render(&mut l[..256], &mut r[..256]);
            assert!(l.iter().all(|v| v.is_finite()));
            e.event(129, 0);
            e.render(&mut l, &mut r);
            assert!(l.iter().all(|v| *v == 0.));
        }
    }
}
