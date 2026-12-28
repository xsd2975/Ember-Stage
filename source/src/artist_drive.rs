//! Amp without a speaker model. The curves are compact polynomial fits.
//! See Drive-calibration.md for signal levels and comparison to the FX routine.
const BUS: f32 = 1.66;
const CLOCK: f32 = 43402.344;

#[derive(Default)]
pub(super) struct Drive {
    mean: [f32; 2],
    position: Option<f32>,
}

#[derive(Clone, Copy)]
pub(super) struct Gains {
    pub(super) pre: f32,
    pub(super) post: f32,
    pub(super) mix: f32,
}

pub(super) struct Params {
    target: f32,
    step: f32,
    dc: f32,
    settled: Gains,
}

impl Params {
    pub fn new(target: f32, sr: f32, synth: bool) -> Self {
        let rate = CLOCK / sr;
        Self {
            target,
            step: 1. - 0.9771_f32.powf(0.5 * rate),
            dc: 1. - (1. - 0.00036185_f64).powf(rate as f64 * if synth { 2. } else { 1. }) as f32,
            settled: gains(target),
        }
    }
}

fn polynomial<const N: usize>(x: f32, coeff: [f32; N]) -> f32 {
    coeff.into_iter().rev().fold(0., |y, c| y * x + c)
}

// Fit the input gain and the six regions of the output compensation separately.
// Interpolate across bends at adjacent index positions during a knob movement.
fn knot(i: f32) -> (f32, f32) {
    let a = polynomial(
        i / 63.5 - 1.,
        [
            9.445267, 25.396963, 29.19725, 17.90198, 6.174217, 1.13568, 0.0870333,
        ],
    );
    let b = match i as u8 {
        0..=15 => polynomial(
            (i - 7.5) / 7.5,
            [0.09734313, -0.03160949, -0.00269781, 0.00023917],
        ),
        16..=28 => polynomial(
            (i - 22.) / 6.,
            [0.04896215, -0.01260038, -0.00035611, 0.00003558],
        ),
        29 => 0.034496,
        30..=46 => polynomial(
            (i - 38.) / 8.,
            [0.0256448, -0.0080223, -0.00011801, 0.0000208],
        ),
        47..=80 => polynomial(
            (i - 63.5) / 16.5,
            [0.01122709, -0.00553277, -0.00004475, 0.00001168],
        ),
        81..=115 => polynomial(
            (i - 98.) / 17.,
            [0.00457082, -0.00098401, -0.00000168, 0.00000029],
        ),
        116 => 0.0035275,
        _ => 0.00339303 - (i - 122.) * 0.000019355,
    };
    (a, b)
}

pub(super) fn gains(d: f32) -> Gains {
    let pos = (128. * d).min(127.);
    let i = pos.floor();
    let t = pos - i;
    let (a, b) = knot(i);
    let (c, e) = knot((i + 1.).min(127.));
    Gains {
        pre: BUS * (a + t * (c - a)),
        post: (8. + 16. * d) * (b + t * (e - b)) / BUS,
        mix: (20. * d).min(1.),
    }
}

// Each polynomial covers a half-unit interval, evaluated on [-1, 1].
// Build once at compile time. Anchor exact zero to avoid a tail in silence.
const fn transfer() -> [f32; 1025] {
    let curves: [[f64; 11]; 4] = [
        [
            -0.952964886,
            0.088554806,
            0.078345243,
            0.028250626,
            -0.009067645,
            -0.005453939,
            -0.002632634,
            0.005872283,
            -0.000541078,
            -0.002742352,
            0.001342213,
        ],
        [
            -0.424255166,
            0.407659721,
            0.050195557,
            -0.017456857,
            -0.013367629,
            -0.005875249,
            0.002133791,
            0.001286874,
            -0.000239197,
            -0.000095386,
            0.000013551,
        ],
        [
            0.258203404,
            0.109622176,
            -0.132180059,
            0.046472791,
            0.0238754,
            -0.010957857,
            -0.00390944,
            0.001314122,
            0.00038341,
            -0.000093427,
            -0.000014919,
        ],
        [
            0.311584672,
            0.005021125,
            -0.02292525,
            0.020776862,
            0.04356136,
            -0.00049323,
            -0.025544849,
            -0.014869401,
            -0.004138108,
            -0.000543264,
            0.000070304,
        ],
    ];
    let mut table = [0.; 1025];
    let mut i = 0;
    while i <= 1024 {
        let segment = if i == 1024 { 3 } else { i / 256 };
        let u = (i - segment * 256) as f64 / 128. - 1.;
        let mut y = 0.;
        let mut j = 11;
        while j > 0 {
            j -= 1;
            y = y * u + curves[segment][j];
        }
        table[i] = y as f32;
        i += 1;
    }
    table[512] = 0.;
    table
}
static CURVE: [f32; 1025] = transfer();

pub(super) fn shape(input: f32) -> f32 {
    let t = input.clamp(-1., 1.) * 512.;
    let i = (t.floor() as i32 + 512).clamp(0, 1023) as usize;
    CURVE[i] + (CURVE[i + 1] - CURVE[i]) * (t - (i as f32 - 512.))
}

impl Drive {
    pub fn tick(&mut self, p: &Params, frame: &mut [f32; 2]) {
        let d = self.position.get_or_insert(p.target);
        let g = if (*d - p.target).abs() < 0.00001 {
            *d = p.target;
            p.settled
        } else {
            *d += (p.target - *d) * p.step;
            gains(*d)
        };
        for (x, mean) in frame.iter_mut().zip(&mut self.mean) {
            let ac = *x - *mean;
            *mean += p.dc * ac;
            if g.mix > 0. {
                let shaped = shape(g.pre * ac);
                *x += g.mix * (g.post * shaped - *x);
            }
        }
    }
}
