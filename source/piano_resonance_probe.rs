//! Controlled ARM-to-runtime comparison. No firmware, note tables or
//! sample recordings are part of the fixtures checked in here.
use super::*;
use std::{env, fs, path::PathBuf, sync::Arc};

fn home() -> PathBuf {
    env::var_os("EMBER_PIANO_LAB")
        .map_or_else(|| "target/piano_lab".into(), PathBuf::from)
}
fn captures() -> PathBuf {
    env::var_os("EMBER_RESONANCE_LAB")
        .map_or_else(|| "target/piano_resonance".into(), PathBuf::from)
}
fn load(name: &str) -> Engine {
    load_file(home().join(format!("host/{name}.npno")))
}
fn load_file(path: PathBuf) -> Engine {
    let root = home();
    let code = fs::read(root.parent().unwrap().join("images/arm/bank0_CODE.bin")).unwrap();
    let tables = super::super::Tables::read(&code).unwrap();
    assert!(tables.resonance.is_some());
    drop(code);
    let mut e = Engine::load(&fs::read(path).unwrap()).unwrap();
    e.mechanics = Some(Box::default());
    e.piano.tables = Some(Arc::new(tables));
    e.piano.active = true;
    e.piano.touch = 1;
    e.piano.set_rate(FS, 0);
    e.sympathetic = true;
    e
}

#[test]
#[ignore = "requires piano_resonance_pairs.py --prepare and OS tables"]
fn piano_resonance_trace() {
    use crate::piano_clock::LATENCY;
    use std::fmt::Write;
    let root = captures().join("multipiano");
    let mut e = load_file(root.join("host/P0005.npno"));
    e.sr = FS;
    e.p[5] = 0.22; // Program's unity trim for release samples.
    let mut dry = e.clone();
    dry.sympathetic = false;
    dry.resonance = false;
    let kernel = crate::piano_clock::prepare();
    let mut rows = String::from("case,tick,slot,key,id,kind,frames,dry_frames\n");
    let commands = fs::read_to_string(root.join("commands.csv")).unwrap();
    let mut last = "";
    let mut index = 0;
    let mut pedal_case = false;
    let mut previous = 0;
    for line in commands.lines().skip(1) {
        let mut it = line.split(',');
        let name = it.next().unwrap();
        assert!(name.bytes().all(|c| c.is_ascii_alphanumeric()));
        let tick: u32 = it.next().unwrap().parse().unwrap();
        let key: i32 = it.next().unwrap().parse().unwrap();
        let value: u8 = it.next().unwrap().parse().unwrap();
        if last != name {
            e.event(255, 0);
            dry.event(255, 0);
            last = name;
            index = 0;
            pedal_case = false;
            previous = 0;
        }
        // Reproducing elapsed frames is necessary for dispatch. A pending
        // start cannot be reclaimed as a live string on the next note.
        let now = (f64::from(tick) * FS / 24000.).floor() as usize;
        let n = now - previous;
        for engine in [&mut e, &mut dry] {
            engine.render(&mut vec![0.; n], &mut vec![0.; n]);
            engine.event(key, value);
        }
        previous = now;
        if pedal_case {
            // Both keys were struck at full depth. Check again after
            // rendering from pedal-up to each successive key release.
            assert_eq!(active(&e).count(), 0, "{name} tick {tick}");
        }
        if key == 128 {
            pedal_case |= value == 127;
            continue;
        }
        let mut emit = |key: u8, id: usize, kind: &str, frames: u16, data: Vec<u8>| {
            let dry = if kind == "primary" {
                let v = dry.voices.iter().find(|v| v.held && v.key == key).unwrap();
                (v.wait + LATENCY).to_string()
            } else {
                String::new()
            };
            writeln!(
                rows,
                "{name},{tick},{index},{key},{id},{kind},{frames},{dry}"
            )
            .unwrap();
            fs::write(root.join(format!("predictor-{name}-{index}.f32")), data).unwrap();
            index += 1;
        };
        let read = |mut v: Voice| -> Vec<u8> {
            (0..37000)
                .flat_map(|_| {
                    let step = v.step;
                    v.piano_frame(&e.samples, e.ch, kernel, step, 1., 0.)
                })
                .flat_map(|x| (x * (0.4375 / 8192.)).to_le_bytes())
                .collect()
        };
        if value == 0 {
            for (kind, engine) in [("keyup", &e), ("dry_up", &dry)] {
                let v = *engine
                    .voices
                    .iter()
                    .find(|v| v.up && v.key as i32 == key && v.wait > 0)
                    .unwrap();
                emit(v.key, v.id, kind, v.wait + LATENCY, read(v));
            }
            continue;
        }
        let original = *e
            .voices
            .iter()
            .find(|v| v.held && v.key as i32 == key)
            .unwrap();
        for kind in ["primary", "pair"] {
            let mut v = original;
            if kind == "primary" {
                v.companion = None;
            } else if !pedal_case {
                break;
            } else {
                assert!(v.companion.is_some());
            }
            emit(v.key, v.id, kind, v.wait + LATENCY, read(v));
        }
        // Probe the independent pre-IIR recordings without a converter.
        for mut s in active(&e).copied().filter(|s| s.strike as i32 == key) {
            let v = s.playback;
            s.playback.wait = 0;
            let mut left = vec![0.; 35000];
            let mut right = left.clone();
            s.render(&e.samples, e.ch, 1., kernel, &mut left, &mut right);
            let data: Vec<u8> = left
                .into_iter()
                .zip(right)
                .flat_map(|(l, r)| [l, r])
                .flat_map(|x| (x * 0.4375).to_le_bytes())
                .collect();
            emit(
                v.key,
                v.id,
                if s.partial_gain.is_some() {
                    "partial"
                } else {
                    "held"
                },
                v.wait + LATENCY,
                data,
            );
        }
    }
    assert!(rows.lines().count() > 1);
    fs::write(root.join("predictors.csv"), rows).unwrap();
}

fn active(e: &Engine) -> impl Iterator<Item = &StringVoice> {
    e.mechanics
        .as_ref()
        .unwrap()
        .strings
        .slots
        .iter()
        .filter(|s| s.playback.level > 0.)
}

#[test]
fn piano_resonance_rejects_malformed_images_and_falls_back() {
    assert!(Tables::read(&[]).is_none());
    assert!(Tables::read(&vec![0; 0x2a77a0 + 548]).is_none());
    let mut e = Engine::empty(2);
    e.piano.class = 5;
    e.mechanics = Some(Box::default());
    assert!(!e.strike_strings(60, 100, 1.));
    assert_eq!(active(&e).count(), 0);
}

#[test]
#[ignore = "requires user .npno files and both piano_resonance_lab.py passes (default and --extra)"]
fn piano_resonance_arm_commands() {
    let mut largest = [0; 4];
    let mut cases = 0;
    let mut voices = 0;
    let mut errors = vec![];
    for name in ["P0005", "P0068", "P0117", "P0028"] {
        let mut e = load(name);
        for suffix in ["", "-extra"] {
            let csv = fs::read_to_string(captures().join(format!("{name}{suffix}.csv"))).unwrap();
            let mut previous = 0;
            let mut offset = 0;
            for line in csv.lines().skip(1) {
                let row: Vec<_> = line.split(',').collect();
                let n = |i: usize| row[i].parse::<i32>().unwrap();
                let id = n(0);
                if previous != id {
                    previous = id;
                    offset = 0;
                    cases += 1;
                    e.event(255, 0);
                    e.piano.set_rate(FS, n(5) as u8);
                    e.piano.comp = n(6) as u8;
                    e.piano.touch = n(7) as u8;
                    e.acoustic_levels[0] = 10f32.powf(n(4) as f32 / 20.);
                    e.event(128, n(8) as u8);
                    e.mechanics.as_mut().unwrap().soft = n(9) >= 64;
                    // Only evaluate requests caused by the last key-down.
                    e.sympathetic = false;
                    for key in row[1].split_whitespace() {
                        e.event(key.parse().unwrap(), 90);
                    }
                    e.sympathetic = true;
                    if n(10) != 0 {
                        // The reference uses a busy SMP meter, while the
                        // engine reserves capacity by counting active voices.
                        let held = e.voices.iter().find(|v| v.held).copied().unwrap();
                        e.voices.fill(held);
                    }
                    e.event(n(2), n(3) as u8);
                    assert_eq!(active(&e).count(), n(11) as usize, "{name}{suffix} {line}");
                }
                if n(11) == 0 {
                    continue;
                }
                let s = active(&e).nth(offset).unwrap();
                offset += 1;
                voices += 1;
                let (base, cents, position, rise) = s.request;
                let v = s.playback;
                let got = [
                    base as i32,
                    v.key as i32 - base as i32,
                    cents,
                    position as i32,
                    v.id as i32,
                    rise as i32,
                ];
                let want = [n(12), n(13), n(14), n(15), n(16), n(20)];
                let errors_here = [
                    (v.step * 16777216.).round() as i32 - n(17),
                    (v.level * Q as f32).round() as i32 - n(18),
                    s.target - n(19),
                    (s.increment * 2.).round() as i32 - n(21),
                ];
                for (peak, diff) in largest.iter_mut().zip(errors_here) {
                    *peak = (*peak).max(diff.abs());
                }
                if got != want
                    || errors_here
                        .into_iter()
                        .zip([1, 2, 4, 1])
                        .any(|(v, limit)| v.abs() > limit)
                {
                    errors.push(format!(
                        "{name}{suffix} {line} got {got:?} diff {errors_here:?}"
                    ));
                }
            }
        }
    }
    println!("piano_resonance {cases} cases, {voices} commands, max abs (step Q24, level Q23, target Q23, slope Q23) {largest:?}, failures {}",errors.len());
    assert!(errors.is_empty(), "{:#?}", &errors[..errors.len().min(16)]);
}

#[test]
#[ignore = "requires user's OS tables and P0005"]
fn piano_resonance_lifecycle() {
    let mut e = load("P0005");
    let mut l = vec![0.; 8192];
    let mut r = l.clone();
    let tick = |e: &mut Engine| e.render(&mut [0.; 256], &mut [0.; 256]);
    e.sympathetic = false;
    e.event(36, 90);
    e.event(48, 90);
    e.sympathetic = true;
    e.event(60, 100);
    assert_eq!(active(&e).count(), 3);
    assert_eq!(active(&e).next().unwrap().target, 1096356);
    tick(&mut e);
    let mut strike_first = e.clone();
    strike_first.event(60, 0);
    tick(&mut strike_first);
    let partial = active(&strike_first).next().unwrap();
    assert_eq!(partial.contributors, 0);
    let coeff = |code: usize| e.piano.tables.as_ref().unwrap().release[code].sqrt() as f32;
    assert!(matches!(partial.playback.damper,Damping::Exponential(v) if v == coeff(20)));
    assert!(active(&strike_first).skip(1).all(|s| s.contributors != 0));
    for _ in 0..6 {
        tick(&mut strike_first);
    }
    assert_eq!(active(&strike_first).count(), 2);
    assert!(active(&strike_first).all(|s| s.partial_gain.is_none()));
    let release_last = coeff(40);
    e.event(48, 0);
    tick(&mut e);
    let first = active(&e).next().unwrap();
    assert_eq!(first.contributors, 1u128 << 36);
    assert_eq!(first.target, 558072);
    e.event(36, 0);
    tick(&mut e);
    assert!(active(&e).all(|s| s.contributors == 0));
    assert!(
        matches!(active(&e).next().unwrap().playback.damper,Damping::Exponential(v) if v == release_last)
    );
    for _ in 0..5 {
        e.render(&mut l, &mut r);
    }
    assert_eq!(active(&e).count(), 0);

    e.event(255, 0);
    e.event(128, 127);
    e.event(48, 90);
    e.event(60, 100);
    tick(&mut e);
    assert_eq!(active(&e).count(), 0);
    e.event(128, 0);
    for _ in 0..20 {
        tick(&mut e);
        assert_eq!(active(&e).count(), 0);
    }
    e.event(60, 0);
    tick(&mut e);
    assert_eq!(active(&e).count(), 0);
    e.event(255, 0);
    e.event(128, 126);
    e.event(48, 90);
    e.event(60, 100);
    assert_eq!(active(&e).count(), 2);
    e.event(255, 0);
    assert_eq!(active(&e).count(), 0);
    for (first, last, reused) in [(48, 67, 2), (67, 48, 1)] {
        assert_eq!(e.string_dispatch(), 0);
        e.event(first, 70);
        assert_eq!(e.string_dispatch(), 0);
        tick(&mut e);
        assert_eq!(e.string_dispatch(), 6);
        e.event(60, 100);
        assert_eq!(e.string_dispatch(), 6);
        tick(&mut e);
        assert_eq!(e.string_dispatch(), 6 - 5 * reused as i16);
        e.event(last, 74);
        assert_eq!(active(&e).filter(|s| s.retire > 0).count(), reused);
        assert!(active(&e).any(|s| s.strike == last as u8));
        tick(&mut e);
        assert!(active(&e).all(|s| s.strike == last as u8));
        assert_eq!(e.string_release_dispatch(last as u8), 1);
        e.event(255, 0);
    }
    for (first, shift) in [(48, 0), (67, -4), (70, 2)] {
        e.event(first, 74);
        tick(&mut e);
        assert_eq!(e.string_release_dispatch(first as u8), 0);
        e.event(60, 100);
        tick(&mut e);
        assert_eq!(e.string_release_dispatch(60), i16::from(first != 70));
        e.event(60, 0);
        tick(&mut e);
        assert_eq!(e.string_release_dispatch(first as u8), shift);
        e.event(255, 0);
    }
    e.piano.unison = 2;
    e.event(48, 90);
    e.event(60, 100);
    assert_eq!(active(&e).count(), 2);
    assert_eq!(e.voices.iter().filter(|v| v.held).count(), 4);
    let mut one = e.clone();
    let mut off = e.clone();
    off.mechanics.as_mut().unwrap().strings = Bank::default();
    let mut dry = [l.clone(), r.clone()];
    let [a, b] = &mut dry;
    off.render(a, b);
    e.render(&mut l, &mut r);
    assert!(l.iter().zip(a.iter()).any(|(v, w)| (v - w).abs() > 1e-6));
    assert!(r.iter().zip(b.iter()).any(|(v, w)| (v - w).abs() > 1e-6));
    for (x, y) in a.chunks_mut(31).zip(b.chunks_mut(31)) {
        one.render(x, y);
    }
    assert_eq!(&l, a);
    assert_eq!(&r, b);
    assert!(l.iter().chain(&r).all(|v| v.is_finite()));
    e.event(255, 0);
    e.piano.class = 2;
    assert!(!e.strike_strings(60, 100, 1.));
    e.piano.class = 5;
    e.piano.tables = None;
    assert!(!e.strike_strings(60, 100, 1.));
}
