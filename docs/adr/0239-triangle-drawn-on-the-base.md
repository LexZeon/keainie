# ADR 0239：三角形在底座上画出来了

- 状态：已采用（底座轮，接 ADR 0234 第 5 条、ADR 0238）
- 日期：2026-12-14
- 靠的是：文档「D3D11CreateDeviceAndSwapChain」「ID3D11Device::CreateVertexShader」「CreatePixelShader」「IDXGISwapChain::Present」
  （着色器可以是事先编好的字节码，不一定运行时编）；对照的是 Wine k7 + DXMT v0.81（Keainie k1）跑同一个程序打的（ADR 0234 第 5 条定的标准）。

## 背景

ADR 0238 以后，三角形题（`tools/nt-answers/triangle.c`）在底座上建好了 D3D11 设备和交换链，停在编着色器：
Wine 的 d3dcompiler_47.dll 导入 wined3d.dll，wined3d 初始化要它自己的 unix 库，底座不装运行时自己的 unix 库（ADR 0235），
`LoadLibrary("d3dcompiler_47.dll")` 答空（困难地图里记着）。这一步和「底座经 DXMT 画出来」不是一回事：游戏一般带编好的着色器，不在运行时编。

## 决定

1. **三角形题能用编好的着色器**：当前文件夹里有 `triangle.vs.dxbc`、`triangle.ps.dxbc` 就直接交给 `CreateVertexShader`、`CreatePixelShader`，
   打 `Triangle/shaders	file`；没有就照旧运行时编（打 `compile_vs`、`compile_ps`），带 `--save-shaders` 时把编出来的写成这两个文件。
   别的步骤、打的东西都不变。真 Windows 上照旧能运行时编。
2. **编好的着色器进仓库**（`tools/nt-answers/triangle/`，724 和 380 字节）：在 Wine k7（`k7probe` 环境，DXMT）上跑
   `triangle.exe 0 --save-shaders` 写出来的，是 Wine 的 d3dcompiler（vkd3d-shader）把 triangle.c 里我们自己写的 HLSL 编成的 DXBC，
   不是谁的文件。旁边放 Wine k7 用这两个文件跑出来的答案 `wine-k7.tsv`（12 行）。
3. **每轮多看一项记分**：`tools/nt-answers/triangle.sh <keainie-base> <ntdll.dll> <工作文件夹>` 编程序、摆好着色器和 DXMT 的三个 dll、
   在底座上跑、和 `wine-k7.tsv` 逐行比，打「三角形 12 / 12」。它会在屏幕上开一个窗口，所以不进 `scripts/check.sh`，和窗口题、整卷一样每轮手动跑。
4. d3dcompiler 要 wined3d 的事照旧留在困难地图里，单独定（给 wined3d 的 unix 那一半做替身，还是换一个不靠 wined3d 的编译器），不在这一轮做。

## 测了什么

- Wine k7 + DXMT：运行时编的那次每步都是 0、中心 `FF3300FF`、角上 `000066FF`、交出去 0、`done ok`；用写出来的两个文件再跑一次，
  除了 `shaders	file` 代替两行 `compile_*`，一样。
- 底座（release，x86_64，`--ntdll-start` 用运行时的 ntdll.dll）：12 行和 Wine k7 用文件跑的**一字不差**，连跑 5 次都一样；
  `triangle.sh` 在新文件夹里从头摆一遍也是 12 / 12。读回的两个像素证明 DXMT 真的在底座给的 Mac 窗口的图层上画了，不是只答了 0。
- 底座上还会打几个「还没做这个系统调用」（NtUserPeekMessage、NtUserDestroyWindow、NtGdiOpenDCW 这些），这个程序不靠它们的答案；
  停留模式（`triangle.exe 3000`）要 PeekMessage 才能正常收消息，留给下一轮。

## 量过的

| 整个程序跑完（8 次 / 6 次的中位） | 底座 | Wine k7（`keainie run`，wineserver 热着） |
|---|---|---|
| 三角形 | 390 毫秒（386–395） | 557 毫秒（554–565） |
| 空程序 | 55 毫秒（ADR 0237、0238 量的） | 74 毫秒 |
| 减掉空程序，三角形自己 | 约 335 毫秒 | 约 483 毫秒 |

两边用的是同一个 DXMT、同一个 Metal，差在窗口、消息、注册表这些 Wine 要经 wineserver、winemac.drv 来回的地方。
底座这边头一回开 Mac 窗口连装 AppKit 约 100–120 毫秒（ADR 0238），占了三角形自己那 335 毫秒的三分之一左右，是以后值得藏起来的一块。
Wine 那边的数字含 `keainie run` 自己的开销（量空程序时也含，减掉了大半）。

## 后果

- ADR 0234 定的「自己编的 D3D11 小程序在底座上经 DXMT 画出三角形，和 Wine k7 + DXMT 打的一样」做到了。
- 下一步照游戏要的走：PeekMessage（收 Mac 窗口的事件、程序不停画时窗口不转圈）、DestroyWindow（拆 Mac 那一半），
  然后是 GDI（别的窗口上 Mac 屏幕）。ShowWindow 不激活的命令（SW_SHOWNOACTIVATE、SW_SHOWNA）现在 Mac 窗口也会抢前台，PeekMessage 那一轮一起改。
