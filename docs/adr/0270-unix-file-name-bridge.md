# 0270 替身第三批：换路径的 ntdll_get_unix_file_name 过桥，挂载管理、打印池的 unix 库装得上了

- 状态：已采纳
- 日期：2026-12-14
- 相关：[0263](0263-runtime-unix-libraries-and-batched-stand-in.md)（替身 ntdll.so 成批过桥）、[0266](0266-stand-in-strings.md)（第二批，字符串小函数）

## 背景

ADR 0266 以后，运行时自己的 unix 库里，挂载管理（`mountmgr.so`）、打印池（`winspool.so`）只缺替身 ntdll.so 的一个函数：
`ntdll_get_unix_file_name`（Wine 的 `include/wine/unixlib.h`）——给一个 Windows 路径，答它在 Mac 上是哪儿。
字体（win32u）、剪贴板（winemac.drv）的 unix 那一半也用它，底座以后顶替它们时一样要。
它要知道盘符对到哪个文件夹，这在底座里（`files::Drives`），替身自己做不了，只能过桥。

## 决定

1. 替身的过桥名单（`unix/ntdll_calls.rs`）加上它，和系统调用一样照编号交给底座。底座在 `unix.rs` 的 `serve_mac_side`
   像 `NtCurrentTeb` 那样单独接（它不是系统调用），名字 malloc 一份以 0 结尾的交回去，调的库用完 free（Wine 的接口这样约定）。
2. 换算在 `files::unix_file_name`，用底座打开文件时的同一套找法（`files::locate`：不分大小写，符号链接跟着走）：
   - 找到了：成功，给路径；
   - 只缺最后一段：要已有的（FILE_OPEN、FILE_OVERWRITE）答 C0000034；别的答 C000000F（STATUS_NO_SUCH_FILE）并给出要放在哪儿
     （挂载管理拿 FILE_OPEN_IF 问、把 C000000F 当成功，`dlls/mountmgr.sys/unixlib.c` 当线索）；
   - 前面就缺、盘没有对到文件夹：C000003A，照打开文件时的答法。
3. 认得的写法：`C:\…`、`C:/…`（正斜杠照 DOS 路径的规矩当反斜杠）、`\\?\C:\…`、`\??\C:\…`。调它的库给的都是绝对路径；
   相对路径要这个进程的当前目录（在 PE 那一侧的 ntdll 里），没做，答 C0000002。
4. 不分大小写的盘上照程序写的就找到了，给回的是程序写的大小写；分大小写的盘上给盘上真的名字。

依据：这个函数不是 Windows 的，接口照 Wine 的头文件和调它的库（只当线索）；路径的找法、答的状态和底座打开文件时一样，那些有真 Windows 的答案。

## 结果

- 钉死的运行时里，`mountmgr.so`、`winspool.so` 不再缺替身的东西，和 DNS、打印、安全、手柄、声音的一起由
  `what_the_runtimes_own_libraries_still_lack` 钉着；网络状态（`nsiproxy.so`）还缺 wineserver 的 `wine_server_call`。
- 同一个 Windows 小程序列打印机、问默认打印机：改前底座说「不装 winspool.so：它要替身里还没有的 ntdll_get_unix_file_name」，
  改后装上了；这个新环境里没有打印机，两边答的一样。打印驱动 `wineps.so` 还要 `win32u.so`（底座顶替了 win32u，替身还没有）。

先写的测试：
- 换算：盘符路径、正斜杠、`\\?\`、`\??\`、盘的根；只缺最后一段时三种 disposition 各答什么；前面缺、盘没有、相对路径。
- 夹具库第 6 项经替身真的调一次：找到了给路径；FILE_OPEN_IF 答 C000000F 也给路径；FILE_OPEN 答 C0000034 不给。
  底座没接时答 C0000002，测试是失败的。
- 名单里每一项底座都要有人答（这一项和 NtCurrentTeb 一样单独接）。

## 还没做

- 相对路径（要当前目录）；`\\server\share` 这种网络路径。
- `wineps.so` 要的 `win32u.so` 替身：底座顶替了 win32u，它的 unix 那一半被别的库链接时还没有同名替身。
