# 给 DXMT 开发者的发现报告：32 位构建的 SJLJ 异常登记

DXMT 的规矩和上一份报告（[dxmt-frame-latency.md](dxmt-frame-latency.md)）一样：不接受 AI 写的或参与写的代码，不开 PR，
GitHub issue 只给内部用，报 bug 去他们的 Discord（https://discord.gg/zh4tKrs6K4）。所以这里只有发现，不附代码。
我们自己的构建在 `scripts/build-dxmt.sh` 里换了编译参数（ADR 0163），不改 DXMT 的源码。
下面这段英文可以直接贴到 Discord（要用你自己的账号，只能你本人发）。

---

**32-bit (i386) builds pay ~45 ns per D3D11 call for SJLJ exception registration (v0.81 release)**

Found while benchmarking with an AI assistant (Claude). Per your AI policy this is only a report of findings; no code or PR.

- The i686 mingw-w64 GCC from Homebrew uses SJLJ exceptions (`__USING_SJLJ_EXCEPTIONS__` is defined). Every function that has cleanups (destructors, lock guards) calls `_Unwind_SjLj_Register` on entry and `_Unwind_SjLj_Unregister` on exit.
- The 32-bit `d3d11.dll` in the official v0.81 release (built with GCC 16.2) has 2816 calls to `_Unwind_SjLj_Register`, including almost every `*Set*` and `Draw*` method of the device context. The 64-bit build uses table-based unwinding and has none.
- DXMT's own code throws in only a few places (thread/threadpool creation, GUID parsing, invalid MTLDevice) and catches only in device, resource and factory creation. The device context sources contain no `throw`, `try` or `catch`.

Measured on an M2 Max, macOS 27.2.1, under Rosetta 2. Two builds of the same v0.81 sources with the same GCC 16.2 (both also carry an unrelated frame-latency fix). In the second one, the `throw` expressions in `thread.hpp`, `threadpool.hpp` and `com_guid.hpp` are moved into functions defined in .cpp files (same exceptions, same places), so that every C++ file without `throw`/`try`/`catch` can be compiled with `-fno-exceptions`. That leaves 8 of the 32-bit source files with exceptions, and `d3d11.dll` goes from 2816 to 1081 registrations. Medians of three alternating runs:

| 32-bit call | default build | `-fno-exceptions` where possible |
|---|---|---|
| `VSSetConstantBuffers` | 56.3 ns | 8.1 ns |
| `IASetVertexBuffers` | 105.7 ns | 13.8 ns |
| `RSSetState` | 50.9 ns | 6.3 ns |
| `IASetPrimitiveTopology` (no cleanups) | 4.3 ns | 4.4 ns |

The same calls take 4–13 ns in the 64-bit build.

Whole frames, bgfx D3D11 offscreen:

| draws per frame | default build | `-fno-exceptions` where possible |
|---|---|---|
| 32-bit, 1,600 | 633 fps (3.04 ms CPU/frame) | 1,060 fps (2.06 ms) |
| 32-bit, 6,400 | 166 fps (11.50 ms CPU/frame) | 300 fps (6.94 ms) |
| 64-bit, 1,600 | 1,540 fps | 1,562 fps (unchanged) |
| 64-bit, 6,400 | 406 fps | 408 fps (unchanged) |

Trade-off of the `-fno-exceptions` approach: an exception passing through a function compiled that way skips that function's cleanups. In DXMT that can only happen when an `MTLD3DError` is thrown during device/resource creation and travels through such a function, which is already a failure path. A toolchain with DWARF or table-based exceptions for i686 (for example llvm-mingw) avoids the cost without that trade-off.
