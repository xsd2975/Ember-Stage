//! Shape Sine. The phase is in cycles and a is Hz / native output rate.
//! Numerical references: nd-matrix-1 synth stage studies 2–5 and rare waves.
//! The high-pass state is per note, after the linear unison mix.
use std::f32::consts::PI;

#[inline]
fn bipolar(t: f32) -> f32 {
    2. * (t - t.round())
}

// The oscillator's polynomial approximates -cos(pi * x), -1 <= x <= 1.
#[inline]
fn carrier(x: f32) -> f32 {
    let z = 2. * x.abs() - 1.;
    let q = z * z;
    z * (1.5707908 + q * (-0.6458911 + q * (0.07943089 - q * 0.0043311)))
}

#[inline]
pub(super) fn edge_fade(a: f32) -> f32 {
    let b = 0.11520208;
    4.3401995 * (b + (0.34560624 - a).clamp(-b, b))
}

// Signed distance from the closest square edge in half cycles. The
// polynomial occupies two oscillator ticks on each side of the edge.
#[inline]
pub(super) fn square(phase: f32, a: f32) -> f32 {
    let distance = bipolar(phase).abs() - 0.5;
    let ramp = (distance.abs() / (2. * a.max(2e-6))).min(1.);
    (ramp * (2. - ramp)).copysign(distance)
}

#[inline]
fn bend(a: f32, ctrl: f32) -> f32 {
    (1. - (1. - ctrl).powi(2)) * (1. - 5.5 * a).max(0.)
}

#[inline]
fn soft_corner(distance: f32) -> f32 {
    (1. - distance.abs()).max(0.).powi(3)
}

const CURVATURE: f32 = f32::from_bits(0x3f2aaa3b);

#[inline]
pub(super) fn sample(mode: u8, t: f32, a: f32, ctrl: f32) -> f32 {
    let x = bipolar(t);
    let b = 0.23040412;
    let fade = 2.1701 * (b + (0.69121236 - a).clamp(-b, b));
    match mode {
        0 | 3 => {
            let w = bend(a, ctrl);
            let steep = (1. - w).max(0.001).recip();
            let shallow = (1. + w).recip();
            let up = (x + 1.) * steep;
            let phase = if up < 1. { up } else { (x - 1.) * shallow };
            if mode == 0 {
                return carrier(phase) * fade;
            }
            // A quarter turn shifts the two slope breaks onto the sine's
            // zero crossings. Smooth both breaks with compact cubic kernels.
            let shifted = if phase >= 0.5 {
                phase - 1.5
            } else {
                phase + 0.5
            };
            let radius = (2. * a).max(1e-9);
            let corners =
                soft_corner(bipolar(t + 0.5) / radius) + soft_corner(bipolar(t + 0.5 * w) / radius);
            let correction = PI * (steep - shallow) * CURVATURE * a;
            edge_fade(a)
                * (carrier(shifted) + f32::from_bits(0x3f22f983) * w + correction * corners)
        }
        1 => {
            let half = (2. * t).fract();
            let y = (half / (1. - bend(a, ctrl)).max(0.001)).min(1.);
            carrier(if t >= 0.5 { y - 1. } else { y }) * fade
        }
        2 => {
            let drive = (0.181818 / a.max(1e-6)).clamp(1., 1. + 15. * ctrl * ctrl);
            (1. - drive.recip() - carrier((drive * x).clamp(-1., 1.))) * fade
        }
        4 => {
            let folded = ((1. + ctrl) * carrier(x) + (1. - ctrl)).abs();
            let width = a * (1. - (1. - 10. * ctrl).max(0.).powi(2)).max(1e-6);
            let rounded = soft_corner(folded * (f32::from_bits(0x3e22f981) / width.max(1e-9)))
                * f32::from_bits(0x40490fd0)
                * CURVATURE
                * width;
            let bias = [0x3efc9646, 0xbfbb9043, 0x3fec7011, 0xbf1a171a]
                .into_iter()
                .fold(0., |p, bits| (p + f32::from_bits(bits)) * ctrl);
            (folded + rounded - (1. + bias)) * edge_fade(a)
        }
        5 | 6 => {
            let (resonance, damping, phase) = if mode == 5 {
                (0.987 - 4. * a, 0.85, x)
            } else {
                (0.98 - 8. * a, 0.7, bipolar(2. * t))
            };
            let k = ctrl * resonance.max(0.);
            let denom = 1. + k * k + 2. * k * carrier(phase);
            carrier(bipolar(t + 0.25)) / denom * fade * (1. - damping * k)
        }
        _ => (std::f32::consts::TAU * t).sin(),
    }
}

// Keep the pole at the same frequency across host rates. Integrate the DC
// estimate rather than storing the last input and output separately.
pub(super) fn dc_rate(sr: f32) -> f32 {
    1. - 0.9985f32.powf(86804.6875 / sr)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    #[test]
    fn square_edges_are_symmetric() {
        for a in [0.001, 0.05, 0.24, 0.4] {
            assert_eq!(square(0.25, a), 0.);
            assert_eq!(square(0.75, a), 0.);
            for j in 0..512 {
                let t = j as f32 / 1024.;
                assert_eq!(square(t, a), -square(t + 0.5, a));
            }
        }
        assert_eq!(square(0.125, 0.25), -0.75);
        assert_eq!(edge_fade(0.47), 0.);
    }

    #[test]
    fn pitch_fade_and_fundamental() {
        for mode in 0..7 {
            let mut fundamental = [0.; 2];
            for j in 0..2048 {
                let phase = j as f32 / 2048.;
                let y = sample(mode, phase, 0.006, 0.);
                fundamental[0] += y * (TAU * phase).cos() / 1024.;
                fundamental[1] += y * (TAU * phase).sin() / 1024.;
                for amount in [0., 0.35, 0.9, 1.] {
                    for a in [0.0001, 0.006, 0.15, 0.4, 0.48] {
                        let v = sample(mode, phase, a, amount);
                        assert!(v.is_finite() && v.abs() < 40.);
                        if matches!(mode, 3 | 4) && a >= 0.47 {
                            assert_eq!(v, 0.);
                        }
                    }
                }
            }
            assert!((fundamental[0].hypot(fundamental[1]) - 1.).abs() < 0.0001);
        }
    }

    #[test]
    fn folded_bias_decays_at_the_same_rate() {
        for sr in [32000., 44100., 48000., 96000.] {
            let pole = 1. - dc_rate(sr);
            assert!((pole.powf(sr * 0.01) - 0.9985f32.powf(868.046875)).abs() < 0.00002);
        }
    }
}
