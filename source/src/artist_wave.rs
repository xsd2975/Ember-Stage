//! Read wavetable and organ data in the local Stage 4 OS update. No installer is run.
//! Format references and the scope of the DSP model are in Artist-programs.md.
use std::{
    fs,
    io::Read,
    path::Path,
    sync::{Arc, OnceLock},
};

const MAX: usize = 32 * 1024 * 1024;
pub(super) const SY: f32 = 43402.344;
const BASE: usize = 0xc0000000;
const ZIP: &str = "Update Nord Stage 4 OS v1.68.zip";
pub(super) fn wave_id(cat: u8, item: u8) -> Option<usize> {
    let ids: &[u8] = match cat {
        0 => &[40, 41, 42, 43, 44, 45],
        1 => &[10, 11, 12, 13, 14, 15],
        2 => &[16, 17, 18, 19, 20, 21, 22, 23, 24, 26, 25, 34, 35, 39],
        3 => &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9],
        4 => &[27, 28, 29, 30, 31, 32, 33, 36, 37, 38],
        _ => return None,
    };
    ids.get(item as usize).map(|&i| i as usize)
}
fn be(b: &[u8], i: usize) -> Option<usize> {
    Some(u32::from_be_bytes(b.get(i..i + 4)?.try_into().ok()?) as usize)
}
fn word(b: &[u8], i: usize) -> Option<usize> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?) as usize)
}
fn checksum(bytes: &[u8]) -> usize {
    !bytes.iter().fold(0u32, |s, &c| s.wrapping_add(c as u32)) as usize
}
fn code(exe: &[u8]) -> Option<Vec<u8>> {
    // v1.68 Image 0 has three segments. Segment offsets are relative to Image 0.
    let start = exe
        .windows(8)
        .position(|w| w == b"\0\0\0\x03SRAM")?
        .checked_sub(48)?;
    let file = &exe[start..];
    let end = be(file, 8)?;
    if be(file, 0)? != 32 || be(file, 4)? + 32 != end || end + be(file, 12)? > file.len() {
        return None;
    }
    let image = file.get(32..end)?;
    if image.get(..4)? != [0, 168, 1, 0] {
        return None;
    }
    let desc = image.get(64..108)?;
    if &desc[..4] != b"CODE" || be(desc, 12)? != BASE {
        return None;
    }
    let begin = be(desc, 4)?;
    let len = be(desc, 8)?;
    if !(4_000_000..=8_000_000).contains(&len) {
        return None;
    }
    let compressed = image.get(begin..begin + be(desc, 20)?)?;
    if checksum(compressed) != be(desc, 24)? {
        return None;
    }
    let data = lzo::decompress(compressed, len).ok()?;
    (data.len() == len && checksum(&data) == be(desc, 16)?).then_some(data)
}
pub(super) struct Table {
    rows: [(usize, usize); 128],
    pcm: Vec<f32>,
    speed: f32,
    filters: &'static Filters,
}
fn table(data: &[u8], rec: &[u8], id: usize) -> Option<Table> {
    let rows_addr = word(rec, 12)?;
    if word(rec, 4)? != rows_addr + 2048 || word(rec, 8)? != 8 || word(rec, 16)? != 512 {
        return None;
    }
    let start = word(rec, 20)?.checked_sub(BASE)?;
    let count = word(rec, 24)? + 1; // Last index, inclusive.
    if !(64..=32768).contains(&count) {
        return None;
    }
    let pcm = data
        .get(start..start + count * 2)?
        .chunks_exact(2)
        .map(|v| i16::from_le_bytes([v[0], v[1]]) as f32 / 32768.)
        .collect();
    let mut rows = [(0, 0); 128];
    let idx = rows_addr.checked_sub(BASE)?;
    for (i, row) in rows.iter_mut().enumerate() {
        let off = word(data, idx + i * 16)?;
        let len = word(data, idx + i * 16 + 4)?;
        if len == 0 || off + len > count {
            return None;
        }
        *row = (off, len)
    }
    Some(Table {
        rows,
        pcm,
        // Bar 2 and Tubular Bells store four fundamentals per cycle,
        // allowing partials spaced at quarter multiples of the played pitch.
        speed: if matches!(id, 42 | 45) { 0.25 } else { 1. },
        filters: FILTERS.get_or_init(Filters::new),
    })
}
pub(super) fn read_zip(file: &Path) -> Option<Library> {
    let f = std::io::Cursor::new(super::links::read(file, MAX as u64).ok()?);
    let mut z = zip::ZipArchive::new(f).ok()?;
    let entry = z.by_name("Update Nord Stage 4 OS v1.68.exe").ok()?;
    let size = entry.size();
    if size > MAX as u64 {
        return None;
    }
    let mut exe = Vec::new();
    entry.take(size + 1).read_to_end(&mut exe).ok()?;
    if exe.len() != size as usize {
        return None;
    }
    let data = code(&exe)?;
    let registry = data.get(0x2fd850..0x2fd850 + 55 * 28)?;
    let tables = registry
        .chunks_exact(28)
        .enumerate()
        .map(|(id, rec)| table(&data, rec, id).map(Arc::new))
        .collect::<Option<_>>()?;
    let weights = crate::organ::Weights::read(&data).map(Arc::new);
    let speakers = super::speaker::Bank::read(&data).map(Arc::new);
    let rotary = crate::organ::RotaryBank::new(&data).map(Arc::new);
    let piano = crate::piano::Tables::read(&data).map(Arc::new);
    Some(Library {
        tables,
        weights,
        speakers,
        rotary,
        piano,
    })
}

#[derive(Default)]
pub(super) struct Library {
    tables: Vec<Arc<Table>>,
    weights: Option<Arc<crate::organ::Weights>>,
    speakers: Option<Arc<super::speaker::Bank>>,
    rotary: Option<Arc<crate::organ::RotaryBank>>,
    piano: Option<Arc<crate::piano::Tables>>,
}
impl Library {
    fn load(&mut self, program: &Path) -> Option<()> {
        if self.tables.is_empty() {
            let root = program.parent()?.parent()?.parent()?;
            *self = read_zip(&root.join("OS").join(ZIP)).or_else(|| {
                let entry = fs::read_to_string(root.join("Ember OS.txt")).ok()?;
                let dir = Path::new(entry.trim());
                if !entry.starts_with('@')
                    || dir.components().count() != 1
                    || entry.contains([':', '/', '\\'])
                {
                    return None;
                }
                read_zip(
                    &root
                        .join("Artist Programs")
                        .join(dir)
                        .join("Stage 4 OS.zip"),
                )
            })?;
            self.tables.truncate(46);
        }
        Some(())
    }
    pub(super) fn speakers(&mut self, program: &Path) -> Option<Arc<super::speaker::Bank>> {
        self.load(program)?;
        self.speakers.clone()
    }
    pub(super) fn piano(&mut self, program: &Path) -> Option<Arc<crate::piano::Tables>> {
        self.load(program)?;
        self.piano.clone()
    }
    pub(super) fn rotary(&mut self, program: &Path) -> Option<Arc<crate::organ::RotaryBank>> {
        self.load(program)?;
        self.rotary.clone()
    }
    pub(super) fn organ(&mut self, program: &Path) -> Option<Arc<crate::organ::Weights>> {
        self.load(program)?;
        self.weights.clone()
    }
    pub(super) fn get(&mut self, program: &Path, id: usize) -> Option<Arc<Table>> {
        self.load(program)?;
        self.tables.get(id).cloned()
    }
}
impl Table {
    // The pitch lookup uses the source clock even at higher host rates.
    fn band(hz: f32) -> usize {
        let u = (2. * hz / SY).clamp(1. / 65536., 0.999999);
        let bits = u.to_bits();
        let octave = 126 - (bits >> 23);
        (8 * octave).saturating_sub((bits >> 20) & 7) as usize
    }
    fn cycle(&self, hz: f32) -> &[f32] {
        let (start, len) = self.rows[Self::band(hz)];
        &self.pcm[start..start + len]
    }
}

const PHASES: usize = 512;
static FILTERS: OnceLock<Filters> = OnceLock::new();

struct Filters {
    weights: Vec<[f32; 6]>,
    pitch: [f32; 385],
}

impl Filters {
    fn new() -> Self {
        super::voice::Converter::prepare();
        // Six non-zero neighbours around a missing centre sample. Symmetric
        // fifth-order fit to seven dry C4 waves. Indexed by fractional phase.
        let weights = (0..PHASES)
            .map(|i| {
                let t = (i as f32 + 0.5) / PHASES as f32 - 0.5;
                let pair = |x: f32| {
                    [
                        0.4865866
                            + x * (-0.3718849
                                + x * (-0.2697662
                                    + x * (0.1911687 + x * (0.0595597 - x * 0.0472185)))),
                        0.0126158
                            + x * (-0.2584809
                                + x * (0.2928470
                                    + x * (-0.0500120 + x * (-0.0607491 + x * 0.0266470)))),
                        0.0007975
                            + x * (0.0031982
                                + x * (-0.0239318
                                    + x * (0.0304501 + x * (0.0028257 - x * 0.0093817)))),
                    ]
                };
                let [a, b, c] = pair(t);
                let [d, e, f] = pair(-t);
                [c, b, a, d, e, f]
            })
            .collect();
        // Half-semitone increments: round to eight decimal places before
        // truncating to a positive single-precision word. Even sub-ppm
        // changes can move the skipped FIR tap to the next sample.
        let pitch = std::array::from_fn(|i| {
            let hz = 440. * ((i as f64 - 240.) / 24.).exp2();
            let p = (hz / SY as f64 * 1e8).round() * 1e-8;
            let q = p as f32;
            f32::from_bits(q.to_bits() - u32::from(q as f64 > p))
        });
        Self { weights, pitch }
    }

    fn step(&self, hz: f32) -> f32 {
        let pos = (240. + 24. * (hz / 440.).log2()).clamp(0., 384.);
        let i = (pos as usize).min(383);
        (self.pitch[i] + (pos - i as f32) * (self.pitch[i + 1] - self.pitch[i])).min(0.5)
    }

    #[inline]
    fn sample(&self, cycle: &[f32], phase: u32) -> f32 {
        let len = cycle.len();
        let pos = phase as u64 * len as u64;
        let i = (pos >> 32) as usize;
        let w = self.weights[(pos as u32 >> 23) as usize];
        let data = if i + 6 < len {
            let p = &cycle[i..=i + 6];
            [p[0], p[1], p[2], p[4], p[5], p[6]]
        } else {
            [0, 1, 2, 4, 5, 6].map(|k| cycle[(i + k) % len])
        };
        w.iter().zip(data).map(|(a, b)| a * b).sum()
    }
}

// At double SY, play each wavetable sample twice and pass both copies
// through three cascaded low-pass sections. Preserve the phase of both
// samples before conversion to the host clock.
#[derive(Default, Clone, Copy)]
struct Reconstruction {
    z: [[[f32; 2]; 2]; 3],
    held: [f32; 2],
    repeat: bool,
}

impl Reconstruction {
    fn next(&mut self, stereo: bool, generate: &mut impl FnMut() -> [f32; 2]) -> [f32; 2] {
        if !self.repeat {
            self.held = generate();
        }
        self.repeat = !self.repeat;
        let mut x = self.held;
        const B: f32 = 0.29302;
        for pair in &mut self.z {
            for j in 0..if stereo { 2 } else { 1 } {
                let b = B * x[j];
                x[j] = b + pair[j][0];
                pair[j][0] = 2. * b + pair[j][1];
                pair[j][1] = b - (4. * B - 1.) * x[j];
            }
        }
        x
    }
}

#[derive(Default, Clone, Copy)]
pub(super) struct Player {
    phases: [u32; 4],
    increments: [u32; 4],
    last_hz: f32,
    converter: super::voice::Converter,
    reconstruction: Reconstruction,
}

pub(super) struct Tuning {
    ratios: [f32; 4],
    wave_ratios: [f32; 4],
    count: usize,
}

impl Tuning {
    pub fn new(level: u8) -> Self {
        let spread = level.min(3) as f64 * 2.;
        let ratios = [spread, -spread, -spread / 3., spread / 3.].map(|c| (c / 1200.).exp2());
        Self {
            ratios: ratios.map(|v| v as f32),
            // Measured from the two stereo phase slopes of six held A4
            // tables. The inner negative lane of level 2 is slightly sharp.
            wave_ratios: match level {
                0 => [1.; 4],
                1 => [1.001156, 0.998845, 1., 1.],
                2 => [1.002313, 0.997692, 0.999236, 1.000770],
                _ => [1.003472, 0.996540, 0.998845, 1.001156],
            },
            count: match level {
                0 => 1,
                1 => 2,
                _ => 4,
            },
        }
    }
    pub fn ratios(&self) -> &[f32] {
        &self.ratios[..self.count]
    }
    pub fn mix(&self, v: [f32; 4]) -> [f32; 2] {
        if self.count == 1 {
            [v[0], 0.]
        } else {
            // +/- 2, 4 or 6 cents. The inner pair pans in reverse.
            let gain = if self.count == 4 {
                std::f32::consts::FRAC_1_SQRT_2
            } else {
                1.
            };
            let (l, r) = (v[0] + v[2], v[1] + v[3]);
            [(l + r) * 0.6532815 * gain, (l - r) * 0.27059805 * gain]
        }
    }
}

impl Player {
    pub fn render_super(
        &mut self,
        table: &Table,
        hz: f32,
        sr: f32,
        mut mix: impl FnMut(&mut dyn FnMut(f32) -> f32, f32) -> [f32; 2],
    ) -> [f32; 2] {
        let cycle = table.cycle(hz);
        let mut generate = || {
            let mut sample = |p: f32| table.filters.sample(cycle, (p * 4294967296.) as u32);
            mix(&mut sample, hz / SY)
        };
        self.converter
            .render(sr, true, || self.reconstruction.next(true, &mut generate))
    }

    pub fn render(&mut self, table: &Table, tuning: &Tuning, hz: f32, sr: f32) -> [f32; 2] {
        if self.last_hz != hz {
            self.last_hz = hz;
            let step = table.filters.step(hz) as f64 * 2147483648.;
            for (i, ratio) in tuning.wave_ratios.iter().enumerate().take(tuning.count) {
                let ticks = (step * *ratio as f64).round();
                self.increments[i] = ((ticks * table.speed as f64) as u32).wrapping_mul(2);
            }
        }
        let cycle = table.cycle(hz * table.speed);
        let stereo = tuning.count > 1;
        let mut generate = || {
            let mut v = [0.; 4];
            for (i, value) in v.iter_mut().enumerate().take(tuning.count) {
                self.phases[i] = self.phases[i].wrapping_add(self.increments[i]);
                *value = table.filters.sample(cycle, self.phases[i]);
            }
            tuning.mix(v)
        };
        self.converter.render(sr, stereo, || {
            self.reconstruction.next(stereo, &mut generate)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounds() {
        assert!(code(&[0; 1024]).is_none());
        assert!(table(&[0; 128], &[0; 28], 0).is_none());
        assert_eq!(wave_id(2, 9), Some(26));
        assert_eq!(wave_id(2, 14), None);
        assert_eq!(Table::band(261.62556), 44);
        assert_eq!(Table::band(440.), 38);
        assert_eq!(Table::band(880.), 30);
    }
    #[test]
    fn filters_preserve_dc_and_wrap_inside_the_selected_cycle() {
        let filters = FILTERS.get_or_init(Filters::new);
        assert_eq!(filters.step(261.62555) * 2147483648., 12944838.);
        assert_eq!(filters.step(440.) * 2147483648., 21770544.);
        for len in [1, 2, 4, 7, 172] {
            for phase in 0..1024 {
                let v = filters.sample(&[0.625; 172][..len], phase << 22);
                assert!((v - 0.625).abs() < 0.0003);
            }
        }
    }

    #[test]
    fn four_cycle_tables_shift_unison_after_quantizing_each_lane() {
        let mut table = Table {
            rows: [(0, 8); 128],
            speed: 1.,
            pcm: vec![0.1; 8],
            filters: FILTERS.get_or_init(Filters::new),
        };
        // Independent PNO2 A4 deltas: phase words advance four times
        // per control period, or twice per regular wavetable sample.
        let tuning = Tuning::new(2);
        for (speed, measured) in [
            (1., [21820900, 21720297, 21753911, 21787307]),
            (0.25, [5455225, 5430074, 5438477, 5446826]),
        ] {
            table.speed = speed;
            let mut p = Player::default();
            p.render(&table, &tuning, 440., 48000.);
            assert_eq!(p.increments, measured.map(|i| 2 * i));
        }
    }

    #[test]
    fn held_impulse_keeps_its_onset_and_filter_tail() {
        let mut filter = Reconstruction::default();
        let mut count = 0;
        let mut rise = || {
            count += 1;
            if count == 1 {
                [1., -0.5]
            } else {
                [0.; 2]
            }
        };
        let out: [[f32; 2]; 100] = std::array::from_fn(|_| filter.next(true, &mut rise));
        assert_eq!(count, 50);
        assert!((out[0][0] - 0.29302_f32.powi(3)).abs() < 1e-6);
        assert!((out[1][0] - 7. * out[0][0]).abs() < 1e-6);
        assert!(out.iter().all(|[l, r]| (l + 2. * r).abs() < 1e-6));
        assert!((out.iter().map(|p| p[0]).sum::<f32>() - 2.).abs() < 1e-5);
    }

    #[test]
    fn unison_spread_and_clock() {
        let table = Table {
            rows: [(0, 16); 128],
            speed: 1.,
            pcm: (0..16)
                .map(|j| (j as f32 * std::f32::consts::TAU / 16.).sin())
                .collect(),
            filters: FILTERS.get_or_init(Filters::new),
        };
        for rate in [32000., 44100., 48000., 96000.] {
            for level in 0..=3 {
                let mut player = Player::default();
                let tuning = Tuning::new(level);
                let mut side_energy = 0.;
                for _ in 0..4096 {
                    let [mid, side] = player.render(&table, &tuning, 440., rate);
                    assert!(mid.is_finite());
                    side_energy += side * side;
                }
                assert_eq!(side_energy > 0., level > 0);
                let frames = 33 + (4095. * 2. * SY as f64 / rate as f64).floor() as u32;
                let cycles = frames.div_ceil(2);
                assert_eq!(player.phases[0], cycles.wrapping_mul(player.increments[0]));
            }
        }
    }

    #[test]
    #[ignore]
    fn official() {
        let root = std::env::var("EMBER_LIBRARY").unwrap();
        let library = read_zip(&Path::new(&root).join("OS").join(ZIP)).expect("Stage 4 OS 1.68");
        let keys = library.weights.as_ref().unwrap();
        assert!(library.rotary.is_some() && library.speakers.is_some() && library.piano.is_some());
        // Independent C4 contact measurements from the ARM key-down probe.
        let w = |v: u8| 127.0 * v as f64 / 524288.;
        assert!((w(keys.b3[60 * 9 + 2]) - 0.032944).abs() < 0.000002);
        let ratio = keys.percussion[60 * 2] as f64 / keys.b3[60 * 9 + 3] as f64;
        assert!((20. * ratio.log10() - 1.7).abs() < 0.1);
        // 16' full and 8' full, second window of notes 36 and 48.
        for key in [36, 48] {
            let row = (key - 24) * 8;
            let gain = keys.bass[row + 2..row + 8]
                .iter()
                .zip([139., 111., 139., 106., 67., 44.])
                .map(|(&taper, level)| taper as f64 * level)
                .sum::<f64>()
                / 2097152.;
            assert!((gain - 0.0144482).abs() < 0.000001, "{key}: {gain}");
        }
        let all = library.tables;
        assert_eq!(all.len(), 55);
        let total = all.iter().map(|t| t.pcm.len()).sum::<usize>();
        let bands = all[..46]
            .iter()
            .map(|t| {
                t.rows
                    .iter()
                    .collect::<std::collections::HashSet<_>>()
                    .len()
            })
            .sum::<usize>();
        println!("{total} samples, {bands} bands");
        assert_eq!((total, bands), (605164, 2642));
        for (i, w) in all[..46].iter().enumerate() {
            for rate in [44100., 48000., 96000.] {
                for key in 21..=108 {
                    let hz = 440. * 2f32.powf((key - 69) as f32 / 12.);
                    let mut player = Player::default();
                    let tuning = Tuning::new(0);
                    let mut peak = 0f32;
                    for _ in 0..512 {
                        let [v, side] = player.render(w, &tuning, hz, rate);
                        assert!(v.is_finite() && v.abs() < 1.5);
                        assert_eq!(side, 0.);
                        peak = peak.max(v.abs());
                    }
                    assert!(peak > 0., "wave {i} key {key} rate {rate}");
                }
            }
        }
    }
}
