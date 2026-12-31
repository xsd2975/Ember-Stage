# Dependencies and research credits

The [AGPLv3](LICENSE) applies to the original Ember Stage code and original artwork in this repository. It grants no rights to other people's trademarks, instruments, sound banks, firmware or reference recordings.

## Build dependencies

- [JUCE 9.0.2](https://github.com/juce-framework/JUCE/tree/9.0.2) provides the plugin host interface, standalone application and UI framework. This project uses the [AGPLv3 option](https://github.com/juce-framework/JUCE/blob/9.0.2/LICENSE.md). See JUCE's own notices for its dependencies.
- [drawbar](https://github.com/jmoo/drawbar/tree/10d39baa2172dcf837c75d23e6a93c157ca9ac39) by John Moore provides the format parser and the synthetic Tine and Pad test instruments included at compile time. See the [BSD 3-Clause license](licenses/drawbar.txt).
- [Cargo.lock](source/Cargo.lock) pins the Rust dependencies. Their licenses remain in effect. Use `cargo metadata --manifest-path source/Cargo.toml --locked --format-version 1` to inspect package and license metadata.
- The optional rendering scripts use Blender and locally installed fonts. No font files are distributed. VST is a trademark of Steinberg Media Technologies GmbH.

## Grand piano pedal recordings

The current plugin uses modelled pedal sounds. The four offline comparison files (pedalD1, pedalD2, pedalU1 and pedalU2) are adapted from [Salamander Grand Piano V3](https://archive.org/details/SalamanderGrandPianoV3) by Alexander Holm, [CC BY 3.0 Unported](https://creativecommons.org/licenses/by/3.0/). The [SFZ edition](https://github.com/sfzinstruments/SalamanderGrandPiano) was prepared by kinwie. Ember Stage normalizes levels, fades the boundaries and converts these recordings to 48 kHz stereo 16-bit PCM. The recordings retain their separate CC BY license.

## Research

The Stage 4 manual, [NS4 Decode](https://ns4decode.netlify.app/), drawbar and [nd-matrix-1](https://github.com/ymatrix1/nd-matrix-1) informed the format and parameter research. Offline comparisons used numerical measurements and an emulator. The [nd-matrix-1 license](https://github.com/ymatrix1/nd-matrix-1/blob/main/LICENSE) is PolyForm Noncommercial. Its source, emulator and reference captures are outside this repository and are not build dependencies. Review the applicable terms before reusing third-party research or assets.

## Instrument content

Nord and Nord Stage 4 identify third-party products. This project is independent of Clavia DMI AB. The optional download catalog points to Nord servers. Public availability of a file does not grant permission to use it with other software or redistribute it. Check the terms for each file and use only content you are authorized to use. Do not send vendor assets in issues or pull requests.
