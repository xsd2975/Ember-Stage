//! Stage 4 synth note velocity. Calibration measurements are the key-on and
//! strip sweeps in nd-matrix-1/docs/research/data (see reference_sweeps).

// Bits 8..14 of the observed key-on words. Index 0 is unused (note-off).
#[rustfmt::skip]
const KEY: [u8; 128] = [
     0,   0,   1,   1,   1,   1,   1,   1,   2,   2,   2,   2,   2,   3,   3,   3,
     3,   3,   3,   4,   4,   4,   4,   5,   5,   6,   6,   6,   6,   6,   7,   8,
     8,   8,   8,   9,   9,  10,  11,  11,  12,  12,  13,  14,  14,  15,  16,  16,
    17,  18,  19,  19,  20,  21,  22,  24,  24,  25,  26,  27,  29,  30,  31,  32,
    32,  35,  35,  37,  38,  39,  41,  42,  45,  46,  48,  49,  51,  52,  54,  57,
    58,  60,  61,  63,  66,  67,  69,  72,  73,  75,  78,  79,  81,  83,  85,  88,
    89,  92,  93,  96,  98, 100, 102, 105, 106, 108, 110, 111, 113, 115, 117, 119,
   120, 121, 122, 123, 124, 125, 126, 126, 127, 127, 127, 127, 127, 127, 127, 127,
];

fn key(midi_velocity: u8) -> u8 {
    KEY[midi_velocity.min(127) as usize]
}

pub(super) fn accent(v: u8) -> u8 {
    let target = (key(v) + 56).min(127);
    KEY.partition_point(|&n| n < target) as u8
}

fn weight(code: u8) -> u32 {
    // Controller full scale skips the penultimate step.
    if code == 127 {
        128
    } else {
        code as u32
    }
}

/// Filter and oscillator envelope depth when velocity is enabled.
pub(crate) fn envelope(midi_velocity: u8) -> f32 {
    weight(key(midi_velocity)) as f32 / 128.
}

// IEEE-754 gain endpoints at -6 dB and +2 dB per setting. Interpolating
// the words doubles the slope at powers of two, as in the strip sweep.
fn gain(setting: u8, code: u8) -> f32 {
    let (low, high): (u32, u32) = match setting {
        1 => (0x3f004dce, 0x3fa12478),
        2 => (0x3e809bcc, 0x3fcaddc8),
        3 => (0x3e00e9f9, 0x3fff64c1),
        _ => return 1.,
    };
    let offset = u64::from(high - low) * u64::from(weight(code)) / 128;
    f32::from_bits(low + offset as u32)
}

/// AMP VEL is a linear gain between the per-note filter and output drive.
pub(crate) fn amp(setting: u8, midi_velocity: u8) -> f32 {
    gain(setting, key(midi_velocity))
}

#[cfg(test)]
mod tests {
    use super::super::{lfo, ns4, voice::Osc};
    use super::*;
    use drawbar_format::bits::Packed;

    fn render(v: &ns4::SynthVoice, vel: u8) -> [f32; 512] {
        let perf = ns4::SynthPerformance::try_from([0u8; 47]).unwrap();
        let mut osc = Osc::new(v, &perf, false);
        osc.note(69, vel, 0, 1.);
        let (mut left, mut right) = ([0.; 512], [0.; 512]);
        osc.render(
            v,
            &mut left,
            &mut right,
            48000.,
            [0.; 3],
            0.,
            &lfo::Block::default(),
            None,
        );
        assert_eq!(left, right);
        assert!(left.iter().any(|s| s.abs() > 1e-4));
        left
    }

    #[test]
    fn amp_scales_the_filtered_note_before_drive() {
        let mut v = ns4::SynthVoice::try_from([0u8; 44]).unwrap();
        v.amp_env_decay = Packed::from_bits(127).unwrap();
        v.filter_enabled = true;
        v.filter_freq = Packed::from_bits(88).unwrap();
        let reference = render(&v, 1);
        for s in 0u8..=3 {
            v.amp_env_velocity = Packed::from_bits(s.into()).unwrap();
            for vel in [1, 40, 64, 100, 127] {
                let expected = amp(s, vel);
                for (sample, base) in render(&v, vel).into_iter().zip(reference) {
                    assert!((sample - base * expected).abs() < 1e-7);
                }
            }
        }
        // With drive on, stronger strikes reach saturation earlier.
        v.filter_drive = Packed::from_bits(3).unwrap();
        let weak = render(&v, 1);
        let strong = render(&v, 127);
        let scale = amp(3, 127) / amp(3, 1);
        assert!(weak
            .into_iter()
            .zip(strong)
            .any(|(a, b)| (a * scale - b).abs() > 1e-3));
    }

    #[test]
    fn filter_and_pitch_receive_the_key_curve() {
        let mut v = ns4::SynthVoice::try_from([0u8; 44]).unwrap();
        v.amp_env_decay = Packed::from_bits(127).unwrap();
        v.filter_enabled = true;
        v.filter_freq = Packed::from_bits(36).unwrap();
        v.filter_env_decay = Packed::from_bits(127).unwrap();
        v.filter_env_amount = Packed::from_bits(64).unwrap();
        v.filter_velocity_enabled = true;
        let scaled = render(&v, 64);
        assert_ne!(scaled, render(&v, 127));
        v.filter_velocity_enabled = false;
        v.filter_env_amount = Packed::from_bits(16).unwrap();
        assert_eq!(scaled, render(&v, 1));

        v.filter_enabled = false;
        v.osc_env_amount = Packed::from_bits(40).unwrap();
        v.osc_env_decay = Packed::from_bits(100).unwrap();
        v.osc_env_to_pitch_enabled = true;
        let full = render(&v, 1);
        v.osc_env_velocity_enabled = true;
        assert_eq!(full, render(&v, 120));
        let silent_mod = render(&v, 1);
        assert_ne!(silent_mod, full);
        v.osc_env_amount = Packed::from_bits(0).unwrap();
        assert_eq!(silent_mod, render(&v, 100));
    }

    #[test]
    fn velocity_ranges() {
        assert_eq!(
            [1, 40, 64, 100, 119, 120, 127].map(key),
            [0, 12, 32, 98, 126, 127, 127]
        );
        assert_eq!(envelope(119), 126. / 128.);
        assert_eq!(envelope(120), 1.);
        for s in 0..=3 {
            for (v, db) in [(1, -6.), (127, 2.)] {
                let expected = 10f64.powf(db * s as f64 / 20.) as f32;
                assert_eq!(amp(s, v), expected);
            }
            for v in 1..127 {
                assert!(amp(s, v) <= amp(s, v + 1));
                if s == 0 {
                    assert_eq!(amp(s, v), 1.);
                }
            }
            let delta = 20. * (amp(s, 100) / amp(s, 40)).log10();
            assert!((delta - [0., 4.879, 10.040, 15.768][s as usize]).abs() < 0.001);
        }
    }

    #[test]
    #[ignore = "requires the local nd-matrix-1 reference measurements"]
    fn reference_sweeps() {
        let root = std::path::Path::new("../../nd-matrix-1/docs/research/data");
        let keys = std::fs::read_to_string(root.join("keydown-synth-velocity.csv")).unwrap();
        let strips = std::fs::read_to_string(root.join("synth-velocity-law.csv")).unwrap();
        let hex = |s: &str| u32::from_str_radix(s.trim_start_matches("0x"), 16).unwrap();
        assert_eq!(keys.lines().skip(1).count(), 127);
        for row in keys.lines().skip(1) {
            let f: Vec<_> = row.split(',').collect();
            assert_eq!(
                key(f[0].parse().unwrap()),
                ((hex(f[2]) >> 8) & 127) as u8,
                "{row}"
            );
        }
        assert_eq!(strips.lines().skip(1).count(), 768);
        for row in strips.lines().skip(1) {
            let f: Vec<_> = row.split(',').collect();
            let s = f[1].parse().unwrap();
            let code = f[2].parse().unwrap();
            let value = match (f[0], s) {
                ("amp", _) => gain(s, code),
                ("flt", 0) => 1.,
                ("flt", 1) => weight(code) as f32 / 128.,
                _ => panic!("{row}"),
            };
            assert!(value.to_bits().abs_diff(hex(f[3])) <= 1, "{row}: {value}");
        }
    }
}
