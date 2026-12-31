# Keainie 对 DXMT 的补丁

`scripts/build-dxmt.sh` 在 DXMT 官方源码（钉死的提交）上按文件名顺序应用这里的补丁。

- DXMT 从 v0.81 起是 LGPL-2.1-or-later，这些补丁也按 **LGPL-2.1-or-later** 发布（不是仓库其他部分用的 MIT）。
- 每个补丁只做一件事，开头写清楚为什么需要它和实测数字。
- DXMT 不接受 AI 写的或参与写的代码，也不要开 PR；GitHub issue 只给内部用，报 bug 走他们的 Discord。
  所以这里的补丁不提交上游，只把发现（现象、原因、数字）交给用户本人去报，由上游开发者自己写修复。
  报告放在 `docs/upstream/`。上游修好后，删掉对应的补丁。

| 补丁 | 作用 |
|---|---|
| 0001-d3d11-frame-latency-0-means-default | `IDXGIDevice1::SetMaximumFrameLatency(0)` 按文档恢复默认的 3 帧；原来当成 0 帧，每次 Present 都等这一帧在 GPU 上跑完，CPU 和 GPU 串行，窗口吞吐量减半（bgfx 默认就传 0）。发现报告：[docs/upstream/dxmt-frame-latency.md](../../docs/upstream/dxmt-frame-latency.md) |
| 0002-util-throw-from-out-of-line-functions | `thread.hpp`、`threadpool.hpp`、`com_guid.hpp` 里的 `throw` 挪进 .cpp 里的函数，抛的异常和地方都不变。这样 32 位构建里不用异常的源文件才能加 `-fno-exceptions`，画图调用不再每次登记、注销异常（ADR 0163）：32 位 bgfx 1600 次绘制 633 → 1060 帧，6400 次 166 → 300 帧，64 位不变。发现报告：[docs/upstream/dxmt-i686-sjlj.md](../../docs/upstream/dxmt-i686-sjlj.md) |
| 0003-d3d11-swapchain-rotation-like-windows | `IDXGISwapChain1::SetRotation`、`GetRotation` 照文档和真 Windows 实测答：位块传送式答 `DXGI_ERROR_INVALID_CALL`，翻转式记住 IDENTITY～ROTATE270、别的值答 INVALID_CALL；只记住，交帧时不转。原来答 `E_NOTIMPL`，SDL2 的 D3D11 渲染器因此放弃、退回软件渲染（ADR 0295：转向题 87 → 195 / 195，DOOM Retro 走 D3D11）。发现报告：[docs/upstream/dxmt-swapchain-rotation.md](../../docs/upstream/dxmt-swapchain-rotation.md) |
| 0004-dxgi-wait-for-the-next-refresh | `IDXGIOutput::WaitForVBlank` 真的等到下一次刷新才回来；原来一叫就答成功。Qt 6.10 靠一条线程等它来定什么时候重画，等不满 1 毫秒不算数，窗口画完第一张就再也不动（Audacity 4）。真 Windows Server 2025 在 64 Hz 上每次等 15.89 毫秒，60 次没有一次提前（`tools/nt-answers/vblank.sh`） |
| 0005-d3d11-refuse-textures-over-the-limits | 贴图超过上限（一维、二维 16384，三维 2048，2048 张）、层数太多、立方贴图不方、没给说明，照真 Windows 答 `E_INVALIDARG`；没给地方放就只核对、答 `S_FALSE`。原来直接交给 Metal，整个程序中止（mpv 一放视频就没了：libplacebo 拿两倍大的贴图试上限）。题是 `tools/nt-answers/texlimit.c` |
| 0006-dxgi-duplicate-the-desktop | DXGI「复制桌面」（`DuplicateOutput`、`DuplicateOutput1`）：把 `BitBlt` 抄到的屏幕交给程序，带哪一块变了、鼠标在哪长什么样。原来答「不支持」，OBS 的显示器采集、远程桌面、投屏都是黑的；改后 OBS 录 1280×720 每秒 30 帧，屏幕和鼠标都在。次序不对时答什么、各个数是多少照真 Windows Server 2025（`tools/nt-answers/duplicate.c`） |
| 0007-dxgi-factory7 | `IDXGIFactory7`：登记、撤掉「显卡变了」的事件。显卡列表照旧固定，事件不会响。真 Windows 2025 的答案见 `tools/nt-answers/factory7.c`。 |
| 0008-dxgi-warp | 软件显卡（WARP）单独算一块：名字、编号照真 Windows，画的时候仍走 Metal。题：`tools/nt-answers/warp.c`。 |
| 0009-d3d11-skip-draws-without-a-pipeline | 着色器两头对不上（像素着色器要的输入，前一段没给）时，管线建不出来，这一笔不画，后面照画。以前没有管线也画，整个程序被 Metal 停掉。依据：D3D11 的画没有返回值，对不上时调试层报错、画面未定义，程序不会没。题：`tools/nt-answers/d2dcustom.c` 用 `D2D_COORDS=0` 编。 |
| 0010-d3d11-surface-dc | 按微软文档给 GDI 兼容的贴图和交换链后备缓冲取还 DC。保留画面时提交并等待读回，归还时整张写回：真 Windows 也不理脏区。DIB 和读回贴图按需创建、随表面复用。题见 `tools/nt-answers/dxgidc.c`、`d2dflush.c`，返回码照真 Windows。 |
| 0011-d3d11-dxgi-device4 | D3D11 设备支持查询 `IDXGIDevice4`。记着交没交出去、检查参数，未实际回收内存，取回答 `OK`。题见 `tools/nt-answers/dxgidc.c`，返回码照真 Windows。 |
| 0014-d3d11-foreign-window | 外进程 HWND 需要底座 0470，交给 macdrv 按顶层窗口归属建视图。见 ADR 0352。窗口接口已单编 32、64 位，完整交换链和真窗口待验。 |
| 0016-d3d11-stream-output | 按 D3D11.3 §14 把 VS、GS 的输出按完整图元写到缓冲，接上续写、DrawAuto 和查询。立即上下文每笔等 GPU，CPU 写回自测通过，完整编译和真机待测。题见 [streamout.c](../../tools/nt-answers/streamout.c)，[核对记录](../../docs/research/streamout.md)。 |
| 0017-d3d11-stream-output-predicate | 照 Windows 2025 的 24 行结果拒绝流零、一的 CreatePredicate，写回段也挡住零步长。[CPU 重放](tests/streamout.py)由 65/89 到 89/89，两行像素没测。 |
| 0018-winemetal-window-table-mark | 导出一个记号说明窗口表是哪一种布局，底座认记号，不再拿 LC_UUID 认是哪一次编出来的。 |
| 0019-d3d11-share-textures-through-the-host | 共享贴图、键控互斥、共享栅栏的内存交给底座管：贴图放在 IOSurface 上，不再用 Metal 的私有接口。原来在底座上一种都建不成，Qt WebEngine 的软件一开就退；也修了打开的贴图永远放不掉。同一个进程里两个设备共用、不带互斥的，画的一头只叫 Flush，读的一头也读得到新的（以前 Qt WebEngine 静止的网页会一直是空白）。要和带 `NtGdiDdDDI*` 共享那几样的底座一起发；别的运行时上只在一个进程里共享。题见 `tools/nt-answers/` 的 `shkey`、`shopen`、`shproc`、`shrelay`、`shmany`、`shfmt`、`shself`、`shgdi`、`shorder`、`shfence`、`shflush`。本机试编过，没有整编过。 |
| 0020-d3d11-which-textures-may-be-shared | 哪些贴图能共享照真 Windows 2025：题 `tools/nt-answers/shopen.cpp` 里原来错的 8 行改对。 |
| 0021-d3d11-only-binds-a-format-allows | 格式配不了的用途（压缩格式当画布、深度格式当贴图……）照真 Windows 2025 答 E_INVALIDARG。原来一律给建，BC5、BC6H 当画布清零会写到别人的内存上，显卡从此不理这个程序交的活；三维的深度贴图、多重采样的压缩贴图这些 Metal 不肯建的，以前整个程序当场停掉。题 `tools/nt-answers/fmtbind.cpp`，不带参数和带 `shapes`。 |
| 0022-d3d11-stream-output-direct | 点、线、三角列表、不带索引、没有几何着色器的流输出（Unity 的骨骼动画），由顶点着色器直接写目标，不再每笔等 GPU 空下来：Unity 游戏 Muck 主菜单每秒 98 帧回到 144。别的情形照旧走 0016。题 `tools/nt-answers/sodirect.c` 172 行、`streamout.c` 91 行，和真 Windows 2025 全对，两种位数一样。 |
| 0023-d3d11-events-layers-and-occlusion | 「前面都画完了叫我」（EnqueueSetEvent、Flush1、栅栏的事件）真的会响，响了马上读得到；一张纹理的某一层能单独当画布；窗口「被挡住了告诉我」；WinUI 3 每一帧都要的两个没有公开文档的接口。以前 WinUI 3 的窗口整片白。放掉设备时等着的事件全响；编着色器的线程收工时叫醒偶尔落空、程序退不掉的老毛病也在这里修。题 `tools/nt-answers/twenty/` 的 `enqueueset.cpp`、`subsurf.cpp`、`occluded.c`、`tiling.cpp`，两种位数和真 Windows 2025 全对。 |
| 0024-d3d11-draw-only-in-one-room | 一张纹理只许画其中一块：WinUI 3 把所有小图形放在一张大图里，每画一个先说是哪一格再「整张」清。以前只答成功不照办，字和图标全被清掉。没人用时每次画只多比一个数。题 `tools/nt-answers/twenty/tilekeep.cpp` |

## 只给测试版的补丁

`patches/dxmt/<部分>/` 里的补丁只在 `DXMT_FEATURES` 开了这一部分时才打（ADR 0170），默认的 DXMT 不编这些目录，也不打这些补丁。

| 补丁 | 作用 |
|---|---|
| d3d12/0001-d3d12-getcachedblob-returns-instead-of-aborting | `ID3D12PipelineState::GetCachedBlob` 没实现时照 DXMT 自己写好的返回 `E_NOTIMPL`，不先 `abort()`。管线缓存本来就可有可无，拿不到引擎就不存；原来一问就把程序结束掉，bgfx 的 D3D12 画第一帧前就以退出码 3 退出。改后 bgfx 1600 次绘制约 958 fps（vkd3d 那条路约 391），读回的画面和 DXMT 的 D3D11 一样（ADR 0170）。发现报告：[docs/upstream/dxmt-d3d12-cached-blob.md](../../docs/upstream/dxmt-d3d12-cached-blob.md) |
| d3d12/0002-airconv-translate-dxil-blocks-in-dominance-order | 把 DXIL 着色器翻成 Metal 时，按「逆后序」翻块：每个块都排在支配它的块后面，用到的值一定已经翻过。原来按块在函数里的排列顺序翻，排列不保证这一点，翻到一半说 `dxil: reference to untranslated Value`，bgfx 的 54-s2h 建不出管线、4 秒退出；改后撑满 15 秒（ADR 0186）。只有 D3D12 用 DXIL，所以和别的 d3d12 补丁一起打。发现报告：[docs/upstream/dxmt-dxil-block-order.md](../../docs/upstream/dxmt-dxil-block-order.md) |
