# 0035 Chromium 程序的 GPU 放在浏览器进程里做（Steam 黑窗口）

- 日期：2026-12-11
- 状态：已采纳（自主决定）

## 背景
Steam 的界面（steamwebhelper，CEF / Chromium 126）在 Keainie Wine 上整个窗口是黑的（B30、B31）。
原因是 Chromium 的 GPU 进程直接往浏览器进程的窗口上画：GPU 路径在别的进程的窗口上建 D3D11 交换链，软件路径对别的进程的窗口
`GetDC` 再 `BitBlt`。Wine 的 Mac 驱动里窗口的画面只属于建它的进程，这两条都走不通（详见 docs/research/steam.md）。
临时给浏览器进程加上 Chromium 的 `--in-process-gpu` 以后，GPU 模式和软件模式下登录窗口都正常显示。

用 Chromium / CEF / Electron 做界面的 Windows 程序很多（游戏平台的启动器、聊天软件），都会碰到同样的问题。

## 考虑过的做法
1. **让 Mac 驱动支持跨进程画窗口**：要在进程之间共享画面（IOSurface 加 Mach 端口，或者私有的 CALayerHost），
   还要改 DXMT 的交换链。根本的修法，但工作量大、风险高，先不做；以后要是有很多非 Chromium 的程序也这样画，再考虑。
2. **改 Steam 的启动参数**：Steam 只把少数 `-cef-*` 选项翻译成 Chromium 参数，`-cef-in-process-gpu` 不在里面，做不到。
3. **改 Steam 的文件**（换掉 steamwebhelper.exe）：Steam 会校验、修复自己的文件，而且不该动用户装的程序。不做。
4. **Keainie Wine 在启动进程时加参数**（采用）：kernelbase 的 `CreateProcessInternalW` 启动列出来的程序时，
   命令行里没有 `--type=`（说明是 Chromium 的浏览器进程，不是它的子进程）而且还没有 `--in-process-gpu`，就在末尾加上 `--in-process-gpu`。

## 决定
- 做法 4，写成 `patches/wine/` 里的一个补丁（LGPL）。要加参数的程序列在注册表
  `HKCU\Software\Keainie\InProcessGpu`（值名是不带路径的文件名，不分大小写；DWORD 1 为加，0 为不加），不写死在 Wine 里。
- Keainie 新建、升级环境时写进默认名单，先只有实测过的 `steamwebhelper.exe`。别的启动器实测通过后再加（B40）。
- 和 B33（Windows 用户名）一起放进下一个运行时版本 k4（B39）；k4 发布前，Steam 的界面还是黑的。

## 后果
- 浏览器进程多做 GPU 的活：GPU 出问题时整个界面一起崩（Chromium 的 GPU 进程本来可以自己重启）。Steam 的界面不复杂，可以接受。
- 只影响名单里的程序，别的程序启动时多一次注册表查询（微秒级）。
- 和 CrossOver 无关：CrossOver 对 Steam 的处理在不开源的配置里，我们没有看过，这是自己找到的原因和做法。

## 实现（B39）
- 补丁 `patches/wine/0003-kernelbase-in-process-gpu-for-chromium.patch`；环境设置第 3 版写名单（新环境合进那次 `reg import`，
  旧环境下次 `run` 时补写）。现在的 k3 运行时没有这个补丁，名单写了也不起作用，k4 起生效。
- 实测（k3 加上用这个补丁编译的 kernelbase，经 `keainie run` 正常流程）：旧环境自动补写名单，steamwebhelper 浏览器进程
  加上了参数，GPU 进程不再单独启动，登录窗口正常显示；把名单里的值改成 0，又回到窗口不显示。新环境建好就带名单。

## 补充（B40）
- CEF 官方的示例浏览器 cefclient（Chromium 156）结果和 Steam 一样：不加是黑的，加 `--in-process-gpu` 正常，只关 GPU 还是黑的。
- 补丁只管被别的进程用 `CreateProcess` 启动的程序；`keainie run` 直接启动的 Chromium 程序由用户或 agent 在参数里加
  `--in-process-gpu`（写在 AGENTS.md）。keainie 不替程序自动加参数：它不知道一个 .exe 是不是 Chromium 做的。
- `runtime list --json` 的 `features.in_process_gpu` 说明运行时带不带这个补丁（看 kernelbase.dll 里有没有那个注册表键名）。

