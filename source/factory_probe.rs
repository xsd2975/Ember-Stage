//! Offline probe for locally supplied Stage 4 programs. Never used by the plug-in.
use super::*;
use std::io::{Read, Write};

#[test]
#[ignore = "set EMBER_RESTORE to a local Stage 4 backup"]
fn inspect_restore_sections() {
    let source = fs::File::open(std::env::var_os("EMBER_RESTORE").unwrap()).unwrap();
    let mut archive = zip::ZipArchive::new(source).unwrap();
    let mut counts = [0; 5];
    let mut failed = 0;
    let mut refs = std::collections::BTreeSet::new();
    let mut sounds = std::collections::BTreeSet::new();
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).unwrap();
        let path = PathBuf::from(entry.name());
        let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
        if matches!(ext, "npno" | "nsmp4") {
            sounds.insert((
                ext == "npno",
                library_id(path.file_stem().unwrap().to_str().unwrap()),
            ));
            continue;
        }
        let Some(kind) = ["ns4o", "ns4n", "ns4y", "ns4l", "ns4t"]
            .iter()
            .position(|&s| s == ext)
        else {
            continue;
        };
        let mut data = Vec::new();
        entry.by_ref().take(869).read_to_end(&mut data).unwrap();
        assert_eq!(entry.size(), data.len() as u64);
        let valid = match kind {
            3 => ns4::live::read_from(&mut Cursor::new(data)).is_ok(),
            4 => ns4::settings::read_from(&mut Cursor::new(data)).is_ok(),
            _ => {
                let mut body = [0; 824];
                let mut ids = [0; 7];
                // SAFETY: same input length and two distinct output buffers as the plug-in.
                let mask = unsafe {
                    crate::section::em_section(
                        data.as_ptr(),
                        data.len(),
                        kind as u8,
                        body.as_mut_ptr(),
                        ids.as_mut_ptr(),
                    )
                };
                for id in ids.into_iter().filter(|&id| id != 0) {
                    refs.insert((kind == 1, id));
                }
                mask != 0
            }
        };
        if valid {
            counts[kind] += 1;
        } else {
            println!("Rejected {path:?}");
            failed += 1;
        }
    }
    println!(
        "Organ, piano, synth, live, settings: {counts:?}, {} distinct section sounds",
        refs.len()
    );
    if !sounds.is_empty() {
        println!(
            "Missing in backup: {:?}",
            refs.difference(&sounds).collect::<Vec<_>>()
        );
    }
    assert_ne!(counts, [0; 5]);
    assert_eq!(failed, 0);
}

fn peaks(a: &mut Artist) -> [f32; 2] {
    std::array::from_fn(|scene| {
        let mut panel = a.panel;
        panel.scene = scene as u8;
        a.configure(panel, 48000., [0.68, 0.5, 0.4, 0.5, 0.16, 0.22]);
        a.reset();
        for key in [30, 43, 55, 61, 69, 78, 89, 99] {
            a.event(144, key, 105);
        }
        let (mut l, mut r) = ([0.; 512], [0.; 512]);
        let mut peak = 0f32;
        for _ in 0..24 {
            a.render(&mut l, &mut r, 0.68, 0.16);
            for x in l.iter().chain(&r) {
                assert!(x.is_finite(), "non-finite sample");
                peak = peak.max(x.abs());
            }
        }
        peak
    })
}

// Test the scene selected at recall, independently of the layer mask. Checking
// only scenes that the parser marked nonempty used to miss silent Programs.
#[test]
#[ignore = "set EMBER_FACTORY_BANK to an installed factory bank directory"]
fn verify_factory_recall() {
    let dir = PathBuf::from(std::env::var_os("EMBER_FACTORY_BANK").unwrap());
    let mut files = vec![];
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|x| x == "ns4p") {
            let (p, _) = parse(&path).unwrap();
            files.push((p.piano_a.model_id.id(), p.piano_b.model_id.id(), path));
        }
    }
    assert!(!files.is_empty());
    files.sort();
    let mut cache = Cache::default();
    let mut failed = vec![];
    let mut active = [0; 2];
    for (i, (_, _, path)) in files.iter().enumerate() {
        let mut a = match Artist::load(path, &mut cache) {
            Ok(a) => a,
            Err(e) => {
                failed.push((path, e));
                continue;
            }
        };
        let selected = a.panel.scene as usize;
        let masks = a.panel.masks;
        let samples = peaks(&mut a);
        for s in 0..2 {
            active[s] += usize::from(masks[s] != 0);
            if (s == selected || masks[s] != 0) && (masks[s] == 0 || samples[s] < 1e-6) {
                failed.push((
                    path,
                    format!("scene {s}, masks {masks:?}, peaks {samples:?}"),
                ));
            }
        }
        println!(
            "{}\t{}\t{selected}\t{}\t{}\t{}\t{}",
            i + 1,
            path.file_stem().unwrap().to_string_lossy(),
            masks[0],
            masks[1],
            samples[0],
            samples[1]
        );
    }
    println!("{} files, active scenes {active:?}", files.len());
    assert!(failed.is_empty(), "{failed:#?}");
}

#[test]
#[ignore = "local Program archive and library, see factory_audit.py"]
fn inspect_program_banks() {
    let dir = PathBuf::from(std::env::var_os("EMBER_FACTORY_PROBE").unwrap());
    let mut out = fs::File::create_new(dir.join("report.tsv")).unwrap();
    let render = std::env::var_os("EMBER_FACTORY_RENDER").is_some();
    let mut cache = Cache::default();
    let mut files = vec![];
    for entry in fs::read_dir(&dir).unwrap() {
        let file = entry.unwrap().path();
        if file.extension().is_some_and(|s| s == "ns4p") {
            let (p, _) = parse(&file).unwrap_or_else(|e| panic!("{file:?}: {e}"));
            files.push((p.piano_a.model_id.id(), p.piano_b.model_id.id(), file));
        }
    }
    assert!(!files.is_empty());
    files.sort();
    writeln!(out, "file\tversion\tscene1\tscene2\tpianoA\tpianoB\tsynthA\tsynthB\tsynthC\twave\tstatus\tpeak1\tpeak2").unwrap();
    for (_, _, file) in files {
        let (p, version) = parse(&file).unwrap();
        let scenes = routing(&p).scenes;
        let mask = scenes[0].layers | scenes[1].layers;
        let mut ids = [
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
        ];
        for (j, a) in [&p.piano_a, &p.piano_b].iter().enumerate() {
            if mask & (1 << (2 + j)) != 0 {
                ids[j] = format!("{:08x}", a.model_id.id());
            }
        }
        let mut waves = 0;
        for (j, (a, v)) in [
            (&p.synth_a_performance, &p.synth_a_voice),
            (&p.synth_b_performance, &p.synth_b_voice),
            (&p.synth_c_performance, &p.synth_c_voice),
        ]
        .into_iter()
        .enumerate()
        {
            if mask & (1 << (4 + j)) != 0 && !a.extern_enabled {
                if !a.samples_analog {
                    ids[j + 2] = format!("{:08x}", a.sample_id.id());
                } else if raw(v.analog_type_knob_1) == 3 {
                    waves += 1;
                }
            }
        }
        write!(
            out,
            "{}\t{version}\t{}\t{}\t{}\t{waves}\t",
            file.file_stem().unwrap().to_str().unwrap(),
            scenes[0].layers,
            scenes[1].layers,
            ids.join("\t")
        )
        .unwrap();
        if render {
            match Artist::load(&file, &mut cache) {
                Ok(mut artist) => {
                    let missing_table = artist.panel.kinds.contains(&12)
                        || artist
                            .oscillators
                            .iter()
                            .flatten()
                            .any(|osc| osc.super_table_id().is_some() && osc.table.is_none());
                    let [x, y] = peaks(&mut artist);
                    let status = if missing_table {
                        "missing table"
                    } else {
                        "loaded"
                    };
                    writeln!(out, "{status}\t{x}\t{y}").unwrap();
                }
                Err(e) => writeln!(out, "{e}\t\t").unwrap(),
            }
        } else {
            writeln!(out, "parsed\t\t").unwrap();
        }
    }
}
