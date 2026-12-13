# 0178：32 位程序不再经 start.exe 转一道（只能走 WoW64 的 Wine 设 WINEARCH=wow64）：启动 273 → 95 毫秒，命令行和 64 位一样

- 状态：已采用（2026-12-13）。B107 的「前台」那一半还要等屏幕解锁再看
- 日期：2026-12-13
- 关联：B107、ADR 0174（顺带看到 32 位的命令行多了东西）、ADR 0045（双击 exe 自动运行）

## 背景
B107 记了两件事，都是 32 位程序才有，64 位没有：
1. 从 `keainie run` 启动后，程序以为自己在前台，macOS 的前台却不是它（中文输入法实测时看到的）。
2. 32 位的 cmdline 探针直接用 `wine` 启动时说收到了参数（ADR 0174 顺带看到）。

先用一个什么都不改的参数探针（`tools/cmdline-probe/args.c`）复现：在 k7 的环境里分别启动 32 位、64 位的。

| | 64 位 | 32 位 |
|---|---|---|
| 程序收到的命令行 | `"X:\args64.exe"` | `"x:\args32.exe" `（末尾多一个空格，盘符小写） |

Wine 源码（LGPL）里能看到原因：
- 64 位的 `wine` 一看主程序是 32 位，就去找 32 位的加载器 `lib/wine/i386-unix/wine`（`get_alternate_wineloader`）。
- 我们的运行时没有这个文件，Gcenx 的上游 Wine 11 也没有：macOS 跑不了 32 位的 Unix 程序，32 位只能在 64 位进程里经 WoW64 跑。
- 于是它退回 `start.exe /exec`。`start.exe` 再用 `CreateProcessW` 另开一个进程跑 32 位程序。
  命令行是 `"<文件>" <参数>` 拼出来的，没有参数时末尾就剩一个空格；盘符照用户写的样子，不再规范成大写。
- 结果是 Keainie 启动的那个进程只是个中转（start.exe），程序在它下面另一个进程里跑。

Wine 自己有开关管这件事：`WINEARCH=wow64` 时，64 位加载器不再找 32 位加载器，直接在本进程里经 WoW64 跑 32 位程序。
- `get_alternate_wineloader` 开头的 `force_wow64`；
- Wine 9 起 ntdll 认 `wow64` 这个值（不认的值会报「it must be win32, win64, or wow64」）。

它只影响选哪个加载器。建环境时 Wine 只看 `WINEARCH` 是不是 `win32`，所以 `wow64` 不影响环境是 64 位的。

## 量出来的（k7，环境已经在跑，交替各 5 次）
- **命令行**：设了以后，32 位收到的和 64 位一样：`"X:\args32.exe"`、`"X:\args32.exe" one "two words"`。
- **多开的进程**：`WINEDEBUG=+process` 下，不设时多一次 `CreateProcessInternalW app L"x:\\args32.exe"`（start.exe 开的），设了以后没有。
- **启动到退出**：不设 271～275 毫秒，设了 94～95 毫秒，32 位程序每次启动省约 180 毫秒。
- **新建环境**：带着这个开关初始化 8 秒，报错和不带时的老环境逐条一样（蓝牙服务、`wineusb.inf` 那几条原来就有）。
  新环境里 32 位程序照样能跑，命令行和 64 位一样。

## 决定
1. 运行时多一项能力 `wow64`，看文件判断，不看名字和版本号。同时满足两条才算：
   - `ntdll.so` 里有「it must be win32, win64, or wow64」，说明这个 Wine 认这个值；
   - 没有 `lib/wine/i386-unix/wine`，32 位只能走 WoW64。
   k1～k7 和 Gcenx 的 Wine 11 都满足。
2. 有这项能力的运行时，Keainie 启动任何程序（包括建环境时的 wineboot）都设 `WINEARCH=wow64`。
   用户给环境设了 `WINEARCH` 的，照用户的。
3. 不改 Wine，不加补丁：用的是 Wine 自带、有文档的开关。

## 验证
- 新测试：
  - 有标记才算、标记不全不算；
  - 有 32 位加载器时不设，只有文件夹没有加载器照样设；
  - 有这项能力才设，用户的值优先。
- 经 `keainie run` 在 k7 的环境里跑 32 位、64 位的参数探针，带不带参数，收到的命令行都一样。
- `keainie runtime list --json` 里 k1～k7 的 `features.wow64` 都是 true。

## 后果
- 32 位程序在 Keainie 启动的那个进程里跑，少一个中转进程，每次启动快约 180 毫秒，收到的命令行和在 64 位下、在 Windows 里用 `CreateProcess` 启动时一样。
  在意命令行末尾多不多空格、靠命令行判断有没有参数的程序（ADR 0174 里的 cmdline 探针就是）不再误判。
- 绕过 Keainie、直接用 `wine` 启动的，照旧走 start.exe（Wine 默认的行为不动）。
- **还没确认**：B107 的「前台」那一半。程序现在直接是 Keainie 启动的那个进程，多半一起好了，但屏幕锁着，看不了 macOS 的前台是谁。
  屏幕解锁后，在 B95 实测中文候选窗口时一起看：32 位程序启动后，macOS 的前台是不是它。
