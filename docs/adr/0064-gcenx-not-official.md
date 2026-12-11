# 0064 Gcenx 的 Wine 构建不叫「官方」

- 日期：2026-12-11
- 状态：已采纳（自主决定；B57，顾问 4）

## 背景
Keainie Wine 依赖、也可以单独用的 `wine-stable-11.0_1` 来自 Gcenx/macOS_Wine_builds。代码、帮助、doctor、MCP 和文档里一直叫它
「官方构建」「官方 Wine」「官方运行时」。顾问指出这不准确。

## 核实（2026-12-11，GitHub 上的一手来源）
- Gcenx/macOS_Wine_builds 是 Gcenx 个人的仓库，简介自称「The Official Winehq macOS Packages」。
- Homebrew 的 `wine-stable` cask 注释说 WineHQ 原来的包已弃用，这些是「新维护者」的包，以后会推回 WineHQ；
  主页指向 WineHQ 维基的 macOS 页；2026-09-01 起因过不了 Gatekeeper 检查被停用。
- WineHQ 维基的 macOS 页推荐用 Homebrew 的这几个包（docs/research/wine-macos-builds.md，当天早些时候读到的）。
  这次再去读，维基对自动抓取开了机器人检查（Anubis），没有绕过，所以这一条沿用早先的记录。
- 也就是说：它是社区维护、WineHQ 维基指向的构建，不是 WineHQ 自己发布的。

## 决定
1. 统一说法：Gcenx 的叫「Gcenx 构建」（第一次出现时说明是社区维护的上游 Wine 构建）；和 CrossOver 系对比时叫「上游 Wine」。
   「官方」只留给真的是各项目自己发布的东西：DXMT 的官方源码和发布、Steam 的官方安装包、GStreamer 的官方包、CodeWeavers 发布的源码包。
2. 改的地方：AGENTS.md、README、LEGAL.md、pins.rs（`OFFICIAL_PREFIX` 改名 `GCENX_PREFIX`）、install.rs、profile.rs、runtime.rs 的注释，
   `help`、`doctor`、MCP 工具说明里给人看的话，`docs/research/wine-macos-builds.md` 的标题（加了说明）。ADR 和其他调研笔记是当时的记录，不改。
3. `runtime list --json` 的 `source` 从 `official:<地址>` 改成 `pinned:<地址>`：它本来的意思是「钉死版本、从发布页装的」，
   连 Keainie 自己的 k1～k5 也是 `official:`，名字不对。这个值只在发现运行时时现算，不存进文件；仓库里只有一个测试用到。
   用户自己指定的还是 `user:<路径>`。

## 验证
- fmt、clippy、全部测试；`runtime list --json` 的 source 都是 `pinned:`；`help` 里 runtime available/install 的说明、
  `doctor` 里 gstoff 那一条（「用的是上游 Wine（Gcenx 构建）」）已经是新说法。
