//! Pipe stops share a 92-pitch oscillator bank. A detuned registration
//! changes its two phase steps per pitch, not a downstream delay line.
use super::{
    registration::fold,
    wheels::{checked, pedal, word, Mono, LEVEL},
    KeyChanges, Model, Registration, RANKS,
};

const PIPES: usize = 92;
const Q: f32 = 8388608.;
const RELEASE: f32 = 35832. / Q;
const KEEP: f32 = f32::from_bits(0x3f7d70a3);

pub(super) struct Tables {
    steps: [[[u32; 2]; PIPES]; 2],
    wave: [Vec<f32>; 2],
    attack: [[f32; PIPES]; 2],
}

impl Tables {
    pub(super) fn read(code: &[u8], shift: usize) -> Option<Self> {
        let hi = if shift == 0 { 0 } else { 0x3a0 };
        let wave = checked(code, 0x4808b4 + hi, 32768, 0x33cbd8ee)?;
        let inc = [
            checked(code, 0x444188 + hi, 736, 0x4a7cf1b5)?,
            checked(code, 0x443ea8 + hi, 736, 0x43e9196d)?,
        ];
        let attack = [
            checked(code, 0x282f18 + shift, 368, 0x79d23bbd)?,
            checked(code, 0x283088 + shift, 368, 0xdd2d062d)?,
        ];
        Some(Self {
            steps: inc.map(|raw| {
                std::array::from_fn(|n| {
                    std::array::from_fn(|side| {
                        let step = word(raw, 2 * n + side) << 8;
                        ((step as u64 * 0x3fa02a00 + (1 << 30)) >> 31) as u32
                    })
                })
            }),
            wave: std::array::from_fn(|kind| {
                (0..4096)
                    .map(|i| f32::from_bits(word(wave, 2 * i + kind)))
                    .collect()
            }),
            attack: attack.map(|raw| std::array::from_fn(|n| word(raw, n) as f32 / Q)),
        })
    }
}

#[derive(Clone, Copy, Default)]
struct Voice {
    source: f32,
    keep: f32,
    gain: f32,
}
#[derive(Clone)]
struct Generator {
    phase: [[u32; 2]; PIPES],
    voice: [Voice; PIPES],
    matrix: [f32; 2],
    volume: f32,
}
impl Default for Generator {
    fn default() -> Self {
        Self {
            phase: [[0; 2]; PIPES],
            voice: [Voice::default(); PIPES],
            matrix: [0.; 2],
            volume: 0.,
        }
    }
}

#[derive(Default)]
pub(super) struct Engine {
    g: Generator,
    out: Mono,
    bars: Option<[usize; 9]>,
    keys: [u64; 2],
}

impl Engine {
    fn refresh(
        &mut self,
        held: &[u16; 128],
        changes: &KeyChanges,
        bars: [usize; 9],
        attack: &[f32; PIPES],
    ) {
        let masks = std::array::from_fn(|b| {
            held[b * 64..b * 64 + 64]
                .iter()
                .enumerate()
                .fold(0, |mask, (i, &v)| mask | (((v != 0) as u64) << i))
        });
        let edited = self.bars != Some(bars);
        if !edited && self.keys == masks && changes.n == 0 {
            return;
        }
        let mut level = [0; PIPES];
        let mut touched = [None; PIPES];
        let ranks = |key: usize| RANKS.map(|r| fold(key as i32 - 24 + r, 0, 90));
        for (key, &mask) in held.iter().enumerate() {
            if mask == 0 {
                continue;
            }
            for (j, n) in ranks(key).into_iter().enumerate() {
                level[n] += LEVEL[bars[j]];
                if bars[j] != 0 && self.keys[key / 64] & (1u64 << (key % 64)) == 0 {
                    touched[n] = Some(true);
                }
            }
        }
        for (key, down) in changes.changes() {
            for (j, n) in ranks(key).into_iter().enumerate() {
                if bars[j] != 0 {
                    touched[n] = Some(down);
                }
            }
        }
        for (n, v) in self.g.voice.iter_mut().enumerate() {
            if edited
                || touched[n].is_some()
                || (masks != self.keys && changes.n == changes.edges.len())
            {
                let a = if touched[n] == Some(true) {
                    attack[n]
                } else {
                    RELEASE
                };
                v.source = (level[n] * 2032) as f32 / Q * a;
                v.keep = 1. - a;
            }
        }
        self.bars = Some(bars);
        self.keys = masks;
    }

    pub(super) fn render(
        &mut self,
        t: &Tables,
        reg: Registration,
        bars: [usize; 9],
        held: &[u16; 128],
        changes: &KeyChanges,
        swell: f32,
        sr: f32,
        l: &mut [f32],
        r: &mut [f32],
        level: f32,
    ) {
        let kind = usize::from(reg.model == Model::Pipe2);
        self.refresh(held, changes, bars, &t.attack[kind]);
        let detune = reg.vibrato.is_some();
        let wave = &t.wave[kind];
        let mut inc = t.steps[detune as usize];
        if reg.bend != 0. {
            let pitch = 2f64.powf(reg.bend as f64 / 6.);
            for i in inc.iter_mut().flatten() {
                *i = (*i as f64 * pitch).round() as u32;
            }
        }
        // The layer client selects a single output lane. Both detuned
        // copies feed this lane, with no energy in the second slot.
        let matrix = if detune {
            [0.75, 0.75]
        } else {
            [1. - 1. / Q, 0.]
        };
        let target = pedal(swell);
        let drive = target - target * KEEP;
        self.out.mix(sr, l, r, level, &mut self.g, |g| {
            let mut partials = [[0.; 2]; 2];
            for (i, (p, step)) in g.phase.iter_mut().zip(&inc).enumerate() {
                for j in 0..2 {
                    p[j] = p[j].wrapping_add(step[j]);
                }
                let v = &mut g.voice[i];
                if v.source == 0. && v.gain == 0. {
                    continue;
                }
                v.gain = v.source + v.gain * v.keep;
                if v.gain < 1e-23 {
                    v.gain = 0.;
                }
                for j in 0..2 {
                    partials[i & 1][j] += v.gain * wave[(p[j] >> 20) as usize];
                }
            }
            let mut sum = 0.;
            for j in 0..2 {
                g.matrix[j] = matrix[j] * 0.01 + g.matrix[j] * KEEP;
                sum += (partials[0][j] + partials[1][j]) * g.matrix[j];
            }
            g.volume = drive + g.volume * KEEP;
            sum * g.volume
        });
    }
}
