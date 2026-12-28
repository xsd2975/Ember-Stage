# Ember Stage 分模块校准

以单个模块为单位选择激励和判据。固件参考为本机 OS 1.66 模拟器。每个模块固定其他参数，先比单独的响应，改完后再跑效果链、启动、状态恢复和艺术家预设回归。复杂预设的谐波包含声源本身的泛音，不能用来推断失真器的 THD。

## 24 组校准范围

按可单独测量的信号处理任务分组。效果占 11 组，旋转音箱 1 组，音源与调制 10 组，路由与演奏 2 组。各组工作量不同。变体、左右通道、采样率、旋钮位置和输入电平均在组内计数。机内多层共享和演奏控制跨越多个模块，分开复核。

以下是开发时的测量记录。仓库提供指标与已知偏差，未包含实验环境、离线脚本、固件和录音。真机校准尚待社区验证。

| 编号 | 处理任务 | 状态 | 核对内容 |
|---:|---|---|---|
| 01 | [Clean Drive](Drive-calibration.md) | 已测 | 正弦阶梯、传输曲线、各阶泛音、直流 |
| 02 | [Amp LP24 与 HP24](Filter-calibration.md) | 已测 | 截止、峰值、相位、群延迟 |
| 03 | [层压缩器](Comp-calibration.md) | 已测 | 方波阶跃、恢复、稳态增益、双通道联动 |
| 04 | [三段 EQ](Eq-calibration.md) | 已测 | 两条总线、中频 128 档、搁架与同时增减 |
| 05 | [Twin、JC、Small 前级](Preamp-calibration.md) | 已测 | 六种模式、电平与 Drive 交叉扫描、第二频率留出 |
| 06 | [三种箱体](Cabinet-calibration.md) | 已测 | 两个时钟、独立双声道脉冲、前级串联 |
| 07 | [Mod 1](Mod1-calibration.md) | 已测 | 增益、载波、正交相位、Wah 频响、Pump 边沿 |
| 08 | [Mod 2](Mod2-calibration.md) | 已测 | 梳状响应、脉冲重心、相位、宽度与相关性，Ensemble 最小档仍有偏差 |
| 09 | [Delay](Delay-calibration.md) | 已测 | 间隔、回授、滤波、左右分配、后级与旋钮，Flam 与手册描述冲突 |
| 10 | [Spring](Reverb-calibration.md) | 已测 | 弥散、首次出声、左右去相关、分频段衰减 |
| 11 | [Booth、Room、Stage、Hall、Cathedral](Reverb-calibration.md) | 已测 | 早期反射、预延迟、颜色、尾音、宽度、混合律 |
| 12 | [Rotary](Rotary-calibration.md) | 已测 | 两个转子、转速斜坡、停转、分频、近远拾音与 Drive |
| 13 | [B3 与 Bass](Organ-calibration.md) | 已测 | 分音、折返、打击、扫描、接点、Vintage 和 Click，A/B 共享 Program 正文第 512 位的 Poly 开关 |
| 14 | [Vox、Farfisa、Pipe](Organ-calibration.md) | 已测 | 四种采样率，音栓、分频、触点、键序、颤音和释放，Farfisa 单独核对 116 组键序 |
| 15 | [Analog](Synth-oscillator-calibration.md) | 已测 | 不同音区频率、谐波、脉宽、同步和 Shape |
| 16 | [FM](Synth-oscillator-calibration.md) | 已测 | H/I、频率比、调制指数、非整数边带与高音区折叠 |
| 17 | [Wave](Synth-oscillator-calibration.md) | 已测 | 46 个面板波形、分段边界、超高音、27.5 Hz 低音与 Unison |
| 18 | [Super Saw 与 Unison](Field-calibration.md) | 已测 | 音分分布、时变声场、L/R、Side/Mid、折叠 |
| 19 | [Synth 滤波器](Synth-filter-calibration.md) | 已测 | 低电平复频响、共振和输入非线性、键盘跟踪，HP 最高档仍有偏差 |
| 20 | [音高、振幅包络与 LFO](Synth-motion-calibration.md) | 已测 | 时间、曲率、重触发与调制深度。采样声部的应用另见第 22 组 |
| 21 | [Piano](Piano-calibration.md) | 已测 | 12 库、三种采样率、167 个可比条件，覆盖分层、触键、压缩、音色、踏板、松键及单独的[多键共鸣](Piano-resonance-calibration.md) |
| 22 | [Sample Synth](Sample-voice-calibration.md) | 已测 | 15 库、447 组起音，含七种 STY、逐键调音、Bright、Unison、循环和长音，含 S1171 的 11 库共 396 个持音窗口 |
| 23 | [分层与总线](Mix-calibration.md) | 已测 | 推子、声像、共享效果、分组输出、电平与相位 |
| 24 | [Arp、Mono、Legato、Glide](Performance-calibration.md) | 已测 | 周期、门控边沿、时钟定位、滑音轨迹、按键优先级、48 声部共享与长释放叠加的左右平衡 |
