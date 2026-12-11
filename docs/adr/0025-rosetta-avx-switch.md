# 0025 默认向程序声明 AVX，每个环境可以关

- 日期：2026-12-11
- 状态：已采纳（自主决定）；「默认声明」被 [ADR 0026](0026-avx-off-by-default.md) 取代，开关保留

## 背景
`ROSETTA_ADVERTISE_AVX=1` 让 Rosetta 2 的 cpuid 报 AVX/AVX2/FMA/F16C/BMI。Keainie 从一开始就默认设它，但没测过代价。
实测（docs/research/rosetta-avx.md）：Rosetta 不声明也能执行这些指令；声明以后会按 cpuid 选代码的程序走 AVX 路径，
而 VEX 编码的指令在 Rosetta 下比 SSE 慢：点积慢一半以上，FFmpeg 的 x264 编码慢 38%（1.19 → 1.94 秒）。

## 决定
- 默认继续声明：要求 AVX 的游戏不声明就拒绝启动，这是硬失败；慢一些是软代价。
- `keainie env set <名字> --avx on|off`：每个环境单独开关。关的时候明确设成 `ROSETTA_ADVERTISE_AVX=0`。
- 改这个设置前先等环境的 wineserver 会话结束：`IsProcessorFeaturePresent` 和 XState 由会话里第一个进程填写，
  旧会话没结束时新程序会看到矛盾的结果。还有程序在运行就不改。

## 后果
- 默认情况下，按 cpuid 选 SIMD 代码的程序会比不声明时慢；AGENTS.md 写明什么时候建议关。
- 用真实游戏测过以后可能改默认值（BACKLOG B27）。
