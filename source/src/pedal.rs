//! Isolated CC64 mechanism sounds. String damping and key releases live in the
//! piano engine. This module never changes their controller values or timing.
use std::f32::consts::TAU;

// Alexander Holm, Salamander Grand Piano V3, CC BY 3.0. See pedal/README.md.
// Embedded once for all instances. No file lookup or decoding in processBlock.
const GRAND: [&[u8]; 4] = [
    include_bytes!("pedal/pedalD1.pcm"),
    include_bytes!("pedal/pedalD2.pcm"),
    include_bytes!("pedal/pedalU1.pcm"),
    include_bytes!("pedal/pedalU2.pcm"),
];

#[derive(Clone, Copy, Default)]
struct Take {
    cursor: f64,
    level: f32,
    fade: f32, // level per second
    last: [f32; 2],
}

impl Take {
    fn release(&mut self, seconds: f32) {
        self.fade = self.fade.max(self.level / seconds);
    }

    fn mix(&mut self, pcm: &[u8], l: &mut [f32], r: &mut [f32], sr: f32) {
        let step = 48000. / sr as f64;
        let loss = self.fade / sr;
        for (left, right) in l.iter_mut().zip(r) {
            let i = self.cursor as usize;
            if (i + 1) * 4 >= pcm.len() || self.level <= 0. {
                self.level = 0.;
                break;
            }
            let t = (self.cursor - i as f64) as f32;
            let read = |k: usize| i16::from_le_bytes([pcm[k], pcm[k + 1]]) as f32;
            let sample = |k: usize| {
                let a = read(k);
                (a + (read(k + 4) - a) * t) * (self.level / 30000.)
            };
            self.last = [sample(4 * i), sample(4 * i + 2)];
            *left += self.last[0];
            *right += self.last[1];
            self.cursor += step;
            self.level = (self.level - loss).max(0.);
        }
    }
}

// Separate, approximate upright and electric actions. Stagger the contacts
// and excite decaying body modes instead of replaying an acoustic grand.
#[derive(Clone, Copy, Default)]
struct Mode {
    delay: usize,
    z: [f32; 2],
    rot: [f32; 2],
    pan: f32,
}

impl Mode {
    fn mix(&mut self, l: &mut [f32], r: &mut [f32]) {
        let skip = self.delay.min(l.len());
        self.delay -= skip;
        let [mut x, mut y] = self.z;
        let [c, s] = self.rot;
        for (left, right) in l[skip..].iter_mut().zip(&mut r[skip..]) {
            if x.abs() + y.abs() < 1e-8 {
                x = 0.;
                y = 0.;
                break;
            }
            *left += x * (1. - self.pan);
            *right += x * (1. + self.pan);
            (x, y) = (c * x - s * y, s * x + c * y);
        }
        self.z = [x, y];
    }
}

#[derive(Clone, Default)]
pub(crate) struct Action {
    down: bool,
    travel: f32,
    alternate: [bool; 2],
    takes: [Take; 4],
    modes: [Mode; 8],
    contact: Option<(u8, f32, bool)>,
    gain: f32,
    carry: [f32; 2],
}

impl Action {
    pub fn travel(&mut self, before: u8, value: u8, audible: bool, class: u8) {
        // Recent travel in this direction estimates speed, including a
        // hardware switch or a DAW sending 0 -> 127 in a single event.
        let delta = (value as f32 - before as f32) / 127.;
        if self.travel * delta < 0. {
            self.travel = 0.;
        }
        self.travel = (self.travel + delta).clamp(-1., 1.);
        // Hysteresis belongs only to the mechanical action, never to sustain.
        let down = if self.down { value > 59 } else { value >= 64 };
        if down == self.down {
            return;
        }
        self.down = down;
        for take in &mut self.takes {
            take.release(if down { 0.035 } else { 0.095 });
        }
        if !audible {
            return;
        }
        let force = 0.09 + 0.91 * self.travel.abs().powf(0.8);
        let direction = usize::from(!down);
        let alt = self.alternate[direction];
        self.alternate[direction] = !alt;
        if class == 5 {
            let i = 2 * direction + usize::from(alt);
            // Very fast automation can cycle through both takes before the
            // first fade finishes. Decay the displaced sample across the splice.
            if self.takes[i].level > 0. {
                for (a, b) in self.carry.iter_mut().zip(self.takes[i].last) {
                    *a += b;
                }
            }
            self.takes[i] = Take {
                level: force * [0.0046, 0.0041, 0.0025, 0.0022][i],
                ..Default::default()
            };
        } else {
            self.contact = Some((class, force, alt));
        }
    }

    fn excite(&mut self, class: u8, force: f32, alt: bool, sr: f32) {
        let upright = class == 6;
        let hz = match class {
            6 => [58., 86., 117., 155., 227., 347., 580., 1140.],
            2 => [81., 132., 191., 287., 392., 521., 930., 1750.],
            _ => [75., 101., 158., 220., 349., 473., 730., 1460.],
        };
        let weights = if self.down {
            [1., 0.64, 0.56, 0.31, 0.16, 0.15, 0.06, 0.03]
        } else {
            [0.43, 0.35, 0.31, 0.29, 0.26, 0.16, 0.08, 0.04]
        };
        let spread = if upright { 0.024 } else { 0.011 } * if alt { 0.86 } else { 1. };
        for (i, mode) in self.modes.iter_mut().enumerate() {
            let angle = TAU * hz[i] / sr;
            let decay = if upright && self.down { 7. } else { 19. };
            let pole = (-(decay + 0.09 * hz[i]) / sr).exp();
            // Retain vibration during re-pedalling. Start each new contact at zero displacement.
            if mode.z == [0.; 2] {
                mode.delay = (sr * spread * [0.4, 0.8, 0., 1., 0.2, 0.7, 1.2, 0.6][i]) as usize;
            }
            let energy = 0.0023 * force * weights[i] * if i > 3 { force } else { 1. };
            mode.z[1] = (mode.z[1] + energy).clamp(-0.004, 0.004);
            mode.rot = [angle.cos() * pole, angle.sin() * pole];
            mode.pan = [-0.3, 0.44, 0.14, -0.6, 0.6, -0.2, -0.45, 0.32][i];
        }
    }

    pub fn mix(&mut self, l: &mut [f32], r: &mut [f32], sr: f32, level: f32) {
        if self.travel != 0. {
            self.travel *= (-33. * l.len() as f32 / sr).exp();
            if self.travel.abs() < 1e-6 {
                self.travel = 0.;
            }
        }
        if let Some((class, force, alt)) = self.contact.take() {
            self.excite(class, force, alt, sr);
        }
        if self.takes.iter().all(|t| t.level == 0.)
            && self.modes.iter().all(|m| m.z == [0.; 2])
            && self.carry == [0.; 2]
        {
            self.gain = level;
            return;
        }
        let slew = 1. - (-600. / sr).exp();
        let mut buf = [[0.; 128]; 2];
        let [a, b] = &mut buf;
        for (left, right) in l.chunks_mut(128).zip(r.chunks_mut(128)) {
            let n = left.len();
            a[..n].fill(0.);
            b[..n].fill(0.);
            for (take, data) in self.takes.iter_mut().zip(GRAND) {
                if take.level > 0. {
                    take.mix(data, &mut a[..n], &mut b[..n], sr);
                }
            }
            for mode in &mut self.modes {
                if mode.z != [0.; 2] {
                    mode.mix(&mut a[..n], &mut b[..n]);
                }
            }
            if self.carry != [0.; 2] {
                let pole = (-1200. / sr).exp();
                for i in 0..n {
                    a[i] += self.carry[0];
                    b[i] += self.carry[1];
                    self.carry[0] *= pole;
                    self.carry[1] *= pole;
                    if self.carry[0].abs() + self.carry[1].abs() < 1e-9 {
                        self.carry = [0.; 2];
                        break;
                    }
                }
            }
            for i in 0..n {
                self.gain += (level - self.gain) * slew;
                left[i] += a[i] * self.gain;
                right[i] += b[i] * self.gain;
                if level == 0. && self.gain < 1e-6 {
                    self.takes = Default::default();
                    self.modes = Default::default();
                    self.carry = [0.; 2];
                    self.gain = 0.;
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render(a: &mut Action, n: usize, sr: f32, level: f32) -> [Vec<f32>; 2] {
        let mut out = [vec![0.; n], vec![0.; n]];
        let [l, r] = &mut out;
        a.mix(l, r, sr, level);
        out
    }

    fn peak(x: &[f32]) -> f32 {
        x.iter().map(|v| v.abs()).fold(0., f32::max)
    }

    #[test]
    fn stereo_alternation_and_tail_choke() {
        for sr in [44100., 43402.34375, 48000., 96000.] {
            let mut a = Action::default();
            render(&mut a, 512, sr, 1.);
            let mut takes = vec![];
            for _ in 0..3 {
                a.travel(0, 127, true, 5);
                let down = render(&mut a, sr as usize, sr, 1.);
                assert!(down[0] != down[1]);
                assert!(peak(&down[0][sr as usize / 2..]) > 0.0001);
                a.travel(127, 0, true, 5);
                let up = render(&mut a, sr as usize, sr, 1.);
                assert!(up[0] != up[1]);
                assert!(peak(&up[0][sr as usize / 8..]) > 0.0001);
                assert_eq!(peak(&up[0][sr as usize * 3 / 4..]), 0.);
                takes.push((down, up));
            }
            assert!(takes[0].0 != takes[1].0);
            assert!(takes[0].1 != takes[1].1);
            assert!(takes[0] == takes[2]);
        }
    }

    #[test]
    fn ramps_hysteresis_and_muting() {
        let mut slow = Action::default();
        for v in 1..=64 {
            slow.travel(v - 1, v, true, 5);
            render(&mut slow, 128, 48000., 1.);
        }
        let mut fast = Action::default();
        fast.travel(0, 127, true, 5);
        assert!(slow.takes[0].level > 0. && slow.takes[0].level < fast.takes[0].level * 0.5);
        let mut ref_slow = slow.clone();
        let mut prev = 64;
        for value in [63, 64, 61, 65, 60, 67] {
            slow.travel(prev, value, true, 5);
            prev = value;
        }
        assert!(render(&mut slow, 5000, 48000., 1.) == render(&mut ref_slow, 5000, 48000., 1.));
        slow.travel(67, 59, true, 5);
        assert_eq!(slow.alternate, [true, true]);
        for class in [1, 2, 3, 5, 6] {
            let mut a = Action::default();
            a.travel(0, 127, false, class);
            assert_eq!(peak(&render(&mut a, 8192, 48000., 1.)[0]), 0.);
            a.travel(127, 0, true, class);
            let up = render(&mut a, 8192, 48000., 1.);
            assert!(up[0] != up[1]);
            assert!(peak(&up[0]) > 1e-5);
            let faded = render(&mut a, 2048, 48000., 0.);
            assert_eq!(peak(&faded[0][1536..]), 0.);
            assert_eq!(peak(&render(&mut a, 8192, 48000., 1.)[0]), 0.);
        }
    }

    #[test]
    fn rapid_changes_are_bounded_and_block_independent() {
        for class in [2, 5, 6] {
            let mut a = Action::default();
            let mut b = a.clone();
            for i in 0..100 {
                let v = if i % 2 == 0 { 127 } else { 0 };
                a.travel(127 - v, v, true, class);
                b.travel(127 - v, v, true, class);
                let mut x = vec![0.; 733];
                let mut y = x.clone();
                for (l, r) in x.chunks_mut(59).zip(y.chunks_mut(59)) {
                    b.mix(l, r, 48000., 1.);
                }
                assert!(x.iter().chain(&y).all(|z| z.is_finite() && z.abs() < 0.04));
                assert!(
                    render(&mut a, 733, 48000., 1.) == [x, y],
                    "class {class}, event {i}"
                );
            }
        }
    }
}
