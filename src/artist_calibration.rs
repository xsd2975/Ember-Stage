//! Offline source-level measurements for the original program comparison.
//! Store only the stereo power matrix, which preserves cross-layer correlation.
use super::*;
use std::io::Write;

#[test]
#[ignore]
fn layer_energy() {
    let Some(dest) = std::env::var_os("EMBER_LAYER_ENERGY") else {
        return;
    };
    let mut report = fs::File::create(dest).unwrap();
    let mut files = files();
    files.sort_by_key(|file| {
        let (p, _) = parse(file).unwrap();
        (p.piano_a.model_id.id(), p.piano_b.model_id.id())
    });
    let mut cache = Cache::default();
    for f in files {
        let mut a = Artist::load(&f, &mut cache).unwrap();
        let original = a.panel;
        let scene = original.scene as usize;
        let program = f
            .strip_prefix(f.parent().unwrap().parent().unwrap())
            .unwrap();
        write!(
            report,
            "{}\t{}",
            program.display(),
            a.master.is_some() as u8
        )
        .unwrap();
        let mut stems: [Vec<f32>; 7] = std::array::from_fn(|_| vec![0.; 38400]);
        for i in 0..7 {
            let mut panel = original;
            panel.masks[scene] &= 1 << UI[i];
            let kind = panel.kinds[UI[i]];
            let level = panel.levels[UI[i]];
            write!(report, "\t{kind}\t{level}").unwrap();
            if panel.masks[scene] == 0 || level == 0 {
                continue;
            }
            a.reset();
            a.configure(panel, 48000., [0.68, 0.5, 0.4, 0.5, 0.16, 0.22]);
            let (mut l, mut r) = ([0.; 128], [0.; 128]);
            let mut t = 0;
            while t < 31200 {
                if t == 12000 {
                    for k in [43, 60, 76] {
                        a.event(144, k, 100);
                    }
                }
                let n = if t < 12000 { 12000 - t } else { 31200 - t }.min(128 - t % 128);
                a.render(&mut l[..n], &mut r[..n], 0.68, 0.16);
                if t >= 12000 {
                    for j in 0..n {
                        let at = 2 * (t + j - 12000);
                        stems[i][at..at + 2].copy_from_slice(&[l[j], r[j]]);
                    }
                }
                t += n;
            }
        }
        for x in &stems {
            for y in &stems {
                let power = x
                    .iter()
                    .zip(y)
                    .map(|(a, b)| *a as f64 * *b as f64)
                    .sum::<f64>()
                    / 38400.;
                assert!(power.is_finite());
                write!(report, "\t{power:.9e}").unwrap();
            }
        }
        writeln!(report).unwrap();
    }
}
