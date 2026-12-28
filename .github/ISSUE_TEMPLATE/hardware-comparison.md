---
name: Hardware comparison / 真机对照
about: Report one reproducible difference between a Stage 4 and Ember Stage
title: "[Hardware] "
---

English or Chinese is welcome. Please do not attach proprietary samples, programs, OS files or commercial music. Measurements and a short description are enough.

请每次只对比一个变化。请勿上传厂商采样、预设文件、固件或商业音乐，可以只提供测量数据和复现步骤。

### Setup / 测试环境

- Stage 4 model and OS version / 型号与系统版本
- Ember commit, host, sample rate and buffer size / 版本、宿主、采样率、缓冲区
- Physical outputs, audio interface and gain / 输出通道、声卡和增益
- Layer, sound name and version, enabled effects / 音色层、名称、版本和效果器

### Reproduction / 复现步骤

1. Start with one layer, disable other FX and modulation. List any exceptions.
2. Specify notes by MIDI number, velocity, note lengths, CC values and timing.
3. Change one parameter. Include both settings and repeat the same input.

### Result / 结果

- Hardware versus Ember / 真机与插件各自的结果
- Repeatability, peak or RMS difference, timing, stereo or spectral observations / 重复性、电平、时间、立体声或频谱差异
- Any trimming, alignment or gain correction / 是否裁剪、对齐或增益补偿
