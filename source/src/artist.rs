use super::*;
use drawbar_format::{
    bits::Packed,
    formats::ns4::{self, Program},
};
use std::{
    fs,
    path::{Path, PathBuf},
    slice,
};

#[cfg(test)]
fn parse(file: &Path) -> Result<(Program, u32), String> {
    decode(&fs::read(file).map_err(|e| e.to_string())?)
}

// The format library exposes the upper six bits, but the seventh bit also
// changes level. Read all three signed pan values once at load time.
fn pan_values(data: &[u8]) -> [f32; 3] {
    std::array::from_fn(|i| {
        let bit = 3111 + 31 * i;
        let word = u16::from_be_bytes([data[bit / 8], data[bit / 8 + 1]]);
        let value = ((word >> (9 - bit % 8)) & 127) as u8;
        (signed(value, 7) as f32 / 60.).clamp(-1., 1.)
    })
}

fn decode(data: &[u8]) -> Result<(Program, u32), String> {
    if data.len() != 868 {
        return Err("Invalid program length".into());
    }
    ns4::program::read_from(&mut Cursor::new(&data))
        .map(|p| (p.body, p.header.version))
        .map_err(|e| e.to_string())
}

#[cfg(test)]
fn files() -> Vec<PathBuf> {
    let path = PathBuf::from(std::env::var("EMBER_LIBRARY").unwrap()).join("Artist Programs");
    let mut files = vec![];
    for bank in fs::read_dir(path)
        .unwrap()
        .flatten()
        .filter(|b| b.path().is_dir() && !b.file_name().to_string_lossy().starts_with("Sound Collection - "))
    {
        for f in fs::read_dir(bank.path()).unwrap().flatten() {
            if f.path().extension().is_some_and(|s| s == "ns4p") {
                files.push(f.path())
            }
        }
    }
    files.sort();
    assert_eq!(files.len(), 287);
    files
}
#[test]
fn pan_includes_the_low_bit() {
    let mut data = [0u8; 868];
    for (i, value) in [25u16, 128 - 35, 60].into_iter().enumerate() {
        let bit = 3111 + 31 * i;
        data[bit / 8..bit / 8 + 2].copy_from_slice(&(value << (9 - bit % 8)).to_be_bytes());
    }
    assert_eq!(pan_values(&data), [25. / 60., -35. / 60., 1.]);
}

#[test]
fn master_routing() {
    let mut p = Program::try_from([0u8; 824]).unwrap();
    p.organ_fx.reverb_enabled = true;
    p.synth_a_fx.reverb_enabled = true;
    p.organ_fx.comp_enabled = true;
    p.synth_a_fx.delay_enabled = true;
    p.fx_comp_global_enabled = true;
    p.fx_delay_global_enabled = true;
    assert!(take_master(&mut p).is_none());
    p.fx_reverb_global_enabled = true;
    let master = take_master(&mut p).unwrap();
    assert!(master.reverb_enabled && !master.comp_enabled && !master.delay_enabled);
    assert!(!p.organ_fx.reverb_enabled && !p.synth_a_fx.reverb_enabled);
    assert!(p.organ_fx.comp_enabled && p.synth_a_fx.delay_enabled);
}

#[test]
#[ignore]
fn all_programs() {
    let mut ok = 0;
    assert_eq!(std::mem::size_of::<Panel>(), 31);
    for f in files() {
        match parse(&f) {
            Ok(_) => ok += 1,
            Err(e) => println!("{f:?} {e}"),
        }
    }
    assert_eq!(ok, 287)
}

use crate::stage::{Scene, Split};
use drawbar_format::components::library_id;
use std::collections::VecDeque;
use std::ffi::{c_char, CStr};
fn raw<T: Packed>(v: T) -> u8 {
    v.to_bits() as u8
}
fn signed(n: u8, width: u8) -> i8 {
    ((n << (8 - width)) as i8) >> (8 - width)
}
fn unit<T: Packed>(v: T) -> f32 {
    v.to_bits() as f32 / 127.
}
fn morph<T: Packed>(w: T, a: T, c: T) -> [f32; 3] {
    [w, a, c].map(|x| unit(x) - 1.)
}
fn modulated(base: f32, m: [f32; 3], cc: [f32; 3]) -> f32 {
    (base + m[0] * cc[0] + m[1] * cc[1] + m[2] * cc[2]).clamp(0., 1.)
}
struct Asset {
    file: PathBuf,
    size: u64,
    id: u32,
}
fn assets(file: &Path) -> Result<Vec<Asset>, String> {
    let bank = file.parent().ok_or("No bank")?;
    let root = bank.parent().and_then(Path::parent).ok_or("No library")?;
    let index =
        fs::read_to_string(bank.join("instruments.tsv")).map_err(|_| "Missing artist index")?;
    let mut a = vec![];
    for line in index.lines() {
        let mut f = line.split('\t');
        let name = f.next().ok_or("No name")?;
        let size = f
            .next()
            .and_then(|x| x.parse::<u64>().ok())
            .ok_or("Bad length")?;
        let path = Path::new(f.next().ok_or("No path")?);
        if size > 536870912
            || !path
                .components()
                .all(|x| matches!(x, std::path::Component::Normal(_)))
        {
            return Err("Invalid sound path".into());
        }
        a.push(Asset {
            file: root.join(path),
            id: library_id(name),
            size,
        });
    }
    Ok(a)
}
include!("artist_mirror.rs");
include!("artist_init.rs");
include!("artist_cache.rs");
// Stage 4 zone selector depends on which boundaries are enabled (ns4decode).
fn routing(p: &Program) -> stage::Program {
    let mut scenes = [Scene {
        sections: 7,
        layers: 0,
    }; 2];
    let sections = [
        [
            p.organ_section_enabled,
            p.piano_section_enabled,
            p.synth_section_enabled,
        ],
        [
            p.organ_section_enabled_scene_2,
            p.piano_section_enabled_scene_2,
            p.synth_section_enabled_scene_2,
        ],
    ];
    let active = [
        [
            p.organ_a_layer_enabled,
            p.organ_b_layer_enabled,
            p.piano_a_layer_enabled,
            p.piano_b_layer_enabled,
            p.synth_a_layer_enabled,
            p.synth_b_layer_enabled,
            p.synth_c_layer_enabled,
        ],
        [
            p.organ_a_layer_enabled_scene_2,
            p.organ_b_layer_enabled_scene_2,
            p.piano_a_layer_enabled_scene_2,
            p.piano_b_layer_enabled_scene_2,
            p.synth_a_layer_enabled_scene_2,
            p.synth_b_layer_enabled_scene_2,
            p.synth_c_layer_enabled_scene_2,
        ],
    ];
    for s in 0..2 {
        for i in 0..7 {
            if sections[s][[0, 0, 1, 1, 2, 2, 2][i]] && active[s][i] {
                scenes[s].layers |= 1 << i
            }
        }
    }
    let on = [
        p.kb_zones_1_2_split_point_enabled,
        p.kb_zones_2_3_split_point_enabled,
        p.kb_zones_3_4_split_point_enabled,
    ];
    let pos = [
        p.kb_zones_1_2_split_point,
        p.kb_zones_2_3_split_point,
        p.kb_zones_3_4_split_point,
    ];
    let fade = [
        p.kb_zones_1_2_split_point_xfade,
        p.kb_zones_2_3_split_point_xfade,
        p.kb_zones_3_4_split_point_xfade,
    ];
    let splits = std::array::from_fn(|i| {
        (p.split_enabled && on[i]).then(|| Split {
            note: stage::NOTES[raw(pos[i]).min(10) as usize],
            width: raw(fade[i]).min(2) * 6,
        })
    });
    let mask = on[0] as usize * 4 + on[1] as usize * 2 + on[2] as usize;
    let zones = [
        p.organ_a.kb_zones,
        p.organ_b.kb_zones,
        p.piano_a.kb_zones,
        p.piano_b.kb_zones,
        p.synth_a_performance.kb_zones,
        p.synth_b_performance.kb_zones,
        p.synth_c_performance.kb_zones,
    ]
    .map(|z| {
        let code = raw(z) as usize;
        let (low, mid, high) = match mask {
            1 => (7, 0, 8),
            2 => (3, 0, 12),
            3 => (3, 4, 8),
            4 => (1, 0, 14),
            5 => (1, 6, 8),
            6 => (1, 2, 12),
            _ => (15, 0, 15),
        };
        if mask == 7 {
            [1, 2, 3, 6, 7, 15, 14, 6, 12, 4, 8][code.min(10)]
        } else if mid == 0 {
            if code < 5 {
                low
            } else if code == 5 {
                15
            } else {
                high
            }
        } else {
            [
                low,
                mid,
                low | mid,
                low | mid,
                low | mid,
                15,
                mid | high,
                mid | high,
                mid | high,
                mid,
                high,
            ][code.min(10)]
        }
    });
    stage::Program {
        scenes,
        splits,
        zones,
    }
}
const UI: [usize; 7] = [3, 4, 0, 1, 2, 5, 6];
#[derive(Default, Clone, Copy)]
#[repr(C)]
pub struct Panel {
    masks: [u8; 2],
    scene: u8,
    levels: [u8; 7],
    bars: [u8; 9],
    rotary: u8,
    drive: u8,
    split: [u8; 3],
    kinds: [u8; 7],
}
// When replacing a live signal, carry its final stereo sample to zero
// over 2 ms with zero end slopes. The new attack runs independently.
#[derive(Default)]
struct CutTail {
    value: [f32; 2],
    remaining: f32,
}

impl CutTail {
    fn weight(&self) -> f32 {
        let t = self.remaining;
        t * t * (3. - 2. * t)
    }

    fn add(&mut self, frame: [f32; 2]) {
        let w = self.weight();
        for (x, y) in self.value.iter_mut().zip(frame) {
            *x = *x * w + y;
        }
        self.remaining = 1.;
    }

    fn mix(&mut self, left: &mut [f32], right: &mut [f32], sr: f32) {
        if self.remaining <= 0. {
            return;
        }
        let step = 1. / (sr * 0.002);
        for (l, r) in left.iter_mut().zip(right) {
            let w = self.weight();
            *l += self.value[0] * w;
            *r += self.value[1] * w;
            self.remaining = (self.remaining - step).max(0.);
            if self.remaining == 0. {
                break;
            }
        }
    }
}

#[path = "artist_arp.rs"]
mod arp;
#[cfg(test)]
#[path = "artist_arp_tests.rs"]
mod arp_tests;
#[cfg(test)]
#[path = "artist_calibration.rs"]
mod calibration;
#[path = "artist_clock.rs"]
mod clock;
#[path = "artist_filter.rs"]
pub(crate) mod filter;
#[path = "artist_fx.rs"]
mod fx;
#[path = "artist_lfo.rs"]
mod lfo;
#[path = "artist_mono.rs"]
mod mono;
#[path = "artist_velocity.rs"]
pub(crate) mod velocity;
#[path = "artist_voice.rs"]
mod voice;
pub(crate) use voice::{Adr, Converter, Envelope};
#[path = "artist_speaker.rs"]
mod speaker;
#[path = "artist_wave.rs"]
mod wave;
include!("artist_editor.rs");
include!("artist_hold.rs");
include!("artist_midi.rs");
include!("artist_output.rs");
fn layer_fx(p: &Program) -> [&ns4::FxChain; 6] {
    [
        &p.organ_fx,
        &p.piano_a_fx,
        &p.piano_b_fx,
        &p.synth_a_fx,
        &p.synth_b_fx,
        &p.synth_c_fx,
    ]
}
pub struct Artist {
    hold: [KeyboardHold; 3],
    arps: [arp::Arp; 3],
    extern_notes: Vec<u32>,
    mono: [Option<mono::Mono>; 3],
    tempo: f32,
    saved_tempo: f32,
    clock: clock::Clock,
    kbs: u8,
    pan: [f32; 3],
    lfo: [lfo::Lfo; 3],
    lfo_group: bool,
    vibrato: [vibrato::Vibrato; 3],
    vib_pedal: bool,
    pump_down: bool,
    // Keep separate Poly bits for old Ember sessions. NS4 programs share one.
    organ_options: u8,
    cabinet: Box<organ::Cabinet>,
    sends: [Option<f32>; 6],
    swell: f32,
    pedal_gain: f32,
    sound: [i8; 9],
    speed_override: Option<bool>,
    oscillators: [Option<voice::Osc>; 3],
    buses: [fx::Bus; 6],
    layer_peaks: Option<[f32; 7]>,
    outputs: OutputMix,
    master: Option<(ns4::FxChain, Box<[fx::Bus]>)>,
    org_hold: [[u16; 128]; 2],
    midi: MidiInput,
    sr: f32,
    p: Program,
    route: stage::Program,
    panel: Panel,
    banks: [Option<Box<Engine>>; 5],
    organs: [Option<Box<organ::Organ>>; 2],
    cc: [f32; 3],
    transpose: i16,
    shift: [i16; 7],
    sustain: [bool; 7],
    level_mod: [[f32; 3]; 7],
}
fn bars(o: &ns4::OrganLayer) -> [u8; 9] {
    [
        o.drawbar_1,
        o.drawbar_2,
        o.drawbar_3,
        o.drawbar_4,
        o.drawbar_5,
        o.drawbar_6,
        o.drawbar_7,
        o.drawbar_8,
        o.drawbar_9,
    ]
    .map(|v| raw(v).min(8))
}
// Global Comp and Delay link controls, retaining the individual audio
// paths. Only Global Reverb moves after the faders and rotary speaker.
fn take_master(p: &mut Program) -> Option<ns4::FxChain> {
    if !p.fx_reverb_global_enabled {
        return None;
    }
    let mut master = ns4::FxChain::try_from(<[u8; 52]>::from(&p.organ_fx)).ok()?;
    master.mod_1_enabled = false;
    master.mod_2_enabled = false;
    master.amp_sim_eq_enabled = false;
    master.delay_enabled = false;
    master.comp_enabled = false;
    for f in [
        &mut p.organ_fx,
        &mut p.piano_a_fx,
        &mut p.piano_b_fx,
        &mut p.synth_a_fx,
        &mut p.synth_b_fx,
        &mut p.synth_c_fx,
    ] {
        f.reverb_enabled = false;
    }
    master.reverb_enabled.then_some(master)
}

impl Artist {
    fn load(file: &Path, cache: &mut Cache) -> Result<Self, String> {
        Self::prepare(file, cache, &mut Edit::default())
    }
    fn prepare(file: &Path, cache: &mut Cache, edit: &mut Edit) -> Result<Self, String> {
        let tine = file.ends_with("Ember/Init Tine.init");
        let init = tine || file.ends_with("Ember/White Grand M.init");
        let (mut data, version) = if init {
            (init_data(), 313)
        } else {
            let bytes = fs::read(file).map_err(|e| e.to_string())?;
            let (_, version) = decode(&bytes)?;
            (bytes, version)
        };
        edit.version = version;
        edit.base.copy_from_slice(&data[44..]);
        for (d, m) in data[44..].iter_mut().zip(edit.delta.iter()) {
            *d ^= *m
        }
        let mut p = Program::try_from(<[u8; 824]>::try_from(&data[44..]).unwrap())
            .map_err(|e| e.to_string())?;
        let pan = pan_values(&data);
        // Program bit 2854 links the LFO controls across A/B/C.
        let lfo_group = data[44 + 2854 / 8] & (128 >> (2854 % 8)) != 0;
        // Program body bits 67..74, stored in whole BPM above 30.
        let saved_tempo = 30. + ((u16::from_be_bytes([data[52], data[53]]) >> 5) & 255) as f32;
        // One shared FX return per physical destination. Never mix a stem
        // into a different output's delay, compressor or reverb.
        let master = take_master(&mut p).map(|f| (f, (0..DESTS).map(|_| fx::Bus::new()).collect()));
        let assets = if init { Vec::new() } else { assets(file)? };
        let route = routing(&p);
        let mut panel = Panel::default();
        let both = route.scenes[0].layers | route.scenes[1].layers;
        let enabled = |i: usize| both & (1 << i) != 0 || edit.force & (1 << UI[i]) != 0;
        for i in 0..7 {
            edit.zones[UI[i]] = route.zones[i];
        }
        panel.scene = p.active_layer_scene as u8;
        panel.rotary = if p.organ_rotary_speaker_enabled {
            1 + raw(p.rotary_speaker_slow_fast).min(1)
        } else {
            0
        };
        panel.drive = raw(p.rotary_speaker_drive);
        panel.bars = bars(&p.organ_a);
        panel.split = route.splits.map(|s| s.map_or(0, |s| s.note));
        let mut level_mod = [[0.; 3]; 7];
        macro_rules! volume {
            ($i:expr,$base:ident,$w:ident,$a:ident,$c:ident) => {
                panel.levels[UI[$i]] = raw(p.$base);
                level_mod[$i] = morph(p.$w, p.$a, p.$c);
            };
        }
        volume!(
            0,
            organ_a_volume,
            organ_a_volume_wheel,
            organ_a_volume_aftertouch,
            organ_a_volume_ctrl_pedal
        );
        volume!(
            1,
            organ_b_volume,
            organ_b_volume_wheel,
            organ_b_volume_aftertouch,
            organ_b_volume_ctrl_pedal
        );
        volume!(
            2,
            piano_a_volume,
            piano_a_volume_wheel,
            piano_a_volume_aftertouch,
            piano_a_volume_ctrl_pedal
        );
        volume!(
            3,
            piano_b_volume,
            piano_b_volume_wheel,
            piano_b_volume_aftertouch,
            piano_b_volume_ctrl_pedal
        );
        volume!(
            4,
            synth_a_volume,
            synth_a_volume_wheel,
            synth_a_volume_aftertouch,
            synth_a_volume_ctrl_pedal
        );
        volume!(
            5,
            synth_b_volume,
            synth_b_volume_wheel,
            synth_b_volume_aftertouch,
            synth_b_volume_ctrl_pedal
        );
        volume!(
            6,
            synth_c_volume,
            synth_c_volume_wheel,
            synth_c_volume_aftertouch,
            synth_c_volume_ctrl_pedal
        );
        for i in 0..7 {
            for s in 0..2 {
                panel.masks[s] |= ((route.scenes[s].layers >> i) & 1) << UI[i];
            }
        }
        let mut banks = std::array::from_fn(|_| None);
        let mut organs = std::array::from_fn(|_| None);
        let transpose = if p.program_transpose_enabled {
            signed(raw(p.program_transpose_amount), 4) as i16
        } else {
            0
        };
        let mut shift = [transpose; 7];
        let mut sustain = [false; 7];
        for (i, o) in [&p.organ_a, &p.organ_b].iter().enumerate() {
            if enabled(i) {
                organs[i] = Some(Box::new(organ::Organ::with_weights(cache.1.organ(file))));
                panel.kinds[UI[i]] = 1 + raw(o.model);
            }
            shift[i] += 12 * o.octave_shift.octaves() as i16;
            sustain[i] = o.sustain_pedal_enabled;
        }
        for (j, a) in [&p.piano_a, &p.piano_b].iter().enumerate() {
            if !enabled(j + 2) {
                continue;
            }
            let path = &mut edit.paths[j];
            let mut bank = if tine && path.as_os_str().is_empty() {
                init_demo(false)?
            } else {
                if init && path.as_os_str().is_empty() {
                    let root = file.ancestors().nth(3).ok_or("Missing piano library")?;
                    *path = root.join(INIT_PIANO);
                }
                cache.resolve(&assets, a.model_id.id(), false, path)?
            };
            bank.resonance = a.string_res_enabled;
            bank.mechanics = Some(Box::default());
            if bank.piano.sound.is_some() {
                bank.piano.tables = cache.1.piano(file);
            }
            bank.piano.soft_release = a.soft_rel_enabled;
            bank.sympathetic = bank.resonance && bank.piano.sound.as_ref().map_or_else(
                || bank.map.chunks_exact(3).any(|z| !z[1].is_empty()),
                |s| s.strings,
            );
            bank.pedal_noise =
                a.pedal_noise_enabled && matches!(bank.piano.class, 1 | 2 | 3 | 5 | 6);
            bank.piano.active = true;
            bank.piano.touch = raw(a.touch);
            bank.piano.variation = raw(a.model_variation);
            bank.piano.unison = raw(a.unison_level);
            bank.piano.comp = raw(a.dyn_comp);
            banks[j] = Some(bank);
            panel.kinds[j] = 7;
            shift[j + 2] += 12 * a.octave_shift.octaves() as i16;
            sustain[j + 2] = a.sustain_pedal_enabled;
        }
        for (j, (a, v)) in [
            (&p.synth_a_performance, &p.synth_a_voice),
            (&p.synth_b_performance, &p.synth_b_voice),
            (&p.synth_c_performance, &p.synth_c_voice),
        ]
        .iter()
        .enumerate()
        {
            let i = j + 4;
            if !enabled(i) {
                continue;
            }
            shift[i] += 12 * a.octave_shift.octaves() as i16;
            sustain[i] = a.sustain_pedal_enabled;
            if a.extern_enabled {
                // The host transmits this layer instead of rendering it.
                panel.kinds[UI[i]] = EXTERN_KIND;
                continue;
            }
            if !a.samples_analog {
                let path = &mut edit.paths[UI[i]];
                let mut bank = if init && path.as_os_str().is_empty() {
                    init_demo(true)?
                } else {
                    cache.resolve(&assets, a.sample_id.id(), true, path)?
                };
                // Voice tail bit 347 is an Ember Init extension for older
                // projects. Never reinterpret this bit in a factory program.
                const ONE_SHOT_A: usize = 516 * 8 + 347;
                bank.one_shot =
                    init && j == 0 && data[44 + ONE_SHOT_A / 8] & (128 >> (ONE_SHOT_A % 8)) != 0;
                bank.mode = [0, 1, 3, 2][raw(v.sample_options) as usize];
                bank.unison = raw(a.unison_level);
                banks[j + 2] = Some(bank);
                panel.kinds[UI[i]] = 8;
            } else {
                panel.kinds[UI[i]] = 9 + raw(v.analog_type_knob_1);
            }
        }
        let oscillators = std::array::from_fn(|j| {
            let a = [
                &p.synth_a_performance,
                &p.synth_b_performance,
                &p.synth_c_performance,
            ][j];
            let v = [&p.synth_a_voice, &p.synth_b_voice, &p.synth_c_voice][j];
            (enabled(j + 4) && a.samples_analog && !a.extern_enabled).then(|| {
                let mut osc = voice::Osc::new(v, a, version < 309);
                if let Some(id) = osc.super_table_id() {
                    // Super uses the Wave library internally but remains an Analog layer.
                    osc.table = cache.1.get(file, id);
                } else if raw(v.analog_type_knob_1) == 3 {
                    if let Some(id) =
                        wave::wave_id(raw(v.analog_cat_knob_2), raw(v.analog_wave_partial_knob_3))
                    {
                        osc.table = cache.1.get(file, id);
                        if osc.table.is_some() {
                            panel.kinds[UI[j + 4]] = 13 + id as u8;
                        }
                    }
                }
                osc
            })
        });
        let amps = layer_fx(&p)
            .iter()
            .any(|f| f.amp_sim_eq_enabled && matches!(raw(f.amp_sim_eq_mode), 1..=6));
        let speakers = if amps { cache.1.speakers(file) } else { None };
        let mut cabinet = Box::<organ::Cabinet>::default();
        // Organ rotary can also be toggled directly in the live panel
        // without rebuilding this Program.
        if organs.iter().any(Option::is_some)
            || panel.rotary != 0
            || layer_fx(&p)
                .iter()
                .skip(1)
                .any(|f| f.amp_sim_eq_enabled && raw(f.amp_sim_eq_mode) == 7)
        {
            cabinet.set_bank(cache.1.rotary(file));
        }
        Ok(Self {
            hold: Default::default(),
            arps: Default::default(),
            // Up to 128 releases and 128 attacks per layer per step.
            // Reserve on the loader, never in the audio callback.
            extern_notes: Vec::with_capacity(4096),
            mono: [
                &p.synth_a_performance,
                &p.synth_b_performance,
                &p.synth_c_performance,
            ]
            .map(mono::Mono::new),
            tempo: saved_tempo,
            clock: Default::default(),
            kbs: (data[53] >> 3) & 3,
            saved_tempo,
            pan,
            lfo_group,
            lfo: [
                lfo::Lfo::new(0, &p.synth_a_voice, version),
                lfo::Lfo::new(if lfo_group { 0 } else { 1 }, &p.synth_b_voice, version),
                lfo::Lfo::new(if lfo_group { 0 } else { 2 }, &p.synth_c_voice, version),
            ],
            vib_pedal: false,
            pump_down: false,
            // MSB-first bit 512 of the 824-byte Program body is common to A/B.
            organ_options: if data[44 + 512 / 8] & 0x80 != 0 { 3 } else { 0 },
            cabinet,
            sends: [None; 6],
            swell: 1.,
            pedal_gain: 1.,
            sound: [0; 9],
            speed_override: None,
            vibrato: [
                (&p.synth_a_performance, &p.synth_a_voice),
                (&p.synth_b_performance, &p.synth_b_voice),
                (&p.synth_c_performance, &p.synth_c_voice),
            ]
            .map(|(a, v)| {
                vibrato::Vibrato::new(
                    raw(a.vibrato_mode),
                    raw(v.vibrato_rate),
                    raw(v.vibrato_amount),
                    vibrato::delay_setting(version, raw(a.vibrato_delay), <[u8; 47]>::from(a)[8]),
                )
            }),
            p,
            route,
            panel,
            banks,
            organs,
            shift,
            sustain,
            cc: [0.; 3],
            transpose,
            level_mod,
            oscillators,
            outputs: OutputMix::default(),
            layer_peaks: None,
            master,
            buses: std::array::from_fn(|_| {
                let mut bus = fx::Bus::new();
                bus.speakers = speakers.clone();
                bus
            }),
            org_hold: [[0; 128]; 2],
            midi: MidiInput::default(),
            sr: 44100.,
        })
    }
}

impl Artist {
    fn reset(&mut self) {
        for h in &mut self.hold {
            h.reset();
        }
        self.arps = Default::default();
        self.clock = Default::default();
        for m in self.mono.iter_mut().flatten() {
            m.reset()
        }
        for (i, lfo) in self.lfo.iter_mut().enumerate() {
            lfo.reset(if self.lfo_group { 0 } else { i });
        }
        self.vib_pedal = false;
        self.pump_down = false;
        self.swell = 1.;
        self.pedal_gain = 1.;
        self.speed_override = None;
        self.cabinet.reset();
        self.sends = [None; 6];
        for vib in &mut self.vibrato {
            vib.reset();
        }
        self.cc = [0.; 3];
        self.midi.reset();
        self.org_hold = [[0; 128]; 2];
        for e in self.banks.iter_mut().flatten() {
            e.event(129, 0)
        }
        for o in self.organs.iter_mut().flatten() {
            o.reset()
        }
        for s in self.oscillators.iter_mut().flatten() {
            s.reset()
        }
        self.outputs.returns = 0;
        if let Some((_, buses)) = &mut self.master {
            for bus in buses.iter_mut() {
                bus.reset();
            }
        }
        for f in &mut self.buses {
            f.reset()
        }
    }
    fn event(&mut self, status: u8, key: u8, v: u8) {
        if status >= 0xf0 {
            self.clock.midi(status, key, v);
            return;
        }
        self.input_event(status, key, v, false);
    }
    fn input_event(&mut self, status: u8, key: u8, v: u8, local: bool) {
        let ch = status & 15;
        let src = if local { LOCAL_INPUT } else { ch as usize };
        match status & 240 {
            128 | 144 => self.midi_key(src, ch, key, if status & 240 == 128 { 0 } else { v }),
            176 => match key {
                1 => self.cc[0] = v as f32 / 127.,
                4 => {
                    self.swell = v as f32 / 127.;
                    if self.sound[8] == 2 {
                        self.cc[0] = self.swell;
                    }
                }
                108 => self.speed_override = Some(v >= 64),
                11 => self.cc[2] = v as f32 / 127.,
                15 => self.vib_pedal = v >= 64,
                87 => {
                    let down = v >= 64;
                    if down && !self.pump_down && self.p.fx_enabled {
                        for (bus, f) in self.buses.iter_mut().zip(layer_fx(&self.p)) {
                            bus.trigger_pump(f);
                        }
                    }
                    self.pump_down = down;
                }
                64 | 66 | 67 => self.midi_pedal(src, key, v),
                120 | 123 => self.reset(),
                _ => (),
            },
            208 => self.cc[1] = key as f32 / 127.,
            224 => self.midi_bend(src, (key as f32 + 128. * v as f32 - 8192.) / 8192.),
            _ => (),
        }
    }
    fn configure(&mut self, panel: Panel, sr: f32, params: [f32; 6]) {
        self.sr = sr;
        self.panel = panel;
        for s in 0..2 {
            self.route.scenes[s].layers = 0;
            for i in 0..7 {
                self.route.scenes[s].layers |= ((panel.masks[s] >> UI[i]) & 1) << i;
            }
        }
        for j in 0..5 {
            if let Some(e) = &mut self.banks[j] {
                e.sr = sr as f64;
                e.p = params;
                if j < 2 {
                    let a = [&self.p.piano_a, &self.p.piano_b][j];
                    e.piano.set_rate(sr as f64, raw(a.timbre));
                    e.acoustic_levels =
                        [self.sound[0], self.sound[1]].map(|db| 10f32.powf(db as f32 / 20.));
                    if a.soft_rel_enabled && e.piano.sound.is_none() {
                        e.p[2] = (params[2] + 0.25).min(1.)
                    }
                } else {
                    let v = [
                        &self.p.synth_a_voice,
                        &self.p.synth_b_voice,
                        &self.p.synth_c_voice,
                    ][j - 2];
                    e.synth_adr = Some((
                        Adr::amp(
                            raw(v.amp_env_attack),
                            raw(v.amp_env_decay),
                            raw(v.amp_env_release),
                            sr,
                        ),
                        raw(v.amp_env_velocity),
                    ));
                    e.p[2] = unit(v.amp_env_release);
                    if let Some(player) = &mut e.sample_player {
                        player.amp = [
                            raw(v.amp_env_attack),
                            raw(v.amp_env_decay),
                            raw(v.amp_env_release),
                        ];
                        player.bright = v.sample_bright_enabled;
                        player.coarse = signed(raw(v.pitch_coarse), 6) as i8;
                        player.fine = signed(raw(v.pitch_fine), 7) as i8;
                    }
                }
            }
        }
        self.resume_chords();
    }
    fn render(&mut self, l: &mut [f32], r: &mut [f32], volume: f32, space: f32) {
        let mut c = [0.; 512];
        let mut d = [0.; 512];
        self.render_outputs([l, r, &mut c, &mut d], false, volume, space);
    }
    fn schedule(&mut self, mut frames: usize, at: usize) -> usize {
        let sr = self.sr;
        let p = &self.p;
        for (idx, a) in [
            &p.synth_a_performance,
            &p.synth_b_performance,
            &p.synth_c_performance,
        ]
        .iter()
        .enumerate()
        {
            // Extern uses the same clock, pattern, morph and note walk.
            // Gate is an audio effect, so the host passes the keys through.
            if a.arpeggiator_run_enabled && (!a.extern_enabled || raw(a.arpeggiator_mode) < 2) {
                if a.arp_master_clock_enabled {
                    self.arps[idx].sync_grid(
                        a,
                        sr,
                        self.clock.grid_bpm(self.tempo),
                        self.cc,
                        self.clock.beat,
                        self.clock.jump,
                    );
                }
                let mut step = mono::Step::default();
                self.arps[idx].tick(a, sr, self.tempo, self.cc, |k, vel, ch, gain, lane| {
                    if a.extern_enabled {
                        if self.extern_notes.len() < self.extern_notes.capacity() {
                            self.extern_notes.push(
                                ((at as u32) << 18)
                                    | ((idx as u32) << 16)
                                    | ((k as u32) << 8)
                                    | u32::from(vel),
                            );
                        }
                        return;
                    }
                    if let Some(m) = &mut self.mono[idx] {
                        step.push(m, k, vel, ch, gain, lane);
                        return;
                    }
                    mono::poly_lane(
                        &mut self.banks[idx + 2],
                        &mut self.oscillators,
                        idx,
                        k,
                        vel,
                        ch,
                        gain,
                        lane,
                    );
                });
                if let Some(m) = &mut self.mono[idx] {
                    step.finish(m, &mut self.banks[idx + 2], &mut self.oscillators[idx]);
                }
                frames = self.arps[idx].span(frames);
            }
            if let Some(m) = &mut self.mono[idx] {
                frames = m.span(
                    frames,
                    sr,
                    &mut self.banks[idx + 2],
                    &mut self.oscillators[idx],
                );
            }
        }
        frames
    }
    fn render_span(&mut self, n: usize, volume: f32, space: f32) {
        self.outputs.start();
        let mut auto = None;
        let mut fallback = None;
        let sr = self.sr;
        let p = &self.p;
        let panel = self.panel;
        let fxs = layer_fx(p);
        let mut send = [0.; 512];
        let mut connected = false;
        let swell = if self.sound[7] != 0 {
            self.cc[2]
        } else if self.sound[8] == 0 {
            self.swell
        } else {
            1.
        };
        let mut left = [0.; 512];
        let mut right = [0.; 512];
        for j in 0..6 {
            let x = &mut left[..n];
            let y = &mut right[..n];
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
                if self.organs.iter().all(Option::is_none) {
                    continue;
                }
                for i in 0..2 {
                    if let Some(o) = &mut self.organs[i] {
                        let mut args = [0u8; 12];
                        let org = [&p.organ_a, &p.organ_b][i];
                        args[..9].copy_from_slice(&if i == 0 { panel.bars } else { bars(org) });
                        o.options(self.organ_options & (1 << i) != 0, swell * swell);
                        o.registration(
                            org,
                            raw(p.organ_vib_chorus_type),
                            self.cc,
                            self.midi.bend[i] + self.midi.fine_semitones * 0.5,
                        );
                        args[11] = 100;
                        // The two manuals add into one shared FX bus. Measure
                        // each contribution without changing the actual sum.
                        if let Some(peaks) = self.layer_peaks.as_mut() {
                            let mut before = [0.; 512];
                            before[..n].copy_from_slice(x);
                            o.render(x, y, sr, &args, volume * level(i));
                            let peak = x.iter().zip(before.iter()).fold(0_f32, |v, (a, b)| {
                                v.max((a - b).abs())
                            });
                            peaks[UI[i]] = peaks[UI[i]].max(peak * 0.177828);
                        } else {
                            o.render(x, y, sr, &args, volume * level(i));
                        }
                    }
                }
            } else {
                let i = j + 1;
                if matches!(panel.kinds[UI[i]], 0 | EXTERN_KIND) {
                    continue;
                }
                vol = level(i);
                let mut pitch;
                let mut vibrato = None;
                let mut modulation = lfo::Block::default();
                if j >= 3 {
                    let idx = j - 3;
                    vibrato = self.vibrato[idx].block(sr, n, self.cc, self.vib_pedal);
                    let a = [
                        &p.synth_a_performance,
                        &p.synth_b_performance,
                        &p.synth_c_performance,
                    ][idx];
                    let v = [&p.synth_a_voice, &p.synth_b_voice, &p.synth_c_voice][idx];
                    voice = Some(v);
                    pan = self.pan[idx];
                    pitch = signed(raw(v.pitch_coarse), 6) as f32
                        + signed(raw(v.pitch_fine), 7) as f32 / 100.
                        + self.midi.fine_semitones;
                    if self.midi.bend[i] != 0. {
                        pitch += [
                            1., 2., 3., 4., 5., 7., 10., 12., 24., 2., 2., 2., 2., 2., 2., 2.,
                        ][raw(a.pitch_stick_range) as usize]
                            * self.midi.bend[i]
                    }
                    self.lfo[idx].align(self.clock.beat);
                    self.lfo[idx].render(
                        v,
                        self.cc,
                        sr,
                        self.clock.grid_bpm(self.tempo),
                        n,
                        &mut modulation,
                    );
                    if let Some(m) = &mut self.mono[idx] {
                        m.render(sr, &mut modulation.pitch[..n])
                    }
                    if let Some(s) = &mut self.oscillators[idx] {
                        // The first poly analog slot is ~0.91 cent sharp.
                        // The dedicated mono/legato slot is at concert pitch.
                        if self.mono[idx].is_some() && raw(v.analog_type_knob_1) == 0 {
                            pitch -= 0.00912;
                        }
                        s.render(v, x, y, sr, self.cc, pitch, &modulation, vibrato.as_ref());
                        voice = None; // Already filtered per note.
                        scale = volume;
                    }
                } else {
                    pitch = 2. * self.midi.bend[i] + self.midi.fine_semitones
                }
                if let Some(e) = &mut self.banks[j - 1] {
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
                    );
                }
            }
            if j >= 3 {
                let idx = j - 3;
                let a = [
                    &p.synth_a_performance,
                    &p.synth_b_performance,
                    &p.synth_c_performance,
                ][idx];
                if a.arpeggiator_run_enabled && raw(a.arpeggiator_mode) == 2 {
                    self.arps[idx].gate(x, y, sr);
                }
                self.arps[idx].finish(x, y, sr);
            }
            // Match the relative source levels at the final strip. The
            // faders retain their independently measured quadratic response.
            self.buses[j].scale = scale * match j {
                0 => 0.177828,     // Organ -15 dB
                1 | 2 => 0.273842, // Piano -11.25 dB
                _ => 1.,
            };
            let routed = if j == 0 {
                panel.rotary != 0
            } else {
                p.fx_enabled && fxs[j].amp_sim_eq_enabled && raw(fxs[j].amp_sim_eq_mode) == 7
            };
            let dest = self.outputs.route[j] as usize;
            self.buses[j].mono = !routed && (2..=5).contains(&dest);
            self.buses[j].synth = j >= 3;
            if !p.fx_enabled {
                self.buses[j].dry(x, y, vol, pan, sr);
            } else {
                self.buses[j].grid = Some((self.clock.beat, self.clock.grid_bpm(self.tempo)));
                self.buses[j].mix(
                    fxs[j],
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
                if let Some(peaks) = self.layer_peaks.as_mut() {
                    let peak = &mut peaks[UI[j + 1]];
                    *peak = x.iter().chain(y.iter()).fold(*peak, |v, s| v.max(s.abs()));
                }
            }
            // Feed a single preamp after layer effects, local reverb and level.
            if routed {
                let bit = if j == 0 { 24 } else { 1 << UI[j + 1] };
                fallback.get_or_insert(dest);
                if panel.masks[panel.scene as usize] & bit != 0 {
                    auto.get_or_insert(dest);
                }
            }
            let (l, r) = self.outputs.pair(dest, n);
            let target = routed as u8 as f32;
            let wet = self.sends[j].get_or_insert(target);
            connected |= routed || *wet > 0.;
            let step = 1. / (0.004 * sr);
            for i in 0..n {
                *wet += (target - *wet).clamp(-step, step);
                send[i] += 0.5 * (x[i] + y[i]) * *wet;
                l[i] += x[i] * (1. - *wet);
                r[i] += y[i] * (1. - *wet);
            }
        }
        let fast = if panel.rotary == 0 {
            self.speed_override
                .unwrap_or(raw(p.rotary_speaker_slow_fast) != 0)
        } else {
            panel.rotary == 2
        };
        // One endpoint per assigned controller. Reversing Slow/Fast also
        // reverses the sweep. Motor inertia smooths stepped MIDI inputs.
        let amount = self
            .cc
            .iter()
            .enumerate()
            .filter(|(i, _)| self.organ_options & (8 << i) != 0)
            .map(|(_, v)| v)
            .sum::<f32>()
            .clamp(0., 1.);
        let fast = if fast { 1. - amount } else { amount };
        let stop = p
            .rotary_speaker_stop_enabled
            .then(|| raw(p.rotary_speaker_stop_position));
        if self.cabinet.running(connected, n, sr) {
            if self.outputs.route[6] != AUTO {
                self.outputs.cabinet = self.outputs.route[6] as usize;
            } else if let Some(dest) = auto.or(fallback) {
                self.outputs.cabinet = dest;
            }
            let (l, r) = self.outputs.pair(self.outputs.cabinet, n);
            self.cabinet.process(
                &send[..n],
                l,
                r,
                sr,
                fast,
                stop,
                panel.drive,
                self.organ_options & 4 != 0,
                self.sound[2..7].try_into().unwrap(),
            );
        }
        if p.fx_enabled {
            if let Some((f, buses)) = &mut self.master {
                self.outputs.returns |= self.outputs.active;
                for (dest, bus) in buses.iter_mut().enumerate() {
                    if self.outputs.returns & (1 << dest) != 0 {
                        let (l, r) = self.outputs.pair(dest, n);
                        bus.mix(f, self.cc, sr, l, r, 1., 0., space / 0.16, self.tempo);
                    }
                }
            }
        }
        let target = if self.sound[8] == 1 {
            self.swell * self.swell
        } else {
            1.
        };
        if target != 1. || self.pedal_gain != 1. {
            let step = 1. / (0.006 * sr);
            for i in 0..n {
                self.pedal_gain += (target - self.pedal_gain).clamp(-step, step);
                for dest in 0..DESTS {
                    if self.outputs.active & (1 << dest) != 0 {
                        for ch in &mut self.outputs.buffers[dest] {
                            ch[i] *= self.pedal_gain;
                        }
                    }
                }
            }
        }
    }
}
// JUCE has already applied Extern channel, echo, split, octave and velocity.
// Owners of a common transmitted pitch are merged into one logical key.
#[no_mangle]
pub extern "C" fn em_extern_key(a: &mut Artist, layer: u8, pitch: u8, vel: u8) {
    let j = usize::from(layer);
    if j < 3 && pitch < 128 && a.panel.kinds[UI[4 + j]] == EXTERN_KIND {
        a.layer_key(4 + j, pitch, pitch, 0, vel, 1.);
    }
}
#[no_mangle]
pub extern "C" fn em_extern_clear(a: &mut Artist, layer: u8) {
    let j = usize::from(layer);
    if j < 3 && a.panel.kinds[UI[4 + j]] == EXTERN_KIND {
        a.arps[j] = Default::default();
        a.hold[j].reset();
        a.clock.forget_layer(j);
    }
}
// The view is valid until the next mutation of this Artist.
#[no_mangle]
pub extern "C" fn em_extern_notes(a: &Artist, out: &mut *const u32) -> usize {
    *out = a.extern_notes.as_ptr();
    a.extern_notes.len()
}

#[no_mangle]
pub extern "C" fn em_cache() -> *mut Cache {
    Box::into_raw(Box::new(Cache::default()))
}
#[no_mangle]
pub unsafe extern "C" fn em_drop_cache(c: *mut Cache) {
    if !c.is_null() {
        drop(Box::from_raw(c))
    }
}
#[no_mangle]
pub unsafe extern "C" fn em_program(
    file: *const c_char,
    cache: &mut Cache,
    out: &mut Panel,
) -> *mut Artist {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let path = CStr::from_ptr(file).to_str().ok()?;
        let a = Artist::load(Path::new(path), cache).ok()?;
        *out = a.panel;
        Some(Box::into_raw(Box::new(a)))
    }))
    .ok()
    .flatten()
    .unwrap_or(std::ptr::null_mut())
}
#[no_mangle]
pub unsafe extern "C" fn em_drop_program(p: *mut Artist) {
    if !p.is_null() {
        drop(Box::from_raw(p))
    }
}
#[no_mangle]
pub extern "C" fn em_sound(a: &mut Artist, values: &[i8; 9]) {
    a.sound = *values;
}
#[no_mangle]
pub extern "C" fn em_organ_sound(a: &mut Artist, mode: u8, high: u8) {
    for organ in a.organs.iter_mut().flatten() {
        organ.tonewheel(mode, high != 0);
    }
}
#[no_mangle]
pub extern "C" fn em_program_event(a: &mut Artist, s: u8, k: u8, v: u8) {
    a.event(s, k & 127, v & 127)
}
#[no_mangle]
pub unsafe extern "C" fn em_program_config(
    a: &mut Artist,
    p: &Panel,
    sr: f64,
    params: *const f32,
    bpm: f32,
) {
    a.clock.host_bpm = if bpm.is_finite() && bpm > 0. {
        bpm.clamp(20., 400.)
    } else {
        0.
    };
    a.configure(*p, sr as f32, *(params as *const [f32; 6]))
}
// Called by the loader under the callback lock. Keep each Program's original
// routing and DSP. Only transport and physical controllers follow the player.
#[no_mangle]
pub extern "C" fn em_follow_controls(
    new: &mut Artist,
    old: &mut Artist,
    _sustain: u8,
    _sostenuto: u8,
    _soft: u8,
) {
    new.clock.follow_transport(&old.clock);
    new.cc = old.cc;
    new.swell = old.swell;
    new.vib_pedal = old.vib_pedal;
    new.pump_down = old.pump_down;
    // Copy physical devices by source, not a single merged pedal value.
    // The next block remaps these values to the new Program's Aux assignment.
    new.midi.routing = old.midi.routing;
    new.midi.global_transpose = old.midi.global_transpose;
    new.midi.fine_semitones = old.midi.fine_semitones;
    new.midi.devices = old.midi.devices;
    new.refresh_devices(false);
}

#[no_mangle]
pub extern "C" fn em_retire(old: &mut Artist) {
    for bank in old.banks[..2].iter_mut().flatten() {
        bank.pedal_noise = false;
    }
    // An outgoing latch has no future note-on to replace it. Let physically
    // held keys ring and release the already-latched chord normally.
    old.p.synth_kb_hold_enabled = false;
    for layer in 0..3 {
        old.release_chord(layer);
    }
}
#[no_mangle]
pub extern "C" fn em_tail_transport(a: &mut Artist, ppq: f64, playing: u8, bpm: f32) {
    a.clock.host_bpm = if bpm.is_finite() && bpm > 0. {
        bpm.clamp(20., 400.)
    } else {
        0.
    };
    a.clock.host(ppq, playing != 0, a.sr);
}

#[no_mangle]
pub extern "C" fn em_transport(a: &mut Artist, ppq: f64, playing: u8, pedal_bpm: i32) {
    em_tap_bpm(a, pedal_bpm);
    a.clock.host(ppq, playing != 0, a.sr);
}
#[no_mangle]
pub extern "C" fn em_tap_bpm(a: &mut Artist, pedal_bpm: i32) {
    if (30..=240).contains(&pedal_bpm) {
        a.saved_tempo = pedal_bpm as f32;
    }
}
#[no_mangle]
pub extern "C" fn em_synth_motion(a: &Artist, layer: u32) -> u32 {
    let i = layer as usize;
    if i >= a.lfo.len() {
        return 0;
    }
    // Read only at block end on the audio thread. The host publishes a single
    // atomic word per synth: 16-bit phase, 8-bit LFO value, next step + 1.
    a.lfo[i].display_state() | (a.arps[i].display_cursor() << 24)
}

#[no_mangle]
pub extern "C" fn em_vibrato_motion(a: &Artist, layer: u32) -> u32 {
    a.vibrato
        .get(layer as usize)
        .map_or(0, |v| v.display_state(a.cc, a.vib_pedal))
}

#[no_mangle]
pub extern "C" fn em_clock_info(a: &Artist) -> u32 {
    let (source, bpm) = a.clock.tempo(a.saved_tempo);
    (bpm * 10.).round() as u32 | source << 16 | ((a.clock.beat.rem_euclid(1.) < 0.16) as u32) << 18
}

#[no_mangle]
pub unsafe extern "C" fn em_program_mix(
    a: &mut Artist,
    l: *mut f32,
    r: *mut f32,
    n: usize,
    volume: f32,
    space: f32,
) {
    if n <= 512 {
        a.render(
            slice::from_raw_parts_mut(l, n),
            slice::from_raw_parts_mut(r, n),
            volume,
            space,
        )
    }
}

#[cfg(test)]
#[path = "../sampled_probe.rs"]
mod sampled_probe;

#[test]
#[ignore]
fn render_banks() {
    use std::io::Write;
    let mut files = files();
    files.sort_by_key(|file| {
        let (p, _) = parse(file).unwrap();
        (p.piano_a.model_id.id(), p.piano_b.model_id.id())
    });
    let mut cache = Cache::default();
    let mut report = fs::File::create(
        PathBuf::from(std::env::var("EMBER_LIBRARY").unwrap()).join("artist-playback.tsv"),
    )
    .unwrap();
    writeln!(report, "bank\tprogram\tscene\tmask\tpeak\tmorph_peak").unwrap();
    let mut quiet = 0;
    let mut wave_layers = 0;
    let mut wave_ids = std::collections::BTreeSet::new();
    let mut wave_programs = 0;
    for f in files {
        let mut a = Artist::load(&f, &mut cache).unwrap_or_else(|e| panic!("{f:?} {e}"));
        let mut has_wave = false;
        for (j, v) in [&a.p.synth_a_voice, &a.p.synth_b_voice, &a.p.synth_c_voice]
            .into_iter()
            .enumerate()
        {
            let kind = a.panel.kinds[UI[j + 4]];
            if kind < 12 {
                continue;
            }
            assert!(kind > 12, "Missing OS Wave table for {f:?}");
            let id = kind - 13;
            has_wave = true;
            wave_ids.insert(id);
            wave_layers += 1;
            let osc = a.oscillators[j].as_mut().unwrap();
            assert!(osc.table.is_some());
            osc.note(60, 110, 0, 1.);
            let (mut l, mut r) = ([0.; 512], [0.; 512]);
            osc.render(
                v,
                &mut l,
                &mut r,
                48000.,
                [0.; 3],
                0.,
                &lfo::Block::default(),
                None,
            );
            assert!(l.iter().chain(&r).all(|v| v.is_finite()));
            assert!(l.iter().chain(&r).any(|v| v.abs() > 1e-7), "{f:?}");
            osc.reset()
        }
        wave_programs += has_wave as usize;
        for s in 0..2 {
            let mut panel = a.panel;
            panel.scene = s;
            a.configure(panel, 48000., [0.68, 0.5, 0.4, 0.5, 0.16, 0.22]);
            let mut peaks = [0f32; 2];
            for m in 0..2 {
                a.reset();
                if m != 0 {
                    a.event(176, 1, 127);
                    a.event(176, 11, 127);
                    a.event(208, 127, 0)
                }
                for k in [30, 43, 55, 61, 69, 78, 89, 99] {
                    a.event(144, k, 110)
                }
                let (mut l, mut r) = ([0.; 512], [0.; 512]);
                for i in 0..55 {
                    if i == 40 {
                        for k in [30, 43, 55, 61, 69, 78, 89, 99] {
                            a.event(128, k, 0)
                        }
                    }
                    a.render(&mut l, &mut r, 0.68, 0.16);
                    for x in l.iter().chain(&r) {
                        assert!(x.is_finite(), "{f:?}");
                        peaks[m] = peaks[m].max(x.abs())
                    }
                }
            }
            writeln!(
                report,
                "{}\t{}\t{}\t{}\t{:.8}\t{:.8}",
                f.parent().unwrap().file_name().unwrap().to_string_lossy(),
                f.file_stem().unwrap().to_string_lossy(),
                s + 1,
                panel.masks[s as usize],
                peaks[0],
                peaks[1]
            )
            .unwrap();
            let audible = (0..7).any(|i| {
                panel.masks[s as usize] & (1 << UI[i]) != 0
                    && (panel.levels[UI[i]] > 0 || a.level_mod[i].iter().any(|x| *x > 0.))
            });
            if audible && peaks[0].max(peaks[1]) < 1e-6 {
                println!("silent: {f:?} scene {s}");
                quiet += 1;
            }
        }
    }
    println!("Factory Wave: {wave_programs} programs, {wave_layers} layers, ids {wave_ids:?}");
    assert_eq!((wave_programs, wave_layers, wave_ids.len()), (19, 20, 10));
    assert_eq!(quiet, 0);
}

#[test]
#[ignore = "requires local official collection banks"]
fn official_collections_load_and_render() {
    let root = PathBuf::from(std::env::var("EMBER_LIBRARY").unwrap()).join("Artist Programs");
    let mut paths = Vec::new();
    for bank in ["Sound Collection - EP Classics", "Sound Collection - Lo-Fi Collection"] {
        let dir = root.join(bank);
        for entry in fs::read_dir(dir).unwrap().flatten() {
            if entry.path().extension().is_some_and(|x| x == "ns4p") {
                paths.push(entry.path());
            }
        }
    }
    assert_eq!(paths.len(), 96);
    let mut cache = Cache::default();
    for path in paths {
        let mut artist = Artist::load(&path, &mut cache)
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        artist.configure(artist.panel, 48000., [0.68, 0.5, 0.4, 0.5, 0.16, 0.22]);
        artist.reset();
        artist.event(144, 60, 100);
        let mut l = [0.; 512];
        let mut r = [0.; 512];
        artist.render(&mut l, &mut r, 0.68, 0.16);
        assert!(l.iter().chain(r.iter()).all(|x| x.is_finite()), "{}", path.display());
        artist.event(128, 60, 0);
    }
    println!("PASS: 96 official collection Programs load and render");
}

#[test]
#[ignore = "requires local artist library"]
fn saw_reference() {
    let path = PathBuf::from(std::env::var("EMBER_LIBRARY").unwrap())
        .join("Artist Programs/Filipe Martins Sound Bank/Saw Com Sal FLP.ns4p");
    let (p, version) = parse(&path).unwrap();
    let a = &p.synth_a_performance;
    let v = &p.synth_a_voice;
    assert_eq!(
        (
            version,
            raw(a.vibrato_mode),
            raw(v.vibrato_rate),
            raw(v.vibrato_amount),
            raw(a.vibrato_delay)
        ),
        (308, 2, 74, 25, 0)
    );
    let f = &p.synth_a_fx;
    println!(
        "filter type/cut/amount/track/res {:?} reverb type/amount/color {:?}",
        (
            raw(v.filter_type),
            raw(v.filter_freq),
            raw(v.filter_env_amount),
            raw(v.filter_track),
            raw(v.filter_resonance_freq_hp)
        ),
        (
            raw(f.reverb_type),
            raw(f.reverb_amount),
            raw(f.reverb_dark_bright)
        )
    );
    assert!(f.reverb_enabled);
    assert_eq!((raw(f.reverb_type), raw(f.reverb_amount)), (6, 48));
    let mut artist = Artist::load(&path, &mut Cache::default()).unwrap();
    artist.configure(artist.panel, 48000., [0.68, 0.5, 0.4, 0.5, 0.16, 0.22]);
    let mut take = |space| {
        artist.reset();
        artist.event(144, 60, 100);
        let mut audio = vec![[0f32; 2]; 110400];
        for (i, chunk) in audio.chunks_mut(480).enumerate() {
            if i == 150 {
                artist.event(128, 60, 0);
            }
            let (mut l, mut r) = ([0.; 480], [0.; 480]);
            artist.render(&mut l, &mut r, 0.68, space);
            for ((frame, x), y) in chunk.iter_mut().zip(l).zip(r) {
                assert!(x.is_finite() && y.is_finite());
                *frame = [x, y];
            }
        }
        audio
    };
    let dry = take(0.);
    if let Some(path) = std::env::var_os("EMBER_TEST_DRY_PCM") {
        fs::write(
            path,
            dry.iter()
                .flat_map(|x| x[0].to_le_bytes())
                .collect::<Vec<_>>(),
        )
        .unwrap();
    }
    let wet = take(0.16);
    assert!(dry.iter().all(|x| x[0] == x[1]));
    assert!(wet.iter().any(|x| (x[0] - x[1]).abs() > 1e-5));
    assert!(wet == take(0.16), "FX reset changed the second render");
    let db = |frames: &[[f32; 2]]| {
        10. * (frames
            .iter()
            .map(|x| x[0] * x[0] + x[1] * x[1])
            .sum::<f32>()
            / (2 * frames.len()) as f32)
            .log10()
    };
    // Approximate dry levels relative to the first 200 ms, measured on OS 1.66.
    let level = db(&dry[..9600]);
    for (index, target) in [(2, -1.65), (6, -10.51), (10, -25.78), (14, -41.95)] {
        let measured = db(&dry[4800 * index..4800 * (index + 1)]) - level;
        assert!(
            (measured - target).abs() < 3.,
            "100ms window {index} measured {measured} dB"
        );
    }
    let tail = db(&wet[76800..86400]) - db(&wet[..9600]);
    assert!((-45. ..-33.).contains(&tail), "tail {tail} dB");
}
