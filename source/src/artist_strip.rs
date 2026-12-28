//! One job owns a complete stereo strip. Only read-only program and
//! controller inputs are shared. The organ manuals share one strip.
use super::*;

struct Synth<'a> {
    vibrato: &'a mut vibrato::Vibrato,
    lfo: &'a mut lfo::Lfo,
    mono: &'a mut Option<mono::Mono>,
    oscillator: &'a mut Option<voice::Osc>,
    arp: &'a mut arp::Arp,
    pan: f32,
    helper: Option<VoiceWorker>,
}

struct Strip<'a> {
    index: usize,
    program: &'a Program,
    input: &'a MidiInput,
    panel: &'a Panel,
    level_mod: &'a [[f32; 3]; 7],
    cc: [f32; 3],
    grid: (f64, f32),
    tempo: f32,
    sr: f32,
    volume: f32,
    space: f32,
    swell: f32,
    organ_options: u8,
    vib_pedal: bool,
    organs: Option<&'a mut [Option<Box<organ::Organ>>; 2]>,
    bank: Option<&'a mut Engine>,
    synth: Option<Synth<'a>>,
    bus: &'a mut fx::Bus,
    fx: &'a ns4::FxChain,
    dest: usize,
    enabled: bool,
    routed: bool,
    peaks: Option<[f32; 7]>,
    x: &'a mut [f32],
    y: &'a mut [f32],
}

impl Strip<'_> {
    fn run(&mut self) {
        let (x, y) = (&mut *self.x, &mut *self.y);
        let (n, j, sr, volume, space) = (x.len(), self.index, self.sr, self.volume, self.space);
        let (panel, p) = (self.panel, self.program);
        x.fill(0.);
        y.fill(0.);
        let level = |i: usize| {
            modulated(
                panel.levels[UI[i]] as f32 / 127.,
                self.level_mod[i],
                self.cc,
            )
            .powi(2)
        };
        let mut vol = 1.;
        let mut scale = 1.;
        let mut pan = 0.;
        let mut voice = None;
        if j == 0 {
            let organs = self.organs.as_mut().unwrap();
            for i in 0..2 {
                if let Some(o) = &mut organs[i] {
                    let mut args = [0u8; 12];
                    let org = [&p.organ_a, &p.organ_b][i];
                    args[..9].copy_from_slice(&if i == 0 { panel.bars } else { bars(org) });
                    o.options(self.organ_options & (1 << i) != 0, self.swell * self.swell);
                    o.registration(
                        org,
                        raw(p.organ_vib_chorus_type),
                        self.cc,
                        self.input.bend[i] + self.input.fine_semitones * 0.5,
                    );
                    args[11] = 100;
                    // The two manuals add into one shared FX bus. Measure
                    // each contribution without changing the actual sum.
                    if let Some(peaks) = self.peaks.as_mut() {
                        let mut before = [0.; 512];
                        before[..n].copy_from_slice(x);
                        o.render(x, y, sr, &args, volume * level(i));
                        let peak = x
                            .iter()
                            .zip(before.iter())
                            .fold(0_f32, |v, (a, b)| v.max((a - b).abs()));
                        peaks[UI[i]] = peaks[UI[i]].max(peak * 0.177828);
                    } else {
                        o.render(x, y, sr, &args, volume * level(i));
                    }
                }
            }
        } else {
            let i = j + 1;
            vol = level(i);
            let mut pitch;
            let mut vibrato = None;
            let mut modulation = lfo::Block::default();
            if let Some(s) = &mut self.synth {
                let idx = j - 3;
                vibrato = s.vibrato.block(sr, n, self.cc, self.vib_pedal);
                let a = [
                    &p.synth_a_performance,
                    &p.synth_b_performance,
                    &p.synth_c_performance,
                ][idx];
                let v = [&p.synth_a_voice, &p.synth_b_voice, &p.synth_c_voice][idx];
                voice = Some(v);
                pan = s.pan;
                pitch = signed(raw(v.pitch_coarse), 6) as f32
                    + signed(raw(v.pitch_fine), 7) as f32 / 100.
                    + self.input.fine_semitones;
                if self.input.bend[i] != 0. {
                    pitch += [
                        1., 2., 3., 4., 5., 7., 10., 12., 24., 2., 2., 2., 2., 2., 2., 2.,
                    ][raw(a.pitch_stick_range) as usize]
                        * self.input.bend[i]
                }
                s.lfo.align(self.grid.0);
                s.lfo
                    .render(v, self.cc, sr, self.grid.1, n, &mut modulation);
                if let Some(m) = s.mono.as_mut() {
                    m.render(sr, &mut modulation.pitch[..n])
                }
                if let Some(osc) = s.oscillator.as_mut() {
                    // The first poly analog slot is ~0.91 cent sharp.
                    // The dedicated mono/legato slot is at concert pitch.
                    if s.mono.is_some() && raw(v.analog_type_knob_1) == 0 {
                        pitch -= 0.00912;
                    }
                    osc.render(v, x, y, sr, self.cc, pitch, &modulation, vibrato.as_ref());
                    voice = None; // Already filtered per note.
                    scale = volume;
                }
            } else {
                pitch = 2. * self.input.bend[i] + self.input.fine_semitones
            }
            if let Some(e) = self.bank.as_mut() {
                if let Some(player) = &e.sample_player {
                    pitch -= player.fine as f32 / 100.;
                    scale = volume;
                }
                e.pitch_ratio = 2f64.powf(pitch as f64 / 12.);
                let sweep = voice.and_then(|v| filter::Sweep::new(v, sr, self.cc));
                e.render_with_vibrato(
                    x,
                    y,
                    vibrato.as_ref(),
                    sweep,
                    voice.map(|_| (&modulation.pitch[..], &modulation.cutoff[..])),
                    self.synth.as_mut().and_then(|s| s.helper.as_mut()),
                );
            }
        }
        if let Some(s) = &mut self.synth {
            let idx = j - 3;
            let a = [
                &p.synth_a_performance,
                &p.synth_b_performance,
                &p.synth_c_performance,
            ][idx];
            if a.arpeggiator_run_enabled && raw(a.arpeggiator_mode) == 2 {
                s.arp.gate(x, y, sr);
            }
            s.arp.finish(x, y, sr);
        }
        // Match the relative source levels at the final strip. The
        // faders retain their independently measured quadratic response.
        self.bus.scale = scale
            * match j {
                0 => 0.177828,     // Organ -15 dB
                1 | 2 => 0.273842, // Piano -11.25 dB
                _ => 1.,
            };
        self.routed = if j == 0 {
            panel.rotary != 0
        } else {
            p.fx_enabled && self.fx.amp_sim_eq_enabled && raw(self.fx.amp_sim_eq_mode) == 7
        };
        let dest = self.dest;
        self.bus.mono = !self.routed && (2..=5).contains(&dest);
        self.bus.synth = j >= 3;
        if !p.fx_enabled {
            self.bus.dry(x, y, vol, pan, sr);
        } else {
            self.bus.grid = Some(self.grid);
            self.bus.mix(
                self.fx,
                self.cc,
                sr,
                x,
                y,
                vol,
                pan,
                space / 0.16,
                self.tempo,
            );
        }
        if j != 0 {
            if let Some(peaks) = self.peaks.as_mut() {
                let peak = &mut peaks[UI[j + 1]];
                *peak = x.iter().chain(y.iter()).fold(*peak, |v, s| v.max(s.abs()));
            }
        }
    }
}

pub(super) type Audio = [[[f32; 512]; 2]; 6];

use std::ffi::c_void;
type Run = unsafe extern "C" fn(*mut c_void);
type Split = unsafe extern "C" fn(*mut c_void, Run, *mut c_void, Run, *mut c_void);

pub(crate) struct VoiceWorker {
    context: *mut c_void,
    split: Split,
    pub(crate) tail: usize,
}

// SAFETY: the host reserves a distinct helper for each synth. Only its
// strip owns this token and the enclosing dispatch joins that strip.
unsafe impl Send for VoiceWorker {}

impl VoiceWorker {
    #[cfg(test)]
    pub(crate) fn tail_first(tail: usize) -> Self {
        unsafe extern "C" fn split(_: *mut c_void, a: Run, x: *mut c_void, b: Run, y: *mut c_void) {
            unsafe {
                a(x);
                b(y);
            }
        }
        Self {
            context: std::ptr::null_mut(),
            split,
            tail,
        }
    }

    pub(crate) fn join<A: FnMut() + Send, B: FnMut() + Send>(&mut self, mut tail: A, mut head: B) {
        unsafe extern "C" fn call<F: FnMut()>(p: *mut c_void) {
            // SAFETY: the matching closure stays live for the synchronous split.
            unsafe { (&mut *p.cast::<F>())() }
        }
        // SAFETY: split runs each job once, joins both and retains neither.
        unsafe {
            (self.split)(
                self.context,
                call::<A>,
                std::ptr::from_mut(&mut tail).cast(),
                call::<B>,
                std::ptr::from_mut(&mut head).cast(),
            );
        }
    }
}

#[repr(C)]
pub struct Dispatch {
    context: *mut std::ffi::c_void,
    // Synchronously invoke run exactly once per distinct job. No pointers
    // survive this call. Only the caller may touch the array of pointers.
    invoke: unsafe extern "C" fn(
        *mut std::ffi::c_void,
        unsafe extern "C" fn(*mut std::ffi::c_void),
        *const *mut std::ffi::c_void,
        usize,
        usize,
    ),
    split: Split,
    voices: [*mut c_void; 3],
}

unsafe extern "C" fn render(job: *mut std::ffi::c_void) {
    // SAFETY: each pointer is a unique mutable borrow until invoke returns.
    unsafe { (&mut *job.cast::<Strip<'_>>()).run() }
}

fn execute(jobs: &mut [Strip<'_>; 6], pool: Option<&Dispatch>, n: usize) {
    if let Some(pool) = pool.filter(|_| n >= 24) {
        let mut active = [std::ptr::null_mut(); 6];
        let mut count = 0;
        // Give busy sample layers exclusive helpers. With lighter chords
        // those same workers can render whole piano and organ strips.
        let mut available = pool.voices.iter().rev().copied().filter(|p| !p.is_null());
        let mut reserved = 0;
        let (keys, synth) = jobs.split_at_mut(3);
        for job in synth.iter_mut().chain(keys).filter(|j| j.enabled) {
            if let (Some(s), Some(bank)) = (&mut job.synth, &job.bank) {
                if let Some(tail) = bank.sample_split(n) {
                    if let Some(context) = available.next() {
                        s.helper = Some(VoiceWorker {
                            context,
                            split: pool.split,
                            tail,
                        });
                        reserved += 1;
                    }
                }
            }
            active[count] = std::ptr::from_mut(job).cast();
            count += 1;
        }
        if count >= 2 {
            fn check_send<T: Send>() {}
            check_send::<Strip<'_>>();
            // SAFETY: all jobs have disjoint writable slices and state. The
            // synchronous host dispatcher joins before the borrows end.
            unsafe {
                (pool.invoke)(pool.context, render, active.as_ptr(), count, reserved);
            }
            return;
        }
    }
    for job in jobs.iter_mut().filter(|job| job.enabled) {
        job.run();
    }
}

impl Artist {
    pub(super) fn render_strips(
        &mut self,
        n: usize,
        volume: f32,
        space: f32,
        pool: Option<&Dispatch>,
    ) -> [Option<bool>; 6] {
        let p = &self.p;
        let fxs = layer_fx(p);
        let panel = &self.panel;
        let grid = (self.clock.beat, self.clock.grid_bpm(self.tempo));
        let swell = if self.sound[7] != 0 {
            self.cc[2]
        } else if self.sound[8] == 0 {
            self.swell
        } else {
            1.
        };

        let organ_active = self.organs.iter().any(Option::is_some);
        let mut organs = Some(&mut self.organs);
        let mut banks = self.banks.iter_mut();
        let mut buses = self.buses.iter_mut();
        let mut vibrato = self.vibrato.iter_mut();
        let mut lfo = self.lfo.iter_mut();
        let mut mono = self.mono.iter_mut();
        let mut oscillators = self.oscillators.iter_mut();
        let mut arps = self.arps.iter_mut();
        let mut audio = self.outputs.strips.iter_mut();
        let mut jobs = std::array::from_fn(|j| {
            let [x, y] = audio.next().unwrap();
            Strip {
                index: j,
                program: p,
                input: &self.midi,
                panel,
                level_mod: &self.level_mod,
                cc: self.cc,
                grid,
                tempo: self.tempo,
                sr: self.sr,
                volume,
                space,
                swell,
                organ_options: self.organ_options,
                vib_pedal: self.vib_pedal,
                organs: organs.take(),
                bank: if j == 0 {
                    None
                } else {
                    banks.next().unwrap().as_deref_mut()
                },
                synth: (j >= 3).then(|| Synth {
                    helper: None,
                    vibrato: vibrato.next().unwrap(),
                    lfo: lfo.next().unwrap(),
                    mono: mono.next().unwrap(),
                    oscillator: oscillators.next().unwrap(),
                    arp: arps.next().unwrap(),
                    pan: self.pan[j - 3],
                }),
                bus: buses.next().unwrap(),
                fx: fxs[j],
                dest: self.outputs.route[j] as usize,
                enabled: if j == 0 {
                    organ_active
                } else {
                    !matches!(panel.kinds[UI[j + 1]], 0 | EXTERN_KIND)
                },
                routed: false,
                peaks: self.layer_peaks.map(|_| [0.; 7]),
                x: &mut x[..n],
                y: &mut y[..n],
            }
        });
        execute(&mut jobs, pool, n);
        if let Some(peaks) = &mut self.layer_peaks {
            for job in &jobs {
                for (peak, value) in peaks.iter_mut().zip(job.peaks.unwrap()) {
                    *peak = peak.max(value);
                }
            }
        }
        jobs.map(|job| job.enabled.then_some(job.routed))
    }
}
