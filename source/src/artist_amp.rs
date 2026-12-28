//! Three-band EQ, speaker voicings and four-pole amp filters.
use super::*;
#[path = "artist_drive.rs"]
mod drive;
#[path = "artist_eq.rs"]
mod eq;
#[path = "artist_lp24.rs"]
mod lp24;
#[path = "artist_preamp.rs"]
mod preamp;

// Trapezoidal state variable sections permit a sweeping mid or cutoff without
// accumulating the large pole-history jumps of direct-form coefficient swaps.
#[derive(Clone, Copy, Default)]
pub(super) struct State {
    low: f32,
    band: f32,
}

#[derive(Clone, Copy)]
pub(super) struct Section {
    g: f32,
    k: f32,
    norm: f32,
}
impl Section {
    pub fn new(sr: f32, hz: f32, k: f32) -> Self {
        let g = (0.5 * TAU * (hz / sr).clamp(0.00001, 0.46)).tan();
        Self {
            g,
            k,
            norm: 1. / (1. + g * (g + k)),
        }
    }
    pub fn split(&self, mem: &mut State, x: f32) -> [f32; 3] {
        let b = (mem.band + self.g * (x - mem.low)) * self.norm;
        let l = mem.low + self.g * b;
        mem.band = 2. * b - mem.band;
        mem.low = l + self.g * b;
        [l, self.k * b, x - l - self.k * b]
    }
}

#[derive(Default)]
pub(super) struct Amp {
    lp24: [lp24::State; 2],
    eq: eq::State,
    cabinet: [[State; 4]; 2],
    prev: [f32; 2],
    clean: drive::Drive,
    pre: preamp::State,
}

pub(super) struct Params {
    filter: Option<lp24::Filter>,
    kind: u8,
    eq: eq::Params,
    cab: [Section; 4],
    peaks: [f32; 2],
    trim: f32,
    drive: f32,
    mix: f32,
    clean: Option<drive::Params>,
    pre: Option<preamp::Params>,
}

fn gain(x: f32) -> f32 {
    10f32.powf(x / 20.)
}
fn db(n: u8) -> f32 {
    signed(n, 7).clamp(-60, 60) as f32 * 0.25
}

impl Params {
    pub fn new(f: &ns4::FxChain, freq: f32, drive: f32, sr: f32, synth: bool) -> Self {
        let kind = raw(f.amp_sim_eq_mode);
        let mid = db(raw(f.amp_sim_eq_mid));
        let filter = matches!(kind, 8 | 9);
        let eq = eq::Params::new(
            sr,
            db(raw(f.amp_sim_eq_bass)),
            if filter { 0. } else { mid },
            db(raw(f.amp_sim_eq_treb)),
            freq,
            synth,
        );
        // Two broad parametric bands (Hz, 1/Q, dB) between the roll-offs.
        // Fitted to the synth-bus saw harmonics at drive 64. The other
        // units run a lower-gain speaker path at the base DSP frame rate.
        let (hp, lp, a, b, trim) = match kind {
            1 => (85., 5400., (870., 2., -20.), (3170., 0.58, 6.), 7.7),
            2 => (85., 4500., (700., 2., -17.), (2980., 0.63, 7.), 10.7),
            3 => (75., 3920., (1780., 2., -24.), (3680., 0.30, 16.), -0.3),
            4 => (75., 6830., (595., 0.52, -24.), (3310., 0.23, 10.5), -2.),
            5 => (315., 7290., (2130., 0.40, 9.5), (2000., 2., -5.4), 5.6),
            6 => (260., 2610., (650., 0.25, 13.7), (2100., 0.23, -10.), -1.45),
            _ => (0., 0., (0., 1., 0.), (0., 1., 0.), 0.),
        };
        let cab = [
            Section::new(sr, hp, 1.4),
            Section::new(sr, a.0, a.1),
            Section::new(sr, b.0, b.1),
            Section::new(sr, lp, 1.32),
        ];
        Self {
            filter: filter.then(|| lp24::Filter::new(sr, freq, mid, kind == 9, synth)),
            kind,
            eq,
            cab,
            peaks: [gain(a.2) - 1., gain(b.2) - 1.],
            trim: gain(trim - if synth { 0. } else { 6. }),
            drive: 1. + 17. * drive * drive,
            mix: (drive * 20.).min(1.),
            pre: matches!(kind, 1..=6).then(|| preamp::Params::new(sr, kind, drive, synth)),
            clean: (filter || kind == 0).then(|| drive::Params::new(drive, sr, synth)),
        }
    }
}

impl Amp {
    pub fn silent_preamp(&mut self, p: &Params) {
        self.eq.advance(&p.eq);
        if let Some(pre) = &p.pre {
            self.pre.advance(pre);
        }
    }
    pub fn preamp(&mut self, p: &Params, x: &mut [f32; 2]) -> Option<[f32; 2]> {
        self.eq.tick(&p.eq, x);
        self.pre.tick_pair(p.pre.as_ref()?, x)
    }

    pub fn tick(&mut self, p: &Params, x: &mut [f32; 2]) {
        self.eq.tick(&p.eq, x);
        for (c, sample) in x.iter_mut().enumerate() {
            let mut v = *sample;
            let mem = &mut self.cabinet[c];
            if let Some(f) = &p.filter {
                v = f.tick(&mut self.lp24[c], v);
            }
            if p.mix > 0. && matches!(p.kind, 1..=6) {
                // Midpoint oversampling of the saturator, followed by a two-point average.
                let shaped = |x: f32| (p.drive * x).tanh();
                let y = 0.5 * (shaped((v + self.prev[c]) * 0.5) + shaped(v));
                self.prev[c] = v;
                v += p.mix * (y / (1. + 0.34 * (p.drive - 1.)) - v);
            }
            if matches!(p.kind, 1..=6) {
                v = p.cab[0].split(&mut mem[0], v)[2];
                v += p.peaks[0] * p.cab[1].split(&mut mem[1], v)[1];
                v += p.peaks[1] * p.cab[2].split(&mut mem[2], v)[1];
                v = p.trim * p.cab[3].split(&mut mem[3], v)[0];
            }
            *sample = v;
        }
        if let Some(clean) = &p.clean {
            self.clean.tick(clean, x);
        }
    }
}
