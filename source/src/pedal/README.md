# Pedal mechanism

The VST3 and standalone app embed the modelled stereo effects in v7. The
six banks use two different simulations each. Each stroke consists of a
3.6 s lift with free decay, a 720 ms felt return and a 720 ms padded stop.
They use 48 kHz interleaved signed 16-bit little-endian PCM with a common
playback divisor of 4,000,000. This preserves the relative levels of the
three elements. No recorded pedal or piano note is mixed into these files.

The decoder uses the instrument name from the library header. White Grand
(P0005), Grand Imperial (P0060), Royal Grand 3D (P0315), Baby Upright
(P0072), Black Upright (P0117) and EP1 (P0169) are the model profiles.
Other supported grands use White Grand, other uprights use Black Upright,
and the electric classes share the EP1 profile.

The real-time mixer handles travel speed, switching, stereo playback, fades
and re-pedalling. Felt returns at CC64 ≤ 59 after a lift at ≥ 64. The stop
requires CC64 ≤ 3 during the same return. Sustain and string damping use the
original controller values. All PCM files are included at compile time.

# Earlier reference recordings

The following four files are retained for offline comparison only. They
are not linked into the current plugin.

The four mechanical sound effects in this directory are adapted from
[Salamander Grand Piano V3](https://archive.org/details/SalamanderGrandPianoV3)
by Alexander Holm, licensed under
[CC BY 3.0 Unported](https://creativecommons.org/licenses/by/3.0/).
The [SFZ edition](https://github.com/sfzinstruments/SalamanderGrandPiano)
was prepared by kinwie. The recordings retain their separate CC BY license.

Sources in the SFZ edition are Samples/pedalD1.flac, pedalD2.flac, pedalU1.flac
and pedalU2.flac. D is damper lift and U is damper return. Only these four
isolated pedal sounds are used. The original 48 kHz stereo timing is preserved.
Each take is peak-normalized, faded at the boundaries and converted to
interleaved little-endian signed 16-bit PCM. Playback levels, release fades
and round robin are controlled by Ember Stage.
