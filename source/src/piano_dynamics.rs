//! Per-instrument strike and damper parameters, checked by piano_arm_lab.py.
//! Native note / release control intervals are two sample-DSP frames.
use super::Piano;
use crate::{npno, Sample};

#[path = "piano_resonance.rs"]
pub(crate) mod resonance;

#[cfg(test)]
#[path = "../piano_probe.rs"]
mod probe;

pub(crate) const FS: f64 = 43402.34375;
const Q: f64 = 8388608.;
pub(crate) struct Tables {
    resonance: Option<resonance::Tables>,
    touch: [[u8; 128]; 3],
    release: [f64; 101],
    shape: [[f64; 2]; 50],
    velocity: [u8; 128],
    blend: [u32; 101],
    gain: Vec<i32>,
    pub(super) filters: Vec<[[f64; 5]; 11]>,
    pub(super) emphasis: [[f64; 5]; 3],
}

impl Tables {
    /// Only read the verified CODE segment from the user's v1.68 package.
    /// No binary tables are shipped. Reject unexpected layouts in isolation.
    pub(crate) fn read(code: &[u8]) -> Option<Self> {
        let q = |offset: usize| {
            let word = code.get(offset..offset + 4)?.try_into().ok()?;
            Some(i32::from_le_bytes(word) as f64 / Q)
        };
        let mut touch = [[0; 128]; 3];
        let mut velocity = [0; 128];
        for (i, row) in touch.iter_mut().enumerate() {
            let base = 0x2bc9a8 + 4 * i;
            let curve = u32::from_le_bytes(code.get(base..base + 4)?.try_into().ok()?);
            if curve != [10, 11, 13][i] {
                return None;
            }
            let start = 0x535204 + (curve as usize - 10) * 1024;
            for (v, item) in row.iter_mut().enumerate() {
                let b = 0x2b3aa8 + v * 2;
                let slot = u16::from_le_bytes(code.get(b..b + 2)?.try_into().ok()?) as usize;
                if slot >= 1024 {
                    return None;
                }
                velocity[v] = (slot >> 3) as u8;
                *item = *code.get(start + slot)?;
            }
            if row[1] != 200 || row[127] != 0 || !row[1..].windows(2).all(|a| a[0] >= a[1]) {
                return None;
            }
        }
        let mut release = [0.; 101];
        for (k, v) in release.iter_mut().enumerate() {
            *v = -q(0x52bc68 + 4 * k)?;
            if !(0.8..1.).contains(v) {
                return None;
            }
        }
        if !release.windows(2).all(|v| v[1] >= v[0]) {
            return None;
        }
        let mut shape = [[0.; 2]; 50];
        for (k, pair) in shape.iter_mut().enumerate() {
            let a = q(0x2ae4bc + 4 * k)?;
            let b = -q(0x2ae584 + 4 * k)?;
            if !(1.0..1.3).contains(&a) || !(-0.3..0.).contains(&b) || a + b >= 1. {
                return None;
            }
            *pair = [a, b];
        }
        // The three consecutive tables have one row per mode. The first
        // uses the internal key velocity, the other two the physical note.
        let gain = code
            .get(0x2a20fc..0x2a62fc)?
            .chunks_exact(4)
            .map(|x| i32::from_le_bytes(x.try_into().unwrap()))
            .collect::<Vec<_>>();
        if gain.iter().any(|n| n.unsigned_abs() > 1 << 20) {
            return None;
        }
        let mut blend = [0; 101];
        for (i, value) in blend.iter_mut().enumerate() {
            let at = 0x2a633c + 4 * i;
            *value = u32::from_le_bytes(code.get(at..at + 4)?.try_into().ok()?);
        }
        if blend[0] != 0 || blend[100] != UNITY || blend.windows(2).any(|v| v[0] > v[1]) {
            return None;
        }
        let sections = |offset: usize| -> Option<[f64; 5]> {
            let mut words = [0.; 5];
            for (i, word) in words.iter_mut().enumerate() {
                let at = offset + 4 * i;
                *word = f32::from_le_bytes(code.get(at..at + 4)?.try_into().ok()?) as f64;
                if !word.is_finite() || word.abs() > 24. {
                    return None;
                }
            }
            // Schur stability conditions for 1 - a1/z - a2/z^2.
            (words[4].abs() < 1. && words[2].abs() < 1. - words[4]).then_some(words)
        };
        let mut emphasis = [[0.; 5]; 3];
        for (i, row) in emphasis.iter_mut().enumerate() {
            *row = sections(0x2ae470 + 20 * i)?;
            if (row[0] + row[2] - 1.).abs() > 0.00001
                || row[1] != 0.
                || row[3] != 0.
                || row[4] != 0.
            {
                return None;
            }
        }
        let mut filters = vec![[[0.; 5]; 11]; 27];
        for (i, row) in filters.iter_mut().enumerate() {
            for (j, section) in row.iter_mut().enumerate() {
                *section = sections(0x2aebb8 + i * 220 + j * 20)?;
            }
        }
        Some(Self {
            resonance: resonance::Tables::read(code),
            touch,
            release,
            shape,
            velocity,
            blend,
            gain,
            filters,
            emphasis,
        })
    }
    pub(super) fn timbre(&self, mode: u8, key: u8, velocity: Option<f32>) -> f32 {
        if !(16..=26).contains(&mode) {
            return 1.;
        }
        let base = (mode - 16) as usize * 128;
        let row = base + key as usize;
        // Note-off writes use the middle velocity slot, including when
        // the original strike had a very different velocity.
        let slot = velocity.map_or(64, |v| {
            self.velocity[v.round().clamp(1., 127.) as usize] as usize
        });
        let s = self.gain[base + slot] as i64;
        let n = ((s * self.gain[row + 1408] as i64 + self.gain[row + 2816] as i64) * 10) >> 16;
        let fixed = (level(n.clamp(0, 1440) as i32) * Q as f32) as u32;
        let bits = if velocity.is_some() { 4 } else { 2 };
        ((fixed >> bits) << bits) as f32 / Q as f32
    }
}

struct Key {
    pitch: i8,
    trim: i32,
    noise: [i8; 2],
    time: u8,
    blend: usize,
}

struct Record {
    trim: i16,
    damper: u8,
    time: [u8; 2],
    pages: std::ops::Range<usize>,
}

struct MeterPage {
    end: u32,
    peak: u32,
}

pub(crate) struct Sound {
    resonance_db: i8,
    undamped: u8,
    keys: [Key; 128],
    records: Vec<Record>,
    pages: Vec<MeterPage>,
    kind: u8,
    soft: bool,
    pub(crate) strings: bool,
}

impl Sound {
    pub(crate) fn read(bytes: &[u8], lib: &npno::Library) -> Option<Self> {
        let body = bytes.get(if bytes[4] == 0 { 24 } else { 44 }..)?;
        if lib.version() != npno::Version::V6
            || body.get(..4)? != b"CNSP"
            || body.len() < 0x732
            || !matches!(body[0x18],1..=7 | 14..=16)
            || body[0x49c] > 2
        {
            return None;
        }
        // Build interpolation rows while decoding, never on note-on.
        crate::piano_clock::prepare();
        let keys = std::array::from_fn(|k| Key {
            pitch: body[0x18c + k] as i8,
            trim: body[0x10c + k] as i8 as i32 + body[0x38c + k] as i8 as i32 + lib.gain() as i32,
            noise: [body[0x28c + k] as i8, body[0x5a2 + k] as i8],
            time: body[0x20c + k],
            blend: body[0x49d + k].min(100) as usize,
        });
        // The upper byte of each compressed page describes its level.
        // Retain the small index, not the original file. A key-up can
        // then read the meter without rescanning audio or allocating.
        let block = lib.block_bytes();
        let channels = lib.channels() as usize;
        let scale: [u32; 256] = std::array::from_fn(|i| {
            (2147483648. * 10f64.powf(-(i as f64) / 20.)).min(2147483647.) as u32
        });
        let mut pages = Vec::new();
        pages.try_reserve_exact(body.len() / block).ok()?;
        let records = lib
            .strokes()
            .iter()
            .filter(|s| s.bank().is_some())
            .map(|s| {
                let row = s.record();
                let first = pages.len();
                let mut end = 0u32;
                for bytes in s.audio().chunks_exact(block) {
                    let width = bytes[1] & 31;
                    if !(1..=16).contains(&width) {
                        return None;
                    }
                    let count = npno::codec::block_frames(width, block, channels)
                        .checked_sub(npno::codec::OVERLAP)?;
                    end = end.checked_add(u32::try_from(count).ok()?)?;
                    pages.push(MeterPage {
                        end,
                        peak: scale[bytes[0] as usize],
                    });
                }
                if first == pages.len() {
                    return None;
                }
                Some(Record {
                    trim: s.trim(),
                    damper: row[0x33],
                    time: [row[0x72], row[0x73]],
                    pages: first..pages.len(),
                })
            })
            .collect::<Option<Vec<_>>>()?;
        Some(Self {
            resonance_db: body[0x5a1] as i8,
            undamped: body[0x40d],
            keys,
            records,
            pages,
            kind: body[0x49c],
            soft: body[0x410] == 1,
            strings: body[0x51f] != 0,
        })
    }
    pub(crate) fn meter(&self, id: usize, position: f64, level: f32) -> u8 {
        let pages = &self.pages[self.records[id].pages.clone()];
        // The decoder keeps a page's meter during its overlap. At a
        // boundary the next page's scale is not yet audible.
        let cursor = (position as u32).saturating_sub(npno::codec::OVERLAP as u32);
        let index = pages.partition_point(|p| p.end <= cursor);
        let page = &pages[index.min(pages.len() - 1)];
        meter_loss(level, page.peak)
    }
    pub(crate) fn sample_rate(&self, key: usize, root: usize) -> f64 {
        self.detuned(key, root, key, 0)
    }
    pub(crate) fn detuned(&self, key: usize, root: usize, tuning: usize, cents: i32) -> f64 {
        // Whole-cent note-on positions on the measured playback clock.
        let cents = (key as i32 - root as i32) * 100 + self.keys[tuning].pitch as i32 - 373 + cents;
        let down = (-cents).max(0);
        let fraction = ((-(down % 1200) as f64 / 1200.).exp2() * 16777216.).round() as u32;
        FS * f64::from((fraction >> (down / 1200)).min(0xffffff)) / 16777216.
    }
}

// The voice meter multiplies the weighted envelope (quarter scale)
// by the page peak in Q31. It quantizes the leading six significant
// bits, so rounding a floating point log10 gives different boundaries.
fn meter_loss(level: f32, peak: u32) -> u8 {
    let raw = (level as f64 * 536870912.).round() as u32;
    let r = ((u64::from(raw) * u64::from(peak)) >> 47) << 2;
    let n = u64::BITS - r.leading_zeros();
    let v = (r << 6) >> n;
    let fraction = [36, 40, 45, 51, 57].partition_point(|&t| t <= v);
    (6 * (16 - n as i32) - fraction as i32).clamp(1, 96) as u8
}

#[test]
fn page_meter_handles_silence_and_six_bit_thresholds() {
    assert_eq!(meter_loss(0., 0x7fff_ffff), 96);
    assert_eq!(meter_loss(2., 0), 96);
    assert_eq!(meter_loss(4., 0x7fff_ffff), 1);
    let peak = 1 << 30;
    for (i, db) in [
        (32, 18),
        (35, 18),
        (36, 17),
        (40, 16),
        (45, 15),
        (51, 14),
        (57, 13),
        (64, 12),
    ] {
        assert_eq!(meter_loss(i as f32 / 128., peak), db);
        assert_eq!(meter_loss(i as f32 / 256., peak), db + 6);
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Pedals {
    pub depth: u8,
    pub soft: bool,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Release {
    start: u16,
    offset: i16,
    compensation: i16,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Note {
    pub id: usize,
    pub level: f32,
    pub release: Option<Release>,
    pub companion: Option<Companion>,
}

#[derive(Clone, Copy)]
pub(crate) struct Companion {
    pub id: usize,
    pub level: f32,
    pub release: Option<Release>,
    pub bank: bool,
}

// The SMP uses one quarter of Q23 full scale for a nominal strike.
const UNITY: u32 = 1 << 21;
const HALF: u32 = 200_000;

pub(crate) fn initial_mix(pedal: u8, bank: bool) -> [f32; 2] {
    match pedal {
        64 => [1., HALF as f32 / UNITY as f32],
        65.. if bank => [0., 1.],
        _ => [1., 0.],
    }
}

impl Piano {
    // A held key retains its two original recordings. The post-strike
    // balance and the two rising slopes are different from initial_mix.
    pub(crate) fn pedal_weights(
        &self,
        key: u8,
        bank: bool,
        before: u8,
        after: u8,
    ) -> [[f32; 2]; 2] {
        let limits = match after {
            64 => [UNITY, HALF],
            65.. if bank => {
                let i = self.sound.as_ref().unwrap().keys[key as usize].blend;
                [100 - i, i].map(|k| {
                    let n = if let Some(t) = &self.tables {
                        t.blend[k]
                    } else {
                        const G: [f32; 11] = [
                            0., 0.10522, 0.22129, 0.34697, 0.47736, 0.60355, 0.71602, 0.80957,
                            0.88507, 0.94694, 1.,
                        ];
                        let a = G[k / 10];
                        let b = G[(k / 10 + 1).min(10)];
                        ((a + (b - a) * (k % 10) as f32 * 0.1) * UNITY as f32).round() as u32
                    };
                    n & !3
                })
            }
            _ => [UNITY, 0],
        };
        // 177 nonzero rising words bound the effective divisor to
        // (11019.49, 11024.60]. Falling pedal travel gives a wider interval.
        let ticks = if after > before { 11024 } else { 7875 };
        limits.map(|n| {
            [
                n as f32 / UNITY as f32,
                (n / ticks) as f32 / (2 * UNITY) as f32,
            ]
        })
    }
}
fn level(loss: i32) -> f32 {
    let n = loss.clamp(0, 1440);
    let base = (Q * (-f64::from(n % 60) / 60.).exp2()).round() as u32;
    (base >> (n / 60)).min(0x7fffff) as f32 / Q as f32
}

fn select(samples: &[Sample], region: &[usize], index: u16) -> Option<usize> {
    region
        .iter()
        .rev()
        .copied()
        .find(|&id| samples[id].threshold <= index)
        .or_else(|| region.first().copied())
}

impl Piano {
    pub(crate) fn unison_cents(&self, key: u8) -> u8 {
        match (self.unison, key) {
            (3, 0..=32) => 5,
            (3, 33..=50) => 4,
            (amount, _) => amount,
        }
    }

    pub(crate) fn position(&self, vel: f32) -> u16 {
        let Some(tables) = self.tables.as_ref() else {
            return self.touch_position(vel);
        };
        let row = &tables.touch[self.touch.min(2) as usize];
        let k = vel.floor() as usize;
        let a = row[k] as f32;
        let b = row[(k + 1).min(127)] as f32;
        (a + (b - a) * vel.fract()).round() as u16
    }
    pub(crate) fn note(
        &self,
        key: u8,
        vel: u8,
        sensitivity: f32,
        string_res: bool,
        pedals: Pedals,
        groups: &[Vec<usize>],
        samples: &[Sample],
    ) -> Option<Note> {
        let file = self.sound.as_ref()?;
        let info = &file.keys[key as usize];
        let velocity = Self::velocity(vel, sensitivity);
        let t = self.position(velocity);
        // CC67 is latched on the strike. It moves the recording selector
        // but leaves the touch coordinate and release noise curve intact.
        let soft = if pedals.soft { 20 } else { 0 };
        let position = if self.mode == 25 {
            t + 40u16.saturating_sub(t >> 1)
        } else {
            t
        };
        let choice = soft + position;
        let dual = matches!(self.class, 1..=3 | 5 | 6);
        let bank = dual && string_res && !groups[1].is_empty();
        // With a fully depressed pedal the down bank is selected first.
        // Its linkage byte gives the dry take's position, not vice versa.
        let down = bank && pedals.depth > 64;
        let first = select(samples, &groups[down as usize], choice)?;
        let linked = if bank && pedals.depth != 64 {
            file.records[first].damper as u16
        } else {
            (choice + 20).min(249)
        };
        let id = if down {
            select(samples, &groups[0], linked)?
        } else {
            first
        };
        // Compression is applied to amplitude after record selection.
        let loss = |n: i32| 5 * n + (((109 - 19 * n) * t as i32) >> 7);
        let depth = loss(if self.class == 7 {
            0
        } else {
            self.comp.min(3) as i32
        });
        let atten = (depth + i32::from(soft)) / if self.class == 7 { 4 } else { 1 };
        let color = self.tables.as_ref().map_or_else(
            || 10f32.powf(self.trim_db(key, velocity) / 20.),
            |tables| tables.timbre(self.mode, key, Some(velocity)),
        );
        let gain =
            |i: usize| level(60 + file.records[i].trim as i32 + 2 * atten - info.trim) * color;
        let release = |first: usize, pos: u16| {
            Some(Release {
                start: pos.max(samples[first].layer as u16),
                offset: (depth - i32::from(position)) as i16,
                compensation: ((depth - loss(0)) / 2) as i16,
            })
        };
        let mut note = Note {
            id,
            level: gain(id),
            release: release(id, if down { linked } else { choice }),
            companion: None,
        };
        if dual {
            let other = if down {
                first
            } else {
                select(samples, &groups[bank as usize], linked)?
            };
            note.companion = Some(Companion {
                id: other,
                level: gain(other),
                bank,
                release: release(other, if down { choice } else { linked }),
            });
        }
        Some(note)
    }

    // Select exactly one key-up take, using the loudest sounding voice.
    // The strike stores the two compression offsets. The loudness and
    // current release settings are sampled only when the damper closes.
    pub(crate) fn release_record(
        &self,
        key: u8,
        state: Release,
        db: u8,
        region: &[usize],
        samples: &[Sample],
    ) -> Option<(usize, f32)> {
        let file = self.sound.as_ref()?;
        let info = &file.keys[key as usize];
        // Harpsichord uses a release-velocity fallback below -42 dB.
        // A zero-velocity MIDI release maps to the softest of its three levels.
        let loss = if self.class == 7 && db > 42 {
            270
        } else {
            5 * i32::from(db)
        };
        let start = state.start;
        let scaled = loss - (60 - info.trim) / 2;
        let up = if self.class == 7 {
            select(samples, region, scaled.clamp(0, 249) as u16)?
        } else {
            let first = select(samples, region, start)?;
            let offset = (scaled - i32::from(state.offset)).clamp(0, 249);
            let delta = (offset - i32::from(file.records[first].damper)).max(0);
            let mut probe = (start + delta as u16).min(249);
            loop {
                let i = select(samples, region, probe)?;
                if probe >= 249 || u16::from(samples[i].layer) >= start {
                    break i;
                }
                probe = (probe + 5).min(249);
            }
        };
        let trim = info.noise[(self.soft_release && file.soft) as usize];
        let diff = (loss - i32::from(state.compensation)).max(0);
        let gain = level(i32::from(file.records[up].trim) + 2 * (diff - i32::from(trim)));
        let color = self
            .tables
            .as_ref()
            .map_or(1., |t| t.timbre(self.mode, key, None));
        Some((up, gain * color))
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) enum Damping {
    #[default]
    Free,
    Exponential(f32),
    Ramp {
        remaining: f32,
    },
    Shape {
        a: f64,
        b: f64,
        coefficient: f64,
        phase: f64,
        step: f64,
    },
}

impl Damping {
    #[inline]
    pub(crate) fn advance(&mut self, amount: f32) -> f32 {
        if amount <= 0. {
            return 1.;
        }
        match self {
            Self::Free => 1.,
            Self::Exponential(factor) => 1. - (1. - *factor) * amount,
            Self::Ramp { remaining } => {
                let old = *remaining;
                *remaining = (*remaining - amount).max(0.);
                *remaining / old.max(0.00001)
            }
            Self::Shape {
                a,
                b,
                coefficient,
                phase,
                step,
            } => {
                *phase += *step * amount as f64;
                let mut factor = 1.;
                while *phase >= 1. {
                    *phase -= 1.;
                    *coefficient = (*a * *coefficient + *b).clamp(0., 1.);
                    factor *= *coefficient;
                }
                factor as f32
            }
        }
    }
}

impl Piano {
    pub(crate) fn quick_damper(&self) -> Damping {
        // Fast all-off of an auxiliary take when a sustained key closes.
        Damping::Exponential(
            self.tables
                .as_ref()
                .map_or(0.979331374, |t| t.release[20])
                .sqrt() as f32,
        )
    }

    pub(crate) fn release(
        &self,
        key: u8,
        id: usize,
        rate: f64,
        time: f32,
        half: bool,
        companion: bool,
    ) -> Damping {
        let Some(file) = &self.sound else {
            return Damping::Free;
        };
        let key_code = file.keys[key as usize].time;
        let soft = self.soft_release && file.soft;
        let two = matches!(self.class, 1..=3 | 5 | 6);
        // Keep the nominal f32 setting at exactly one tick every two frames.
        let speed = FS * 0.5 / rate * 2f64.powf(f64::from(0.4_f32 - time) * 4.);
        let code = if half {
            if self.class == 4 {
                return Damping::Free;
            }
            key_code.saturating_add(if companion {
                28
            } else if two {
                15
            } else {
                0
            })
        } else if file.kind == 2 && key_code < 50 {
            if let Some(tables) = &self.tables {
                let [a, b] = tables.shape[key_code as usize];
                return Damping::Shape {
                    a,
                    b,
                    coefficient: 1.,
                    phase: 0.,
                    step: speed,
                };
            }
            key_code
        } else if file.kind == 1 && !soft {
            let ticks = (10. * 10f64.powf(key_code.min(100) as f64 / 20.)).round();
            let updates = (ticks * 2.205).floor();
            return Damping::Ramp {
                remaining: (updates / speed) as f32,
            };
        } else if (two && file.soft) || soft {
            file.records[id].time[soft as usize]
        } else {
            key_code
        }
        .min(100);
        let factor = if let Some(tables) = &self.tables {
            tables.release[code as usize]
        } else {
            let tau = 0.044 * ((code as f64 - 46.) / 6.).exp2();
            (-2. / (FS * tau.min(21.475))).exp()
        };
        Damping::Exponential(factor.powf(speed) as f32)
    }
}
