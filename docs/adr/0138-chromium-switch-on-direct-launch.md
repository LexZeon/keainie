# 0138：Keainie 直接启动的 Chromium 程序，在 Mac 这一侧照补丁 0003 的规则加 `--in-process-gpu`

- 状态：已采用（2026-12-12 自主决定；B96。2026-12-13 在真的 Wine（k7）上照命令行实测过，5 种都对；真游戏、真 Electron 程序的窗口还没看）
- 关联：ADR 0035（为什么要加这个开关）、0068（加在哪）、0089（怎么认）、0115（证实直接启动的没加）

## 背景
补丁 0003 在 kernelbase 创建进程的地方给 Chromium 程序加开关，所以只有「由别的 Windows 程序启动」的才有。
`keainie run`、`open`、Mac 上的启动器直接交给 wine 的那个程序不经过那里，ADR 0115 用探针证实了：经 cmd 启动的有，直接启动的没有。
很多游戏启动器（Epic、EA、育碧、战网、HoYoPlay）和 Electron 程序正是这样被打开的，窗口是黑的或白的，以前要用户自己在参数里加。

## 决定
1. 在所有启动最后都要经过的 `launch`（`crates/keainie-wine`）里判断，规则和补丁 0003 一样（`crates/keainie-wine/src/chromium.rs`）：
   - 参数里已经有 `--type=`（Chromium 的子进程）或这个开关的，不加；
   - 只对 exe 本身：直接交给 Wine 的是 `.bat`、`.lnk`、`.msi` 这类文件，或者程序是 `cmd`、`start` 转一道的，不加，
     参数不是给 Chromium 的，让补丁 0003 在真正启动 Chromium 的那一步加（顾问提醒；没有这条时，`.bat` 旁边有 `libcef.dll` 就会被塞进开关，测试先证实了）；
   - 环境的注册表 `HKCU\Software\Keainie\InProcessGpu` 里按程序的文件名登记了：非 0 就加，0 就不加（不带 `.exe` 的名字补上 `.exe` 再找）；
   - 没登记的，exe 旁边有 `libcef.dll`、`chrome_elf.dll`、`resources\app.asar` 之一，或者 `resources.pak`、`icudtl.dat` 都有，就加。文件名不分大小写。
2. 开关紧跟在程序名后面（ADR 0068）。终端里说一句为什么加了；运行日志开头记的参数带着它。
3. 和运行时有没有带补丁无关：k4、k5、上游 Wine 直接启动的也加。运行时带补丁的，补丁看到命令行里已经有开关就不再加，不会重复。
4. 注册表直接读环境里的 `user.reg`（Wine 的文本格式），不启动 Wine 去问：启动前多起一个 Wine 进程要几百毫秒。
   Wine 运行时改了注册表要过一会儿才写回文件，刚用 `reg add` 改的在环境里的程序都退出以后才一定算数。

## 花多少时间
每次启动多读一次程序所在的文件夹和 `user.reg`。量法：`chromium.rs` 的 `how_long_the_check_takes`，M2 Max，文件已在系统缓存里，每次取 100 遍的平均：

| 程序所在的文件夹 | 第一版（读两遍、名字都转小写） | 现在（读一遍、不转） |
|---|---|---|
| 760 项（k7 的 x86_64-windows），`user.reg` 111 KB | 0.77 毫秒 | **0.48 毫秒** |
| Steam 的文件夹 84 项，`user.reg` 116 KB | 0.20 毫秒 | **0.16 毫秒** |

Wine 启动一个程序要几百毫秒，这点不用再省。

## 测试
- `chromium.rs`：五种特征、大小写、只有一半特征、放错地方、子进程、已经有开关、只对 exe、注册表的 1 和 0 和别的键、Windows 路径、转义。
- `lib.rs` 的 `launch_adds_the_switch_right_after_a_chromium_program`：用一个记参数的假 wine 跑 `launch`，看开关的位置和日志。
- 故意改错 14 处（不看子进程、登记 0 也加、`.bat` 也加、分大小写、开关放最后……），测试全部抓住。

## 在真的 Wine 上实测（2026-12-13，k7，测试环境 k7probe）
用 `tools/cmdline-probe` 的探针：带参数 `child` 时，它把收到的命令行写进旁边的 `child.txt`。复制几份放进不同的文件夹，
经 `keainie run k7probe <探针> -- <参数>` 直接启动：

| 文件夹里有 | 参数 | 探针收到的命令行 |
|---|---|---|
| 空的 `libcef.dll` | `child` | `"X:\…\cef\probe.exe" --in-process-gpu child` |
| 空的 `resources\app.asar`，再带一个要打开的文件 | `child Z:\…\note.txt` | `"X:\…\electron\probe.exe" --in-process-gpu child Z:\…\note.txt` |
| 空的 `libcef.dll` | `child -- x` | `"X:\…\cef\probe.exe" --in-process-gpu child -- x` |
| 什么都没有 | `child` | `"X:\…\plain\probe.exe" child` |
| 空的 `libcef.dll`，注册表里这个文件名登记成 0 | `child` | `"X:\…\zero\probezero.exe" child` |

- 开关都紧跟在程序名后面，只加一次：k7 带补丁 0003，没有再加第二个；
- 要打开的文件、` -- ` 后面的参数原样不动；
- 加了开关时终端里说了一句为什么（「旁边有 libcef.dll」「旁边有 resources\app.asar」）；
- 注册表是用 `reg add` 在环境里登记的，等 Wine 把它写回 `user.reg` 以后再启动，读到了。

（程序所在的文件夹按 ADR 0151 分到了 X: 盘，所以路径是 `X:\…`。）

## 后来
- 2026-12-19（v5-10，主线轮）：真的 Electron 程序第一次看了窗口。官方 VS Code 1.151.1（Windows 压缩包，摘要核对过）在 k7 上
  `keainie run` 打开，主窗口整块是白的，还单独起了 GPU 子进程：没认出来。新版 VS Code 把 Chromium 的文件放在以提交号命名的
  子文件夹里（`<提交号>\resources.pak`、`icudtl.dat`、`resources\app`），exe 旁边什么特征都没有。手加 `--in-process-gpu` 就画对了。
  改法：旁边认不出的，再看 exe 自己导出没导出 `GetHandleVerifier`（Chromium 的 base 库从主程序导出它，好让各个模块共用一份
  句柄检查；Code.exe 导出 567 个不带修饰的名字，有它和 `IsSandboxedProcess`）。照 PE 规范导出名字表排好了序，二分找，
  只读几十 KB（`keainie_core::pe::exports`）：真 Code.exe（238 MB）连读 110 KB 的 user.reg 每次 0.11～0.13 毫秒。
  改完不手加开关：提示「导出了 GetHandleVerifier」，没有 GPU 子进程，欢迎页画对了。先写测试，弄坏两处（二分比反了、找错名字）都抓到。
  补丁 0003（Windows 程序启动的 Chromium 程序）还是只看旁边的文件，下一版运行时（k8）一起改。

## 还没做
- 真的程序：exe 旁边带 `libcef.dll` 的游戏（游戏里的网页）加了开关还能不能正常启动；Electron 程序带着文件打开、编辑、存盘
  （VS Code 的第 3 档，和 B106 一起）。
- 补丁 0003 也认 `GetHandleVerifier`（随 k8）。
- `open` 打开 `.lnk`、`.bat` 时程序是由 Wine 的 start、cmd 启动的，走补丁 0003，k4、k5 只认名单。

## 什么数据出现就改主意
- 有程序因为这个开关打不开或画错，而它又是被自动认出来的：照现在的办法登记成 0；同一类的多了，再看是不是特征认宽了。
