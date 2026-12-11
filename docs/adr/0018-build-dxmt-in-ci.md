# 0018 在 CI 上从源码构建 DXMT，带 Keainie 的补丁

- 日期：2026-12-11
- 状态：已采纳（自主决定）

## 背景
B16 查明：DXMT v0.81 把 `IDXGIDevice1::SetMaximumFrameLatency(0)` 当成 0 帧，CPU 和 GPU 串行，窗口吞吐量减半
（bgfx 实测 55.8 对 98.7 fps，见 docs/research/bgfx-d3d11.md）。上游最新代码也还有这个问题。
修它需要改 DXMT 并自己构建。DXMT 要 LLVM 15、Meson、带 Metal 工具链的 Xcode 和一份 Wine 构建目录；本机只有命令行工具，
装 Xcode 要用户登录 Apple ID。GitHub 的 macOS 机器自带 Xcode。

## 决定
1. 补丁放在 `patches/dxmt/`，按 LGPL-2.1-or-later 发布，每个补丁写清楚原因和实测数字。第一个是 0001（帧延迟 0 表示默认值）。
2. 像 Keainie Wine 一样，在 GitHub Actions 上从钉死的 DXMT 提交加补丁构建，发布到本仓库的发布页（附源码），
   在 `pins` 里钉死大小和 sha256，替换现在下载的官方 v0.81。LLVM 15 在 CI 上从官方源码构建并缓存；Wine 构建目录优先用我们
   自己构建 Keainie Wine 的产物，不用别人的二进制。这项工作是 BACKLOG B22。
3. 补丁提交给上游（3Shain/dxmt）要以用户的 GitHub 账号公开发帖，先请用户同意（NEEDS_YOU）。上游接受以后，下一版就去掉这个补丁。

   **更新（2026-12-11）**：用户同意提交上游（「都可以，互相帮助」）。但 DXMT 不接受 AI 写的或参与写的代码，也不要开 PR；
   GitHub issue 只给内部用，报 bug 要走他们的 Discord。所以不在 GitHub 上发帖，也不提交补丁代码：改为写一份只讲发现的报告
   （docs/upstream/dxmt-frame-latency.md），由用户本人在 Discord 发，修复由上游开发者自己写。上游修好后去掉补丁。

## 后果
- 以后 DXMT 的问题可以自己修，不用等上游发版；代价是要跟上游的版本，每次升级都要重新应用补丁并重测。
- 在 B22 完成前，用户用的仍是官方 v0.81，受这个 bug 影响的程序窗口模式会慢一半。
