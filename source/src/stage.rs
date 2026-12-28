//! Stage 4 performance model. Indices: Organ A/B, Piano A/B, Synth A/B/C.
//! Zone masks use bit 0 for the lowest zone. No allocation on the note path.
pub const FX_BUS: [usize; 7] = [0, 0, 1, 2, 3, 4, 5];
const SECTION: [usize; 7] = [0, 0, 1, 1, 2, 2, 2];
pub const NOTES: [u8; 11] = [36, 41, 48, 53, 60, 65, 72, 77, 84, 89, 96];

#[derive(Clone, Copy)]
pub struct Split {
    pub note: u8,
    pub width: u8,
}
impl Split {
    fn high(self, key: u8) -> f32 {
        if self.width == 0 {
            return (key >= self.note) as u8 as f32;
        }
        // Widths are documented, curve and overlap handling are provisional.
        (0.5 + (key as f32 - self.note as f32) / (2. * self.width as f32)).clamp(0., 1.)
    }
}
#[derive(Clone, Copy)]
pub struct Scene {
    pub sections: u8,
    pub layers: u8,
}
pub struct Program {
    pub scenes: [Scene; 2],
    pub splits: [Option<Split>; 3],
    pub zones: [u8; 7],
}
impl Program {
    pub fn gains(&self, scene_ii: bool, key: u8) -> [f32; 7] {
        let scene = self.scenes[scene_ii as usize];
        let mut weights = [0.; 4];
        let mut rest = 1.0_f32;
        let mut first = 0;
        // Inactive boundaries join adjacent zones. A layer assigned to both
        // sides of a split must never be triggered twice.
        let mut merged = [0u8; 4];
        for i in 0..4 {
            merged[first] |= 1 << i;
            let upper = if i == 3 {
                0.
            } else if let Some(s) = self.splits[i] {
                rest.min(s.high(key))
            } else {
                continue;
            };
            weights[first] = rest - upper;
            rest = upper;
            first = i + 1;
        }
        std::array::from_fn(|i| {
            if scene.sections & (1 << SECTION[i]) == 0 || scene.layers & (1 << i) == 0 {
                return 0.;
            }
            if self.splits.iter().all(Option::is_none) {
                return 1.;
            }
            (0..4)
                .filter(|&z| merged[z] & self.zones[i] != 0)
                .map(|z| weights[z])
                .sum()
        })
    }
}

#[derive(Default, Clone, Copy)]
pub struct Nrpn {
    state: Option<(u8, Option<u8>, Option<u8>)>,
}
/// Use one decoder per MIDI channel. Accept complete Nord packets (manual p. 68).
/// Unrelated CCs, including Amp/EQ Drive (101), remain available to the caller.
impl Nrpn {
    pub fn push(&mut self, cc: u8, value: u8) -> Option<(u8, u8, u16)> {
        if value > 127 {
            self.state = None;
            return None;
        }
        match (cc, self.state) {
            (99, _) => self.state = Some((value, None, None)),
            (98, Some((a, None, _))) => self.state = Some((a, Some(value), None)),
            (6, Some((a, Some(b), _))) => self.state = Some((a, Some(b), Some(value))),
            (38, Some((a, Some(b), Some(high)))) => {
                self.state = None;
                return Some((a, b, ((high as u16) << 7) | value as u16));
            }
            (98 | 38 | 6 | 121, _) => self.state = None,
            _ => (),
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture(layers: [u8; 2], note: u8, width: u8) -> Program {
        Program {
            scenes: layers.map(|layers| Scene {
                sections: 7,
                layers,
            }),
            splits: [None, (note != 0).then_some(Split { note, width }), None],
            zones: [15, 15, 12, 3, 3, 3, 3],
        }
    }
    #[test]
    fn split_with_organ() {
        let p = fixture([20, 21], 60, 0);
        assert_eq!(p.gains(false, 59), [0., 0., 0., 0., 1., 0., 0.]);
        assert_eq!(p.gains(true, 60), [1., 0., 1., 0., 0., 0., 0.]);
        assert_eq!(p.gains(true, 59), [1., 0., 0., 0., 1., 0., 0.]);
    }
    #[test]
    fn sample_layers() {
        let p = fixture([112, 33], 60, 6);
        assert_eq!(p.gains(false, 54), [0., 0., 0., 0., 1., 1., 1.]);
        assert_eq!(p.gains(true, 60), [1., 0., 0., 0., 0., 0.5, 0.]);
        assert_eq!(p.gains(false, 66), [0.; 7]);
    }
    #[test]
    fn layering_and_scenes() {
        let mut p = fixture([4, 12], 0, 0);
        assert_eq!(p.gains(false, 60), [0., 0., 1., 0., 0., 0., 0.]);
        assert_eq!(p.gains(true, 60)[2..4], [1., 1.]);
        p.scenes[0] = Scene {
            sections: 7,
            layers: 127,
        };
        assert_eq!(p.gains(false, 60), [1.; 7]);
        p.scenes[0].sections = 5;
        assert_eq!(p.gains(false, 60), [1., 1., 0., 0., 1., 1., 1.]);
        assert_eq!(FX_BUS, [0, 0, 1, 2, 3, 4, 5]);
    }
    #[test]
    fn mid_only() {
        for note in NOTES {
            let p = fixture([12, 8], note, 0);
            assert_eq!(p.gains(false, note - 1)[2..4], [0., 1.]);
            assert_eq!(p.gains(false, note)[2..4], [1., 0.]);
            assert_eq!(p.gains(true, note)[2..4], [0., 0.]);
            for width in [6, 12] {
                let p = fixture([12, 4], note, width);
                assert_eq!(p.gains(false, note - width)[2..4], [0., 1.]);
                assert_eq!(p.gains(false, note)[2..4], [0.5, 0.5]);
                assert_eq!(p.gains(false, note + width)[2..4], [1., 0.]);
            }
        }
    }
    #[test]
    fn four_zones() {
        let mut p = fixture([12, 4], 0, 0);
        p.scenes[0] = Scene {
            sections: 7,
            layers: 127,
        };
        p.zones = [1, 2, 4, 8, 15, 5, 10];
        for widths in [[0, 0, 0], [6, 12, 6], [12, 0, 12]] {
            p.splits = std::array::from_fn(|i| {
                Some(Split {
                    note: [60, 65, 72][i],
                    width: widths[i],
                })
            });
            for k in 0..128 {
                let g = p.gains(false, k);
                assert!((g[..4].iter().sum::<f32>() - 1.).abs() < 1e-6);
                assert!((g[4] - 1.).abs() < 1e-6);
                assert!((g[5] + g[6] - 1.).abs() < 1e-6);
                assert!(g.iter().all(|x| *x >= 0.));
            }
        }
    }
    #[test]
    fn midi_nrpn() {
        let mut d = [Nrpn::default(); 16];
        assert_eq!(d[0].push(38, 127), None);
        d[0].push(99, 3);
        d[0].push(98, 4);
        d[1].push(99, 2);
        d[0].push(6, 5);
        d[1].push(98, 40);
        d[1].push(6, 0);
        assert_eq!(d[0].push(38, 1), Some((3, 4, 641)));
        assert_eq!(d[1].push(38, 2), Some((2, 40, 2)));
        assert_eq!(d[0].push(38, 2), None);
    }
}
