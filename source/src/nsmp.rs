//! V2/V3/V4 sample playback. drawbar-format reads the container and its zone directory.
//! Offsets 18/27/36/45 count compressed words, never PCM frames.
use super::{Engine, Sample};
use drawbar_format::{
    cbin,
    formats::nsmp::{
        self,
        codec::{self, Layout::V4},
        zone::VelocityWindow,
    },
};
use std::io::Cursor;
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Clone)]
pub(super) struct Zone {
    pub root: u8,
    pub rate: f64,
    pub channels: usize,
    pub velocity: VelocityWindow,
    pub alternate: usize,
    pub mantissa: u32,
    pub unit: f32,
    pub pole: f32,
    pub sustain: f32,
}

#[derive(Clone)]
pub(super) struct Unison {
    keys: [[u8; 4]; 128],
    width: [f32; 3],
    centre: f32,
    adjacent: bool,
}

impl Unison {
    fn parse(data: &[u8]) -> Option<Self> {
        let level = data.get(0x51d..0x520)?;
        let centre = u32::from_be_bytes([0, level[0], level[1], level[2]]) as f32 / 1048576.;
        let width: [u8; 3] = data[0x510..0x513].try_into().ok()?;
        if width.iter().any(|&w| w > 100) || centre > 1. {
            return None;
        }
        let keys = std::array::from_fn(|k| {
            let start = 12 + k * 10;
            data[start..start + 4].try_into().unwrap()
        });
        Some(Self {
            keys,
            width: width.map(|v| v as f32 / 100.),
            centre,
            adjacent: data[0x506] != 0,
        })
    }
}

impl Engine {
    fn zone_at(&self, k: u8, vel: u8) -> Option<usize> {
        self.map
            .get(3 * k as usize)?
            .iter()
            .rev()
            .copied()
            .find(|&id| {
                self.samples[id]
                    .zone
                    .as_ref()
                    .is_some_and(|z| z.velocity.contains(vel))
            })
    }
    // Keep the played key for pitch, note-off and tracking. Only the recording changes.
    pub(super) fn neighbours(&self, key: u8, vel: u8) -> Option<[(usize, [f32; 2], f64, u8); 3]> {
        let m = self.unison_map.as_ref()?;
        let [a, b, c, d] = m.keys[key as usize];
        let own = self.zone_at(key, vel)?;
        // Some maps use a two-head detune of the same recording. They
        // also apply a 1.3 gain with Unison off, verified by flipping the
        // map flag alone while keeping key, recording and style fixed.
        if !m.adjacent {
            let ratio = (0.5725_f64 * self.unison as f64 / 1200.).exp2();
            let (lo, hi) = (0.13f32.sqrt(), 0.87f32.sqrt());
            return Some([
                (own, [lo, hi], ratio, key),
                (own, [hi, lo], 1. / ratio, key),
                (own, [0.; 2], 1., key),
            ]);
        }
        let source = |k| self.zone_at(k, vel).map(|id| (id, k));
        let first = [c, d].into_iter().filter_map(source).find(|p| p.0 != own)?;
        let second = [a, b]
            .into_iter()
            .filter_map(source)
            .find(|p| p.0 != first.0);
        let w = m.width[self.unison as usize - 1];
        let left = [((1. + w) * 0.5).sqrt(), ((1. - w) * 0.5).sqrt()];
        let right = [left[1], left[0]];
        if self.unison == 3 && second.is_some() {
            let ratio = (1.525_f64 / 1200.).exp2();
            Some([
                (own, [m.centre; 2], 1., key),
                (first.0, left, ratio, first.1),
                (second?.0, right, 1. / ratio, second?.1),
            ])
        } else {
            let ratio = if self.unison == 1 {
                1.
            } else {
                (0.573_f64 / 1200.).exp2()
            };
            Some([
                (own, left, ratio, key),
                (first.0, right, 1. / ratio, first.1),
                (own, [0.; 2], 1., key),
            ])
        }
    }
}

fn be(b: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_be_bytes(
        b.get(offset..offset + 4)?.try_into().ok()?,
    ))
}

// The n-th finite difference plus the previous differences of order 0..n
// reconstructs one sample. Each channel carries its history across blocks.
fn decode<const CH: usize>(
    layout: codec::Layout,
    at: usize,
    s: &[u8],
    remaining: &AtomicUsize,
    oom: &super::AtomicBool,
) -> Option<(Vec<i16>, usize, usize, usize)> {
    let word = layout.word();
    let bits = word * 8;
    let read = |p: usize| {
        if word == 4 {
            be(s, p)
        } else {
            Some(u32::from_be_bytes([
                0,
                *s.get(p)?,
                *s.get(p + 1)?,
                *s.get(p + 2)?,
            ]))
        }
    };
    let base = (at + layout.header_len()) / word;
    let first = be(s, 18)? as usize;
    let mut cursor = (first.wrapping_sub(base) & 0xffff) * word + layout.header_len();
    let point = |p| Some(cursor + word * (be(s, p)? as usize).checked_sub(first)?);
    let alt = point(27)?;
    let mark = point(36)?;
    let stop = point(45)?;
    if cursor > alt || alt > mark || mark > stop || stop + word > s.len() {
        return None;
    }
    let terminal = read(stop)? & 0xffffff;
    if terminal != 0x800000 + layout.cell() as u32 * CH as u32 {
        return None;
    }
    let mut out = Vec::new();
    let mut start = None;
    let mut alternate = None;
    let mut history = [[0i32; 7]; CH];
    while cursor < stop {
        if cursor == alt {
            alternate = Some(out.len() / CH);
        }
        if cursor == mark {
            start = Some(out.len() / CH);
        }
        let head = read(cursor)? as usize;
        cursor += word;
        let n = head & 0x3fff;
        if n == 0 {
            continue;
        }
        if n % CH != 0 || out.len() + n > 32_000_000 {
            return None;
        }
        if remaining
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |budget| {
                budget.checked_sub(n)
            })
            .is_err()
        {
            return None;
        }
        let width = ((head >> 19) & 15) + 1;
        let order = if head & (1 << 23) != 0 {
            0
        } else {
            (head >> 14) & 7
        };
        let frames = n / CH;
        let bytes = if layout == V4 {
            (frames * width).div_ceil(32) * CH * 4
        } else {
            (n * width).div_ceil(bits) * word
        };
        if cursor + bytes > stop {
            return None;
        }
        out.try_reserve(n)
            .inspect_err(|_| oom.store(true, Ordering::Relaxed))
            .ok()?;
        let mut words = [0u64; CH];
        let mut left = [0usize; CH];
        for _ in 0..frames {
            for c in 0..CH {
                // Legacy stereo shares one bit stream but keeps one predictor per channel.
                let lane = if layout == V4 { c } else { 0 };
                if left[lane] < width {
                    words[lane] = (words[lane] << bits) | u64::from(read(cursor)?);
                    cursor += word;
                    left[lane] += bits;
                }
                left[lane] -= width;
                let residual =
                    (((words[lane] >> left[lane]) << (64 - width)) as i64) >> (64 - width);
                // Six differences of i16 values and their sum fit in i32.
                // Preserve all seven entries for changes of order across blocks.
                let h = &mut history[c];
                let mut x = residual as i32;
                for (k, &v) in h.iter().enumerate() {
                    if k < order {
                        x += v;
                    }
                }
                out.push(i16::try_from(x).ok()?);
                for prev in h {
                    let d = x - *prev;
                    *prev = x;
                    x = d;
                }
            }
        }
    }
    let frames = out.len() / CH;
    if frames < 2 {
        return None;
    }
    let (begin, end) = if mark == stop {
        (0, 0)
    } else {
        (start?, frames)
    };
    Some((out, begin, end, alternate.unwrap_or(0)))
}

impl Engine {
    pub(super) fn load_synth(buf: &[u8]) -> Option<Self> {
        Self::load_synth_checked(buf, &super::AtomicBool::default())
    }
    fn legacy_sample(buf: &[u8], oom: &super::AtomicBool) -> Option<Self> {
        let drawbar_format::Entity::Sample(bank) =
            drawbar_format::from_stream(&mut Cursor::new(buf)).ok()?
        else {
            return None;
        };
        let layout = bank.layout().ok()?;
        if layout == V4 {
            return None;
        }
        let zones = bank.zones().ok()?;
        if zones.is_empty() || zones.len() > 512 {
            return None;
        }
        let budget = AtomicUsize::new(128_000_000);
        let mut e = Self::empty(1);
        e.sample_player = Some(Box::new(super::sample_voice::Player::new(
            &[],
            [1 << 20; 128],
            false,
            e.voices.len(),
        )));
        for z in &zones {
            let s = z.stream;
            let channels = *s.get(8)? as usize;
            let (pcm, start, end, alternate) = match channels {
                1 => decode::<1>(layout, z.at, s, &budget, oom)?,
                2 => decode::<2>(layout, z.at, s, &budget, oom)?,
                _ => return None,
            };
            let rate = super::word(s, 6);
            let exp = s[12];
            let mantissa = be(s, 9)? >> 8;
            if exp > 16 || rate < 8000 || z.root_key > 127 || z.top_note > 127 {
                return None;
            }
            let unit = 2f32.powi(exp as i32 - 22) / 524288.;
            let lo = z.low_note.unwrap_or_else(|| {
                zones
                    .iter()
                    .filter(|o| o.top_note < z.top_note)
                    .map(|o| o.top_note + 1)
                    .max()
                    .unwrap_or(0)
            });
            if lo > z.top_note {
                return None;
            }
            for k in lo..=z.top_note {
                e.keys[k as usize] = (k as usize, 1.);
                e.map[k as usize * 3].push(e.samples.len());
            }
            e.samples.push(Sample {
                data: std::sync::Arc::new(pcm),
                ladder: [0.; drawbar_format::formats::npno::DECAYS],
                start,
                end,
                decay: 0.,
                peak: 1. / (mantissa as f32 * unit).max(1e-12),
                threshold: 0,
                layer: 0,
                zone: Some(Zone {
                    root: z.root_key,
                    rate: rate.into(),
                    channels,
                    velocity: VelocityWindow::FULL,
                    alternate,
                    mantissa,
                    unit,
                    pole: 0.,
                    sustain: 1.,
                }),
            });
        }
        Some(e)
    }
    pub(super) fn load_synth_checked(buf: &[u8], oom: &super::AtomicBool) -> Option<Self> {
        if buf
            .get(20..24)
            .and_then(|b| codec::Layout::from_version(u32::from_le_bytes(b.try_into().ok()?)))
            != Some(V4)
        {
            return Self::legacy_sample(buf, oom);
        }
        let f = cbin::read::<nsmp::SampleV3>(&mut Cursor::new(buf), nsmp::FORMAT).ok()?;
        if nsmp::layout_of(&f.header) != Some(V4) {
            return None;
        }
        let zones = f.zones().ok()?;
        if zones.is_empty() || zones.len() > 512 {
            return None;
        }
        let mut e = Self::empty(1);
        let style = nsmp::section::find(&f.body.sections, nsmp::section::STY4)
            .map(|s| s.payload.as_slice())
            .unwrap_or_default();
        let map = nsmp::section::find(&f.body.sections, nsmp::section::MAP4)?;
        if map.version == 21 {
            e.unison_map = Unison::parse(&map.payload);
        }
        let global = be(&map.payload, 0)? >> 8;
        let mut key_levels = [global >> 3; 128];
        if map.version == 21 {
            for (k, level) in key_levels.iter_mut().enumerate() {
                let adjusted = be(&map.payload, 6 + 10 * k)? >> 8;
                *level = ((u64::from(global) * u64::from(adjusted)) >> 23) as u32;
            }
        }
        e.sample_player = Some(Box::new(super::sample_voice::Player::new(
            style,
            key_levels,
            e.unison_map.as_ref().is_some_and(|m| !m.adjacent),
            e.voices.len(),
        )));
        let budget = AtomicUsize::new(128_000_000);
        let mut jobs = Vec::new();
        for (at, stroke) in f.stroke_streams() {
            let gid = be(stroke, 0)?;
            if zones.iter().any(|z| z.stroke_gid == gid) {
                jobs.push((at, stroke, gid, usize::from(*stroke.get(8)?)));
            }
        }
        if jobs.len() > zones.len() {
            return None;
        }
        let decoded =
            super::decode_recordings(
                &jobs,
                buf.len(),
                |&(at, stroke, _, channels)| match channels {
                    1 => decode::<1>(V4, at, stroke, &budget, oom),
                    2 => decode::<2>(V4, at, stroke, &budget, oom),
                    _ => None,
                },
            )?;
        for ((_, stroke, gid, channels), (data, start, end, alternate)) in
            jobs.into_iter().zip(decoded)
        {
            let references = zones.iter().filter(|z| z.stroke_gid == gid);
            let rate = super::word(stroke, 6);
            if rate < 8000 {
                return None;
            }
            let trim = codec::zone_gain_db(stroke, V4)?;
            if trim.is_nan() || trim > 60. {
                return None;
            }
            // The map and stroke carry separate fixed-point gain words.
            // Applying their product preserves level across instruments.
            let mantissa = be(stroke, 9)? >> 8;
            let exp = stroke[12];
            if exp > 16 {
                return None;
            }
            let unit = 2f32.powi(exp as i32 - 22);
            let gain = ((u64::from(mantissa) * u64::from(global)) >> 23) as f32 * unit;
            if gain > 1024. {
                return None;
            }
            let pole = match stroke[55] {
                1 => 0.6857,
                2 => 0.5725,
                _ => 0.,
            };
            let raw = (be(stroke, 40)? as i32) >> 8;
            let ratio = raw.unsigned_abs() as f32 / 8388608.;
            let decay = if ratio > 0. {
                (-20. * 21700. * ratio.log10()).clamp(0., 120.)
            } else {
                0.
            };
            let data = std::sync::Arc::new(data);
            for z in references {
                if z.root_key > 127 {
                    return None;
                }
                let id = e.samples.len();
                e.samples.push(Sample {
                    data: data.clone(),
                    ladder: [0.; drawbar_format::formats::npno::DECAYS],
                    start,
                    end,
                    decay,
                    peak: 524288. / gain.max(1e-12),
                    threshold: 0,
                    layer: 0,
                    zone: Some(Zone {
                        root: z.root_key,
                        rate: f64::from(rate),
                        channels,
                        velocity: z.velocity.unwrap_or(VelocityWindow::FULL),
                        alternate,
                        mantissa,
                        unit: unit / 524288.,
                        pole,
                        sustain: ratio.min(1.),
                    }),
                });
                let lo = z.low_note.unwrap_or_else(|| {
                    zones
                        .iter()
                        .filter(|o| o.top_note < z.top_note)
                        .map(|o| o.top_note + 1)
                        .max()
                        .unwrap_or(0)
                });
                if lo > z.top_note || z.top_note > 127 {
                    return None;
                }
                for k in lo..=z.top_note {
                    e.keys[k as usize] = (k as usize, 1.);
                    e.map[k as usize * 3].push(id);
                }
            }
        }
        if e.samples.len() != zones.len() {
            return None;
        }
        Some(e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires separately supplied instruments in ../test-fixtures"]
    fn sample_amp_follows_the_control_clock_through_a_pedal_hold() {
        let bytes = std::fs::read("../test-fixtures/Harmonica Multi_ST 4.1.nsmp4").unwrap();
        let mut bank = Engine::load_synth(&bytes).unwrap();
        for sr in [44_100., 48_000., 96_000.] {
            bank.sr = sr;
            let params = crate::artist::Adr::amp(3, 127, 0, sr as f32);
            bank.synth_adr = Some((params, 0));
            bank.event(129, 0);
            bank.event(60, 100);
            let mut reference = crate::artist::Envelope::default();
            for n in [1, 1, 5, 26, 111, 204] {
                let mut l = vec![0.; n];
                let mut r = vec![0.; n];
                bank.render(&mut l, &mut r);
                for _ in 0..n {
                    reference.tick(&params, true);
                }
                let v = bank.voices.iter().find(|v| v.held).unwrap();
                assert_eq!(v.ramp, reference.level());
                assert!(v.level > 0.);
            }
            bank.event(128, 127);
            bank.event(60, 0);
            bank.render(&mut [0.; 512], &mut [0.; 512]);
            assert!(bank.voices.iter().any(|v| v.pedal && v.ramp > 0.99));
            bank.event(128, 0);
            bank.render(&mut [0.; 2048], &mut [0.; 2048]);
            assert!(bank.voices.iter().all(|v| v.level == 0.));
        }
    }

    #[test]
    #[ignore = "requires separately supplied instruments in ../test-fixtures"]
    fn unison_plays_adjacent_zones_and_releases_them_together() {
        let buf = std::fs::read("../test-fixtures/Harmonica Multi_ST 4.1.nsmp4").unwrap();
        let mut e = Engine::load_synth(&buf).unwrap();
        for u in 1..=3 {
            e.event(129, 0);
            e.unison = u;
            let (key, layers) = (24..96)
                .find_map(|k| e.neighbours(k, 100).map(|a| (k, a)))
                .unwrap();
            e.event(key as i32, 100);
            let count = if u == 3 { 3 } else { 2 };
            let active: Vec<_> = e.voices.iter().filter(|v| v.held).collect();
            assert_eq!(active.len(), count);
            assert_eq!(active[0].id, layers[0].0);
            assert_ne!(active[0].id, active[1].id);
            assert!(active.iter().all(|v| v.key == key));
            let (mut l, mut r) = ([0.; 512], [0.; 512]);
            e.render(&mut l, &mut r);
            assert!(l.iter().zip(r).any(|(a, b)| (a - b).abs() > 1e-6));
            e.event(key as i32, 0);
            assert!(e.voices.iter().all(|v| !v.held));
        }
    }

    #[test]
    #[ignore = "requires separately supplied instruments in ../test-fixtures"]
    fn library() {
        let buf = std::fs::read("../test-fixtures/Harmonica Multi_ST 4.1.nsmp4").unwrap();
        for (bank, count, frames, sum) in [
            (&buf[..], 52, 1437126, -1402608905),
            (
                &include_bytes!(
                    "../../../drawbar/crates/drawbar-format/tests/fixtures/demo/drawbar-pad.nsmp4"
                )[..],
                1,
                8888,
                1483461311,
            ),
        ] {
            let mut e = Engine::load_synth(bank).expect("load nsmp4");
            assert!(Engine::load_synth(&bank[..bank.len() - 10]).is_none());
            let pcm = e.samples.iter().flat_map(|s| s.data.iter());
            assert_eq!(e.samples.len(), count);
            assert_eq!(pcm.clone().count(), frames);
            assert_eq!(
                pcm.fold(0i32, |acc, &x| acc.wrapping_mul(31).wrapping_add(x as i32)),
                sum
            );
            assert!(e
                .samples
                .iter()
                .all(|s| s.start > 0 && s.end > s.start && s.zone.as_ref().unwrap().alternate > 0));
            println!(
                "{} zones, {} frames, {} keys, first loop {}..{}",
                count,
                frames,
                e.keys.iter().filter(|k| k.0 < 128).count(),
                e.samples[0].start,
                e.samples[0].end
            );
            if count == 52 {
                assert_eq!((e.samples[0].start, e.samples[0].end), (10340, 10484));
            }
            let mut l = vec![0.; 48000];
            let mut r = l.clone();
            e.event(60, 110);
            for _ in 0..5 {
                e.render(&mut l, &mut r);
            }
            assert!(l.iter().any(|x| x.abs() > 0.001));
            e.event(60, 0);
            e.render(&mut l, &mut r);
            assert!(l[47000..].iter().all(|x| x.abs() < 0.00001));
            e.mode = 2;
            e.event(60, 100);
            assert!(e.voices.iter().any(|v| v.held && v.pos > 0.));
        }
    }
    #[test]
    #[ignore = "requires separately supplied instruments in ../test-fixtures"]
    fn factory_stereo() {
        for (name, count, frames, digest, loops, decaying) in [
            (
                "SymphStr Leg Soft Amb_ProjectSAM",
                44,
                5328116,
                -1026805859,
                44,
                0,
            ),
            (
                "SymphStr Pizz Amb_ProjectSAM",
                63,
                1884398,
                2075942193,
                0,
                0,
            ),
            ("Ac Guitar Finger_ST Mart", 56, 3476037, 1140710818, 49, 49),
        ] {
            let buf = std::fs::read(format!("../test-fixtures/{name} 4.1.nsmp4")).unwrap();
            let mut e = Engine::load_synth(&buf).expect(name);
            let pcm = e.samples.iter().flat_map(|s| s.data.iter());
            let sum = pcm
                .clone()
                .fold(0i32, |acc, &x| acc.wrapping_mul(31).wrapping_add(x as i32));
            println!(
                "{name} {} zones {} stereo frames {sum}",
                e.samples.len(),
                pcm.clone().count() / 2
            );
            assert_eq!(
                (e.samples.len(), pcm.count(), sum),
                (count, 2 * frames, digest)
            );
            assert!(e
                .samples
                .iter()
                .all(|s| s.zone.as_ref().unwrap().channels == 2));
            assert_eq!(e.samples.iter().filter(|s| s.end > 0).count(), loops);
            assert_eq!(
                e.samples
                    .iter()
                    .filter(|s| s.end > 0 && s.decay > 0.)
                    .count(),
                decaying
            );
            let mut l = vec![0.; 44100 * 8];
            let mut r = l.clone();
            for once in [false, true] {
                e.event(129, 0);
                e.one_shot = once;
                e.event(60, 115);
                e.render(&mut l, &mut r);
                assert!(l.iter().zip(&r).any(|(a, b)| (a - b).abs() > 1e-5));
                if loops == 0 || once {
                    assert!(l[7 * 44100..].iter().all(|x| x.abs() < 1e-6));
                } else if decaying == 0 {
                    assert!(l[7 * 44100..].iter().any(|x| x.abs() > 1e-4));
                }
            }
        }
    }
    #[test]
    fn legacy_playback() {
        use nsmp::encode::*;
        for layout in [codec::Layout::V2, codec::Layout::V3] {
            for channels in [1, 2] {
                let input: Vec<i16> = (0..22050)
                    .flat_map(|i| {
                        [((i as f32 * 0.07).sin() * 8600.) as i16, 0]
                            .into_iter()
                            .take(channels as usize)
                    })
                    .collect();
                let bank = instrument(
                    &input,
                    &Options::new("Legacy").channels(channels).layout(layout),
                )
                .unwrap();
                let mut e = Engine::load_synth(&bank.to_bytes().unwrap())
                    .unwrap_or_else(|| panic!("{layout:?} / {channels}"));
                e.event(60, 115);
                let (mut l, mut r) = ([0.; 4096], [0.; 4096]);
                e.render(&mut l, &mut r);
                assert!(l.iter().any(|x| x.abs() > 0.001));
                if channels == 2 {
                    assert!(r.iter().all(|x| x.abs() < 1e-5));
                }
            }
        }
    }
    #[test]
    fn stereo_one_shot() {
        use nsmp::encode::*;
        let input: Vec<i16> = (0..44100)
            .flat_map(|i| [((i as f32 * 0.1).sin() * 10000.) as i16, 0])
            .collect();
        let drawbar_format::Sample::V3(bank) =
            instrument(&input, &Options::new("Stereo").channels(2).layout(V4)).unwrap()
        else {
            panic!()
        };
        let mut bytes = Cursor::new(vec![]);
        bank.write_to(&mut bytes).unwrap();
        let mut e = Engine::load_synth(bytes.get_ref()).unwrap();
        e.event(60, 120);
        let mut l = vec![0.; 96000];
        let mut r = l.clone();
        e.render(&mut l, &mut r);
        assert!(l[..44000].iter().any(|x| x.abs() > 0.01));
        assert!(r.iter().all(|x| *x == 0.) && l[50000..].iter().all(|x| x.abs() < 0.00001));
    }
}
