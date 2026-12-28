//! Stereo reverbs. Keep the network at its calibrated rate on every host.
//! The dry path never enters the sample-rate converter.
#[path = "artist_plate.rs"]
mod plate;
#[path = "artist_spring.rs"]
mod spring;
use std::sync::OnceLock;

type Frame = [f32; 2];
const RATE: f64 = 43402.34375;
const SILENCE: Frame = [0.; 2];

struct Echo {
    data: Vec<Frame>,
    at: usize,
}

impl Echo {
    fn new(size: usize) -> Self {
        debug_assert!(size.is_power_of_two());
        Self {
            data: vec![SILENCE; size],
            at: 0,
        }
    }
    fn reset(&mut self) {
        self.data.fill(SILENCE);
        self.at = 0;
    }
    fn put(&mut self, frame: Frame) {
        self.data[self.at] = frame;
        self.at = (self.at + 1) & (self.data.len() - 1);
    }
    fn get(&self, n: usize) -> Frame {
        self.data[self.at.wrapping_sub(n) & (self.data.len() - 1)]
    }
}

struct Biquad([f32; 5]);
impl Biquad {
    fn step(&self, state: &mut Frame, x: f32) -> f32 {
        let [b0, b1, b2, g1, g2] = self.0;
        let y = state[0] + b0 * x;
        *state = [state[1] + b1 * x + g1 * y, b2 * x + g2 * y];
        if y.abs() < 1e-24 && state[0].abs() < 1e-24 && state[1].abs() < 1e-24 {
            *state = SILENCE;
            return 0.;
        }
        y
    }
}

#[derive(Default)]
struct Butterworth([[Frame; 3]; 2]);
impl Butterworth {
    fn step(&mut self, mut x: Frame) -> Frame {
        // Three identical 2nd-order stages at a quarter of the bus rate.
        const B: f32 = 1. - std::f32::consts::FRAC_1_SQRT_2;
        const F: Biquad = Biquad([B, 2. * B, B, 0., -2. * B * B]);
        for ch in 0..2 {
            for state in &mut self.0[ch] {
                x[ch] = F.step(state, x[ch]);
            }
        }
        x
    }
}

// Windowed sinc evaluated at the lower of the two Nyquist rates. The
// lookup is shared and built before processing starts.
const WINGS: usize = 16;
const PHASES: usize = 512;
fn kernel() -> &'static [f32] {
    static TABLE: OnceLock<Vec<f32>> = OnceLock::new();
    TABLE.get_or_init(|| {
        (0..=WINGS * PHASES + 2)
            .map(|i| {
                if i == 0 {
                    return 1.;
                }
                let a = std::f64::consts::PI * i as f64 / PHASES as f64;
                let w = a / WINGS as f64;
                (a.sin() / a * (0.42 + 0.5 * w.cos() + 0.08 * (2. * w).cos())) as f32
            })
            .collect()
    })
}

struct Converter {
    gap: f64,
    host: Echo,
    bus: Echo,
    kernel: &'static [f32],
}

impl Converter {
    fn new() -> Self {
        Self {
            gap: 0.,
            host: Echo::new(512),
            bus: Echo::new(512),
            kernel: kernel(),
        }
    }
    fn reset(&mut self) {
        self.gap = 0.;
        self.host.reset();
        self.bus.reset();
    }
    fn read(&self, ring: &Echo, lag: f64, scale: f64) -> Frame {
        let width = WINGS as f64 / scale;
        let lo = (lag - width).ceil().max(1.) as usize;
        let hi = (lag + width).floor() as usize;
        let mut sum = [0.; 2];
        let mut norm = 0.;
        for d in lo..=hi {
            let x = (d as f64 - lag).abs() * scale * PHASES as f64;
            let i = x as usize;
            let a = self.kernel[i];
            let k = a + (self.kernel[i + 1] - a) * (x - i as f64) as f32;
            let sample = ring.get(d);
            norm += k;
            sum[0] += k * sample[0];
            sum[1] += k * sample[1];
        }
        sum.map(|v| v / norm)
    }
}

enum Model {
    Spring(spring::Params),
    Plate(plate::Params),
}

pub(super) struct RoomParams {
    kind: u8,
    model: Model,
    host: f64,
    synth: bool,
    ratio: f64,
    lead: usize,
    control_step: f64,
}

impl RoomParams {
    pub fn new(sr: f32, selector: u8, color: u8) -> Self {
        let host = sr.clamp(8000., 384000.) as f64;
        let kind = selector.min(11);
        let model = if kind < 2 {
            Model::Spring(spring::Params::new(kind, color.min(2)))
        } else {
            Model::Plate(plate::Params::new(kind, color.min(2)))
        };
        Self {
            model,
            kind,
            host,
            synth: false,
            ratio: 1.,
            lead: 0,
            control_step: RATE / (2. * host),
        }
        .for_bus(false)
    }
    pub fn for_bus(mut self, synth: bool) -> Self {
        self.synth = synth;
        self.ratio = RATE * if synth { 2. } else { 1. } / self.host;
        self.lead = if self.ratio == 1. {
            0
        } else {
            // Align each half of the lookahead to a network pair so
            // Chorale's modulation stays on the correct pair boundary.
            2 * ((WINGS as f64 * (RATE / self.host).max(1.)).ceil() as usize + 3)
                .next_multiple_of(2)
        };
        self
    }
}

struct Network {
    spring: spring::Spring,
    plate: plate::Plate,
    filter: [Butterworth; 2],
    hold: Frame,
    odd: bool,
}
impl Network {
    fn silent_clock(&mut self, p: &RoomParams) {
        if !self.odd {
            match &p.model {
                Model::Plate(s) => self.plate.clock(s, p.lead),
                Model::Spring(_) => self.spring.silent_clock(),
            }
        }
        self.odd ^= p.synth;
    }
    fn reset(&mut self) {
        self.spring.reset();
        self.plate.reset();
        self.filter = Default::default();
        self.hold = SILENCE;
        self.odd = false;
    }
    fn sample(&mut self, p: &RoomParams, x: Frame) -> Frame {
        let input = if p.synth { self.filter[0].step(x) } else { x };
        if !self.odd {
            self.hold = match &p.model {
                Model::Spring(s) => self.spring.tick(s, input, p.lead),
                Model::Plate(s) => self.plate.tick(s, input, p.lead),
            };
        }
        if p.synth {
            self.odd = !self.odd;
            self.filter[1].step(self.hold)
        } else {
            self.hold
        }
    }
}

pub(super) struct Room {
    excited: bool,
    engine: Network,
    clock: Converter,
    current: Option<(u8, bool, f64)>,
    mix: Option<Frame>,
    control: f64,
}

fn levels(amount: f32) -> Frame {
    let x = amount.clamp(0., 1.) * (127. / 128.);
    let send = if amount >= 1. { 1. } else { x * x * (2. - x) };
    [(1. - send * send).sqrt(), send]
}

impl Room {
    pub fn new() -> Self {
        Self {
            excited: false,
            engine: Network {
                spring: spring::Spring::new(),
                plate: plate::Plate::new(),
                filter: Default::default(),
                hold: SILENCE,
                odd: false,
            },
            clock: Converter::new(),
            current: None,
            mix: None,
            control: 0.,
        }
    }
    pub fn reset(&mut self) {
        self.excited = false;
        self.engine.reset();
        self.clock.reset();
        self.current = None;
        self.mix = None;
        self.control = 0.;
    }
    pub fn tick(&mut self, p: &RoomParams, frame: &mut Frame, amount: f32) {
        let id = (p.kind, p.synth, p.host);
        if self.current != Some(id) {
            if self.current.is_some() {
                self.reset();
            }
            self.current = Some(id);
        }
        let target = levels(amount);
        let mix = self.mix.get_or_insert(target);
        // The wet amount is a return level. Both levels follow one pole
        // per pair of network frames, even when the bus runs at 2x.
        while self.control <= 0. {
            for c in 0..2 {
                mix[c] += 0.00865 * (target[c] - mix[c]);
                if mix[c].abs() < 1e-24 {
                    mix[c] = 0.;
                }
            }
            self.control += 1.;
        }
        self.control -= p.control_step;
        // Only a pristine tank can skip the sinc filters and feedback.
        // A zero input after a note can still have a long, modulated tail.
        if !self.excited && *frame == SILENCE {
            if p.lead == 0 {
                self.engine.silent_clock(p);
            } else {
                while self.clock.gap <= 0. {
                    self.engine.silent_clock(p);
                    self.clock.gap += 1. / p.ratio;
                }
                self.clock.gap -= 1.;
            }
            return;
        }
        self.excited = true;
        let wet = if p.lead == 0 {
            self.engine.sample(p, *frame)
        } else {
            let c = &mut self.clock;
            c.host.put(*frame);
            let pad = (p.lead / 2) as f64 * if p.synth { 2. } else { 1. };
            let step = 1. / p.ratio;
            // Delays are distances from the next free slot.
            while c.gap <= 0. {
                let z = c.read(&c.host, 1. + pad * step - c.gap, p.ratio.min(1.));
                c.bus.put(self.engine.sample(p, z));
                c.gap += step;
            }
            let y = c.read(&c.bus, pad + c.gap * p.ratio, step.min(1.));
            c.gap -= 1.;
            y
        };
        for ch in 0..2 {
            frame[ch] = mix[0] * frame[ch] + mix[1] * wet[ch];
        }
    }
}

#[test]
#[ignore = "compares local FX2 captures, see Reverb-calibration.md"]
fn room_responses() {
    let dir = std::path::PathBuf::from(
        std::env::var("EMBER_LLE").unwrap_or_else(|_| ".".to_string()),
    )
    .join("target/reverb_lab");
    let tag = std::env::var("EMBER_ROOM_TAG").unwrap_or_else(|_| "dsp".to_string());
    let subset = std::env::var("EMBER_ROOM_SUBSET").unwrap_or_default();
    let mut room = Room::new();
    let rows = std::fs::read_to_string(dir.join("jobs.txt")).unwrap()
        + &std::fs::read_to_string(dir.join("hosts.txt")).unwrap();
    for row in rows.lines() {
        let fields: Vec<_> = row.split_whitespace().collect();
        let [name, kind, color, amount, bus, frames, source] = fields[..7] else {
            panic!("{row}")
        };
        if !name.starts_with(&subset) {
            continue;
        }
        let rate = fields
            .get(7)
            .map(|s| s.parse().unwrap())
            .unwrap_or_else(|| 43402.34375 * bus.parse::<f32>().unwrap());
        let p = RoomParams::new(rate, kind.parse().unwrap(), color.parse().unwrap())
            .for_bus(bus == "2");
        let wet = amount.parse::<f32>().unwrap() / 127.;
        let mut input = std::fs::read(dir.join(source)).unwrap();
        input.resize(8 * frames.parse::<usize>().unwrap(), 0);
        let mut render = Vec::with_capacity(input.len());
        room.reset();
        for (i, pair) in input.chunks_exact(8).enumerate() {
            let mut x = [
                f32::from_le_bytes(pair[..4].try_into().unwrap()),
                f32::from_le_bytes(pair[4..].try_into().unwrap()),
            ];
            let amount = if source == "step.in" && (8192..16384).contains(&i) {
                1.
            } else {
                wet
            };
            room.tick(&p, &mut x, amount);
            for v in x {
                assert!(v.is_finite(), "{name}");
                render.extend(v.to_le_bytes());
            }
        }
        if fields.len() == 7 {
            let reference = std::fs::read(dir.join(format!("{name}.ref"))).unwrap();
            assert_eq!(render.len(), reference.len());
            let (mut signal, mut error) = (0., 0.);
            for (r, z) in reference.chunks_exact(4).zip(render.chunks_exact(4)) {
                let expected = f32::from_le_bytes(r.try_into().unwrap()) as f64;
                let actual = f32::from_le_bytes(z.try_into().unwrap()) as f64;
                signal += expected * expected;
                error += (expected - actual).powi(2);
            }
            let tolerance = match (kind.parse::<u8>().unwrap(), source) {
                (0..=1, _) => 1e-7,
                (_, "mid.in") if bus == "1" => 1e-4,
                _ => 1e-6,
            };
            assert!(
                error <= tolerance * signal,
                "{name}: {error} versus {signal}"
            );
        }
        std::fs::write(dir.join(format!("{name}.{tag}")), render).unwrap();
    }
}

#[test]
fn wet_onsets_and_channel_routing() {
    let mut room = Room::new();
    // First absolute amplitude above 1e-6, OS 1.66, normal colour.
    let onsets = [
        [2705, 2705],
        [2677, 2677],
        [742, 634],
        [2866, 2762],
        [796, 688],
        [3788, 3680],
        [744, 636],
        [744, 636],
        [2052, 1944],
        [2052, 1944],
        [3788, 3680],
        [3788, 3680],
    ];
    for (kind, expected) in onsets.into_iter().enumerate() {
        let p = RoomParams::new(RATE as f32, kind as u8, 0);
        for impulse in [[1., 1.], [1., 0.], [0., 1.], [1., -1.]] {
            room.reset();
            let mut first = [usize::MAX; 2];
            for i in 0..8000 {
                let mut x = if i == 0 { impulse } else { SILENCE };
                room.tick(&p, &mut x, 1.);
                for ch in 0..2 {
                    if x[ch].abs() > 1e-6 {
                        first[ch] = first[ch].min(i);
                    }
                }
            }
            if impulse == [1., 1.] {
                assert_eq!(first, expected, "{kind}");
            } else if kind < 2 && impulse == [1., -1.] {
                assert_eq!(first, [usize::MAX; 2]);
            } else if kind >= 2 && impulse[1] == 0. {
                assert_eq!(first[1], expected[1]);
                assert!(first[1] < first[0]);
            } else if kind >= 2 && impulse[0] == 0. {
                assert_eq!(first[0], expected[0]);
                assert!(first[0] < first[1]);
            }
        }
    }
}

#[test]
fn wet_amount_tracks_pairs_and_muting_preserves_the_tank() {
    let mut room = Room::new();
    assert_eq!(levels(0.), [1., 0.]);
    assert_eq!(levels(64. / 127.)[1], 0.375);
    assert_eq!(levels(1.), [0., 1.]);
    for n in 0..128 {
        let [a, b] = levels(n as f32 / 127.);
        assert!((a * a + b * b - 1.).abs() < 2e-7);
    }
    for synth in [false, true] {
        let rate = if synth { 2 } else { 1 };
        let p = RoomParams::new(RATE as f32 * rate as f32, 2, 0).for_bus(synth);
        room.reset();
        let mut energy = 0.;
        for i in 0..2000 * rate {
            let mut x = if i == 0 { [0.7, -0.6] } else { SILENCE };
            let dry = x;
            let mute = i < 128 * rate;
            room.tick(&p, &mut x, if mute { 0. } else { 1. });
            if mute {
                assert_eq!(dry, x);
            }
            if (128 * rate..130 * rate).contains(&i) {
                let [dry, wet] = room.mix.unwrap();
                assert_eq!(wet, 0.00865);
                assert!((dry - 0.99135).abs() < 1e-7);
            }
            energy += x[0] * x[0] + x[1] * x[1];
        }
        assert!(energy > 0.01);
    }
}

#[test]
fn host_clock_is_bounded_and_reset_keeps_dry_signal_immediate() {
    let mut room = Room::new();
    for sr in [8000., 44100., 48000., 96000., 192000., 384000.] {
        for synth in [false, true] {
            for kind in [0, 1, 7, 11] {
                let p = RoomParams::new(sr, kind, 2).for_bus(synth);
                room.reset();
                let mut first = None;
                let mut energy = 0.;
                for i in 0..(sr * 0.14) as usize {
                    let mut x = if i == 0 { [1., 0.] } else { SILENCE };
                    room.tick(&p, &mut x, 1.);
                    assert!(x.iter().all(|v| v.is_finite() && v.abs() < 1.));
                    if x[0].abs().max(x[1].abs()) > 1e-6 {
                        first.get_or_insert(i as f32 / sr);
                    }
                    energy += x[0] * x[0] + x[1] * x[1];
                }
                assert!(energy > 1e-9, "{sr} {kind}");
                let onset = match kind {
                    // The initial high-frequency chirp is above a 4 kHz
                    // Nyquist limit, leaving a slower audible onset.
                    0 | 1 if sr == 8000. => 0.067,
                    0 | 1 => 0.062,
                    7 => 0.01465,
                    _ => 0.0848,
                };
                assert!(
                    (first.unwrap() - onset).abs() < 0.004,
                    "{sr} {kind} {first:?}"
                );
                room.reset();
                let mut y = [0.2, -0.4];
                room.tick(&p, &mut y, 0.);
                assert_eq!(y, [0.2, -0.4]);
            }
        }
    }
}

#[test]
fn first_attack_after_silence_keeps_chorale_phase_and_wet_ramp() {
    for synth in [false, true] {
        for (sr, kind) in [(44100., 0), (48000., 11), (RATE as f32, 9)] {
            let p = RoomParams::new(sr, kind, 0).for_bus(synth);
            let mut fast = Room::new();
            let mut reference = Room::new();
            reference.excited = true;
            for i in 0..24000 {
                let mut x = if i == 1079 { [1., -0.25] } else { SILENCE };
                let mut y = x;
                let amount = if i < 1000 { 0.1 } else { 0.95 };
                fast.tick(&p, &mut x, amount);
                reference.tick(&p, &mut y, amount);
                assert_eq!(x, y, "{synth} {sr} {kind} {i}");
            }
        }
    }
}

#[test]
fn stereo_decay() {
    let mut room = Room::new();
    for model in 0..12 {
        room.reset();
        let p = RoomParams::new(48000., model, 0);
        let mut early = 0.;
        let mut late = 0.;
        for i in 0..144000 {
            let mut x = if i == 0 { [1.; 2] } else { [0.; 2] };
            room.tick(&p, &mut x, 1.);
            assert!(x.iter().all(|v| v.is_finite() && v.abs() <= 1.));
            if i < 24000 {
                early += (x[0] - x[1]).powi(2)
            } else if i >= 120000 {
                late += x[0] * x[0] + x[1] * x[1]
            }
        }
        // A 48 kHz impulse has slightly less energy at the tank rate.
        // Check the channel difference in the first half-second and the
        // total energy from 2.5 to 3 s separately. Cathedral is still
        // clearly audible there, while Booth and Room should be silent.
        let expected = [
            0.00139, 0.03336, 1.362, 1.364, 0.998, 1.006, 0.403, 0.402, 0.253, 0.255, 0.223, 0.218,
        ][model as usize];
        assert!((0.7..1.1).contains(&(early / expected)), "{model}: {early}");
        let tail = match model {
            0 => 2e-7..2e-6,
            1 => 8e-5..2e-4,
            2..=7 => 0.0..1e-8,
            8..=9 => 2e-5..8e-5,
            _ => 0.0025..0.0055,
        };
        assert!(tail.contains(&late), "{model}: {late}");
    }
}
