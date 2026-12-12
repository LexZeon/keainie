# 0109：Keainie.app 的「用 Windows 程序打开文件…」（B61c）

- 状态：已采纳（自主决定）
- 日期：2026-12-11
- 关联：ADR 0107（命令行 `open --with`）、0108（MCP 的 `with`）、0102（欢迎窗口的按钮）

## 决定
1. 欢迎窗口（直接打开 Keainie.app 时出现）加第二排按钮「用 Windows 程序打开文件…」，窗口高 270 → 310。
2. 先选 Mac 上的文件（任何类型），再选用哪个程序打开：只能选 .exe、.lnk，起始文件夹是环境所在的
   `KEAINIE_HOME/envs`（默认 `~/.keainie/envs`，装好的程序在各环境的 `drive_c` 里；文件夹不存在就不设）。
3. 先 `keainie open <文件> --with <程序> --dry-run --json` 预览，再弹确认框：用哪个环境（或者会新建哪个）、命令行给的提醒
   原样列出（哪个文件夹会映射成盘符、环境里的程序都能读写它）；程序是从网上下载的新程序时，和双击下载的 exe 一样提醒
   Wine 不是安全沙盒。用户点「打开」才运行，用的是和双击 exe 同一个进度窗口（`open --events <文件> --with <程序>`）。
4. 能单独测试的部分（参数、起始文件夹、确认框的文字）放在 `apps/macos/OpenWith.swift`，测试 `tests/open-with.swift`
   在 scripts/test-swift.sh 登记，CI 里跑。
5. 不做「把文件拖到启动器上」：启动器是另一个程序（launcher.rs 生成的脚本 App），要改的地方多，以后有需要再说。

## 实测
- `tests/open-with.swift`：实现前编译失败（没有 OpenWith.swift），实现后通过：.exe/.EXE/.lnk 算程序、.msi 不算；预览和 Job 的参数；
  起始文件夹（默认、KEAINIE_HOME、相对路径不用）；确认框（已有环境、新建、下载的新程序才提醒、以前打开过的不提醒）。
- 构建到测试目录（没安装）：编译通过、签名有效、二进制里有 OpenWith 的符号。
- 还没在界面上点过：/Applications 里的 Keainie.app 正在跑用户的 Steam，不重装；测试目录里的 App 也不打开（打开会登记到
  LaunchServices，可能抢走 exe 的默认打开程序）。等用户关了 Steam、重装 App 时一起点一遍（和 B63、B60 的界面一起）。
  后面的命令行这条路 ADR 0107 已经在真机上跑过。

## 顺带：两个锁的测试偶尔失败（同一次提交）
`interrupted_install_resumes_staging_and_serializes_writers`（keainie-wine）这一轮跑全部测试时失败一次：放开安装锁以后，
另一个描述符马上 `try_lock` 还是 WouldBlock。并发跑 keainie-wine 的测试 40 次失败 6 次，单线程 40 次 0 次。原因：同一进程里
别的测试正在起子进程（tar、curl），起的那一瞬间子进程也有这把锁的一份描述符，exec 时才关掉（Rust 打开文件都带 CLOEXEC），
锁要等它关了才真正放开。产品代码只用会等的 `lock()`，不受影响。两个测试（还有 keainie 的 `environment_lock_releases_on_drop`，
同样的写法）改成 5 秒内拿得到就算放开：改后并发 60 次 0 失败；故意不放开锁时 5 秒后失败。
