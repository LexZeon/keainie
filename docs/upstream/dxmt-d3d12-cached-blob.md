# 给 DXMT 开发者的发现报告：D3D12 的 GetCachedBlob 直接结束程序

DXMT 的规矩和前两份报告一样（见 [dxmt-frame-latency.md](dxmt-frame-latency.md)）：不收 AI 写的代码、不开 PR，
报 bug 先去他们的 Discord。所以这里只有发现，不附代码。我们自己的 D3D12 测试版带 `patches/dxmt/d3d12/0001`（LGPL 允许），
默认的 DXMT 不编 D3D12，不受影响。D3D12 在上游的 v0.81 里还是「很早期」，要不要报、什么时候报，由用户本人决定。
下面这段英文可以直接贴到 Discord（要用你自己的账号，只能你本人发）。

---

**D3D12: ID3D12PipelineState::GetCachedBlob aborts the process (v0.81, -Denable_d3d12=true)**

Found while testing with an AI assistant (Claude). Per your AI policy this is only a report of findings; no code or PR.

- `GetCachedBlob` in `src/d3d12/d3d12_pipeline_graphics.cpp` and `src/d3d12/d3d12_pipeline_compute.cpp` starts with `IMPLEMENT_ME`, which logs "is not implemented" and calls `abort()`. The `return E_NOTIMPL;` after it is never reached.
- Pipeline caching is optional for applications: the method returns an HRESULT and engines skip their cache when it fails. bgfx calls it right after creating each pipeline state (`renderer_d3d12.cpp`, it only writes the cache `if (SUCCEEDED(hr))`), so its D3D12 backend exits with code 3 before the first frame.
- If the call just returns `E_NOTIMPL` without aborting, bgfx's D3D12 backend runs and renders correctly.

Measured on an M2 Max, macOS 27.2.1, DXMT v0.81 built with `-Denable_d3d12=true`, Wine 11 (CrossOver 26.3 sources), a bgfx test that draws 1,600 cubes per frame offscreen at 1280x720, three runs each:

| path | fps | CPU ms per frame |
|---|---|---|
| D3D12, DXMT, GetCachedBlob returning E_NOTIMPL | 963.5 / 951.8 / 957.6 | 1.20 |
| D3D12, Wine's built-in d3d12 (vkd3d) through MoltenVK, for comparison | 392.5 / 390.8 / 389.3 | 3.43 |
| D3D11, DXMT | 1651.4 / 1646.0 / 1655.3 | 1.43 |

A frame drawn at a fixed time and read back differs from the D3D11 one in 760 of 921,600 pixels, by at most 2 levels per channel.
