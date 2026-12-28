//! Two cross-coupled plate tanks with stereo prediffusion and a modulated
//! all-pass. All times are in samples at the fixed network rate.
use super::{Echo, Frame, RATE, SILENCE};

fn stored(x: f32) -> f32 {
    if x.abs() < 1. / 131072. {
        0.
    } else {
        super::super::delay::stored(x)
    }
}

pub(super) struct Params {
    bandwidth: f32,
    damping: f32,
    decay: f32,
    first: f32,
    last: f32,
    early: f32,
    late: f32,
    step: u32,
    depth: f32,
    predelay: usize,
    diffuse: [usize; 4],
    wobble: [usize; 2],
    cross: [usize; 2],
    main: [usize; 2],
    scatter: [usize; 2],
    taps: [[usize; 7]; 2],
    chorale: bool,
}

impl Params {
    pub fn new(kind: u8, color: u8) -> Self {
        let n = (kind as usize / 2) - 1;
        let c = color as usize;
        let size = [0.58, 0.78, 0.98, 1.29, 1.29][n];
        let chorus = kind >= 7 && kind & 1 == 1;
        let small = n < 2;
        let damping = match c {
            1 => {
                if n >= 3 {
                    0.8
                } else {
                    0.9
                }
            }
            2 => {
                if n >= 3 {
                    0.25
                } else {
                    0.2
                }
            }
            _ => [0.7, 0.7, 0.6, 0.5, 0.5][n],
        };
        let target = [
            [0.4, 0.6, 0.3],
            [0.7, 1., 0.6],
            [2., 2.9, 1.6],
            [4.5, 5., 4.2],
            [11., 13., 9.],
        ][n][c];
        let gain = 10f64.powf(-3. * 3766.5 * size / (RATE * target)) as f32;
        let output = [
            [1., 1.2, 0.9],
            [1., 1.2, 0.9],
            [0.6, 0.8, 0.5],
            [0.4, 0.5, 0.35],
            [0.35, 0.45, 0.35],
        ][n][c];

        // Short all-passes are spaced in pairs. Fit cumulative travel to
        // avoid accumulating a rounding error in each subsequent section.
        let mut end = 0;
        let diffuse = [109., 252., 529., 918.].map(|t| {
            let at = (size * t) as usize & !1;
            let delta = at - end;
            end = at;
            delta
        });

        let ms = match kind {
            3 => 60.,
            5 | 10 | 11 => 80.,
            8 | 9 => 40.,
            _ => 11.,
        };
        // Timing fit across all five sizes. Quantize the path, then take
        // differences between reflection locations. Long lines advance
        // in groups of four. The two sides are staggered by half a group.
        let time = |t: f64, adjust: f64| (RATE * ms * 0.001 + t * size + adjust) as usize & !3;
        let lag = 4. - 0.0008 * RATE;
        let point = |t| time(t, lag);
        let predelay = time(81., 0.);
        let first = [point(754.5), point(819.5)];
        let second = [point(3506.5), point(3351.5)];
        let third = point(5807.5);
        let stagger = |d: usize, ch: usize| if ch == 0 { d - 2 } else { d + 2 };
        let return_time = [point(10732.5), time(11034.25, -0.0008 * RATE)];
        let cross = std::array::from_fn(|ch| stagger(return_time[ch] - third, ch));
        let main = std::array::from_fn(|ch| second[ch] - first[ch]);
        let scatter = second.map(|x| third - x);
        let wobble = first.map(|x| {
            let correction = if chorus && c != 0 { 104 } else { 0 };
            x - predelay - 4 - correction
        });
        // Three stereo pairs of taps and an extra cross return. The
        // first one per side is the dominant early reflection.
        let locations = [
            [
                time(898., 80.),
                point(2671.),
                point(3967.55),
                point(5388.8),
                point(7124.),
                point(8073.44),
                point(9863.),
            ],
            [
                point(832.2),
                time(2897., -28.),
                point(4484.5),
                point(5451.5),
                point(6428.),
                point(7991.),
                point(9671.),
            ],
        ];
        let taps = std::array::from_fn(|ch| {
            let other = 1 - ch;
            let a = locations[ch];
            [
                stagger(a[0] - first[other], ch),
                a[1] - first[ch],
                stagger(a[2] - second[other], ch),
                a[3] - second[ch],
                stagger(a[4] - third, ch),
                a[5] - third,
                stagger(a[6] - third, ch),
            ]
        });
        Self {
            bandwidth: 0.7 * (1. - damping),
            damping,
            decay: gain,
            first: if small { 0.035 } else { 0.63 },
            last: if n == 0 && c == 2 { -0.422597 } else { -0.48 },
            early: output / gain,
            late: 0.8 * output * gain,
            step: ((1u64 << 32) as f64 / RATE).round() as u32 * if chorus { 2 } else { 1 },
            depth: (RATE * if chorus { 0.0032 } else { 0.0008 }) as f32,
            predelay,
            diffuse,
            wobble,
            cross,
            main,
            scatter,
            taps,
            chorale: chorus,
        }
    }
}

pub(super) struct Plate {
    send: Echo,
    input: Frame,
    damped: Frame,
    diffuser: [Echo; 4],
    moving: Echo,
    main: Echo,
    scatter: Echo,
    back: Echo,
    phase: [u32; 2],
    tick: usize,
}

impl Plate {
    pub fn new() -> Self {
        Self {
            send: Echo::new(4096),
            input: SILENCE,
            damped: SILENCE,
            diffuser: std::array::from_fn(|_| Echo::new(512)),
            moving: Echo::new(2048),
            main: Echo::new(4096),
            scatter: Echo::new(4096),
            back: Echo::new(8192),
            phase: [0; 2],
            tick: 0,
        }
    }
    pub fn reset(&mut self) {
        self.send.reset();
        self.input = SILENCE;
        self.damped = SILENCE;
        for line in &mut self.diffuser {
            line.reset();
        }
        self.moving.reset();
        self.main.reset();
        self.scatter.reset();
        self.back.reset();
        self.tick = 0;
        self.phase = [0; 2];
    }

    pub(super) fn clock(&mut self, p: &Params, advance: usize) {
        if self.tick == 0 {
            // Half the converter delay occurs at the input, half at
            // the output. The tank runs ahead by the output half only.
            let lead = p.step.wrapping_mul((advance / 4) as u32);
            self.phase[0] = lead.wrapping_sub(p.step);
            self.phase[1] = lead.wrapping_add(if p.chorale { 1 << 31 } else { 0 });
        }
        if self.tick & 1 == 0 {
            for phase in &mut self.phase {
                *phase = phase.wrapping_add(p.step);
            }
        }
        self.tick = self.tick.wrapping_add(1);
    }

    pub fn tick(&mut self, p: &Params, frame: Frame, advance: usize) -> Frame {
        for ch in 0..2 {
            self.input[ch] += p.bandwidth * (frame[ch] - self.input[ch]);
            if self.input[ch].abs() < 1e-24 {
                self.input[ch] = 0.;
            }
        }
        let mut x = self.send.get(p.predelay + 2 - advance);
        self.send.put(self.input.map(stored));
        for (i, g) in [-p.first, p.first, -p.first, 0.62].into_iter().enumerate() {
            let line = &mut self.diffuser[i];
            let past = line.get(p.diffuse[i]);
            let mut store = SILENCE;
            for ch in 0..2 {
                store[ch] = x[ch] + g * past[ch];
                x[ch] = past[ch] - g * store[ch];
            }
            line.put(store);
        }
        self.clock(p, advance);
        let mut moving = SILENCE;
        let mut main = SILENCE;
        let mut scatter = SILENCE;
        let mut wet = SILENCE;
        for ch in 0..2 {
            let other = 1 - ch;
            let u = x[ch] + p.decay * p.decay * self.back.get(p.cross[ch])[other];
            let motion = p.depth * (self.phase[ch] as i32 as f32).abs() / 2147483648.;
            let d = p.wobble[ch] + motion as usize;
            let a = self.moving.get(d)[ch];
            let m = a + motion.fract() * (self.moving.get(d + 1)[ch] - a);
            let drive = u + 0.62 * m;
            moving[ch] = stored(drive);
            main[ch] = stored(m - 0.62 * drive);
            let t = self.scatter.get(p.scatter[ch])[ch];
            let v = self.main.get(p.main[ch])[ch] + p.last * t;
            scatter[ch] = stored(v);
            self.damped[ch] =
                (1. - p.damping) * p.decay * (t - p.last * v) + p.damping * self.damped[ch];
            if self.damped[ch].abs() < 1e-24 {
                self.damped[ch] = 0.;
            }
            let [a, b, c, d, e, f, g] = p.taps[ch];
            let tail = -self.main.get(b)[ch] + self.scatter.get(c)[other] + self.scatter.get(d)[ch]
                - self.back.get(e)[other]
                - self.back.get(f)[ch]
                + self.back.get(g)[other];
            wet[ch] = p.early * self.main.get(a)[other] + p.late * tail;
        }
        self.moving.put(moving);
        self.main.put(main);
        self.scatter.put(scatter);
        self.back.put(self.damped.map(stored));
        wet
    }
}
