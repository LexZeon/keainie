# 第三批软件排查（2026-12-27）

用给定的 rt，另在工作目录下拼一份运行时，bin 里放本地编的 x86_64 底座。全程 `KEAINIE_BASE_HEADLESS=1`，`KEAINIE_HOME` 指向新建的 `target-cx/s4/home`。用 `--ntdll-start`，当前目录切到各程序旁边。需要跟踪时加 `--features trace` 编，运行时设 `KEAINIE_BASE_TRACE=<开头>`。窗口行来自 `KEAINIE_BASE_STAGE` 的 windows 或 tree，宽高后面那一格是可见性。下面是本机输出摘录。新题的编法在各自文件头，32 位把编译器前缀换成 i686。没在真 Windows 上跑新题。

**合进来以后在能见到显卡的机器上又跑了一遍（下文写着「待问」「没验证」的以这几行为准）：**

- WARP：真 Windows 2025 的 21 行答案（`tools/nt-answers/warp/`）对得上 16 行，另 5 行是每台机器自己的内存和编号。共享内存照真的填成内存的一半。两种位数都能照 WARP 建 11.1 的设备、建 D2D 设备、画红色读回。
- paint.net 5.2：过了适配器，停在 Direct2D 的内建特效上（EffectCategories，0x80070490）。借来的 d2d1 没有内建特效，要补得成片补，先放着（BACKLOG B151）。
- Alacritty：下文第 3 节的「拖放缺代理」是沙盒里登记不全造成的，在外面两种位数都登记得上，和真 Windows 一样。真正的两处：它默认开 PowerShell，借来的 powershell.exe 是个空壳，一开就退 0，它跟着关（B150）；点名开 cmd.exe 时，它说了 STARTF_USESTDHANDLES、三格给空，真 Windows 照样给伪控制台，我们给了空（conpty.md，正在改）。
- 托盘：真 Windows 的十行在 `tools/nt-answers/tray/`，照第 4 节的设计接着做。

## 1. paint.net 5.2 从找不到适配器走到了建设备，仍退出 82

按 [WARP Guide](https://learn.microsoft.com/en-us/windows/win32/direct3darticles/directx-warp)、[DXGI_ADAPTER_DESC1](https://learn.microsoft.com/en-us/windows/win32/api/dxgi/ns-dxgi-dxgi_adapter_desc1) 和 [EnumWarpAdapter](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_4/nf-dxgi1_4-idxgifactory4-enumwarpadapter)，程序可以单独要那块只绘制的 Microsoft Basic Render Driver。原来 DXMT 的工厂直接答找不到。另一路 [D3D11CreateDevice](https://learn.microsoft.com/en-us/windows/win32/api/d3d11/nf-d3d11-d3d11createdevice) 传 WARP 时只报警告，仍去取第零块。这次原版连一个 Metal 设备也没列出来。先写的 [warp.c](../../tools/nt-answers/warp.c) 和程序原版分别答

```text
err:   DXGIFactory::EnumWrapAdapter: not implemented
warn:  D3D11CreateDevice: Unsupported driver type 5
err:   D3D11CreateDevice: No default adapter available
答 WARP/取	887a0002
答 WARP/列完	0 887a0002
答 WARP/类型11	887a0002 0

pbefore exit 82
Unhandled exception. PaintDotNet.Dxgi.DxgiNotFoundException (0x887A0002): Unexpected HRESULT has been returned from a call to a COM component. (DxgiError.NotFound 0x887A0002)
   at PaintDotNet.Program.<>c__DisplayClass79_0.<InitializeMainThreadDirect2DWarp>b__0(Object <p0>)
```

[0008](../../patches/dxmt/0008-dxgi-warp.patch) 改 DXMT 三处。dxgi_adapter.cpp 的四种描述共用 GetDesc3，软件适配器不接显示器，不受硬件描述覆盖项影响。dxgi_factory.cpp 按 [EnumAdapters1](https://learn.microsoft.com/en-us/windows/win32/api/dxgi/nf-dxgi-idxgifactory1-enumadapters1) 把无输出的适配器接在硬件后面，给它在固定设备表里不重号的 LUID。[按 LUID 查找](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_4/nf-dxgi1_4-idxgifactory4-enumadapterbyluid) 逐个比，没找到就不再给第零块。d3d11.cpp 让 WARP 类型也走 EnumWarpAdapter。有 Metal 时共用第一台设备，没有时仍能查描述，不交出空的 IMTLDXGIAdapter。没有实现 CPU 光栅化。

只用目录内的构建材料。给的 mk.sh 指向工作目录外，没运行。用本地原有的 Makefile.cx 和 include，配给定源码、运行时的 winemetal.dll，MinGW 两种位数都编出 dxgi.dll 和 d3d11.cpp 的目标文件。没重编完整 d3d11.dll。另把改后的两个 D3D11 建设备入口直接链进题，打印交给核心的描述后调给定 d3d11.dll 导出的 D3D11CoreCreateDevice。两种位数结果一样，两条路都传对了适配器。

```text
Core 1414 008c 00000000:00000001
err:   Not a DXMT adapter
Core 1414 008c 00000000:00000001
err:   Not a DXMT adapter
答 WARP/工厂	00000000
答 WARP/取	00000000
答 WARP/描述	00000000 [Microsoft Basic Render Driver] 1414 008c 0 0 0 0 0 00000000:00000001 2
答 WARP/输出0	887a0002
答 WARP/按号	00000000
答 WARP/按号描述	00000000 [Microsoft Basic Render Driver] 1414 008c 0 0 0 0 0 00000000:00000001 2
答 WARP/列0	00000000 1414 008c 1
答 WARP/列完	1 887a0002
答 WARP/指定11	80070057 0
答 WARP/类型11	80070057 0
END
```

程序实跑只换了 dxgi.dll。旧错误消失，仍然在 InitializeMainThreadDirect2DWarp 这条路上。这里没有 Metal 可用，DXMT 核心要内部接口时失败。没有证据说明换一台能见到 Metal 的机器就能启动，也没测成 D2D 和颜色读回。

```text
paint exit 82
err:   Not a DXMT adapter
Unhandled exception. System.ArgumentException: Value does not fall within the expected range. (InteropError.InvalidArgument 0x80070057)
```

**问真 Windows。** 请在有硬件和只有 WARP 的机器上各跑 warp.c。描述行依次是 HRESULT、名称、厂商、设备、子系统、修订、三种内存字节数、LUID 高低位、标志。子系统、修订和内存目前清零，待核对。逐项核对 EnumAdapters 的下标（从 0 起，末列是 LUID 是否相同）、输出 0、按号找回、两种建法拿回的描述和功能级别。LUID 只比同机同次的关系。题还单问 D2D1CreateDevice，另在同一台 D3D11 设备的 DXGI 表面上用 D2D 清红，拷到可读纹理，看 BGRA 是否为 00 00 ff ff。

## 2. WoW 普通 APC 可以只要现场

[QueueUserAPC2](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-queueuserapc2) 限制了 WoW 的特殊调用。[32 位真机答案](../../tools/nt-answers/specialapc/windows-2025-32.tsv) 第四行只要现场，排进去不马上跑，SleepEx 返回 192，收到一次，参数和现场都对。原来只要标志非零就拒绝。

```text
85 1103 进 NtQueueApcThreadEx2 [fffffffffffffffe, 0, 10000, 7ff0000c27f0, 6fc96f0000411527, 2a, 0, 200]
85 1103 出 NtQueueApcThreadEx2 0xc00000bb
答 APC2/只要现场	0 50 0 0 0 0
```

借来的 wow64/process.c 和 wow64_private.h 把 32 位函数和首参合在一格，用户的 42 在下一格。wow64/syscall.c 的 Wow64ApcRoutine 会取目标线程自己的 32 位现场，放进对齐后的 Esp 下方 0x308 字节那块的 +0x14。直接沿用 64 位参数会截断指针，现场布局也不对。

改了 base/crates/host/src/calls/apc.rs，仅特殊位仍拒绝。host/src/thread.rs 在出队以后读取目标线程的 Esp，确认栈放得下，把第二格指向那块末尾 Wine 留空的四个 32 位字。nt/src/wow.rs 按 [QUEUE_USER_APC_FLAGS](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/ne-processthreadsapi-queue_user_apc_flags) 排原参数、指向上述现场的地址和两个保留字。分发时已经放掉队列锁。没有改 Wine。这个做法依赖所给版本的栈布局，升级时要复核 unk2 仍然留空。

```text
fixed exit 0
答 APC2/有	1
答 APC2/自己	0 50 0 0 0
答 APC2/普通	192 9
答 APC2/只要现场	1 0 0 192 1 1
答 APC2/线程0	0 50 0 0 0 0 0 0 0
答 APC2/线程1	0 50 0 0 0 0 0 0 0
答 APC2/线程2	0 50 0 0 0 0 0 0 0
答 APC2/两次	0 0 0 0 0
END
32 diff 0
64 diff 0
```

去掉「答 」前缀、END 和回车后，两种位数各八行和现有真机答案逐字相同。small.txt 的 32 位门槛从七行升到八行。**真机已有本题答案。** 要再扩围，可以问普通调用排给另一条线程、回调里再做可叫醒等待时两份现场的地址和生存期。当前题只看参数和 ContextFlags 的控制位，没核对每个寄存器。

## 3. Alacritty 0.17 在窗口初始化时断言

[RegisterDragDrop](https://learn.microsoft.com/en-us/windows/win32/api/ole2/nf-ole2-registerdragdrop) 接受 IDropTarget。[CoGetPSClsid](https://learn.microsoft.com/en-us/windows/win32/api/combaseapi/nf-combaseapi-cogetpsclsid) 查它的代理类。这次窗口创建还没返回，跟踪先查 00000131，再查 IDropTarget（00000122）的 ProxyStubClsid32，都报缺键。紧接着 winit 把 0x80004002（E_NOINTERFACE）和成功值 0 比较，断言失败。独立的 [droptarget.c](../../tools/nt-answers/droptarget.c) 重现了同一串查找，OLE 初始化和建普通窗口成功，登记拖放和单独封送都得到同一个错误，代理查询是 REGDB_E_IIDNOTREG。两种位数都答

```text
答 Drop/OLE	00000000
答 Drop/窗口	1
答 Drop/登记	80004002
答 Drop/代理	80040155 00000000-0000-0000-0000-000000000000
答 Drop/封送	80004002
END
```

原程序跟踪、标准错误和窗口摘录如下。点掉错误框前它还在等，向无窗口测试接口送回车后进程以 0x65（101）结束。前两次未送回车，到时按启动时的 PID 停掉，退出 143。没复现自行退出 0。

```text
532 1103 进 NtOpenKeyEx [208a95048, 20219, 208a949f0, 0, 200000030, 38, 208a94a70, 200000000] 「Interface\{00000122-0000-0000-C000-000000000046}\ProxyStubClsid32」
532 1103 出 NtOpenKeyEx 0xc0000034
panicked at C:\Users\runneradmin\.cargo\registry\src\index.crates.io-1949cf8c6b5b557f\winit-0.30.13\src\platform_impl\windows\window.rs:1194:13:
assertion `left == right` failed
  left: -2147467262
 right: 0
window 30026 704 426 512 228 1 [#32770] Alacritty: Runtime Error
window 30022 26 26 1440 789 0 [Window Class]
1001 1803 出 NtUserCreateWindowEx 0x0
1004 1803 进 NtTerminateProcess [ffffffffffffffff, 65, 1, 1, 65, 7ff0001aa08a, 208a9ea88, 0]
aole exit 101
```

能定位到拖放接口缺代理。未在程序内直接截取 RegisterDragDrop 的返回值，也没有补代理试后续。见到 OPENGL32.dll 被打开，未见 conpty.dll 的文件调用或 OpenGL 版本被拒的证据。没改窗口、控制台或图形。**问真 Windows。** 请核对 droptarget.c 的代理 CLSID、登记和撤销结果，以及单独 CoMarshalInterface 是否成功，32、64 位是否一致。

## 4. Flameshot 15.0.0 留在后台，托盘图标没地方放

[Shell_NotifyIconW](https://learn.microsoft.com/en-us/windows/win32/api/shellapi/nf-shellapi-shell_notifyiconw) 要把图标交给任务栏。借来的 shell32/systray.c 先找 Shell_TrayWnd，找不到直接返回 FALSE 并置 E_FAIL，找到才打包发 WM_COPYDATA。Shell_NotifyIconGetRect 直接答 E_NOTIMPL。

测试程序是 bin/flameshot.exe。在临时的 trace 源码副本给 NtUserRegisterWindowMessage 和 NtUserFindWindowEx 多打印一个名字，未改返回值。登记 TaskbarCreated 成功，启动时连找五次任务栏都没找到，接着还登记了快捷键。Qt 的托盘消息窗口一直隐藏。另一次普通跟踪持续到第 16 秒还在处理消息，测试脚本主动送 quit 才退出 0。8、12、16 秒三次都如此，没复现没托盘就自行退出。不能把这个 0 当成启动失败。

```text
1814 1103 进 NtUserRegisterWindowMessage [208a9de70, fffc, 208a9de70, 7fba6b300000, 0, 208a9dff8, 2001e001c, 7ff005903470] 「TaskbarCreated」
1814 1103 出 NtUserRegisterWindowMessage 0xc013
1815 1103 进 NtUserFindWindowEx [0, 0, 208a9d2b0, 0, 0, 1, 200001a, 208a9d2d0] 「Shell_TrayWnd」
1815 1103 出 NtUserFindWindowEx 0x0
1815 1103 进 NtUserFindWindowEx [0, 0, 208a9d470, 0, 7ff000000000, 208a9da90, 200001a, 208a9d490] 「Shell_TrayWnd」
1815 1103 出 NtUserFindWindowEx 0x0
1816 1103 进 NtUserRegisterHotKey [0, 1, 0, 2c, 21dd611f0, 7ff003923be3, 21dd2fb10, 0]
1816 1103 出 NtUserRegisterHotKey 0x1
window 4002e 104 104 1440 789 0 [Qt693TrayIconMessageWindowClass] QTrayIconMessageWindow
15996 1103 进 NtUserPeekMessage [208a9b058, 0, 0, 0, 1, 0, 2edf65ae0, 40028]
ftr quit after 16
16232 1103 进 NtTerminateProcess [ffffffffffffffff, 0, 1, 1, 0, 7ff0001aa08a, 208aa21ae, 0]
ftr exit 0
```

[tray.c](../../tools/nt-answers/tray.c) 两种位数结果相同。窗口行依次是能否找到任务栏、消息号是否在登记区间、重复登记是否同号。操作行是 BOOL 和 GetLastError（调用前置 0xdddd，成功时只记录），位置行是 HRESULT 和矩形是否非空。

```text
答 Tray/窗口	0 1 1
答 Tray/先改	0 80004005
答 Tray/加	0 80004005
答 Tray/再加	0 80004005
答 Tray/版本	0 80004005
答 Tray/改	0 80004005
答 Tray/位置	80004001 0
答 Tray/删	0 80004005
答 Tray/再删	0 80004005
答 Tray/删后	80004001 0
END
```

**设计，未实现。**

1. 每个交互桌面有一个接消息的顶层 Shell_TrayWnd。base/shell/keainie-shell.c 已有这个类和 taskbar_proc，但没接图标的 WM_COPYDATA。开任务栏时复用它。关任务栏时由外壳提供隐藏接收窗口和同一套图标管理，避免两扇同名窗口。现有 progman.rs 的窗口只答查询，不能代收。
2. 按 [NOTIFYICONDATAW](https://learn.microsoft.com/en-us/windows/win32/api/shellapi/ns-shellapi-notifyicondataw) 和所借 systray.c 的传输格式接收，检查长度、复制图标和提示文字。以 GUID 或窗口和 uID 标识，分开处理 ADD、MODIFY、SETVERSION、DELETE。窗口或进程消失要清理。跨进程传输先核对 32、64 位 WM_COPYDATA，不能留发送方指针。按版本投递点击和菜单通知，取快照再放锁，锁外回调。按 [Shell_NotifyIconGetRect](https://learn.microsoft.com/en-us/windows/win32/api/shellapi/nf-shellapi-shell_notifyicongetrect) 让 shell32 从同一份布局查位置。
3. 按 [Taskbar Creation Notification](https://learn.microsoft.com/en-us/windows/win32/shell/taskbar#taskbar-creation-notification)，任务栏建好并能接收消息后广播 TaskbarCreated，让程序重登。复用现有注册消息跨进程按名字换号的路径。后台热键还缺真正投递，日志已提示 NtUserRegisterHotKey 的限制，托盘不能解决它。

**问真 Windows。** 请在有桌面和无任务栏的会话分别跑 tray.c。核对先改、重复加删、版本 4、删除前后矩形和失败错误码。可选 `tray.exe 60` 观察一分钟，记录左右键通知的四个低高字。如果期间任务栏自然重建，记录广播时能否找到窗口、旧图标位置、补登和重设版本的结果。题本身不重启外壳。

## 检查和限制

在 base 工作区离线跑 fmt、两种目标的 clippy（--all-targets -- -D warnings）。每组测试依次为 base-nt 的 wow、apc、thread，base-host 的 wow、suspend 和 queued_calls，后者在 aarch64 没有用例。先故意把现场偏移从 0x14 改成 0x10，单测报错后恢复再跑。

```text
    wow::tests::apc_points_to_the_narrow_context
test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 943 filtered out; finished in 0.00s
fmt x86_64 0
fmt aarch64 0
clippy-aarch64-ok
test result: ok. 43 passed; 0 failed; 0 ignored; 0 measured; 901 filtered out; finished in 0.05s
test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 513 filtered out; finished in 0.00s
test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
clippy-x86_64-ok
test result: ok. 43 passed; 0 failed; 0 ignored; 0 measured; 901 filtered out; finished in 0.05s
test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 565 filtered out; finished in 0.00s
test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.61s
patching file 'src/dxgi/dxgi_adapter.cpp'
patching file 'src/dxgi/dxgi_factory.cpp'
patching file 'src/d3d11/d3d11.cpp'
patch-ok
```

`git diff --check` 通过。0008 用 `git apply --check` 和 `patch -C -p1` 对给定的 0001～0007 之后的源码试应用。未改借来的源码和原运行时。首次 warp.c 测试等了 12 秒没输出，按记录的 PID 停掉，退出 143。上文采用随后自行跑完的结果。没跑整套仓库 CI。target-cx 原来 1.2G，检查后 1.5G。沙盒拒绝调优先级，nice 启动的命令本身继续执行。底座还报过跨进程放句柄被拒，Metal 缓存路径设置失败。没提权，没更换通路。不能从缓存警告推断设备列表为空的原因。

```text
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
info:  Failed to set Metal cache path, fallback to system default
```
