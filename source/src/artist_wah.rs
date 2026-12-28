// The automatic pair has independent envelope detectors. A quiet channel
// keeps its own cutoff even while a loud transient opens the other side.
#[derive(Default)]
struct WahVoice {
    energy: f32,
    spill: f32,
    envelope: f32,
    sweep: f32,
    low: f32,
    band: f32,
    step: f32,
    damping: f32,
    gain: f32,
    previous: f32,
    delay: f32,
}

impl WahVoice {
    fn detect(&mut self, variation: bool, sensitivity: f32) -> f32 {
        // 2 or 4 input frames per control period. Integrate the fraction of
        // the period covered by each host sample before applying the threshold.
        let level = (2.88 * self.energy).min(1.);
        self.energy = std::mem::take(&mut self.spill);
        let rising = level > self.envelope;
        let pole = match (variation, rising) {
            (false, true) => 0.9931327,
            (false, false) => 0.99963003,
            (true, true) => 0.98743784,
            (true, false) => 0.9995118,
        };
        self.envelope = level + pole * (self.envelope - level);
        let threshold = if variation { 3. / 128. } else { 0. };
        (self.envelope * sensitivity - threshold).clamp(0., 1.)
    }

    fn tune(&mut self, mode: u8, target: f32, synth: bool, sr: f32) {
        self.sweep = (0.99522996 * self.sweep + 0.0047684 * target).min(1.);
        // The three pairs are frequency, damping and band output gain. Each
        // is affine in the smoothed sweep, measured with isolated impulses.
        let (base, span, damping, slope, gain, boost) = match (mode, synth) {
            (6, false) => (0.040, 0.250, 0.1, 0.34, 0.28, 0.8),
            (6, true) => (0.020, 0.1256, 0.1, 0.3426, 0.28, 0.8),
            (7, false) => (0.0024, 0.1546, 0.2384, 0., 0.5006, 0.0954),
            (7, true) => (0.0012, 0.0774, 0.2384, 0.0004, 0.5006, 0.0954),
            (_, false) => (0.070, 0.220, 0.1, 0.34, 0.28, 0.8),
            (_, true) => (0.035, 0.1106, 0.1, 0.3426, 0.28, 0.8),
        };
        let native = MOD1_CLOCK as f32 * if synth { 4. } else { 2. };
        let ratio = (native / sr).clamp(0.125, 4.);
        let f = base + span * self.sweep;
        let d = damping + slope * self.sweep;
        // The discrete section has denominator 1 - (2-f²-df)z⁻¹ + (1-df)z⁻².
        // Expand its two poles to the host interval, retaining the low-frequency
        // gain. The band numerator contributes half a sample of phase advance.
        let df = f * d;
        let delta = (ratio - 1.) * df;
        let angular = f * f - 0.25 * df * df;
        let warp = 1. - 0.25 * delta + (1. - ratio * ratio) * angular / 24.;
        let decay = 1. - 0.5 * delta + delta * (ratio - 2.) * df / 6.;
        self.step = f * ratio * warp;
        self.damping = d * decay / warp;
        self.gain = (gain + boost * self.sweep) * warp;
        self.delay = 0.5 * (1. - 1. / ratio);
    }

    fn process(&mut self, x: f32, dry: f32) -> f32 {
        self.low += self.step * self.band;
        self.band += self.step * (2. * x - self.low - self.damping * self.band);
        let wet = (self.band + self.delay * (self.previous - self.band)) * self.gain;
        self.previous = self.band;
        wet + dry * (x - wet)
    }
}

#[derive(Default)]
struct Wah {
    voices: [WahVoice; 2],
    dry: f32,
    knob: Option<f32>,
    pedal: f32,
    position: f32,
}

impl Wah {
    fn control(
        &mut self,
        mode: u8,
        rate: f32,
        amount: f32,
        phase: f32,
        pedal: f32,
        synth: bool,
        sr: f32,
    ) {
        // With no pedal the PED variation follows RATE. Last changed input
        // wins, including travel back to zero after the first pedal motion.
        if self.knob != Some(rate) {
            self.position = rate;
            self.knob = Some(rate);
        }
        if self.pedal != pedal {
            self.pedal = pedal;
            self.position = pedal;
        }
        let dry = (1. - amount)
            * match mode {
                8 => 127. / 128.,
                9 => 127. / 256.,
                _ => 0.5,
            };
        self.dry = 0.99522996 * self.dry + 0.0047684 * dry;
        let position = if mode == 8 {
            0.5 + 0.5 * (phase * TAU).sin()
        } else {
            self.position * (127. / 128.)
        };
        let sensitivity = 2048. * (rate * (127. / 256.)).powi(2);
        for voice in &mut self.voices {
            let target = if mode < 8 {
                voice.detect(mode == 7, sensitivity)
            } else {
                position * position
            };
            voice.tune(mode, target, synth, sr);
        }
    }

    fn process(&mut self, x: &mut [f32; 2], auto: bool, fraction: f64, step: f64) {
        let now = step.min(1. - fraction);
        for (voice, input) in self.voices.iter_mut().zip(x) {
            if auto {
                let power = *input * *input;
                voice.energy += power * now as f32;
                voice.spill += power * (step - now) as f32;
            }
            *input = voice.process(*input, self.dry);
        }
    }
}
