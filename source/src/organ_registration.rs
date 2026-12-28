use super::Organ;
use drawbar_format::{bits::Packed, formats::ns4::OrganLayer};

// Key-by-rank attenuations and generator tables from a local CODE segment.
pub(crate) struct Weights {
    pub(super) wheels: super::wheels::Tables,
    pub(super) pipes: Option<super::pipes::Tables>,
    pub(super) vox: Option<super::vox::Tables>,
    pub(super) farfisa: Option<super::farfisa::Tables>,
    pub b3: [u8; 128 * 9],
    pub percussion: [u8; 128 * 2],
    pub bass: [u8; 85 * 8],
}
impl Weights {
    pub(crate) fn read(data: &[u8]) -> Option<Self> {
        fn column<const N: usize>(data: &[u8], start: usize) -> Option<[u8; N]> {
            let mut result = [0u8; N];
            for (item, word) in result
                .iter_mut()
                .zip(data.get(start..start + N * 4)?.chunks_exact(4))
            {
                *item = u32::from_le_bytes(word.try_into().ok()?).try_into().ok()?;
            }
            (result.iter().any(|x| *x != 0)).then_some(result)
        }
        let shift = if super::wheels::checked(data, 0x280d44, 4608, 0xb562722c).is_some() {
            0x368
        } else {
            0
        };
        super::wheels::checked(data, 0x2809dc + shift, 4608, 0xb562722c)?;
        super::wheels::checked(data, 0x27bc7c + shift, 1024, 0x4244572f)?;
        super::wheels::checked(data, 0x27ecdc + shift, 2720, 0x6ec5b2ae)?;
        Some(Self {
            wheels: super::wheels::Tables::read(data, shift)?,
            pipes: super::pipes::Tables::read(data, shift),
            vox: super::vox::Tables::read(data, shift),
            farfisa: super::farfisa::Tables::read(data, shift),
            b3: column(data, 0x2809dc + shift)?,
            percussion: column(data, 0x27bc7c + shift)?,
            bass: column(data, 0x27ecdc + shift)?,
        })
    }
}

#[derive(Default, Clone, Copy, PartialEq, Debug)]
pub(super) enum Model {
    #[default]
    B3,
    Vox,
    Farfisa,
    Pipe1,
    Pipe2,
    Bass,
}
#[derive(Default, Clone, Copy)]
pub(super) struct Registration {
    pub model: Model,
    pub vibrato: Option<u8>,
    pub percussion: bool,
    pub third: bool,
    pub fast: bool,
    pub soft: bool,
    pub offsets: [f32; 9],
    pub bend: f32,
}

impl Organ {
    pub(crate) fn registration(&mut self, o: &OrganLayer, packed: u8, cc: [f32; 3], bend: f32) {
        let model = match o.model.to_bits() {
            1 => Model::Vox,
            2 => Model::Farfisa,
            3 => Model::Pipe1,
            4 => Model::Pipe2,
            5 => Model::Bass,
            _ => Model::B3,
        };
        let vibrato = o.vib_chorus_enabled.then_some(match model {
            Model::Vox => ((packed >> 2) & 3).min(2),
            Model::Farfisa => packed & 3,
            _ => (packed >> 4).min(5),
        });
        // Unlike the 8-bit volume controls, all inactive 5-bit drawbar
        // offsets in the artist corpus are 8 (range -8..+8).
        let morph = |w: u8, a: u8, p: u8| {
            (w as f32 - 8.) * cc[0] + (a as f32 - 8.) * cc[1] + (p as f32 - 8.) * cc[2]
        };
        let offsets = [
            morph(
                o.drawbar_1_wheel.as_u8(),
                o.drawbar_1_aftertouch.as_u8(),
                o.drawbar_1_ctrl_pedal.as_u8(),
            ),
            morph(
                o.drawbar_2_wheel.as_u8(),
                o.drawbar_2_aftertouch.as_u8(),
                o.drawbar_2_ctrl_pedal.as_u8(),
            ),
            morph(
                o.drawbar_3_wheel.as_u8(),
                o.drawbar_3_aftertouch.as_u8(),
                o.drawbar_3_ctrl_pedal.as_u8(),
            ),
            morph(
                o.drawbar_4_wheel.as_u8(),
                o.drawbar_4_aftertouch.as_u8(),
                o.drawbar_4_ctrl_pedal.as_u8(),
            ),
            morph(
                o.drawbar_5_wheel.as_u8(),
                o.drawbar_5_aftertouch.as_u8(),
                o.drawbar_5_ctrl_pedal.as_u8(),
            ),
            morph(
                o.drawbar_6_wheel.as_u8(),
                o.drawbar_6_aftertouch.as_u8(),
                o.drawbar_6_ctrl_pedal.as_u8(),
            ),
            morph(
                o.drawbar_7_wheel.as_u8(),
                o.drawbar_7_aftertouch.as_u8(),
                o.drawbar_7_ctrl_pedal.as_u8(),
            ),
            morph(
                o.drawbar_8_wheel.as_u8(),
                o.drawbar_8_aftertouch.as_u8(),
                o.drawbar_8_ctrl_pedal.as_u8(),
            ),
            morph(
                o.drawbar_9_wheel.as_u8(),
                o.drawbar_9_aftertouch.as_u8(),
                o.drawbar_9_ctrl_pedal.as_u8(),
            ),
        ];
        self.reg = Registration {
            model,
            vibrato,
            // The stored targets survive Preset -> Drawbar Live -> Preset,
            // but Live uses the physical drawbars alone (Stage 4 manual p. 39).
            offsets: if o.preset_enabled { offsets } else { [0.; 9] },
            percussion: model == Model::B3 && o.percussion_enabled,
            third: o.percussion_harmonic_3rd_enabled,
            fast: o.percussion_decay_fast_enabled,
            soft: o.percussion_volume_soft_enabled,
            // Full two-semitone stick travel plus up to 50 cents of system tuning.
            bend: bend.clamp(-1.25, 1.25),
        }
    }
}

// B3 generator first-write gain times pickup/tail response, interpolated
// over semitone positions and normalized to C4. This only models magnitude.
fn taper(w: usize, curve: &[(usize, f32)]) -> f32 {
    for pair in curve.windows(2) {
        let [(a, x), (b, y)] = [pair[0], pair[1]];
        if w <= b {
            return x + (y - x) * (w.saturating_sub(a) as f32 / (b - a) as f32);
        }
    }
    curve.last().unwrap().1
}
fn pickup(w: usize) -> f32 {
    taper(
        w,
        &[
            (12, 2.06),
            (19, 1.58),
            (24, 1.48),
            (31, 1.25),
            (36, 1.),
            (45, 0.9),
            (48, 0.81),
            (60, 0.59),
            (72, 0.42),
            (84, 0.31),
            (88, 0.28),
        ],
    )
}
pub(super) fn fold(mut wheel: i32, low: i32, high: i32) -> usize {
    while wheel < low {
        wheel += 12;
    }
    while wheel > high {
        wheel -= 12;
    }
    wheel as usize
}

use super::{RANKS, WHEELS};
pub(super) struct Targets {
    pub main: [f32; WHEELS],
    pub attack: [f32; WHEELS],
    pub bars: [usize; 9],
}
impl Organ {
    pub(super) fn bars(&self, bars: &[u8]) -> [usize; 9] {
        std::array::from_fn(|i| {
            (bars[i] as f32 + self.reg.offsets[i]).round().clamp(0., 8.) as usize
        })
    }
    pub(super) fn draw(&self, bars: &[u8]) -> Targets {
        let reg = self.reg;
        let bars = self.bars(bars);
        let mut t = Targets {
            main: [0.; WHEELS],
            attack: [0.; WHEELS],
            bars,
        };
        let raw = bars.map(|v| [0., 3., 6., 13., 22., 39., 62., 87., 127.][v]);
        let dip = if reg.percussion && !reg.soft { 0.7 } else { 1. };
        for (key, &mask) in self.held.iter().enumerate() {
            if mask == 0 {
                continue;
            }
            let note = key as i32 - 24;
            match reg.model {
                Model::B3 => {
                    for (k, offset) in RANKS.iter().enumerate() {
                        let w = fold(note + offset, 12, 88);
                        // 132 is approximately a full 8' C4 key taper.
                        let weight = self
                            .weights
                            .as_ref()
                            .map_or(1., |d| d.b3[9 * key + k] as f32 / 132.);
                        t.main[w] += (raw[k] / 127.) * weight * dip * pickup(w);
                    }
                    // Percussion has its own output window. Its ring does
                    // not follow the 8' foldback at the keyboard extremes.
                    let ring = note + if reg.third { 7 } else { 0 };
                    if reg.percussion && (self.poly || self.struck[key]) && (0..=78).contains(&ring)
                    {
                        let w = ring as usize + 12;
                        let weight = self.weights.as_ref().map_or(1., |d| {
                            d.percussion[key * 2 + reg.third as usize] as f32 / 132.
                        });
                        let response = taper(
                            ring as usize,
                            &[
                                (0, 0.25),
                                (12, 1.05),
                                (24, 2.43),
                                (36, 4.27),
                                (48, 5.82),
                                (54, 6.08),
                                (66, 5.44),
                                (78, 4.44),
                            ],
                        );
                        // A second contact on a running wheel lowers its amplitude.
                        t.attack[w] += weight * pickup(w) * response * 0.80;
                    }
                }
                Model::Bass => {
                    // The 16' and 8' stops feed two and six partials. The
                    // former replaces harmonic two by three starting at C3.
                    let a = raw[0];
                    let b = raw[1];
                    let partials = [
                        (-12, 0.55 * a),
                        (if key < 48 { 0 } else { 7 }, 0.70 * a),
                        (0, (0.35 * a).trunc() + (0.75 * b).trunc()),
                        (12, (0.28 * a).trunc() + (0.6 * b).trunc()),
                        (19, 1.1 * b),
                        (24, 0.84 * b),
                        (28, 0.53 * b),
                        (31, 0.35 * b),
                    ];
                    for (j, (offset, level)) in partials.into_iter().enumerate() {
                        let w = fold(note + offset, 0, if j < 2 { 43 } else { 67 });
                        let row = key.clamp(24, 108) - 24;
                        let weight = self
                            .weights
                            .as_ref()
                            .map_or(1., |d| d.bass[row * 8 + j] as f32 / 132.);
                        t.main[w] += level.trunc() / 127. * weight * pickup(w);
                    }
                }
                Model::Vox => {
                    const MIXTURES: [&[i32]; 7] = [
                        &[-12],
                        &[0],
                        &[12],
                        &[24],
                        &[7, 28],
                        &[19, 24, 36],
                        &[31, 36, 40, 48],
                    ];
                    for (k, stops) in MIXTURES.iter().enumerate() {
                        let level =
                            [0., 0.075, 0.10, 0.125, 0.15, 0.175, 0.20, 0.225, 0.2475][bars[k]];
                        for interval in *stops {
                            t.main[fold(note + interval, 0, 90)] += level / 0.2475;
                        }
                    }
                }
                Model::Farfisa => {
                    // The divider generates all four footages from the 16' row.
                    t.main[fold(note - 12, 0, 85)] += 1.;
                }
                Model::Pipe1 | Model::Pipe2 => {
                    for (k, offset) in RANKS.iter().enumerate() {
                        t.main[fold(note + offset, 0, 90)] += raw[k] / 127.;
                    }
                }
            }
        }
        if matches!(reg.model, Model::B3 | Model::Bass) {
            self.approximate_wheels(&mut t.main);
            if reg.percussion {
                self.approximate_wheels(&mut t.attack);
            }
        }
        t
    }
    // No matching local CODE segment. Approximate the measured High
    // shelf and spread a small fraction onto nearby octaves. The full
    // engine uses individual coupling coefficients and pickup history.
    fn approximate_wheels(&self, levels: &mut [f32; WHEELS]) {
        if self.tonewheel.mode != 0 {
            let source = *levels;
            let scale = if self.tonewheel.mode == 1 {
                0.0006
            } else {
                0.0024
            };
            for (i, &level) in source.iter().enumerate() {
                if level == 0. {
                    continue;
                }
                for (d, gain) in [(-24, 0.9), (-12, 1.), (-5, 1.), (12, 0.2), (48, 1.)] {
                    if d > 12 && self.tonewheel.mode == 1 {
                        continue;
                    }
                    let k = i as i32 + d;
                    if (12..WHEELS as i32).contains(&k) {
                        levels[k as usize] += level * scale * gain;
                    }
                }
            }
        }
        if self.tonewheel.high {
            for (j, y) in levels.iter_mut().enumerate() {
                if *y != 0. {
                    let x = (440. / 1849.) * 2f32.powf((j as f32 - 45.) / 12.);
                    *y *= ((1. + 0.436f32.powi(2) * x * x) / (1. + x * x)).sqrt();
                }
            }
        }
    }
}
