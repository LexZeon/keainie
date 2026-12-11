# Rosetta 之后的路线（B7，2026-12-11 调研）

本机：M2 Max，macOS 27.2.1。Keainie 现在的 Wine（官方构建和自建的 Keainie Wine）都是 x86_64 程序，**完全依赖 Rosetta 2**。

## 苹果的时间表

来源：苹果开发者新闻「Upcoming changes to Rosetta support for Intel-based macOS apps」（2026-09-01，
https://developer.apple.com/news/?id=w5ngl9k2）。

- macOS 26.4 起：启动依赖 Rosetta 的程序时，可能弹出系统提示。
- **macOS 27 是最后一个支持 Rosetta 的版本**。之后，只有 Intel 版本的程序不能再在 Apple 芯片上运行。
- 例外：给「不再维护、依赖 Intel 框架的老游戏」保留一部分 Rosetta 功能。**怎样才算这一类，公告没有说**。
- Linux 虚拟机里运行 Intel 程序的 Rosetta 会继续支持（同一批报道，例如 MacRumors 2025-06-10、2026-06-10）。
- macOS 28 预计 2027 年秋天发布。Keainie 现在这条路，最晚到那时就可能失效，至少会失去保障。

## 原生 ARM64 Wine 的现状

- **Wine 11.23**（2026-11-27，开发版）开始支持 ARM64 macOS（Phoronix、WineHQ 发布公告）。Wine 自己的代码在 Apple 芯片上原生运行；
  x86/x86-64 的 Windows 程序走 ARM64EC/WoW64 的模拟接口（源码里有 `dlls/xtajit64`），模拟器用 FEX（社区报告用的是自己编译的 FEX）。
- **门槛：需要苹果签发的 entitlement**。我们读了 Wine 11.23 官方源码包（dl.winehq.org，47,026,792 字节）：
  - `loader/wine_arm64_entitlements.plist` 只有一项：`com.apple.developer.cross-architecture-support`。
  - `configure.ac` 在 aarch64 分支：没有提供描述文件、或者只用 ad-hoc 签名时，都会警告
    「Wine will crash on launch on an unmodified macOS system」。
  - 加载器的链接参数：`-pagezero_size,0x200000000`，以及 `-x86_64_layout_emulation`（有才加）。
- `com.apple.developer.*` 属于受限 entitlement，要靠苹果签发的描述文件（provisioning profile）。社区（nixpkgs PR #596152、
  NixOS Discourse「x86_64-darwin removal and Wine」）报告：
  - 需要**付费的 Apple Developer 账号**；或者关掉 AMFI（降低系统安全性，Keainie 不会这样建议用户）。
  - 描述文件和具体的 Mac 绑定，App ID 全球唯一，**这样签出来的 Wine 不能直接发给别人用**。
  - 有一个免费账号也能拿到的版本，但 Wine 目前还用不了。
  - 目前看来只有 CodeWeavers（CrossOver）能以可分发的方式使用这个 entitlement。
- **CrossOver Preview** 从 2026 年 7 月起有原生 ARM64 版，x86 程序不经过 Rosetta（CodeWeavers 博客；原文我们读取时被拒绝访问，
  这里用的是转述）。CrossOver 27 的 LGPL 源码包目前在 `media.codeweavers.com/pub/crossover/source/` 查不到（27.0.0～27.1.0 都是 404）。
- **DXMT v0.81** 已经带 `aarch64-windows` 和 `aarch64-unix/winemetal.so`，图形这一层已经为 ARM64 准备好。

## 可选路线

| 路线 | 现状 | 风险 |
|---|---|---|
| A. 继续用 x86_64 Wine + Rosetta | 现在能用，性能已经实测（DXMT、msync） | macOS 28 起不再有保障；能不能算进「老游戏」例外，没人知道 |
| B. 原生 ARM64 Wine + FEX（上游 Wine 11.23+，以后 CrossOver 27 源码） | 上游刚支持，还很粗糙 | 要苹果签发的 entitlement：项目得有付费开发者账号，并且能拿到可分发的授权；或者等 Wine 支持免费账号的版本 |
| C. Linux 虚拟机 + Rosetta for Linux + Wine/Proton | 苹果承诺继续支持 Linux 虚拟机里的 Rosetta | 虚拟机里的 GPU 加速很弱；路线最长 |

## 结论

见 [ADR 0014](../adr/0014-post-rosetta-strategy.md)。
