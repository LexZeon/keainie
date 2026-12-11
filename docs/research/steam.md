# Steam（Windows 版）在 Keainie Wine 上（B30，2026-12-11）

目标（M3）：一键装 Windows 版 Steam。这一步只看可行性：装得上、能自更新、能显示登录界面。**不登录**（登录由用户本人做）。

## 做法
- 安装器：Valve 官方地址 `https://cdn.akamai.steamstatic.com/client/installer/SteamSetup.exe`（Steam 官网「安装 Steam」按钮指向它）。
  当天下载：2,380,800 字节，sha256 `7d365453…a12bcb`，NSIS 安装器，带 Valve Corp 的 Authenticode 签名（DigiCert）。
  这个地址的内容会随 Valve 更新而变，安装后 Steam 也会自己更新，所以钉死 sha256 不现实，以后要改成核对签名者。
- 环境：Keainie Wine k3，新环境，图形 `auto`（DXMT）。

## 结果

| 步骤 | 结果 |
|---|---|
| `SteamSetup.exe /S`（静默安装） | 2 秒，装出 7 MB 的引导程序（Steam.exe、bin、uninstall.exe） |
| 第一次运行 Steam.exe | 自己下载并解开完整客户端，约 30 秒，装好后约 1.7 GB；网络连通测试通过 |
| 更新完成后 | 旧进程以**退出码 42** 结束（Steam 约定的「重启」），新的 steam.exe 接着运行。`keainie run` 把 42 当成失败 |
| steamwebhelper（Chrome 126 内核的界面进程） | 起来了，创建了 700x440 的「Sign in to Steam」窗口，登录页的脚本在跑 |
| 登录窗口的内容 | **全黑**（见下表） |

| 组合 | 窗口 | 内容 | 内核日志 |
|---|---|---|---|
| 默认（GPU 加速，ANGLE → D3D11 → DXMT） | 没出现 | — | `SwapChain11::reset: Could not create additional swap chains`、`eglCreateWindowSurface: EGL_BAD_ALLOC` |
| `-cef-disable-gpu`（软件绘制） | 出现 | 纯黑 | 没有图形错误 |
| `-cef-in-process-gpu` | 没出现 | — | 同第一行的交换链错误 |
| `-cef-in-process-gpu -cef-disable-gpu` | 出现 | 纯黑 | 没有图形错误 |
| 图形改成 wined3d（GPU 加速） | 出现 | 纯黑 | `eglCreateContext: Requested GLES version (3.0) is greater than max supported (2, 0)` |

- 「纯黑」是逐像素统计的结果（每个采样点都是 0,0,0），不是 Steam 的深色背景。截图方法本身没问题：同一环境的记事本截出来正常。
- 截图办法：用 `CGWindowListCopyWindowInfo` 找 Wine 进程的窗口编号，再 `screencapture -x -o -l <编号>`（要录屏权限；
  先用 `CGPreflightScreenCaptureAccess()` 查，不会弹授权框）。在 Wine 里用 `PrintWindow` 抓这个窗口，结果也是纯黑。
- 顺带发现：
  - Windows 里的用户名是 `crossover`：CrossOver 的改动（advapi32 的 GetUserName 固定返回它，设 `CX_REPORT_REAL_USERNAME` 才返回真名）。
  - Retina 模式下 Windows 仍按 96 DPI 画，窗口和字只有一半大（Steam 登录窗口 700x440 像素在屏幕上只有 350x220 点，记事本的字也很小）。

## 公开资料里的线索（2026-12-11 查）
- Wine bug 53802（Steam 新登录界面在 macOS 上全黑）：Gcenx 发现是禁用了 libglesv2 造成的，说 Wine 7.0 起不禁用就正常。
  我们没有禁用它，不是这个原因。
- CodeWeavers 的 Steam 提示：在 Steam 设置 → 界面里关掉 GPU 加速渲染可以缓解黑窗口。这和 `-cef-disable-gpu` 是一回事，
  我们试过，还是黑的。
- CrossOver 的 Wine 源码里几乎没有针对 Steam 的处理（只有 Mac 驱动里一个应用名单），它对 Steam 的设置在不开源的配置里。

## 排查计划（B31）
Chromium 的画面由 GPU 进程（关掉 GPU 时是「显示合成器」进程）画到浏览器进程的窗口上，是跨进程的。
Wine 的 Mac 驱动对跨进程往窗口上画支持有限，这是最可疑的方向。
1. 写一个列窗口的小工具：顶层窗口和子窗口的类名、样式（是不是分层窗口 WS_EX_LAYERED）、属于哪个进程，看登录窗口的结构。
2. 看 `-cef-in-process-gpu -cef-disable-gpu` 时 GPU 进程是不是真的没有单独起来（cef_log、进程列表）。
3. 用 WINEDEBUG（+win、+bitblt 等）看画面是从哪个进程、用什么方式（BitBlt、UpdateLayeredWindow、交换链）送到窗口的。
4. 找一个公开的、可以重新分发的 CEF 示例程序（CEF 官方自动构建）做对照，排除 Steam 自己的因素。

## 结论
装、更新、网络都没问题，卡在 Steam 界面（CEF）的画面输出上：GPU 路径在 DXMT 上建不了交换链，软件路径画不到窗口里。
下一步（B31）：查 Chromium 在 Windows 上把画面送进窗口的方式（DirectComposition、分层窗口、子窗口）在 Wine 的 Mac 驱动上哪一步断了，
对照 CrossOver 对 Steam 的处理。

## 来源
- [Wine bug 53802：Steam - new Login UI renders as a black screen](https://list.winehq.org/archives/list/wine-bugs@list.winehq.org/thread/FCXLWSDUG5NQCJGB52VE7NNBWZRTZTJM)
- [CodeWeavers：Mitigation to some Steam issues on Mac](https://www.codeweavers.com/compatibility/crossover/tips/steam%E2%80%8B%E2%80%8B%E2%80%8B/mitigation-to-some-steam-issues-on-mac)
