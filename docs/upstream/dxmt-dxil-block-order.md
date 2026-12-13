# 给 DXMT 开发者的发现报告：DXIL 翻译按块的排列顺序走，碰到「被支配的块排在前面」就失败

DXMT 的规矩和前几份报告一样（见 [dxmt-frame-latency.md](dxmt-frame-latency.md)）：不收 AI 写的代码、不开 PR，
报 bug 先去他们的 Discord。所以这里只有发现，不附代码。我们自己的 D3D12 测试版带 `patches/dxmt/d3d12/0002`（LGPL 允许），
默认的 DXMT 不编 D3D12，不受影响。要不要报、什么时候报，由用户本人决定。
下面这段英文可以直接贴到 Discord（要用你自己的账号，只能你本人发）。

---

**D3D12/DXIL: "dxil: reference to untranslated Value" when a block is laid out before a block that dominates it (v0.81, -Denable_d3d12=true)**

Found while testing with an AI assistant (Claude). Per your AI policy this is only a report of findings; no code or PR.

- `Converter::Run` in `src/airconv/nt/dxil_converter_base.cpp` creates all PHIs first and then translates the basic blocks in the order they are laid out in the function (`for (auto &BB : *entry.function)`, and the same for the patch-constant function).
- Layout order is not guaranteed to follow dominance. If a block is placed before one of the blocks that dominate it, an instruction in it (or the incoming value it feeds into a successor's PHI) refers to a value that has not been translated yet, and `Converter::Get` returns `dxil: reference to untranslated Value`.
- Translating the blocks in reverse post-order (every reachable block after its dominators; unreachable blocks last) makes the error go away in our test. PHIs are still created up front, so loop back edges are handled as before.

How we hit it: bgfx's example 54-s2h (bgfx `examples/54-s2h`, built for Windows x64 with its shipped DXIL shaders) on DXMT v0.81 built with `-Denable_d3d12=true`, Wine 11 (CrossOver 26.3 sources), M2 Max, macOS 27.2.1:

- as is: `Failed to compile ps shader: dxil: reference to untranslated Value`, bgfx cannot create the graphics PSO and exits with code 1 after about 4 seconds;
- with the blocks translated in reverse post-order: the example keeps running (we stop it after 15 seconds), no shader errors in the log.

The same example runs on DXMT's D3D11 path (DXBC shaders) and on Wine's vkd3d D3D12 path.
