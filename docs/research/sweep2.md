# 第二轮软件排查（2026-12-26 至 27 日）

用给定的 rtq14 和本地编的 x86_64 底座，开单屏、无窗口模式，语言 en-US。下文代码块都是本机输出或摘录。新题在 [tools/nt-answers](../../tools/nt-answers/)。真 Windows 2025 后来都问过了，答案在各题的 windows-2025.tsv；下文写着「待问」「预计」的以末尾「真 Windows 的答案」为准。

## 1. LocalSend 的子窗口没建成

[CreateWindowExW](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-createwindowexw) 允许用 HWND_MESSAGE 建只收消息的窗口，再用 [SetParent](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setparent) 接到实际窗口下。原来的底座先按 WS_CHILD 去窗口表里找父窗口，找不到这个特殊值。跟踪里主窗口建成，样式 0x50000000 的子窗口失败，后来查 GA_ROOT 和 GetWindowRect（NtUserCallHwndParam 子号 0xd）都给了空句柄。

```text
883 1703 进 NtUserCreateWindowEx [0, 208c7f510, 0, 208c7f530, 50000000, 8001f, 8001f, 1e4]
883 1703 出 NtUserCreateWindowEx 0x0
1762 1703 进 NtUserSetParent [0, 30022, 60000001, 21aeeb3d8, 1f, 6deeacfa48f1, 208c7fd10, 231]
2290 1703 出 NtUserGetAncestor 0x0
2304 1703 进 NtUserCallHwndParam [0, 208c7eab0, d, c, 0, b0, 0, 7ff0046d2e2e]
2304 1703 出 NtUserCallHwndParam 0x0
```

在程序副本里转发 Flutter 的公开消息接口，记录请求和回复。getBounds 的线程、回复句柄对得上，原来收到成功的空映射，改后有 height、width、x、y。没调换回复次序，也没改 DPI。跟踪只打印头八个参数，父句柄由最小题和单独修窗口后的结果交叉验证。

```text
resp 80500 000000021AF0F510 000d00
resp 80b00 000000021ACD6720 000d04070668656967687406000000000000000000c0824007057769647468060000000000208c400701780600000000000000000000244007017906000000000000000000002440
window 90022 10 10 500 600 0 [FLUTTER_RUNNER_WIN32_WINDOW] LocalSend
window 90022 510 240 900 600 1 [FLUTTER_RUNNER_WIN32_WINDOW] LocalSend
```

改了 `base/crates/host/src/calls.rs` 和 `base/crates/nt/src/window.rs`。建窗口先认特殊父句柄，重新挂到普通父窗口时清掉只收消息的标记。只修了这条路径，未补把已有窗口移回 HWND_MESSAGE。按 [GetAncestor](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getancestor)、[GetWindowRect](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getwindowrect) 和 [GetDpiForWindow](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getdpiforwindow)，viewbounds.c 应找到同一个根，能读矩形和非零 DPI。原来前三项都失败，修后两种位数都答

```text
答 View/建成	1
答 View/根	1
答 View/位置	1 10 10 510 610
答 View/DPI	1
END
```

**触控板是独立的问题。** 上面窗口显示时仍报 AddEventHandler failed。Wine 的 directmanipulation.c 对登记和撤销都直接答 E_NOTIMPL。按 [AddEventHandler](https://learn.microsoft.com/en-us/windows/win32/api/directmanipulation/nf-directmanipulation-idirectmanipulationviewport-addeventhandler) 和 [RemoveEventHandler](https://learn.microsoft.com/en-us/windows/win32/api/directmanipulation/nf-directmanipulation-idirectmanipulationviewport-removeeventhandler)，`base/wine-patches/0067-*` 给每项单独的登记号，保留窗口和接口，撤销和销毁时释放。AddRef、Release 都在锁外。还没有手势输入、状态变化和通知，不能据此说触控板能滚动。

viewhandler.c 原版答 `答 View/登记	80004001 0`。用 MinGW 编补丁后的 Wine 单文件，去掉日志宏，独立 DLL 缺 COM 注册资源，CoCreateInstance 答 80040154。另把同一文件直接链接到小题，从 DllGetClassObject 取工厂，两种位数都得到下面的结果。真机应能登记和撤销，需核对重复登记、重复撤销的 HRESULT 和最后引用数。

```text
答 View/视口	00000000
答 View/登记	00000000 1
答 View/再登记	00000000 1
答 View/撤销	00000000
答 View/再撤销	80070057
答 View/放掉	1
END
```

## 2. paint.net 过了工厂查询，仍然退出 82

[IDXGIFactory7](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_6/nn-dxgi1_6-idxgifactory7) 比第六版多登记、撤销适配器变更事件。DXMT 原来只到第六版，factory7.c 答 `答 Factory7/建立	80004002`，与程序 CreateFactory7 的异常相同。`patches/dxmt/0007-dxgi-factory7.patch` 改 dxgi_factory.cpp，保留旧接口，重复登记各自复制句柄，撤销或销毁时关闭。列表和现有 IsCurrent 一样固定，没有模拟热插拔。投给 Keainie 的下游补丁，未向上游提交。

给定 mk.sh 还要读工作范围外的编译目录，没执行。按给定源码的 Meson 清单在本地副本编 dxgi、用到的 util 和 dxmt_format，链接 rtq14 的 winemetal.dll。两种位数编成，在工作目录的运行时副本替换后实测如下。真 Windows 支持该接口时应能取得工厂和两次登记，适配器不变时零等待超时（258）。重复撤销的具体错误码待问。

```text
答 Factory7/建立	00000000
答 Factory7/登记	00000000 00000000 1
答 Factory7/等	258
答 Factory7/撤销	00000000
答 Factory7/再撤销	80070057
答 Factory7/另一个	00000000
END
```

程序走过了原先的异常，下一处是 Direct2D 建位图设备上下文，栈上有 InitializeMainThreadDirect2DWarp。DXMT 的 EnumWarpAdapter 未实现，日志把 Warp 拼成了 Wrap。没有用硬件适配器冒充 WARP。另一条未知接口查询的影响没确定。

```text
pnet4 exit 82
warn:  DXGIFactory: Unknown interface query 8a5e0b48-e799-45d2-b714-3a48f48c2615
err:   DXGIFactory::EnumWrapAdapter: not implemented
Unhandled exception. PaintDotNet.Dxgi.DxgiNotFoundException (0x887A0002): Unexpected HRESULT has been returned from a call to a COM component. (DxgiError.NotFound 0x887A0002)
```

同一进程更早的两次调用，原版跟踪为

```text
654 1903 进 NtQueryInformationJobObject [0, f, 208c7f4c8, 8, 0, 7ffffffeffff, fff, 20c33da0c]
654 1903 出 NtQueryInformationJobObject 0xc0000002
654 1903 进 NtQueueApcThreadEx2 [fffffffffffffffe, 0, 10001, 7ff00027bfd0, 7ff0074e2fa0, 0, 0, 208b90000]
656 1903 出 NtQueueApcThreadEx2 0xc0000002
```

**作业。** [QueryInformationJobObject](https://learn.microsoft.com/en-us/windows/win32/api/jobapi2/nf-jobapi2-queryinformationjobobject) 的空句柄指所在作业，15 是 [CPU 限额](https://learn.microsoft.com/en-us/windows/win32/api/winnt/ns-winnt-jobobject_cpu_rate_control_information)。真机旧答 `classes.windows-2025.txt` 和 `small32/classes.windows-2025.txt` 的 CL/job_15 都只收 8 字节。改了 `base/crates/host/src/calls/job.rs` 和 `base/crates/nt/src/job.rs`。显式句柄照查权限。底座还不能设置 CPU 限额，所在作业都按未启用答，不在作业里时走原有无效句柄路径。没扩到别的空句柄查询。jobcpu.c 两种位数原来都返回错误 1，改后如下。请在作业外和作业内各问一次，尤其核对没加入时的错误码、未启用时第二个字段和失败时缓冲区。

```text
答 JobCPU/原来就在	0
答 JobCPU/自己	0 6 dddd aaaa bbbb
答 JobCPU/短	0 24 dddd aaaa bbbb
答 JobCPU/刚好	1 0 8 0 0
答 JobCPU/长	0 24 dddd aaaa bbbb
答 JobCPU/加入后	1 0 8 0 0
END
```

**特殊用户 APC。** [QueueUserAPC2](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-queueuserapc2) 和 [QUEUE_USER_APC_FLAGS](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/ne-processthreadsapi-queue_user_apc_flags) 说明了执行时机和回调参数。上面的 -2 是当前线程，0x10001 同时要特殊调用和现场。原来只要标志非零就拒绝，specialapc.c 的自己一项是 `0 1 0 0 0`。

改了 `base/crates/host/src/calls/apc.rs`、同一 crate 的 `thread.rs`、`suspend.rs` 和 `base/crates/nt/src/` 的 `apc.rs`、`thread.rs`。同进程的特殊调用单独排队。另一个线程正在跑用户代码时复用挂起信号，把回去的现场换到分发入口。线程正在做不能叫醒的等待就等系统调用答完，能叫醒的等待则通知它。回调进程序时已经离开信号处理、放开了锁。照 Wine 的 kernelbase/thread.c 里 call_user_apc 传参，在程序栈上摆原参数和指向 CONTEXT 的指针。特殊调用回来不会把普通队列也跑了。没实现跨进程的 Ex2。

64 位本机结果如下。线程 0 忙等，1 做普通等待，2 做可叫醒的等待。九列依次是排入成功、错误、开门前次数、总次数、参数和现场是否对上、线程是否对上、工作线程的等待结果、主线程的等待结果、工作线程退出码。线程 1 没要求现场。

```text
答 APC2/有	1
答 APC2/自己	1 0 1 1 0
答 APC2/普通	192 9
答 APC2/只要现场	1 0 0 192 1 1
答 APC2/线程0	1 0 1 1 1 1 0 0 1
答 APC2/线程1	1 0 0 1 0 1 0 0 1
答 APC2/线程2	1 0 1 1 1 1 192 0 1
答 APC2/两次	1 1 0 2 12
END
```

按文档，真机的忙等线程也应收到，普通等待应到开门后才执行，原来排的普通 APC 应留到 SleepEx。请核对可叫醒等待的返回值是否 192、同一次等待排两个是否按 12 的顺序跑、自己排给自己返回时是否已经跑完。WoW 不支持特殊 APC，底座不把 64 位现场交给 32 位程序。32 位小题如下。错误是否 50、单独要现场的普通 APC 能否成功都要问真机，当前 WoW 对这两种请求都报不支持。

```text
答 APC2/有	1
答 APC2/自己	0 50 0 0 0
答 APC2/普通	192 9
答 APC2/只要现场	0 50 0 0 0 0
答 APC2/线程0	0 50 0 0 0 0 0 0 0
答 APC2/线程1	0 50 0 0 0 0 0 0 0
答 APC2/线程2	0 50 0 0 0 0 0 0 0
答 APC2/两次	0 0 0 0 0
END
```

## 3. NAPS2 找不到文件，备用关联又覆盖了错误

[ShellExecuteExW](https://learn.microsoft.com/en-us/windows/win32/api/shellapi/nf-shellapi-shellexecuteexw) 失败时调用者可读 GetLastError，还能从 [SHELLEXECUTEINFOW](https://learn.microsoft.com/en-us/windows/win32/api/shellapi/ns-shellapi-shellexecuteinfow) 的 hInstApp 看原因。原材料里 `cx-things/naps2/App\NAPS2.exe` 在 Mac 上是**一个文件名**，没有 App 子目录。启动器按 Windows 路径找 App 下的 NAPS2.exe，跟踪里接着找 App Paths 和 CrossOverFallback。只在工作目录的副本里把文件名中的反斜杠拆成目录，原运行时就创建了进程。没有改材料、Mono 或底座路径规则。

```text
nap exit 1
System.ComponentModel.Win32Exception (0x80004005): Environment variable not found.
  at System.Diagnostics.Process.StartWithShellExecuteEx (System.Diagnostics.ProcessStartInfo startInfo) [0x00102] in <b968704de93e406fa839b3d7ba44b0d5>:0
nd exit 0
569 1203 出 NtCreateUserProcess 0x0
底座还没做 NtNotifyChangeDirectoryFile 的 Mac 不让盯这个文件夹（子号 3）
```

这里的 0 是启动器的退出码，未验证子程序能扫描。shellmissing.c 两种位数都能单独复现。列为返回值、hInstApp、GetLastError。仅改变题目进程的 NOCROSSOVERFALLBACK，分别试变量不存在、值为 1、值正好排除这个文件。

```text
答 Shell/缺文件	0 31 203
答 Shell/有变量	0 31 2
答 Shell/排除当前文件	0 2 2
答 Shell/缺目录	0 31 203
END
```

Wine 的 dlls/shell32/shlexec.c 中，SHELL_FindExecutable 先答 SE_ERR_FNF。SHELL_NativeFallback 查上面那个变量，按 [GetEnvironmentVariableW](https://learn.microsoft.com/en-us/windows/win32/api/processenv/nf-processenv-getenvironmentvariablew) 留下 ERROR_ENVVAR_NOT_FOUND（203）。SHELL_FindExecutableByVerb 又没找到关联，变成 SE_ERR_NOASSOC（31），末尾没有把原来的缺文件错误交回去。Mono 把这个 203 显示出来。

`base/wine-patches/0068-shell32-missing-file.patch` 只在原文件没找到、备用关联也没找到时恢复错误。绝对路径另查上级目录，成功的备用执行照旧。为试补丁，把改后的 SHELL_execute 和同文件的查找、备用关联函数、classes.c 的两个注册表函数直接编进小题，省去日志和没有走的快捷方式、裸文件名搜索分支，没重编整份 shell32。32、64 位输出相同。预计真 Windows 缺文件是 2，缺目录是 3，环境变量不影响结果。请核对缺目录是否也按缺文件报，以及两列是否一致。

```text
答 Shell/缺文件	0 2 2
答 Shell/有变量	0 2 2
答 Shell/排除当前文件	0 2 2
答 Shell/缺目录	0 3 3
END
```

## 4. ImHex、WezTerm：苹果的 OpenGL 太旧

ImHex 用 GLFW 开窗口，没说要哪一版（0x22001 只选了 OpenGL），指望拿到最高的向后兼容版。按 GLFW 的[窗口指南](https://www.glfw.org/docs/latest/window_guide.html)这是平常的写法。苹果的 OpenGL 向后兼容的只到 2.1，4.1 只有核心版，它要 3.1 就停了。强行给它核心版也不行：

```text
ERROR: ImGui_ImplOpenGL3_CreateDeviceObjects: failed to compile vertex shader! With GLSL: #version 130
ERROR: 0:1: '' :  version '130' is not supported
```

核心版不认 `#version 130`。WezTerm 报 No OpenGL。所以「没说版本就给核心版」「3.0 给核心版」两种改法都试过、都退掉了，一款也救不了，还会让本来能退回 2.1 的程序走岔。要的是一层带兼容配置的 OpenGL（BACKLOG B149）。

## 5. Windows Terminal 缺 Windows.UI.Xaml.DurationHelper

按 [DurationHelper](https://learn.microsoft.com/en-us/uwp/api/windows.ui.xaml.durationhelper) 和 [RoGetActivationFactory](https://learn.microsoft.com/en-us/windows/win32/api/roapi/nf-roapi-rogetactivationfactory)，先查类工厂就能隔离这处缺口。跟踪里两次打开该类的注册项都失败。Wine 的 dlls/windows.ui.xaml/main.c 只提供 Windows.UI.ColorHelper。xamlclass.c 两种位数都能初始化 WinRT、取到对照类，目标类报 REGDB_E_CLASSNOTREG。请在支持这个类的 Windows 上用同样的未打包桌面程序问，两项预计都能取到工厂，需核对是否还有应用身份要求。

```text
答 WinRT/初始化	00000000
答 WinRT/ColorHelper	00000000 1
答 WinRT/DurationHelper	80040154 0
END
```

程序本身的跟踪摘录如下。TerminalApp.dll 的映射区间是 0x7ff01ef10000 到 0x7ff01f214000，解除映射后又执行了区间里的地址。退出 5 可能来自这次访问异常，不能凭退出码认定拒绝访问。更早还报过 NtUserEnableMouseInPointer 未实现，没证据把它定为原因。按要求找到缺类就停，没实现 XAML，也没证明补这个类就能启动。

```text
161 1803 进 NtOpenKeyEx [208c7f118, 20019, 208c7efd0, 0, 30, 54, 208c7f050, 200000000] 「Windows.UI.Xaml.DurationHelper」
161 1803 出 NtOpenKeyEx 0xc0000034
165 1803 进 NtUnmapViewOfSection [ffffffffffffffff, 7ff01ef10000, 19, 258b80, 7ff00007b2a0, 208c7f988, e06d7363, 2800069285]
166 1803 出 NtUnmapViewOfSection 0x0
底座：程序在 0x7ff01efc2730 读或执行 0x7ff01efc2730 时出错，交给程序
term exit 5
```

## 真 Windows 的答案

- 特殊 APC：64 位八行全和我们一样。32 位只要现场、不要特殊的那种（0x10000）真 Windows 收，我们还答不支持。
- 作业的 CPU 限额：四行一样，另两行是那台机器上程序本来就在一个作业里。
- IDXGIFactory7：同一个事件登记第二次答 DXGI_ERROR_INVALID_CALL，撤没有的答 DXGI_ERROR_NOT_FOUND。照着改了。
- ShellExecuteEx：连文件夹都没有时也答 2，不是 3。照着改了。
- 只收消息的子窗口：全一样。
- 触控板的登记：放掉视口以后，真 Windows 还多留一个引用，没跟。

## 检查和边界

在 `base/` 离线编 x86_64 的 release。跑了 `cargo fmt --check` 和 `cargo fmt --all --check`。两个目标各跑 `cargo clippy -j 4 --offline --all-targets --target <架构>-apple-darwin -- -D warnings`。下面先列 x86_64，再列 aarch64，每组三行依次是 base-nt 的 apc、thread、job、window，base-host 的 opengl、suspend 和集成测试 queued_calls。最后一个只在 x86_64 上有用例。没有跑整个仓库的 CI。

```text
fmt 0
clippy x86_64 0
clippy aarch64 0
test result: ok. 109 passed; 0 failed; 0 ignored; 0 measured; 834 filtered out; finished in 0.89s
test result: ok. 8 passed; 0 failed; 0 ignored; 0 measured; 557 filtered out; finished in 0.06s
test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.54s
test result: ok. 109 passed; 0 failed; 0 ignored; 0 measured; 834 filtered out; finished in 0.60s
test result: ok. 8 passed; 0 failed; 0 ignored; 0 measured; 510 filtered out; finished in 0.05s
test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
```

`git diff --check` 通过。用 `patch -C -p1` 对照指定的已打补丁源码，三份补丁分别试应用，未改借来的目录。

```text
patching file 'dlls/directmanipulation/directmanipulation.c'
base/wine-patches/0067-directmanipulation-viewport-handlers.patch 0
patching file 'dlls/shell32/shlexec.c'
base/wine-patches/0068-shell32-missing-file.patch 0
patching file 'src/dxgi/dxgi_factory.cpp'
0007 0
```

沙盒不准 nice 调优先级，命令本身继续编完。底座还报过不能跨进程放句柄。LocalSend 窗口显示后，日志仍有图形初始化失败和服务端拒绝访问。没有提权、另找网络通路或验证文件传输。paint.net 有一次短跑到时由测试脚本按启动时记录的进程号结束（pnet3 exit 143），第 2 节贴的是留足时间自行退出的那次。

```text
nice: setpriority: Operation not permitted
    Finished `release` profile [optimized] target(s) in 1m 06s
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
info:  Failed to set Metal cache path, fallback to system default
ERR: DisplayD3D.cpp:157 (rx::CreateRendererD3D): Failed to create D3D renderer: Could not retrieve DXGI adapter
2026-12-26 23:45:28.782152 [WARNING] [Server] Failed to start server
Access denied. (os error 10013)
```
