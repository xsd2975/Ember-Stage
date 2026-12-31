# Library Manager and file formats

The [playback table](../README.md#supported-formats) lists the supported instruments and presets. This page describes the differences between opening a sound, inspecting a file and importing an archive.

## Storage

| Option | Effect |
| --- | --- |
| Copy (default) | Installs playable content and keeps the original. Matching local instruments can be reused. |
| Link in place | Keeps references, headers and metadata. Leave the original file or archive accessible at its original path. |
| Move | Stores the complete original inside the library. After verification, requests that Windows send the source to the Recycle Bin. Only use this option if you want to remove the original from its current location. |

Choose **Rescan** after adding missing instruments externally. Right-click a Program to add it to **Banks → My / …**. A collection can hold a reference or a separate preset with shared samples. Move transfers an entry from a personal list. Factory sources remain read-only. **Copy to Bank** assigns a Stage 4 Program to an empty MIDI slot and retains the source dependency. Turn off Memory Protect before writing. **Hide source** keeps references available for projects. Use **Restore source** to show it again.

## Archives and dependencies

- Stage 4 backups, bank ZIPs and bundles are read member by member. Unpack the outer ZIP first if it contains more archives. Only compatible ZIP containers are supported. Renaming a file does not convert its format.
- A Stage 4 Program may reference sounds absent from a program-only download. Install those instruments or import a matching backup. Watch for different versions with the same name.
- The optional Stage 4 OS **v1.68 Windows ZIP** can supply local wavetable data. Reload the Program after import. Ember does not execute the updater.
- Folder scanning goes up to eight levels deep. The importer limits a batch to 8,192 input files, 16,384 entries per archive, 512 MiB per expanded file and 8 GiB of expanded data per batch.
- [Official Stage 4 downloads](https://www.nordkeyboards.com/products/nord-stage-4/downloads/) and [sound libraries](https://www.nordkeyboards.com/sounds/) are supplied by the manufacturer. No Nord sound data is distributed here.

## Read-only extensions

The [importer](../source/src/artist_import.rs) uses the drawbar format registry to identify files. **Files** shows available fields or a container summary. It does not apply settings, convert other keyboard engines, play MIDI files or send SysEx. Recognition depends on the file contents and supported schema version. This list describes registered extensions. Coverage has not been verified on hardware for every model.

- `.npip`, `.nsp`, `.ncpg`, `.nc2p`, `.nd2p`, `.nd3k`, `.nepg`, `.ne4p`
- `.ne5p`, `.ne6p`, `.ne7p`, `.ng2p`, `.nl4s`, `.nlas`, `.no3p`, `.nppg`
- `.np2p`, `.np3p`, `.np4p`, `.np5p`, `.ns2p`, `.ns3f`, `.nspg`, `.nwp`
- `.nw2p`, `.ne4l`, `.ne5l`, `.ne6l`, `.ne7l`, `.ng2l`, `.npli`, `.np2l`
- `.np3l`, `.np4l`, `.np5l`, `.ns2l`, `.ns3l`, `.nw2l`, `.ne5t`, `.ns3s`
- `.ncsy`, `.nc2s`, `.ne4s`, `.ne5s`, `.ne6t`, `.ne7t`, `.ng2t`, `.nl4t`
- `.nlat`, `.no3t`, `.npsy`, `.np2s`, `.np3s`, `.np4t`, `.np5t`, `.ns2y`
- `.ns3t`, `.ns4t`, `.nwsy`, `.nw2s`, `.ns2s`, `.ns3y`, `.nss`, `.nl4p`
- `.nlap`, `.neop`, `.cn3`, `.mid`, `.nsmpproj`, `.syx`
