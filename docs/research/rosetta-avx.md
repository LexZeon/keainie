# Rosetta 2 下的 AVX：声明还是不声明

日期：2026-12-11。本机：M2 Max，macOS 27.2.1，Keainie Wine k2（`keainie-wine-cx26.3.0-k2`）。
探针：`tools/cpu-probe`（MIT，本仓库自写）。

## 问题
Windows 程序用 cpuid（或 `IsProcessorFeaturePresent`）判断 CPU 支持哪些指令集。有些新游戏没有 AVX 就拒绝启动；
很多程序在运行时按 cpuid 选代码路径（有 AVX2 就走 AVX2 版）。Rosetta 2 有一个环境变量 `ROSETTA_ADVERTISE_AVX`，
Keainie 从一开始就默认设成 1（`EnvConfig.advertise_avx`），但一直没测过代价。

## 实测

### Rosetta 本身（macOS x86_64 程序，不经过 Wine）

| `ROSETTA_ADVERTISE_AVX` | cpuid 报的 |
|---|---|
| 不设、`0`、`yes`、空 | 没有 AVX、AVX2、FMA、F16C、BMI1/2，OSXSAVE 也没有 |
| `1` | AVX、AVX2、FMA、F16C、BMI1、BMI2、OSXSAVE 都有，XCR0 里 YMM 状态打开；没有 AVX-512 |

不声明时照样执行 AVX2、FMA、F16C、BMI2 指令（探针的 `force` 参数），结果正确。**这个变量只改 cpuid 的说法，不改能不能执行。**
所以用 `/arch:AVX` 编译、不检查 cpuid 直接用 AVX 的程序，关掉声明也能跑；只有主动检查、没有就退出的程序才需要声明。

### 速度：同样的点积，SSE 版和 AVX 版（每秒十亿次浮点运算，4 个累加器）

| 程序 | SSE | AVX（256 位） | AVX2+FMA（256 位） | FMA（128 位，VEX 编码） |
|---|---|---|---|---|
| macOS x86_64（Rosetta） | 27.7 | 16.3 | 15.0 | 17.3 |
| Wine 64 位 | 37.2 | 16.8 | 14.0 | 19.1 |
| Wine 32 位 | 20.3 | 15.4 | 14.7 | 13.1 |

VEX 编码的指令（连 128 位的也算）在 Rosetta 下明显比 SSE 慢：64 位慢一半以上。

### 真实程序：FFmpeg 9.1（会按 cpuid 选 SIMD 代码）
BtbN 的 Windows 构建（ffmpeg.org 下载页链接的），`ffmpeg-n9.1-latest-win64-gpl-9.1.zip`，
sha256 `1e595b943f95a3e459b3584de64804fd07e02e61ec8075dc2e6a8ad4b36087da`，只用来测量，不进仓库。
同一个环境只改声明与否，交替各跑两轮（`-benchmark` 的 rtime，秒，越小越好）：

| 测试 | 声明 AVX | 不声明 |
|---|---|---|
| libx264 编码 720p 8 秒（veryfast，4 线程） | 1.94 / 1.94 | 1.19 / 1.20 |
| 1080p→4K lanczos 缩放 + 转 yuv444p | 1.60 / 1.60 | 1.30 / 1.30 |
| H.264 1080p 解码 | 0.43 / 0.43 | 0.42 / 0.43 |

不声明时 x264 编码快 38%，缩放快 19%，解码一样。

### Wine 里的一个坑
`IsProcessorFeaturePresent` 和异常时保存哪些寄存器（XState）不是每个进程自己查的，而是 wineserver 会话里第一个进程
在启动时填进共享内存（`virtual_init_user_shared_data`）。改了声明但旧会话还没结束时，新程序的 cpuid 和
`IsProcessorFeaturePresent` 对不上（实测 cpuid 有 AVX，`IsProcessorFeaturePresent` 没有）。
所以 `env set --avx` 和换运行时一样，先等旧的 wineserver 退出（约 3 秒）；环境里还有程序在运行就不改。

## 结论
- 默认继续声明 AVX：拒绝启动是硬失败，慢一些是软代价；游戏的帧率多数卡在图形翻译上，CPU 的 SIMD 热点只占一部分。
- 给每个环境一个开关 `keainie env set <名字> --avx off`：CPU 密集、不要求 AVX 的程序（视频编码、模拟类游戏）可能明显更快。
- 关的时候明确设成 `0`，免得调用 keainie 的终端里设过的值漏进来。
- 以后用真实游戏（比如用 Unity Burst 的游戏，它会按 cpuid 选 AVX2 代码）测帧率，再决定默认值（BACKLOG B27）。
