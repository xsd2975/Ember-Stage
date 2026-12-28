use super::*;
use std::{fs, io::Write, path::Path};

#[derive(Default)]
struct BankInfo {
    zones: u32,
    loops: u32,
    decaying: u32,
    stereo: u32,
    pedal: u32,
    release: u32,
}
fn bank_info(e: &Engine) -> BankInfo {
    let mut out = BankInfo::default();
    for s in &e.samples {
        out.zones += 1;
        out.stereo += u32::from(s.zone.as_ref().map_or(e.ch, |z| z.channels) == 2);
        if s.end > 0 {
            out.loops += 1;
            out.decaying += u32::from(s.decay > 0.);
        }
    }
    for group in e.map.chunks_exact(3) {
        out.pedal += group[1].len() as u32;
        out.release += group[2].len() as u32;
    }
    out
}

fn inspect(path: &Path) -> String {
    let Ok(bytes) = fs::read(path) else {
        return "read_error".into();
    };
    let sample = path.extension().unwrap() == "nsmp4";
    let Some(mut e) = (if sample {
        Engine::load_synth(&bytes)
    } else {
        Engine::load(&bytes)
    }) else {
        return if drawbar_format::cbin::read_raw(&mut Cursor::new(&bytes)).is_err() {
            "container_error"
        } else {
            "unsupported"
        }
        .into();
    };
    let i = bank_info(&e);
    let mut l = [0.; 8192];
    let mut r = [0.; 8192];
    let keys = (21..=108).filter(|&k| e.keys[k].0 < 128).count();
    let mut peak = 0f32;
    for note in [36, 48, 60, 72, 84, 96] {
        e.event(129, 0);
        e.event(note, 110);
        e.render(&mut l, &mut r);
        for x in l.iter().chain(&r) {
            if !x.is_finite() {
                return "nonfinite".into();
            }
            peak = peak.max(x.abs());
        }
    }
    let state = if peak > 1e-6 { "ok" } else { "quiet" };
    format!(
        "{state}\t{}\t{}\t{}\t{}\t{}\t{}\t{keys}\t{peak:.7}",
        i.zones, i.stereo, i.loops, i.decaying, i.pedal, i.release
    )
}

#[test]
#[ignore = "Optional full local library scan"]
fn local_library() {
    let root = std::path::PathBuf::from(std::env::var("EMBER_LIBRARY").expect("Set EMBER_LIBRARY"));
    let log = root.join("playback.tsv");
    let previous = fs::read_to_string(&log).unwrap_or_default();
    let mut out = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)
        .unwrap();
    if previous.is_empty() {
        writeln!(
            out,
            "file\tbytes\tstatus\tzones\tstereo\tloops\tdecaying\tpedal\trelease\tkeys88\tpeak"
        )
        .unwrap();
    }
    for (lib, ext) in [("Sample Library 4", "nsmp4"), ("Piano Library", "npno")] {
        for cat in fs::read_dir(root.join(lib)).unwrap().flatten() {
            if !cat.path().is_dir() {
                continue;
            }
            for f in fs::read_dir(cat.path()).unwrap().flatten() {
                let path = f.path();
                if path.extension().is_none_or(|s| s != ext) {
                    continue;
                }
                let id = format!(
                    "{}\t{}\t",
                    path.strip_prefix(&root).unwrap().display(),
                    f.metadata().unwrap().len()
                );
                if previous.lines().any(|l| l.starts_with(&id)) {
                    continue;
                }
                let info =
                    std::panic::catch_unwind(|| inspect(&path)).unwrap_or_else(|_| "panic".into());
                writeln!(out, "{id}{info}").unwrap();
                out.flush().unwrap();
            }
        }
    }
}

// Diagnostic only. Bypass Windows file caching without flushing the user's
// system caches. A single aligned read may end with a partial final sector.
#[cfg(windows)]
fn read_direct(path: &Path) -> (Vec<u8>, usize) {
    use std::{io::Read, os::windows::fs::OpenOptionsExt};
    const FILE_FLAG_NO_BUFFERING: u32 = 0x20000000;
    let mut file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_NO_BUFFERING)
        .open(path)
        .unwrap();
    let size = file.metadata().unwrap().len() as usize;
    let padded = size.next_multiple_of(4096);
    let mut bytes = vec![0u8; padded + 4095];
    let offset = bytes.as_ptr().align_offset(4096);
    assert_eq!(
        file.read(&mut bytes[offset..offset + padded]).unwrap(),
        size
    );
    bytes.truncate(offset + size);
    (bytes, offset)
}

/// No ArtistCache, PCM reuse or SSD mirror. Reopen the original on each run.
/// On Windows set EMBER_DIRECT_IO=1 to bypass the OS page cache too.
#[test]
#[ignore = "needs the original Nord library"]
fn uncached_decode() {
    use std::time::Instant;
    let root = std::path::PathBuf::from(std::env::var("EMBER_LIBRARY").unwrap());
    let direct = cfg!(windows) && std::env::var("EMBER_DIRECT_IO").as_deref() == Ok("1");
    let rounds = if direct { 3 } else { 7 };
    println!("direct_io={direct} rounds={rounds}");
    for (name, expected) in [
        (
            "Piano Library/Grand Piano/P0005 - White Grand M 6.3.npno",
            0x4456a9eau32,
        ),
        (
            "Piano Library/Grand Piano/P0001 - White Grand XL 6.3.npno",
            0xc6c9be6fu32,
        ),
        (
            "Piano Library/Upright Piano/P0108 - Grand Upright M 5.4.npno",
            0x4f114059u32,
        ),
        (
            "Sample Library 4/Strings/S0596 - SymphStr Leg Soft Amb 4.1.nsmp4",
            0xc2cc2f9du32,
        ),
    ] {
        let path = root.join(name);
        let mut times = Vec::new();
        let mut reads = Vec::new();
        let mut totals = Vec::new();
        for _ in 0..rounds {
            let total = Instant::now();
            let start = total;
            #[cfg(windows)]
            let (bytes, offset) = if direct {
                read_direct(&path)
            } else {
                (fs::read(&path).unwrap(), 0)
            };
            #[cfg(not(windows))]
            let (bytes, offset) = (fs::read(&path).unwrap(), 0);
            let buf = &bytes[offset..];
            reads.push(start.elapsed().as_secs_f64() * 1000.);
            let start = Instant::now();
            let e = if name.ends_with("npno") {
                Engine::load(buf)
            } else {
                Engine::load_synth(buf)
            }
            .expect(name);
            times.push(start.elapsed().as_secs_f64() * 1000.);
            totals.push(total.elapsed().as_secs_f64() * 1000.);
            let digest = e
                .samples
                .iter()
                .flat_map(|s| s.data.iter())
                .fold(0u32, |acc, &x| acc.wrapping_mul(31).wrapping_add(x as u32));
            assert_eq!(expected, digest, "{name}");
        }
        let first = reads[0];
        reads.sort_by(f64::total_cmp);
        times.sort_by(f64::total_cmp);
        totals.sort_by(f64::total_cmp);
        let m = rounds / 2;
        println!("{name} digest={expected:08x} first_read={first:.2} median_read={:.2} median_decode={:.2} median_total={:.2} ms ({times:.2?})", reads[m], times[m],totals[m]);
    }
}
