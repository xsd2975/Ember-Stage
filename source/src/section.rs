//! Read-only Stage 4 section presets. The destination is a sparse Program
//! body, consumed by the same layer merge as an Ember preset. The first five
//! bytes of each section belong to its container, not the instrument.
use drawbar_format::{components::library_id, formats::ns4};
use std::ffi::{c_char, CStr};
use std::io::Cursor;

pub(crate) fn decode(bytes: &[u8], section: u8) -> Option<(u8, [u8; 824], [u32; 7])> {
    use ns4::{organ_preset as organ, piano_preset as piano, synth};
    let mut r = Cursor::new(bytes);
    let mut ids = [0; 7];
    let mut mask = 0;
    // drawbar verifies the type, schema version, length, payload CRC and
    // parameter ranges. Resolve samples only for layers that will be loaded.
    let (header, offset, size) = match section {
        0 => {
            let f = organ::read_from(&mut r).ok()?;
            mask =
                (u8::from(f.organ_a_layer_enabled) << 3) | (u8::from(f.organ_b_layer_enabled) << 4);
            if mask == 0 {
                mask = (u8::from(f.organ_a_layer_enabled_scene_2) << 3)
                    | (u8::from(f.organ_b_layer_enabled_scene_2) << 4);
            }
            (f.header, 45, organ::BODY_LEN)
        }
        1 => {
            let f = piano::read_from(&mut r).ok()?;
            mask = u8::from(f.piano_a_layer_enabled) | (u8::from(f.piano_b_layer_enabled) << 1);
            if mask == 0 {
                mask = u8::from(f.piano_a_layer_enabled_scene_2)
                    | (u8::from(f.piano_b_layer_enabled_scene_2) << 1);
            }
            for (i, layer) in [&f.piano_a, &f.piano_b].into_iter().enumerate() {
                if mask & (1 << i) != 0 {
                    ids[i] = layer.model_id.id();
                }
            }
            (f.header, 180, piano::BODY_LEN)
        }
        2 => {
            let f = synth::read_from(&mut r).ok()?;
            let mut enabled = [
                f.synth_a_layer_enabled,
                f.synth_b_layer_enabled,
                f.synth_c_layer_enabled,
            ];
            if !enabled.contains(&true) {
                enabled = [
                    f.synth_a_layer_enabled_scene_2,
                    f.synth_b_layer_enabled_scene_2,
                    f.synth_c_layer_enabled_scene_2,
                ];
            }
            for ((i, layer), active) in [2, 5, 6]
                .into_iter()
                .zip([
                    &f.synth_a_performance,
                    &f.synth_b_performance,
                    &f.synth_c_performance,
                ])
                .zip(enabled)
            {
                if active {
                    mask |= 1 << i;
                    if !layer.samples_analog && !layer.extern_enabled {
                        ids[i] = layer.sample_id.id();
                    }
                }
            }
            (f.header, 327, synth::BODY_LEN)
        }
        _ => return None,
    };
    if mask == 0 {
        return None;
    }
    let start = header.generation.body_start() as usize;
    let mut body = [0; 824];
    body[offset + 5..offset + size].copy_from_slice(bytes.get(start + 5..start + size)?);
    Some((mask, body, ids))
}

// SAFETY: the caller passes a readable byte span and separate writable output
// buffers for 824 bytes and seven uint32_t IDs. No borrowed memory survives.
#[no_mangle]
pub unsafe extern "C" fn em_section(
    data: *const u8,
    len: usize,
    section: u8,
    body: *mut u8,
    ids: *mut u32,
) -> u8 {
    if data.is_null() || body.is_null() || ids.is_null() || !(165..=541).contains(&len) {
        return 0;
    }
    let input = std::slice::from_raw_parts(data, len);
    let Ok(Some((mask, payload, refs))) = std::panic::catch_unwind(|| decode(input, section))
    else {
        return 0;
    };
    body.copy_from_nonoverlapping(payload.as_ptr(), payload.len());
    ids.copy_from_nonoverlapping(refs.as_ptr(), refs.len());
    mask
}

#[no_mangle]
pub unsafe extern "C" fn em_library_id(name: *const c_char) -> u32 {
    if name.is_null() {
        return 0;
    }
    CStr::from_ptr(name).to_str().map_or(0, library_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use drawbar_format::cbin::{Cbin, Header, RawBody};

    fn make(tag: &str, version: u32, len: usize, fields: &[(usize, usize, u32)]) -> Vec<u8> {
        let mut raw = vec![0; len];
        for &(bit, width, value) in fields {
            for i in 0..width {
                if (value >> (width - 1 - i)) & 1 != 0 {
                    raw[(bit + i) / 8] |= 128 >> ((bit + i) % 8);
                }
            }
        }
        let mut file = Cursor::new(Vec::new());
        Cbin {
            header: Header::new(tag, (0, 0), version),
            body: RawBody(raw),
        }
        .write_to(&mut file)
        .unwrap();
        file.into_inner()
    }
    #[test]
    fn factory_sections_map_only_referenced_active_layers() {
        let organ = make(
            "ns4o",
            201,
            139,
            &[(41, 1, 1), (42, 1, 1), (23 * 8 + 32, 4, 8), (77, 7, 89)],
        );
        let (mask, body, ids) = decode(&organ, 0).unwrap();
        assert_eq!((mask, ids), (24, [0; 7]));
        assert_eq!(body[68 + 4], 128);
        let p = ns4::Program::try_from(body).unwrap();
        use drawbar_format::bits::Packed;
        assert_eq!(p.organ_b_volume.to_bits(), 89);

        let piano = make(
            "ns4n",
            203,
            151,
            &[
                (44, 1, 1),
                (18 * 8 + 20, 32, 8),
                (30 * 8 + 20, 32, 0x9be041af),
            ],
        );
        let (mask, body, ids) = decode(&piano, 1).unwrap();
        assert_eq!((mask, ids), (2, [0, 0x9be041af, 0, 0, 0, 0, 0]));
        assert_eq!(
            ns4::Program::try_from(body).unwrap().piano_b.model_id.id(),
            ids[1]
        );

        let synth = make(
            "ns4y",
            208,
            497,
            &[
                (42, 3, 7),
                (36 * 8, 1, 1),
                (87 * 8 + 18, 32, 0x734dd56a),
                (138 * 8 + 80, 1, 1),
                (138 * 8 + 18, 32, 123),
            ],
        );
        let (mask, body, ids) = decode(&synth, 2).unwrap();
        assert_eq!((mask, ids), (100, [0, 0, 0, 0, 0, 0x734dd56a, 0]));
        assert_eq!(
            ns4::Program::try_from(body)
                .unwrap()
                .synth_b_performance
                .sample_id
                .id(),
            ids[5]
        );
    }

    #[test]
    fn factory_section_rejects_corruption_and_wrong_formats() {
        let mut data = make("ns4o", 201, 139, &[(42, 1, 1)]);
        assert!(decode(&data, 1).is_none());
        assert!(decode(&data[..180], 0).is_none());
        data[60] ^= 1;
        assert!(decode(&data, 0).is_none());
        assert!(decode(&make("ns4n", 999, 151, &[(42, 1, 1)]), 1).is_none());
        assert!(decode(&make("ns4n", 201, 151, &[]), 1).is_none());
        assert!(decode(&make("ns4p", 201, 139, &[(42, 1, 1)]), 0).is_none());
    }
}
