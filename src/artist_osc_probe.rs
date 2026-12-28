//! Offline oscillator-only capture through the production voice path.
use super::*;
use drawbar_format::bits::Packed;
use std::{env, fs, path::PathBuf};

#[test]
#[ignore]
fn synth_oscillator_taps() {
    let dir = PathBuf::from(env::var("EMBER_OSC_LAB").unwrap());
    let program = PathBuf::from(env::var("EMBER_OSC_LIBRARY").unwrap())
        .join("Artist Programs/Probe/Sine.ns4p");
    let mut tables = wave::Library::default();
    for line in fs::read_to_string(dir.join("osc.txt")).unwrap().lines() {
        let args: Vec<_> = line.split_whitespace().collect();
        let [out, kind, cat, item, ctrl, unison, key, rate, n, trace] = args[..] else {
            panic!("{line}")
        };
        let mut v = ns4::SynthVoice::try_from([0u8; 44]).unwrap();
        let mut perf = ns4::SynthPerformance::try_from([0u8; 47]).unwrap();
        v.analog_type_knob_1 = Packed::from_bits(kind.parse().unwrap()).unwrap();
        v.analog_cat_knob_2 = Packed::from_bits(cat.parse().unwrap()).unwrap();
        v.analog_wave_partial_knob_3 = Packed::from_bits(item.parse().unwrap()).unwrap();
        v.osc_ctrl = Packed::from_bits(ctrl.parse().unwrap()).unwrap();
        v.amp_env_decay = Packed::from_bits(127).unwrap();
        v.amp_env_velocity = Packed::from_bits(1).unwrap();
        perf.unison_level = Packed::from_bits(unison.parse().unwrap()).unwrap();
        let mut generator = Osc::new(&v, &perf, false);
        if let Some(id) = generator.super_table_id() {
            generator.table = Some(tables.get(&program, id).expect("local OS v1.68 wavetable"));
        } else if kind == "3" {
            let id = wave::wave_id(cat.parse().unwrap(), item.parse().unwrap()).unwrap();
            generator.table = Some(tables.get(&program, id).expect("local OS v1.68 wavetable"));
        }
        let sr = rate.parse().unwrap();
        let mut remain: usize = n.parse().unwrap();
        let mut bytes = Vec::with_capacity(remain * 8);
        generator.note(key.parse().unwrap(), 100, 0, 1.);
        let scale = 0.25 / (0.344 * 0.18 * (0.35 + 100. / 195.));
        // Optional control replay isolates oscillator errors from the first
        // few DAC updates following the simulated program load.
        let mut lfo = lfo::Block::default();
        let mut frames = 0;
        let controls = if trace != "-" {
            fs::read(dir.join(trace))
                .unwrap()
                .chunks_exact(4)
                .map(|v| f32::from_le_bytes(v.try_into().unwrap()))
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        while remain != 0 {
            let len = remain.min(317);
            let (mut l, mut r) = ([0.; 317], [0.; 317]);
            if !controls.is_empty() {
                for j in 0..len {
                    let index = ((frames + j) as f64 * CONTROL_HZ / sr as f64).floor() as usize;
                    lfo.ctrl[j] = controls[index] - unit(v.osc_ctrl);
                }
            }
            frames += len;
            generator.render(
                &v,
                &mut l[..len],
                &mut r[..len],
                sr,
                [0.; 3],
                0.,
                &lfo,
                None,
            );
            for j in 0..len {
                for sample in [l[j], r[j]] {
                    assert!(sample.is_finite(), "{line}");
                    bytes.extend_from_slice(&(sample * scale).to_le_bytes());
                }
            }
            remain -= len;
        }
        fs::write(dir.join(out), bytes).unwrap();
    }
}
