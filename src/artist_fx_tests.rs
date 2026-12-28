use super::*;

fn preset(fields: &[(usize, usize, u8)]) -> ns4::FxChain {
    let mut data = [0u8; 52];
    for &(start, n, x) in fields {
        for i in 0..n {
            data[(start + i) / 8] |= ((x >> (n - 1 - i)) & 1) << (7 - (start + i) % 8);
        }
    }
    ns4::FxChain::try_from(data).unwrap()
}

fn play(bus: &mut Bus, f: &ns4::FxChain, src: &[f32], block: usize, sr: f32) -> Vec<[f32; 2]> {
    let mut l = src.to_vec();
    let mut r = src.to_vec();
    bus.synth = true;
    let mut cabinet = organ::Cabinet::default();
    for (x, y) in l.chunks_mut(block).zip(r.chunks_mut(block)) {
        bus.mix(f, [0.; 3], sr, x, y, 1., 0., 1., 120.);
        if f.amp_sim_eq_enabled && raw(f.amp_sim_eq_mode) == 7 {
            let mono: Vec<_> = x.iter().zip(y.iter()).map(|(a, b)| 0.5 * (a + b)).collect();
            x.fill(0.);
            y.fill(0.);
            cabinet.process(&mono, x, y, sr, 1., None, 30, false, [0; 5]);
        }
    }
    l.into_iter().zip(r).map(|(x, y)| [x, y]).collect()
}

#[test]
fn fx_modes_are_distinct_and_reset() {
    let mut bus = Bus::new();
    let mut signal = vec![0.; 12000];
    for (n, x) in signal[..4800].iter_mut().enumerate() {
        *x = 0.2 * ((n as f32 / 109.).fract() - 0.5)
    }
    for section in 0..4 {
        let mut prior = vec![];
        for k in 0..if section == 2 { 10 } else { 12 } {
            let fx = match section {
                0 => preset(&[(0, 1, 1), (64, 4, k), (2, 7, 90), (33, 7, 76)]),
                1 => preset(&[(68, 1, 1), (131, 4, k), (69, 7, 60), (100, 7, 90)]),
                2 => preset(&[(135, 1, 1), (405, 4, k), (157, 7, 64), (188, 7, 88)]),
                _ => preset(&[
                    (232, 1, 1),
                    (234, 7, 127),
                    (293, 7, 67),
                    (328, 7, 85),
                    (359, 4, k),
                ]),
            };
            bus.reset();
            let first = play(&mut bus, &fx, &signal, 127, 48000.);
            assert!(first
                .iter()
                .flatten()
                .all(|s| s.is_finite() && s.abs() < 2.));
            assert!(first.iter().flatten().any(|s| s.abs() > 1e-3));
            bus.reset();
            assert_eq!(play(&mut bus, &fx, &signal, 512, 48000.), first);
            if !(section == 3 && k == 1) {
                assert!(!prior.contains(&first), "duplicate {section} / {k}");
                prior.push(first);
            }
        }
    }
}

#[test]
fn signed_shelves_neutral_and_boost() {
    assert_eq!(signed(68, 7), -60);
    let mut bus = Bus::new();
    let mut levels = vec![];
    let src: Vec<_> = (0..12000)
        .map(|i| 0.1 * (TAU * i as f32 * 40. / 48000.).sin())
        .collect();
    for gain in [68, 0, 60] {
        bus.reset();
        let f = preset(&[(135, 1, 1), (150, 7, gain)]);
        let y = play(&mut bus, &f, &src, 128, 48000.);
        levels.push(y[6000..].iter().map(|x| x[0] * x[0]).sum::<f32>());
    }
    assert!(
        levels[0] < levels[1] * 0.2 && levels[2] > levels[1] * 10.,
        "{levels:?}"
    );
}

// Only run by check_effects.py. Feed the simulator dry output into our FX so
// oscillator level and phase differences cannot masquerade as effects errors.
#[test]
#[ignore]
fn effect_taps() {
    let dir = PathBuf::from(std::env::var("EMBER_FX_LAB").unwrap());
    let bytes = fs::read(dir.join("dry.f32")).unwrap();
    let src: Vec<_> = bytes
        .chunks_exact(4)
        .map(|s| f32::from_le_bytes(s.try_into().unwrap()))
        .collect();
    let out = dir.join("native");
    fs::create_dir_all(&out).unwrap();
    let mut bus = Bus::new();
    if let Some(root) = std::env::var_os("EMBER_LIBRARY") {
        let marker = PathBuf::from(root).join("Artist Programs/Probe/Dry.ns4p");
        bus.speakers = wave::Library::default().speakers(&marker);
        assert!(
            bus.speakers.is_some(),
            "amp calibration requires local OS 1.68"
        );
    }
    for entry in fs::read_dir(dir.join("Artist Programs/Probe")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|s| s != "ns4p") {
            continue;
        }
        let (program, _) = parse(&path).unwrap();
        bus.reset();
        let result = play(&mut bus, &program.synth_a_fx, &src, 128, 43402.344);
        let bytes: Vec<_> = result
            .iter()
            .flatten()
            .flat_map(|x| x.to_le_bytes())
            .collect();
        fs::write(
            out.join(path.file_name().unwrap()).with_extension("f32"),
            bytes,
        )
        .unwrap();
    }
}

// Feed the isolated amp directly. No layer gain ramp, cab or note envelope.
#[test]
#[ignore]
fn drive_taps() {
    let dir = PathBuf::from(std::env::var("EMBER_DRIVE_LAB").unwrap());
    for line in fs::read_to_string(dir.join("jobs.txt")).unwrap().lines() {
        let mut words = line.split_whitespace();
        let name = words.next().unwrap();
        let drive = words.next().unwrap().parse::<u8>().unwrap();
        let synth = words.next().unwrap() == "2";
        let sr = words.next().unwrap().parse::<f32>().unwrap();
        let fx = preset(&[(135, 1, 1), (188, 7, drive)]);
        let p = amp::Params::new(&fx, 0.5, unit(fx.amp_sim_eq_drive), sr, synth);
        let mut amp = amp::Amp::default();
        let mut out = Vec::new();
        for pair in fs::read(dir.join(format!("{name}.input")))
            .unwrap()
            .chunks_exact(8)
        {
            let mut x = [
                f32::from_le_bytes(pair[..4].try_into().unwrap()),
                f32::from_le_bytes(pair[4..].try_into().unwrap()),
            ];
            amp.tick(&p, &mut x);
            for v in x {
                out.extend(v.to_le_bytes());
            }
        }
        fs::write(dir.join(format!("{name}.actual")), out).unwrap();
    }
}

#[test]
fn clean_drive_preserves_bypass_and_channel_isolation() {
    for sr in [44100., 48000., 96000.] {
        let f = preset(&[(135, 1, 1)]);
        let mut amp = amp::Amp::default();
        for drive in [0., 0.5, 1., 0.] {
            let p = amp::Params::new(&f, 0.5, drive, sr, true);
            let mut peak = 0.0f32;
            for n in 0..(sr as usize / 10) {
                let dry = 0.25 * (TAU * 440. * n as f32 / sr).sin();
                let mut x = [dry, 0.];
                amp.tick(&p, &mut x);
                assert_eq!(x[1], 0.);
                assert!(x[0].is_finite());
                if n > sr as usize / 12 {
                    if drive == 0. {
                        assert_eq!(x[0], dry);
                    }
                    peak = peak.max(x[0].abs());
                }
            }
            assert!(peak > 0.01);
        }
    }
}

#[test]
fn clean_drive_has_even_harmonics() {
    let f = preset(&[(135, 1, 1)]);
    let p = amp::Params::new(&f, 0.5, 64. / 127., 86804.69, true);
    let mut amp = amp::Amp::default();
    let mut harmonic = [0.0; 3];
    for n in 0..2048 {
        let t = (n % 128) as f32 * TAU / 128.;
        let mut x = [0.031622777 * t.cos(); 2];
        amp.tick(&p, &mut x);
        assert_eq!(x[0], x[1]);
        if n >= 1024 {
            for (i, h) in harmonic.iter_mut().enumerate() {
                *h += x[0] * ((i + 1) as f32 * t).cos();
            }
        }
    }
    for (a, expected) in [(harmonic[1], -13.55), (harmonic[2], -20.87)] {
        let dbc = 20. * (a / harmonic[0]).abs().log10();
        assert!((dbc - expected).abs() < 0.1, "{dbc}");
    }
}

#[test]
#[ignore]
fn speaker_taps() {
    let dir = PathBuf::from(std::env::var("EMBER_SPEAKER_LAB").unwrap());
    let marker = PathBuf::from(std::env::var("EMBER_LIBRARY").unwrap())
        .join("Artist Programs/Probe/Dry.ns4p");
    let bank = wave::Library::default()
        .speakers(&marker)
        .expect("local OS 1.68 speaker data");
    let mut convolution = speaker::State::default();
    for line in fs::read_to_string(dir.join("settings.txt"))
        .unwrap()
        .lines()
    {
        let mut words = line.split_whitespace();
        let i = words.next().unwrap();
        let sr = words.next().unwrap().parse::<f32>().unwrap();
        let bus = words.next().unwrap();
        let synth = bus == "2";
        let kind = words.next().unwrap().parse::<u8>().unwrap();
        let n = words.next().unwrap().parse::<usize>().unwrap();
        let shift = words.next().unwrap().parse::<usize>().unwrap();
        let fx = preset(&[(135, 1, 1), (405, 4, kind)]);
        let p = amp::Params::new(&fx, 0.5, 0., sr, synth);
        let h = bank.kernel(sr, synth, kind).unwrap();
        let clock = bank.clock(sr, synth, kind).unwrap();
        let mut stream = speaker::Stream::default();
        for name in ["before", "after", "timed"] {
            convolution.reset();
            let mut out = Vec::new();
            let mut original = amp::Amp::default();
            for j in 0..n {
                let mut x = [(j == 0) as u8 as f32, -0.5 * (j == shift) as u8 as f32];
                if name == "before" {
                    original.tick(&p, &mut x);
                } else if name == "timed" {
                    let early = x;
                    stream.process(clock, &mut x, early, |_| {});
                } else {
                    convolution.tick(kind, h, &mut x);
                }
                for v in x {
                    out.extend(v.to_le_bytes());
                }
            }
            fs::write(dir.join(format!("{name}-{i}-{bus}-{kind}.f32")), out).unwrap();
        }
    }
}

#[test]
#[ignore]
fn amp_benchmark() {
    use std::{hint::black_box, time::Instant};
    let marker = PathBuf::from(std::env::var("EMBER_LIBRARY").unwrap())
        .join("Artist Programs/Probe/Dry.ns4p");
    let mut lib = wave::Library::default();
    let t = Instant::now();
    let bank = lib.speakers(&marker).expect("local OS 1.68 speaker data");
    println!(
        "Cold OS read and all banks {:.2} ms",
        t.elapsed().as_secs_f64() * 1000.
    );
    let mut bus = Bus::new();
    bus.speakers = Some(bank.clone());
    let f = preset(&[(135, 1, 1), (405, 4, 3), (188, 7, 64)]);
    let src: [f32; 128] = std::array::from_fn(|i| (TAU * i as f32 / 128.).sin() * 0.1);
    for sr in [44100., 48000., 96000., 192000.] {
        for synth in [false, true] {
            bus.synth = synth;
            bus.reset();
            let n = (sr as usize / 128).max(1);
            let mut timings = [0.; 5];
            for time in &mut timings {
                let t = Instant::now();
                for _ in 0..n {
                    let mut l = black_box(src);
                    let mut r = src;
                    bus.mix(&f, [0.; 3], sr, &mut l, &mut r, 1., 0., 1., 120.);
                    black_box((l, r));
                }
                *time = t.elapsed().as_secs_f64() * 1000. * sr as f64 / (n * 128) as f64;
            }
            timings.sort_by(f64::total_cmp);
            println!(
                "{sr} synth={synth} ms / stereo second {:.3} [{:.3}..{:.3}]",
                timings[2], timings[0], timings[4]
            );
        }
        let mut stack: Vec<_> = (0..6)
            .map(|i| {
                let mut b = Bus::new();
                b.synth = i >= 3;
                b.speakers = Some(bank.clone());
                (b, preset(&[(135, 1, 1), (405, 4, i + 1), (188, 7, 64)]))
            })
            .collect();
        let mut totals = Vec::new();
        let n = sr as usize / 128;
        for _ in 0..3 {
            let start = Instant::now();
            for _ in 0..n {
                for (b, f) in &mut stack {
                    let mut l = black_box(src);
                    let mut r = src;
                    b.mix(f, [0.; 3], sr, &mut l, &mut r, 1., 0., 1., 120.);
                    black_box((l, r));
                }
            }
            totals.push(start.elapsed().as_secs_f64() * 1000. * sr as f64 / (n * 128) as f64);
        }
        totals.sort_by(f64::total_cmp);
        println!("{sr} six buses {:.3} ms/s", totals[1]);
    }
}

#[test]
#[ignore]
fn amp_chain_taps() {
    let dir = PathBuf::from(std::env::var("EMBER_SPEAKER_LAB").unwrap());
    let marker = PathBuf::from(std::env::var("EMBER_LIBRARY").unwrap())
        .join("Artist Programs/Probe/Dry.ns4p");
    let mut bus = Bus::new();
    bus.speakers = Some(
        wave::Library::default()
            .speakers(&marker)
            .expect("local OS 1.68 speaker data"),
    );
    for line in fs::read_to_string(dir.join("chain.txt")).unwrap().lines() {
        let mut words = line.split_whitespace();
        let input = words.next().unwrap();
        let output = words.next().unwrap();
        let sr = words.next().unwrap().parse::<f32>().unwrap();
        bus.synth = words.next() == Some("0");
        let kind = words.next().unwrap().parse::<u8>().unwrap();
        let drive = words.next().unwrap().parse::<u8>().unwrap();
        let fx = preset(&[(135, 1, 1), (405, 4, kind), (188, 7, drive)]);
        let dry = fs::read(dir.join(input)).unwrap();
        let data = |ch: usize| {
            dry.chunks_exact(8)
                .map(|p| f32::from_le_bytes(p[ch..ch + 4].try_into().unwrap()))
                .collect::<Vec<_>>()
        };
        let mut render = |block| {
            let (mut l, mut r) = (data(0), data(4));
            bus.reset();
            bus.gain = 1.;
            for (a, b) in l.chunks_mut(block).zip(r.chunks_mut(block)) {
                bus.mix(&fx, [0.; 3], sr, a, b, 1., 0., 1., 120.);
            }
            assert!(
                bus.stream.active || bus.convolution.active(),
                "unexpected legacy amp path"
            );
            l.into_iter()
                .zip(r)
                .flat_map(|(x, y)| [x, y])
                .flat_map(f32::to_le_bytes)
                .collect::<Vec<_>>()
        };
        let y = render(127);
        if drive == 64 {
            assert_eq!(y, render(512), "audio depends on host block length");
        }
        fs::write(dir.join(output), y).unwrap();
    }
}

#[test]
fn switching_amp_off_discards_frozen_tails() {
    let mut bus = Bus::new();
    let amp = preset(&[(135, 1, 1), (405, 4, 3), (188, 7, 64)]);
    let bypass = preset(&[]);
    let _ = play(&mut bus, &amp, &[0.4; 256], 64, 48000.);
    let _ = play(&mut bus, &bypass, &[0.; 256], 64, 48000.);
    assert!(play(&mut bus, &amp, &[0.; 256], 64, 48000.)
        .iter()
        .flatten()
        .all(|&x| x == 0.));
}
