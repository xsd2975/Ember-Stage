//! Four keyed divider outputs, tab-dependent parallel filters and a separate
//! ninth-tab path. The oscillator bank runs even with no active contacts.
use super::{
    registration::fold,
    wheels::{checked, pedal, word, Mono, CLOCK},
    Registration,
};
use std::array::from_fn;

const ROWS: usize = 98;
const Q: f64 = 8388608.;
const PHASE: f64 = 2147483648.;
type Pair = [f64; 2];

// A data-memory store drops the low bits rather than rounding a register to
// the nearest f32. This matters for the final values of slow tab ramps.
#[inline]
fn store(x: f64) -> f32 {
    f64::from_bits(x.to_bits() & !((1u64 << 29) - 1)) as f32
}

// Keep the extra 8 fraction bits on the LFO. A one-bit change before the
// integer conversion can otherwise accumulate a divider phase discrepancy.
#[inline]
fn register(x: f64) -> f64 {
    let bits = x.to_bits();
    let guard = ((1u64 << 20) - 1) + ((bits >> 21) & 1);
    f64::from_bits((bits + guard) & !((1u64 << 21) - 1))
}

pub(super) struct Tables {
    timing: [[u32; 4]; 8],
    step: [u32; 12],
    phase_offset: [u32; ROWS],
    wave: [[f64; 4]; ROWS],
    lfo: [f64; 3],
    matrix: [f64; 20],
    level: [f64; 6],
    filter: [[f64; 3]; 4],
    voicing: [[f64; 4]; 4],
    balance: [[f64; 4]; 2],
    feed: [Pair; 4],
    sections: [[[f64; 5]; 2]; 12],
    pole: [Pair; 24],
}

impl Tables {
    pub(super) fn read(code: &[u8], shift: usize) -> Option<Self> {
        let hi = if shift == 0 { 0 } else { 0x3a0 };
        let get = |at: usize, len, key| checked(code, at + hi, len, key);
        let timing = get(0x53dec4, 128, 0x6174a880)?;
        let lfo = get(0x47c204, 24, 0x4d276af1)?;
        let div = get(0x489244, 488, 0x605af49a)?;
        let wave = get(0x488c24, 1568, 0x4886ec2f)?;
        let matrix = get(0x48961c, 80, 0xd34a4d33)?;
        let sections = get(0x48894c, 504, 0x367e4ab3)?;
        let pole = get(0x488b64, 192, 0x105bf8ef)?;
        let tabs = get(0x443e60, 72, 0x861c74a5)?;
        let init = if shift == 0 { 0x2c5bc } else { 0x2c544 };
        let setup = checked(code, init, 212, 0xc63645cf)?;
        let values = checked(code, init + 216, 12, 0x466cfd56)?;
        let q = |src: &[u8], i| word(src, i) as i32 as f64 / Q;
        let f = |src: &[u8], i| f32::from_bits(word(src, i)) as f64;
        let mut step = [0; 12];
        let mut phase_offset = [0; ROWS];
        let mut curve = [[0.; 4]; ROWS];
        let (mut d, mut c) = (0, 0);
        for pitch in (0..12).step_by(2) {
            step[pitch] = word(div, d);
            step[pitch + 1] = word(div, d + 1);
            d += 4;
            for i in (pitch..ROWS).step_by(12) {
                for j in 0..2 {
                    phase_offset[i + j] = word(div, d + j);
                    curve[i + j] = from_fn(|k| f(wave, c + 2 * k + j));
                }
                d += 2;
                c += 8;
            }
        }
        // ARM immediate operands in the two supported static initializers.
        let imm = |i| {
            let x = word(setup, i);
            (x & 255).rotate_right(((x >> 8) & 15) * 2)
        };
        let v = |i| imm(i) as f64 / Q;
        let a = q(values, 1);
        let b = !imm(12) as i32 as f64 / Q;
        let lit = |i: usize| q(setup, 47 + i);
        Some(Self {
            timing: from_fn(|i| from_fn(|j| word(timing, 4 * (7 - i) + j))),
            step,
            phase_offset,
            wave: curve,
            lfo: from_fn(|i| f(lfo, 2 * i)),
            matrix: from_fn(|i| f(matrix, i)),
            level: from_fn(|i| q(tabs, 12 + i)),
            filter: from_fn(|i| from_fn(|j| q(tabs, 3 * i + j))),
            voicing: [
                [a, b, q(values, 0), v(8)],
                [a, b, v(14), v(16)],
                [a, b, v(20), v(21)],
                [a, b, v(20), q(values, 2)],
            ],
            balance: [
                [v(39), v(40), lit(4), lit(5)],
                [lit(2), lit(3), lit(0), lit(1)],
            ],
            feed: from_fn(|i| from_fn(|j| f(sections, 2 * i + j))),
            // The last second-order pair is first-order, with a2 = 0.
            sections: from_fn(|i| {
                from_fn(|j| {
                    from_fn(|k| {
                        let idx = 8 + 10 * i + 2 * k + j;
                        if idx >= 126 {
                            0.
                        } else {
                            f(sections, idx)
                        }
                    })
                })
            }),
            pole: from_fn(|i| from_fn(|j| f(pole, 2 * i + j))),
        })
    }
}

struct Tabs {
    gain: [f64; 3],
    weights: [f64; 6],
    tone: [f64; 4],
    balance: [f64; 4],
    filter: [f64; 3],
    alt: bool,
}
impl Tabs {
    fn new(t: &Tables, bars: [usize; 9]) -> Self {
        let [a, b, c, d, e, f, g, h, i] = bars.map(|b| b >= 4);
        let alt = f || h;
        let switches = [a || b || c || g, b, d, e, alt, i];
        let n = switches[..5].iter().filter(|&&v| v).count();
        Self {
            gain: [a || b, c || d || e || f, g || h].map(|on| if on { t.level[n] } else { 0. }),
            weights: switches.map(|on| if on { 0.75 } else { 0. }),
            tone: t.voicing[2 * g as usize + c as usize],
            balance: t.balance[alt as usize],
            filter: t.filter[2 * (b || c || g) as usize + a as usize],
            alt,
        }
    }
}

#[derive(Clone)]
struct Divider {
    phase: [u32; 12],
    y: [f32; ROWS],
    lfo: u32,
    ratio: i64,
}
impl Default for Divider {
    fn default() -> Self {
        Self {
            phase: [0; 12],
            y: [0.; ROWS],
            lfo: 0,
            ratio: 0,
        }
    }
}

struct Pitch {
    speed: u32,
    depth: f64,
    bend: f64,
}

impl Divider {
    fn tick(&mut self, t: &Tables, pitch: &Pitch, first: bool) {
        if first {
            self.lfo = self.lfo.wrapping_add(pitch.speed);
            let x = 2. * (self.lfo as i32 as f64 / PHASE).abs() - 1.;
            let [a, b, c] = t.lfo;
            let x2 = register(x * x);
            let x3 = register(x * x2);
            let x5 = register(x2 * x3);
            let v = register(register(register(a * x) + register(b * x3)) + register(c * x5));
            let ratio = register(1. + register(v * pitch.depth));
            self.ratio = (ratio * pitch.bend * 0.5 * PHASE).round_ties_even() as i64;
        }
        for k in 0..12 {
            let inc = (self.ratio * t.step[k] as i64) >> 31;
            self.phase[k] = self.phase[k].wrapping_add(inc as u32);
            let mut ph = self.phase[k];
            for i in (k..ROWS).step_by(12) {
                let [offset, slope, a, b] = t.wave[i];
                let x = ((ph as i32 as f64 / PHASE).abs() + offset) * slope;
                let clipped = x.clamp(-1., 1.);
                self.y[i] = store(clipped.max(a * self.y[i] as f64 + b * clipped));
                ph = ph.wrapping_mul(2).wrapping_add(t.phase_offset[i]);
            }
        }
    }
}

// Pending writes are replaced row by row. A contact sent directly on the
// MIDI poll takes effect before an overlapping key's scheduled refresh.
#[derive(Clone, Copy, Default)]
struct Write {
    at: u16,
    value: i32,
}
#[derive(Clone, Copy, Default)]
struct Row {
    inline: Write,
    queued: Write,
    target: i32,
}
const BIAS: usize = ROWS;

#[derive(Clone)]
struct Keys {
    frame: u64,
    active: [u128; 4],
    inline: [u128; 4],
    queued: [u128; 4],
    gain: [[i32; ROWS + 1]; 4],
}
impl Default for Keys {
    fn default() -> Self {
        Self {
            frame: 0,
            active: [0; 4],
            inline: [0; 4],
            queued: [0; 4],
            gain: [[0; ROWS + 1]; 4],
        }
    }
}

struct Router {
    held: u128,
    cycle: usize,
    rows: [[Row; ROWS + 1]; 4],
    bins: [(u64, u8); 8],
}
impl Default for Router {
    fn default() -> Self {
        Self {
            held: 0,
            cycle: 0,
            rows: [[Row::default(); ROWS + 1]; 4],
            bins: [(0, 0); 8],
        }
    }
}
impl Router {
    // Each 30-tick queue accepts 128 writes. Superseded writes occupy space
    // until the queue drains. If it fills, the remaining live rows are sent
    // immediately, before starting another batch at the same timestamp.
    fn flush(&mut self, keys: &mut Keys, deadline: u16, at: u16) {
        for b in 0..4 {
            let mut mask = keys.queued[b];
            while mask != 0 {
                let i = mask.trailing_zeros() as usize;
                mask &= mask - 1;
                let row = &mut self.rows[b][i];
                if row.queued.at == deadline {
                    row.inline = Write {
                        at,
                        value: row.queued.value,
                    };
                    keys.inline[b] |= 1u128 << i;
                    keys.queued[b] &= !(1u128 << i);
                }
            }
        }
    }

    fn event(&mut self, keys: &mut Keys, timing: &[[u32; 4]; 8], key: usize, down: bool) {
        if (self.held & (1u128 << key) != 0) == down {
            return;
        }
        self.held ^= 1u128 << key;
        self.cycle = (self.cycle + 1) & 7;
        let now = (keys.frame as f64 * 24000. / CLOCK).round() as u64;
        let first = 4 - (now + 1) % 4;
        let drain = first + (47 - (now + first) % 30) % 30;
        let mut changed = [0u128; 4];
        for b in 0..4 {
            let mut mask = self.held;
            let mut contacts = 0u128;
            while mask != 0 {
                let k = mask.trailing_zeros() as i32;
                mask &= mask - 1;
                let i = match b {
                    0 => fold(k - 24, 0, 84),
                    1 => fold(k - 12, 0, 96),
                    2 => fold(k, 0, 96),
                    _ => fold(k + 3, 0, 92) + 4,
                };
                contacts |= 1u128 << i;
            }
            // The circuit loading and DC offset are recomputed for each
            // group as contacts enter and leave, even with that tab muted.
            let count = contacts.count_ones() as i32;
            let weight = (1 << 20) / (5 + count);
            let bias = ((-59 * weight) >> 7) * count;
            for (i, row) in self.rows[b].iter_mut().enumerate() {
                let bit = 1u128 << i;
                let value = if i == BIAS {
                    bias
                } else if contacts & bit != 0 {
                    weight
                } else {
                    0
                };
                if i != BIAS && row.target == value {
                    continue;
                }
                row.target = value;
                changed[b] |= bit;
            }
            keys.queued[b] &= !changed[b];
        }
        let frame = keys.frame;
        let due = |ticks: u64| {
            (frame as u16).wrapping_add((ticks as f64 * CLOCK / 48000.).round() as u16 * 2)
        };
        let immediate = due(first);
        for (index, &slot) in timing[self.cycle].iter().enumerate() {
            let b = (key + if down { index } else { 3 - index }) & 3;
            let ticks = if slot == 0 {
                first
            } else {
                drain + 30 * (slot as u64 - 1)
            };
            let at = due(ticks);
            let bucket = (now + ticks) / 30;
            let bin = bucket as usize & 7;
            let mut mask = changed[b];
            while mask != 0 {
                let i = mask.trailing_zeros() as usize;
                mask &= mask - 1;
                let bit = 1u128 << i;
                let value = self.rows[b][i].target;
                if slot == 0 {
                    self.rows[b][i].inline = Write { at, value };
                    keys.inline[b] |= bit;
                } else {
                    if self.bins[bin].0 != bucket {
                        self.bins[bin] = (bucket, 0);
                    } else if self.bins[bin].1 == 128 {
                        self.flush(keys, at, immediate);
                        self.bins[bin].1 = 0;
                    }
                    self.bins[bin].1 += 1;
                    self.rows[b][i].queued = Write { at, value };
                    keys.queued[b] |= bit;
                }
            }
        }
    }
    fn update(
        &mut self,
        keys: &mut Keys,
        t: &Tables,
        held: &[u16; 128],
        changes: &super::KeyChanges,
    ) {
        for (key, down) in changes.changes() {
            self.event(keys, &t.timing, key, down);
        }
        for (key, &mask) in held.iter().enumerate() {
            if (self.held & (1u128 << key) != 0) != (mask != 0) {
                self.event(keys, &t.timing, key, mask != 0);
            }
        }
    }
}

impl Keys {
    fn tick(&mut self, r: &Router) {
        for b in 0..4 {
            let mut mask = self.inline[b] | self.queued[b];
            while mask != 0 {
                let i = mask.trailing_zeros() as usize;
                mask &= mask - 1;
                let bit = 1u128 << i;
                let row = &r.rows[b][i];
                if self.inline[b] & bit != 0 && row.inline.at == self.frame as u16 {
                    self.gain[b][i] = row.inline.value;
                    self.inline[b] &= !bit;
                }
                if self.queued[b] & bit != 0 && row.queued.at == self.frame as u16 {
                    self.gain[b][i] = row.queued.value;
                    self.queued[b] &= !bit;
                }
                if self.gain[b][i] == 0 || i == BIAS {
                    self.active[b] &= !bit;
                } else {
                    self.active[b] |= bit;
                }
            }
        }
        self.frame += 1;
    }
    fn sum(&self, b: usize, y: &[f32; ROWS]) -> f64 {
        let mut sum = self.gain[b][BIAS] as f64;
        let mut mask = self.active[b];
        while mask != 0 {
            let i = mask.trailing_zeros() as usize;
            mask &= mask - 1;
            sum += self.gain[b][i] as f64 * y[i] as f64;
        }
        sum / Q
    }
}

#[derive(Default, Clone, Copy)]
struct Biquad {
    z: [f32; 2],
}
impl Biquad {
    fn tick(&mut self, x: f64, [b0, b1, b2, a1, a2]: [f64; 5]) -> f64 {
        let y = x * b0 + self.z[0] as f64;
        self.z = [
            store(self.z[1] as f64 + x * b1 - y * a1),
            store(x * b2 - y * a2),
        ];
        y
    }
}
fn highpass(x: f64, b: f64, a: f64, state: &mut f32) -> f64 {
    let u = x * b;
    let y = u + *state as f64;
    *state = store(y * a - u);
    y
}
fn smooth(x: f64, state: &mut f32) -> f64 {
    let v = *state as f64;
    *state = store(x + (v - x) * f32::from_bits(0x3f7f6944) as f64);
    v
}

#[derive(Default, Clone)]
struct Processor {
    blend: [f32; 4],
    filters: [f32; 4],
    short: [[f32; 2]; 7],
    voice_dc: f32,
    voice: f32,
    sections: [[Biquad; 2]; 12],
    ninth: [f32; 4],
    tabs: [f32; 6],
    dc: f32,
    level: f32,
}

impl Processor {
    fn channel(&mut self, t: &Tables, mut input: Pair, start: usize, end: usize) -> Pair {
        for i in start..end {
            for (j, x) in input.iter_mut().enumerate() {
                let out = self.short[i][j] as f64 * t.pole[2 * i][j] - *x * t.pole[2 * i + 1][j];
                self.short[i][j] = store(out);
                *x = out;
            }
        }
        input
    }
    fn cascade(&mut self, t: &Tables, x: f64, start: usize, end: usize, k: usize) -> Pair {
        from_fn(|j| {
            let mut y = x;
            for i in start..end {
                y = self.sections[i][j].tick(y, t.sections[i][j]);
            }
            store(y * t.feed[k][j]) as f64
        })
    }

    fn run(&mut self, t: &Tables, tabs: &Tabs, [a, b, c, d]: [f64; 4], expression: f64) -> f32 {
        let [a, b, c] = [a * tabs.gain[0], b * tabs.gain[1], c * tabs.gain[2]];
        let m = &t.matrix;
        let flute = a * m[0] + c * m[2] + b * m[1];
        let total = a + b + c;
        let mut bus = 0.;
        for i in 0..4 {
            let k = m[[14, 15, 18, 19][i]];
            let y = self.filters[i] as f64 * (1. - k) + k * total;
            self.filters[i] = store(y);
            bus += y * tabs.balance[i];
        }
        bus *= t.feed[0][0];
        let soft = self.channel(t, [flute * t.feed[0][0], bus], 0, 4);
        let bright = self.channel(t, [bus, bus], 4, 7);
        let mut mix = 0.;
        for (i, value) in soft.into_iter().chain(bright).enumerate() {
            mix += value * smooth(tabs.tone[i], &mut self.blend[i]);
        }
        let [p, a1, b0] = tabs.filter;
        let y = highpass(mix, b0, a1, &mut self.voice_dc);
        self.voice = store(y * p + (1. - p) * self.voice as f64);
        let stop = if tabs.alt {
            self.cascade(t, bus, 4, 9, 2)
        } else {
            self.cascade(t, bus, 0, 4, 1)
        };
        let other = self.cascade(t, bus, 9, 12, 3);
        let mut ninth = highpass(d, t.pole[14][0], t.pole[15][0], &mut self.ninth[0]);
        for j in 1..4 {
            let i = 14 + 2 * j;
            ninth = self.ninth[j] as f64 * t.pole[i][0] - ninth * t.pole[i + 1][0];
            self.ninth[j] = store(ninth);
        }
        let voices = [
            self.voice as f64,
            stop[0],
            stop[1],
            other[0],
            other[1],
            self.ninth[3] as f64,
        ];
        let mut out = 0.;
        for (i, y) in voices.into_iter().enumerate() {
            out += smooth(tabs.weights[i], &mut self.tabs[i]) * y;
        }
        let hp = highpass(out, t.pole[22][0], t.pole[23][0], &mut self.dc);
        let alpha = m[5];
        let gain = expression * (1. - alpha) + self.level as f64 * alpha;
        self.level = store(gain);
        (2. * hp * gain) as f32
    }
}

#[derive(Clone, Default)]
struct Generator {
    div: Divider,
    keys: Keys,
    proc: Processor,
    ninth: f64,
}
impl Generator {
    fn sample(
        &mut self,
        t: &Tables,
        r: &Router,
        tabs: &Tabs,
        pitch: &Pitch,
        expression: f64,
    ) -> f32 {
        let first = self.keys.frame & 1 == 0;
        self.keys.tick(r);
        self.div.tick(t, pitch, first);
        // The ninth tab reads the first divider frame for both samples.
        if first {
            self.ninth = self.keys.sum(3, &self.div.y);
        }
        let levels = from_fn(|i| {
            if i == 3 {
                self.ninth
            } else {
                self.keys.sum(i, &self.div.y)
            }
        });
        self.proc.run(t, tabs, levels, expression)
    }
}

#[derive(Default)]
pub(super) struct Engine {
    g: Generator,
    router: Router,
    output: Mono,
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
        self.router.update(&mut self.g.keys, t, held, changes);
        let tabs = Tabs::new(t, bars);
        let pitch = Pitch {
            speed: if reg.vibrato.unwrap_or(0) & 1 == 0 {
                0xf1900
            } else {
                0x118300
            },
            depth: reg.vibrato.map_or(0., |v| {
                if v & 2 == 0 {
                    0x1600900 as f64
                } else {
                    0x2c3db00 as f64
                }
            }) / PHASE,
            bend: 2f64.powf(reg.bend as f64 / 6.),
        };
        let expression = 1.5 * pedal(swell) as f64;
        self.output.mix(sr, l, r, level, &mut self.g, |g| {
            g.sample(t, &self.router, &tabs, &pitch, expression)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TIMING: [[u32; 4]; 8] = [[0, 1, 2, 3]; 8];

    #[test]
    fn high_notes_share_folded_contacts_and_bias() {
        let mut router = Router::default();
        let mut keys = Keys::default();
        for (key, down, counts) in [
            (90, true, [1; 4]),
            (102, true, [2, 2, 1, 1]),
            (90, false, [1; 4]),
            (102, false, [0; 4]),
        ] {
            router.event(&mut keys, &TIMING, key, down);
            for _ in 0..400 {
                keys.tick(&router);
            }
            for (i, n) in counts.into_iter().enumerate() {
                assert_eq!(keys.active[i].count_ones() as i32, n);
                let (weight, bias) = [(0, 0), (174762, -80555), (149796, -138094)][n as usize];
                assert_eq!(keys.gain[i][BIAS], bias);
                assert!(keys.gain[i][..ROWS].iter().all(|&v| v == 0 || v == weight));
            }
        }
    }

    #[test]
    fn overflow_sends_surviving_rows_on_immediate_poll() {
        let mut router = Router::default();
        let mut keys = Keys::default();
        router.bins[0] = (0, 128);
        router.rows[2][11].queued = Write { at: 30, value: 17 };
        keys.queued[2] = 1 << 11;
        router.event(&mut keys, &TIMING, 60, true);
        assert_eq!(router.bins[0].1, 2);
        assert_eq!(keys.inline[2], 1 << 11);
        for _ in 0..7 {
            keys.tick(&router);
        }
        assert_eq!(keys.gain[2][11], 17);
        assert_eq!(keys.gain[2][60], 0);
    }

    #[test]
    fn release_during_attack_across_clock_wrap() {
        let mut router = Router::default();
        let mut keys = Keys {
            frame: 65533,
            ..Default::default()
        };
        for k in 0..128 {
            router.event(&mut keys, &TIMING, k, true);
        }
        for _ in 0..37 {
            keys.tick(&router);
        }
        assert!(keys.active.iter().all(|bits| *bits != 0));
        for k in (0..128).rev() {
            router.event(&mut keys, &TIMING, k, false);
        }
        for _ in 0..400 {
            keys.tick(&router);
        }
        assert_eq!(keys.inline, [0; 4]);
        assert_eq!(keys.queued, [0; 4]);
        assert_eq!(keys.active, [0; 4]);
        assert_eq!(keys.gain, [[0; ROWS + 1]; 4]);
    }

    // Compare every contact and DC bias after each native frame. The oracle
    // records actual PNO writes, including multiple writes to one row at a
    // single timestamp, so only the last value for that timestamp matters.
    #[test]
    #[ignore]
    fn farfisa_contacts() {
        use std::{env, fs, path::PathBuf};
        let dir = PathBuf::from(env::var_os("EMBER_ORGAN_LAB").unwrap());
        let code = fs::read(env::var_os("EMBER_ORGAN_CODE").unwrap()).unwrap();
        let t = super::super::Weights::read(&code).unwrap().farfisa.unwrap();
        let log = fs::read_to_string(dir.join("farfisa-contacts.txt")).unwrap();
        assert!(!log.is_empty());
        for line in log.lines() {
            let mut fields = line.split_ascii_whitespace();
            let chord = fields.next().unwrap();
            let data: Vec<i32> = fields.map(|v| v.parse().unwrap()).collect();
            assert_eq!(data.len() % 4, 0);
            let mut writes = data.chunks_exact(4).peekable();
            let mut router = Router::default();
            let mut keys = Keys::default();
            let mut target = [[0; ROWS + 1]; 4];
            for start in [0, 8680] {
                keys.frame = start;
                for k in chord.split(',') {
                    router.event(&mut keys, &t.timing, k.parse().unwrap(), start == 0);
                }
                for frame in start..start + 440 {
                    while let Some(row) = writes.next_if(|w| w[0] as u64 == frame) {
                        target[row[1] as usize][row[2] as usize] = row[3];
                    }
                    keys.tick(&router);
                    if keys.gain != target {
                        for b in 0..4 {
                            for i in 0..=ROWS {
                                assert_eq!(
                                    keys.gain[b][i], target[b][i],
                                    "keys {chord}, frame {frame}, bank {b}, row {i}"
                                );
                            }
                        }
                    }
                }
                assert_eq!(keys.inline, [0; 4]);
                assert_eq!(keys.queued, [0; 4]);
            }
            assert!(writes.next().is_none());
            assert_eq!(keys.gain, [[0; ROWS + 1]; 4]);
        }
    }
}
