//! Isolate generator output at unity, before the Artist layer and bus trim.
use super::*;
use std::{env, fs, path::PathBuf};

#[test]
fn native_clock_does_not_consume_events_in_advance() {
    for sr in [
        8000.,
        32000.,
        wheels::CLOCK as f32,
        44100.,
        48000.,
        96000.,
        384000.,
    ] {
        let run = |block: usize| {
            let mut clock = wheels::Output::default();
            let mut counter = 0u64;
            let mut result = Vec::new();
            for (length, polarity) in [(137, 1.), (325, -1.), (1, 1.), (0, -1.), (1745, -1.)] {
                let mut left = length;
                while left > 0 {
                    let n = left.min(block);
                    clock.render(
                        sr,
                        n,
                        &mut counter,
                        |index| {
                            *index += 1;
                            polarity * (*index as f32 * 0.021).sin()
                        },
                        |x| result.push(x),
                    );
                    left -= n;
                    let expected = result.len() as f64 * wheels::CLOCK / sr as f64;
                    assert_eq!(counter, expected.floor() as u64);
                }
            }
            result
        };
        let result = run(512);
        for block in [1, 37, 127] {
            assert_eq!(result, run(block), "sr {sr}, block {block}");
        }
    }
}

#[test]
fn organ_resampler_dc_and_alias_rejection() {
    let power = |sr, rate: f64| {
        let mut clock = wheels::Output::default();
        let mut energy = 0.;
        let mut n = 0;
        clock.render(
            sr,
            4096,
            &mut 0u32,
            |i| {
                let y = (std::f64::consts::TAU * *i as f64 * rate / wheels::CLOCK).cos();
                *i += 1;
                y as f32
            },
            |v| {
                if n >= 128 {
                    energy += v * v;
                }
                n += 1;
            },
        );
        energy / (n - 128) as f32
    };
    for sr in [8000., 16000., 32000., 44100., 48000., 96000.] {
        assert!((power(sr, 0.) - 1.).abs() < 1e-6);
        assert!((power(sr, 2000.) - 0.5).abs() < 0.005);
        if sr < 44000. {
            assert!(power(sr, (sr as f64 * 0.8).min(20000.)) < 1e-5);
        } else {
            assert!((power(sr, 16000.) - 0.5).abs() < 0.005);
        }
    }
}

#[test]
fn analytic_tonewheel_options_are_model_specific() {
    for model in 0..=5 {
        let output = |mode, high| {
            let line = format!("test {model} 888888888 60 0 - 127 0 3072 {mode} {high}");
            run(&line, 48000., 128, None)
        };
        let clean = output(0, 0);
        let light = output(1, 0);
        let heavy = output(2, 0);
        let high = output(0, 1);
        let b3 = matches!(model, 0 | 5);
        assert_eq!(clean != light, b3, "Vintage 1, model {model}");
        assert_eq!(light != heavy, b3, "Vintage 2, model {model}");
        assert_eq!(clean != high, b3, "High, model {model}");
    }
}

#[test]
fn ordered_edges_and_mode_switch() {
    let mut o = Organ::new();
    o.options(true, 0.42);
    o.key(69, 0, true);
    o.key(60, 1, true);
    o.key(60, 2, true);
    o.key(60, 1, false);
    o.key(69, 0, false);
    o.key(69, 0, true);
    assert_eq!(
        o.changes.changes().collect::<Vec<_>>(),
        [(69, true), (60, true), (69, false), (69, true)]
    );
    let bars = [8u8; 12];
    let mut l = [0.; 128];
    let mut r = l;
    for sr in [0., f32::NAN, f32::INFINITY, -48000.] {
        o.render(&mut l, &mut r, sr, &bars, 1.);
        assert_eq!(l, [0.; 128]);
        assert_eq!(r, l);
    }
    o.render(&mut l, &mut r, 48000., &bars, 1.);
    assert_eq!(o.changes.n, 0);
    o.reg.model = Model::Vox;
    o.key(69, 0, false);
    o.render(&mut l, &mut r, 48000., &bars, 1.);
    assert_eq!(o.held[60], 4);
    assert_eq!(o.key_env[69], 0.);
    assert_eq!(o.swell, 0.42);
    o.reset();
    assert_eq!(o.held, [0; 128]);
}

// Run on local OS tables only. The timeline includes an attack shorter than
// a contact delay, overlapping MIDI channels, and a drawbar edit under load.
fn exercise(weights: &Arc<Weights>) {
    let mut o = Organ::with_weights(Some(Arc::clone(weights)));
    let mut render = |sr, block| {
        o.reset();
        let mut bars = [8; 12];
        bars[11] = 100;
        o.options(true, 0.67);
        o.tonewheel(2, true);
        let mut out = Vec::new();
        for (model, events, n) in [
            (Model::B3, &[(60, 0, true), (72, 1, true)][..], 17),
            (Model::B3, &[(72, 1, false), (67, 0, true)], 477),
            (Model::B3, &[(60, 0, false), (60, 0, true)], 747),
            (Model::Bass, &[(42, 0, true), (42, 1, true)], 215),
            (Model::Bass, &[(42, 0, false)], 129),
            (Model::Pipe1, &[(38, 0, true)], 327),
            (Model::Pipe1, &[(38, 0, false)], 211),
            (Model::Pipe2, &[(48, 0, true)], 351),
            (Model::Pipe2, &[(48, 0, false)], 509),
            (Model::Vox, &[(48, 0, true)], 17),
            (Model::Vox, &[(48, 0, false)], 329),
            (Model::Vox, &[(65, 1, true)], 393),
            (Model::Vox, &[(65, 1, false)], 733),
            (Model::Farfisa, &[(48, 0, true)], 63),
            (Model::Farfisa, &[(48, 0, false), (61, 0, true)], 681),
            (Model::Farfisa, &[(61, 0, false)], 296),
            (
                Model::B3,
                &[(42, 1, false), (60, 0, false), (67, 0, false)],
                1408,
            ),
        ] {
            o.reg = Registration {
                model,
                vibrato: Some(3),
                percussion: model == Model::B3,
                third: true,
                ..Default::default()
            };
            for &(k, c, on) in events {
                o.key(k, c, on);
            }
            bars[0] = (bars[0] + 1) % 9;
            let mut l = vec![0.; n];
            let mut r = l.clone();
            for (x, y) in l.chunks_mut(block).zip(r.chunks_mut(block)) {
                o.render(x, y, sr, &bars, 0.177828);
            }
            assert_eq!(l, r);
            out.extend_from_slice(&l);
        }
        assert!(out.iter().all(|v| v.is_finite()));
        assert!(out.iter().any(|v| v.abs() > 1e-5));
        out
    };
    for sr in [32000., wheels::CLOCK as f32, 44100., 48000., 96000.] {
        let reference = render(sr, 512);
        for block in [1, 7, 127] {
            assert_eq!(reference, render(sr, block));
        }
    }
}

fn run(line: &str, rate: f32, block: usize, weights: Option<Arc<Weights>>) -> Vec<f32> {
    let fields: Vec<_> = line.split_ascii_whitespace().collect();
    let model = match fields[1] {
        "0" => Model::B3,
        "1" => Model::Vox,
        "2" => Model::Farfisa,
        "3" => Model::Pipe1,
        "4" => Model::Pipe2,
        "5" => Model::Bass,
        _ => panic!("model"),
    };
    let mut panel = [0u8; 12];
    for (v, b) in panel.iter_mut().zip(fields[2].bytes()) {
        *v = b - b'0';
    }
    panel[11] = 100;
    let keys: Vec<u8> = fields[3].split(',').map(|v| v.parse().unwrap()).collect();
    let perc = fields[4].parse::<u8>().unwrap();
    let vibrato = fields[5].parse::<u8>().ok();
    let swell = fields[6].parse::<f32>().unwrap() / 127.;
    let frames = |idx: usize| {
        (fields[idx].parse::<f64>().unwrap() * rate as f64 / wheels::CLOCK).ceil() as usize
    };
    let gate = frames(7);
    // The host-to-native measurement uses a 40-tap sinc. Supply the
    // continuation of the held or released note through its right wing.
    let n = frames(8) + if rate == wheels::CLOCK as f32 { 0 } else { 20 };
    let mut o = Organ::with_weights(weights);
    o.reg = Registration {
        model,
        vibrato,
        percussion: perc & 1 != 0,
        third: perc & 2 != 0,
        fast: perc & 4 != 0,
        soft: perc & 8 != 0,
        ..Default::default()
    };
    let option = |index| {
        fields
            .get(index)
            .and_then(|s: &&str| s.parse::<u8>().ok())
            .unwrap_or(0)
    };
    o.options(option(11) != 0, swell * swell);
    o.tonewheel(option(9), option(10) != 0);
    let follow = if fields.len() > 14 { frames(13) } else { 0 };
    for &k in &keys {
        o.key(k, 0, true);
    }
    let mut l = vec![0.; n];
    let mut r = l.clone();
    let mut at = 0;
    let gain = 0.177828;
    while at < n {
        if follow > 0 && at == follow {
            o.key(option(14), 0, true);
        }
        if gate > 0 && at == gate {
            for &k in &keys {
                o.key(k, 0, false);
            }
            if follow > 0 {
                o.key(option(14), 0, false);
            }
        }
        let mut end = (at + block).min(if at < gate { gate } else { n });
        if at < follow {
            end = end.min(follow);
        }
        o.render(&mut l[at..end], &mut r[at..end], rate, &panel, gain);
        at = end;
    }
    assert_eq!(l, r);
    assert!(l.iter().all(|v| v.is_finite()));
    assert!(l.iter().any(|v| v.abs() > 1e-6), "{line}");
    l
}

#[test]
#[ignore]
fn render_organ_cases() {
    let root = PathBuf::from(env::var_os("EMBER_ORGAN_LAB").unwrap());
    let mut code = fs::read(env::var_os("EMBER_ORGAN_CODE").unwrap()).unwrap();
    let weights = Arc::new(Weights::read(&code).expect("unsupported OS"));
    assert!(weights.pipes.is_some());
    assert!(weights.vox.is_some());
    assert!(weights.farfisa.is_some());
    for offset in [0x48894c, 0x488cec] {
        code[offset] ^= 1;
    }
    assert!(Weights::read(&code).unwrap().farfisa.is_none());
    for offset in [0x22938c, 0x22970c] {
        code[offset] ^= 1;
    }
    assert!(Weights::read(&code).unwrap().vox.is_none());
    for offset in [0x4808b4, 0x480c54] {
        code[offset] ^= 1;
    }
    assert!(Weights::read(&code).unwrap().pipes.is_none());
    exercise(&weights);
    for base in [0x2b0848, 0x2b114c] {
        for shift in [0, 0x368] {
            code[base + shift] ^= 1;
        }
        assert!(Weights::read(&code).is_none());
        for shift in [0, 0x368] {
            code[base + shift] ^= 1;
        }
    }
    for offset in [0x2809dc, 0x280d44] {
        code[offset] ^= 1;
    }
    assert!(Weights::read(&code).is_none());
    let manifest = fs::read_to_string(root.join("organ.txt")).unwrap();
    let old = env::var_os("EMBER_ORGAN_OLD").is_some();
    for line in manifest.lines() {
        let name = line.split_ascii_whitespace().next().unwrap();
        if line.split_ascii_whitespace().nth(12) == Some("1") {
            let events = fs::read_to_string(root.join(format!("{name}.events"))).unwrap();
            wheels::probe::check_levels(line, &events, &weights);
        }
        for rate in [wheels::CLOCK as f32, 44100., 48000., 96000.] {
            if old && rate != 48000. {
                continue;
            }
            let y = run(
                line,
                rate,
                if old { 512 } else { 127 },
                Some(Arc::clone(&weights)),
            );
            let path = root.join(format!("{name}-{}.out", rate as u32));
            let data: Vec<u8> = y.into_iter().flat_map(f32::to_le_bytes).collect();
            if old {
                assert_eq!(fs::read(&path).unwrap() == data, true, "{line}");
            } else {
                fs::write(path, data).unwrap();
                if rate == 48000. {
                    let z = run(line, rate, 127, None);
                    fs::write(
                        root.join(format!("{name}.analytic")),
                        z.into_iter().flat_map(f32::to_le_bytes).collect::<Vec<_>>(),
                    )
                    .unwrap();
                }
            }
        }
    }
}
