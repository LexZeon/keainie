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

## 原因（B31，2026-12-11 确认）
用 `tools/wininfo`（列窗口的类名、样式、所属进程）看登录窗口：

```
SDL_app "Sign in to Steam" 700x440（steamwebhelper 浏览器进程）
  CefBrowserWindow → Chrome_WidgetWin_1 → Chrome_RenderWidgetHostHWND（都在浏览器进程里，没有分层窗口）
```

GPU 进程（关掉 GPU 时是「显示合成器」）不建自己的子窗口，直接往浏览器进程的这个窗口上画：
- GPU 路径：ANGLE 在 GPU 进程里给浏览器进程的窗口建 D3D11 交换链，DXMT 报 `CreateSwapChain: cross-process swapchain not supported yet`，
  ANGLE 报 `EGL_BAD_ALLOC`，窗口一直不显示。
- 软件路径：合成器在 GPU 进程里对浏览器进程的窗口 `GetDC` 再 `BitBlt`。Wine 的 Mac 驱动里每个窗口的画面（window surface）
  只属于建窗口的那个进程，别的进程拿到的 DC 没有画面可画（win32u `update_visible_region` 遇到 `WND_OTHER_PROCESS` 不给 surface），
  所以画了也看不见，全黑。
- 在 Linux 上两条路径都能走通，因为 X11 的窗口是 X 服务器的，哪个进程都能往上画。macOS 上一个进程的窗口别的进程画不了。

**验证**：临时改 kernelbase，启动 steamwebhelper 浏览器进程（命令行里没有 `--type=`）时加上 Chromium 的 `--in-process-gpu`，
让 GPU 的活在浏览器进程里做。GPU 进程不再单独启动，登录窗口在 GPU 模式（DXMT）和软件模式下**都正常显示**
（账号密码框、二维码；截图 335 种颜色，之前是 1 种纯黑），cef_log 里没有 EGL 或交换链的报错。
Steam 自己的 `-cef-in-process-gpu`、`-cef-single-process` 不会被翻译成 Chromium 参数，`-cef-disable-gpu` 会。

## 一般的 CEF 程序也一样（B40，2026-12-11）
用 CEF 官方自动构建的示例浏览器 cefclient（CEF 156.0.34，Chromium 156.0.8078.129，BSD 许可，核对 sha1）
在 k3、DXMT 的环境里打开一个橙色的测试页：

| 参数 | GPU 进程 | 网页区域 |
|---|---|---|
| 不加 | 单独的进程 | 黑（截图 36 种颜色，只有窗口边框） |
| `--in-process-gpu` | 没有 | 正常（橙色测试页，299 种颜色） |
| `--disable-gpu` | 单独的进程 | 黑 |

和 Steam（Chromium 126）一样，说明是所有 Chromium 程序共有的问题，补丁 0003 的做法对它们都适用。
直接用 `keainie run` 启动的程序不经过 `CreateProcess`，补丁管不到，在参数里加 `--in-process-gpu`（AGENTS.md）。

## 结论
装、更新、网络都没问题；黑窗口是 Chromium 跨进程往窗口上画，Wine 的 Mac 驱动不支持。
做法见 ADR 0035：Keainie Wine 给列出来的 Chromium 程序的浏览器进程加 `--in-process-gpu`，随下一个运行时版本发布（B39）。
登录以后的主窗口用的是同一个 steamwebhelper，应该一样好，要用户自己登录后才能确认。

**2026-12-11 用户本人登录后实测（Keainie Wine k4，环境不加任何参数）**：主窗口（商店页面）完整显示，图片、菜单、顶栏、
底栏都正常；好友列表、特惠两个窗口也正常弹出。这个环境是以前建的（DPI 96、开着 Retina），所以窗口只有一半大
（主窗口 640x400 点），`doctor` 的 `display-dpi` 会提示。还没测：库里装游戏、启动游戏（要用户自己的游戏或者免费游戏）。

## 来源
- [Wine bug 53802：Steam - new Login UI renders as a black screen](https://list.winehq.org/archives/list/wine-bugs@list.winehq.org/thread/FCXLWSDUG5NQCJGB52VE7NNBWZRTZTJM)
- [CodeWeavers：Mitigation to some Steam issues on Mac](https://www.codeweavers.com/compatibility/crossover/tips/steam%E2%80%8B%E2%80%8B%E2%80%8B/mitigation-to-some-steam-issues-on-mac)
