# 0051 Keainie.app：在访达里双击 exe 就运行

- 日期：2026-12-11
- 状态：已采纳（自主决定；B50b，用户的重点需求「双击 exe 自动运行」的第二步）

## 背景
B50a 做了 `keainie open <exe>`。双击要一个 Mac 应用接住访达的「打开文件」事件。查的时候发现：现在双击 exe 会用
`Wine Stable.app` 打开——它是安装官方 Wine 运行时（Keainie Wine 的依赖）时一起解开的，被系统自动登记成了 exe 的打开程序，
双击后用 `~/.wine` 运行，不走 Keainie 的环境。

## 决定
1. **一个很薄的 Swift（AppKit）外壳**：`apps/macos/main.swift`，单文件。接住打开文件的事件以后全交给包里自带的
   `keainie open`（`Contents/Helpers/keainie`，和 `MacOS/Keainie` 放一起的话大小写不敏感的磁盘上会撞名）。
   用 Swift 是因为 Rust 要接这个事件得加 Objective-C 绑定的依赖；外壳不含业务逻辑，命令行、MCP、双击的行为一样。
2. **流程**：先 `open --dry-run --json`，打不开的（DLL、反作弊、16 位等）直接弹窗说明原因；
   带「从网上下载」标记（com.apple.quarantine）、又是第一次打开的程序，先请用户确认：Wine 不是安全沙盒，程序能读写 Mac 上的文件；
   然后 `keainie open`，窗口里显示进度，程序启动 2 秒后收起，出错时（退出码不为 0）弹出来并提示日志位置；
   程序都结束、窗口都关了以后 Keainie 自己退出。直接打开 Keainie.app 时显示说明和「选择程序…」按钮。
3. **只声明 .exe**（系统本来就有的类型 com.microsoft.windows-executable）。.msi、.bat 这些等 B50c 让 `keainie open` 支持了再加，
   不先接下来再报错。
4. **`LSHandlerRank` 用 Owner**：排在只写了 Default 的程序（Wine Stable.app）前面，装好就是 exe 的默认打开程序，不用改别的程序的登记；
   用户自己在「显示简介」里选的默认程序仍然优先。说明窗口里有「让 Keainie 打开 exe」按钮，由用户点（系统可能请用户确认）。
5. **从源码构建**：`scripts/build-app.sh`（`--install` 装到 `~/Applications`），本机自签（ad-hoc）。本机构建的不带下载标记，
   Gatekeeper 不拦。发预编译版要苹果开发者证书和公证（「等用户」里的 Apple Developer Program）。CI 里构建一遍，保证能编译。

## 实测（M2 Max，macOS 27.2.1，k5）
- `open -a Keainie.app <测试程序>`：进度窗口出现，新建环境、运行完，Keainie 自己退出；程序的当前目录是它的文件夹。
- DLL 改名成 .exe：弹窗「这是 DLL（给别的程序用的库），不能单独运行」。
- 加了下载标记的程序：先弹确认框，说明会新建哪个环境、Wine 不是安全沙盒；不确认就不建环境。
- `--install` 以后，exe 的默认打开程序从 Wine Stable.app 变成 `~/Applications/Keainie.app`，系统没有弹窗；
  `open <exe>`（和在访达里双击一样）用已有的环境运行，没有重复建环境。

## 后果
- 用户的重点需求「双击 exe 就运行」本机可用了。还差：其他文件类型（B50c）、Windows 版 Steam 和它的游戏当成 Mac 应用（B50d、B50e）。
- 运行时里自带的 Wine Stable.app 还登记在「打开方式」里，用户手动选它的话会绕过 Keainie：ADR 0052 从源头解决（运行时不再留成 .app 包）。
- 顾问审查后：最低系统版本改成 macOS 15（和 ADR 0022 一致，原来误写成 13）；README 写明只能从源码装，以及别人下载未公证的 App 时 Gatekeeper 的情况。
