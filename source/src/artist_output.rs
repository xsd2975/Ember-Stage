// Post-layer output destinations, Stage 4 manual p. 59. In order:
// 1-2, 3-4, 1, 2, 3, 4, 12+34. Follow and bus mapping are resolved
// before rendering. Only the shared rotary needs live layer information.
const DESTS: usize = 7;
const AUTO: u8 = 8;
struct OutputMix {
    strips: Box<strip::Audio>,
    route: [u8; 7],
    cabinet: usize,
    buffers: Box<[[[f32; 512]; 2]; DESTS]>,
    active: u8,
    returns: u8,
}
impl Default for OutputMix {
    fn default() -> Self {
        Self {
            strips: Box::new([[[0.; 512]; 2]; 6]),
            route: [0, 0, 0, 0, 0, 0, AUTO],
            cabinet: 0,
            buffers: Box::new([[[0.; 512]; 2]; DESTS]),
            active: 0,
            returns: 0,
        }
    }
}
impl OutputMix {
    fn start(&mut self) {
        self.active = 0;
    }
    fn prepare(&mut self, dest: usize, n: usize) {
        let [x, y] = &mut self.buffers[dest];
        if self.active & (1 << dest) == 0 {
            x[..n].fill(0.);
            y[..n].fill(0.);
            self.active |= 1 << dest;
        }
    }
    fn pair(&mut self, dest: usize, n: usize) -> (&mut [f32], &mut [f32]) {
        self.prepare(dest, n);
        let [x, y] = &mut self.buffers[dest];
        (&mut x[..n], &mut y[..n])
    }
    fn strip_pair(
        &mut self,
        j: usize,
        dest: usize,
        n: usize,
    ) -> (&mut [f32], &mut [f32], &[f32], &[f32]) {
        self.prepare(dest, n);
        let [l, r] = &mut self.buffers[dest];
        let [x, y] = &self.strips[j];
        (&mut l[..n], &mut r[..n], &x[..n], &y[..n])
    }
    fn finish(&self, out: &mut [&mut [f32]; 4], quad: bool) {
        for channel in out.iter_mut() {
            channel.fill(0.);
        }
        for dest in 0..DESTS {
            if self.active & (1 << dest) == 0 {
                continue;
            }
            let [x, y] = &self.buffers[dest];
            for i in 0..out[0].len() {
                match dest {
                    0 | 1 | 6 => {
                        if dest != 1 || !quad {
                            out[0][i] += x[i];
                            out[1][i] += y[i];
                        }
                        if dest != 0 && quad {
                            out[2][i] += x[i];
                            out[3][i] += y[i];
                        }
                    }
                    _ => {
                        let ch = (dest - 2) % if quad { 4 } else { 2 };
                        // The strip prepares mono before its effects. A single
                        // output selects the resulting first lane at unity.
                        out[ch][i] += x[i];
                    }
                }
            }
        }
    }
}
impl Artist {
    fn render_outputs(
        &mut self,
        [l, r, c, d]: [&mut [f32]; 4],
        quad: bool,
        volume: f32,
        space: f32,
        pool: Option<&strip::Dispatch>,
    ) {
        self.extern_notes.clear();
        let mut at = 0;
        while at < l.len() {
            self.tempo = self.clock.tempo(self.saved_tempo).1;
            let end = at + self.schedule(l.len() - at, at);
            self.render_span(end - at, volume, space, pool);
            self.outputs.finish(
                &mut [
                    &mut l[at..end],
                    &mut r[at..end],
                    &mut c[at..end],
                    &mut d[at..end],
                ],
                quad,
            );
            self.clock.advance(end - at, self.sr, self.tempo);
            for arp in &mut self.arps {
                arp.advance(end - at);
            }
            at = end;
        }
    }
}
/// Smoke diagnostic, called between blocks. Pack the number of distinct
/// held keys and their sounding voices for one piano or sampled synth.
#[no_mangle]
pub extern "C" fn em_held_counts(a: &Artist, index: usize) -> u32 {
    let Some(Some(bank)) = a.banks.get(index) else {
        return 0;
    };
    let mut keys = 0u128;
    let mut voices = 0;
    for v in &bank.voices {
        if v.held && v.strength() > 0. {
            keys |= 1u128 << v.key;
            voices += 1;
        }
    }
    (keys.count_ones() << 16) | voices
}

/// Read the previous host block on the audio thread. A null pointer turns
/// measurement off when the Stage mixer isn't visible.
/// # Safety
/// Non-null output must hold seven writable floats in UI layer order.
#[no_mangle]
pub unsafe extern "C" fn em_layer_peaks(a: &mut Artist, out: *mut f32) {
    if out.is_null() {
        a.layer_peaks = None;
    } else {
        let values = a.layer_peaks.replace([0.; 7]).unwrap_or_default();
        std::ptr::copy_nonoverlapping(values.as_ptr(), out, 7);
    }
}

/// # Safety
/// channels must point to four disjoint writable buffers of n samples.
/// routes holds seven destination codes (Organ, Pno A/B, Syn A/B/C, Rotary).
/// A non-null dispatcher must synchronously invoke each job exactly once,
/// join all jobs on return, and retain no references. The last argument to invoke
/// reserves that many workers from the end of the non-null voice list.
/// Each reserved worker is distinct, unavailable to strip jobs and must
/// synchronously join its two split callbacks before returning.
#[no_mangle]
pub unsafe extern "C" fn em_mix_outputs(
    a: &mut Artist,
    channels: *const *mut f32,
    n: usize,
    volume: f32,
    space: f32,
    routes: *const u8,
    quad: u8,
    pool: *const strip::Dispatch,
) {
    if n > 512 {
        return;
    }
    let dest = &*(routes as *const [u8; 7]);
    for (j, &code) in dest.iter().enumerate() {
        a.outputs.route[j] = if code < DESTS as u8 || (j == 6 && code == AUTO) {
            code
        } else {
            0
        };
    }
    let buffers = *(channels as *const [*mut f32; 4]);
    a.render_outputs(
        buffers.map(|ch| slice::from_raw_parts_mut(ch, n)),
        quad != 0,
        volume,
        space,
        pool.as_ref(),
    );
}

#[cfg(test)]
mod output_tests {
    use super::*;
    #[test]
    fn destinations_are_isolated_and_stereo_fallback_never_doubles_a_monitor() {
        let mut mixer = OutputMix::default();
        for (dest, expected) in [
            [2., 4., 0., 0.],
            [0., 0., 2., 4.],
            [2., 0., 0., 0.],
            [0., 2., 0., 0.],
            [0., 0., 2., 0.],
            [0., 0., 0., 2.],
            [2., 4., 2., 4.],
        ]
        .into_iter()
        .enumerate()
        {
            mixer.start();
            let (l, r) = mixer.pair(dest, 3);
            l[1] = 2.;
            r[1] = 4.;
            for quad in [true, false] {
                let mut buf = [[1.; 3]; 4];
                mixer.finish(&mut buf.each_mut().map(|x| &mut x[..]), quad);
                let want = if quad {
                    expected
                } else if dest == 1 || dest == 6 {
                    [2., 4., 0., 0.]
                } else if dest == 4 {
                    [2., 0., 0., 0.]
                } else if dest == 5 {
                    [0., 2., 0., 0.]
                } else {
                    expected
                };
                assert_eq!(buf, want.map(|v| [0., v, 0.]));
            }
        }
    }
}
