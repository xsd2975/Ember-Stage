use super::*;

fn setup(mask: u8, edits: &[usize]) -> Box<Artist> {
    let mut edit = Edit {
        force: mask,
        ..Edit::default()
    };
    for bit in edits {
        edit.delta[bit / 8] ^= 128 >> (bit % 8);
    }
    let mut a = Box::new(
        Artist::prepare(
            Path::new("Ember/Init Tine.init"),
            &mut Cache::default(),
            &mut edit,
        )
        .unwrap(),
    );
    a.panel.masks = [mask; 2];
    a.configure(a.panel, 48000., [0.68, 0.5, 0.4, 0.5, 0.16, 0.22]);
    a
}

fn route(a: &mut Artist, global: u8, aux: u8, curve: u8, layers: [u8; 7], out: bool) {
    unsafe { em_midi_route(a, aux, curve, global, 16, layers.as_ptr(), out as u8) }
}

fn piano(a: &Artist, bank: usize) -> &Engine {
    a.banks[bank].as_deref().unwrap()
}

fn notes(a: &Artist, bank: usize) -> Vec<(u8, u8, u8)> {
    let mut v: Vec<_> = piano(a, bank)
        .voices
        .iter()
        .filter(|v| v.held)
        .map(|v| (v.channel, v.key, v.vel))
        .collect();
    v.sort();
    v
}

#[test]
fn global_layer_and_section_do_not_steal_other_channels() {
    let mut a = setup(3, &[]);
    route(&mut a, OMNI, 0, 1, [2, 3, 0, 0, 0, 0, 0], false);
    a.event(0x91, 60, 101);
    a.event(0x92, 60, 102);
    a.event(0x93, 60, 103);
    assert_eq!(notes(&a, 0), [(1, 60, 101), (3, 60, 103)]);
    assert_eq!(notes(&a, 1), [(2, 60, 102), (3, 60, 103)]);
    route(&mut a, 0, 0, 1, [4, 4, 0, 0, 0, 0, 0], false);
    a.event(0x81, 60, 55);
    a.event(0x92, 60, 0);
    a.event(0x90, 61, 105);
    assert_eq!(notes(&a, 0), [(3, 60, 103)]);
    assert_eq!(notes(&a, 1), [(3, 60, 103)]);
    a.event(0x83, 60, 0);
    a.route.splits = [Some(Split { note: 60, width: 0 }), None, None];
    a.route.zones[2] = 1;
    a.route.zones[3] = 14;
    a.event(0x93, 61, 95);
    em_local_event(&mut a, 0x90, 61, 92);
    assert_eq!(notes(&a, 0), [(3, 61, 95)]);
    assert_eq!(notes(&a, 1), [(0, 61, 92), (3, 61, 95)]);
}

#[test]
fn aux_velocity_transpose_and_original_key_release() {
    // Program transpose +5, Transpose MIDI at Out.
    let mut a = setup(3, &[62, 64, 66]);
    assert_eq!(a.transpose, 5);
    route(&mut a, 1, 2, 0, [0; 7], true);
    a.event(0x90, 60, 64);
    em_local_event(&mut a, 0x90, 61, 64);
    a.event(0x9f, 60, 64);
    assert_eq!(notes(&a, 0), [(0, 60, 64), (0, 66, 64)]);
    assert_eq!(notes(&a, 1), [(15, 65, 80)]);
    route(&mut a, 1, 2, 2, [0; 7], false);
    a.event(0x9f, 61, 64);
    assert_eq!(notes(&a, 1), [(15, 65, 80), (15, 66, 48)]);
    let mut edited = setup(3, &[]);
    em_inherit_edit(&mut edited, &mut a, 0);
    assert_eq!(notes(&edited, 1), [(15, 65, 80), (15, 66, 48)]);
    route(&mut edited, 0, 0, 1, [0; 7], false);
    for key in [60, 61] {
        edited.event(0x80, key, 0);
        edited.event(0x8f, key, 0);
    }
    assert!(notes(&edited, 0).is_empty() && notes(&edited, 1).is_empty());
}

#[test]
fn system_tuning_is_additive_and_respects_transpose_at_output() {
    let mut a = setup(127, &[62, 64, 66]); // Program +5
    em_tuning(&mut a, -3, 50);
    route(&mut a, 1, 2, 1, [0; 7], false);
    a.event(0x90, 60, 100);
    a.event(0x9f, 60, 110);
    for i in 0..7 {
        let ch = if UI[i] == 1 { 15 } else { 0 };
        assert_eq!(a.midi.pitches[i][ch][60], 62);
    }
    a.render(&mut [0.; 128], &mut [0.; 128], 1., 0.);
    assert!((piano(&a, 0).pitch_ratio - 2f64.powf(50. / 1200.)).abs() < 1e-10);
    em_tuning(&mut a, 10, -55);
    assert_eq!(a.midi.global_transpose, 6);
    assert_eq!(a.midi.fine_semitones, -0.5);
    a.event(0x80, 60, 0);
    a.event(0x8f, 60, 0);
    assert!(notes(&a, 0).is_empty() && notes(&a, 1).is_empty());
    route(&mut a, 1, 2, 1, [0; 7], true);
    a.event(0x90, 60, 100);
    a.event(0x9f, 60, 101);
    em_local_event(&mut a, 0x90, 61, 102);
    assert_eq!(notes(&a, 0), [(0, 60, 100), (0, 72, 102)]);
    assert_eq!(notes(&a, 1), [(15, 71, 101)]);
}

#[test]
fn aux_pedals_bend_and_handoff_are_scoped_to_their_layers() {
    let mut a = setup(3, &[]);
    a.sustain[3] = false;
    route(&mut a, 1, 2, 1, [0; 7], false);
    a.event(0x9f, 61, 95);
    a.event(0xb0, 64, 127);
    assert!(piano(&a, 0).pedal && !piano(&a, 1).pedal);
    a.event(0xbf, 64, 80);
    a.event(0xbf, 66, 127);
    a.event(0xbf, 67, 127);
    a.event(0xef, 0, 96);
    a.event(0x8f, 61, 0);
    assert_eq!(a.midi.bend, [0., 0., 0., 0.5, 0., 0., 0.]);
    assert!(piano(&a, 1).voices.iter().any(|v| v.captured));
    assert!(piano(&a, 1).mechanics.as_ref().unwrap().soft);
    assert!(!piano(&a, 0).mechanics.as_ref().unwrap().soft);
    let mut b = setup(3, &[]);
    em_follow_controls(&mut b, &mut a, 127, 127, 127);
    b.event(0xb0, 64, 0);
    assert!(!piano(&b, 0).pedal && piano(&b, 1).pedal);
    assert_eq!(piano(&b, 1).mechanics.as_ref().unwrap().depth, 80);
    assert_eq!(b.midi.bend[3], 0.5);
    b.event(0xbf, 64, 0);
    assert!(!piano(&b, 1).pedal);
    a.event(0xbf, 64, 0);
    a.event(0xbf, 66, 0);
    assert!(piano(&a, 1).voices.iter().all(|v| !v.pedal && !v.captured));
    assert!(piano(&a, 0).pedal);
    a.reset();
    assert_eq!(a.midi.bend, [0.; 7]);
    assert!(!piano(&a, 0).pedal);
}

#[test]
fn aux_and_direct_masks_use_panel_order_for_organ_and_synth() {
    let mut a = setup(127, &[]);
    route(&mut a, OMNI, 16 | 64, 1, [0, 0, 2, 3, 0, 2, 0], false);
    let active = |a: &Artist, ch: usize| -> u8 {
        UI.iter().enumerate().fold(0, |mask, (i, ui)| {
            mask | (u8::from(a.midi.pitches[i][ch][60] == 60) << ui)
        })
    };
    for ch in [0, 1, 2, 15] {
        a.event(0x90 | ch, 60, 100);
    }
    assert_eq!(active(&a, 0), 127 & !(16 | 64));
    assert_eq!(active(&a, 1), 4 | 32);
    assert_eq!(active(&a, 2), 8);
    assert_eq!(active(&a, 15), 16 | 64);
    a.event(0xbf, 64, 127);
    a.event(0x8f, 60, 0);
    assert_eq!(a.org_hold[1][60], 1 << 15);
    a.event(0xbf, 64, 0);
    assert_eq!(a.org_hold[1][60], 0);
    assert!(a.hold[2].chord.is_empty());
}

#[test]
fn extern_layers_never_instantiate_or_trigger_internal_voices() {
    for sample in [false, true] {
        let mut bits = vec![363 * 8 + 80];
        if sample {
            bits.push(363 * 8);
        }
        let mut a = setup(4, &bits);
        assert_eq!(a.panel.kinds[2], EXTERN_KIND);
        assert!(a.oscillators[0].is_none() && a.banks[2].is_none());
        a.event(0x90, 60, 100);
        assert!(a.hold[0].chord.is_empty());
        let mut l = [1.; 512];
        let mut r = [1.; 512];
        a.render(&mut l, &mut r, 0.68, 0.16);
        assert!(l.iter().chain(&r).all(|&v| v == 0.));
    }
}
