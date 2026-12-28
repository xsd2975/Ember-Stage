use super::*;

const A: usize = 363 * 8;
const V: usize = 516 * 8;
const RUN: (usize, usize, u32) = (A + 127, 1, 1);

fn synth(fields: &[(usize, usize, u32)]) -> Box<Artist> {
    let base = init_data();
    let mut edit = Edit {
        force: 4,
        ..Edit::default()
    };
    for &(pos, width, value) in fields {
        for i in 0..width {
            let byte = (pos + i) / 8;
            let mask = 128 >> ((pos + i) % 8);
            if (base[44 + byte] & mask != 0) != (value & (1 << (width - 1 - i)) != 0) {
                edit.delta[byte] |= mask;
            }
        }
    }
    let mut a = Box::new(
        Artist::prepare(
            Path::new("Ember/Init Tine.init"),
            &mut Cache::default(),
            &mut edit,
        )
        .unwrap(),
    );
    a.panel.masks = [4; 2];
    configure(&mut a);
    a
}

fn configure(a: &mut Artist) {
    a.configure(a.panel, 48000., [0.68, 0.5, 0.4, 0.5, 0.16, 0.22]);
}

fn render(a: &mut Artist, frames: usize, block: usize) -> Vec<[f32; 2]> {
    let mut l = vec![0.; frames];
    let mut r = l.clone();
    for (x, y) in l.chunks_mut(block).zip(r.chunks_mut(block)) {
        a.render(x, y, 0.68, 0.16);
    }
    l.into_iter().zip(r).map(|(x, y)| [x, y]).collect()
}

fn peak(x: &[[f32; 2]]) -> f32 {
    x.iter().flatten().map(|v| v.abs()).fold(0., f32::max)
}

fn jump(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).abs().max((a[1] - b[1]).abs())
}

#[test]
fn extern_pattern_and_poly_keep_sample_offsets_through_edits() {
    let run = |block: usize, poly: bool| {
        let fields = [
            RUN,
            (A + 80, 1, 1),
            (A + 128, 2, u32::from(poly)),
            (A + 130, 1, 1),
            (A + 131, 1, 1),
            (A + 132, 7, 0),
            (A + 163, 3, 0),
            (A + 166, 1, 0),
            (A + 167, 7, 127),
            (A + 198, 4, 2),
            (A + 202, 32, 0x40),
            (A + 234, 32, 0x32),
        ];
        let mut a = synth(&fields);
        em_extern_key(&mut a, 0, 60, 97);
        em_extern_key(&mut a, 0, 64, 97);
        let mut notes = vec![];
        let mut at = 0;
        for end in [825, 4096, 4352] {
            while at < end {
                let size = block.min(end - at);
                assert_eq!(peak(&render(&mut a, size, size)), 0.);
                let mut ptr = std::ptr::null();
                let n = em_extern_notes(&a, &mut ptr);
                for &step in unsafe { std::slice::from_raw_parts(ptr, n) } {
                    assert_eq!((step >> 16) & 3, 0);
                    notes.push((at + (step >> 18) as usize, (step >> 8) as u8, step as u8));
                }
                at += size;
            }
            if end == 825 {
                let mut updated = synth(&fields);
                em_inherit_edit(&mut updated, &mut a, 0);
                configure(&mut updated);
                a = updated;
            } else if end == 4096 {
                em_extern_key(&mut a, 0, 60, 0);
                em_extern_key(&mut a, 0, 64, 0);
            }
        }
        notes
    };
    let accent = velocity::accent(97);
    for block in [127, 512] {
        assert_eq!(
            run(block, false),
            [
                (0, 60, 97),
                (2000, 60, 0),
                (3600, 64, accent),
                (4096, 64, 0)
            ]
        );
        assert_eq!(
            run(block, true),
            [
                (0, 60, 97),
                (0, 64, 97),
                (2000, 60, 0),
                (2000, 64, 0),
                (3600, 60, accent),
                (3600, 64, accent),
                (4096, 60, 0),
                (4096, 64, 0)
            ]
        );
    }
}

#[test]
fn extern_master_clock_latch_and_route_reset() {
    let mut a = synth(&[
        RUN,
        (A + 80, 1, 1),
        (2855, 1, 1),
        (A + 126, 1, 1),
        (A + 128, 4, 0),
        (A + 132, 7, 0),
        (A + 166, 1, 1),
        (A + 167, 7, 64),
    ]);
    a.clock.host_bpm = 120.;
    a.clock.host(0.49, true, 48000.);
    em_extern_key(&mut a, 0, 52, 80);
    em_extern_key(&mut a, 0, 52, 0);
    render(&mut a, 512, 512);
    assert_eq!(a.extern_notes, [(240 << 18) | (52 << 8) | 80]);
    a.clock.host(2., true, 48000.);
    render(&mut a, 512, 512);
    assert_eq!(a.extern_notes, [52 << 8, (52 << 8) | 80]);
    em_extern_clear(&mut a, 0);
    a.clock.host(3., true, 48000.);
    render(&mut a, 512, 512);
    assert!(a.extern_notes.is_empty());
}

#[test]
fn organ_program_poly_is_shared_and_ignores_adjacent_bits() {
    assert_eq!(synth(&[]).organ_options & 3, 0);
    assert_eq!(synth(&[(511, 3, 0b010)]).organ_options & 3, 3);
    assert_eq!(synth(&[(511, 3, 0b101)]).organ_options & 3, 0);
}

#[test]
fn rotor_morph_tracks_fractional_reverse_and_summed_input() {
    let run = |fast, options, cc| {
        let mut a = synth(&[(660 * 8 + 135, 1, 1), (660 * 8 + 405, 4, 7)]);
        a.panel.rotary = 0;
        a.organ_options = options;
        configure(&mut a);
        a.event(176, 108, fast);
        a.cc = cc;
        render(&mut a, 12000, 127);
        a.cabinet.speeds()
    };
    let slow = run(0, 0, [1.; 3]);
    let fast = run(127, 0, [0.; 3]);
    let mid = run(0, 8, [0.5, 1., 1.]);
    for i in 0..2 {
        assert!((mid[i] - 0.5 * (slow[i] + fast[i])).abs() < 1e-4);
    }
    assert_eq!(mid, run(127, 16, [0., 0.5, 0.]));
    assert_eq!(mid, run(0, 40, [0.25, 1., 0.25]));
    assert_eq!(fast, run(0, 56, [0.5; 3]));
}

#[test]
fn synth_to_rotary_spins_in_silence_and_shares_controls() {
    let run = |block, close, speed, settings, change| {
        let mut a = synth(&[(660 * 8 + 135, 1, 1), (660 * 8 + 405, 4, 7)]);
        a.panel.rotary = 0;
        a.organ_options = close;
        a.sound = settings;
        configure(&mut a);
        // A Program recalled in Fast starts at its target. Measure the
        // independent acceleration controls on a live Slow -> Fast edit.
        if change {
            a.event(176, 108, 0);
            render(&mut a, 4800, block);
        }
        a.event(176, 108, speed);
        render(&mut a, 24000, block);
        let speeds = a.cabinet.speeds();
        assert_eq!(speeds[1] > 1., speed == 127);
        a.event(144, 60, 110);
        let y = render(&mut a, 12000, block);
        assert!(y.iter().any(|x| (x[0] - x[1]).abs() > 1e-5));
        (speeds, y)
    };
    let (speeds, y) = run(127, 0, 127, [0; 9], true);
    let (recalled, fast) = run(127, 0, 127, [0; 9], false);
    assert!(recalled[0] > speeds[0] && recalled[1] > speeds[1]);
    let difference = |x: Vec<[f32; 2]>| {
        x.into_iter()
            .zip(&y)
            .map(|(a, b)| jump(a, *b))
            .fold(0., f32::max)
    };
    assert!(difference(fast) > 1e-5);
    assert!(difference(run(512, 0, 127, [0; 9], true).1) < 1e-5);
    assert!(difference(run(127, 4, 127, [0; 9], true).1) > 1e-5);
    assert!(difference(run(127, 0, 0, [0; 9], true).1) > 1e-5);
    for k in 2..=6 {
        let mut settings = [0; 9];
        settings[k] = 1;
        let (changed, x) = run(127, 0, 127, settings, true);
        assert_eq!(changed[0] > speeds[0], k == 3 || k == 4);
        assert_eq!(changed[1] > speeds[1], k == 5 || k == 6);
        assert!(difference(x) > 1e-5);
    }
}

#[test]
fn live_run_and_mode_changes_keep_input_and_release() {
    for analog in [1, 0] {
        let mut a = synth(&[(A, 1, analog)]);
        a.event(146, 49, 110);
        for (run, mode) in [(1, 0), (1, 1), (1, 2), (0, 2), (0, 0)] {
            let x = render(&mut a, 5351, 127);
            let mut b = synth(&[(A, 1, analog), (A + 127, 1, run), (A + 128, 2, mode)]);
            em_inherit_edit(&mut b, &mut a, 0);
            configure(&mut b);
            let y = render(&mut b, 1201, 128);
            let edge = jump(*x.last().unwrap(), y[0]);
            eprintln!(
                "analog={analog} run={run} mode={mode} jump={edge} peak={} after={}",
                peak(&x),
                peak(&y[600..])
            );
            assert!(peak(&x) > 1e-5 && edge < 0.1 * peak(&x));
            assert!(peak(&y[600..]) > 1e-5);
            a = b;
        }
        a.event(130, 49, 0);
        assert!(peak(&render(&mut a, 48000, 512)[47000..]) < 1e-5);
    }
}

#[test]
fn gate_audio_matches_across_host_blocks() {
    let run = |block, env| {
        let mut a = synth(&[RUN, (A + 128, 2, 2), (A + 132, 7, env)]);
        a.event(144, 49, 110);
        render(&mut a, 32000, block)
    };
    let soft = run(127, 0);
    let mid = run(127, 64);
    let hard = run(127, 127);
    let tail = |x: &Vec<[f32; 2]>| peak(&x[8400..9000]);
    assert!(tail(&soft) > tail(&mid) && tail(&mid) > tail(&hard));
    // At the fastest setting the measured time constant is 0.635 ms.
    assert!(peak(&hard[8100..8200]) > 1e-5);
    assert!(peak(&hard[8400..12000]) < 1e-6);
    for (env, x) in [(0, soft), (64, mid), (127, hard)] {
        let y = run(512, env);
        let diff = x.iter().zip(y).map(|(&a, b)| jump(a, b)).fold(0., f32::max);
        assert!(peak(&x) > 1e-4 && diff < 1e-6, "gate error {diff}");
    }
}

#[test]
fn gate_env_responds_to_morph_during_a_step() {
    let mut a = synth(&[RUN, (A + 128, 2, 2), (A + 132, 7, 0), (A + 139, 8, 254)]);
    a.event(144, 49, 110);
    render(&mut a, 7900, 127);
    a.event(176, 1, 127);
    let x = render(&mut a, 2000, 512);
    assert!(peak(&x[..100]) > 1e-5 && peak(&x[500..]) < 1e-6);
}

#[test]
fn cc87_triggers_only_on_rising_edges() {
    for (sync, reference) in [
        (0, [0.643, 0.334, 0.053, 0.048, 0.184, 0.794, 0.996]),
        (1, [0.643, 0.335, 0.079, 0.098, 0.413, 0.999, 1.000]),
    ] {
        let run = |events: &[(usize, u8)]| {
            let f = 660 * 8;
            let mut a = synth(&[
                (f, 1, 1),
                (f + 1, 1, sync),
                (f + 2, 7, 127),
                (f + 33, 7, 127),
                (f + 64, 4, 11),
            ]);
            a.event(144, 49, 110);
            let mut x = vec![];
            for &(at, v) in events {
                x.extend(render(&mut a, at - x.len(), 128));
                a.event(176, 87, v);
            }
            x.extend(render(&mut a, 30000 - x.len(), 128));
            x
        };
        let dry = run(&[]);
        let one = run(&[(1024, 64)]);
        assert!(one == run(&[(1024, 127), (2048, 90), (12288, 127)]));
        let two = run(&[(1024, 127), (1024, 63), (12288, 127)]);
        assert_eq!(one[..1024], dry[..1024]);
        // At 48 kHz, reference gains from the isolated synth Pump PED at
        // Rate/Amount 127 and clocked at 16 Hz (120 BPM, fastest division).
        // The initial pole takes about 4.6 ms per e-fold.
        // Regress the stereo output against dry in a short window to avoid
        // looking at the instantaneous ratio near an oscillator zero.
        for (audio, start) in [(&one, 1024), (&two, 12288)] {
            for (ms, expected) in [2, 5, 15, 20, 40, 80, 100].into_iter().zip(reference) {
                let at = start + ms * 48;
                let window = at - 5..at + 6;
                let x = &dry[window.clone()];
                let energy: f32 = x.iter().flatten().map(|v| v * v).sum();
                let dot: f32 = x
                    .iter()
                    .flatten()
                    .zip(audio[window].iter().flatten())
                    .map(|(v, w)| v * w)
                    .sum();
                let gain = dot / energy;
                assert!(
                    (gain - expected).abs() < 0.018,
                    "CC87 {start}+{ms} ms: {gain}"
                );
            }
            let trough = start + 720..start + 864;
            assert!(peak(&audio[trough.clone()]) < peak(&dry[trough]) * 0.1);
        }
        assert!(one[10000..] == dry[10000..]);
        assert!(two[22000..] == dry[22000..]);
    }
}

#[test]
fn separate_arp_lanes_mix_back_to_center_and_keep_both_tails() {
    for analog in [0, 1] {
        let run = |pattern| {
            let mut a = synth(&[
                RUN,
                (A, 1, analog),
                (347, 1, 0),
                (A + 130, 1, 1),
                (A + 131, 1, 1),
                (A + 167, 7, 96),
                (A + 266, 32, pattern),
                (V + 201, 7, 105),
            ]);
            // Keep the sampled Init voice below its post-mix soft clip.
            if let Some(bank) = &mut a.banks[2] {
                bank.p[0] = 0.02;
                bank.smooth = 0.02 * 0.54;
            }
            a.event(144, 49, 110);
            render(&mut a, 12000, 127)
        };
        let both = run(0);
        let ping = run(0x99999999);
        let pong = run(0x66666666);
        let lane = |s: &[[f32; 2]], i| s.iter().map(|x| x[i]).map(f32::abs).fold(0., f32::max);
        assert!(lane(&ping[..4000], 0) > 1e-5 && lane(&ping[..4000], 1) < 1e-8);
        for i in 0..2 {
            assert!(
                lane(&ping[5100..6500], i) > 1e-5,
                "analog {analog}, lane {i}"
            );
        }
        // Sum each channel separately so a stereo sample need not be mono.
        let residual = both
            .iter()
            .zip(ping)
            .zip(pong)
            .map(|((b, p), q)| jump(*b, [p[0] + q[0], p[1] + q[1]]))
            .fold(0., f32::max);
        assert!(
            residual < peak(&both) * 1e-4,
            "analog {analog}, residual {residual}, peak {}",
            peak(&both)
        );
    }
}

#[test]
fn first_mono_change_follows_the_same_deadline_across_blocks_and_edits() {
    for mode in [1, 2] {
        let fields = [(A, 1, 1), (A + 69, 2, mode), (A + 73, 7, 50), (347, 1, 0)];
        let run = |block, edit, change| {
            let mut a = synth(&fields);
            a.event(144, 60, 100);
            render(&mut a, 1500, block);
            if change {
                a.event(144, 72, 100);
            }
            let mut x = render(&mut a, 144, block);
            if change {
                a.event(144, 67, 100);
            }
            if edit {
                let mut b = synth(&fields);
                em_inherit_edit(&mut b, &mut a, 0);
                configure(&mut b);
                a = b;
            }
            x.extend(render(&mut a, 2000, block));
            x
        };
        let expected = run(127, false, true);
        let baseline = run(127, false, false);
        assert_eq!(&expected[..240], &baseline[..240]);
        assert_ne!(&expected[250..500], &baseline[250..500]);
        for (block, edit) in [(19, true), (512, false)] {
            let actual = run(block, edit, true);
            let err = actual
                .iter()
                .zip(&expected)
                .map(|(a, b)| jump(*a, *b))
                .fold(0., f32::max);
            assert!(err < 1e-5, "mode {mode}, block {block}, err {err}");
        }
    }
}

#[test]
fn ping_pong_pan_does_not_cut_the_previous_step() {
    for fx in [1, 0] {
        let mut a = synth(&[
            RUN,
            (347, 1, fx),
            (A + 130, 1, 1),
            (A + 234, 32, 0x55555555),
            (A + 266, 32, 0x99999999),
        ]);
        a.event(144, 49, 110);
        let x = render(&mut a, 48000, 128);
        let edge = (1..4)
            .map(|i| jump(x[i * 12000 + 11], x[i * 12000 + 12]))
            .fold(0., f32::max);
        eprintln!("pan jump={edge} peak={}", peak(&x));
        assert!(peak(&x) > 1e-4 && edge < peak(&x) * 0.06);
    }
}

#[test]
fn mono_and_legato_accents_do_not_jump() {
    for mode in [1, 2] {
        let mut a = synth(&[
            RUN,
            (A + 69, 2, mode),
            (A + 130, 1, 1),
            (A + 202, 32, 0x11111111),
            (A + 234, 32, 0x55555555),
            (V + 208, 2, 3),
        ]);
        a.event(144, 49, 60);
        let x = render(&mut a, 48000, 127);
        let edge = (1..4)
            .map(|i| jump(x[i * 12000 + 11], x[i * 12000 + 12]))
            .fold(0., f32::max);
        assert!(
            peak(&x) > 1e-4 && edge < peak(&x) * 0.06,
            "accent jump {edge}"
        );
        assert!(peak(&x[500..11500]) > 2. * peak(&x[12500..23500]));
    }
}

#[test]
fn releasing_inside_a_gate_rest_stays_silent() {
    let mut a = synth(&[RUN, (A + 128, 2, 2), (A + 132, 7, 127)]);
    a.event(144, 49, 110);
    let x = render(&mut a, 9000, 512);
    assert!(peak(&x) > 1e-4);
    a.event(128, 49, 0);
    assert!(peak(&render(&mut a, 16000, 127)) < 1e-10);
}

#[test]
fn restart_respects_hold_and_sustain() {
    let hold = (2855, 1, 1);
    let mut a = synth(&[hold]);
    a.event(145, 55, 80);
    a.event(146, 49, 100);
    a.event(129, 55, 0);
    let mut b = synth(&[RUN, hold]);
    em_inherit_edit(&mut b, &mut a, 0);
    configure(&mut b);
    assert_eq!(b.hold[0].chord, [(55, 80, 1, 1.), (49, 100, 2, 1.)]);
    b.event(176, 64, 127);
    let mut c = synth(&[]);
    em_inherit_edit(&mut c, &mut b, 0);
    configure(&mut c);
    assert_eq!(c.hold[0].chord, [(49, 100, 2, 1.)]);
    render(&mut c, 3000, 512);
    c.event(130, 49, 0);
    assert!(peak(&render(&mut c, 48000, 512)[47000..]) > 1e-4);
    c.event(176, 64, 0);
    assert!(peak(&render(&mut c, 48000, 512)[47000..]) < 1e-5);
}

#[test]
fn dense_release_tails_are_not_cut_at_voice_limit() {
    let mut a = synth(&[RUN, (A + 167, 7, 127), (V + 201, 7, 120)]);
    a.event(144, 49, 110);
    let x = render(&mut a, 60000, 128);
    let transitions = |start: usize, end: usize| {
        (start..end)
            .map(|i| {
                let attack = 12 + (i * 1200).div_ceil(32) * 32;
                jump(x[attack - 1], x[attack])
            })
            .fold(0., f32::max)
    };
    let initial = transitions(1, 32);
    let full = transitions(32, 50);
    eprintln!("before={initial} full={full} peak={}", peak(&x));
    assert!(initial > 0. && full < initial * 2.);
}

#[test]
fn program_kbs_controls_synced_arp_attack_and_survives_edits() {
    for (mode, layer, immediate) in [(0, 1, false), (1, 1, true), (2, 1, true), (2, 0, false)] {
        let fields = [
            RUN,
            (A + 131, 1, layer),
            (A + 166, 1, 1),
            (A + 167, 7, 32),
            (75, 2, mode),
        ];
        let mut a = synth(&fields);
        a.clock.host_bpm = 120.;
        em_transport(&mut a, 3.75, 1, 0);
        a.event(144, 60, 105);
        let first = render(&mut a, 6000, 127);
        assert_eq!(peak(&first) > 1e-5, immediate, "mode {mode}, layer {layer}");
        let mut b = synth(&fields);
        em_inherit_edit(&mut b, &mut a, 0);
        em_transport(&mut b, 4., 1, 0);
        assert!(!b.clock.jump);
        assert!((b.clock.beat - if immediate { 0.25 } else { 4. }).abs() < 1e-8);
        assert!(peak(&render(&mut b, 1024, 256)) > 1e-5);
    }
}
