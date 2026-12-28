// A synthetic program with a stable base for saved edit deltas. No vendor
// program file is required. Keep the two parent components for OS wave lookup.
const INIT_PIANO: &str = "Piano Library/Grand Piano/P0005 - White Grand M 6.3.npno";

// Empty paths identify bundled fixtures. Reuse immutable PCM while
// cloning a fresh voice pool for every layer and edit.
fn init_demo(synth: bool) -> Result<Box<Engine>, String> {
    static PIANO: OnceLock<Option<Box<Engine>>> = OnceLock::new();
    static PAD: OnceLock<Option<Box<Engine>>> = OnceLock::new();
    let template = if synth {
        PAD.get_or_init(|| {
            Engine::load_synth(include_bytes!(
                "../../../drawbar/crates/drawbar-format/tests/fixtures/demo/drawbar-pad.nsmp4"
            ))
            .map(Box::new)
        })
    } else {
        PIANO.get_or_init(|| {
            Engine::load(include_bytes!(
                "../../../drawbar/crates/drawbar-format/tests/fixtures/demo/drawbar-tine.npno"
            ))
            .map(Box::new)
        })
    };
    template
        .clone()
        .ok_or_else(|| "Invalid bundled sound".into())
}

fn init_data() -> Vec<u8> {
    let mut data = vec![0; 868];
    let mut set = |pos: usize, width: usize, value: u8| {
        for i in 0..width {
            let bit = pos + i;
            if value & (1 << (width - 1 - i)) != 0 {
                data[44 + bit / 8] |= 128 >> (bit % 8);
            }
        }
    };
    // Same full-range piano in both scenes. Other layers can be dialled
    // in before activation. All controller deltas must start at neutral.
    for i in [317, 320, 347, 1482, 1485] {
        set(i, 1, 1);
    }
    set(67, 8, 90);
    set(484, 7, 20);
    for base in [406, 437, 1486, 1517, 2666, 2697, 2728] {
        set(base, 7, if base == 1486 { 127 } else { 88 });
        for j in 0..3 {
            set(base + 7 + j * 8, 8, 127);
        }
    }
    for b in [68 * 8, 99 * 8] {
        set(b, 4, 5);
        set(b + 12, 1, 1);
        for bar in 0..9 {
            let pos = b + 32 + bar * 19;
            if bar < 3 {
                set(pos, 4, 8);
            }
            for j in 0..3 {
                set(pos + 4 + j * 5, 5, 8);
            }
        }
    }
    for b in [198 * 8, 210 * 8] {
        set(b, 4, 5);
        set(b + 9, 1, 1);
        set(b + 53, 1, 1);
    }
    for b in [363 * 8, 414 * 8, 465 * 8] {
        set(b, 1, 1);
        set(b + 50, 4, 5);
        set(b + 58, 1, 1);
        set(b + 59, 4, 1);
        set(b + 63, 1, 1);
        set(b + 126, 1, 1);
        set(b + 167, 7, 54);
        set(b + 198, 4, 14);
        for pos in [139, 174, 307, 338] {
            for j in 0..3 {
                set(b + pos + 8 * j, 8, 127);
            }
        }
    }
    for b in [516 * 8, 564 * 8, 612 * 8] {
        for (pos, value) in [
            (70, 59),
            (125, 64),
            (156, 32),
            (187, 4),
            (194, 127),
            (201, 42),
            (213, 108),
            (317, 67),
            (333, 74),
        ] {
            set(b + pos, 7, value);
        }
        set(b + 210, 3, 1);
        set(b + 275, 2, 2);
        set(b + 332, 1, 1);
        set(b + 340, 6, 25);
        for pos in [24, 91, 132, 163, 220, 251, 286] {
            for j in 0..3 {
                set(b + pos + 8 * j, 8, 127);
            }
        }
    }
    for b in [130, 222, 277, 660, 715, 770] {
        for (pos, value) in [
            (2, 57),
            (33, 42),
            (69, 56),
            (100, 44),
            (157, 64),
            (188, 12),
            (224, 36),
            (234, 74),
            (293, 29),
            (328, 44),
            (364, 24),
        ] {
            set(b * 8 + pos, 7, value);
        }
        for pos in [9, 40, 76, 107, 164, 195, 248, 300, 335, 371] {
            for j in 0..3 {
                set(b * 8 + pos + 8 * j, 8, 127);
            }
        }
    }
    data
}

/// Supply the unedited Program body for legacy host state migration.
/// # Safety
/// The host must provide a writable buffer of 824 bytes.
#[no_mangle]
pub unsafe extern "C" fn em_init_base(base: *mut u8) {
    slice::from_raw_parts_mut(base, 824).copy_from_slice(&init_data()[44..]);
}

#[test]
fn init_program_is_piano_only_and_morph_neutral() {
    let data = init_data();
    let p = Program::try_from(<[u8; 824]>::try_from(&data[44..]).unwrap()).unwrap();
    let route = routing(&p);
    for scene in route.scenes {
        assert_eq!(scene.layers, 4);
    }
    assert_eq!(route.zones, [15; 7]);
    assert_eq!(raw(p.piano_a_volume), 127);
    assert_eq!(raw(p.piano_a_volume_wheel), 127);
    assert_eq!(raw(p.organ_a.drawbar_1_wheel), 8);
    assert!(p.piano_a.sustain_pedal_enabled);
}

#[test]
fn init_tine_can_activate_each_layer_without_a_library() {
    assert_eq!(std::mem::size_of::<EditIo>(), 5252);
    let file = Path::new("Ember/Init Tine.init");
    let mut cache = Cache::default();
    let mut edit = Edit {
        force: 127,
        ..Edit::default()
    };
    let mut a = Artist::prepare(file, &mut cache, &mut edit).unwrap();
    let mut panel = a.panel;
    assert_eq!(panel.masks, [1, 1]);
    assert_eq!(&panel.kinds[..2], &[7, 7]);
    assert!([2, 5, 6].iter().all(|&i| panel.kinds[i] >= 9));
    assert!(edit.paths.iter().all(|p| p.as_os_str().is_empty()));
    for layer in 0..7 {
        a.reset();
        panel.masks = [1 << layer; 2];
        a.configure(panel, 48000., [0.68, 0.5, 0.4, 0.5, 0.16, 0.22]);
        a.event(144, 60, 110);
        let mut peak = 0f32;
        let mut l = [0.; 512];
        let mut r = [0.; 512];
        for _ in 0..12 {
            a.render(&mut l, &mut r, 0.68, 0.16);
            for x in l.iter().chain(&r) {
                assert!(x.is_finite());
                peak = peak.max(x.abs());
            }
        }
        assert!(peak > 1e-5, "silent layer {layer}");
    }
    edit.paths[0] = PathBuf::from("missing-piano.npno");
    assert!(Artist::prepare(file, &mut cache, &mut edit).is_err());
}

#[test]
fn init_tine_migrated_sample_split_and_scenes() {
    let mut edit = Edit {
        force: 15,
        ..Edit::default()
    };
    let mut base = [0; 824];
    unsafe { em_init_base(base.as_mut_ptr()) };
    let mut set = |bit: usize, width: usize, value: u8| {
        for i in 0..width {
            let mask = 128 >> ((bit + i) % 8);
            let byte = (bit + i) / 8;
            let enabled = value & (1 << (width - i - 1)) != 0;
            if enabled != (base[byte] & mask != 0) {
                edit.delta[byte] |= mask;
            }
        }
    };
    // Middle split C4, six semitones. Upper piano A, lower piano B + pad.
    set(40, 4, 10);
    set(48, 4, 4);
    set(58, 2, 1);
    set(198 * 8, 4, 10);
    set(210 * 8, 4, 0);
    set(363 * 8 + 50, 4, 0);
    // Disable A resonance, enable Sample A with mode 2 and one-shot.
    set(198 * 8 + 53, 1, 0);
    set(363 * 8, 1, 0);
    set(516 * 8 + 117, 2, 3);
    set(516 * 8 + 347, 1, 1);
    let mut a = Artist::prepare(
        Path::new("Ember/Init Tine.init"),
        &mut Cache::default(),
        &mut edit,
    )
    .unwrap();
    let mut panel = a.panel;
    assert_eq!(edit.base, base);
    assert_eq!(panel.split, [0, 60, 0]);
    assert_eq!(panel.kinds[2], 8);
    assert_eq!(edit.zones, [12, 3, 3, 15, 15, 15, 15]);
    let bank = |i: usize| a.banks[i].as_ref().unwrap();
    assert!(!bank(0).resonance && bank(1).resonance);
    assert!(bank(2).one_shot);
    assert_eq!(bank(2).mode, 2);
    let held = |a: &Artist, i: usize| {
        a.banks[i]
            .as_ref()
            .unwrap()
            .voices
            .iter()
            .filter(|v| v.held)
            .count()
    };
    panel.masks = [1, 15];
    let params = [0.68, 0.5, 0.4, 0.5, 0.16, 0.22];
    a.configure(panel, 48000., params);
    a.event(144, 60, 100);
    assert_eq!((held(&a, 0), held(&a, 1)), (1, 0));
    panel.scene = 1;
    a.configure(panel, 48000., params);
    a.event(145, 60, 100);
    assert_eq!((held(&a, 0), held(&a, 1), held(&a, 2)), (2, 1, 1));
    let v = a.banks[1]
        .as_ref()
        .unwrap()
        .voices
        .iter()
        .find(|v| v.held)
        .unwrap();
    assert_eq!((v.gain, v.vel), (0.5, 100));
    panel.scene = 0;
    a.configure(panel, 48000., params);
    a.event(129, 60, 0);
    assert_eq!((held(&a, 0), held(&a, 1), held(&a, 2)), (1, 0, 0));
    a.event(176, 64, 127);
    a.event(128, 60, 0);
    assert!(a.banks[0].as_ref().unwrap().voices.iter().any(|v| v.pedal));
    a.event(176, 64, 0);
    assert!(a.banks[0]
        .as_ref()
        .unwrap()
        .voices
        .iter()
        .all(|v| !v.held && !v.pedal));
}

#[test]
#[ignore = "requires local White Grand M"]
fn init_white_grand_shares_both_pianos() {
    let root = PathBuf::from(std::env::var_os("EMBER_LIBRARY").unwrap());
    let file = root.join("Artist Programs/Ember/White Grand M.init");
    let mut edit = Edit {
        force: 2,
        ..Edit::default()
    };
    let a = Artist::prepare(&file, &mut Cache::default(), &mut edit).unwrap();
    assert_eq!(edit.paths[0], root.join(INIT_PIANO));
    assert_eq!(edit.paths[1], edit.paths[0]);
    let sample = |i: usize| &a.banks[i].as_ref().unwrap().samples[0].data;
    assert!(Arc::ptr_eq(sample(0), sample(1)));
}
