//! Offline calibration runner. Compiles the same cabinet used in a Program.
use super::{Cabinet, Control, Motors, RotaryBank};
use std::{env, fs, path::Path, sync::Arc};

fn render(bank: Option<&Arc<RotaryBank>>, root: &Path, row: &str) {
    let args: Vec<_> = row.split_ascii_whitespace().collect();
    let [source, target, rate, mode, drive, close, block, ref settings @ ..] = args[..] else {
        panic!("invalid probe row {row}")
    };
    let bytes = fs::read(root.join(source)).unwrap();
    let samples: Vec<_> = bytes
        .chunks_exact(4)
        .map(|w| f32::from_le_bytes(w.try_into().unwrap()))
        .collect();
    let mut cabinet = Cabinet::default();
    cabinet.set_bank(bank.map(Arc::clone));
    let mut out = vec![];
    let mut left = vec![0.; samples.len()];
    let mut right = left.clone();
    let n = block.parse().unwrap();
    let sound = std::array::from_fn(|i| settings[i].parse().unwrap());
    for ((x, l), r) in samples
        .chunks(n)
        .zip(left.chunks_mut(n))
        .zip(right.chunks_mut(n))
    {
        cabinet.process(
            x,
            l,
            r,
            rate.parse().unwrap(),
            (mode == "fast") as u8 as f32,
            (mode == "stop").then_some(0),
            drive.parse().unwrap(),
            close == "1",
            sound,
        );
    }
    for (a, b) in left.into_iter().zip(right) {
        assert!(a.is_finite() && b.is_finite());
        out.extend(a.to_le_bytes());
        out.extend(b.to_le_bytes());
    }
    fs::write(root.join(target), out).unwrap();
}

#[test]
#[ignore]
fn render_rotary_cases() {
    let code = env::var_os("EMBER_ROTARY_CODE").unwrap();
    let mut image = fs::read(code).unwrap();
    let bank = Arc::new(RotaryBank::new(&image).expect("unrecognized local ARM CODE"));
    // Unknown images, truncated responses and a single damaged coefficient
    // must not install a partial bank.
    assert!(RotaryBank::new(&image[..0x530000]).is_none());
    for offset in [0x53bfa4, 0x53c344] {
        image[offset] ^= 1;
    }
    assert!(RotaryBank::new(&image).is_none());
    let path = env::var_os("EMBER_ROTARY_CASES").unwrap();
    let manifest = Path::new(&path);
    for line in fs::read_to_string(manifest).unwrap().lines() {
        render(Some(&bank), manifest.parent().unwrap(), line);
        if line.contains("48000.x") && line.contains(".out ") {
            render(
                None,
                manifest.parent().unwrap(),
                &line.replace(".out ", ".analytic "),
            );
        }
    }
    let mut cabinet = Cabinet::default();
    cabinet.set_bank(Some(Arc::clone(&bank)));
    let x: Vec<_> = (0..4800).map(|i| (i as f32 * 0.17).sin() * 0.1).collect();
    for rate in [32000., 44100., 48000., 88200., 96000., 192000.] {
        let run = |cabinet: &mut Cabinet| {
            let mut l = vec![0.; x.len()];
            let mut r = l.clone();
            cabinet.process(&x, &mut l, &mut r, rate, 1., None, 64, true, [0; 5]);
            assert!(l.iter().chain(&r).all(|s| s.is_finite()));
            assert!(l.iter().zip(&r).any(|(l, r)| (l - r).abs() > 1e-3));
            (l, r)
        };
        let first = run(&mut cabinet);
        cabinet.reset();
        assert!(cabinet.has_bank());
        assert_eq!(first, run(&mut cabinet));
    }
}

#[test]
fn rotor_speed_ramps_use_independent_control_steps() {
    let slow = Control::new(0., None, 0, false, [0; 5]);
    let fast = Control::new(1., None, 0, false, [0; 5]);
    let stopped = Control::new(0., Some(0), 0, false, [0; 5]);
    let mut motors = Motors::default();
    motors.update(&slow, 0.01);
    assert_eq!(motors.words, [0x22b00, 0x26000, 0x15d00]);
    for (state, count, expected) in [
        (fast, [567, 104], [0x130500, 0x14ce00, 0xbf700]),
        (slow, [261, 104], [0x22b00, 0x26000, 0x15d00]),
        (stopped, [34, 14], [0; 3]),
    ] {
        for i in 1..=*count.iter().max().unwrap() {
            motors.update(&state, 0.01);
            for j in 0..2 {
                assert_eq!(motors.nominal[j] == state.target[j], i >= count[j]);
            }
        }
        assert_eq!(motors.words, expected);
    }
}

#[test]
fn rotor_positions_and_slow_midpoint() {
    for speed in 0..128 {
        let c = Control::new(speed as f32 / 127., Some(0), 0, false, [0; 5]);
        let v = speed as f64;
        for (hz, (low, high)) in c.target.into_iter().zip([(0.73, 6.4), (0.8, 7.)]) {
            let expected = low * v.min(64.) / 64. + (high - low) * (v - 64.).max(0.) / 63.;
            assert!((hz - expected).abs() < 1e-6);
        }
    }
    for (p, units) in [0, 56, 72, 40, 104, 8, 120, 0].into_iter().enumerate() {
        let mut motors = Motors::default();
        let control = Control::new(0., Some(p as u8), 0, false, [0; 5]);
        motors.advance(&control);
        assert_eq!(motors.phase, [units << 25, units << 25, 0]);
    }
}

#[test]
fn rotor_system_settings_follow_both_mechanical_sections() {
    for (j, (drum, horn, steps)) in [
        ([0.65, 5.7], [0.74, 6.5], [[0.006, 0.012], [0.03; 2]]),
        ([0.73, 6.4], [0.8, 7.], [[0.01, 0.0218], [0.06; 2]]),
        ([0.76, 6.65], [0.86, 7.5], [[0.02, 0.024], [0.12; 2]]),
    ]
    .into_iter()
    .enumerate()
    {
        for i in 0..2 {
            let c = Control::new(i as f32, None, 0, false, [j as i8 - 1; 5]);
            assert_eq!(c.steps, steps);
            assert!((c.target[0] - drum[i]).abs() < 1e-12);
            assert!((c.target[1] - horn[i]).abs() < 1e-12);
        }
    }
    for (j, gains) in [
        [1.1, 0.60],
        [1.05, 0.77],
        [1., 1.],
        [0.84, 1.14],
        [0.7, 1.3],
    ]
    .into_iter()
    .enumerate()
    {
        let c = Control::new(0., None, 0, false, [j as i8 - 2, 0, 0, 0, 0]);
        assert_eq!(c.balance, gains);
    }
}
