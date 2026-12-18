# 0295 交换链的转向照真 Windows 答（真游戏乙走 D3D11），测试窗口摆到副屏上

- 状态：已采纳
- 日期：2026-12-18
- 相关：[0163](0163-dxmt-32bit-without-sjlj-registration.md)（DXMT 的 k2）、[0238](0238-real-mac-window-for-dxmt.md)（底座认 winemetal.so）、
  [0291](0291-first-real-game-displays-and-masked-dibs.md)（只当有一台显示器）、[0294](0294-file-information-by-handle.md)（乙跑到标题画面）

## 背景

上一轮查到：真游戏乙（DOOM Retro 加 Freedoom 第二部，SDL2）在底座上走的是 GDI。SDL2 的 D3D11 渲染器建好设备和交换链以后
调 `IDXGISwapChain1::SetRotation(DXGI_MODE_ROTATION_IDENTITY)`，DXMT v0.81 答 `E_NOTIMPL`（日志
`DXGISwapChain1::SetRotation: not implemented`），SDL2 就放弃 D3D11，DOOM Retro 把配置里的 `vid_scaleapi` 改回 `"software"`。
Wine 加 DXMT 上也一样，不是底座的问题。

## 依据

- 公开文档（MS Learn，`IDXGISwapChain1::SetRotation`）：位块传送式（DISCARD、SEQUENTIAL）的交换链上答 `DXGI_ERROR_INVALID_CALL`；
  只有窗口模式的翻转式交换链能转；全屏不支持，要传 IDENTITY。`GetRotation` 那一页没有说明段落，`DXGI_MODE_ROTATION` 那一页 404。
- 真 Windows 实测：新题 `tools/nt-answers/rotation.c`（答案前缀 `Rotation/`）。D3D11 设备（答题机上用 WARP），四种交换效果各开
  一扇窗口用 `CreateSwapChainForHwnd` 建，旧建法 `CreateSwapChain` 再要 `IDXGISwapChain1` 的两条（discard、flip_discard）；每条依次：
  查初始值、`GetRotation(NULL)`、设 1、2、3、4、0、5、1（每次设完查一次、交一帧）、设 ROTATE90 以后 `ResizeBuffers(0,200,100)`
  再查转向和 `GetDesc1`、最后设回 IDENTITY。只打 HRESULT 和转向的值（没写打 A5A5A5A5）。
  GitHub 的 Server 2022、2025 各两遍，四份一字不差，195 道，存在 `tools/nt-answers/rotation/windows-2022.tsv`、`windows-2025.tsv`。

看出来的规矩：

- 位块传送式：`SetRotation`、`GetRotation` 都答 887A0001（DXGI_ERROR_INVALID_CALL），`GetRotation` 不写出参数，传 NULL 也答 887A0001。
- 翻转式（FLIP_SEQUENTIAL、FLIP_DISCARD 一样）：初始是 1（IDENTITY）；1～4 答 S_OK 并记住；0（UNSPECIFIED）和 5 答 887A0001、
  保留原来的值；`ResizeBuffers` 以后还记得，缓冲区宽高不对调（还是 200x100）；`GetRotation(NULL)` 答 887A0001。
- 不管转没转，`Present` 都答 S_OK。

## 决定

DXMT 补丁 `patches/dxmt/0003-d3d11-swapchain-rotation-like-windows.patch`（LGPL-2.1-or-later，`build-dxmt.sh` 的版本号 k2 → k3）：
`SetRotation`、`GetRotation` 照上面的规矩答；值只记住，交帧时不转画面（WARP 上转了也是应用自己转好再交，DXMT 现在不替它转）。
转向有 WARN 打一次，以后真有程序要转再做。

转向题接进整轮检查（`tools/nt-answers/rotation.sh`，记分牌多一行「转向 N / 195」）。三角形、小游戏、转向三样都认
`KEAINIE_BASE_DXMT`（给一份 DXMT 的根目录），不给用装好的 k1。

## 先写测试、故意弄坏

- 底座上用 k1：转向 87 / 195（位块传送式那些碰巧对，翻转式全错）；用 k3：195 / 195，和真 Windows 一字不差。
- 故意弄坏两处，各编一版：收下 UNSPECIFIED → 186 / 195；位块传送式也能转 → 174 / 195。都抓到了。

## 结果

- 乙走 D3D11：DXMT 建了翻转式交换链（日志 `CreateSwapChain: unsupported swap effect 3`，只是说 FLIP_SEQUENTIAL 按 FLIP_DISCARD 办），
  不再报 SetRotation，DOOM Retro 把配置存成 `vid_scaleapi "direct3d"`，带追踪的底座上 0 次 BitBlt（走 GDI 时约 2600 次）。
  按窗口号截的图（`screencapture -l`，录屏权限已经有了）是 Freedoom 第二部的标题画面，4:3 居中。
- 记分牌：整卷 2259 / 2316、按调用 70 / 82（基线这一轮重取过，见下）、窗口 878 / 999、三角形 12 / 12、转向 195 / 195（新）、
  小游戏 47 / 47、Mac 输入 81 / 81、管道 20 / 20、真程序 46 / 47、经运行时 ntdll 的测试 7 / 7；和基线逐题比新对 0、新错 0，棘轮过。
- 基线：交接时手册写整卷 2253 / 2316，这一轮在 HEAD 上重取是 2259 / 2316、按调用 70 / 82（运行时副本按开发目录重新拼过），以重取的为准。

## 顺带：测试窗口摆到副屏上（KEAINIE_BASE_SHOW_ON）

用户要求接着副屏（竖放的 ASUS）时把测试窗口放到副屏上，不挡主屏、也不怕有人动鼠标（基线那一轮 Mac 输入 62 / 81 就是有人动了鼠标）。

- `KEAINIE_BASE_SHOW_ON` 非空时：程序只看到一台显示器，大小是第一块不是主屏的显示器本身（这里 846×1504 点），左上角在 0,0；
  窗口、鼠标位置、假输入的点、`SetCursorPos` 都加上那块屏在 Mac 全局坐标里的原点。空值当没设。没有副屏时和以前一样。
- 第一版让程序以为屏幕还是主屏的 1280×720，全屏窗口在 846 宽的副屏上放不下，被 macOS 挪走（盖不满，Mac 输入 70 / 81）；
  改成程序看到的就是副屏的大小，再在建窗口以后 `setFrame:display:` 摆一次（不带屏幕的 init 会把窗口按到主屏上）。
- 整轮检查的三角形、转向、小游戏、Mac 输入默认这样跑；`ROUND_MAIN_SCREEN=1` 照旧在主屏上跑。副屏上 Mac 输入两遍都是 81 / 81。

## 顺带：计时器题偶尔两遍不一样

答题运行 50367258525 在 2022 的 32 位「两遍要一样」失败：`NtSetTimer/relative` 的 elapsed_ok 一遍 0、一遍 1。
`q_timer.h` 原来设完计时器才开始计时，设和开始之间被抢走一会儿，量到的就短了。改成设以前就记下开始的时间（relative、high_resolution 两道），
答案的样子不变，标准答案不用重取。

## 碰到的

- `scripts/build-dxmt.sh` 第一次跑报找不到 Metal 编译器：这台机器的 Xcode 27.3 的 MetalToolchain 是 uninstalled。重新装要从苹果下载，
  归用户（写进 NEEDS_YOU）。这一轮绕开：在上次留下的编译目录里打上 0003，只增量编 `src/d3d11/d3d11.dll`（用不到 metal），
  dxgi、winemetal 和 x86_64-unix 用 k1 的。发布 k3 要等工具链装好整份重编。

## 没做的

- 交帧时真的转画面（MS Learn 说翻转式交换链转了以后由合成器转）；现在只记住值。
- `GetRotation` 在全屏时答什么、`SetRotation` 在全屏时答什么：WARP 的答题机上没有全屏，没问。
- DXMT k3 的整份构建和发布（等 Metal 工具链）。
- 乙在 GDI 那条路画面挤在窗口下面六成：这次在副屏（竖的）上两条路的画面都居中，下一轮在主屏上用 `ROUND_MAIN_SCREEN` 那样的
  1280×720 再看一次 GDI 那条路。
