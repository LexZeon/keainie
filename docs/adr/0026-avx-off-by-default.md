# 0026 新环境默认不向程序声明 AVX

- 日期：2026-12-11
- 状态：已采纳（自主决定）；取代 ADR 0025 里「默认声明」那一条

## 背景
ADR 0025 只用 FFmpeg 测过声明 AVX 的代价，认为只有少数 CPU 密集程序受影响，保留了默认声明。
接着用微软官方 .NET 10 运行时测（docs/research/rosetta-avx.md）：RyuJIT 看到 AVX 就把所有浮点代码编成 VEX 编码，
Rosetta 下标量双精度慢 44%（n-body 129k → 72k 次/秒，不声明时和原生 arm64 的 132k 几乎一样），
矩阵运算慢 36%，`Vector<T>` 慢 48%。自带 .NET 6+ 运行时的游戏会整体受影响，而且用户看不出原因。
不声明时全部探针（D3D9、D3D11、网页控件、.NET、32/64 位）都正常，bgfx 帧率不变。

## 决定
- 新环境默认不声明（`advertise_avx: false`，启动时设 `ROSETTA_ADVERTISE_AVX=0`）。
- 程序报「需要 AVX」「CPU 不支持」时，用 `keainie env set <名字> --avx on` 打开（Rosetta 能执行 AVX/AVX2）；
  建环境时也可以直接 `env create <名字> --avx on`。
- 已有环境的配置里存着当时的值，不自动改。

## 后果
- 检查 cpuid 后拒绝启动的程序（多是近几年的 3A 游戏，大多要 D3D12，现在本来也跑不了）第一次会报错，要改设置。
- AGENTS.md 写明怎么认出这种情况、怎么改。以后有了游戏兼容数据库，可以按游戏自动打开。
