# 0065 doctor 的 host 报显卡

- 日期：2026-12-11
- 状态：已采纳（自主决定；B67，M3+ 手册）

## 背景
M3+ 手册（docs/m3-plus.md）要请有新芯片的人跑测试、交回结果。结果要能按芯片比，就要知道显卡是什么。
doctor 已经有一条给人看的「显卡 … 核 … Metal …」，但 `--json` 的 `host` 里没有，测试报告（B68）拿不到；解析也没有测试。

## 测量（M2 Max，macOS 27.2.1）
- `system_profiler SPDisplaysDataType -json`：约 0.45 秒（3 次 0.44～0.50），有型号、核数（`sppci_cores`）、
  支持的 Metal 版本（`spdisplays_mtlgpufamilysupport`，这里是 `spdisplays_metal4`）。
- `ioreg -rc AGXAccelerator -d 1`：约 0.02 秒，有型号、核数（`gpu-core-count`）、驱动类名 `AGXAcceleratorG14X`，没有 Metal 版本。

## 决定
1. `HostInfo` 加 `gpu`（`model`、`cores`、`metal`、`generation`），只有 doctor 查（`host::probe_gpu`）：
   每条命令都会调 `HostInfo::probe`，不能让它们都多花 0.45 秒。别的命令里是 None，JSON 里不出现。
2. `generation` 取 IOKit 类名 `AGXAccelerator` 后面那段（M2 Max 是 `G14X`），只是照抄驱动的代号，
   不在代码里写死「哪个代号是哪代芯片、有什么特性」（M3+ 手册的规矩：不写死芯片型号和 GPU 家族）。
3. 有几块显卡时取第一项 `sppci_device_type` 为 `spdisplays_gpu` 的；读不出来时 doctor 照旧说「读不出显卡信息」。

## 验证
- 单元测试：本机的输出、缺字段、Metal 3、第一项不是显卡、各种坏输入；ioreg 类名解析。
- 本机：`doctor` 显示「显卡 Apple M2 Max，30 核，Metal 4，代号 G14X」；`doctor --json` 的 `host.gpu` 是
  `{model: Apple M2 Max, cores: 30, metal: "4", generation: G14X}`；`env list` 仍是 0.00 秒。
