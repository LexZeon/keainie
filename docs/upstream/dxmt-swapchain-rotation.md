# 给 DXMT 开发者的发现报告：交换链的 SetRotation 答 E_NOTIMPL

DXMT 不接受 AI 写的或参与写的代码，不开 PR，bug 先去他们的 Discord：https://discord.gg/zh4tKrs6K4

所以这里只有发现，不附代码，修复由他们的开发者自己写。我们自己的构建带 `patches/dxmt/0003`（LGPL 允许），上游修好后去掉。
下面这段英文可以直接贴到 Discord（要用你自己的账号，只能你本人发）。依据和实测见 [ADR 0295](../adr/0295-swapchain-rotation-and-side-screen.md)。

---

**IDXGISwapChain1::SetRotation returns E_NOTIMPL, so SDL2's D3D11 renderer gives up (v0.81)**

Found with an AI assistant (Claude). Per your AI policy this is only a report of findings; no code or PR.

- SDL2's D3D11 renderer calls `IDXGISwapChain1::SetRotation(DXGI_MODE_ROTATION_IDENTITY)` right after creating a flip-model swap chain
  for a window. DXMT v0.81 logs `DXGISwapChain1::SetRotation: not implemented` and returns `E_NOTIMPL`; SDL2 treats that as a failure,
  destroys the renderer and falls back to its software renderer. Games built on SDL2 (we saw it with DOOM Retro) then draw through GDI.
- MS Learn for `IDXGISwapChain1::SetRotation`: bit-block transfer (bitblt) swap chains return `DXGI_ERROR_INVALID_CALL`; rotation is
  only supported for flip-model swap chains in windowed mode.

What real Windows answers (Windows Server 2022 and 2025, D3D11 on WARP, windowed, 2 buffers, B8G8R8A8; every run identical):

| swap effect | SetRotation(1..4) | SetRotation(0 or 5) | GetRotation | GetRotation(NULL) |
|---|---|---|---|---|
| DISCARD, SEQUENTIAL | DXGI_ERROR_INVALID_CALL | DXGI_ERROR_INVALID_CALL | DXGI_ERROR_INVALID_CALL, output untouched | DXGI_ERROR_INVALID_CALL |
| FLIP_SEQUENTIAL, FLIP_DISCARD | S_OK, value remembered | DXGI_ERROR_INVALID_CALL, old value kept | S_OK, initially IDENTITY (1) | DXGI_ERROR_INVALID_CALL |

- The rotation survives `ResizeBuffers`, and `ResizeBuffers(0, 200, 100)` after ROTATE90 still gives 200x100 buffers (no swap of width and height).
- `Present` returns S_OK in every case.
- The same holds for a swap chain made with the old `IDXGIFactory::CreateSwapChain` and queried for `IDXGISwapChain1`.

With these answers (and without actually rotating the presented image) SDL2 keeps its D3D11 renderer and the game renders through DXMT.
