//! Isolated CC64 mechanism sounds. String damping and key releases live in the
//! piano engine. This module never changes their controller values or timing.
// Each instrument has two independently modelled strokes. Keep the long
// free decay, felt return and top stop separate so CC64 controls their timing.
type Strokes = [&'static [u8]; 6];
macro_rules! strokes {
    ($id:literal) => {
        [
            include_bytes!(concat!("pedal/v7/", $id, "-lift1.pcm")),
            include_bytes!(concat!("pedal/v7/", $id, "-lift2.pcm")),
            include_bytes!(concat!("pedal/v7/", $id, "-felt1.pcm")),
            include_bytes!(concat!("pedal/v7/", $id, "-felt2.pcm")),
            include_bytes!(concat!("pedal/v7/", $id, "-stop1.pcm")),
            include_bytes!(concat!("pedal/v7/", $id, "-stop2.pcm")),
        ]
    };
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Model {
    #[default]
    Grand,
    Imperial,
    Royal,
    Baby,
    Black,
    Electric,
}

impl Model {
    // Resolve the embedded library name once at decode time, including when
    // the file was renamed or loaded through the sample mirror.
    pub fn select(class: u8, name: &str) -> Self {
        match (class, name.trim()) {
            (5, "Grand Imperial") => Self::Imperial,
            (5, "Royal Grand 3D") => Self::Royal,
            (6, "Baby Upright") => Self::Baby,
            (6, _) => Self::Black,
            (1..=3, _) => Self::Electric,
            _ => Self::Grand,
        }
    }

    fn strokes(self) -> &'static Strokes {
        match self {
            Self::Grand => &strokes!("P0005"),
            Self::Imperial => &strokes!("P0060"),
            Self::Royal => &strokes!("P0315"),
            Self::Baby => &strokes!("P0072"),
            Self::Black => &strokes!("P0117"),
            Self::Electric => &strokes!("P0169"),
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Take {
    pcm: &'static [u8],
    cursor: f64,
    level: f32,
    fade: f32,         // level per second
    fade_start: usize, // frame on the 48 kHz source clock
    last: [f32; 2],
}

impl Take {
    fn release(&mut self, lifting: bool) {
        // In the motion solver the first dampers meet the strings about
        // 45 ms after the return starts. Never postpone an existing fade.
        if !lifting && self.fade == 0. {
            self.fade_start = (self.cursor as usize) + 2160;
        } else if lifting {
            self.fade_start = 0;
        }
        let seconds = if lifting { 0.035 } else { 0.075 };
        self.fade = self.fade.max(self.level / seconds);
    }

    fn mix(&mut self, l: &mut [f32], r: &mut [f32], sr: f32) {
        let pcm = self.pcm;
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
                (a + (read(k + 4) - a) * t) * (self.level / 4_000_000.)
            };
            self.last = [sample(4 * i), sample(4 * i + 2)];
            *left += self.last[0];
            *right += self.last[1];
            self.cursor += step;
            if i >= self.fade_start {
                self.level = (self.level - loss).max(0.);
            }
        }
    }
}

#[derive(Clone, Default)]
pub(crate) struct Action {
    down: bool,
    travel: f32,
    alternate: [bool; 2],
    takes: [Take; 6],
    pending_stop: Option<usize>,
    gain: f32,
    carry: [f32; 2],
}

impl Action {
    pub fn travel(&mut self, before: u8, value: u8, audible: bool, model: Model) {
        // Recent travel in this direction estimates speed, including a
        // hardware switch or a DAW sending 0 -> 127 in a single event.
        let delta = (value as f32 - before as f32) / 127.;
        if self.travel * delta < 0. {
            self.travel = 0.;
        }
        self.travel = (self.travel + delta).clamp(-1., 1.);
        // Hysteresis belongs only to the mechanical action, never to sustain.
        let down = if self.down { value > 59 } else { value >= 64 };
        let changed = down != self.down;
        if changed {
            self.down = down;
            self.pending_stop = None;
            for take in &mut self.takes {
                take.release(down);
            }
        }
        if !audible {
            self.pending_stop = None;
            return;
        }
        if !changed && (value > 3 || self.pending_stop.is_none()) {
            return;
        }
        if changed {
            let force = 0.09 + 0.91 * self.travel.abs().powf(0.8);
            let direction = usize::from(!down);
            let alt = usize::from(self.alternate[direction]);
            self.alternate[direction] = alt == 0;
            self.trigger(model, 2 * direction + alt, force);
            if !down {
                self.pending_stop = Some(4 + alt);
            }
        }
        // A half return lets the felt touch the strings without hitting
        // the upper travel limit. A switch reaches both in the same event.
        if value <= 3 {
            if let Some(index) = self.pending_stop.take() {
                self.trigger(model, index, self.travel.abs().powf(1.12));
            }
        }
    }

    fn trigger(&mut self, model: Model, index: usize, force: f32) {
        let take = &mut self.takes[index];
        // Decay a displaced take across the splice on rapid re-pedalling.
        if take.level > 0. {
            for (a, b) in self.carry.iter_mut().zip(take.last) {
                *a += b;
            }
        }
        *take = Take {
            pcm: model.strokes()[index],
            level: force,
            ..Default::default()
        };
    }

    pub fn mix(&mut self, l: &mut [f32], r: &mut [f32], sr: f32, level: f32) {
        if self.travel != 0. {
            self.travel *= (-33. * l.len() as f32 / sr).exp();
            if self.travel.abs() < 1e-6 {
                self.travel = 0.;
            }
        }
        if self.takes.iter().all(|t| t.level == 0.) && self.carry == [0.; 2] {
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
            for take in &mut self.takes {
                if take.level > 0. {
                    take.mix(&mut a[..n], &mut b[..n], sr);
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
                    self.pending_stop = None;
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
    fn separate_top_stop_follows_full_return_only() {
        let mut a = Action::default();
        let m = Model::Grand;
        a.travel(0, 127, true, m);
        render(&mut a, 12000, 48000., 1.);
        let mut full = a.clone();
        full.travel(127, 0, true, m);
        assert!(full.takes[4].level > 0.99);
        a.travel(127, 42, true, m);
        assert!(a.takes[2].level > 0. && a.takes[4].level == 0.);
        let mut again = a.clone();
        again.travel(42, 127, true, m);
        assert!(again.pending_stop.is_none());
        assert_eq!(again.takes[4].level, 0.);
        render(&mut a, 9600, 48000., 1.);
        a.travel(42, 2, true, m);
        let force = a.takes[4].level;
        assert!(force > 0. && force < full.takes[4].level * 0.5);
        render(&mut a, 1024, 48000., 1.);
        a.travel(2, 0, true, m);
        assert_eq!(a.takes[4].cursor, 1024.);
        assert!(a.pending_stop.is_none());
    }

    #[test]
    fn model_selection_and_embedded_frames() {
        for (class, name, model) in [
            (5, "White Grand", Model::Grand),
            (5, "Grand Imperial", Model::Imperial),
            (5, "Royal Grand 3D", Model::Royal),
            (6, "Baby Upright", Model::Baby),
            (6, "Black Upright", Model::Black),
            (2, "EP1 Deep Timbre", Model::Electric),
        ] {
            assert_eq!(Model::select(class, name), model);
            for (i, pcm) in model.strokes().iter().enumerate() {
                assert_eq!(pcm.len(), 4 * if i < 2 { 172800 } else { 34560 });
                assert_eq!(pcm[..4], [0; 4]);
                assert_eq!(pcm[pcm.len() - 4..], [0; 4]);
                assert!(pcm.iter().any(|x| *x != 0));
            }
        }
    }

    #[test]
    fn stereo_alternation_and_tail_choke() {
        for sr in [44100., 43402.34375, 48000., 96000.] {
            let mut a = Action::default();
            render(&mut a, 512, sr, 1.);
            let mut takes = vec![];
            for _ in 0..3 {
                a.travel(0, 127, true, Model::Grand);
                let down = render(&mut a, sr as usize, sr, 1.);
                assert!(down[0] != down[1]);
                assert!(peak(&down[0][sr as usize / 2..]) > 0.0001);
                a.travel(127, 0, true, Model::Grand);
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
            slow.travel(v - 1, v, true, Model::Grand);
            render(&mut slow, 128, 48000., 1.);
        }
        let mut fast = Action::default();
        fast.travel(0, 127, true, Model::Grand);
        assert!(slow.takes[0].level > 0. && slow.takes[0].level < fast.takes[0].level * 0.5);
        let mut ref_slow = slow.clone();
        let mut prev = 64;
        for value in [63, 64, 61, 65, 60, 67] {
            slow.travel(prev, value, true, Model::Grand);
            prev = value;
        }
        assert!(render(&mut slow, 5000, 48000., 1.) == render(&mut ref_slow, 5000, 48000., 1.));
        slow.travel(67, 59, true, Model::Grand);
        assert_eq!(slow.alternate, [true, true]);
        for class in [1, 2, 3, 5, 6] {
            let mut a = Action::default();
            a.travel(0, 127, false, Model::select(class, ""));
            assert_eq!(peak(&render(&mut a, 8192, 48000., 1.)[0]), 0.);
            a.travel(127, 0, true, Model::select(class, ""));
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
                a.travel(127 - v, v, true, Model::select(class, ""));
                b.travel(127 - v, v, true, Model::select(class, ""));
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
