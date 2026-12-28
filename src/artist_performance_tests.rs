use super::*;

#[test]
fn draw_seek_can_cross_zero_and_locate_negative_beats() {
    assert_eq!(Draw::default(), Draw::at(0));
    for step in [
        i64::MIN,
        -5000,
        -1,
        0,
        123,
        0x73f14427,
        0x73f14428,
        7_777_777_777,
        i64::MAX - 1,
    ] {
        let mut draw = Draw::at(step);
        draw.advance();
        assert_eq!(draw, Draw::at(step + 1));
    }
}

#[test]
fn gate_decay_is_independent_of_sample_rate() {
    for (env, tau_ms) in [
        (0, 46.058),
        (24, 21.9607),
        (52, 7.87637),
        (80, 2.62542),
        (102, 1.28923),
        (127, 0.634973),
    ] {
        for sr in [43402.344_f32, 44100., 48000., 96000., 192000.] {
            let mut arp = Arp {
                level: [1.; 2],
                gate_coefficient: Some(gate_coefficient(env as f32 / 127.)),
                ..Arp::default()
            };
            let n = (sr * tau_ms / 1000.).round() as usize;
            let mut out = vec![1.; n];
            arp.gate(&mut out, &mut vec![1.; n], sr);
            let observed = -1000. * n as f32 / (sr * out[n - 1].ln());
            assert!(
                (observed / tau_ms - 1.).abs() < 0.00005,
                "{env} {sr} {observed}"
            );
        }
    }
}

#[test]
#[ignore = "local OS 1.66 selector and controller measurements from performance_lab.py"]
fn compare_performance_controls() {
    let root = std::path::PathBuf::from(std::env::var_os("EMBER_PERFORMANCE_LAB").unwrap());
    let text = fs::read_to_string(root.join("controls.txt")).unwrap();
    let (mut pole_error, mut rate_error) = (0.0f64, 0.0f64);
    assert_eq!(text.lines().count(), 127);
    for (i, row) in text.lines().enumerate() {
        let (pole, rate) = row.split_once(' ').unwrap();
        let alpha = gate_coefficient((i + 1) as f32 / 127.);
        pole_error = pole_error.max((1. - f64::from(alpha) - pole.parse::<f64>().unwrap()).abs());
        let actual = mono::glide_rate((i + 1) as u8);
        rate_error = rate_error.max((actual / rate.parse::<f64>().unwrap() - 1.).abs());
    }
    eprintln!("Gate pole error {pole_error:e}, glide rate relative error {rate_error:e}");
    assert!(pole_error < 5e-8 && rate_error < 5e-7);
    let text = fs::read_to_string(root.join("walks.txt")).unwrap();
    let mut lines = text.lines();
    let mut draw = Draw::default();
    assert_eq!(lines.next().unwrap(), format!("{} {}", draw.0, draw.1));
    let mut comparisons = 0;
    for line in lines {
        let v: Vec<usize> = line
            .split_whitespace()
            .map(|s| s.parse().unwrap())
            .collect();
        let [direction, poly, zig, step, held, pool, a, b, slots @ ..] = &v[..] else {
            panic!("{line}")
        };
        let poly = *poly != 0;
        let n = if poly { pool - held + 1 } else { *pool };
        if *direction == 3 && (!poly || n > 1) {
            draw.advance();
        }
        assert_eq!(draw, Draw(*a as u32, *b as u32), "{line}");
        let offset = walk(*step as i64, n, *direction as u8, *zig != 0, draw.byte());
        assert_eq!(slots.len(), if poly { *held } else { 1 });
        for (i, &expected) in slots.iter().enumerate() {
            assert_eq!(key_slot(poly, *held, offset, i), expected, "{line}");
        }
        comparisons += 1;
    }
    assert_eq!(comparisons, 40576);
}

#[test]
#[ignore = "dry local programs and notes from performance_lab.py"]
fn render_performance_lab() {
    let root = std::path::PathBuf::from(std::env::var_os("EMBER_PERFORMANCE_LAB").unwrap());
    const SR: f32 = 48000.;
    let mut cache = Cache::default();
    for line in fs::read_to_string(root.join("jobs.txt")).unwrap().lines() {
        let mut fields = line.split_whitespace();
        let name = fields.next().unwrap();
        let file = root.join("host").join(format!("{name}.ns4p"));
        let mut artist = Box::new(Artist::load(&file, &mut cache).unwrap());
        assert!(artist.oscillators[0].is_some(), "{name}");
        artist.configure(artist.panel, SR, [0.68, 0.5, 0.4, 0.5, 0.16, 0.22]);
        let mut at = 0;
        let mut pcm = Vec::new();
        for event in fields {
            let note: Vec<usize> = event.split(':').map(|s| s.parse().unwrap()).collect();
            let end = note[0] * 2;
            while at < end {
                let len = (end - at).min(127);
                let mut l = [0.; 127];
                let mut r = [0.; 127];
                artist.render(&mut l[..len], &mut r[..len], 0.68, 0.16);
                for i in 0..len {
                    pcm.extend_from_slice(&l[i].to_le_bytes());
                    pcm.extend_from_slice(&r[i].to_le_bytes());
                }
                at += len;
            }
            if note.len() == 3 {
                artist.event(
                    if note[2] == 0 { 128 } else { 144 },
                    note[1] as u8,
                    note[2] as u8,
                );
            }
        }
        fs::write(file.with_extension("f32"), pcm).unwrap();
    }
}
