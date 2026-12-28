//! Native-clock tonewheel path calibrated at the isolated PNO slot.
//! See Organ-calibration.md for the probes and remaining approximations.
use super::{registration::Model, Registration, Weights, RANKS};
#[cfg(test)]
#[path = "../organ_vintage_probe.rs"]
pub(super) mod probe;

pub(super) const CLOCK: f64 = 43402.34375;
const Q: f64 = 8388608.;
const COUNT: usize = 103; // MIDI 12 through 114
const FIRST: usize = 24; // pickup rows that can receive leakage start at MIDI 36
const DEST: usize = COUNT - FIRST;
const CONTACTS: usize = 20;
pub(super) const LEVEL: [i32; 9] = [0, 3, 6, 13, 22, 39, 62, 87, 127];
const SWELL: Coeff = [0.3394, -0.625, 0.2889, -0.6093, -0.3875];
const BASS: Coeff = [0.0857, -0.1299, 0.0478, -1.8539, 0.8576];
const PERC: Coeff = [3.125, -2.9856, 1.0557, -0.3701, 0.1959];
type Coeff = [f64; 5];

pub(super) fn checked(code: &[u8], at: usize, len: usize, key: u32) -> Option<&[u8]> {
    let raw = code.get(at..at + len)?;
    let tag = raw.iter().fold(0x811c9dc5u32, |h, v| {
        (h ^ *v as u32).wrapping_mul(0x1000193)
    });
    (tag == key).then_some(raw)
}

pub(super) fn word(raw: &[u8], i: usize) -> u32 {
    u32::from_le_bytes(raw[4 * i..4 * i + 4].try_into().unwrap())
}

struct Response {
    fir: [f32; 60],
    n: usize,
    tail: [Coeff; 2],
}

impl Response {
    fn new(raw: &[u8], n: usize, trim: f64) -> Self {
        let signed = |i| word(raw, i) as i32 as f64;
        let mut fir = [0.; 60];
        for (j, y) in fir[..n].iter_mut().enumerate() {
            *y = (signed(j + 12) / Q) as f32;
        }
        // The constructor scales and rounds the first numerator to Q23
        // before converting to float. Trim was measured at the slot.
        let tail = std::array::from_fn(|j| {
            let k = 6 * j;
            let scale = 2f64.powi(word(raw, k + 5) as i32) * if j == 0 { trim } else { 1. };
            let b = |i: usize| {
                let value = signed(k + i) * scale;
                // At the smaller percussion trim the constructor rounds
                // the positive middle coefficient down by one Q23 unit.
                if n == 60 && j == 0 && i == 1 {
                    (value.round() - 1.) / Q
                } else {
                    value.round() / Q
                }
            };
            [b(0), b(1), b(3), 2. * signed(k + 2) / Q, signed(k + 4) / Q]
        });
        Self { fir, n, tail }
    }
}

pub(super) struct Tables {
    inc: [u32; 12],
    offsets: [u32; COUNT],
    wave: [[f32; 129]; 5],
    load: [[f32; 64]; COUNT],
    response: [Response; 2],
    order: [[usize; 9]; 17],
    delay: [[u16; 9]; 17],
    release: [u16; 9],
    curves: [Vec<f32>; 22],
    scale: [i32; 22],
    knees: [[[i32; 15]; 2]; 2],
    vibrato: [[Coeff; 4]; 2],
    taps: [[usize; 9]; 3],
    pulse: [f32; 129],
    coupling: [[u8; DEST]; COUNT],
    high: [f32; COUNT],
}

impl Tables {
    pub(super) fn read(code: &[u8], shift: usize) -> Option<Self> {
        // Warm the shared converter on the loader thread.
        let _ = kernels();
        // Two layouts have been measured. All arrays are validated before
        // any audio-thread read. Do not assume all regions move together.
        let hi = if shift == 0 { 0 } else { 0x3a0 };
        let table = |a: usize, n: usize, h: u32| checked(code, a + shift, n, h);
        let phases = checked(code, 0x47b0d8 + hi, 416, 0x7961dc00)?;
        let waves = checked(code, 0x47f0ac + hi, 2580, 0x51daf522)?;
        let taps = checked(code, 0x480774 + hi, 288, 0x8db865a4)?;
        let pickup = table(0x27b7fc, 206, 0xc8a4c7f2)?;
        let series = table(0x2b04d4, 64, 0xb2a5dbc0)?;
        let response = table(0x27c0dc, 464, 0xdd1a2432)?;
        let order = table(0x2b0ee8, 612, 0x8bd6957d)?;
        let delay = table(0x27b940, 612, 0x808f9bd8)?;
        let release = table(0x2b048c, 36, 0xc8b0dd55)?;
        let attack_shape = table(0x2a765c, 2568, 0x21051e3f)?;
        let release_shape = table(0x2aac50, 2216, 0x02d43d47)?;
        let attack = table(0x2a82a0, 140, 0x9a4cd641)?;
        let decay = table(0x2a832c, 300, 0x9f7d7a8b)?;
        let scaling = table(0x2a84f0, 40, 0xaee329f4)?;
        let scan = table(0x2b0538, 300, 0x54432f80)?;
        let coupling = table(0x2b114c, COUNT * DEST, 0xcdc08a9f)?;
        let high = table(0x2b0848, COUNT * 8, 0x69a8d04c)?;
        let knee = [
            table(0x2b0004, 120, 0xaf4e099f)?,
            table(0x2aff88, 120, 0xfa2a51e2)?,
        ];
        let contact = |k: usize| {
            if k < 7 {
                (&attack[k * 20..], attack_shape)
            } else {
                (&decay[(k - 7) * 20..], release_shape)
            }
        };
        Some(Self {
            coupling: std::array::from_fn(|i| {
                coupling[i * DEST..(i + 1) * DEST].try_into().unwrap()
            }),
            high: std::array::from_fn(|i| {
                f64::from_le_bytes(high[i * 8..i * 8 + 8].try_into().unwrap()) as f32
            }),
            inc: std::array::from_fn(|i| {
                ((word(phases, i) as u64 * 0x3fa02a00 + (1 << 30)) >> 31) as u32
            }),
            offsets: std::array::from_fn(|i| if i < 12 { 0 } else { word(phases, i) }),
            wave: std::array::from_fn(|b| {
                std::array::from_fn(|i| f32::from_bits(word(waves, b * 129 + i)))
            }),
            load: std::array::from_fn(|i| {
                std::array::from_fn(|n| {
                    let c = pickup[i * 2] as i32;
                    let b = pickup[i * 2 + 1] as i32;
                    ((0x7f80 - series[n] as i32 * b) * c) as f32 / Q as f32
                })
            }),
            response: [
                Response::new(response, 32, 0.98711),
                Response::new(&response[176..], 60, 0.413156),
            ],
            order: std::array::from_fn(|r| {
                std::array::from_fn(|j| word(order, 9 * r + j) as usize)
            }),
            delay: std::array::from_fn(|r| {
                std::array::from_fn(|j| word(delay, 9 * r + j) as u16 & !1)
            }),
            release: std::array::from_fn(|j| word(release, j) as u16 & !1),
            scale: std::array::from_fn(|k| word(scaling, word(contact(k).0, 3) as usize) as i32),
            curves: std::array::from_fn(|k| {
                let (c, samples) = contact(k);
                let start = word(c, 0) as usize;
                let length = word(c, 1) as usize;
                let mask = word(c, 2);
                let shift = 16 - word(c, 4);
                (0..2 * length)
                    .map(|i| ((word(samples, start + i) & mask) >> shift) as f32 / 128.)
                    .collect()
            }),
            knees: std::array::from_fn(|k| {
                std::array::from_fn(|j| std::array::from_fn(|i| word(knee[k], 15 * j + i) as i32))
            }),
            vibrato: std::array::from_fn(|mode| {
                std::array::from_fn(|j| {
                    [0, 1, 2, 4, 5].map(|n| word(scan, mode * 24 + j * 6 + n) as i32 as f64 / Q)
                })
            }),
            taps: std::array::from_fn(|d| {
                std::array::from_fn(|j| word(scan, 48 + 9 * d + j) as usize / 2)
            }),
            pulse: std::array::from_fn(|j| {
                if (28..100).contains(&j) {
                    f32::from_bits(word(taps, j - 28))
                } else {
                    0.
                }
            }),
        })
    }
    fn gain(&self, sum: i32, perc: bool) -> f32 {
        let [shifts, bases] = &self.knees[perc as usize];
        let width = if perc { 21 } else { 23 };
        let slot = (sum >> width).clamp(0, 15) as usize;
        if slot >= 15 {
            return (if perc { 0x75fe00 } else { 0x7fc000 }) as f32 / Q as f32;
        }
        let dx = sum & ((1 << width) - 1);
        let shift = shifts[slot];
        let add = if shift >= 0 {
            dx << shift
        } else {
            dx >> -shift
        };
        (bases[slot] + add) as f32 / Q as f32
    }
    fn oscillator(&self, n: usize, phase: u32) -> f32 {
        let table = &self.wave[match n {
            0..=23 => 0,
            24..=27 => 2,
            28..=35 => 3,
            _ => 4,
        }];
        let p = phase.wrapping_add(self.offsets[n]) << (n / 12);
        let j = (p >> 25) as usize;
        let f = (p & 0x1ffffff) as f32 / 33554432.;
        table[j] + (table[j + 1] - table[j]) * f
    }
}

#[derive(Default, Clone, Copy)]
struct Section {
    state: [f64; 2],
}
impl Section {
    fn process(&mut self, x: f64, [b0, b1, b2, a1, a2]: Coeff) -> f64 {
        let y = x * b0 + self.state[0];
        self.state[0] = x * b1 + self.state[1] - a1 * y;
        self.state[1] = x * b2 - a2 * y;
        y
    }
}

#[derive(Clone)]
struct Filter {
    data: [f32; 128],
    memory: [Section; 2],
}
impl Default for Filter {
    fn default() -> Self {
        Self {
            data: [0.; 128],
            memory: Default::default(),
        }
    }
}
impl Filter {
    fn process(&mut self, x: f32, resp: &Response, at: usize) -> f32 {
        let offset = at.wrapping_neg() & 63;
        self.data[offset] = x;
        self.data[offset + 64] = x;
        let history = &self.data[offset..];
        let mut y = [0.; 4];
        for (s, t) in history
            .chunks_exact(4)
            .zip(resp.fir[..resp.n].chunks_exact(4))
        {
            for i in 0..4 {
                y[i] += s[i] * t[i];
            }
        }
        let z = self.memory[0].process(history[resp.n] as f64, resp.tail[0]);
        let z = self.memory[1].process(z, resp.tail[1]);
        (y[0] + y[2]) + (y[1] + y[3]) + z as f32
    }
}
#[derive(Clone, Copy, Default, PartialEq)]
pub(super) struct Settings {
    pub(super) mode: u8,
    pub(super) high: bool,
}

#[derive(Clone, Copy, Default, PartialEq)]
struct Draw {
    bass: bool,
    bars: [usize; 9],
    percussion: bool,
    third: bool,
    poly: bool,
    fast: bool,
    settings: Settings,
}

type Signals = [[i32; 2]; COUNT];
const SILENCE: Signals = [[0; 2]; COUNT];

fn bleed(t: &Tables, draw: Draw, direct: &Signals) -> Signals {
    let mut mix = SILENCE;
    let mode = draw.settings.mode;
    if mode == 0 {
        return mix;
    }
    let end = if draw.bass { [56, 80] } else { [COUNT; 2] };
    for (s, &value) in direct.iter().enumerate() {
        if value == [0; 2] {
            continue;
        }
        let stop = if mode == 1 { s + 13 } else { COUNT };
        for (j, &factor) in t.coupling[s].iter().enumerate() {
            let d = j + FIRST;
            if d >= stop {
                break;
            }
            if factor != 0 {
                for b in 0..2 {
                    if d < end[b] {
                        mix[d][b] += factor as i32 * value[b];
                    }
                }
            }
        }
    }
    let shift = if mode == 1 { 14 } else { 12 };
    for pair in &mut mix {
        for x in pair {
            *x >>= shift;
        }
    }
    mix
}

// 24 kHz controller, one update every 240 ticks. The captured keyboard's
// first key edge was six ticks into the update interval. Round to a pair
// of native frames and keep the phase across block boundaries.
fn wait_for_refresh(frame: usize) -> usize {
    let cycle = ((frame as f64 * 24000. / CLOCK + 6.) / 240.).floor();
    let due = ((234. + cycle * 240.) * CLOCK / 48000.).round() as usize * 2;
    due.saturating_sub(frame)
}

#[derive(Default, Clone, Copy)]
struct Tap {
    wheel: usize,
    amount: i32,
    bus: usize,
}
impl Draw {
    fn stops(&self, key: usize, weights: &Weights) -> [Tap; 11] {
        let mut taps = [Tap::default(); 11];
        let fold = |mut x: i32, lo: i32, hi: i32| {
            while x < lo {
                x += 12;
            }
            while x > hi {
                x -= 12;
            }
            (x - 12) as usize
        };
        if self.bass {
            let a = LEVEL[self.bars[0]] as f32;
            let b = LEVEL[self.bars[1]] as f32;
            let pitches = [-12, if key < 48 { 0 } else { 7 }, 0, 12, 19, 24, 28, 31];
            let strength = [
                0.55 * a,
                0.7 * a,
                (0.35 * a).trunc() + (0.75 * b).trunc(),
                (0.28 * a).trunc() + (0.60 * b).trunc(),
                1.1 * b,
                0.84 * b,
                0.53 * b,
                0.35 * b,
            ];
            let row = 8 * (key.clamp(24, 108) - 24);
            for i in 0..8 {
                let bus = (i >= 2) as usize;
                taps[i] = Tap {
                    wheel: fold(
                        key as i32 + pitches[i],
                        12 + 12 * bus as i32,
                        67 + 24 * bus as i32,
                    ),
                    amount: strength[i] as i32 * 16 * weights.bass[row + i] as i32,
                    bus,
                };
            }
        } else {
            for (j, d) in RANKS.into_iter().enumerate() {
                taps[j] = Tap {
                    wheel: fold(key as i32 + d, 36, 114),
                    amount: 16 * weights.b3[key * 9 + j] as i32 * LEVEL[self.bars[j]],
                    bus: 0,
                };
            }
            if self.percussion {
                for h in 0..2 {
                    let note = key + 7 * h;
                    let valid = (24..=102).contains(&note) && h == self.third as usize;
                    taps[9 + h] = Tap {
                        wheel: fold(note as i32 + 12, 36, 114),
                        amount: if valid {
                            16 * 127 * weights.percussion[2 * key + h] as i32
                        } else {
                            0
                        },
                        bus: 1,
                    };
                }
            }
        }
        taps
    }
}

// The reference rounds to 31 fraction bits, then stores the upper 23 in
// its state word. Nearest-f32 alone noticeably extends repeated decays.
// Only used for finite, normalized envelope values or zero.
fn state_word(v: f64) -> f64 {
    f64::from_bits((v.to_bits() + (1 << 20)) & !((1 << 29) - 1))
}

#[derive(Clone, Copy, Default)]
struct Contact {
    key: u8,
    id: u8,
    bus: usize,
    wheel: usize,
    level: f32,
    decay: f32,
    allocated: usize,
    duration: usize,
    delay: i32,
    age: i32,
    curve: usize,
    length: i32,
}
impl Contact {
    fn reserved(&self, now: usize) -> bool {
        self.length != 0 && now.wrapping_sub(self.allocated) <= self.duration
    }
    fn key_up(&mut self, now: usize) -> bool {
        if self.age < self.delay && self.live() {
            // A key released before its contact closes is disconnected.
            // Its slot is still reserved for the original interval.
            self.level = 0.;
            return false;
        }
        if self.decay != 0. {
            self.decay = 0.99;
            self.allocated = now;
            self.duration = 4400;
        }
        true
    }
    fn live(&self) -> bool {
        if self.decay == 0. {
            self.level != 0. && self.age < self.length + self.delay
        } else {
            self.level.abs() > 1e-12
        }
    }
    fn position(&mut self) -> usize {
        let t = self.age - self.delay;
        self.age += 1;
        // Poly uses both endpoints of a sustained contact, including its
        // initial sample pair. Ordinary click contacts skip that first pair.
        let trim = if self.decay == 0. { 2 } else { 0 };
        if self.decay != 0. && t & 1 == 0 {
            self.level = state_word(self.level as f64 * self.decay as f64) as f32;
        }
        (t + 2).clamp(trim, self.length - 2 - trim) as usize & !1 | (t as usize & 1)
    }
}

#[derive(Clone)]
struct Stops {
    draw: Draw,
    frame: usize,
    held: [bool; 128],
    contacts: [Contact; CONTACTS],
    attack: usize,
    release: usize,
    press: usize,
    levels: [[f32; 2]; COUNT],
    direct: Signals,
    leak: Signals,
    pending: Option<usize>,
    load: [f32; COUNT],
    sums: [f32; 2],
    active: [usize; COUNT],
    n: usize,
    count: usize,
    trigger: f32,
    bass_contact: f32,
    odd: bool,
}
impl Default for Stops {
    fn default() -> Self {
        Self {
            draw: Draw::default(),
            frame: 0,
            held: [false; 128],
            contacts: Default::default(),
            attack: 0,
            release: 0,
            press: 0,
            levels: [[0.; 2]; COUNT],
            direct: SILENCE,
            leak: SILENCE,
            pending: None,
            load: [0.; COUNT],
            sums: [0.; 2],
            active: [0; COUNT],
            n: 0,
            count: 0,
            trigger: 0.,
            bass_contact: 0.,
            odd: false,
        }
    }
}
impl Stops {
    fn slot(&self, key: usize, id: u8, poly: bool) -> Option<usize> {
        // An expired contact still identifies its key until overwritten.
        if id != 11 {
            if let Some(i) = self.contacts.iter().position(|c| {
                c.length != 0 && c.id == id && c.key as usize == key && (c.decay != 0.) == poly
            }) {
                return Some(i);
            }
        }
        if let Some(i) = self.contacts.iter().position(|c| !c.reserved(self.frame)) {
            return Some(i);
        }
        // The controller replaces the newest assignment, first on ties.
        // An ordinary click cannot take an occupied percussion slot.
        let (i, c) = self
            .contacts
            .iter()
            .enumerate()
            .min_by_key(|(_, c)| self.frame.wrapping_sub(c.allocated))
            .unwrap();
        (poly || c.decay == 0.).then_some(i)
    }
    fn strike(
        &mut self,
        key: usize,
        index: usize,
        tap: Tap,
        delay: u16,
        on: bool,
        decay: f32,
        t: &Tables,
    ) {
        let id = index as u8;
        let Some(slot) = self.slot(key, id, decay != 0.) else {
            return;
        };
        let old = &mut self.contacts[slot];
        if !on && old.id == id && old.key as usize == key && !old.key_up(self.frame) {
            return;
        }
        let curve = if on {
            self.attack = (self.attack + 1) % 7;
            self.attack
        } else {
            self.release = (self.release + 1) % 15;
            self.release + 7
        };
        let amount = if on { tap.amount } else { -tap.amount };
        let mut scaled = amount * t.scale[curve];
        if self.draw.settings.high && id != 11 {
            scaled = (scaled as f32 * t.high[tap.wheel]) as i32;
        }
        let level = -(scaled >> 8) as f32 / Q as f32;
        self.contacts[slot] = Contact {
            key: key as u8,
            id,
            bus: tap.bus,
            wheel: tap.wheel,
            level,
            decay,
            allocated: self.frame,
            duration: if decay == 0. {
                delay as usize + t.curves[curve].len()
            } else {
                88000
            },
            delay: delay as i32,
            age: 0,
            curve,
            length: t.curves[curve].len() as i32,
        };
    }
    fn event(&mut self, key: usize, on: bool, draw: Draw, weights: &Weights) {
        let tables = &weights.wheels;
        let stops = draw.stops(key, weights);
        let row = self.press % 17;
        let mut which = [0; 2];
        let first = self.count == 0;
        if on {
            self.count += 1;
        } else {
            self.count -= 1;
        }
        let n = if draw.bass {
            8
        } else if draw.percussion {
            11
        } else {
            9
        };
        for j in 0..n {
            let k = if !draw.bass && on && j < 9 {
                tables.order[row][j]
            } else {
                j
            };
            let tap = stops[k];
            if j == 9 && on && first && !draw.poly {
                // The first percussion note consumes a contact for the gate.
                self.strike(
                    key,
                    11,
                    Tap {
                        amount: 1 << 16,
                        ..Default::default()
                    },
                    0,
                    true,
                    0.,
                    tables,
                );
            }
            if tap.amount == 0 {
                continue;
            }
            if draw.poly && k >= 9 {
                // No common gate or positive wheel level. A single negative
                // contact feeds each key's ring and decays at the pair rate.
                if on {
                    let decay = if draw.fast { 0.9993 } else { 0.99973 };
                    self.strike(key, k, tap, 100, true, decay, tables);
                } else if let Some(c) = self
                    .contacts
                    .iter_mut()
                    .find(|c| c.decay != 0. && c.key as usize == key && c.id as usize == k)
                {
                    // The controller still advances the release selector
                    // even though it only speeds up the existing decay.
                    if c.key_up(self.frame) {
                        self.release = (self.release + 1) % 15;
                    }
                }
                continue;
            }
            let b = tap.bus;
            let i = which[b];
            let lead = if on {
                tables.delay[(row + b) % 17][i] + if !draw.bass && b == 1 { 100 } else { 0 }
            } else {
                tables.release[i]
            };
            self.strike(key, k, tap, lead, on, 0., tables);
            which[b] += 1;
        }
        if on {
            self.press += if draw.bass || draw.percussion { 2 } else { 1 };
        } else {
            // A panel edit may have changed the trigger mode or harmonic
            // while this key was held. Release any surviving old contacts.
            for c in &mut self.contacts {
                if c.decay != 0. && c.decay != 0.99 && c.key as usize == key && c.live() {
                    c.key_up(self.frame);
                }
            }
        }
        self.held[key] = on;
    }
    fn refresh(
        &mut self,
        held: &[u16; 128],
        changes: &super::KeyChanges,
        draw: Draw,
        weights: &Weights,
        frame: usize,
    ) {
        let t = &weights.wheels;
        self.frame = frame;
        let same = draw == self.draw;
        self.draw.settings = draw.settings;
        let mut changed = !same;
        for (key, on) in changes.changes() {
            if self.held[key] != on {
                self.event(key, on, if on { draw } else { self.draw }, weights);
                changed = true;
            }
        }
        for (k, &mask) in held.iter().enumerate() {
            if self.held[k] && mask == 0 {
                self.event(k, false, self.draw, weights);
                changed = true;
            }
        }
        for (k, &mask) in held.iter().enumerate() {
            if !self.held[k] && mask != 0 {
                self.event(k, true, draw, weights);
                changed = true;
            }
        }
        if !changed {
            return;
        }
        self.draw = draw;
        let mut loads = [0usize; COUNT];
        let mut sum = [0; 2];
        self.direct = SILENCE;
        for (key, &on) in self.held.iter().enumerate() {
            if !on {
                continue;
            }
            let n = if draw.bass {
                8
            } else if draw.percussion && !draw.poly {
                11
            } else {
                9
            };
            for stop in &draw.stops(key, weights)[..n] {
                loads[stop.wheel] += 1;
                sum[stop.bus] += stop.amount;
                self.direct[stop.wheel][stop.bus] += stop.amount;
            }
        }
        self.sums = [t.gain(sum[0], false), t.gain(sum[1], !draw.bass)];
        for (wheel, load) in loads.into_iter().enumerate() {
            // The isolated slot starts at zero. Even a closed drawbar
            // connects a pickup, which keeps its idle gain after key-up.
            if load != 0 || self.load[wheel] != 0. {
                self.load[wheel] = t.load[wheel][load.min(63)];
            }
        }
        if draw.settings.mode != 0 || self.leak != SILENCE {
            self.pending = Some(wait_for_refresh(frame));
        } else {
            self.pending = None;
        }
        self.set_levels(t);
    }
    fn set_levels(&mut self, t: &Tables) {
        self.n = 0;
        for wheel in 0..COUNT {
            for b in 0..2 {
                let sum = self.direct[wheel][b] + self.leak[wheel][b];
                let value = if self.draw.settings.high {
                    (sum as f32 * t.high[wheel]) as i32
                } else {
                    sum
                };
                self.levels[wheel][b] = value as f32 / Q as f32;
            }
            if self.levels[wheel] != [0.; 2] {
                self.active[self.n] = wheel;
                self.n += 1;
            }
        }
    }
    fn read(&mut self, phase: &[u32; 12], t: &Tables) -> [f32; 2] {
        if let Some(remaining) = self.pending {
            if remaining == 0 {
                self.leak = bleed(t, self.draw, &self.direct);
                self.pending = None;
                self.set_levels(t);
            } else {
                self.pending = Some(remaining - 1);
            }
        }
        let sample = |w: usize| t.oscillator(w, phase[w % 12]) * self.load[w];
        let mut bus = [0.; 2];
        for &w in &self.active[..self.n] {
            let x = sample(w);
            bus[0] += x * self.levels[w][0];
            bus[1] += x * self.levels[w][1];
        }
        let mut trigger = 0.;
        let mut bass_contact = 0.;
        for c in &mut self.contacts {
            if !c.live() {
                continue;
            }
            let pos = c.position();
            let gain = c.level * t.curves[c.curve][pos];
            if c.id == 11 {
                // The percussion trigger reads a half-scale constant on
                // the first frame of each pair, zero on the second.
                if pos & 1 == 0 {
                    trigger = 0.5 * gain;
                }
                continue;
            }
            if self.draw.bass && c.bus == 0 {
                bass_contact += gain * sample(c.wheel);
            } else {
                bus[c.bus] += gain * sample(c.wheel);
            }
        }
        // Only the 16' transient is read at the two-frame control rate.
        if !self.odd {
            self.bass_contact = bass_contact;
        }
        if self.draw.bass {
            bus[0] += self.bass_contact;
        }
        self.odd = !self.odd;
        bus[1] += trigger - self.trigger;
        self.trigger = trigger;
        bus
    }
}
#[derive(Default, Clone)]
struct Scanner {
    phase: u64,
    pickup: [f32; 9],
    allpass: [Section; 8],
    delay: [[f32; 2]; 18],
    tone: [Section; 4],
    last: f32,
    wet: f32,
    mode: u8,
}
impl Scanner {
    fn update(&mut self, t: &Tables) {
        // Four staggered lobes sweep the 16 positions. The two ends
        // each see a single contact, the seven inner taps see two.
        self.phase = (self.phase + 0x2a454d * 2) & 0x3ffffffff;
        self.pickup.fill(0.);
        for i in 0..4 {
            let phase = self.phase + (((3 - i) as u64) << 30);
            let slot = (((phase >> 32) as usize) * 4 + i) & 15;
            let j = ((phase >> 25) & 127) as usize;
            let f = (phase & 0x1ffffff) as f32 / 33554432.;
            let pulse = t.pulse[j] + (t.pulse[j + 1] - t.pulse[j]) * f;
            self.pickup[slot.min(16 - slot)] += pulse;
        }
    }
    fn process(&mut self, x: f32, mode: Option<u8>, bass: bool, t: &Tables, at: usize) -> f32 {
        if at & 1 == 0 {
            self.update(t);
        }
        if let Some(k) = mode {
            self.mode = k.min(5);
        }
        self.wet += ((mode.is_some() as u8 as f32) - self.wet) * 0.01;
        if self.wet < 1e-7 && mode.is_none() {
            return x;
        }
        let side = at & 1;
        let mut taps = [0.; 19];
        taps[0] = x;
        let mut k = 0;
        for (i, pair) in self.delay.iter_mut().enumerate() {
            let sample = if matches!(i, 0 | 1 | 5 | 8 | 11 | 12 | 15 | 17) {
                let z =
                    self.allpass[k].process(taps[i] as f64, [0.81, -0.976959, 1., -0.976959, 0.81]);
                k += 1;
                z as f32
            } else {
                taps[i]
            };
            taps[i + 1] = std::mem::replace(&mut pair[side], sample);
        }
        let mut sum = 0.;
        for (j, &p) in t.taps[self.mode as usize / 2].iter().enumerate() {
            sum += taps[p] * self.pickup[j];
        }
        let vib = (self.mode & 1 == 0) as usize;
        let dry = if vib == 1 {
            0.
        } else if bass {
            1.
        } else {
            0.7
        };
        let mut y = sum as f64;
        for (j, section) in self.tone.iter_mut().enumerate() {
            y = section.process(y, t.vibrato[vib][j]);
            if j == 0 {
                y += dry * x as f64;
            }
        }
        let wet = std::mem::replace(&mut self.last, y as f32);
        x + (wet - x) * self.wet
    }
}

#[derive(Default, Clone)]
struct Pickup {
    scan: Scanner,
    main: Filter,
    attack: Filter,
    pre: [Section; 3],
    delayed: f32,
    bass: Section,
    swell: Section,
    expression: f32,
}
impl Pickup {
    fn process(
        &mut self,
        parts: [f32; 2],
        sums: [f32; 2],
        t: &Tables,
        reg: Registration,
        at: usize,
        env: f32,
        pedal: f32,
    ) -> f32 {
        let [x, w] = parts;
        let bass = reg.model == Model::Bass;
        let load = 1. - sums[0] * 0.84;
        let combined = if bass {
            let mixed = self.bass.process(x as f64, BASS) as f32 + w;
            let dry = 2. * self.main.process(mixed, &t.response[0], at);
            self.scan.process(dry, reg.vibrato, true, t, at) * load
        } else {
            let dry = self.scan.process(x, reg.vibrato, false, t, at);
            let dry = self.main.process(dry * load, &t.response[0], at) * 0.7;
            let dip = if reg.percussion && !reg.soft { 0.7 } else { 1. };
            let a = self.pre[0].process(w as f64, [0.5719, -1., 0.4282, -1.8654, 0.8656]);
            let a = std::mem::replace(&mut self.delayed, (a - 16. * a * a * a) as f32);
            let b = self.pre[1].process(a as f64, [0.5361, -1., 0.464, -1.7485, 0.7486]);
            let strength =
                if reg.soft { 0.080236316 } else { 0.3480413 } * if reg.fast { 1.45 } else { 1. };
            // This second stage is asymmetric. The even harmonic is a
            // measured component of the isolated percussion output.
            let hit = (b - 2. * b * b) as f32 * strength * env;
            let soft = self.pre[2].process(hit as f64, PERC) as f32;
            let part = if reg.soft { soft } else { hit };
            let hit = self
                .attack
                .process(part * (1. - sums[1] * 0.084), &t.response[1], at);
            dip * dry + hit * 16.
        };
        let post = 8. * combined;
        self.expression += (pedal - self.expression) * 0.01;
        let lp = self.swell.process(post as f64, SWELL) as f32;
        lp + self.expression * (post - lp)
    }
}

const TAPS: usize = 64;
const HISTORY: usize = TAPS / 2 - 1;
const PHASES: usize = 128;
const RATES: [f32; 7] = [CLOCK as f32, 32000., 24000., 22050., 16000., 11025., 8000.];
type Kernels = [Vec<[f32; TAPS]>; RATES.len()];

fn kernels() -> &'static Kernels {
    use std::f64::consts::PI;
    use std::sync::OnceLock;
    static KERNELS: OnceLock<Kernels> = OnceLock::new();
    fn sinc(x: f64) -> f64 {
        if x == 0. {
            1.
        } else {
            x.sin() / x
        }
    }
    KERNELS.get_or_init(|| {
        RATES.map(|rate| {
            let cutoff = rate as f64 / CLOCK;
            (0..=PHASES)
                .map(|p| {
                    let h: [f64; TAPS] = std::array::from_fn(|k| {
                        let x = (k as f64 - HISTORY as f64 - p as f64 / PHASES as f64) * PI;
                        sinc(x * cutoff) * sinc(x / (TAPS / 2) as f64)
                    });
                    let dc = h.iter().sum::<f64>();
                    h.map(|v| (v / dc) as f32)
                })
                .collect()
        })
    })
}

/// A symmetric sinc needs source frames that can cross an
/// incoming key or controller event, so render that portion on a temporary
/// copy. Only the frames belonging to this span advance the actual engine.
#[derive(Default)]
pub(super) struct Output {
    past: [f32; HISTORY],
    pos: f64,
}
impl Output {
    fn interp(v: &[f32; TAPS], bank: &[[f32; TAPS]], pos: f64) -> f32 {
        let phase = pos * PHASES as f64;
        let k = phase as usize;
        let f = (phase - k as f64) as f32;
        let a = &bank[k];
        let b = &bank[k + 1];
        let mut sums = [0.; 8];
        for i in 0..TAPS {
            sums[i % 8] += v[i] * (a[i] + f * (b[i] - a[i]));
        }
        sums.iter().sum()
    }
    fn push(&mut self, value: f32) {
        self.past.copy_within(1.., 0);
        self.past[HISTORY - 1] = value;
    }
    pub(super) fn render<G: Clone>(
        &mut self,
        sr: f32,
        n: usize,
        g: &mut G,
        mut pull: impl FnMut(&mut G) -> f32,
        mut emit: impl FnMut(f32),
    ) {
        if n == 0 {
            return;
        }
        if sr == CLOCK as f32 && self.pos == 0. {
            for _ in 0..n {
                let value = pull(g);
                self.push(value);
                emit(value);
            }
            return;
        }
        let step = CLOCK / sr as f64;
        let mut pos = self.pos;
        let mut end = 0usize;
        // Use the same accumulation order regardless of block size.
        for _ in 0..n {
            self.pos += step;
            while self.pos >= 1. {
                self.pos -= 1.;
                end += 1;
            }
        }
        let bank = &kernels()[RATES
            .iter()
            .position(|&r| sr >= r)
            .unwrap_or(RATES.len() - 1)];
        let mut window = [0.; TAPS];
        window[..HISTORY].copy_from_slice(&self.past);
        let mut preview = None;
        let mut next = |index: usize| {
            if index < end {
                let value = pull(g);
                self.push(value);
                value
            } else {
                pull(preview.get_or_insert_with(|| g.clone()))
            }
        };
        for (i, item) in window[HISTORY..].iter_mut().enumerate() {
            *item = next(i);
        }
        let mut at = TAPS - HISTORY;
        for _ in 0..n {
            while pos >= 1. {
                window.copy_within(1.., 0);
                window[TAPS - 1] = next(at);
                at += 1;
                pos -= 1.;
            }
            emit(Self::interp(&window, bank, pos));
            pos += step;
        }
        for i in at..end {
            next(i);
        }
    }
}

#[derive(Clone)]
struct Generator {
    stops: Stops,
    pickup: Pickup,
    phase: [u32; 12],
    at: usize,
    env: f64,
}
impl Default for Generator {
    fn default() -> Self {
        Self {
            stops: Default::default(),
            pickup: Default::default(),
            phase: [0; 12],
            at: 0,
            env: 1.,
        }
    }
}

#[derive(Default)]
pub(super) struct Mono {
    stream: Output,
    level: Option<f32>,
}

impl Mono {
    pub(super) fn mix<G: Clone>(
        &mut self,
        sr: f32,
        l: &mut [f32],
        r: &mut [f32],
        level: f32,
        g: &mut G,
        pull: impl FnMut(&mut G) -> f32,
    ) {
        let amount = 1. - (-700. / sr).exp();
        let gain = self.level.get_or_insert(level);
        let mut out = l.iter_mut().zip(r);
        self.stream.render(sr, out.len(), g, pull, |y| {
            let (left, right) = out.next().unwrap();
            *gain += (level - *gain) * amount;
            *left += y * *gain;
            *right += y * *gain;
        });
    }
}

pub(super) fn pedal(swell: f32) -> f32 {
    (swell * (520. * 127. * 127. / Q) as f32).clamp(0., 1.)
}

#[derive(Default)]
pub(super) struct Engine {
    generator: Generator,
    output: Mono,
}

impl Engine {
    pub(super) fn reset(&mut self) {
        *self = Self::default();
    }
    pub(super) fn render(
        &mut self,
        weights: &Weights,
        reg: Registration,
        bars: [usize; 9],
        held: &[u16; 128],
        changes: &super::KeyChanges,
        poly: bool,
        settings: Settings,
        swell: f32,
        sr: f32,
        l: &mut [f32],
        r: &mut [f32],
        level: f32,
    ) {
        let bass = reg.model == Model::Bass;
        let t = &weights.wheels;
        let draw = Draw {
            bass,
            bars,
            percussion: reg.percussion,
            third: reg.third,
            poly: reg.percussion && poly,
            fast: reg.fast,
            settings,
        };
        let g = &mut self.generator;
        g.stops.refresh(held, changes, draw, weights, g.at);
        let pitch = 2f64.powf(reg.bend as f64 / 6.);
        let inc = t.inc.map(|step| (step as f64 * pitch).round() as u32);
        let decay = if reg.fast {
            [0.9999399185180664, -0.000054955482482910156]
        } else {
            [0.9999899864196777, -0.00002288818359375]
        };
        let pedal = pedal(swell);
        self.output.mix(sr, l, r, level, g, |g| {
            for (p, s) in g.phase.iter_mut().zip(inc) {
                *p = p.wrapping_add(s);
            }
            let parts = g.stops.read(&g.phase, t);
            if g.stops.count > 0 && reg.percussion && !poly {
                g.env = state_word(state_word(g.env * decay[0]) + decay[1]).max(-1.);
            } else if g.env < 1. {
                g.env = state_word(state_word(g.env * 0.9991199970245361) + 0.000889897346496582)
                    .min(1.);
            }
            let env = if poly {
                1.
            } else {
                g.env.max(0.).powi(2) as f32
            };
            let y = g
                .pickup
                .process(parts, g.stops.sums, t, reg, g.at, env, pedal);
            g.at = g.at.wrapping_add(1);
            y
        });
    }
}
