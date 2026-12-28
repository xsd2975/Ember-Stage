use super::*;
use std::time::Instant;

// Run with cargo test --release layer_cost -- --ignored --nocapture.
// EMBER_LIBRARY is optional. Report render time as a fraction of the audio deadline.
#[test]
#[ignore = "manual real-time benchmark"]
fn layer_cost() {
    const BLOCK: usize = 128;
    let file = std::env::var_os("EMBER_LIBRARY").map_or_else(
        || PathBuf::from("Ember/Init Tine.init"),
        |root| PathBuf::from(root).join("Artist Programs/Ember/White Grand M.init"),
    );
    let mut cache = Cache::default();
    let selected = std::env::var("EMBER_BENCH_CASE").ok();
    for (mask, label) in [
        (24, "organ"),
        (3, "piano"),
        (100, "synth"),
        (127, "seven"),
        (127, "super"),
        (127, "sweep"),
        (127, "pads"),
        (127, "roll"),
        (127, "pedal"),
    ] {
        if selected.as_deref().is_some_and(|x| x != label) {
            continue;
        }
        let mut edit = Edit {
            force: mask,
            ..Edit::default()
        };
        if matches!(label, "pads" | "roll") {
            // Switch all three synths to the bundled sample instrument.
            for start in [363, 414, 465] {
                edit.delta[start] |= 128;
            }
        }
        if label == "super" {
            // Change all three Pure Sine layers to stereo Super Saw.
            for start in [516, 564, 612] {
                edit.delta[start] |= 1;
                edit.delta[start + 1] |= 128;
            }
            for start in [363, 414, 465] {
                edit.delta[start + 37] |= 0x30; // Unison 3 panning
            }
        }
        if label == "sweep" {
            // Filter envelopes on all three voices. Route the LFO to cutoff,
            // pitch and oscillator control respectively.
            for (start, target) in [(516, 3), (564, 2), (612, 1)] {
                edit.delta[start + 34] |= 1; // filter envelope amount 64
                edit.delta[start + 14] |= target >> 1;
                edit.delta[start + 15] |= target << 7;
            }
            edit.delta[612] |= 1; // Super Saw on C with moving detune
            edit.delta[613] |= 128;
        }
        let mut a = Artist::prepare(&file, &mut cache, &mut edit).unwrap();
        if label == "super" {
            assert_eq!(raw(a.p.synth_a_voice.analog_cat_knob_2), 6);
            assert_eq!(raw(a.p.synth_a_performance.unison_level), 3);
        }
        let mut panel = a.panel;
        panel.masks = [mask; 2];
        a.configure(panel, 48000., [0.68, 0.5, 0.4, 0.5, 0.16, 0.22]);
        for keys in [1, 8, 16, 32] {
            a.reset();
            a.layer_peaks = Some([0.; 7]);
            // Stagger starting phases and exercise a partial group each block.
            let n = if label == "roll" { BLOCK - 1 } else { BLOCK };
            for key in 0..keys {
                if label == "roll" && key != 0 {
                    let lead = 43 + (key as usize * 17) % 67;
                    a.render(
                        &mut [0.; BLOCK][..lead],
                        &mut [0.; BLOCK][..lead],
                        0.68,
                        0.16,
                    );
                }
                a.event(144, 40 + (key * 7) % 43, 91);
            }
            if label == "pedal" {
                a.event(176, 64, 127);
            }
            let mut times = Vec::with_capacity(375);
            let mut hash = crc32fast::Hasher::new();
            let (mut l, mut r) = ([0.; BLOCK], [0.; BLOCK]);
            for i in 0..400 {
                if label == "pedal" {
                    if i == 90 {
                        for key in 0..keys {
                            a.event(128, 40 + (key * 7) % 43, 0);
                        }
                    }
                    if i == 230 {
                        a.event(176, 64, 0);
                    }
                }
                let start = Instant::now();
                a.render(&mut l[..n], &mut r[..n], 0.68, 0.16);
                let elapsed = start.elapsed().as_secs_f64() * 48000. / n as f64 * 100.;
                if i >= 25 {
                    times.push(elapsed);
                }
                for x in l[..n].iter().chain(&r[..n]) {
                    assert!(x.is_finite());
                    hash.update(&x.to_le_bytes());
                }
            }
            let peaks = a.layer_peaks.unwrap();
            for i in 0..7 {
                if mask & (1 << i) != 0 {
                    assert!(peaks[i] > 0., "silent {i}");
                }
            }
            times.sort_unstable_by(f64::total_cmp);
            println!(
                "{label:5} {keys:2} p50={:.2} p95={:.2} crc={:08x}",
                times[times.len() / 2],
                times[times.len() * 95 / 100],
                hash.finalize()
            );
        }
    }
}
