# M2 图形：DXMT、Wine 构建和 msync（2026-12-11 调研）

## DXMT

- 仓库 3Shain/dxmt，最新 **v0.81**（2026-12-08），发布包 `dxmt-v0.81.tar.gz`，35092578 字节，
  sha256 `476e59eccd974c3dc74510ea8a9d8d923684414ff1a67c3c76d919cc05eccbe3`。
- **许可证：LGPL 2.1**，版权归 Feifan He for CodeWeavers。v0.80 是最后一个 MIT 版本（v0.80 发布说明）。
  LGPL 允许 Keainie 在用户机器上从官方发布页下载使用；仓库里不放它的二进制。
- 支持 D3D11 和 D3D10，32 位和 64 位程序都支持。D3D12 在开发中，没有发布（v0.81 发布说明）。
- v0.81 起支持 ARM64 Wine，也能编成 ARM64EC，配合 FEX 等转译器跑 x86_64 游戏。**这是 Rosetta 收紧以后的长期替代路线**。
- 要求：macOS 14 以上（推荐 15），所有 Apple 芯片的 Mac，Wine 8 以上（wiki「Device, system and runtime specification」）。
- 安装（wiki「Installation Guide for Geeks」）：`winemetal.so` 放进 `<wine>/lib/wine/x86_64-unix/`，
  `winemetal.dll` 放进 `<wine>/lib/wine/x86_64-windows/` 和环境的 `system32`；`d3d11.dll`、`dxgi.dll`、
  可选的 `d3d10core.dll` 按构建方式放进 Wine 或环境。非 builtin 构建要设 `WINEDLLOVERRIDES="dxgi,d3d11,d3d10core=n,b"`。
- 调试和性能相关的环境变量：`DXMT_LOG_LEVEL`、`DXMT_LOG_PATH`、`DXMT_SHADER_CACHE`、`DXMT_SHADER_CACHE_PATH`（docs/DEVELOPMENT.md）。

### 关键限制：官方 Wine 构建用不了 DXMT

DXMT v0.81 的 `src/winemetal/unix/winemetal_unix.c`（`_CreateMetalViewFromHWND`）要从 Wine 的 Mac 驱动里拿到
`get_win_data`、`release_win_data`、`macdrv_view_create_metal_view`、`macdrv_view_get_metal_layer` 这几个函数，
才能把 Metal 画面放进游戏窗口。获取方式有两种，有一种就行：

1. `dlsym(RTLD_DEFAULT, "macdrv_functions")`，这是 CrossOver 的 Wine 导出的函数表；
2. 直接 `dlsym` 这几个函数名。

**本机实测**：wine-stable-11.0_1 的 `lib/wine/x86_64-unix/winemac.so` 只导出了 `__wine_unix_call_funcs`、
`__wine_unix_call_wow64_funcs` 两个符号，两种方式都拿不到。结论：在官方构建上装 DXMT，游戏画面出不来。

### 基线：官方 Wine 上的 D3D11（本机实测，2026-12-11）

用 `tools/d3d11-probe`（自己写的探针：画旋转三角形，读回像素，报告特性级别和帧率）在 wine-stable-11.0_1 上测：

| 渲染器 | DXGI 报告的显卡 | 特性级别 | 结果 |
|---|---|---|---|
| wined3d（默认，OpenGL） | NVIDIA GeForce 6800（不认识 GL 厂商「Apple」，按 NVIDIA 猜） | 9_3 | 创建着色器失败（DXBC 解析失败） |
| wined3d（`WINE_D3D_CONFIG=renderer=vulkan`，MoltenVK） | Apple M2 Max | 9_3 | 同上 |

64 位和 32 位结果一样。结论：**官方构建上，连最简单的 D3D11 程序都跑不起来**，D3D10/11 必须走 DXMT。

## msync

- 上游 Wine 和官方 macOS 构建都不带 msync。
- CrossOver 的 msync 要求进程和 wineserver 的 `WINEMSYNC` 一致，否则进程启动时直接退出；Keainie 的补丁 0002 让进程跟随服务端（[ADR 0011](../adr/0011-msync-follows-running-wineserver.md)）。
- **CrossOver 26 基于 Wine 11.0，Mac 上自带 MSync，不再带 ESync**（CodeWeavers 公告；Phoronix「CrossOver 26 Released」）。

### msync 收益实测（B8，2026-12-11）

`tools/sync-bench`（自写，MIT）：每项跑 2 秒，输出每秒完成次数。Keainie Wine 开、关 msync 和官方 Wine 交替跑，
每次切换前等 wineserver 完全退出（否则按补丁 0002，进程会跟随旧服务端的模式）。M2 Max。

| 64 位（3 次平均） | msync | wineserver | 官方 Wine（wineserver） | msync ÷ wineserver |
|---|---|---|---|---|
| 两线程事件来回（SetEvent + Wait） | 205,956/s | 45,596/s | 42,826/s | 4.5 倍 |
| 4 线程抢互斥体 | 2,110,042/s | 108,024/s | 102,184/s | 19.5 倍 |
| 等一个有信号的事件（只测调用开销） | 11,452,159/s | 109,468/s | 101,539/s | 105 倍 |

| 32 位 WoW64（2 次平均） | msync | wineserver | msync ÷ wineserver |
|---|---|---|---|
| 两线程事件来回 | 169,862/s | 42,326/s | 4.0 倍 |
| 4 线程抢互斥体 | 1,523,362/s | 109,963/s | 13.9 倍 |
| 等一个有信号的事件 | 8,244,626/s | 106,863/s | 77 倍 |

每次之间的差别在 ±3% 以内。原始数字：64 位 msync 事件来回 209143 / 205362 / 203363，wineserver 46162 / 45130 / 45497，
官方 43119 / 41988 / 43372；互斥体 msync 2055295 / 2103624 / 2171207，wineserver 108036 / 110323 / 105714，官方 100812 / 104933 / 100807；
等待 msync 11371888 / 11517062 / 11467526，wineserver 109054 / 108858 / 110491，官方 101616 / 101928 / 101072。
32 位 msync 172669 / 167055、1491389 / 1555334、8256857 / 8232395；wineserver 42791 / 41860、108802 / 111124、106232 / 107494。

不走 msync 时，每次同步调用都要和 wineserver 进程通信一次，所以上限大约是每秒 10 万次；msync 让大部分调用在进程内完成。
游戏和启动器里线程同步非常频繁，这是官方 Wine 构建（没有 msync）跑游戏慢的主要原因之一（[ADR 0013](../adr/0013-msync-default-measured.md)）。

## CrossOver 的 LGPL 源码

- CodeWeavers 公开发布源码：`https://media.codeweavers.com/pub/crossover/source/crossover-sources-<版本>.tar.gz`。
  目录列表对命令行返回 403，但文件本身可以直接下载。本机 HEAD 实测：

| 版本 | 字节数 | 发布时间 |
|---|---|---|
| 26.3.0 | 149054023 | 2026-07-21 |
| 26.2.0 | 149047436 | 2026-06-09 |
| 26.1.0 | 149051164 | 2026-04-09 |
| 26.0.0 | 149088274 | 2026-02-10 |

- GitHub 上的 PhoenicisOrg/winecx 是它的镜像，但只更新到 25.1.0。

## 其他图形路线

- **DXVK-macOS**（Gcenx/DXVK-macOS，Zlib 许可证）：最新发布还是 v1.10.3 的重打包（2024-07-23），基于旧版 DXVK。
  走 Vulkan → MoltenVK → Metal，不需要改 Wine。官方 Wine 构建自带 `libMoltenVK.dylib`（本机确认）。
- **wined3d**：Wine 自带，走 OpenGL，兜底用。
- **D3DMetal**：Apple 闭源，只能用用户自己装的那份（见 LEGAL.md）。

## 自建 Wine 的实现要点（2026-12-11）

- CrossOver 26.3.0 源码确认：`dlls/winemac.drv/d3dmetal.c` 以 `DECLSPEC_EXPORT` 导出 `macdrv_functions`，前 10 个字段
  和 DXMT v0.81 读的布局完全一致；msync 由 `WINEMSYNC=1` 打开（`dlls/ntdll/unix/msync.c`、`server/msync.c`）。
- 这版 Wine 的 DLL 搜索顺序是：Wine 自带目录在前，`WINEDLLPATH` 在后，所以 `WINEDLLPATH` 换不掉内置的 d3d11。
  CrossOver 有一个导出函数 `prepend_dll_path`（CW Hack 24067），但 Wine 里没有调用它的地方。
  Keainie 加了补丁 `patches/wine/0001`：新环境变量 `WINEDLLPATH_PREPEND`，排在 Wine 自带目录前面。
- DXMT v0.81 发布包的 DLL 带「Wine builtin DLL」标记，目录结构和 Wine 的 `lib/wine/<架构>-<windows|unix>` 一样。
  按环境启用：`WINEDLLPATH_PREPEND=<DXMT 目录>`，再把 `winemetal.dll` 放进环境的 system32（64 位）和 syswow64（32 位）。
- 构建：`scripts/build-wine.sh`。unix 部分和构建工具编成 x86_64（Apple clang `-arch x86_64`），PE 部分用 Homebrew 的
  mingw-w64（GCC 16.2）。原生 arm64 单独编工具行不通：configure 在 aarch64 上强制要求 PE 交叉编译器。
- 依赖库（原型阶段）：链接官方构建 `lib/` 里的 x86_64 dylib。这些库的安装名不带路径（比如 `libfreetype.dylib`），
  Wine 的 configure 会因此记下错误的库名，构建用的副本要先把安装名改成绝对路径。gnutls 的头文件来自 Homebrew（3.8.14），
  库是 3.8.7；Wine 用 dlsym 加载 gnutls，可选函数缺了会退回。以后在 CI 里从源码构建依赖，去掉这层借用。

## 结果：Keainie Wine + DXMT（本机实测，2026-12-11）

M2 Max / macOS 27.2.1，Keainie Wine（CrossOver 26.3.0 源码 + 补丁 0001）+ DXMT v0.81，`tools/d3d11-probe`，
1280x720 窗口，不等垂直同步，每次 5 秒：

| | 官方 Wine（wined3d） | Keainie Wine（wined3d） | Keainie Wine + DXMT |
|---|---|---|---|
| DXGI 报告的显卡 | GeForce 6800（猜错） | Apple M2 Max | Apple M2 Max |
| 特性级别 | 9_3 | 9_3 | **11_0**（DXMT 报告最高支持 11_1） |
| 着色器 / 渲染 | 创建着色器失败 | 创建着色器失败 | vs_5_0 正常，读回像素正确 |
| 帧率，64 位 | 跑不起来 | 跑不起来 | 5 次 354～490 fps，中位数 424 |
| 帧率，32 位（WoW64） | 跑不起来 | 跑不起来 | 469、359 fps |

这两行是窗口出图帧率，后来测到会被 macOS 限在约 120，不能用来比较，见下面「出图帧率上限」。

- 确认用的是 DXMT：进程加载了 `winemetal.dll`；映射进内存的 d3d11/dxgi 的 SizeOfImage 是 3704 KB / 1388 KB，
  和 DXMT 的文件一致（Wine 自己的是 3860 KB / 1444 KB）。`wined3d.dll` 也会被加载，那是 Wine 的 `d3dcompiler_47`
  导入的（探针在运行时编译 HLSL），不参与渲染。
- msync 在工作：日志里有 `msync: up and running`。
- 帧率波动大，是窗口模式下系统合成器的影响。这个探针只能证明「能跑、走对了路径」，性能结论要等真实游戏的测试。
- 发现并修了一个卡住的问题：运行时升级后，Wine 会在启动程序前自动更新环境，并弹窗问要不要装 Mono/Gecko，
  弹窗没人点就一直卡着。现在启动时默认带 `WINEDLLOVERRIDES=mscoree,mshtml=`，和初始化时一致。
- 去掉 PE 文件里的 DWARF 调试段后，运行时从 1.4 GB 降到 654 MB（官方构建 682 MB）。

## D3D9（本机实测，2026-12-11）

DXMT 只管 D3D10/11，D3D9 仍走 Wine 自己的 d3d9 → wined3d（OpenGL）。用 `tools/d3d9-probe`（固定管线画旋转三角形，
读回后台缓冲，1280x720，不等垂直同步）测：

| | 显卡（wined3d 按 GL 能力猜） | 着色器版本 | 64 位 | 32 位（WoW64） |
|---|---|---|---|---|
| 官方 Wine | GeForce 6800 | VS/PS 3.0 | 3025 fps，读回正确 | 4 次里 2 次在启动时崩溃（页错误在 Wine 的 32 位系统 DLL 里，和 D3D9 无关），成功的 2425、2766 fps |
| Keainie Wine | GeForce 8800 GTX | VS/PS 3.0 | 3199 fps，读回正确 | 4 次全部成功，3035～3137 fps |

结论（[ADR 0008](../adr/0008-d3d9-stays-on-wined3d.md)）：D3D9 暂时留在 wined3d，不另找方案；等真实 D3D9 游戏测过再定。
DXVK-macOS 的 d3d9 停在 v1.10.3（2023），只作为以后的备选。
崩溃时 Wine 的调试器会等人点对话框，`keainie run` 跟着卡住，这一点单独处理（BACKLOG B13）。

## 出图帧率上限（B15，本机实测，2026-12-11）

> 2026-12-12 更正：这一节的 120 上限只对**不在前台**的窗口有效。同一个程序放到前台，窗口 255～577 fps，盖满屏幕 272～507 fps
> （[ADR 0118](../adr/0118-present-cap-only-in-background.md)）。下面保留当时的记录，测试程序都不在前台。

> 真实引擎（bgfx）在重负载下，DXMT 的窗口吞吐量还会减半。原因不是出图上限，是 DXMT 把帧延迟 0 当成 0 帧，见 [bgfx-d3d11.md](bgfx-d3d11.md)。

上一轮 DXMT 的 D3D11 探针是 370～490 fps，这一轮稳定在约 120 fps。逐项排除的结果：

| 试了什么 | 结果 |
|---|---|
| 去掉本轮新加的注册表项（ShowCrashDialog） | 仍是 120 |
| `DXMT_CONFIG=d3d11.preferredMaxFrameRate=1000` / `=60` | 都是 120（info 日志确认读到了配置；`maxFeatureLevel=10_0` 生效，特性等级变成 10_0） |
| 窗口 1280x720、960x540、640x360、320x180，全部在 280 Hz 的主屏内 | 都是 120 |
| 同一个 D3D9 探针：wined3d 走 OpenGL / 走 Vulkan（MoltenVK） | OpenGL 3175 fps；Vulkan 115 fps |
| 显示器睡眠（`pmset -g log`） | 两次测量之间主屏一直亮着，不是这个原因 |

DXMT 源码（v0.81，只读）：presenter 把 CAMetalLayer 的 `displaySyncEnabled` 设为 false；`SyncInterval=0` 并且没有设置 `preferredMaxFrameRate` 时，不限帧。

结论：现在这台 Mac 上，窗口模式下经过 CAMetalLayer 出图（DXMT、MoltenVK 都一样）被限制在约 120 fps，
上限来自 macOS 的显示和合成这一层，不是 DXMT 的问题。上一轮为什么能超过 280，没能复现出条件。
所以出图帧率只能作参考，不能用来比较翻译层的快慢（[ADR 0010](../adr/0010-offscreen-throughput-for-perf-comparisons.md)）。

### 原生 Metal 程序也是 120（B16，2026-12-11）

用 `tools/metal-present`（不经过 Wine 的原生 Metal 程序，CAMetalLayer 清屏后立刻出图）在同一台机器上测，
主屏 AW2726DL 的显示模式是 280 Hz（`CGDisplayModeGetRefreshRate` 280.0，刷新间隔 3.6 毫秒，不是可变刷新率）：

| 条件（arm64 原生，3～4 秒） | fps | 等 `nextDrawable` 的时间 |
|---|---|---|
| 窗口 640x360，垂直同步关 / 开 | 120.0 / 120.0 | 97～98% |
| 加一个要求 280 Hz 的 display link（`preferredFrameRateRange`） | 120.0 | 97～98% |
| drawable 2 个 / 3 个 | 120.0 / 120.0 | 98% |
| 盖满主屏的无边框窗口（2560x1440），垂直同步关 / 开 | 120.0 / 120.0 | 97% |
| x86_64 版（Rosetta），垂直同步关 / 开 | 120.0 / 120.0 | 95～96% |
| 包成 .app 用 `open` 启动 | 120.0 | 97% |

开着垂直同步也只有 120，说明合成器给这些窗口的刷新就是 120 Hz，和 DXMT、Wine、Rosetta 都无关，Keainie 这一侧没有可改的地方。
这些测试里程序都**没有成为前台应用**（`NSApp.isActive` 为 0：从命令行或 `open` 启动的程序，macOS 14 起抢不到焦点）。
还没测的两种情况要有人点一下窗口：前台应用的窗口、系统的原生全屏（单独的空间，可能直接上屏）。手动测法：

```bash
tools/metal-present/build.sh
open -n --stdout /tmp/mp.txt target/metal-present/MetalPresent.app --args 10 0 3 0 640 360 0
# 窗口出来后马上点它一下，10 秒后看 /tmp/mp.txt 的 fps 和 active_at_end
```

D3D11 探针新增**离屏吞吐量**：同样的画法画进离屏纹理，不调用 Present，最多 3 帧在途。这个数和显示器、合成器都无关：

| Keainie Wine + DXMT，1280x720 | 出图 fps | 离屏 fps（3 次） |
|---|---|---|
| 64 位 | 120.3 | 11803、11783、11853 |
| 32 位（WoW64） | 120.1～120.2 | 11281、11209、11379 |

以后 D3D11 的性能改动都拿离屏 fps 比较，3 次之间的差别在 1% 左右。

## 决定（自主决定，2026-12-11）

1. **P0：Keainie 自己的 Wine 运行时**，从 CrossOver 26.3.0 的官方 LGPL 源码构建。一次同时拿到 msync 和
   DXMT 需要的 `macdrv_functions`。构建在公开的 CI 里完成、可复现，随构建一起提供完整的对应源码，满足 LGPL。
   这会改变 LEGAL.md 里「只下载第三方官方构建」的说法，改成「也可以使用 Keainie 从官方源码公开构建的 LGPL 组件」。
2. **P1：DXMT 组件**。`keainie` 从 3Shain/dxmt 发布页下载钉死版本（v0.81），装进上面这个运行时；环境的图形后端选 `dxmt`
   时自动设置 DLL 覆盖；用真实的 D3D11 程序验证画面和帧率。
3. **P2（兜底，可选）**：在官方 Wine 上用 DXVK-macOS + MoltenVK，作为 Keainie Wine 准备好之前的临时 3D 路线。

等顾问的 M2 计划送达后对照调整。
