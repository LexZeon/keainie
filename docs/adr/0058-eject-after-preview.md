# 0058 预览完推出这次挂上的光盘；CI 上真的挂载一次

- 日期：2026-12-11
- 状态：已采纳（顾问审查 b607a42）

## 背景
顾问对 ADR 0057 提了三点：
1. `diskutil image attach` 在 macOS 15（最低支持的版本，ADR 0022）上是不是真的有；
2. 挂载发生在 plan 里，`--dry-run` 也会挂。Keainie.app 先预览，再对「从网上下载的」文件弹确认框，用户点取消以后访达里多一个盘；
3. 老游戏光盘的防拷贝（SafeDisc、SecuROM、StarForce）要靠 Windows 驱动，装得上、启动不了，用户会以为是 Keainie 坏了。

## 决定
1. 加测试 `mounts_a_real_image`：用 `hdiutil makehybrid` 做一个映像，真的挂载、再挂一次（要复用同一个挂载点）、找程序、推出。
   CI 的 `cargo test` 跑在 macos-15 上，每次提交都会在 15 上实际走一遍 `diskutil image attach`。
   本机 diskutil(8) 写着 image 子命令从 macOS 13 起有。本机这个测试 0.6 秒。
2. `Disc` 记 `newly_mounted`（这次 `keainie open` 挂上的，不是本来就挂着的）：
   - `--dry-run`、`--no-launch` 结束时（准备环境失败时也一样）把它推出（`diskutil eject`），真正运行时再挂；
   - 光盘上的程序不能运行（不是 exe、反作弊、读不出来）时也推出；
   - 找不到安装程序时不推出：错误信息让用户在访达里打开它。
   这样每个调用者（Keainie.app、MCP、命令行）都不用自己处理。代价是 Keainie.app 和 MCP 的流程要挂两次，本机一次挂载约 0.4 秒。
3. 防拷贝识别记进 BACKLOG（B71）：只识别、只提示，不拒绝安装，绝不绕过（免 CD 补丁不在范围内，LEGAL.md）；标记文件名要按公开资料核实。

## 实测
- 映像没挂载时 `open --dry-run`：打印计划后推出，提示「真正运行时会再挂上」；`--json` 里 `newly_mounted` 是 true，结束后没有挂着。
- 映像本来就挂着时预览：不推出。
- 光盘上的 SETUP.EXE 不是能识别的程序：报错，光盘已推出。
- Keainie.app 打开带「从网上下载」标记的映像：确认框出来时光盘已经不在了，点取消不留盘。
- CI 结果：26a7f13 在 GitHub 的 macos-15-arm64 运行器上 `disc::tests::mounts_a_real_image ... ok`，`diskutil image attach` 在 macOS 15 上能用。
