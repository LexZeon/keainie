# 给 DXMT 开发者的发现报告：帧延迟 0

DXMT 的规矩（v0.81 源码里的 AGENTS.md、CONTRIBUTING.md 和 issue 模板）：

- 不接受 AI 写的或参与写的代码，不要开 PR；可以把用 AI 做的调研发现分享给开发者。
- GitHub issue 只给内部用，报 bug 先去他们的 Discord：https://discord.gg/zh4tKrs6K4

所以这里只有发现，不附代码，修复由他们的开发者自己写。我们自己的构建仍带 `patches/dxmt/0001`（LGPL 允许），
上游修好后去掉。下面这段英文可以直接贴到 Discord（要用你自己的账号，只能你本人发）。

---

**IDXGIDevice1::SetMaximumFrameLatency(0) makes Present wait for the frame it just submitted (v0.81 and current main)**

Found while benchmarking with an AI assistant (Claude). Per your AI policy this is only a report of findings; no code or PR.

- The docs for `IDXGIDevice1::SetMaximumFrameLatency` say 0 resets the latency to the default of 3, and the valid range is 1 to 16.
- In `src/d3d11/d3d11_device.cpp`, `SetMaximumFrameLatency` passes the value straight to `cmd_queue_.SetMaxLatency()`, so 0 is stored as the queue's maximum latency.
- `CommandQueue::PresentBoundary()` (`src/dxmt/dxmt_command_queue.hpp`) then waits for `frame_count - max_latency_`, which is the frame that was just presented. The CPU and GPU stop overlapping.
- The swap chain's own `SetMaximumFrameLatency` already rejects 0, so only the device-level one is affected.
- bgfx passes 0 by default (`init.swapChain.maxFrameLatency` defaults to 0 and is forwarded unchanged), so bgfx-based games and tools hit this.

Measured on an M2 Max, macOS 27.2.1, DXMT v0.81 release build, a bgfx test that draws 25,600 cubes per frame in a 1280x720 window, three alternating runs each:

| maxFrameLatency passed by the app | fps |
|---|---|
| 0 (bgfx default) | 55.6 / 55.8 / 56.4 |
| 3 | 97.9 / 99.0 / 99.3 |

The same test without a swap chain (no Present) runs at 97.2 fps, so with 3 the windowed run matches it.

The root cause was confirmed with `sample`: during the windowed run the bgfx render thread spends about 44% of its time waiting inside Present, while dxmt-encode-thread and dxmt-finish-thread are mostly idle.
