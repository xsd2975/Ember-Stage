//! Compare the controller writes before the audio path attenuates quiet wheels.
use super::*;

#[test]
fn contacts_preserve_percussion_when_the_allocator_is_full() {
    let mut s = Stops::default();
    s.frame = 33;
    s.contacts.fill(Contact {
        key: 58,
        id: 7,
        duration: 160,
        length: 140,
        ..Default::default()
    });
    s.contacts[2].allocated = 21;
    s.contacts[7].allocated = 21;
    assert_eq!(s.slot(60, 3, false), Some(2));
    s.contacts[2].decay = 0.99973;
    assert_eq!(s.slot(60, 3, false), None);
    assert_eq!(s.slot(60, 9, true), Some(2));
    assert_eq!(s.slot(58, 7, false), Some(0));
    s.frame = 160;
    assert_eq!(s.slot(60, 3, false), None);
    s.frame += 1;
    assert_eq!(s.slot(60, 3, false), Some(0));
}

#[test]
fn releasing_before_poly_contact_start_cancels_the_ring() {
    for age in [0, 16, 62, 98, 99, 100, 101, 145] {
        let mut c = Contact {
            key: 60,
            level: -0.04,
            decay: 0.99973,
            duration: 88000,
            delay: 100,
            length: 150,
            age,
            ..Default::default()
        };
        assert_eq!(c.key_up(age as usize), age >= 100);
        assert_eq!(c.live(), age >= 100);
        assert!(c.reserved(4000));
        if age >= 100 {
            assert_eq!(c.decay, 0.99);
            assert!(!c.reserved(5000));
        }
    }
}

#[test]
fn poly_contacts_sustain_the_endpoint_and_decay_in_pairs() {
    for (decay, first, second) in [
        (0.99973, 0xbd20f23f, 0xbd20e71f),
        (0.9993, 0xbd20e086, 0xbd20c3b1),
        (0.99, 0xbd1f613d, 0xbd1dc939),
    ] {
        let mut c = Contact {
            level: f32::from_bits(0xbd20fd60),
            decay,
            delay: 100,
            length: 150,
            ..Default::default()
        };
        for i in 0..600 {
            assert!(c.live());
            let expected = match i {
                0..100 => i % 2,
                100..246 => i - 98,
                _ => 148 + i % 2,
            };
            assert_eq!(c.position(), expected);
            if i < 4 {
                assert_eq!(c.level.to_bits(), if i < 2 { first } else { second });
            }
        }
        c.decay = 0.99;
        for _ in 0..5000 {
            if !c.live() {
                break;
            }
            c.position();
        }
        assert!(!c.live());
    }
}

#[test]
fn single_trigger_charge_uses_two_rounded_steps_per_frame() {
    let step = |e: f64, a, b| state_word(state_word(e * a) + b);
    let pair = |a, b| step(step(1., a, b), a, b);
    assert_eq!(
        pair(0.9999899864196777, -0.00002288818359375),
        0.999934196472168
    );
    assert_eq!(
        pair(0.9999399185180664, -0.000054955482482910156),
        0.999769926071167
    );
}

#[test]
fn controller_clock_uses_the_absolute_native_frame() {
    assert_eq!(wait_for_refresh(0), 424);
    assert_eq!(wait_for_refresh(423), 1);
    assert_eq!(wait_for_refresh(8680), 424);
    for frame in 0..(CLOCK as usize * 30) {
        let dt = wait_for_refresh(frame);
        assert!(dt <= 435);
        assert_eq!((frame + dt) % 2, 0);
    }
}

pub(in crate::organ) fn check_levels(line: &str, events: &str, weights: &Weights) {
    let fields: Vec<_> = line.split_ascii_whitespace().collect();
    let draw = Draw {
        bass: fields[1] == "5",
        bars: std::array::from_fn(|i| (fields[2].as_bytes()[i] - b'0') as usize),
        percussion: fields[4] != "0",
        third: fields[4].parse::<u8>().unwrap() & 2 != 0,
        poly: false,
        fast: false,
        settings: Settings {
            mode: fields[9].parse().unwrap(),
            high: fields[10] == "1",
        },
    };
    let gate = fields[7].parse::<usize>().unwrap();
    let mut state = Stops::default();
    let mut held = [0; 128];
    let mut levels = [[0.; 2]; COUNT];
    let mut load = [0.; COUNT];
    let mut changes = super::super::KeyChanges {
        edges: [0; 256],
        n: 0,
    };
    let mut frame = 0;
    let mut rows = events
        .lines()
        .map(|row| {
            let mut columns = row.split_ascii_whitespace();
            let t: usize = columns.next().unwrap().parse().unwrap();
            let mut hex = || u32::from_str_radix(&columns.next().unwrap()[2..], 16).unwrap();
            (2 * t, hex() as usize, f32::from_bits(hex()))
        })
        .peekable();
    while let Some(&(time, _, _)) = rows.peek() {
        while frame < time {
            state.read(&[0; 12], &weights.wheels);
            frame += 1;
        }
        if time == 0 || time == gate {
            changes.n = 0;
            for key in fields[3].split(',').map(|k| k.parse::<u8>().unwrap()) {
                changes.record(key, time == 0);
                held[key as usize] = (time == 0) as u16;
            }
            state.refresh(&held, &changes, draw, weights, time);
        }
        let mut contacts = Vec::new();
        while rows.peek().is_some_and(|r| r.0 == time) {
            let (_, a, v) = rows.next().unwrap();
            let offsets = if draw.bass { [0, 12] } else { [FIRST, FIRST] };
            match a {
                0x9510a..=0x95170 => load[a - 0x9510a] = v,
                0x951f1..=0x9523f => levels[a - 0x951f1 + offsets[0]][0] = v,
                0x95241..=0x9528f => levels[a - 0x95241 + offsets[1]][1] = v,
                0x954ea..=0x95545 if (a - 0x954ea) % 10 < 2 && v != 0. => {
                    contacts.push((v * Q as f32) as i32);
                }
                _ => {}
            }
        }
        state.read(&[0; 12], &weights.wheels);
        frame += 1;
        for w in 0..COUNT {
            assert_eq!(load[w], state.load[w], "{line} load {time} {w}");
            for bus in 0..2 {
                assert_eq!(
                    levels[w][bus], state.levels[w][bus],
                    "{line} level {time} {w} {bus}"
                );
            }
        }
        if time == 0 || time == gate {
            let mut actual: Vec<_> = state
                .contacts
                .iter()
                .filter(|c| c.live())
                .map(|c| (c.level * Q as f32) as i32)
                .collect();
            actual.sort_unstable();
            contacts.sort_unstable();
            assert_eq!(contacts, actual, "{line} {time}");
        }
    }
}
