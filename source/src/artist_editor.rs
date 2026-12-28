// Prepared on the loader thread. The host stores only the XOR against a
// checksum-validated factory program, plus any local sample substitutions.
struct Edit {
    version: u32,
    force: u8,
    zones: [u8; 7],
    base: [u8; 824],
    delta: [u8; 824],
    paths: [PathBuf; 7],
}
impl Default for Edit {
    fn default() -> Self {
        Self {
            version: 0,
            force: 0,
            zones: [0; 7],
            base: [0; 824],
            delta: [0; 824],
            paths: Default::default(),
        }
    }
}
#[repr(C)]
#[derive(Default)]
struct PianoInfo {
    version: u16,
    class: u8,
    flags: u8,
}
#[repr(C)]
pub struct EditIo {
    version: u32,
    force: u8,
    zones: [u8; 7],
    base: [u8; 824],
    delta: [u8; 824],
    names: [[u8; 512]; 7],
    pianos: [PianoInfo; 2],
}
#[no_mangle]
pub unsafe extern "C" fn em_prepare_edit(
    file: *const c_char,
    cache: &mut Cache,
    out: &mut Panel,
    io: &mut EditIo,
    paths: *const *const c_char,
    organ_options: u8,
    low_memory: &mut u8,
) -> *mut Artist {
    *low_memory = 0;
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let path = CStr::from_ptr(file).to_str().ok()?;
        let mut edit = Edit {
            force: io.force,
            delta: io.delta,
            ..Edit::default()
        };
        for (i, dest) in edit.paths.iter_mut().enumerate() {
            *dest = PathBuf::from(CStr::from_ptr(*paths.add(i)).to_str().ok()?);
        }
        let mut a = Artist::prepare(Path::new(path), cache, &mut edit)
            .inspect_err(|err| *low_memory = u8::from(err == LOW_MEMORY))
            .ok()?;
        // Fresh Program requests use bit 7. Host/Ember saves have an explicit
        // override, including zero and legacy setups with Poly on only A or B.
        if organ_options & 0x80 == 0 {
            a.organ_options = organ_options & 63;
        }
        if io.version != 0 && io.version != edit.version {
            return None;
        }
        io.version = edit.version;
        io.base = edit.base;
        io.zones = edit.zones;
        for (slot, p) in io.names.iter_mut().zip(edit.paths) {
            slot.fill(0);
            if let Some(name) = p.to_str() {
                if name.len() < slot.len() {
                    slot[..name.len()].copy_from_slice(name.as_bytes());
                }
            }
        }
        // Use the decoded bank. Avoid reopening the original on the UI thread
        // when the samples were supplied by the SSD mirror or PCM cache.
        io.pianos = std::array::from_fn(|i| {
            a.banks[i].as_ref().map_or_else(PianoInfo::default, |bank| {
                let p = &bank.piano;
                let pedal = bank.map.chunks_exact(3).any(|zones| !zones[1].is_empty());
                PianoInfo {
                    version: p.file_version,
                    class: p.class,
                    flags: 1 | (u8::from(p.v6) << 1) | (u8::from(pedal) << 2),
                }
            })
        });
        *out = a.panel;
        Some(Box::into_raw(Box::new(a)))
    }))
    .ok()
    .flatten()
    .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "C" fn em_organ_options(a: &Artist) -> u8 {
    a.organ_options
}

// Called under the processor callback lock. No allocation, file I/O or
// dropping the outgoing program here. Only carry compatible live voices.
#[no_mangle]
pub extern "C" fn em_inherit_edit(new: &mut Artist, old: &mut Artist, changed: u8) {
    use std::mem::swap;
    new.sr = old.sr;
    swap(&mut new.clock, &mut old.clock);
    new.cc = old.cc;
    swap(&mut new.midi, &mut old.midi);
    new.vib_pedal = old.vib_pedal;
    new.pump_down = old.pump_down;
    new.swell = old.swell;
    new.pedal_gain = old.pedal_gain;
    new.sound = old.sound;
    new.speed_override = old.speed_override.filter(|_| {
        new.p.rotary_speaker_slow_fast.to_bits() == old.p.rotary_speaker_slow_fast.to_bits()
    });
    new.sends = old.sends;
    new.outputs.cabinet = old.outputs.cabinet;
    // Keep an already running motor unless this edit supplies the bank
    // for the first time. The outgoing Artist is retired off-thread.
    if old.cabinet.has_bank() || !new.cabinet.has_bank() {
        swap(&mut new.cabinet, &mut old.cabinet);
    }
    if new.p.fx_enabled == old.p.fx_enabled {
        swap(&mut new.buses, &mut old.buses);
        // Keep the new loader's cabinet bank, including when the edit just
        // enabled an amp for the first time. No Arc drops on the callback.
        for (next, prior) in new.buses.iter_mut().zip(&mut old.buses) {
            swap(&mut next.speakers, &mut prior.speakers);
        }
        if let (Some((_, a)), Some((_, b))) = (&mut new.master, &mut old.master) {
            new.outputs.returns = old.outputs.returns;
            swap(a, b);
        }
    }
    let mut kept = [false; 3];
    let mut restart = [false; 3];
    for i in 0..7 {
        // Preserve Extern sequences across rate, pattern and unrelated edits.
        // The host releases/reseeds held notes when switching generator modes.
        if i >= 4 && new.panel.kinds[UI[i]] == EXTERN_KIND && old.panel.kinds[UI[i]] == EXTERN_KIND
        {
            let j = i - 4;
            swap(&mut new.arps[j], &mut old.arps[j]);
            kept[j] = true;
            continue;
        }
        if changed & (1 << UI[i]) != 0 || new.panel.kinds[UI[i]] == 0 || old.panel.kinds[UI[i]] == 0
        {
            new.forget_input(i);
            continue;
        }
        if i < 2 {
            if new.organs[i].is_some() && old.organs[i].is_some() {
                swap(&mut new.organs[i], &mut old.organs[i]);
                swap(&mut new.org_hold[i], &mut old.org_hold[i]);
            }
            continue;
        }
        if i >= 4 {
            let j = i - 4;
            let a = [
                &new.p.synth_a_performance,
                &new.p.synth_b_performance,
                &new.p.synth_c_performance,
            ][j];
            let b = [
                &old.p.synth_a_performance,
                &old.p.synth_b_performance,
                &old.p.synth_c_performance,
            ][j];
            if a.samples_analog != b.samples_analog
                || a.extern_enabled
                || b.extern_enabled
                || new.mono[j].is_some() != old.mono[j].is_some()
            {
                new.forget_input(i);
                continue;
            }
            kept[j] = true;
            new.lfo[j].follow(&old.lfo[j]);
            if a.arpeggiator_run_enabled != b.arpeggiator_run_enabled
                || (a.arpeggiator_run_enabled && raw(a.arpeggiator_mode) != raw(b.arpeggiator_mode))
            {
                // The old voices belong to a different note generator.
                // Restart from the input chord, never the last generated step.
                restart[j] = true;
                new.arps[j].restart_from(&old.arps[j]);
                continue;
            }
            swap(&mut new.arps[j], &mut old.arps[j]);
            if let (Some(s), Some(t)) = (&mut new.mono[j], &mut old.mono[j]) {
                s.inherit(t)
            }
            if let (Some(s), Some(t)) = (&mut new.oscillators[j], &mut old.oscillators[j]) {
                s.inherit(t)
            }
        }
        if let (Some(s), Some(t)) = (&mut new.banks[i - 2], &mut old.banks[i - 2]) {
            swap(&mut s.voices, &mut t.voices);
            swap(&mut s.strike_id, &mut t.strike_id);
            if let (Some(next), Some(prior)) = (&mut s.sample_player, &mut t.sample_player) {
                next.inherit(prior);
            }
            swap(&mut s.mechanics, &mut t.mechanics);
            s.pedal = t.pedal;
            s.sostenuto = t.sostenuto;
            s.smooth = t.smooth;
            s.tone = t.tone;
            s.key_up = t.key_up;
            if i < 4 && s.piano.class == t.piano.class {
                s.piano.inherit(&t.piano);
            }
        }
    }
    if new.lfo_group {
        let leader = (0..3)
            .find(|j| new.panel.kinds[UI[4 + j]] != 0)
            .unwrap_or(0);
        if leader != 0 {
            new.lfo.swap(0, leader);
        }
        let (first, rest) = new.lfo.split_at_mut(1);
        for lfo in rest {
            lfo.follow(&first[0]);
        }
        if leader != 0 {
            new.lfo.swap(0, leader);
        }
    }
    new.inherit_hold(old, kept, restart);
    new.refresh_devices(false);
}

#[test]
#[ignore = "requires local artist banks"]
fn panel_edits_keep_sounding_voices() {
    assert_eq!(std::mem::size_of::<EditIo>(), 5252);
    let file = files()
        .into_iter()
        .find(|p| p.ends_with("VibraFlare BC.ns4p"))
        .unwrap();
    let mut cache = Cache::default();
    let mut edit = Edit::default();
    let mut old = Artist::prepare(&file, &mut cache, &mut edit).unwrap();
    let mut panel = old.panel;
    panel.scene = 0;
    panel.masks = [4, 4];
    let params = [0.68, 0.5, 0.4, 0.5, 0.16, 0.22];
    old.configure(panel, 48000., params);
    old.event(144, 60, 105);
    let mut l = [0.; 512];
    let mut r = [0.; 512];
    for _ in 0..10 {
        old.render(&mut l, &mut r, 0.68, 0.16);
    }
    let mut same = Artist::prepare(&file, &mut cache, &mut edit).unwrap();
    let mut dry = Edit::default();
    dry.delta[347 / 8] = 128 >> (347 % 8);
    let mut bypass = Artist::prepare(&file, &mut cache, &mut dry).unwrap();
    assert!(same.p.fx_enabled && !bypass.p.fx_enabled);
    em_inherit_edit(&mut same, &mut old, 0);
    same.configure(panel, 48000., params);
    same.render(&mut l, &mut r, 0.68, 0.16);
    assert!(l.iter().any(|x| x.abs() > 1e-5));
    em_inherit_edit(&mut bypass, &mut same, 0);
    bypass.configure(panel, 48000., params);
    bypass.render(&mut l, &mut r, 0.68, 0.16);
    assert!(l.iter().any(|x| x.abs() > 1e-5));
    assert!(l.iter().chain(&r).all(|x| x.is_finite()));
    bypass.event(128, 60, 0);
    bypass.reset();
    bypass.render(&mut l, &mut r, 0.68, 0.16);
    assert!(l.iter().chain(&r).all(|x| x.abs() < 1e-7));
}
