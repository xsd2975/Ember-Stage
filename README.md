# Ember Stage

A performance keyboard for **Windows x64**. Play two organ layers, two piano layers and three synth layers as a VST3 instrument or standalone application.

**[Download for Windows](https://github.com/xsd2975/Ember-Stage/releases)** · [Build and test results](https://github.com/xsd2975/Ember-Stage/actions/workflows/windows.yml)

Choose the **Setup.exe** asset to install VST3, standalone or both. **Pre-release** marks a beta. Stable builds carry a plain version number. The installer is unsigned. Compare its SHA-256 with the adjacent `.sha256` file using PowerShell `Get-FileHash`. Both channels share the same installation. Save your projects and close your host before updating.

![Stage 88 showing the full keyboard and overlapping organ, piano and synth zones](docs/stage-88.png)

This is an independent project inspired by the Nord Stage 4. It is not affiliated with, endorsed by or licensed by Clavia DMI AB. Hardware comparison is still in progress. No Nord samples, programs, update packages or extracted wavetables are included.

## Supported formats

Drop files or folders onto Ember Stage, or open **Settings → System → Library Manager**. The preset browser also has a **Library Manager** tab. Single playable programs load after import. Select a red entry to see which sound it needs.

| What you can do | Formats |
| --- | --- |
| Recall a Stage 4 Program or Live snapshot | `.ns4p`, `.ns4l` |
| Audition a section and apply it to the current Program | Organ `.ns4o`, piano `.ns4n`, synth `.ns4y` |
| Play compatible piano and sample instruments | `.npno`, `.nsmp`, `.nsmp3`, `.nsmp4` |
| Import supported members of an archive | Stage 4 backup `.ns4b`, `.ns4pbundle`, `.nw2pbundle`, ZIP and other ZIP-based Nord banks or bundles |
| Open an Ember user preset | `.emberpreset` opens separately from Nord imports |
| Inspect files from other models and settings | [Full read-only extension list](docs/Formats.md), including `.nw2p`, `.ns3f` and `.ns4t` |

Programs may depend on separately installed instruments. Wave 2 bundles can supply playable samples. Their program settings are read-only. A backup imports supported sounds and snapshots without overwriting user banks or applying system settings. [Format details, storage options and limits](docs/Formats.md)

## Playing

- **Stage 88** shows the instrument and keyboard zones. [**Panel**](docs/panel.png) gives a closer view of the controls. [**Studio**](docs/studio.png) groups the selected layer, its sound source and its effects on one screen.
- Combine layers, switch between two scenes, split the keyboard into four zones and assign MIDI controllers or Morph ranges.
- **Shift + Acoustics** toggles **Pedal Noise**. Adjust the level by ±6 dB in **Settings → Sound**. The [stereo pedal model](source/src/pedal/README.md) selects a mechanical profile for the current piano. Turning this off leaves sustain and half-pedaling intact.
- Resize the window by dragging its border or adjusting **Window scale** in **Settings → System**. Click **Save Default Size** to use that size for new windows. Smaller screens and host limits can reduce the displayed size without changing the saved preference.
- In **Settings → Velocity**, drag a line up or down to bend it. Double-click to add or remove points, drag a point to move it, and hold Shift for fine control. Right-click a segment to straighten it. The editor reads legacy five-point curves. New controller profiles require a plugin that supports format 2.
- **Settings → Output** adjusts the final gain on all outputs from −24 to +24 dB. Click or scroll for 1 dB steps, or hold Shift for 6 dB. Gain defaults to 0 dB with the soft limiter on. With **Limiter** off, peaks can exceed 0 dBFS. Both settings follow the host project and stay in place when you change Programs.
- Click **Save as Default** on the Output page to use the current gain and limiter settings for new instances on this Windows account. Routing, open instances and saved projects are unaffected. To restore factory defaults, set gain to 0 dB, turn the limiter on and save again.
- Start with the synthetic Drawbar Tine and Pad instruments. The build needs no Nord hardware or library. Optional content affects the sound, particularly sample playback and wavetable selection.
- The Windows installer lets you select VST3, standalone and optional sounds in one window. [Ember Library](packaging/GettingStarted.txt) also works after setup.

The [catalog](packaging/Catalog.tsv) contains metadata and links to the publisher's servers. Links may change. Use only files you have permission to use with this software. Check the applicable terms before downloading, importing or sharing anything. The project license does not cover third-party sound content.

## Build on Windows

The [source directory](source/) contains the [Rust DSP engine](source/src/), the [C++ plugin and JUCE interface](source/plugin.cpp), and the [panel rendering scripts](source/FullStage/).

Install Git, Visual Studio 2022 with Desktop development with C++ and a Windows SDK, CMake 3.24 or later, current stable Rust for x64 MSVC (1.88 or later) and PowerShell 7 x64. The packaging scripts also use Windows Installer and the .NET Framework 4.x compiler. Pre-rendered panel assets are included. Blender is optional.

From the directory where you want the three sibling checkouts, run in PowerShell 7:

```powershell
git clone https://github.com/xsd2975/Ember-Stage.git
git clone https://github.com/jmoo/drawbar.git
git -C drawbar checkout --detach 10d39baa2172dcf837c75d23e6a93c157ca9ac39
git clone --depth 1 --branch 9.0.2 https://github.com/juce-framework/JUCE.git JUCE
Set-Location Ember-Stage
.\source\dev.cmd cargo test --locked --release
.\packaging\build.ps1
```

The last command builds and verifies the Windows installer under `dist\`. It does not install the plugin. To build development binaries instead, run:

```powershell
.\source\dev.cmd cargo build --locked --release
.\source\host.cmd Ember_VST3 Ember_Standalone Smoke
.\source\collect.ps1
```

Run `Release\Ember Stage.exe` or load the VST3 from `Release\`. Set `JUCE_ROOT` if JUCE lives elsewhere. The drawbar location is fixed by the Rust workspace paths. Some ignored tests and the full Smoke run require separately supplied fixtures or offline measurement data.

## Performance

Each instance can use up to seven render threads including the host audio thread, capped by the physical core count. Set `EMBER_RENDER_THREADS` before launching the host to lower the limit. Use `1` to compare with serial rendering.

The [preset and multi-instance tests](source/Tests/Performance/) and [seven-layer stress test](source/Tests/Stress/) include MIDI exercises, FL Studio instructions and offline measurements. The stress preset references separately installed samples. Start with the monitor volume low. The [Rust benchmarks](source/Polyphony.md) measure the engine alone.

## Help compare with hardware

The [24 measurement groups](docs/Calibration-reference.md) document historical tests against a local OS 1.66 emulator. These measurements do not establish a match to a physical keyboard. See the [program comparison notes](docs/Stage-calibration.md) for known differences. The lab environment, recordings and external probes are excluded.

If you have a Stage 4, please [open a hardware comparison](https://github.com/xsd2975/Ember-Stage/issues/new?template=hardware-comparison.md). Start with one dry layer and the same MIDI input on both sides. Change one control at a time. Report the OS version, sound name, settings and the difference you hear or measure. Please keep proprietary files out of reports.

## 中文说明

[下载 Windows 安装程序](https://github.com/xsd2975/Ember-Stage/releases)。展开 Assets，下载文件名以 `Setup.exe` 结尾的文件。标有 Pre-release 的是测试版，正式版使用纯数字版本号。安装程序未签名，旁边的 .sha256 文件可用于核对下载内容。两种版本共用安装位置，升级前请保存工程并关闭宿主。

Ember Stage 是独立开发的 Windows 软件舞台键盘，提供 VST3 和独立版。支持双风琴、双钢琴、三层合成器、场景切换、分区、Morph 和 MIDI 学习。上面的 PowerShell 命令可直接构建带音色选择页的安装器。

无需连接硬件即可使用内置的两款合成示例音色。仓库只提供官方下载目录和导入工具，采样、预设和系统更新包由使用者按适用条款另行取得。请先阅读[安装与音色库说明](packaging/GettingStarted.txt)。

将文件或文件夹拖进窗口，或打开 **Settings → System → Library Manager**。支持 Stage 4 程序 `.ns4p`、Live 快照 `.ns4l`、分区 `.ns4o / .ns4n / .ns4y`、钢琴 `.npno` 和采样 `.nsmp / .nsmp3 / .nsmp4`。可直接导入 `.ns4b`、`.ns4pbundle`、`.nw2pbundle` 和 ZIP 中的兼容文件。Wave 2 的采样可单独使用，整机预设仅供查看。详见[格式范围与导入方式](docs/Formats.md)。

现有[分模块校准记录](docs/Calibration-reference.md)以模拟器为参照，尚未完成真机验收。欢迎用中文或英文[提交真机对照](https://github.com/xsd2975/Ember-Stage/issues/new?template=hardware-comparison.md)。写清音色、系统版本、键位、力度和差异就很有帮助，无需上传厂商文件。

## License

Original project code and artwork are released under [AGPL-3.0-only](LICENSE). See [third-party notices and research credits](THIRD_PARTY.md) for JUCE, drawbar, upstream research and content restrictions.
