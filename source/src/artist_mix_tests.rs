use super::*;
use std::{fs, path::Path};

#[test]
fn fader_reaches_a_finite_mute_and_holds_each_control_tick() {
    for sr in [43402.34375, 86804.6875] {
        let mut bus = Bus::new();
        let n = (sr / 21701.171875) as usize;
        let mut x = vec![1.; n * 700];
        let mut y = x.clone();
        bus.dry(&mut vec![1.; n], &mut vec![1.; n], 1., 0., sr);
        bus.dry(&mut x, &mut y, 0., 0., sr);
        assert_eq!(x, y);
        assert!(x.windows(2).all(|v| v[0] >= v[1]));
        assert!(x[n * 606] > 0.);
        assert_eq!(x[n * 607], 0.);
    }
}

#[test]
fn mono_folds_before_effects_and_ignores_layer_pan() {
    for pan in [-1., 0., 1.] {
        let mut bus = Bus::new();
        bus.mono = true;
        let mut l = [1., 0., 1., 1.];
        let mut r = [0., 1., 1., -1.];
        bus.dry(&mut l, &mut r, 1., pan, 48000.);
        assert_eq!(l, [0.5, 0.5, 1., 0.]);
        assert_eq!(r, [0.; 4]);
    }
}

#[test]
fn changing_block_size_preserves_pan_and_level_at_host_rates() {
    for sr in [44100., 48000., 96000., 192000.] {
        let mut bus = Bus::new();
        let f = ns4::FxChain::try_from([0u8; 52]).unwrap();
        let mut render = |block, wet| {
            bus.reset();
            bus.scale = 0.307256;
            let mut x = vec![1.; 16000];
            let mut y = vec![-1.; 16000];
            for (i, (l, r)) in x.chunks_mut(4000).zip(y.chunks_mut(4000)).enumerate() {
                let gain = [0., 1., 0.25, 0.][i];
                let pan = [0., -1., 1., 0.][i];
                for (a, b) in l.chunks_mut(block).zip(r.chunks_mut(block)) {
                    if wet {
                        bus.mix(&f, [0.; 3], sr, a, b, gain, pan, 1., 120.);
                    } else {
                        bus.dry(a, b, gain, pan, sr);
                    }
                }
            }
            (x, y)
        };
        assert_eq!(render(127, true), render(512, false));
        assert_eq!(render(1, false), render(31, true));
    }
}

#[test]
fn hard_left_spring_produces_both_returns_and_the_level_scales_both() {
    let mut bytes = [0u8; 52];
    bytes[45] = 31;
    bytes[46] = 224;
    let f = ns4::FxChain::try_from(bytes).unwrap();
    assert!(f.reverb_enabled && raw(f.reverb_amount) == 127);
    let mut bus = Bus::new();
    bus.synth = true;
    let mut render = |pan, gain| {
        bus.reset();
        let mut l = vec![0.; 16384];
        l[0] = 0.25;
        let mut r = l.clone();
        bus.mix(&f, [0.; 3], 86804.6875, &mut l, &mut r, gain, pan, 1., 120.);
        [l, r]
    };
    let center = render(0., 1.);
    let left = render(-1., 1.);
    let quiet = render(-1., 0.25);
    for i in 0..2 {
        let norm = |x: &[f32]| x.iter().map(|s| s * s).sum::<f32>().sqrt();
        assert!(norm(&left[i]) > 1e-4);
        assert!((norm(&left[i]) / norm(&center[i]) - 2. / 3.).abs() < 2e-5);
        assert!(left[i].iter().zip(&quiet[i]).all(|(a, b)| *a * 0.25 == *b));
    }
}

fn load(dir: &Path, name: &str) -> Vec<f32> {
    fs::read(dir.join(name))
        .unwrap()
        .chunks_exact(4)
        .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
        .collect()
}

fn save(dir: &Path, name: &str, values: impl IntoIterator<Item = f32>) {
    let bytes: Vec<u8> = values.into_iter().flat_map(f32::to_le_bytes).collect();
    fs::write(dir.join(name), bytes).unwrap();
}

#[test]
#[ignore = "private OS 1.66 FX matrix and gain captures via mix_lab.py"]
fn compare_mix_probe() {
    let dir = std::env::var_os("EMBER_MIX_LAB").unwrap();
    let dir = Path::new(&dir);
    let mut mix = OutputMix::default();
    let mut bus = Bus::new();
    let pan = load(dir, "synth.pan");
    let mut max = 0.0f32;
    let mut errors = 0.;
    let mut energy = 0.;
    let mut x = [1., 0., 1., 1.].repeat(2048);
    let mut y = [0., 1., 1., -1.].repeat(2048);
    let mut measured_pan = Vec::with_capacity(pan.len());
    assert_eq!(pan.len(), 7 * 2048 * 8);
    for (i, (reference, raw)) in pan
        .chunks_exact(2048 * 8)
        .zip([0., -60., 25., 60., -35., 0., 0.])
        .enumerate()
    {
        bus.mono = i == 5;
        for (a, b) in x.chunks_exact_mut(4).zip(y.chunks_exact_mut(4)) {
            a.copy_from_slice(&[1., 0., 1., 1.]);
            b.copy_from_slice(&[0., 1., 1., -1.]);
        }
        for (a, b) in x.chunks_mut(127).zip(y.chunks_mut(127)) {
            bus.dry(a, b, 1., raw / 60., 86804.6875);
        }
        for (frame, want) in reference.chunks_exact(2).enumerate() {
            measured_pan.extend([x[frame], y[frame]]);
            for (v, w) in [x[frame], y[frame]].into_iter().zip(want) {
                max = max.max((v - w).abs());
                errors += (v - w).powi(2);
                energy += w * w;
            }
        }
    }
    eprintln!(
        "synth pan and mono, peak {max:e}, residual {} dB",
        10. * (errors / energy).log10()
    );
    assert!(max < 2e-5);
    save(dir, "ember-synth.pan", measured_pan);
    for (kind, count, n) in [("piano", 2usize, 2usize), ("synth", 3, 4)] {
        let reference = load(dir, &format!("{kind}.matrix"));
        let cases = 7usize.pow(count as u32);
        assert_eq!(reference.len(), cases * n * 4);
        let mut max = 0.0f32;
        let mut errors = 0.;
        let mut energy = 0.;
        let mut measured_mix = Vec::with_capacity(reference.len());
        for (case, block) in reference.chunks_exact(4 * n).enumerate() {
            mix.start();
            for lane in 0..count {
                let dest = case / 7usize.pow(lane as u32) % 7;
                let gain = ([127., 83., 59.][lane] / 127.0f32).powi(2);
                let (l, r) = mix.pair(dest, n);
                for frame in 0..n {
                    l[frame] += (4 * lane + 2 * frame + 1) as f32 / 32. * gain;
                    r[frame] += (4 * lane + 2 * frame + 2) as f32 / -64. * gain;
                }
            }
            let mut out = [[0.; 4]; 4];
            mix.finish(&mut out.each_mut().map(|v| &mut v[..n]), true);
            for (i, want) in block.iter().enumerate() {
                measured_mix.push(out[i % 4][i / 4]);
                let diff = out[i % 4][i / 4] - want;
                max = max.max(diff.abs());
                errors += diff * diff;
                energy += want * want;
            }
        }
        eprintln!(
            "{kind} {cases} output matrices, peak {max:e}, residual {} dB",
            10. * (errors / energy).log10()
        );
        assert!(max < 2e-7);
        save(dir, &format!("ember-{kind}.matrix"), measured_mix);
        bus.reset();
        let sr = 21701.171875 * n as f32;
        bus.dry(&mut vec![1.; n], &mut vec![1.; n], 0., 0., sr);
        let mut x = vec![1.; 8192 * n];
        let mut y = x.clone();
        for (i, (l, r)) in x
            .chunks_mut(2048 * n)
            .zip(y.chunks_mut(2048 * n))
            .enumerate()
        {
            let g = ([127., 64., 0., 96.][i] / 127.0f32).powi(2);
            for (a, b) in l.chunks_mut(127).zip(r.chunks_mut(127)) {
                bus.dry(a, b, g, 0., sr);
            }
        }
        assert_eq!(x, y);
        for stage in ["early", "late"] {
            let reference = load(dir, &format!("{kind}.{stage}"));
            assert_eq!(reference.len(), 8192 * count);
            let mut max = 0.0f32;
            for (i, row) in reference.chunks_exact(count).enumerate() {
                for &v in row {
                    for &actual in &x[n * i..n * (i + 1)] {
                        max = max.max((v - actual).abs());
                        assert_eq!(v == 0., actual == 0.);
                    }
                }
            }
            eprintln!("{kind} {stage} max step error {max:e}");
            assert!(max < 2e-7);
        }
        save(dir, &format!("ember-{kind}.gain"), x.into_iter().step_by(n));
    }
}
