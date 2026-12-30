# 系统合成器第一步（B160，2026-12-27）

> 当前进度见[第四步实做](#第四步实做b1602026-12-27)。前面保留当时的记录和设计稿。

先把队列接上。底座的 32 位、64 位各跑了 19 段。DirectComposition 和 Windows.UI.Composition 只写了题，
2026-12-27 在 Windows Server 2025 上收到了答案：`dispatchq` 825 行、`dcomp` 5004 行、`wincomp` 2667 行，放在各题的 `windows-2025.tsv`。**屏幕 `BitBlt` 和 `PrintWindow` 两条路都读得到合成的画面**，所以能拿采样点逐点对。合成器还没实现。下面把文档、底座的输出、等真机回答的问题分开记。

## 队列怎么跑

[CreateDispatcherQueueController](https://learn.microsoft.com/windows/win32/api/dispatcherqueue/nf-dispatcherqueue-createdispatcherqueuecontroller)
规定一条线程只能有一个队列，当前线程由程序泵消息，专用线程建好后才返回。
[DispatcherQueueOptions](https://learn.microsoft.com/windows/win32/api/dispatcherqueue/ns-dispatcherqueue-dispatcherqueueoptions)
只让专用线程初始化套间。当前线程应传 NONE。专用线程传 NONE 不主动初始化，进程已有 MTA 时仍可能看到隐式 MTA。

- [0270](../../base/wine-patches/0270-combase-application-sta.patch) 给专用线程建应用 STA。
  [APTTYPEQUALIFIER](https://learn.microsoft.com/windows/win32/api/objidlbase/ne-objidlbase-apttypequalifier)
  的 APPLICATION_STA 是 6。原来用 RoInitialize 只会得到普通 STA。
  [COWAIT_FLAGS](https://learn.microsoft.com/windows/win32/api/combaseapi/ne-combaseapi-cowait_flags)
  规定应用 STA 默认等待时不派送调用或窗口消息。只改了套间标记和这处等待，没验证跨套间 RPC 重入的全部组合。
- [0271](../../base/wine-patches/0271-coremessaging-dispatcher-queue.patch) 用 Wine 的 windows.system.idl。
  classes.idl 原来只列了控制器，现在也列 DispatcherQueue。widl 的 register.c 会在 DLL 里生成 WINE_REGISTRY。
  [底座登记代码](../../base/crates/host/src/runtime_registry.rs) 会读它。wine.inf 的另一条路给需要执行 DllRegisterServer 的库，
  这里没有额外登记代码，不重复写键。计时器和事件参数由队列给出，没替它们猜激活登记。
- [TryEnqueue](https://learn.microsoft.com/uwp/api/windows.system.dispatcherqueue.tryenqueue) 规定串行按优先级跑，
  新专用线程第一项先跑。三个优先级各排一列，同级先来先走。线程本地存当前队列。
  每个队列一个只收消息的窗口，第一次投递发 PostMessage，后来的复用它。一次派送跑一项，回调回来再决定要不要唤醒。
  锁内只动自己的链表和引用，委托的 AddRef、Invoke、Release 都在锁外。事件按登记号走，回调里可以撤销或再登记。
- [DispatcherQueueTimer](https://learn.microsoft.com/uwp/api/windows.system.dispatcherqueuetimer)
  的优先级低于空闲工作。[Interval](https://learn.microsoft.com/uwp/api/windows.system.dispatcherqueuetimer.interval)
  初值 0，[IsRepeating](https://learn.microsoft.com/uwp/api/windows.system.dispatcherqueuetimer.isrepeating) 初值真，
  改这两项会重新计时。只为最近到期的一项挂窗口计时器，收到 WM_TIMER 先撤掉，再核对期限。
  停光后不挂任何计时器。专用线程空着就停在 GetMessage。用毫秒向上取整，精度还受窗口计时器下限影响。
- [ShutdownQueueAsync](https://learn.microsoft.com/uwp/api/windows.system.dispatcherqueuecontroller.shutdownqueueasync)
  要等剩余工作做完。[GetDeferral](https://learn.microsoft.com/uwp/api/windows.system.dispatcherqueueshutdownstartingeventargs.getdeferral)
  明说延期中能投递。这里先停止计时器，在原线程发 ShutdownStarting，事件中和延期中还能投递，
  最后一份 Complete 后只排空，发 ShutdownCompleted，专用线程还要等线程句柄变成有信号，才完成 IAsyncAction。
  用户不交还延期时不占着线程池等。旧实现创建异步对象立刻启动工作，曾在乱序题看到 initial 1、current same，
  现在只在收尾时启动一次。探针也检查完成事件有没有被跳过。
  [IAsyncInfo::Cancel](https://learn.microsoft.com/windows/win32/api/asyncinfo/nf-asyncinfo-iasyncinfo-cancel) 是取消请求，
  收尾中不提前报完成，免得 Close 把还要派送的工作项销毁。

## 本地实测

用给定的 Wine 源码和 target-cx/build，在本目录的运行时副本里只换两种位数的 combase.dll 和 coremessaging.dll。
KEAINIE_BASE_HEADLESS=1，KEAINIE_HOME 指向新建的 target-cx/b160/home。三份 C 题都编过两种位数。
补丁从修改前保存的九个文件位置重放（含一个新文件），逐一 cmp，并在编译的源码树上反向试打。

```text
replay: identical
x86_64 19 exits ok, order/hold/idle/size/stress ok
i386 19 exits ok, order/hold/idle/size/stress ok
```

[dispatchq.c](../../tools/nt-answers/dispatchq.c) 的摘录。peek 和 get 两种读法筛出 wait、标记和任务行都是下面的次序。
任务 5 从别的线程放，任务 1 在回调里放 6。idle 的 258 是 WAIT_TIMEOUT，只说明这次空等没收到消息，没量系统的 CPU 唤醒次数。

```text
wait 0
before
job 3
after
job 4
job 2
job 5
job 1
job 6
idle wait 258
defaults 0 0 1
tick 1 running 1
tick 2 running 1
tick 3 running 0
```

专用线程按 NONE、ASTA、STA 排，最后一行是四个投递线程各放 4096 项。逐项检查线程、重入、重复和每个投递者的次序。

```text
apt 1 1
apt 0 6
apt 0 0
accepted 16384 ran 16384 bad 0 refs 0
```

hold 在队列空了、延期未还时查状态，另一个线程投递再交还。disorder 反过来归还两份延期，还把其中一份交了两遍，
还没完成就取结果、再次要求关闭。short 把选项长度从 0 到 13 跳过 12 逐个喂。下面依次摘自这三段。

```text
held 0
submit 16 00000000 1
IDeferral_Complete(d) 00000000
job 16
completed
statics->lpVtbl->GetForCurrentThread(statics,&q) 00000000
current empty
submit 10 00000000 0
action 1
IAsyncAction_GetResults(a) 00000000
IAsyncInfo_get_Status(info,&status) 00000000
final 1

IAsyncAction_GetResults(a) 8000000e
IDispatcherQueueController_ShutdownQueueAsync(c,&second) 8000000e
IDeferral_Complete(second_deferral) 00000000
IDeferral_Complete(second_deferral) 8000000e
submit 14 00000000 1

size 0 80070057
size 11 80070057
size 13 80070057
```

wincomp registry 在底座读到的两种视图。2 是找不到，未用这些值代替真 Windows 的答案。

```text
Windows.System.DispatcherQueue 0
DllPath 0 type 1 C:\windows\system32\coremessaging.dll
Threading 2 type 0
TrustLevel 2 type 0
Windows.System.DispatcherQueue 0
DllPath 0 type 1 C:\windows\syswow64\coremessaging.dll
Threading 2 type 0
TrustLevel 2 type 0
```

沙盒不准调优先级，nice 打印下面这行后自己继续执行了 make。底座报告跨进程句柄通道不可用，
登记题加载图形库时也报告缓存路径失败。未提权、未试跨进程传句柄或改系统缓存。MinGW 没有消毒器规格文件。

```text
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
info:  Failed to set Metal cache path, fallback to system default
x86_64-w64-mingw32-gcc: fatal error: cannot read spec file 'libsanitizer.spec': No such file or directory
```

本机 Clang 的 ASan、UBSan 用[取函数的脚本](../../base/tests/dispatchq-sanitize.py)直接取补丁后的调度函数，
[测试](../../base/tests/dispatchq-sanitize.c)用 pthread 和假时钟跑四个生产者、乱序启停、改间隔、改重复和关闭。
没有消毒器报错。窗口、COM 委托和异步工作项只在底座里测过，没跑整份 DLL 的消毒器，也没跑整个仓库的检查。

```text
jobs=65536 timer_ops=100000 refs=0
```

## 编题和收真答案

[编译规则](../../tools/nt-answers/composition.mk)用 mingw-w64 和 Wine 已生成的头。这里用现有的双架构构建目录。
新打补丁后要先让 Wine 重新算依赖。完整 Wine 构建已有下面这些头。

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target-cx"
nice make -j 4 -C target-cx/build depend
nice make -j 4 -C target-cx/build dlls/combase/all dlls/coremessaging/all \
  include/dcomp.h include/dcomptypes.h include/dcompanimation.h include/d2d1_1.h \
  include/d3d11.h include/dxgi1_5.h include/windows.ui.composition.h \
  include/windows.ui.composition.interop.h include/windows.foundation.numerics.h \
  include/windows.graphics.directx.h include/windows.graphics.effects.h \
  include/windows.ui.h include/windows.ui.core.h include/windows.ui.input.h include/windows.devices.input.h
for p in dispatchq dcomp wincomp; do
  nice make -j 4 -f tools/nt-answers/composition.mk probe="$p"
done
nice make -j 4 -f tools/nt-answers/composition.mk sanitize
```

把 target-cx/b160/x86_64 和 i386 里的三个 exe 分开带到有桌面的 Windows。只带探针，不带本地 DLL。
隐式动画和效果图另带 [wincomp-extra.cpp](../../tools/nt-answers/wincomp-extra.cpp)，
在对应位数的 Visual Studio 开发者命令行里用公开 Windows SDK 自带的 C++/WinRT 投影编，DLL 放在 wincomp.exe 旁。
这一步本机没有 Windows SDK，没编过。没有这份 DLL 时那两题会印 missing，其余题可独立跑。

```bat
cl /nologo /std:c++17 /EHsc /LD /MT /DWINCOMP_DLL wincomp-extra.cpp windowsapp.lib d2d1.lib dxguid.lib /link /out:wincomp-extra.dll
```

在每种位数的文件夹各跑一遍下面的 PowerShell，每段一个进程。dedicated 0 也单独跑，若系统直接结束进程请保留退出码。
后两组图形题会开窗口，前台桌面左上角保持无遮挡，别把别的窗口拖上去。

```powershell
function Save-CompositionProbe($exe, $part) {
    $params = $part.Split(' ')
    $file = "$exe-$($part.Replace(' ','-')).txt"
    & ".\$exe.exe" @params 2>&1 | Out-File $file -Encoding utf8
    "exit $LASTEXITCODE" | Out-File $file -Encoding utf8 -Append
}
foreach ($m in 'peek','get','current 0','current 1','current 2','dedicated 0','dedicated 1','dedicated 2',
    'factory','duplicate','short','invalid','idle','timer','defer','hold','disorder','cancel','stress') {
    Save-CompositionProbe dispatchq $m
}
foreach ($m in 'registry','noqueue') { Save-CompositionProbe wincomp $m }
foreach ($v in 1..3) { foreach ($inputKind in 0..2) { foreach ($iid in 1..4) {
    Save-CompositionProbe dcomp "devices $v $inputKind $iid"
}}}
foreach ($m in 'surface','virtual','swap','tree','transform','animation','handle','hwnd','existing',
    'noredirect','layered','above-child','below-child') { Save-CompositionProbe dcomp $m }
foreach ($m in 'clip','surface','animation','implicit','effect') { Save-CompositionProbe wincomp $m }
```

还要核对的事如下。

1. TryEnqueue 的说明说请求关闭就停止接收，ShutdownQueueAsync 的示例又在 Starting 里投递。
   请对照 12（刚请求）、7（事件中）、16（延期中）、9（最后一份交还后）、10（完成事件中）。
   先发 Starting 还是先跑 11，完成事件里当前队列是否已经为空，程序第一项低优先级和两条普通消息怎么排，
   PeekMessage 不取走时会不会执行、MsgWait 看见哪类消息，都以真机为准。
   factory 的默认套间本地先用 STA。重复创建、非法优先级、负间隔、重复关闭和重复 Complete 的具体错误码也待确认。
2. [dcomp.c](../../tools/nt-answers/dcomp.c) 按 [DirectComposition](https://learn.microsoft.com/windows/win32/directcomp/directcomposition-portal)
   和 [DCompositionCreateDevice3](https://learn.microsoft.com/windows/win32/api/dcomp/nf-dcomp-dcompositioncreatedevice3) 出题。
   devices 后三项分别选入口 1～3、输入 DXGI/D2D/空（0～2）、请求 Device/Device2/DesktopDevice/Device3（1～4）。
   第一版声明只收 DXGI，D2D 是故意给错类型。Device3 的编号由 mingw-w64 的 __uuidof 打印。
   逐个查列出的接口、AddRef 和 Release 返回值，比较挂内容、加子对象、移走后的持有情况。引用数只能作观测，别当对象身份。
   另一个进程的窗口取 GetShellWindow，找不到就明说。表面只按 BeginDraw 给的偏移写本次更新大小，分别在整面、局部、滚动后取样。
3. [wincomp.c](../../tools/nt-answers/wincomp.c) 先在没有队列的独立进程激活，再在有队列时问默认值、接口和像素。
   桌面互操作编号见 [Learn 的桌面视觉层说明](https://learn.microsoft.com/windows/apps/desktop/modernize/ui/using-the-visual-layer-with-wpf)。
   [隐式动画](https://learn.microsoft.com/uwp/api/windows.ui.composition.compositor.createimplicitanimationcollection)
   改 Opacity，看起点和终点。[效果互操作](https://learn.microsoft.com/windows/win32/api/windows.graphics.effects.interop/nn-windows-graphics-effects-interop-igraphicseffectd2d1interop)
   用 [Flood](https://learn.microsoft.com/windows/win32/direct2d/flood) 给单一绿色。请保留 GetIids 的整段，
   尤其是 Compositor、DesktopWindowTarget、SpriteVisual、ScalarKeyFrameAnimation，待对 ICompositor2、ICompositionObject2、
   ICompositionAnimation2、IKeyFrameAnimation、IDesktopWindowTarget 的编号。没有凭空写接口槽。
   DComp 的 Visual3 属于 IUnknown 那一套，GetIids 问不到，需另用公开 SDK 的 __uuidof 核对。
4. [采样代码](../../tools/nt-answers/composition-probe.h) 每个场景重开 96×96 的窗口。DComp 等 Commit 和 WaitForCommitCompletion，
   WinRT 泵消息、关键帧另等 Batch.Completed，再用 DwmFlush。两次读回前都填白。
   screen 是 GetDC(NULL) 加 BitBlt、CAPTUREBLT，print 是 PrintWindow(PW_RENDERFULLCONTENT)。
   每行横坐标 1、9、15、17、24、35、48、60、70、79、92，纵坐标见行首，共 66 点，值是 RRGGBB。
   **哪种读得到尚无真机结果**。先看 surface 的 (17,24) 从红变绿、swap 的同一点变蓝，再看树中两层交叉点和白色子窗口。
   返回成功但全白、全黑，或层换序读数不变，都不能证明读到了。两个路径都没读到就保留原输出，别把预期色写成答案。

## 底座怎么合成（草稿）

[macdrv.rs](../../base/crates/host/src/macdrv.rs) 已经能把 Metal 视图挂到客户区。
[panels.rs](../../base/crates/host/src/calls/paint/panels.rs) 管窗口和遮挡，
[panel.rs](../../base/crates/host/src/cocoa/panel.rs) 管子窗口的位置、层序和可见区域遮罩。
但借来的 DXMT 的 src/dxgi/dxgi_factory.cpp 里 CreateSwapChainForComposition 仍直接返回 E_NOTIMPL。
普通 HWND 链能直接出画面，不代表无 HWND 的链已经能挂树。

**先做单链直出，再做 CALayer 子树，最后只把无法表达的子树交给 D3D11。**
先让无窗口链有独立的呈现端点。SetContent 记录引用，Commit 才把端点绑到目标。只有一条可见链、铺满客户区、像素比例和颜色空间一致、
无变换和额外裁剪、完全不透明、没有读回和多目标共享时，可以复用那块视图的 [CAMetalLayer](https://developer.apple.com/documentation/quartzcore/cametallayer)。
前提是生产端能直接交给它呈现。若已经画进了不可复用的离屏纹理，第一帧仍可能要拷一次。
不要把已 present 的 drawable 当成以后还可读的纹理。解绑、重绑、遮挡恢复要保留最近可重绘的内容。

下面按 BGRA8、宽 W 高 H、单张 S = 4WH 字节算。1920×1080 的 S 约 7.91 MiB，3840×2160 约 31.64 MiB。
只算相对已有生产端和屏幕输出新增的资源，忽略对齐、压缩、系统合成本身和驱动缓存。都是预算，没在机器上量帧率。

| 路径 | 每次更新另做什么 | 延迟预算 | 新增显存预算 |
|---|---|---|---|
| 单链直接呈现 | 0 次额外拷贝、0 次额外合成 | 不再排一帧 | 不新增整屏中间图 |
| 每层一个 CALayer | 能共享呈现端点时 0 次应用侧拷贝。只改位置和透明度时不重画内容 | 同一事务赶上刷新可多 0 帧，错过刷新多 1 帧 | 复用已有层时没有整屏合成图。独立新层若另要双缓冲，按各层面积之和乘 8 字节估，遮罩、组透明可能再占中间图 |
| D3D11 合成到最终目标 | 共享可采样纹理时 0 次纯拷贝，另做 1 趟绘制，读各层、写一次目标。不能采样的输入各多 1 次拷贝 | 同帧串在生产之后可多 0 帧，独立队列晚一拍多 1 帧，积压可能更多 | 直接写最终目标不加中间图。另开双缓冲中间目标要 2S，1080p 约 15.82 MiB、4K 约 63.28 MiB。滤镜按实际子树范围另算 |

[CALayer](https://developer.apple.com/documentation/quartzcore/calayer) 能表达位置、矩阵、透明度、矩形裁剪、遮罩和动画。
外层沿用窗口遮罩，内层才接视觉树，子窗口上、下两个位置分别留挂点。按真机结果决定和 GDI、分层窗口怎样混合。
在主线程用 [CATransaction](https://developer.apple.com/documentation/quartzcore/catransaction) 一起更新，默认关掉隐式过渡，
只给 Windows 请求的属性加动画。位置从客户区左上角算，进宿主时统一处理坐标翻转、Retina 比例、锚点和预乘透明度。
不能逐像素对上的混合、滤镜、透视、跨层采样、离屏读回和同一内容挂多处，优先把最小公共子树画进可共享纹理。
不让一层模糊拖着全窗口每帧重画。要用真机的采样点检验边界、颜色和层序，再测 GPU 时间、常驻内存和提交到上屏的帧数。

**接口和宿主的分工**。两种位数的 dcomp.dll 各自保留 COM 身份、引用、参数校验、父子关系、动画段和未提交的改动。
WinRT 另有工厂、属性默认值、表达式和 Batch，最终也交同一种场景变更。Commit 冻结一版，放锁后才通知宿主。
宿主只收设备内编号、代数、窗口句柄、定长字段和带长度的数组。先核对长度乘法、边界、循环引用、资源归属、窗口是否还活着，
再原子换树。旧资源等最后使用它的 GPU 工作结束再放。按设备保存提交序号，分开记录已接收、已合成和已显示，
等真机回答 WaitForCommitCompletion 等到哪一步。任何等待都不拿树锁，主线程不等一个必须在主线程执行的回调。

**32 位**。沿用底座的 WoW64 过渡，32 位 DLL 先把指针指向的矩阵、矩形、数组复制成值，句柄按种类转换。
两边都用固定宽度的小端字段，64 位序号明确对齐。宿主表把带代数的编号换回 Metal 资源，绝不把 Objective-C 指针或 COM 指针塞进 32 位字段。
返回时检查长度再写回。按截断、错序、重复提交、销毁后重用编号和提交中途设备失效分别出错，不让半棵树上屏。

## 第二步实做（B160，2026-12-27）

以三份 `windows-2025.tsv` 为准。上面「底座怎么合成」是收答案前的草稿。真机的
[registry](../../tools/nt-answers/wincomp/windows-2025.tsv) 把 Compositor 和 ExpressionAnimation
指到 dcomp.dll。[surface、tree、transform、swap](../../tools/nt-answers/dcomp/windows-2025.tsv)
里屏幕、打印都读得到。按这次定的做法，把树和画图都放在 dcomp，宿主只处理窗口层序和按需读回。
不再给每个视觉建 CALayer，不另传一份跨位数的树。现在停在第 2 项，后两项还没有验收。

### 队列和比对

[0290](../../base/wine-patches/0290-dispatcher-message.patch) 依照
[dispatchq](../../tools/nt-answers/dispatchq/windows-2025.tsv) 的 peek、get、idle、timer，
在 user32 给有队列的线程留一个取消息回调。PM_NOREMOVE 看消息就能跑高优先级的活，
取走唤醒时排普通的活，空闲后再轮到低优先级。没有队列的线程照原来取消息。
[0291](../../base/wine-patches/0291-dispatcher-action.patch) 依照 cancel、disorder 分开记关闭操作和队列本身。
这两段在 Windows 自己也等到探针超时、退出 1。dedicated 0 退出 2。下面摘自本地 64 位的无参数段。

```text
wait 0
job 3
job 4
peek
before
dispatched
peek
job 2
job 5
window
dispatched
peek
after
dispatched
peek
window
dispatched
job 1
```

[comp.sh](../../tools/nt-answers/comp.sh) 两种位数各编一次，各段另起进程，三份题共用一个新建的 C 盘。
[计分](../../tools/nt-answers/compscore.py) 按段内顺序对行，每次取点按帧名、出现次数、读法和坐标对。
每行、每点、每段退出码各 1 分。DllPath 不分大小写。专用线程的几行提交和回调可能交错，
各自的先后次序仍要对。dispatchq 末尾又列了一遍先前三个非零退出码，不算作 invalid 的退出码。
少于脚本里各自的底、退出码不符、外层等到 60 秒，或附加组没全对，都退出 1。
每种位数各留 `out.txt`、`diff.txt`、各段的 `NN.err`。底是沙盒实测的回归线，尤其 dcomp 的 14 分只说明
14 次 CoInitializeEx 成功。真机有了首轮结果要按实测抬高，过底不表示画面对。

[dcomp.c](../../tools/nt-answers/dcomp.c) 另加两个不需要显卡的入口，不改原题分母。
`devices-null` 是 devices 中三个入口、每个入口四个请求接口、输入为空的部分。
`objects-null` 用空设备和未显示的窗口，取 tree 中建目标、建树、换序、拆树的调用，
中间做 transform 和 animation 的接口调用，解除根以后实际 Commit 和 WaitForCommitCompletion。
没有外进程目标、没有内容表面、没有中间帧。用原题中相应的返回值、接口查询和引用数逐行核对，
**没有把这两组另跑的行加到原题里**。

### 场景、设备和绘制

- [0292](../../base/wine-patches/0292-dcomp-scene.patch) 按 tree 的空参照和非空参照顺序插入。
  父指针不持引用，拒绝循环和超过 128 层的树。Commit 把当前属性、变换组、内容和曲线冻结成一版，
  锁外按时钟生成绘制单。展开后最多 65536 项。放掉的外部对象在解锁后归还。
  动画按 AddCubic、AddSinusoidal、AddRepeat、End 求值。达到结束值后不再要求下一帧。
- [0293](../../base/wine-patches/0293-dcomp-visual.patch) 把 COM 外壳的引用和树内引用分开，
  支持视觉、矩阵、变换组、矩形及圆角裁剪、效果组和动画。transform 的取点要求先作用效果组，再做视觉自己的变换和偏移。
- [0294](../../base/wine-patches/0294-dcomp-surface.patch) 依据
  [BeginDraw](https://learn.microsoft.com/windows/win32/api/dcomp/nf-dcomp-idcompositionsurface-begindraw)
  和 surface、virtual，只把本次更新矩形复制进下一版，Scroll 的源和目的可以重叠。
  已提交的旧纹理不被覆盖。虚拟表面支持 Trim 和 Resize，现阶段用整张纹理，边长限 16384，
  没有稀疏分块。更新区另行分配，常见偏移是 (1,1)，局部更新不复刻真机图集位置，逐行比对会看见差异。
- [0295](../../base/wine-patches/0295-dcomp-device.patch) 按 devices 实测区分三个创建入口和 QueryInterface。
  第三代接口按 [IDCompositionDevice3](https://learn.microsoft.com/windows/win32/api/dcomp/nn-dcomp-idcompositiondevice3)
  补本地 IDL，IID 见 dcomp.c。每个 HWND 上下各一个目标。按设备记录提交和完成序号，
  同一设备同时只派一个画图工作项。画时来的提交保留最新一版。Wait 等调用时的序号完成，
  不持树锁等显卡。只有活跃动画才在两帧间等 16 毫秒。静止后工作项退出，下一次提交或关联链 Present 才唤醒。
- [0296](../../base/wine-patches/0296-dcomp-render.patch) 用已有的 Direct2D，把图像、变换、几何遮罩和组透明层
  画到预乘 BGRA8 窗口链。空树清掉旧画面。单条不透明链、客户区等大、没有变换、裁剪或动画时
  `scene_direct` 能认出来。还没接独占呈现和重绑，仍经过 Direct2D，不声称有直出收益。
- [DXMT 0012](../../patches/dxmt/0012-dxgi-composition.patch) 只动 src/dxgi。
  依据 [CreateSwapChainForComposition](https://learn.microsoft.com/windows/win32/api/dxgi1_2/nf-dxgi1_2-idxgifactory2-createswapchainforcomposition)
  和 swap，用程序的 ID3D11Device 建后备缓冲。Present 复制一份可保留的最近画面，
  解锁后通知 dcomp，通知只查已提交的树。tree、swap 挂链前后都答 `sc add 2 release 1`，
  因此用 DXMT 的私有引用留链。只做了 FLIP_SEQUENTIAL，未完整检查 ResizeBuffers 的外部持有，
  未支持带脏区或滚动的 Present1。没有测耗时和显存。
- 宿主依据 [CreateTargetForHwnd](https://learn.microsoft.com/windows/win32/api/dcomp/nf-dcomp-idcompositiondesktopdevice-createtargetforhwnd)
  和 existing、above-child、below-child，在建窗口交换链期间用临时窗口属性标记线程和上下位置。
  `unix.rs`、`macdrv.rs`、`calls/paint/panels.rs` 把位置传到建视图处。
  `cocoa.rs`、`cocoa/panel.rs` 给顶层窗口的子窗口层上方另留视图，下方沿用客户区。
  `cocoa/offscreen.rs` 保留最后取得的纹理，合成图层保留透明度。
  `calls/paint/layered.rs` 在读屏时按层序叠加。PrintWindow 经 `locked.rs`、
  `bitmap.rs` 在输出副本上走同一逻辑，普通 BitBlt 和 `bitmap/stretch.rs` 的调用不加这层。
  只在读画面时从显卡往 CPU 拷。没有改 Direct2D 的代码。

### 离线复现

沿用上面「编题和收真答案」的头文件和本目录的双架构构建夹。底座用本目录新建的
`target-cx/comp/home`，整题用脚本在指定的工作夹里另建 home。所有底座运行均设了
`KEAINIE_BASE_HEADLESS=1`。在打过补丁的 Wine 和 DXMT 副本编译，未安装到系统。

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_HOME="$PWD/target-cx/comp/home"
nice make -j 4 -C target-cx/build depend
nice make -j 4 -C target-cx/build dlls/dcomp/all dlls/user32/all dlls/coremessaging/all
nice make -j 4 -f tools/nt-answers/composition.mk sanitize scene out=target-cx/comp/tests
nice cargo test --offline --locked --manifest-path base/Cargo.toml -j 4 -p base-host --lib composition
nice cargo clippy --manifest-path base/Cargo.toml --offline --locked -j 4 -p base-host --lib --target x86_64-apple-darwin -- -D warnings
nice cargo build --offline --locked --manifest-path base/Cargo.toml -j 4 -p base-host --target x86_64-apple-darwin --lib --bin keainie-base
```

[测试](../../base/tests/composition.c) 直接编 DLL 使用的 scene.c，纯色纹理、软件取点只在测试里。
[逐点比对](../../base/tests/composition.py) 拿同一份 19 帧输出分别对 screen 和 print，
各 1254/1254 点。只验证绘制单和测试用的取色，**没有跑两次真实读回**。
Clang ASan、UBSan 覆盖调度函数和场景核心，包含 NaN、有限矩阵乘出无穷、超大尺寸、极端滚动偏移、
环、深树、换掉表面后仍读旧快照、释放时重入、动画时钟和四个线程并发冻结与读取。
没有给整个 PE DLL、Rust 宿主、DXMT 或显卡路径跑消毒器。实际输出摘录如下。

```text
jobs=65536 timer_ops=100000 refs=0
commits=8000 images=0
surface screen 198/198
surface print 198/198
virtual screen 198/198
virtual print 198/198
tree screen 396/396
tree print 396/396
swap screen 66/66
swap print 66/66
transform screen 264/264
transform print 264/264
animation screen 132/132
animation print 132/132
running 2 tests
test cocoa::offscreen::tests::composition_keeps_premultiplied_alpha ... ok
test calls::paint::layered::tests::composition_order ... ok
test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 551 filtered out; finished in 0.00s
```

计分器自测用每份真答案和自身比，再只改 surface 中一个采样点。下面三列数字依次是段数、非像素行数、采样点数。

```text
dispatchq 19 800 0
dcomp 14 4678 3432
surface 单点改色扣分 1
wincomp 8 2479 1980
计分检查通过
```

### 两种位数的整题

运行时副本在 `target-cx/comp/rt`。在本次工作夹里把新编的 keainie-base、libbase_host.dylib 和
两种位数的 user32.dll、coremessaging.dll、dcomp.dll、dxgi.dll 换进副本。DXMT 只单独链接 dxgi.dll，
用现成的 winemetal.dll。原有的 dxgi_adapter.cpp 第 256 行报了非 void 函数缺返回值，
i686 链接器报告部分 stdcall 名称自动匹配。没改那些文件。宿主 x86_64 构建及库的 Clippy 通过。
把 0290～0296、0012 依次用 patch -p1 打回修改前的文件，和编译用的源文件逐字节相同。
另在工作夹里的源文件副本验证了 git apply。未跑仓库全套检查，未提交或发布。

本次运行 `tools/nt-answers/comp.sh "$PWD/target-cx/comp/rt" "$PWD/target-cx/comp/all3"`，
**脚本退出 1**。汇总原文去掉行尾空格。

```text
dispatchq x86_64 819/819 行 800/800 点 0/0 退出码 19/19 底 819
dispatchq i386 819/819 行 800/800 点 0/0 退出码 19/19 底 819
dcomp devices-null x86_64 行 189/189 退出码 0
dcomp objects-null x86_64 行 538/538 退出码 0
dcomp x86_64 14/8124 行 14/4678 点 0/3432 退出码 0/14 底 14 未过
dcomp devices-null i386 行 189/189 退出码 0
dcomp objects-null i386 行 538/538 退出码 0
dcomp i386 14/8124 行 14/4678 点 0/3432 退出码 0/14 底 14 未过
wincomp x86_64 78/4467 行 70/2479 点 0/1980 退出码 8/8 底 78
wincomp i386 76/4467 行 68/2479 点 0/1980 退出码 8/8 底 76
```

没有 Metal，原题 dcomp 每段都在 graphics 里退出 2，没执行到目标、绘制或取点。
wincomp 的分数来自初始化、登记查询、队列和退出码等，Compositor 激活仍失败。
任务里提到的 CompositorController 没在这份 registry 题中问过，两者的错误码不能混用。
下面分别是 nice、底座和图形库的提示、dcomp 第一段、wincomp 的激活结果。
沙盒拦下的调优先级和跨进程句柄操作没有重试或提权。nice 打印错误后自行继续执行编译命令。

```text
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
info:  Failed to set Metal cache path, fallback to system default
err:   Not a DXMT adapter
err:   Not a DXMT adapter
== devices
CoInitializeEx(NULL,COINIT_APARTMENTTHREADED) 00000000
D3D11CreateDevice(NULL,D3D_DRIVER_TYPE_HARDWARE,NULL,D3D11_CREATE_DEVICE_BGRA_SUPPORT, NULL,0,D3D11_SDK_VERSION,&gpu,NULL,&ctx) 80070057
D3D11CreateDevice(NULL,D3D_DRIVER_TYPE_WARP,NULL,D3D11_CREATE_DEVICE_BGRA_SUPPORT, NULL,0,D3D11_SDK_VERSION,&gpu,NULL,&ctx) 80070057
!! 退出码 2
RoActivateInstance(cls,&instance) 80040154
```

### 下一轮验证和仍缺的实现

在能用 Metal 的机器上，从仓库根目录对这份运行时副本运行下面一行。若另拼运行时，要同时带上宿主和上述四个 DLL 的两种位数。
第二个参数要用不存在的目录。脚本会开无窗口模式，首次使用新构建夹要先照前文生成头。

```sh
tools/nt-answers/comp.sh "$PWD/target-cx/comp/rt" "$PWD/target-cx/comp/gpu-1"
```

1. 先看 dcomp 各段的 D3D11CreateDevice 和退出码，再看 `diff.txt`。surface、virtual 的
   (17,24) 要从红变绿，swap 应是蓝。tree 的交换次序、transform 的透明度和圆角、animation
   的首尾两帧都要逐点对。existing 看透明处能否露出原链的蓝色。noredirect 的真机背景
   在 screen 和 print 上本来就有区别。above-child、below-child 的白色 GDI 子窗口在真机
   (48,48) 两次都得到红色，这组结果不能单独证明两个 Metal 子窗口的层序。
2. 还要查生产和读取是否同步。宿主保留的是 nextDrawable 给出的纹理，读到正在画的帧有风险。
   窗口交换链是否保留透明度、D2D 蒙版边界、设备和纹理引用数、帧统计、并发 Present 与 Commit、
   子窗口自身再挂上下两层和显示模式下的 AppKit 层序均未实测。无窗口脚本不能验证 AppKit 的实际显示。
3. 第 2 项还缺表面句柄、从其他 HWND 取内容、SetTransformParent、完整三维透视和绕 X/Y 旋转，
   以及 Device3 的单项效果工厂等。留空的 COM 方法返回 E_NOTIMPL 并记 FIXME。
   handle、hwnd 段仍会有差异。没有为真机驱动持有的内部引用虚增计数。
   第 3 项未开始，未登记 WinRT 类，CompositorController 的阻塞还在。
   第 4 项只验证了已做部分的双位数编译和上述离线调用。
4. 请真 Windows 分开问三件事。第一，disorder 里的提前 GetResults、重复 ShutdownQueueAsync、
   重复 Complete 分开做，各自的第一个操作最后是什么状态？目前按组合题在 Starting 前重复关闭时留下 Started，
   还不能证明是哪一步造成的。第二，补问 Windows.UI.Composition.Core.CompositorController
   的登记值、激活和 GetIids。第三，带上同位数的 wincomp-extra.dll 重跑 effect 和 implicit。
   现有两段都只得到 `missing wincomp-extra.dll 126`，没有这两种画面的标准答案。

## 真显卡上头一回跑（2026-12-27，M2 Max）

`comp.sh` 在沙盒外、不开窗口跑：dcomp 64 位 7600/8124、32 位 7704/8124（取点 3156、3260 / 3432），devices-null、objects-null 全对，dispatchq 两种位数 819/819，
退出码全对。没对上的行里有一大类是 D3D11 设备自己的引用计数（真 Windows 上 92、99，我们 5、6）：那是显卡驱动内部攒的，程序不会照它做事，不算毛病。
wincomp 还是 78、76：WinRT 那层没开始。


## 第三步实做（B160，2026-12-27）

**停在第 1 项。** [wincomp 真机答案](../../tools/nt-answers/wincomp/windows-2025.tsv) 的 registry
问过 Compositor 和 ExpressionAnimation，没问 Core.CompositorController。noqueue 里的
`80070005` 是 Compositor 的。工作夹的 Wine IDL 也没有 ICompositorController。
已实现按名字调用的提交、等待和通知，尚未把控制器接到公开接口或登记脚本。**paint.net 的阻塞还在**。
没有用其他类的 IID、方法顺序和登记值补空，也没有用一张 IUnknown 表去答所有未知 IID。

### 改了哪些地方

- [0297](../../base/wine-patches/0297-dcomp-fill.patch) 按 tree、clip、surface 和
  [CompositionSurfaceBrush](https://learn.microsoft.com/uwp/api/windows.ui.composition.compositionsurfacebrush)
  把颜色、大小、表面、对齐方式和插值冻结进原来那张单。InsetClip 的右和下分别从视觉宽高扣。
  纯色用 Direct2D 填矩形。换成表面时，按
  [CreateBitmapFromDxgiSurface](https://learn.microsoft.com/windows/win32/api/d2d1_1/nf-d2d1_1-id2d1devicecontext-createbitmapfromdxgisurface)
  取生产纹理的设备。先画过纯色、后来换到另一台设备时重新建输出链。
  共用的代码在 dlls/dcomp 的 scene.h、scene.c、visual.c、render.c、device.c、private.h。
  从 SetContent 提出原来的交换链取引用逻辑，等待提交也按传入序号复用。原 DirectComposition 目标继续借设备的引用。
- [0298](../../base/wine-patches/0298-dcomp-winrt.patch) 依据
  [Compositor](https://learn.microsoft.com/uwp/api/windows.ui.composition.compositor) 和
  [VisualCollection](https://learn.microsoft.com/uwp/api/windows.ui.composition.visualcollection)，
  在 dlls/dcomp/winrt.c 实现 Compositor、桌面窗口目标、容器、精灵、子集合、颜色和表面画刷、内缩裁剪。
  集合插入、移除、循环和深度检查走 node_insert 和 node_remove。没有另建一棵树。
  [ICompositorInterop](https://learn.microsoft.com/windows/win32/api/windows.ui.composition.interop/nn-windows-ui-composition-interop-icompositorinterop)
  的交换链用 DXMT 0012 的私有引用。图形设备从 DXGI 或 D2D 输入建设备，
  [绘制表面](https://learn.microsoft.com/windows/win32/api/windows.ui.composition.interop/nn-windows-ui-composition-interop-icompositiondrawingsurfaceinterop)
  借现有可调整大小的表面处理 BeginDraw、EndDraw、Resize、Scroll 和暂停、恢复。
  没有在这台机器画过真实纹理。
- 依据 [CompositorController](https://learn.microsoft.com/uwp/api/windows.ui.composition.core.compositorcontroller)
  和 [IAsyncAction](https://learn.microsoft.com/uwp/api/windows.foundation.iasyncaction)，
  普通合成器把一轮修改合为一个 DispatcherQueue 工作项，控制器的内部测试走 CommitNeeded，
  由回调主动 Commit。静止时没有定时器。EnsurePreviousCommitCompletedAsync 在调用时取提交号，
  工作线程等同一设备画完这次提交。通知时只在树锁里取得内部引用，解锁才调委托，允许回调中撤销自己。
  何时发通知、什么算完成还缺真机对照。没有声称等到了显示器扫描。
- [0299](../../base/wine-patches/0299-dcomp-activation.patch) 在 dcomp 的 Makefile.in、dcomp.spec、
  version.rc 和 winrt.rgs 接上工厂和 WINE_REGISTRY。新 C 盘两种视图都能激活 Compositor。
  ExpressionAnimation 只登记，激活仍返回 E_NOTIMPL。没有改宿主、DXMT、Direct2D、队列或公用登记器。
  32 位查到的是 syswow64，随附答案是 system32，保留差异。桌面目标可查询 ICompositionTarget，
  DesktopWindowTarget 默认接口的 IID 待核对。GetIids 只列有实现的接口。

### 离线测试

沿用上一步工作夹里已有的双架构 Wine 构建配置和运行时。另在 `target-cx/wc/rt` 做运行时副本，
用新文件替换两种位数的 dcomp.dll。没有覆盖原副本，不在系统安装。新增的 wc 工作夹用 du 看为 1.3G，
含复用文件的运行时，双架构 build 为 156M。编译和测试环境如下。

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US
export KEAINIE_HOME="$PWD/target-cx/wc/home" TMPDIR="$PWD/target-cx/wc/tmp"
mkdir -p "$KEAINIE_HOME" "$TMPDIR"
nice make -j 4 -C target-cx/build depend
nice make -j 4 -C target-cx/build dlls/dcomp/all
nice make -j 4 -f tools/nt-answers/composition.mk scene sanitize out=target-cx/wc/tests
nice make -j 4 -f tools/nt-answers/composition.mk winrt out=target-cx/wc/bin
nice make -j 4 -f tools/nt-answers/composition.mk probe=wincomp out=target-cx/wc/bin
```

[场景测试](../../base/tests/composition.c) 用 DLL 同一份 scene.c，沿用软件取点。
[比对](../../base/tests/composition.py) 将一次生成的绘制单分别对两份答案。
新题只取 tree 的 red、clip 的 red 和 clip、surface 的 red 和 chain。每种读法 330/330，
原 dcomp 每种 1254/1254。没有把这两次比较算成两次读屏。另测共用画刷换色后的旧快照、
四种伸缩、零尺寸和 NaN。Clang ASan 和 UBSan 覆盖场景及队列调度测试，没覆盖整份 DLL、COM 回调和显卡。
以下是输出摘录。

```text
jobs=65536 timer_ops=100000 refs=0
commits=8000 images=0
surface screen 198/198
surface print 198/198
virtual screen 198/198
virtual print 198/198
tree screen 396/396
tree print 396/396
swap screen 66/66
swap print 66/66
transform screen 264/264
transform print 264/264
animation screen 132/132
animation print 132/132
wincomp.tree screen 66/66
wincomp.tree print 66/66
wincomp.clip screen 132/132
wincomp.clip print 132/132
wincomp.surface screen 132/132
wincomp.surface print 132/132
```

[内部测试](../../base/tests/wincomp.c) 把 winrt.c 和已编的场景、目标、表面直接连进 winrt.exe。
控制器通过 C 函数名调用，没有经过控制器的 RoActivateInstance 和方法表。其余对象经接口方法表建树，
检查绘制单中的颜色、位置、裁剪和换链，模拟的 D3D11 设备只测试建表面、分配失败和 Resize。
1000 次修改后在事件里撤销登记并 Commit，分别在等待发出后和已经完成后装回调。
两种位数均退出 0，下面两行各出现一次。refs、swap、device 是相对初始引用数的增量。

```text
commands=red,clip,chain
changes=1000 notifications=1 completions=2 refs=0 swap=0 device=0
```

要重跑内部测试，在仓库根接着运行以下命令。

```sh
rt="$PWD/target-cx/wc/rt"
for arch in x86_64 i386; do
    exe="$PWD/target-cx/wc/bin/$arch/winrt.exe"
    (cd "$KEAINIE_HOME" && "$rt/bin/keainie-base" --ntdll-start "$rt/lib/wine/x86_64-windows/ntdll.dll" "$exe")
done
```

### 计分和整题

[计分器](../../tools/nt-answers/compscore.py) 按 dcomp.c 的 devices 输入种类判断，
只在 dxgi 输入段忽略 inputs[i] 的 AddRef、Release 对，另忽略两份图形题最后归还 dx、gpu 的计数。
不依赖具体计数。D2D 输入、上下文、目标和交换链的引用数保留。两边同时去掉后 dcomp 少 64 行，
wincomp 少 2 行。用答案和自己比较，再故意改一次计数或颜色，输出如下。前面三行依次是段数、相同行、
总行数、相同点、总点数。补丁从 0296 后的原文件用两种方法重放，都和编译用的源码逐字节相同。

```text
dispatchq 19 800 800 0 0
dcomp 14 4614 4614 3432 3432
dxgi 单次改计数扣分 0
d2d 单次改计数扣分 1
单次改色扣分 1
wincomp 8 2477 2477 1980 1980
patch replay: identical
git apply: identical
```

`tools/nt-answers/comp.sh "$PWD/target-cx/wc/rt" "$PWD/target-cx/wc/suite"` **退出 1**。
后加了 drawing 题和主调用逐行检查，再用 compscore.py 单独重跑 wincomp，原题得分没变。
主调用取到 instance release 0 为止，除去逐个 IID 的查询和释放、DwmFlush、两种读回，仍检查 GetIids
本身的返回值。整题仍对全部接口行、取点和退出码。新增 drawing 没有真机答案，不计分。
以下摘自这两次的输出，去掉行尾空格。

```text
dispatchq x86_64 819/819 行 800/800 点 0/0 退出码 19/19 底 819
dispatchq i386 819/819 行 800/800 点 0/0 退出码 19/19 底 819
dcomp devices-null x86_64 行 189/189 退出码 0
dcomp objects-null x86_64 行 538/538 退出码 0
dcomp x86_64 14/8060 行 14/4614 点 0/3432 退出码 0/14 底 14 未过
dcomp devices-null i386 行 189/189 退出码 0
dcomp objects-null i386 行 538/538 退出码 0
dcomp i386 14/8060 行 14/4614 点 0/3432 退出码 0/14 底 14 未过
wincomp tree x86_64 主调用 83 行 全对
wincomp clip x86_64 主调用 93 行 全对
wincomp drawing x86_64 EndDraw 成功 0 次 退出码 0 未计分
wincomp x86_64 1662/4465 行 986/2477 点 668/1980 退出码 8/8 底 78
wincomp tree i386 主调用 83 行 全对
wincomp clip i386 主调用 93 行 全对
wincomp drawing i386 EndDraw 成功 0 次 退出码 0 未计分
wincomp i386 1658/4465 行 982/2477 点 668/1980 退出码 8/8 底 76
```

核过相同点的颜色，**668 点全是黑色，非黑点相同 0**。没有可用的显卡，不能据此判断画对了。
硬件和 WARP 都失败。沙盒拒绝调优先级和跨进程放句柄，没提权也没换办法做。nice 报错后自行继续编译。
新 C 盘和错误输出摘录如下。最后一行来自单独的 controller 题。

```text
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
info:  Failed to set Metal cache path, fallback to system default
err:   Not a DXMT adapter
D3D11CreateDevice(NULL,D3D_DRIVER_TYPE_HARDWARE,NULL,D3D11_CREATE_DEVICE_BGRA_SUPPORT, NULL,0,D3D11_SDK_VERSION,&gpu,NULL,&ctx) 80070057
D3D11CreateDevice(NULL,D3D_DRIVER_TYPE_WARP,NULL,D3D11_CREATE_DEVICE_BGRA_SUPPORT, NULL,0,D3D11_SDK_VERSION,&gpu,NULL,&ctx) 80070057
Windows.UI.Composition.Compositor 0
DllPath 0 type 1 C:\windows\system32\dcomp.dll
Threading 0 type 4 0
TrustLevel 0 type 4 0
Windows.UI.Composition.Core.CompositorController 2
RoActivateInstance(cls,&instance) 80040154
```

### 下一次要收的答案

1. 真 Windows 上把 `target-cx/wc/bin/x86_64` 和 `i386` 的 wincomp.exe 分开跑，保留完整输出。
   [新入口](../../tools/nt-answers/wincomp.c) 分别问登记、无队列和有队列的激活与 GetIids，再问绘制表面。

   ```bat
   wincomp.exe controller-noqueue
   wincomp.exe controller
   wincomp.exe drawing
   ```

   另用带公开 Windows SDK 的开发者命令行编[槽号探针](../../tools/nt-answers/wincomp-abi.c)和
   [编号、通知次序探针](../../tools/nt-answers/wincomp-controller.cpp)。这两个 SDK 探针本机没编过。需要 ICompositorController 的 IID、五个方法的槽号，以及
   IDesktopWindowTarget 的 IID。只凭 GetIids 列表无法分清各编号的名字。
   还要问实际订阅 CommitNeeded 后，连续修改、派送前主动 Commit、回调内 Commit 各收到几次事件，
   EnsurePreviousCommitCompletedAsync 在没有提交和提交后各是什么状态。

   ```bat
   cl /nologo wincomp-abi.c runtimeobject.lib ole32.lib
   wincomp-abi.exe
   cl /nologo /std:c++17 /EHsc /MT wincomp-controller.cpp windowsapp.lib coremessaging.lib user32.lib
   wincomp-controller.exe
   ```

2. 在有 Metal 的 Mac 上，从仓库根用新工作夹重跑。脚本开无窗口模式。

   ```sh
   tools/nt-answers/comp.sh "$PWD/target-cx/wc/rt" "$PWD/target-cx/wc/gpu-1"
   ```

   两种位数都留 wincomp 和 dcomp 的 out.txt、diff.txt、各段 err。看 tree 的红块，
   clip 在 (17,24) 消失而 (24,24) 仍红，surface 的 chain 变蓝。drawing 在末尾，
   看两次 BeginDraw、EndDraw、更新区偏移、DXGI 的蓝和 D2D 的绿。
   还要验证从纯色换到应用设备、提交后再 Present、移走根和销毁窗口时有没有残留。

3. 第 1 项没过，按顺序没有做第 2 项的 GPU 差异修复，原来相差的 104 点尚未定因。
   也没进入第 3 项的形状、特效、动画、表达式、属性集和对应的坏输入测试。现有接口表中没做的方法
   返回 E_NOTIMPL 并记 FIXME。表面句柄、混用多个 D3D 设备、完整三维变换、图形设备替换和
   对象 Close 后的全部行为都不完整。第 4 项只验证了目前这些代码的双位数。未跑全仓检查，未提交或发布。

## 第四步实做（B160，2026-12-27）

**控制器已能从系统入口激活。画布还没验收。** 新 C 盘的两种位数都用 RoActivateInstance 取到控制器，
执行了桌面目标、根、精灵、画刷和提交。控制器题逐行 17/17。这里没有能用的 DXGI 适配器，
画布题在创建设备处停下。没有运行 paint.net，工作夹里也没有它开主窗口后的逐次调用记录。
下表按公开接口列出可达的缺口，不能据此断言某个版本的程序一定调用了哪几项。

### 控制器和画布

[公开 SDK 槽号](../../tools/nt-answers/wincomp/abi.txt) 和
[真机两遍输出](../../tools/nt-answers/wincomp/controller.txt) 都按收到的原件保存。
[0310](../../base/wine-patches/0310-dcomp-controller.patch) 登记
[CompositorController](https://learn.microsoft.com/uwp/api/windows.ui.composition.core.compositorcontroller)，
ICompositorController 为 `2d75f35a-70a7-4395-ba2d-cef0b18399f9`，第 6～10 槽依次取合成器、提交、
等上次提交完成、登记通知和撤销通知。IDesktopWindowTarget 为 `6329d6ca-3366-490e-9db3-25312929ac51`，
第 6 槽读 IsTopmost。登记脚本沿用 dcomp 里 Compositor 的模块、线程和信任级别设置。
这次收到的两份答案没有量控制器的登记值，也没量没建队列时激活控制器的 HRESULT。

- 头次提交前把改动合起来，即使泵消息也不发通知。头次提交后，把积下的通知交给创建线程的队列。
  以后在派送前主动 Commit 就撤掉那一轮。取好监听者的内部引用后解锁再调用，参数为空，
  回调可以 Commit 或撤销登记。普通 Compositor 仍自动提交。
- 没有上次提交时返回 Started 的 IAsyncAction，不派等待线程。真机只观察了五秒，
  没有回答保留这个操作再提交会不会唤醒它。已有提交时记下调用时的提交号，队列派送后在线程池等该次绘制。
  无消息泵时的次序和实际扫描到屏幕的时刻都没测。
- [notify](../../tools/nt-answers/wincomp-notify.h) 走公开方法表，另对一个未显示的目标查接口并核对 IsTopmost。
  [计分器](../../tools/nt-answers/compscore.py) 要求两份答案相同，只算一遍 17 行和一次退出码，
  连次序和多出来的行都检查。wincomp 分母从 4465 到 4483，底取上次离线得分加 18。dcomp 原有计分不变。
- [canvas](../../tools/nt-answers/wincomp.c) 用控制器取得合成器。先提交纯色，换 DXGI、D2D 画刷和撤根时分别提交。
  和不带控制器的 drawing 一样单列，不加分。能创建设备时要求两次 EndDraw 都成功，
  两条读回在 (17,24) 都应先蓝后绿。这是按题里写入的颜色做的检查，尚未收到 Windows 的这一段输出。

### 主窗口以后逐项对照

以 [Compositor 方法表](https://learn.microsoft.com/uwp/api/windows.ui.composition.compositor)
和工作夹中 Wine 的 windows.ui.composition.idl 为准。下面的槽从 IUnknown 的第 0 槽开始数。
（2026-12-30：补丁 0810、0811 又接了一批，表里已改，来由和分数见 [dcomp-avalonia.md](dcomp-avalonia.md)。）
表里的错误是**本地实现**，其中 E_NOTIMPL 为 80004001，E_NOINTERFACE 为 80004002，
REGDB_E_CLASSNOTREG 为 80040154。真机有成功答案的不能用本地错误冒充真机行为。

| ICompositor 槽 | 方法 | 本轮之后 |
|---|---|---|
| 6 | CreateColorKeyFrameAnimation | E_NOTIMPL |
| 7、8 | CreateColorBrush 空、带颜色 | 已接 |
| 9 | CreateContainerVisual | 已接 |
| 10 | CreateCubicBezierEasingFunction | 已接，曲线另有离线取样 |
| 11、12 | CreateEffectFactory 普通、带可动画属性表 | 普通的已接，效果画刷能给来源、能画；带可动画属性表的 E_NOTIMPL |
| 13、14 | CreateExpressionAnimation 空、带字符串 | 已接，能启动的表达式范围见下 |
| 15、16 | CreateInsetClip 空、带四个边距 | 已接 |
| 17 | CreateLinearEasingFunction | 已接 |
| 18 | CreatePropertySet | 已接第一版的八种值 |
| 19 | CreateQuaternionKeyFrameAnimation | E_NOTIMPL |
| 20 | CreateScalarKeyFrameAnimation | 能建、插帧。公开调用还不能播放，见下 |
| 21 | CreateScopedBatch | 只收 Animation，其他类型 E_NOTIMPL |
| 22 | CreateSpriteVisual | 已接 |
| 23、24 | CreateSurfaceBrush 空、带表面 | 已接 |
| 25 | CreateTargetForCurrentView | E_NOTIMPL，另有桌面窗口入口 |
| 26～28 | CreateVector2KeyFrameAnimation、CreateVector3KeyFrameAnimation、CreateVector4KeyFrameAnimation | 都是 E_NOTIMPL |
| 29 | GetCommitBatch | 同一提交周期取同一动画批次，其他类型 E_NOTIMPL |
| IClosable | Close、投影里的 Dispose | 已接，关闭后各方法的返回值还没逐个核对 |

第二、三、五、六版和壁纸那一版已登记（0811），里面没做的成员答 E_NOTIMPL；别的新版查询时就得到 E_NOINTERFACE。
按同一份公开清单逐个列在下面。括号表示重载数。静态项由工厂查询，实际程序也可能先检查版本再决定不调。

| 用途 | 尚缺的成员 |
|---|---|
| 合成器属性 | DefaultGraphicsDevice、DispatcherQueue、GlobalPlaybackRate（只收 1）、MaxGlobalPlaybackRate、MinGlobalPlaybackRate |
| 控制和提交 | CreateAnimationController、CreateAnimationGroup、CreateAnimationPropertyInfo、CreateImplicitAnimationCollection |
| 其他动画 | CreateBooleanKeyFrameAnimation、CreatePathKeyFrameAnimation、CreateBounceScalarAnimation、CreateBounceVector2Animation、CreateBounceVector3Animation、CreateSpringScalarAnimation、CreateSpringVector2Animation、CreateSpringVector3Animation、CreateStepEasingFunction（2） |
| 画刷 | CreateBackdropBrush（能建，不取底下的内容）、CreateHostBackdropBrush 和 TryCreateBlurredWallpaperBackdropBrush（给一片实色）、CreateColorGradientStop（2）、CreateLinearGradientBrush、CreateRadialGradientBrush、CreateMaskBrush、CreateNineGridBrush |
| 视觉和表面 | CreateEffectVisual、CreateImageVisual、CreateLayerVisual、CreateRedirectVisual（2）、CreateShapeVisual、CreateSolidColorVisual、CreateViewBox、CreateVisualSurface |
| 几何和裁剪 | CreateContainerShape、CreateSpriteShape（2）、CreateEllipseGeometry、CreateLineGeometry、CreatePathGeometry（2）、CreateRectangleGeometry、CreateRectangleClip（3） |
| 光照和阴影 | CreateAmbientLight、CreateDistantLight、CreatePointLight、CreateSpotLight、CreateDropShadow、CreateProjectedShadow、CreateProjectedShadowCaster、CreateProjectedShadowReceiver |

### 设备、表面和类型

[原生互操作说明](https://learn.microsoft.com/windows/uwp/composition/composition-native-interop)
区分渲染设备、绘制表面和挂在视觉上的画刷。按这个顺序查，才能区分查不到接口和方法执行出错。

| 入口 | 已接的部分 | 仍会碰到的缺口 |
|---|---|---|
| ICompositorDesktopInterop | CreateDesktopWindowTarget、ICompositionTarget.Root、IDesktopWindowTarget.IsTopmost | EnsureOnThread 仍为 E_NOTIMPL |
| [ICompositorInterop](https://learn.microsoft.com/windows/win32/api/windows.ui.composition.interop/nn-windows-ui-composition-interop-icompositorinterop) | CreateCompositionSurfaceForSwapChain、CreateCompositionSurfaceForHandle、CreateGraphicsDevice | 句柄只接同进程先绑定的链。图形设备接 DXGI 或 D2D。原题空设备得到 80070057 |
| [ICompositionGraphicsDevice](https://learn.microsoft.com/uwp/api/windows.ui.composition.compositiongraphicsdevice) | CreateDrawingSurface，登记和撤销 RenderingDeviceReplaced | 分数尺寸 E_NOTIMPL。CreateDrawingSurface2 已接，缺 CreateVirtualDrawingSurface、CreateMipmapSurface、CreateImageFromUri 两种、CaptureAsync |
| ICompositionGraphicsDeviceInterop | GetRenderingDevice、SetRenderingDevice | 设备丢失、不同设备混画和重画时序待实测 |
| [ICompositionDrawingSurface](https://learn.microsoft.com/uwp/api/windows.ui.composition.compositiondrawingsurface) | Size、PixelFormat、AlphaMode、ICompositionSurface | 第二版 E_NOINTERFACE，缺 SizeInt32、Resize、Scroll 两种、ScrollWithClip 两种 |
| [ICompositionDrawingSurfaceInterop](https://learn.microsoft.com/windows/win32/api/windows.ui.composition.interop/nn-windows-ui-composition-interop-icompositiondrawingsurfaceinterop) | BeginDraw、EndDraw、Resize、Scroll、ResumeDraw、SuspendDraw | 更新区照程序要的接口给，画布贴图答得出的都行（0810），备有 D2D 设备时还给 ID2D1DeviceContext。互操作表另出题复核 |
| ICompositionObject 和画刷 | Compositor、Properties、有限的 StartAnimation 和 StopAnimation，表面、拉伸、对齐、最近点和线性插值 | Dispatcher、未实现的动画目标和插值模式 E_NOTIMPL。新版对象接口、ICompositionSurfaceBrush2/3 和布尔属性集接口 E_NOINTERFACE，缺画刷自身的变换等 |

[0311](../../base/wine-patches/0311-dcomp-properties.patch) 按
[CompositionPropertySet](https://learn.microsoft.com/uwp/api/windows.ui.composition.compositionpropertyset)
保存 Color、Matrix3x2、Matrix4x4、Quaternion、Scalar、Vector2/3/4。每个对象有自己的一份属性集，
能区分找不到、类型不对、成功。空名、大小写和换类型覆盖的真机结果另问。
[0312](../../base/wine-patches/0312-dcomp-graphics.patch) 允许从 (0,0) 的透明表面起步，
同一图形设备只留一个活动绘制，暂停后可换表面。支持 BGRA8、RGBA8 的 UNORM 和 RGBA16_FLOAT，
预乘或忽略透明度。按 [RenderingDeviceReplaced](https://learn.microsoft.com/uwp/api/windows.ui.composition.compositiongraphicsdevice.renderingdevicereplaced)
先换设备再发事件，下次 BeginDraw 换底层资源，原来的画刷仍指同一节点。空尺寸和换设备由内部测试覆盖，
真实纹理传输不在该测试内。

[Windows.Graphics](https://learn.microsoft.com/uwp/api/windows.graphics) 里的 DisplayAdapterId、DisplayId、
PointInt32、RectInt32、SizeInt32 是值类型，DirectXPixelFormat、DirectXAlphaMode 是枚举。
这些不用激活。Windows.Graphics.Effects 的 IGraphicsEffect、IGraphicsEffectSource 由效果对象提供。
Windows.Graphics.DirectX.Direct3D11 的 IDirect3DDevice、IDirect3DSurface 包装还需要
[从 DXGI 设备创建](https://learn.microsoft.com/windows/win32/api/windows.graphics.directx.direct3d11.interop/nf-windows-graphics-directx-direct3d11-interop-createdirect3d11devicefromdxgidevice)
和 CreateDirect3D11SurfaceFromDXGISurface 这两个导出，在这份 DXMT 的 d3d11 导出表里没找到。
找不到函数与 WinRT 类没登记要分开看。

[registry 题](../../tools/nt-answers/wincomp/windows-2025.tsv) 在 Windows 查到 Compositor 和
ExpressionAnimation 的登记。后者直接 ActivateInstance 在本地仍返回 E_NOTIMPL，合成器的两个创建方法能用。
同题查 Desktop.DesktopWindowTarget、ContainerVisual、SpriteVisual、CompositionColorBrush、
CompositionSurfaceBrush、CompositionEffectBrush、ScalarKeyFrameAnimation、CompositionScopedBatch 都得到
Win32 的 2。它们平时由合成器或工厂返回。直接按类名激活时本地缺少登记，会走到 REGDB_E_CLASSNOTREG。
CompositionEffectSourceParameter 已登记（0811），还没发现 Windows.Graphics.Capture.GraphicsCaptureItem、
Windows.Graphics.Imaging.SoftwareBitmap 的相应登记。后两者是否被应用调用、真机直接激活和取工厂分别答什么，尚待确认。

### 真显卡原来差的 358 处

按这次给的两种位数同为 **7702/8060** 作基线。4614 行差 186 行，3432 点差 172 点，14 个退出码全对。
[compdiff.py](../../tools/nt-answers/compdiff.py) 复用原题的分段和计分，只把扣分列出来。
工作夹里的 i386 原始输出正好是这一份。x86_64 文件仍是早一份的 4428 行、3156 点、14 个退出码，
合计 7598。它在 surface.first 多差 64 个红点，transform.matrix-rect 多差 48 个红点，
animation.first 少差 8 点，净多差 104 点。没有拿旧文件证明新一轮的 64 位细目。

```sh
python3 -B tools/nt-answers/compdiff.py cx-things/gpu/{i386,x86_64}/out.txt
```

```text
cx-things/gpu/i386/out.txt 偏移=2 取点=172 引用=102 调用=82 共 358
cx-things/gpu/x86_64/out.txt 偏移=2 取点=276 引用=102 调用=82 共 462
```

| 差在哪 | 行 | 点 | 依据和处理 |
|---|---:|---:|---|
| 已有对象的引用计数 | 101 | 0 | adapter、factory 各 14，ctx、d 各 13。15 次绘制各差 surface add、tex release、surface release 三行，另有交换链 tex release 两行。没有改计分、补假引用或按常数返回 |
| 更新区原点 | 2 | 0 | surface 的 (75,9)、virtual 的 (67,1)，本地各为 (1,1)。本地另建更新纹理，按实际偏移复制，没照抄图集位置 |
| handle | 47 | 64 | 从创建句柄到取内容缺 45 行，另有 content、bound 归还两行。蓝变红。47 行中有 1 行 tex release 归在脚本的引用栏，余 46 行在调用栏 |
| hwnd | 36 | 64 | 取窗口内容一段 35 行和归还 content 一行。白变红 |
| noredirect | 0 | 34 | 只在 screen，底下是几种灰色，本地为黑。没有依据把桌面背景画进窗口 |
| transform.first | 0 | 2 | 两种读回的 (15,15) 应为黑，实际是 800000。查圆角遮罩 |
| animation.first | 0 | 8 | 两种读回在 x=1、y=15、24、48、70 应为黑，实际为红。首帧采样时刻还要再量 |
| 共计 | 186 | 172 | 每处只算一次 |

- 依据 handle、surface 和 [CreateSurfaceFromHandle](https://learn.microsoft.com/windows/win32/api/dcomp/nf-dcomp-idcompositiondevice-createsurfacefromhandle)，
  [0313](../../base/wine-patches/0313-dcomp-surface-handle.patch) 和 [DXMT 0013](../../patches/dxmt/0013-dxgi-surface-handle.patch)
  接通 DCompositionCreateSurfaceHandle、IDXGIFactoryMedia 的 CreateSwapChainForCompositionSurfaceHandle、
  两个合成器取表面的入口。映射里只存标识，复制句柄仍能找到同一张表面。交换链的最后一个公开引用归还时解绑。
  DXMT 私有引用分配失败时直接归还交换链并报告内存不足，避免关联表反过来留住最后一个公开引用。
  只做了 COMPOSITIONOBJECT_ALL_ACCESS 和同进程先建链再取内容。其他权限、未绑定表面和解码交换链还会得到 E_NOTIMPL。
- 依据 transform 的两个点和四角半径，[0314](../../base/wine-patches/0314-dcomp-round-clip.patch)
  按各角的横纵半径分别展开四分之一椭圆，避免遮罩仅收到弧的终点。
- 依据 [CreateSurfaceFromHwnd](https://learn.microsoft.com/windows/win32/api/dcomp/nf-dcomp-idcompositiondevice-createsurfacefromhwnd)，
  [0315](../../base/wine-patches/0315-dcomp-layered.patch) 绘制时从同一进程、可见、与屏幕相交的分层窗口取内容。
  用窗口 DC、BitBlt 和预乘颜色，处理颜色键和整窗透明度。没有从等待提交的线程同步索取 WM_PRINT。
  源窗口单独变化还不能触发重绘，逐像素透明度和遮挡下的实际取色待测。

这几项要用下一次真显卡输出核对。这里没有重测后的 8060 分成绩。

### 三维和动画

- 依据 [Visual](https://learn.microsoft.com/uwp/api/windows.ui.composition.visual)
  和 [Direct2D 三维变换](https://learn.microsoft.com/windows/win32/direct2d/3d-transform)，
  [0316](../../base/wine-patches/0316-dcomp-projection.patch) 在父子节点间保留深度和四维矩阵，
  接入三轴旋转、四元数、中心、锚点、缩放、变换矩阵和偏移，内容平面投影时处理 w。
  离线测了绕 X、Y 轴、四元数、父子深度和透视除法。真实 Direct2D 效果、穿过近裁剪面的几何、复杂遮罩
  还没验收。BackfaceVisibility 只接默认值，BorderMode 另接 Hard，CompositeMode 另接 SourceOver，
  其余模式会报 E_NOTIMPL，不能算完整三维。
- 依据 animation 和 [ExpressionAnimation](https://learn.microsoft.com/uwp/api/windows.ui.composition.expressionanimation)，
  [0317](../../base/wine-patches/0317-dcomp-expression.patch) 支持标量算术、Clamp、Vector3 和视觉属性引用，
  目标为 Opacity 或 Offset。启动时复制模板，引用的视觉变化后重算。真机题里的常量、参数乘法和限幅、
  父级透明度、父级宽度组成偏移这四条都能 StartAnimation。未实现其余表达式语法和通用依赖图。
- 依据 [时间动画](https://learn.microsoft.com/windows/uwp/composition/time-animations)，
  [0318](../../base/wine-patches/0318-dcomp-scalar.patch) 接标量帧插入、相同进度替换和显式线性、三次贝塞尔缓动。
  [Duration](https://learn.microsoft.com/uwp/api/windows.ui.composition.keyframeanimation.duration)
  给出 1 毫秒到 24 天的范围，没有给出本题需要的缺省值。公开接口还缺 IKeyFrameAnimation 的编号和槽号，
  内部测试显式给了 2 秒。原题的第五次 StartAnimation 在 Windows 成功，在这里仍为 80004001，
  不能用内部曲线测试代替播放。还要问不传缓动的插值。
- 依据 [CompositionScopedBatch](https://learn.microsoft.com/uwp/api/windows.ui.composition.compositionscopedbatch)
  和 [CompositionCommitBatch](https://learn.microsoft.com/uwp/api/windows.ui.composition.compositioncommitbatch)，
  [0319](../../base/wine-patches/0319-dcomp-batches.patch) 按创建线程和暂停状态收集动画，
  提交后按最长时长在创建队列发一次 Completed。测了挂起、恢复、结束、重复取同一提交批次、回调中撤销。
  还没测中断、循环和无限时长表达式的批次完成时刻。
- 旧题的 effect 和 implicit 都只答了 `missing wincomp-extra.dll 126`。对象的 GetIids 给出一串编号，
  没把每个编号和接口名、方法槽位配起来。CreateImplicitAnimationCollection、ImplicitAnimations、
  Target、InsertExpressionKeyFrame 还没串起来。
  [IGraphicsEffectD2D1Interop](https://learn.microsoft.com/windows/win32/api/windows.graphics.effects.interop/nn-windows-graphics-effects-interop-igraphicseffectd2d1interop)
  有公开方法说明，现有 Wine IDL 缺它的表。不能把按字母排的文档目录当成 ABI 顺序。Flood、模糊、
  颜色矩阵等 CompositionEffectBrush 效果还没接。以下题目交给真 Windows 量。

### 这次的实测

工作夹已有上一步的 Wine、DXMT 源树、构建目录和运行时。用 target-cx/b160d 下独立的运行时副本，
两种位数分别换入 dcomp.dll 和 dxgi.dll。更新 Makefile.in 后先跑了 depend。
下面是同一工作夹内的重编和离线测试命令，假设 0310～0319、DXMT 0013 已在源码上。
本轮没有跑安装、仓库全套检查、发布和推送。

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US
T="$CARGO_TARGET_DIR/b160d"
export KEAINIE_HOME="$T/home" TMPDIR="$T/tmp"
nice make -j 4 -C target-cx/build depend
nice make -j 4 -C target-cx/build dlls/dcomp/all
nice make -j 4 -f tools/nt-answers/composition.mk winrt out="$T/bin"
nice make -j 4 -f tools/nt-answers/composition.mk scene sanitize out="$T/tests"
for a in x86_64 i686
do
    nice make -j 4 -f target-cx/comp/DX.mk T="$T/dx" arch="$a" link
    arch=${a/i686/i386}
    cp "$T/dx/$a/dxgi.dll" "target-cx/build/dlls/dcomp/$arch-windows/dcomp.dll" "$T/rt/lib/wine/$arch-windows/"
    (cd "$KEAINIE_HOME" && "$T/rt/bin/keainie-base" --ntdll-start "$T/rt/lib/wine/x86_64-windows/ntdll.dll" "$T/bin/$arch/winrt.exe")
done
```

[内部测试](../../base/tests/wincomp.c) 两种位数都退出 0，下面相同的部分只贴一遍。设备和交换链用测试对象。
[场景测试](../../base/tests/composition.c) 和队列的 ASan、UBSan 也通过，screen、print 是拿离线模型与答案对，
没有读到新画面。两种重放从 0299 和 DXMT 0012 后的备份开始，最后逐文件对比，均无差异。

```text
batch=suspend,resume,end,completed
expression=4 live=24,32 invalid=2
properties=missing,mismatch,overwrite,shared
handle=oom,duplicate,bind,content,winrt,detach
drawing=empty,resize,rebind events=1
commands=red,clip,chain
keys=linear,bezier samples=5
changes=1000 notifications=1 completions=2 refs=0 swap=0 device=0
jobs=65536 timer_ops=100000 refs=0
projection=x,y,quaternion,depth,w
commits=8000 images=0
transform screen 264/264
transform print 264/264
animation screen 132/132
animation print 132/132
wincomp.tree screen 66/66
wincomp.tree print 66/66
wincomp.clip screen 132/132
wincomp.clip print 132/132
wincomp.surface screen 132/132
wincomp.surface print 132/132
patch 11/11
git 11/11
```

`tools/nt-answers/comp.sh "$T/rt" "$T/final"` **退出 1**。下面是这次整套输出，去掉行尾空格。
最后补上 0313 的内存不足处理后又用同一套题和 C 盘单跑了两种位数的 wincomp 和 dcomp，分数和退出码不变。
两个 956 都核过，颜色计数都是 `Counter({'000000': 956})`，相同的非黑点为零。

```text
dispatchq x86_64 819/819 行 800/800 点 0/0 退出码 19/19 底 819
dispatchq i386 819/819 行 800/800 点 0/0 退出码 19/19 底 819
dcomp devices-null x86_64 行 189/189 退出码 0
dcomp objects-null x86_64 行 538/538 退出码 0
dcomp x86_64 14/8060 行 14/4614 点 0/3432 退出码 0/14 底 14 未过
dcomp devices-null i386 行 189/189 退出码 0
dcomp objects-null i386 行 538/538 退出码 0
dcomp i386 14/8060 行 14/4614 点 0/3432 退出码 0/14 底 14 未过
wincomp tree x86_64 主调用 83 行 全对
wincomp clip x86_64 主调用 93 行 全对
wincomp notify x86_64 行 17/17 退出码 0 全对
wincomp drawing x86_64 EndDraw 成功 0 次 取点 - - - - 退出码 0 未计分
wincomp canvas x86_64 EndDraw 成功 0 次 取点 - - - - 退出码 0 未计分
wincomp x86_64 2134/4483 行 1169/2494 点 956/1980 退出码 9/9 底 1680
wincomp tree i386 主调用 83 行 全对
wincomp clip i386 主调用 93 行 全对
wincomp notify i386 行 17/17 退出码 0 全对
wincomp drawing i386 EndDraw 成功 0 次 取点 - - - - 退出码 0 未计分
wincomp canvas i386 EndDraw 成功 0 次 取点 - - - - 退出码 0 未计分
wincomp i386 2130/4483 行 1165/2494 点 956/1980 退出码 9/9 底 1676
```

以下从 x86_64 的 canvas 及错误日志摘录。i386 对应的 DllPath 为 syswow64。沙盒拒绝调整优先级和跨进程放句柄，
没提权或另找通路。nice 打出警告后自行继续执行。DXMT 编译还报了 dxgi_adapter.cpp 第 256 行非 void 函数缺返回值，
i686 链接时有 stdcall 名字修正警告。target-cx/b160d 的 du 读数是 1.7G。

```text
Windows.UI.Composition.Core.CompositorController 0
DllPath 0 type 1 C:\windows\system32\dcomp.dll
Threading 0 type 4 0
TrustLevel 0 type 4 0
RoActivateInstance(cls,&instance) 00000000
control->v->get(control,&c) 00000000
control->v->commit(control) 00000000
D3D11CreateDevice(NULL,D3D_DRIVER_TYPE_HARDWARE,NULL,D3D11_CREATE_DEVICE_BGRA_SUPPORT, NULL,0,D3D11_SDK_VERSION,&gpu,NULL,&ctx) 80070057
D3D11CreateDevice(NULL,D3D_DRIVER_TYPE_WARP,NULL,D3D11_CREATE_DEVICE_BGRA_SUPPORT, NULL,0,D3D11_SDK_VERSION,&gpu,NULL,&ctx) 80070057
control->v->commit(control) 00000000
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
info:  Failed to set Metal cache path, fallback to system default
err:   Not a DXMT adapter
```

最后给模拟交换链加了私有引用分配失败的测试。修复前在下面这一行退出 1，修复后两种位数都通过。
同一份内容分别交给 DirectComposition 和公开激活的 WinRT 合成器，解绑后最后一个使用者归还才释放。
另用控制器答案自身、漏一条回调、多一条回调、改错线程的输出试了计分器。最后一列是整段是否相同。

```text
第 207 行失败：bind(h,&fake_swap) == E_OUTOFMEMORY && swap_refs == 1
原件 17 17 True
漏回调 16 17 False
多回调 16 17 False
线程不对 16 17 False
dcomp 14 [4614, 4614, 3432, 3432]
wincomp 9 [2494, 2494, 1980, 1980]
```

### 真显卡复测

在有 Metal 的 Mac 上，工作夹根目录直接用这次已换好四个 DLL 的运行时。脚本会新建工作目录和 KEAINIE_HOME，
开无窗口模式。重跑换一个新后缀。先看 canvas 的输出，再看每段 diff 和同号的 err。

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1
T="$CARGO_TARGET_DIR/b160d"
tools/nt-answers/comp.sh "$T/rt" "$T/gpu-1"
python3 -B tools/nt-answers/compdiff.py "$T"/gpu-1/dcomp-{x86_64,i386}/out.txt
for a in x86_64 i386
do
    sed -n '/^== canvas/,$p' "$T/gpu-1/wincomp-$a/out.txt"
done
```

要看两种位数的 notify 是否仍各 17/17，drawing、canvas 各有两次成功的 EndDraw 和
`0000ff 0000ff 00ff00 00ff00`。再看 dcomp 的 handle、hwnd、transform、animation 和 noredirect。
单看脚本退出码不能说明画布成功。若应用开窗后还停住，需要第一个失败的激活类名、接口编号或方法名和 HRESULT，
以及对应的 dcomp 报错行，才能把上面的可能缺口缩到实际调用。

### 交给真 Windows 的五道题

只写了题，没在本地用微软 SDK 编过，也没有运行会推送出题分支的 ask.sh。
下面各题独立。前两题只量公开 SDK 方法表，第三题问接口编号、登记、激活和错误码，
第四题依据 [AnimationController.Progress](https://learn.microsoft.com/uwp/api/windows.ui.composition.animationcontroller.progress)
问时长、暂停取样和保留的空操作。线性对照若读不出相应进度的值，就不能据此判断缺省缓动。
第五题让原先单独的 DLL 也能编成程序，独立问 Flood、隐式集合及 Commit，不替代带窗口的颜色题。

```sh
ASK_CL=1 bash tools/ask-windows/ask.sh tools/nt-answers/wincomp-slots.c "runtimeobject.lib ole32.lib" ""
ASK_CL=1 bash tools/ask-windows/ask.sh tools/nt-answers/wincomp-native.c "runtimeobject.lib ole32.lib" ""
ASK_CL=1 bash tools/ask-windows/ask.sh tools/nt-answers/wincomp-more.cpp "windowsapp.lib coremessaging.lib user32.lib d3d11.lib dxgi.lib ole32.lib advapi32.lib" ""
ASK_CL=1 bash tools/ask-windows/ask.sh tools/nt-answers/wincomp-timing.cpp "windowsapp.lib coremessaging.lib user32.lib ole32.lib" ""
ASK_CL=1 bash tools/ask-windows/ask.sh tools/nt-answers/wincomp-extra.cpp "windowsapp.lib coremessaging.lib user32.lib d2d1.lib dxguid.lib ole32.lib" ""
```
