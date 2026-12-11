# Keainie 对 DXMT 的补丁

在 DXMT 官方源码（钉死的提交）上按文件名顺序应用这里的补丁，构建见 BACKLOG B22（在 CI 上构建，本机没有 Metal 工具链）。

- DXMT 从 v0.81 起是 LGPL-2.1-or-later，这些补丁也按 **LGPL-2.1-or-later** 发布（不是仓库其他部分用的 MIT）。
- 每个补丁只做一件事，开头写清楚为什么需要它和实测数字。
- DXMT 不接受 AI 写的或参与写的代码，也不要开 PR；GitHub issue 只给内部用，报 bug 走他们的 Discord。
  所以这里的补丁不提交上游，只把发现（现象、原因、数字）交给用户本人去报，由上游开发者自己写修复。
  报告放在 `docs/upstream/`。上游修好后，删掉对应的补丁。

| 补丁 | 作用 |
|---|---|
| 0001-d3d11-frame-latency-0-means-default | `IDXGIDevice1::SetMaximumFrameLatency(0)` 按文档恢复默认的 3 帧；原来当成 0 帧，每次 Present 都等这一帧在 GPU 上跑完，CPU 和 GPU 串行，窗口吞吐量减半（bgfx 默认就传 0）。发现报告：[docs/upstream/dxmt-frame-latency.md](../../docs/upstream/dxmt-frame-latency.md) |
