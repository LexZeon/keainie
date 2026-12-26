# Rosetta 之后的路线（B7，2026-12-11 调研，2026-12-12 更正签名授权和现状）

本机：M2 Max，macOS 27.2.1。Keainie 现在的 Wine（官方构建和自建的 Keainie Wine）都是 x86_64 程序，**完全依赖 Rosetta 2**。

## 苹果的时间表

来源：苹果开发者新闻「Upcoming changes to Rosetta support for Intel-based macOS apps」（2026-09-01，
https://developer.apple.com/news/?id=w5ngl9k2）。

- macOS 26.4 起：启动依赖 Rosetta 的程序时，可能弹出系统提示。
- **macOS 27 是最后一个支持 Rosetta 的版本**。之后，只有 Intel 版本的程序不能再在 Apple 芯片上运行。
- 例外：给「不再维护、依赖 Intel 框架的老游戏」保留一部分 Rosetta 功能。**怎样才算这一类，公告没有说**。
- Linux 虚拟机里运行 Intel 程序的 Rosetta：媒体报道说会继续支持（例如 MacRumors 2025-06-10、2026-06-10），上面那篇苹果公告
  没有提到；苹果关于 Rosetta 的文档页正文没读到。所以不能写成「苹果承诺」。
- macOS 28 预计 2027 年秋天发布。Keainie 现在这条路，最晚到那时就可能失效，至少会失去保障。

## 原生 ARM64 Wine 的现状

- **Wine 11.23**（2026-11-27，开发版）开始支持 ARM64 macOS（Phoronix、WineHQ 发布公告）。Wine 自己的代码在 Apple 芯片上原生运行；
  x86/x86-64 的 Windows 程序走 ARM64EC/WoW64 的模拟接口（源码里有 `dlls/xtajit64`），模拟器用 FEX（社区报告用的是自己编译的 FEX）。
- **门槛：需要苹果签发的 entitlement**。我们读了 Wine 11.23 官方源码包（dl.winehq.org，47,026,792 字节）：
  - `loader/wine_arm64_entitlements.plist` 只有一项：`com.apple.developer.cross-architecture-support`。
  - `configure.ac` 在 aarch64 分支：没有提供描述文件、或者只用 ad-hoc 签名时，都会警告
    「Wine will crash on launch on an unmodified macOS system」。
  - 加载器的链接参数：`-pagezero_size,0x200000000`，以及 `-x86_64_layout_emulation`（有才加）。
- `com.apple.developer.*` 属于受限 entitlement，要靠苹果签发的描述文件（provisioning profile）。
  **签出来的 Wine 可以发给别人用**（2026-12-12 更正；以前写「和具体的 Mac 绑定、只有 CodeWeavers 能分发」，那说的是开发用的描述文件）：
  - 需要**付费的 Apple Developer 账号**。App ID 里有一个自助勾选的选项「Cross-architecture Compatibility Framework」，不用向苹果申请；
    Developer ID 的描述文件写明适用所有设备（第三方报告：jdrly，gw2-on-mac 第 33 号 issue，2026-11-11）。
  - 已经有人这样发布：athei/mach9 的原生 ARM64 Wine（v0.7.0，2026-12-07）。作者在 mach9 第 241 号 issue 里也说，这是在自己的开发者账号里
    打开的选项。
  - 苹果公开的「macOS 支持的能力」对照表里没查到这一项，所以上面都标作第三方报告。
  - 不付费的办法只有关掉 AMFI（降低系统安全性，Keainie 不会这样建议用户）；有一个免费账号也能拿到的版本，但 Wine 目前还用不了
    （nixpkgs PR #596152、NixOS Discourse「x86_64-darwin removal and Wine」）。
- 这个授权给了什么（mach9 的 docs/internals.md）：低 8 GB 地址可以让 Wine 用、进程可以用 4K 页、FEX 可以用硬件的 x86 内存顺序。
- **CrossOver Preview** 从 2026 年 7 月起有原生 ARM64 版，x86 程序不经过 Rosetta（CodeWeavers 博客；原文我们读取时被拒绝访问，
  这里用的是转述）。CrossOver 27 的 LGPL 源码包目前在 `media.codeweavers.com/pub/crossover/source/` 查不到（27.0.0～27.1.0 都是 404）。
- **可以参考的公开代码**（2026-12-12 读了各仓库的许可证文件；用之前还要逐个核对、写归属）：athei/wine（LGPL-2.1+）、athei/FEX（MIT）、
  athei/dxmt（LGPL，仓库里有 COPYING.LIB）、mach9 本身（Zlib）。边界：
  - FEX 的 CONTRIBUTING.md 写明不收 AI 写的代码，所以和 Wine、DXMT 一样，我们不向它提交。
  - mach9 的作者明确不支持把他签名的 wine.app 配别的 Wine 目录（第 241 号 issue），我们不这样做。
- **FEX 和 Rosetta 的速度**（都是别人测的，没有一个是 M2）：7-Zip 单线程 Rosetta 9729、FEX 9240 MIPS（M5 Max，gw2-on-mac 第 21 号 issue）；
  最终幻想 14 测试 FEX 12624、Rosetta 11966（M5 Air，冷机，CrossOver 预览版，blendlogic）。后一个作者自己说差 5.5% 在波动以内，算打平。
- **DXMT v0.81** 已经带 `aarch64-windows` 和 `aarch64-unix/winemetal.so`，图形这一层已经为 ARM64 准备好。

## 2026-12-26 更正：离开 Rosetta 不一定要付费账号

上面说的门槛是对 Wine 的原生 ARM64 版说的。我们自己的底座编成 arm64，只靠自签就跑得了 arm64 的 Windows 程序，x86-64 的由我们自己翻译也跑得对
（两把探路，命令行程序那一段，数在手册的「探路记录」）：x18 用 macOS 26.4 起公开的 `os_set_custom_x18_abi_enabled`；内存先后换带先后的装存指令，慢一两成。
还要苹果授权的只剩 4 KB 的页、低 4 GB 的地址（32 位程序要用）和处理器自带的 x86 内存先后。

## 可选路线

| 路线 | 现状 | 风险 |
|---|---|---|
| A. 继续用 x86_64 Wine + Rosetta | 现在能用，性能已经实测（DXMT、msync） | macOS 28 起不再有保障；能不能算进「老游戏」例外，没人知道 |
| B. 原生 ARM64 Wine + FEX（上游 Wine 11.23+，以后 CrossOver 27 源码） | 上游刚支持；第三方（mach9）已经公开发布能用的版本 | 要付费开发者账号（由用户决定）。有了账号就能自助打开授权、签出能分发的版本 |
| C. Linux 虚拟机 + Rosetta for Linux + Wine/Proton | 媒体报道说 Linux 虚拟机里的 Rosetta 会继续支持，苹果公告里没写 | 虚拟机里的 GPU 加速很弱；路线最长 |

## 结论

见 [ADR 0014](../adr/0014-post-rosetta-strategy.md)。
