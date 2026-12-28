//! Vox combi organ. A single continuously running bank feeds two output taps.
//! Key contacts operate on shared rows, not on per-note envelopes.
use super::{
    registration::fold,
    wheels::{checked, pedal, word, Mono, CLOCK},
    Registration,
};
use std::array::from_fn;

const Q: f32 = 8388608.;
const OSC: usize = 84;
const SINES: usize = 36;
const ROWS: usize = 96;
const STOPS: [(usize, i32); 13] = [
    (0, 0),
    (1, 12),
    (4, 19),
    (2, 24),
    (5, 31),
    (3, 36),
    (5, 36),
    (4, 40),
    (6, 43),
    (5, 48),
    (6, 48),
    (6, 52),
    (6, 60),
];

pub(super) struct Tables {
    levels: [i32; 9],
    mix: [[f32; 2]; 9],
    start: [u32; OSC],
    rate: [u32; OSC],
    slope: [f32; OSC],
    pole: [[f32; 3]; OSC],
    shape: [f32; 1025],
    high: [u32; SINES],
    trim: [f32; SINES],
    ratio: [u32; SINES],
    scale: u32,
    poly: [f32; 4],
    filter: [[f32; 4]; 3],
}

impl Tables {
    pub(super) fn read(code: &[u8], shift: usize) -> Option<Self> {
        let hi = if shift == 0 { 0 } else { 0x3a0 };
        let get = |a: usize, n, tag| checked(code, a + hi, n, tag);
        let levels = get(0x443d6c, 36, 0x3e45ffdb)?;
        let start = get(0x4904c0, 336, 0x3f040b7c)?;
        let rate = get(0x48e344, 336, 0x4c858953)?;
        let slope = get(0x47b928, 336, 0x0ef1e18c)?;
        let pole = get(0x47ba9c, 1008, 0x943274ad)?;
        let shape = get(0x48e4b8, 4100, 0x0d596487)?;
        let high = get(0x4906c4, 144, 0xa225b90d)?;
        let trim = get(0x490754, 144, 0x37f0ee9d)?;
        let ratio = get(0x490a9c, 144, 0x48a80063)?;
        let poly = get(0x490b34, 48, 0x42a72751)?;
        let base = get(0x4907e4, 8, 0x187c5f51)?;
        let filter = [
            get(0x490b74, 16, 0x9fb99514)?,
            get(0x490bf4, 16, 0x2b99a664)?,
            get(0x490c74, 16, 0x5fb4f3bb)?,
        ];
        // The last drawbar selects nine pairs of Q23 gain targets. Values
        // for the two paths change at different points along its travel.
        let tone = checked(
            code,
            if shift == 0 { 0x22938c } else { 0x22970c },
            52,
            0x02a5f7f3,
        )?;
        let float = |raw: &[u8], index| f32::from_bits(word(raw, index));
        let mix = from_fn(|k| {
            let smooth = match k {
                0 | 1 => 1.,
                8 => 0.,
                _ => word(tone, 17 - 2 * k.max(4)) as f32 / Q,
            };
            let bright = match k {
                0 => 0.,
                1..=3 => float(tone, 13 - k),
                8 => float(tone, 0),
                _ => float(tone, 2),
            };
            [smooth, (bright * Q).trunc() / Q]
        });
        Some(Self {
            levels: from_fn(|i| word(levels, i) as i32),
            mix,
            start: from_fn(|i| word(start, i)),
            rate: from_fn(|i| word(rate, i)),
            slope: from_fn(|i| float(slope, i)),
            pole: from_fn(|i| from_fn(|j| float(pole, 12 * (i / 4) + 4 * j + i % 4))),
            shape: from_fn(|i| float(shape, i)),
            high: from_fn(|i| word(high, i)),
            trim: from_fn(|i| float(trim, i)),
            ratio: from_fn(|i| word(ratio, i)),
            scale: word(base, 0),
            poly: from_fn(|i| float(poly, 4 + 2 * i)),
            filter: filter.map(|raw| from_fn(|i| float(raw, i))),
        })
    }
}

// One key can revisit a row up to eight times through octave foldback.
// Each visit carries a cumulative level. The next key touching this row
// supersedes queued writes, preserving an inline write from this chord.
#[derive(Default, Clone, Copy)]
struct Sequence {
    level: [i32; 9],
    due: [u16; 9],
    immediate: Option<u64>,
    len: usize,
}

#[derive(Clone)]
struct Keys {
    frame: u64,
    pending: u128,
    cursor: [u8; ROWS],
    rows: [i32; ROWS],
}
impl Default for Keys {
    fn default() -> Self {
        Self {
            frame: 0,
            pending: 0,
            cursor: [0; ROWS],
            rows: [0; ROWS],
        }
    }
}
impl Keys {
    fn tick(&mut self, events: &[Sequence; ROWS]) {
        let mut remaining = self.pending;
        while remaining != 0 {
            let i = remaining.trailing_zeros() as usize;
            remaining &= remaining - 1;
            let seq = &events[i];
            let mut cursor = self.cursor[i] as usize;
            while cursor < seq.len && seq.due[cursor] == self.frame as u16 {
                self.rows[i] = seq.level[cursor];
                cursor += 1;
            }
            self.cursor[i] = cursor as u8;
            if cursor == seq.len {
                self.pending &= !(1u128 << i);
            }
        }
        self.frame += 1;
    }
}

struct Router {
    held: u128,
    users: [[u8; ROWS]; 13],
    target: [i32; ROWS],
    events: [Sequence; ROWS],
}
impl Default for Router {
    fn default() -> Self {
        Self {
            held: 0,
            users: [[0; ROWS]; 13],
            target: [0; ROWS],
            events: [Sequence::default(); ROWS],
        }
    }
}

impl Router {
    fn event(&mut self, keys: &mut Keys, levels: &[i32; 7], key: usize, down: bool) {
        if (self.held & (1u128 << key) != 0) == down {
            return;
        }
        self.held ^= 1u128 << key;
        let mut rows = [0; 13];
        let mut n = 0usize;
        let mut touched = 0u128;
        let mut next = [0usize; ROWS];
        for (idx, (rank, offset)) in STOPS.iter().copied().enumerate() {
            let level = levels[rank];
            if level == 0 {
                continue;
            }
            let i = fold(key as i32 + offset - 36, 0, 95);
            let count = &mut self.users[idx][i];
            // At either keyboard extreme two octaves can hit the same
            // divider of the same stop. Only its outer edges are audible.
            if down {
                *count += 1;
                if *count != 1 {
                    continue;
                }
                self.target[i] += level;
            } else {
                *count -= 1;
                if *count != 0 {
                    continue;
                }
                self.target[i] -= level;
            }
            let seq = &mut self.events[i];
            let bit = 1u128 << i;
            if touched & bit == 0 {
                touched |= bit;
                keys.cursor[i] = 0;
                seq.len = usize::from(keys.pending & bit != 0 && seq.immediate == Some(keys.frame));
                next[i] = seq.len;
            }
            seq.level[seq.len] = self.target[i];
            seq.len += 1;
            rows[n] = i;
            n += 1;
        }
        if n == 0 {
            return;
        }
        keys.pending |= touched;
        // Two independent polls. Convert to native sample pairs only
        // after the first MIDI tick and the subsequent drain are known.
        let now = (keys.frame as f64 * 24000. / CLOCK).round() as u64;
        let first = 4 - (now + 1) % 4;
        let drain = first + (47 - (now + first) % 30) % 30;
        let turn = key & ((1 << n.ilog2()) - 1);
        rows[..n].rotate_right(turn);
        if !down {
            rows[..n].reverse();
        }
        for (p, &i) in rows[..n].iter().enumerate() {
            let group = p.saturating_sub(if n <= 8 { 2 } else { 3 }).min(5);
            let ticks = if p == 0 {
                first
            } else {
                drain + 30 * group as u64
            };
            let delay = (ticks as f64 * CLOCK / 48000.).round() as u16 * 2;
            if p == 0 {
                self.events[i].immediate = Some(keys.frame);
            }
            self.events[i].due[next[i]] = (keys.frame as u16).wrapping_add(delay);
            next[i] += 1;
        }
    }
    fn update(
        &mut self,
        keys: &mut Keys,
        levels: &[i32; 7],
        held: &[u16; 128],
        changes: &super::KeyChanges,
        edited: bool,
    ) {
        if edited {
            // Recompute the full active registration, including any rows
            // whose previous release was still queued when the edit arrived.
            let mut mask = self.held;
            self.held = 0;
            self.users.fill([0; ROWS]);
            keys.pending = 0;
            self.target.fill(0);
            while mask != 0 {
                let key = mask.trailing_zeros() as usize;
                mask &= mask - 1;
                self.event(keys, levels, key, true);
            }
            keys.pending = 0;
            keys.rows = self.target;
        }
        for (key, down) in changes.changes() {
            self.event(keys, levels, key, down);
        }
        // Held masks cover a model switch or an edge buffer overflow.
        for (key, &mask) in held.iter().enumerate() {
            if (self.held & (1u128 << key) != 0) != (mask != 0) {
                self.event(keys, levels, key, mask != 0);
            }
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Pole {
    x: f32,
    y: f32,
}
impl Pole {
    fn apply(&mut self, x: f32, c: [f32; 4]) -> f32 {
        self.y = (x * c[2] + self.y * c[0]) + (self.x * c[1] + x * c[3]);
        self.x = x;
        self.y
    }
}
#[derive(Clone)]
struct Generator {
    keys: Keys,
    phase: [u32; OSC],
    high: [u32; SINES],
    lfo: u32,
    pole: [Pole; OSC],
    out: [Pole; 3],
    gains: [f32; 2],
    scale: u32,
}
impl Default for Generator {
    fn default() -> Self {
        Self {
            keys: Keys::default(),
            phase: [0; OSC],
            high: [0; SINES],
            lfo: 1 << 31,
            pole: [Pole::default(); OSC],
            out: [Pole::default(); 3],
            gains: [0.; 2],
            scale: 0,
        }
    }
}

fn modulation(phase: u32, depth: i32, bend: i32) -> i32 {
    let triangle = ((unit(phase).abs() - 0.5) * 4.).clamp(-1., 1.);
    let shaped = (triangle - 0.08).clamp(-0.91, 0.91) + 0.08;
    ((shaped * 2147483648.) as i64 * depth as i64 >> 31) as i32 + bend
}
fn unit(phase: u32) -> f32 {
    phase as i32 as f32 / 2147483648.
}

impl Generator {
    fn sample(
        &mut self,
        t: &Tables,
        events: &[Sequence; ROWS],
        mix: [f32; 2],
        depth: i32,
        bend: i32,
    ) -> f32 {
        const LFO: u32 = 0x905a3;
        self.keys.tick(events);
        self.lfo = self.lfo.wrapping_add(LFO);
        let ratio = modulation(self.lfo, depth, bend);
        let step = 0x40000000 + (ratio >> 1);
        let mut lanes = [0.; 4];
        for i in 0..OSC {
            let advance = (step as u64 * t.rate[i] as u64 + (1 << 30)) >> 31;
            self.phase[i] = self.phase[i].wrapping_add(advance as u32);
            let ph = unit(self.phase[i]);
            let x = ((ph.abs() - 0.5) * t.slope[i]).clamp(-1., 1.);
            let index = 512 + (x * 512.).round_ties_even() as i32;
            let mut value = t.shape[index as usize];
            if (12..48).contains(&i) && value < 0. {
                value *= 0.9 + 0.2 * ph;
            }
            let p = &mut self.pole[i];
            let [a, b, c] = t.pole[i];
            p.y = (p.x * a + value * b) + p.y * c;
            p.x = value;
            lanes[i % 4] += p.y * self.keys.rows[i] as f32;
        }
        // The high register uses a separate oscillator bank. Its rate
        // is latched from the second frame of each native stereo pair.
        if self.keys.frame & 1 == 1 {
            let target = modulation(self.lfo.wrapping_add(LFO), depth, bend);
            self.scale = t
                .scale
                .wrapping_add(((target as i64 * t.scale as i64) >> 31) as u32);
        }
        let [a, b, c, d] = t.poly;
        let mut high = [0.; 12];
        for i in 0..SINES {
            let rounding = if i < 4 { 0 } else { 1 << 30 };
            let delta = (self.scale as u64 * t.ratio[i] as u64 + rounding) >> 31;
            self.high[i] = self.high[i].wrapping_add(delta as u32);
            let x = unit(self.high[i]).abs() * 2. - 1.;
            let xx = x * x;
            let y = x * t.trim[i] * (((a * xx + b) * xx + c) * xx + d);
            let bucket = if i < 24 { i % 12 } else { (i - 24) % 8 };
            high[bucket] += y;
        }
        for i in 0..12 {
            lanes[i % 4] += high[i] * self.keys.rows[i + OSC] as f32;
        }
        let total = (lanes[0] + lanes[2]) + (lanes[1] + lanes[3]);
        let raw = self.out[0].apply(total / Q, t.filter[0]);
        let mid = self.out[1].apply(raw, t.filter[1]);
        let smooth = self.out[2].apply(mid, t.filter[2]);
        for (g, target) in self.gains.iter_mut().zip(mix) {
            *g += 0.001 * (target - *g);
        }
        (self.gains[0] * smooth + self.gains[1] * raw) * f32::from_bits(0x3db8793e)
    }
}

#[derive(Default)]
pub(super) struct Engine {
    g: Generator,
    router: Router,
    output: Mono,
    stops: Option<[usize; 7]>,
}

impl Engine {
    pub(super) fn render(
        &mut self,
        t: &Tables,
        reg: Registration,
        bars: [usize; 9],
        held: &[u16; 128],
        changes: &super::KeyChanges,
        swell: f32,
        sr: f32,
        l: &mut [f32],
        r: &mut [f32],
        level: f32,
    ) {
        if self.stops.is_none() {
            self.g.phase = t.start;
            self.g.high = t.high;
        }
        let stops = from_fn(|i| bars[i]);
        let levels = stops.map(|s| t.levels[s]);
        self.router.update(
            &mut self.g.keys,
            &levels,
            held,
            changes,
            self.stops != Some(stops),
        );
        self.stops = Some(stops);
        let mix = t.mix[bars[8]];
        let depth = reg
            .vibrato
            .map_or(0, |v| [0xe46400, 0x1782d00, 0x240b700][v.min(2) as usize]);
        let bend = ((2f64.powf(reg.bend as f64 / 6.) - 1.) * 2147483648.).round() as i32;
        let expression = pedal(swell);
        self.output.mix(sr, l, r, level, &mut self.g, |g| {
            g.sample(t, &self.router.events, mix, depth, bend) * expression
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folded_contacts_are_shared_until_last_release() {
        let mut router = Router::default();
        let mut keys = Keys::default();
        let mut key = |k, down| {
            router.event(&mut keys, &[0, 0, 0, 7, 0, 0, 0], k, down);
            for _ in 0..400 {
                keys.tick(&router.events);
            }
            assert_eq!(keys.pending, 0);
            keys.rows[90]
        };
        assert_eq!(key(90, true), 7);
        assert_eq!(key(102, true), 7);
        assert_eq!(key(90, false), 7);
        assert_eq!(key(102, false), 0);
    }

    #[test]
    fn cancellation_and_wrap_do_not_leak_rows() {
        let mut router = Router::default();
        let mut keys = Keys {
            frame: 65533,
            ..Default::default()
        };
        for k in 0..128 {
            router.event(&mut keys, &[1; 7], k, true);
        }
        for _ in 0..37 {
            keys.tick(&router.events);
        }
        assert!(keys.rows.iter().any(|&x| x > 0));
        for k in (0..128).rev() {
            router.event(&mut keys, &[1; 7], k, false);
        }
        for _ in 0..400 {
            keys.tick(&router.events);
        }
        assert_eq!(keys.pending, 0);
        assert_eq!(keys.rows, [0; ROWS]);
        assert_eq!(router.target, [0; ROWS]);
    }
}
