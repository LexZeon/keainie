# 0084：HoYoPlay 启动器登记进「浏览器进程里做 GPU」，修白屏

- 状态：已采纳（自主决定；B76，用户报告「绝区零还是白屏」）
- 日期：2026-12-11
- 关联：ADR 0035、0068（补丁 0003）、0082（HoYoKProtect 只提醒）

## 背景
绝区零的 Steam 版先启动米哈游的 HoYoPlay 启动器（`HYP.exe`，Qt + CEF，也就是 Chromium）。
用户在 Steam 的手柄提示框点了 OK 以后，启动器窗口一直是白的。日志里有 DXMT 的
`CreateSwapChain: cross-process swapchain not supported yet`：Chromium 的 GPU 进程（`HYPHelper --type=gpu-process`）
要往浏览器进程的窗口上画，DXMT 和 Wine 的 Mac 驱动都不支持跨进程画。Steam 自己的界面（steamwebhelper）以前也是这个问题，
补丁 0003 让 `HKCU\Software\Keainie\InProcessGpu` 里登记的程序带上 `--in-process-gpu`，把 GPU 的活放进浏览器进程。

## 实测
1. 手动 `reg add HKCU\Software\Keainie\InProcessGpu /v HYP.exe /t REG_DWORD /d 1`（steam 环境，运行时 k4 带补丁 0003）。
2. 结束白屏的 HYP.exe，用「Zenless Zone Zero」启动器重新开：进程命令行变成 `HYP.exe --in-process-gpu`，
   没有单独的 gpu-process 了，启动器完整显示（活动图、「Start Game」按钮）。
3. 这次 Steam 没再弹手柄提示框。

## 决定
1. 环境固定设置加第 4 版：所有环境都登记 `HYP.exe`。已有环境下次启动程序时补上，新环境建的时候一起导入。
   没带补丁 0003 的运行时多一个没人读的注册表值，没有影响。
2. 这是 Keainie 通用的显示兼容设置，只改 Chromium 的 GPU 放在哪个进程，不碰游戏文件和反作弊，也不改游戏本体的启动参数，
   不违反 B76 只走正常流程的约定（ADR 0082）。
3. 按名字登记治标不治本：Epic、EA、育碧、战网这些启动器也都是 Chromium。BACKLOG B85：下一版 Wine（k6）的补丁 0003
   改成按特征认，浏览器进程的 exe 旁边有 `chrome_elf.dll` 或 `libcef.dll` 就加（HoYoPlay 和 Steam 的 CEF 目录都有
   `chrome_elf.dll`），名单只留作例外。
