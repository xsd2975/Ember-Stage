//! Offline, sample-accurate render of isolated piano or sample Programs.
//! This tap is compiled only in tests. No recordings are part of the tree.
use super::*;
use std::io::Write;

#[test]
#[ignore = "requires a local library, program fixtures and a render manifest"]
fn sampled_programs() {
    let path = PathBuf::from(std::env::var_os("EMBER_SAMPLED_LAB").unwrap());
    let root = path.parent().unwrap();
    let noise = if std::env::var_os("EMBER_PROBE_MUTE_KEY_UP").is_some() {
        0.
    } else {
        0.22
    };
    let mut cache = Cache::default();
    let mut prior = None;
    for line in fs::read_to_string(&path).unwrap().lines() {
        let mut fields = line.split('\t');
        let file = root.join(fields.next().unwrap());
        let target = root.join(fields.next().unwrap());
        let rate: f32 = fields.next().unwrap().parse().unwrap();
        let frames: usize = fields.next().unwrap().parse().unwrap();
        let mut artist = Artist::load(&file, &mut cache).unwrap();
        drop(prior.take());
        artist.configure(artist.panel, rate, [0.68, 0.5, 0.4, 0.5, 0.16, noise]);
        artist.reset();
        let mut pcm = Vec::with_capacity(frames * 8);
        let mut at = 0;
        let mut metadata = fs::File::create(target.with_extension("tsv")).unwrap();
        writeln!(
            metadata,
            "frame\tkey\tup\tid\trate\tlevel\tgain\tpos\tdecay\tpeak"
        )
        .unwrap();
        for message in fields.chain(std::iter::once("end")) {
            let frame = if message == "end" {
                frames
            } else {
                message.split(':').next().unwrap().parse::<usize>().unwrap()
            };
            assert!((at..=frames).contains(&frame));
            while at < frame {
                let n = (frame - at).min(128);
                let mut left = [0.; 128];
                let mut right = [0.; 128];
                artist.render(&mut left[..n], &mut right[..n], 0.68, 0.16);
                for i in 0..n {
                    for sample in [left[i], right[i]] {
                        assert!(sample.is_finite(), "{file:?}");
                        pcm.extend_from_slice(&sample.to_le_bytes());
                    }
                }
                at += n;
            }
            if message != "end" {
                let mut data = message.split(':').skip(1).map(|s| s.parse().unwrap());
                artist.event(
                    data.next().unwrap(),
                    data.next().unwrap(),
                    data.next().unwrap(),
                );
                for engine in artist.banks.iter().flatten() {
                    for v in engine.voices.iter().filter(|v| v.level > 0.) {
                        writeln!(
                            metadata,
                            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                            frame,
                            v.key,
                            v.up as u8,
                            v.id,
                            v.step
                                * if engine.piano.sound.is_some() {
                                    crate::piano::FS
                                } else {
                                    engine.sr
                                },
                            v.level,
                            v.gain,
                            v.pos,
                            v.intro_decay,
                            engine.samples[v.id].peak
                        )
                        .unwrap();
                    }
                }
            }
        }
        assert_eq!(pcm.len(), frames * 8);
        fs::write(target, pcm).unwrap();
        prior = Some(artist);
    }
}
