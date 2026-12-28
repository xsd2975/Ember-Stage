//! Compare the actual Rust file decoder and the production note builder with
//! the individual note and damper words produced by the ARM, before mixing.
use super::*;
use std::{env, fs, path::PathBuf, sync::Arc};

fn home() -> PathBuf {
    PathBuf::from(
        env::var_os("EMBER_PIANO_LAB").unwrap_or_else(|| "target/piano_lab".into()),
    )
}
fn load_tables() -> Arc<Tables> {
    Arc::new(
        Tables::read(
            &fs::read(home().parent().unwrap().join("images/arm/bank0_CODE.bin")).unwrap(),
        )
        .unwrap(),
    )
}

#[test]
#[ignore = "requires local .npno files and piano_arm_lab.py captures"]
fn piano_arm_words() {
    let root = home();
    let tables = load_tables();
    let mut count = 0;
    let mut bad = Vec::new();
    let mut max = [0f64; 8];
    for entry in fs::read_dir(&root).unwrap() {
        let path = entry.unwrap().path();
        let Some(name) = path
            .file_stem()
            .and_then(|n| n.to_str())
            .and_then(|s| s.strip_prefix("arm-P"))
        else {
            continue;
        };
        if name.len() != 4
            || !name.bytes().all(|b| b.is_ascii_digit())
            || !path.ends_with(format!("arm-P{name}.csv"))
        {
            continue;
        }
        let bytes = fs::read(root.join(format!("host/P{name}.npno"))).unwrap();
        let mut e = crate::Engine::load(&bytes).unwrap();
        let p = &mut e.piano;
        p.tables = Some(tables.clone());
        p.active = true;
        p.set_rate(FS, 0);
        for line in fs::read_to_string(&path).unwrap().lines().skip(1) {
            let row: Vec<_> = line.split(',').collect();
            let n = |i: usize| row[i].parse::<f64>().unwrap();
            let key = n(1) as u8;
            let vel = n(2) as u8;
            p.touch = n(3) as u8;
            p.comp = n(4) as u8;
            e.resonance = n(5) != 0.;
            p.soft_release = n(6) != 0.;
            let (root, rate) = e.keys[key as usize];
            let groups = &e.map[root * 3..root * 3 + 3];
            let note = p
                .note(
                    key,
                    vel,
                    0.5,
                    e.resonance,
                    Pedals::default(),
                    groups,
                    &e.samples,
                )
                .unwrap();
            let index = (1 + root as i32 - key as i32).clamp(0, npno::DECAYS as i32 - 1) as usize;
            let hold = |id: usize| {
                (2. * e.samples[id].ladder[index] as f64 / npno::DECAY_PER_UNIT).round()
            };
            // These first ARM captures used an empty meter (equal,
            // full-scale slots). The metered sweep below varies them.
            let up = note
                .companion
                .and_then(|c| c.release)
                .or(note.release)
                .and_then(|state| p.release_record(key, state, 1, &groups[2], &e.samples));
            let rel = up.map_or(-1., |pair| pair.0 as f64);
            let mut damper = [1., 1., 0., 0.];
            // ARM words describe one control update every *two* SMP frames.
            match p.release(key, note.id, FS * 0.5, 0.4, false, false) {
                Damping::Free => (),
                Damping::Exponential(rate) => damper[0] = rate as f64,
                Damping::Shape { a, b, .. } => {
                    damper[1] = a;
                    damper[2] = b;
                }
                Damping::Ramp { remaining } => {
                    damper[3] = -(0.5 * Q / f64::from(remaining.round())).floor() / Q
                }
            }
            let diff = [
                p.position(vel as f32) as f64 - n(7),
                note.id as f64 - n(8),
                (note.level as f64 - n(9)) * Q,
                (rate / FS - n(10)) * 16777216.,
                hold(note.id) - n(11),
                rel - n(18),
                (up.map_or(0., |pair| pair.1 as f64) - n(19)) * Q,
                up.map_or(0., |pair| hold(pair.0)) - n(20),
            ];
            for (m, d) in max.iter_mut().zip(diff) {
                *m = m.max(d.abs());
            }
            let levels = [0., 0., 2., 1., 0., 0., 2., 0.];
            if diff
                .into_iter()
                .zip(levels)
                .any(|(x, limit)| x.abs() > limit)
                || damper
                    .iter()
                    .enumerate()
                    .any(|(j, x)| (x - n(j + 13)).abs() * Q > 1.)
            {
                bad.push(format!("{line} => {diff:?}, damper={damper:?}"));
            }
            count += 1;
        }
    }
    println!("{count} conditions, max differences in position, recording, gain Q23, pitch Q24, hold, key-up recording, gain Q23, hold: {max:?}");
    assert!(
        bad.is_empty(),
        "{} failures\n{}",
        bad.len(),
        bad[..bad.len().min(10)].join("\n")
    );
    assert_eq!(count, 234);
}

#[test]
#[ignore = "requires local piano_arm_lab.py --controls captures"]
fn piano_color_words() {
    let tables = load_tables();
    let mut checks = 0;
    let mut gains = 0;
    for sound in ["P0005", "P0170", "P0184", "P0177", "P0068", "P0117"] {
        let txt = fs::read_to_string(home().join(format!("controls-{sound}.csv"))).unwrap();
        let columns = txt.lines().next().unwrap().split(',').collect::<Vec<_>>();
        for row in txt.lines().skip(1) {
            let data = row.split(',').collect::<Vec<_>>();
            let get = |key: &str| data[columns.iter().position(|x| *x == key).unwrap()];
            let mode = get("mode").parse::<u8>().unwrap();
            if get("res") != "0" {
                continue;
            }
            let key = get("note").parse().unwrap();
            let velocity = get("vel").parse().unwrap();
            for (vel, label) in [(Some(velocity), "timbre_gain"), (None, "up_timbre")] {
                if get(label).is_empty() {
                    continue;
                }
                let want = get(label).parse::<f32>().unwrap();
                assert_eq!(tables.timbre(mode, key, vel), want, "{row} {label}");
                gains += 1;
            }
            checks += 1;
        }
    }
    println!("{checks} notes, {gains} color gains");
    assert_eq!(checks, 90);
    assert_eq!(gains, 156);
}

#[test]
#[ignore = "requires local piano_arm_lab.py --controls and --ramps captures"]
fn piano_pedal_words() {
    let tables = load_tables();
    let mut counts = [0; 2];
    let mut errors = Vec::new();
    for name in ["P0005", "P0068", "P0170"] {
        let mut e =
            crate::Engine::load(&fs::read(home().join(format!("host/{name}.npno"))).unwrap())
                .unwrap();
        e.piano.tables = Some(tables.clone());
        e.piano.active = true;
        e.piano.touch = 1;
        e.piano.set_rate(FS, 0);
        for (j, kind) in ["controls", "ramps"].into_iter().enumerate() {
            let txt = fs::read_to_string(home().join(format!("{kind}-{name}.csv"))).unwrap();
            let columns = txt.lines().next().unwrap().split(',').collect::<Vec<_>>();
            for row in txt.lines().skip(1) {
                let data = row.split(',').collect::<Vec<_>>();
                let get = |key: &str| data[columns.iter().position(|x| *x == key).unwrap()];
                if j == 0 && get("res") == "0" {
                    continue;
                }
                let key = get("note").parse::<u8>().unwrap();
                let velocity = get("vel").parse().unwrap();
                let before = get("pedal").parse().unwrap();
                let root = e.keys[key as usize].0;
                let note = e
                    .piano
                    .note(
                        key,
                        velocity,
                        0.5,
                        get("res") == "1",
                        Pedals {
                            depth: before,
                            soft: false,
                        },
                        &e.map[3 * root..3 * root + 3],
                        &e.samples,
                    )
                    .unwrap();
                let c = note.companion.unwrap();
                let initial = initial_mix(before, c.bank);
                let index =
                    (1 + root as i32 - key as i32).clamp(0, npno::DECAYS as i32 - 1) as usize;
                let mut check = |field: &str, actual: f32| {
                    let observed = get(field).parse::<f32>().unwrap();
                    if observed != actual {
                        errors.push(format!("{name} k={key} v={velocity} pedal={before}, {field}: {actual} vs {observed}"));
                    }
                };
                check("record", note.id as f32);
                check("extra", c.id as f32);
                check("gain", note.level);
                check("companion", c.level);
                check("timbre_gain", initial[0]);
                check("companion_ramp", initial[1] * 0.25);
                check(
                    "companion_rate",
                    (2. * e.samples[c.id].ladder[index] as f64 / npno::DECAY_PER_UNIT).round()
                        as f32,
                );
                if j == 1 {
                    let after = get("target").parse().unwrap();
                    let [plain, wet] = e.piano.pedal_weights(key, c.bank, before, after);
                    check("plain_max", plain[0] * 0.25);
                    check("plain_step", plain[1] * 0.5);
                    check("damper_max", wet[0] * 0.25);
                    check("damper_step", wet[1] * 0.5);
                } else if before == 64 {
                    let Damping::Exponential(f) =
                        e.piano.release(key, note.id, FS * 0.5, 0.4, true, false)
                    else {
                        panic!("{row}")
                    };
                    check("key_off", f);
                }
                counts[j] += 1;
            }
        }
    }
    println!(
        "{} initial, {} moving pedal conditions",
        counts[0], counts[1]
    );
    assert!(
        errors.is_empty(),
        "{} differences\n{}",
        errors.len(),
        errors[..errors.len().min(20)].join("\n")
    );
    assert_eq!(counts, [48, 126]);
}

#[test]
#[ignore = "requires local piano_arm_lab.py --expression captures"]
fn piano_expression_words() {
    let root = home();
    let tables = load_tables();
    let mut count = 0;
    let mut checks = 0;
    let mut decay_errors = Vec::new();
    let mut decays = 0;
    let mut errors = Vec::new();
    for path in fs::read_dir(&root).unwrap().map(|f| f.unwrap().path()) {
        let Some(name) = path
            .file_stem()
            .and_then(|s| s.to_str())
            .and_then(|s| s.strip_prefix("expression-"))
        else {
            continue;
        };
        if path.extension().is_none_or(|s| s != "csv") {
            continue;
        }
        let mut e = crate::Engine::load(&fs::read(root.join(format!("host/{name}.npno"))).unwrap())
            .unwrap();
        e.piano.tables = Some(tables.clone());
        e.piano.active = true;
        e.mechanics = Some(Box::default());
        let txt = fs::read_to_string(&path).unwrap();
        let columns = txt.lines().next().unwrap().split(',').collect::<Vec<_>>();
        for row in txt.lines().skip(1) {
            let data = row.split(',').collect::<Vec<_>>();
            let get = |k: &str| data[columns.iter().position(|x| *x == k).unwrap()];
            let n = |k: &str| get(k).parse::<u8>().unwrap();
            let (key, vel) = (n("note"), n("vel"));
            e.event(129, 0);
            e.piano.touch = n("touch");
            e.piano.comp = n("comp");
            e.resonance = n("res") != 0;
            e.piano.unison = n("unison");
            e.piano.soft_release = n("soft") != 0;
            e.piano.set_rate(FS, 0);
            assert_eq!(n("mode"), 0);
            e.event(128, n("pedal"));
            e.mechanics.as_mut().unwrap().soft = n("cc67") >= 64;
            e.event(i32::from(key), vel);
            let mut check = |field: &str, actual: f64| {
                let want = get(field).parse::<f64>().unwrap();
                checks += 1;
                if (want - actual).abs() > 1.0e-9 || !actual.is_finite() {
                    errors.push(format!("{name} k={key} v={vel} res={} t={} c={} soft={} uni={} {field}: {actual} vs {want}", e.resonance,e.piano.touch,e.piano.comp,n("cc67"),e.piano.unison));
                }
            };
            check("position", e.piano.position(vel as f32) as f64);
            let main = &e.voices[0];
            let other = &e.voices[1];
            let voice =
                |v: &crate::Voice| (v.strength() > 0.).then_some((v.id, v.level, v.intro_decay));
            for (kind, v, fields) in [
                ("main", main, voice(main)),
                ("extra", main, main.companion.map(|c| c.probe())),
                ("other", other, voice(other)),
            ] {
                check(
                    &format!("{kind}_record"),
                    fields.map_or(-1., |f| f.0 as f64),
                );
                if let Some((id, level, decay)) = fields {
                    check(&format!("{kind}_step"), v.step);
                    check(&format!("{kind}_gain"), level as f64);
                    check(&format!("{kind}_left"), (v.pan[0] * 112.).round() as f64);
                    check(&format!("{kind}_right"), (v.pan[1] * 112.).round() as f64);
                    // Two successive sends can reuse the same control block.
                    let field = format!("{kind}_decay");
                    if !get(&field).is_empty() {
                        let raw = get(&field).parse::<f64>().unwrap();
                        let expected = (1. - raw * 0.5 / Q).sqrt() as f32;
                        decays += 1;
                        if decay != expected {
                            let ladder = e.samples[id]
                                .ladder
                                .map(|a| (2. * a as f64 / npno::DECAY_PER_UNIT).round() as i32);
                            decay_errors.push(format!(
                                "{name} k={key} id={id} {kind} {ladder:?} vs {raw}, got {decay}"
                            ));
                        }
                    }
                }
            }
            let root = e.keys[key as usize].0;
            let up = main
                .companion
                .and_then(|c| c.release)
                .or(main.release_sample)
                .and_then(|state| {
                    e.piano
                        .release_record(key, state, 1, &e.map[3 * root + 2], &e.samples)
                });
            check("up_record", up.map_or(-1., |p| p.0 as f64));
            check("up_gain", up.map_or(0., |p| p.1 as f64));
            count += 1;
        }
    }
    errors.extend(decay_errors);
    checks += decays;
    println!("{count} pedal / Unison conditions, {checks} checks");
    assert!(
        errors.is_empty(),
        "{} differences\n{}",
        errors.len(),
        errors[..errors.len().min(38)].join("\n")
    );
    assert_eq!(count, 213);
}

#[test]
#[ignore = "requires local piano_meter_lab.py captures"]
fn piano_key_up_words() {
    let root = home();
    let tables = load_tables();
    let (mut count, mut ties, mut order) = (0, 0, 0);
    for path in fs::read_dir(&root).unwrap().map(|f| f.unwrap().path()) {
        let Some(name) = path
            .file_stem()
            .and_then(|s| s.to_str())
            .and_then(|s| s.strip_prefix("meters-"))
        else {
            continue;
        };
        if path.extension().is_none_or(|s| s != "csv") {
            continue;
        }
        let mut e = crate::Engine::load(&fs::read(root.join(format!("host/{name}.npno"))).unwrap())
            .unwrap();
        e.piano.tables = Some(tables.clone());
        e.piano.active = true;
        e.mechanics = Some(Box::default());
        let txt = fs::read_to_string(&path).unwrap();
        let columns = txt.lines().next().unwrap().split(',').collect::<Vec<_>>();
        for row in txt.lines().skip(1) {
            let data = row.split(',').collect::<Vec<_>>();
            let get = |k: &str| data[columns.iter().position(|x| *x == k).unwrap()];
            let n = |k: &str| get(k).parse::<u8>().unwrap();
            let (key, vel) = (n("note"), n("vel"));
            e.event(129, 0);
            e.piano.touch = n("touch");
            e.piano.comp = n("comp");
            e.resonance = n("res") != 0;
            e.piano.unison = n("unison");
            e.piano.soft_release = n("soft") != 0;
            e.piano.set_rate(FS, 0);
            e.piano.mode = n("mode");
            e.event(128, n("pedal"));
            e.mechanics.as_mut().unwrap().soft = n("cc67") >= 64;
            e.event(i32::from(key), vel);
            let main = &e.voices[0];
            let other = &e.voices[1];
            let reads = [
                (n("extra_db"), main.companion.and_then(|c| c.release)),
                (n("main_db"), main.release_sample),
                (n("other_db"), other.release_sample),
            ];
            let db = reads
                .iter()
                .filter(|(_, s)| s.is_some())
                .map(|r| r.0)
                .min()
                .unwrap();
            let region = &e.map[3 * e.keys[key as usize].0 + 2];
            let hits: Vec<_> = reads
                .into_iter()
                .filter(|(d, _)| *d == db)
                .filter_map(|(_, s)| s)
                .map(|s| e.piano.release_record(key, s, db, region, &e.samples))
                .collect();
            let id = get("up_record").parse::<i32>().unwrap();
            let gain =
                get("up_gain").parse::<f32>().unwrap() * get("up_timbre").parse::<f32>().unwrap();
            let matched = hits.iter().position(|h| {
                h.map_or(-1, |a| a.0 as i32) == id
                    && (h.map_or(0., |a| a.1) - gain).abs() <= 2. / 8388608.
            });
            assert!(matched.is_some(), "{row} => {hits:?}");
            // Equal meter values are resolved in physical slot order on
            // the ARM. This probe rebuilds each note in an empty engine.
            ties += usize::from(hits.len() > 1);
            order += usize::from(matched.unwrap() != 0);
            count += 1;
        }
    }
    println!("{count} release words, {ties} ties, {order} alternate tied slots");
    assert_eq!(count, 248);
    assert!(order <= 1);
}

#[test]
#[ignore = "requires local piano_spread_lab.py captures"]
fn piano_unison_pitch() {
    let root = home();
    let mut count = 0;
    let mut errors = Vec::new();
    for name in [
        "P0005", "P0068", "P0170", "P0210", "P0184", "P0377", "P0221", "P0177",
    ] {
        let path = root.join(format!("spread-{name}.csv"));
        let mut e = crate::Engine::load(&fs::read(root.join(format!("host/{name}.npno"))).unwrap())
            .unwrap();
        e.piano.active = true;
        e.piano.set_rate(FS, 0);
        for line in fs::read_to_string(&path).unwrap().lines().skip(1) {
            let mut f = line.split(',');
            let k = f.next().unwrap().parse::<u8>().unwrap();
            let u = f.next().unwrap().parse::<u8>().unwrap();
            let cents = f.next().unwrap().parse::<u8>().unwrap();
            let main = f.next().unwrap().parse::<f64>().unwrap();
            let partner = f.next().unwrap().parse::<f64>().unwrap();
            e.event(129, 0);
            e.piano.unison = u;
            e.event(i32::from(k), 90);
            let shift = e.piano.unison_cents(k);
            let a = e.voices[0].step;
            let b = if e.voices[1].held {
                e.voices[1].step
            } else {
                0.
            };
            if shift != cents || a != main || b != partner {
                errors.push(format!("{name} {line} => {shift} {a} {b}"));
            }
            count += 1;
        }
    }
    println!("{count} Unison pitch settings");
    assert!(
        errors.is_empty(),
        "{} pitch differences\n{}",
        errors.len(),
        errors[..errors.len().min(24)].join("\n")
    );
    assert_eq!(count, 940);
}

#[test]
#[ignore = "requires local images and piano_arm_lab.py fixtures"]
fn piano_native_probes() {
    use std::io::Write;
    let base = home();
    let dest = base.join("probes");
    fs::create_dir_all(&dest).unwrap();
    let tables = load_tables();
    for name in [
        "P0005", "P0170", "P0184", "P0177", "P0210", "P0068", "P0117", "P0028", "P0377", "P0214",
        "P0172", "P0221",
    ] {
        let mut e = crate::Engine::load(&fs::read(base.join(format!("host/{name}.npno"))).unwrap())
            .unwrap();
        e.piano.active = true;
        e.piano.tables = Some(tables.clone());
        e.piano.touch = 1;
        for timbre in 0..8 {
            e.piano.set_rate(FS, timbre);
            e.piano.reset();
            let mut output = Vec::new();
            for i in 0..16384 {
                let y = e.piano.filter(if i == 0 { 1. } else { 0. }, 0);
                assert!(y.is_finite() && y.abs() < 64.);
                assert_eq!(e.piano.filter(0., 1), 0.);
                output.extend_from_slice(&y.to_le_bytes());
            }
            fs::write(dest.join(format!("ir-{name}-{timbre}.f32")), output).unwrap();
        }
        let mut out = fs::File::create(dest.join(format!("rows-{name}.csv"))).unwrap();
        writeln!(
            out,
            "key,root,bank,id,ch,rate,layer,threshold,trim,pitch,loss,decay,start,end"
        )
        .unwrap();
        let keys: &[usize] = if name == "P0005" {
            &[36, 48, 60, 67, 82, 84]
        } else if name == "P0028" || name == "P0117" {
            &[41, 58, 76]
        } else {
            &[60]
        };
        for &k in keys {
            let (root, rate) = e.keys[k];
            if root >= 128 {
                continue;
            }
            let upper = (root + 1..128)
                .find(|i| !e.map[i * 3].is_empty())
                .unwrap_or(root);
            for index in [root, upper] {
                for bank in 0..3 {
                    for &id in &e.map[3 * index + bank] {
                        let sample = &e.samples[id];
                        let file = e.piano.sound.as_ref().unwrap();
                        let rec = &file.records[id];
                        let info = &file.keys[if index == root { k } else { index }];
                        let d = (1 + index as i32 - k as i32).clamp(0, npno::DECAYS as i32 - 1)
                            as usize;
                        writeln!(
                            out,
                            "{k},{index},{bank},{id},{},{},{},{},{},{},{},{},{},{}",
                            e.ch,
                            if index == root {
                                rate
                            } else {
                                e.keys[index].1 * 2f64.powf((k as f64 - index as f64) / 12.)
                            },
                            sample.layer,
                            sample.threshold,
                            rec.trim,
                            info.pitch,
                            info.trim,
                            (sample.ladder[d] as f64 / npno::DECAY_PER_UNIT).round() as u32,
                            sample.start,
                            sample.end
                        )
                        .unwrap();
                        if k != 60 && name != "P0005" {
                            continue;
                        }
                        let pcm = sample
                            .data
                            .iter()
                            .take(e.ch * 36000)
                            .flat_map(|v| v.to_le_bytes())
                            .collect::<Vec<_>>();
                        fs::write(dest.join(format!("note-{name}-{id}.i16")), pcm).unwrap();
                    }
                }
            }
        }
    }
}
