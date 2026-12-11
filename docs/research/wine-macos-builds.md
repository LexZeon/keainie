# macOS 上的 Wine 构建（2026-12-11 核实）

> 2026-12-11 补充（B57，ADR 0064）：下面说的这些包由 Gcenx 个人维护，仓库自称「The Official Winehq macOS Packages」，
> 但不是 WineHQ 自己发布的。Keainie 现在叫它「Gcenx 构建」，不叫官方；这份笔记里写的「官方构建」都指它。

## 结论

- WineHQ 维基的 macOS 页（<https://gitlab.winehq.org/wine/wine/-/wikis/MacOS>）推荐两种装法：Homebrew 的
  `wine-stable`、`wine@devel`、`wine@staging`，或 MacPorts。
- Homebrew 这三个包在 **2026-09-01 被停用**，原因是 `fails_gatekeeper_check`（本机 `brew info --cask` 实测）。
- 这三个包的下载地址都指向 **Gcenx/macOS_Wine_builds** 的 GitHub 发布页。包里注释说明这些是新维护者的包，以后会并入 WineHQ。
  所以 Keainie 直接从同一个发布页下载，钉死版本和 sha256（见 `crates/keainie-wine/src/pins.rs`）。
- 构建都是 **x86_64** 程序（文件名 `macos-x64`），在 Apple 芯片上要靠 Rosetta 2。
- 支持 macOS 10.15.4 及更新版本（维基原文）。
- Homebrew 包声明依赖 `gstreamer-runtime`（音视频解码，影响游戏过场动画），Keainie 目前没装它，见待办。

## 已钉死的版本

| id | 发布日期 | 文件 | 字节数 | sha256 |
|---|---|---|---|---|
| wine-stable-11.0_1（默认） | 2026-04-16 | wine-stable-11.0_1-macos-x64.tar.xz | 185303032 | b50dc50ec7f41d58b115a6b685d4d1315ba3c797bd3aa0f49213f2703cb82388 |
| wine-devel-11.23 | 2026-12-04 | wine-devel-11.23-macos-x64.tar.xz | 225802776 | 65b8b5c9a3efce2c9048e3f1210d2e16800266fd641b4ed608a74332fad23a40 |

sha256 取自 GitHub 发布页 API 的 `digest` 字段。stable 的值和 Homebrew 包里写的一致。

## 还没解决

- **msync**：上游 Wine 和这些官方构建都不带 msync，它只在 CodeWeavers 系的分支里。Gcenx 的 tap 现在只有
  `game-porting-toolkit`、`wine-stable`、`wine@devel`、`wine@staging`，没有 CrossOver 版 Wine。要用 msync，可能得从
  CodeWeavers 公开的 LGPL 源码自己构建，待调研。
- **gstreamer-runtime**：要不要装、从哪装。
- ~~安装包内的目录结构~~：已实测，入口是 `Wine Stable.app/Contents/Resources/wine/bin/wine`，解压后约 682 MB。

## 实测（2026-12-11，M2 Max，macOS 27.2.1，Rosetta 2 已装）

- `keainie runtime install`：下载 + 校验 + 解压共 17 秒；重复运行返回 `already-installed`。
- `wine --version` → `wine-11.0`。
- `env create`：约 13 秒（禁用 Mono、Gecko 提示）。
- 64 位 `cmd`：`PROCESSOR_ARCHITECTURE=AMD64`；32 位 `syswow64\cmd.exe`：`x86`（WoW64），都正常退出。
- `notepad`：Mac 上出现原生窗口（680×528）。
