# ADR 0238：真的 Mac 窗口，和给 DXMT 的窗口表

- 状态：已采用（底座轮，接 ADR 0234、ADR 0235、ADR 0237）
- 日期：2026-12-14
- 靠的是：
  - 苹果公开的文档和头文件：Objective-C 运行时（`objc_getClass`、`sel_registerName`、`objc_msgSend`，x86_64 上返回大结构的 `objc_msgSend_stret`）、
    AppKit（`NSApplication`、`NSWindow` 的 `initWithContentRect:styleMask:backing:defer:`、`setReleasedWhenClosed:`、`NSView` 的
    `setLayer:` / `setWantsLayer:`、`setAutoresizingMask:`）、QuartzCore（`CAMetalLayer` 的 `device`、`contentsScale`）、
    Foundation（`NSAutoreleasePool`）、CoreGraphics（`CGMainDisplayID`、`CGDisplayBounds`）、`<mach-o/loader.h>`（`LC_UUID`）；
  - 文档「ShowWindow」（显示时摆到前台）；
  - 对接线索（LGPL，只当线索，不抄代码）：DXMT v0.81 `src/winemetal/unix/winemetal_unix.c` 1656–1738 行（它怎么找表、用哪几项、怎么用）；
    Wine 11.0（CrossOver 26.3.0 源码包）`dlls/winemac.drv/d3dmetal.c`、`cocoa_window.m`、`window.c`，Codex T-265 整理成表
    （表 24 项 192 字节、兼容记录前 4 项、借和还、Metal 子视图在主线程上建和拆）；
  - 顾问的提醒：表的布局是 DXMT 和 Wine 的 Mac 驱动之间私下的约定，要先认 DXMT 是哪一版。

## 背景

ADR 0236 以后，三角形题（`tools/nt-answers/triangle.c`）在底座上过了交换链的进程检查，停在 DXMT 说「Failed to create metal view」：
DXMT 的 winemetal.so 用 `dlsym(RTLD_DEFAULT, "macdrv_functions")` 找 Wine 的 Mac 驱动导出的表，借窗口记录，在客户区视图下面挂一个
带 CAMetalLayer 的子视图，以后在自己的线程上往这个图层画。底座没有真的 Mac 窗口，也没有这张表。ADR 0237 把 Mac 的主线程空了出来，等的就是这一步。

## 决定

1. **窗口在 Mac 上的那一半**（`base/crates/host/src/cocoa.rs`）：一个 `NSWindow`，加一个铺满它内容、跟着改大小的客户区视图（Wine 也是这两层）。
   - Cocoa 的东西只在 Mac 的主线程上碰，经 `main_thread::on_main` 交过去，每件事包在自己的 autorelease pool 里（主线程转的是 CFRunLoop，没人替我们开）。
   - 头一回要窗口时才装 AppKit；`main_thread::can_use_cocoa` 说主线程没在等活（程序在退出）时不碰 AppKit。
   - 只用公开接口，Objective-C 的消息照方法的声明写成带类型的 `extern "C" fn`，不用私有类、私有方法。
   - 一个 Windows 像素当一个 Mac 点，Windows 的屏幕坐标（从主屏左上角往下）换成 Mac 的（从左下角往上）；Retina、DPI 换算以后做。
     风格：有标题栏、能关、能最小化，WS_THICKFRAME 的能改大小。
2. **什么时候建**：有人要时才建（现在是 DXMT 借窗口记录时），建的时候 Windows 那边已经看得见的就摆到屏幕上；
   ShowWindow 时已经有 Mac 那一半的摆到前台（头一回时这个程序才成为有 Dock 图标的普通程序，`setActivationPolicy:`、`finishLaunching`）。
   别的看得见的窗口还不上 Mac 屏幕：没有 GDI，窗口里画不出东西，等 GDI 那一轮一起做。子窗口（Wine 里是父窗口里的子视图）以后做。
3. **给 DXMT 的表**（`base/crates/host/src/macdrv.rs`）：可执行文件导出 `macdrv_functions`（`no_mangle`，`used` 让 dead_strip 留着），
   24 项照 Wine 的布局，只填 DXMT 用的 5 项（从 1 数第 2、3、7、8、9 项，偏移 8、16、48、56、64）：借记录、还记录、建 Metal 视图、取图层、拆 Metal 视图。
   - 借出去的记录前 4 项照 Wine 给 D3DMetal 的兼容记录（hwnd、NSWindow、留空、客户区视图），后面是底座自己的：拿着窗口 Mac 那一半的引用，
     借着的时候窗口销毁了也等还了才放。
   - Wine 对不认得的窗口答空指针，DXMT 不查就读，会崩；这里给一份视图都空着的记录，DXMT 接着说建不了视图。空视图上建 Metal 视图答空的。
   - DXMT 从自己的线程上调进来，找不到 `Calls`：`Calls::serve_mac_side` 装一个按句柄找窗口的函数（和 ADR 0235 替身调回底座一样）。
4. **先认 DXMT 是哪一版**（顾问的提醒）：装 unix 库读加载命令时顺带读 `LC_UUID`（每次编出来都不一样），对过表布局的才填表。
   现在认得的是这台 Mac 上的两版 v0.81：官方的（C213E142-…）和 Keainie 的 k1（56971066-…）。叫 winemetal.so 却不认得的，表一直空着，
   底座在标准错误里说「这版 DXMT 底座还没对过窗口表的布局」，DXMT 见了空表说建不了视图，不会拿错函数崩掉。以后换 DXMT 先对表，再把它的 UUID 加进来。

## 测了什么

- 新测试 `base/crates/host/tests/mac_window.rs`（自己当 main，`harness = false`），先失败（还没有这两个模块）后过，两种架构都过：
  - `dlsym(RTLD_DEFAULT, "macdrv_functions")` 找得到表（可执行文件导出了）；没认版本以前表是空的，没要窗口以前没装 AppKit；
  - 认得两版 v0.81，不认得全 0 的和差一位的；填表以后正好 5 项有、19 项空；
  - 建一个 320×240 的窗口：装了 AppKit，没显示的不在屏幕上，客户区视图 320×240；
  - 不认得的窗口给视图都空着的记录（不是空指针），空视图上建不出 Metal 视图，还空指针不出事；
  - 照 DXMT 借记录：句柄、NSWindow、客户区视图对，第 3 项空；建 Metal 视图、取图层，还了记录以后：子视图挂在客户区视图下面、320×240、
    图层是 CAMetalLayer、设备是给的那个；第 9 项拆掉以后客户区视图下没有子视图了。
  - 单元测试：测试用 unix 库读得出 UUID。
- 三角形题在底座上：不再说「Failed to create metal view」，D3D11CreateDeviceAndSwapChain 答 0（设备、交换链都建好了），
  停在下一步编着色器：`LoadLibrary("d3dcompiler_47.dll")` 失败。原因：Wine 的 d3dcompiler_47.dll 导入 wined3d.dll，wined3d 要它自己的 unix 库，
  底座不装运行时自己的 unix 库（ADR 0235），wined3d 初始化失败（「底座不认得这个 unix 库：0x0」）。真 Windows 的 d3dcompiler 不靠 wined3d。下一轮底座的事。
- 窗口题输出和改之前一字不差（205 / 234）：它不借窗口记录，不建 Mac 窗口，不弹东西。
- 底座测试两种架构都全过（42 组，加上自己当 main 的两个），clippy 两种架构都过；整卷 1619 / 1684、按调用 55 / 61 不变，以前对的没有变错；管道 50 / 50。

## 量过的

| 量的 | x86_64（Rosetta） | arm64 |
|---|---|---|
| 头一回建窗口（连装 AppKit） | 113–120 毫秒（冷的一次 422） | 96–122 毫秒 |
| 其中 `dlopen` AppKit / `[NSApplication sharedApplication]`（单独量） | 2.6–4.6 / 61–77 毫秒 | 2.2–2.7 / 56–60 毫秒 |
| 借记录、建 Metal 视图、取图层 | 0.6–23 毫秒（冷的一次 50） | 15–17 毫秒 |

不开窗口的程序：和改之前的提交交替跑，空程序启动中位 55.2 对 55.6、55.1 对 55.4、55.2 对 55.5 毫秒；什么也不做就退出的一次 7.10 对 7.18 毫秒（可执行文件大了 117 KB）。
启动路上新加的只有登记一个按句柄找窗口的函数；把这一行拿掉再编，反而是 56.6 毫秒，差的是代码摆在哪（ADR 0237 也见过），不是多做了事。
7 种系统调用中位加起来 1152.6 对 1146.7 纳秒，单个有快有慢几纳秒。

ADR 0234 量的 17–56 毫秒是 Objective-C 小程序启动时就链上了 AppKit、`sharedApplication` 在计时以前，不含这 60 毫秒；
这里是真的头一回，连 AppKit 连上窗口服务器一起。只有要 Mac 窗口的程序付，不开窗口的程序启动不变。
能不能在程序建窗口时就在主线程上先把 AppKit 起好、藏在程序自己的初始化后面，留到量过真游戏的启动以后再说。

## 后果

- 窗口在 Mac 上有了实体，DXMT 能在上面挂图层；三角形题往前走了一步，下一关是编着色器（d3dcompiler 要 wined3d 的那一半）。
- 换 DXMT 要先对表、加 UUID，不然它建不了视图（会明说）。
- 还没做：别的窗口上屏幕（GDI）、子窗口、Retina 和 DPI 换算、挪窗口改大小跟 Mac 窗口同步、销毁窗口时拆 Mac 那一半（DestroyWindow 那一轮）。
- 2026-12-14 [ADR 0272](0272-mac-events-into-the-input-pipeline.md)：Mac 窗口的事件做了，主线程改转 AppKit 的事件循环，键盘、鼠标、滚轮经一条输入线程进 ADR 0271 的输入管道；窗口加了 `setAcceptsMouseMovedEvents:`。
- 2026-12-14 [ADR 0275](0275-gdi-windows-mac-half-destroy-hide.md)：普通窗口也建 Mac 那一半了（顶层窗口显示时建，不再只给 DXMT 建），隐藏时 `orderOut:`，DestroyWindow 做了、销毁时关掉。
