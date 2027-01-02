# 跨进程子窗口（B176，2026-12-27）

## 第四轮，两个真的进程（2027-01-02）

前三轮的单测用两张窗口表假装两个进程，都过了。一开真软件就露：mRemoteNG 把 PuTTY 的窗口收进自己的面板，里头那扇不贴满、
不跟着放大、打不进字。差别在于**父窗口不是顶层**，中间隔着一层别的进程的面板，以前往上找父窗口只看得到自己进程的。

三道题，各两个进程，2022、2025 和 32 位三份答案一样：

| 题 | 行 | 问什么 |
|---|---|---|
| [embedded.c](../../tools/nt-answers/twenty/embedded.c) | 52 | 找窗口、按点找、摆、成批摆、滚、重画、打印、往下传的消息、跟着父窗口没 |
| [embfocus.c](../../tools/nt-answers/twenty/embfocus.c) | 96 | 键盘焦点和按键交给里头那扇，来回换前台 |
| [fgchild.c](../../tools/nt-answers/twenty/fgchild.c) | 13 | 拿子窗口去 SetForegroundWindow、SetActiveWindow、SwitchToThisWindow |

真机的规矩里和以前想的不一样的：

- **子窗口当不成前台**：`SetForegroundWindow(子窗口)` 一律答 0，错误码不动，什么也不变。以前换成它的顶层窗口、答 1。
  换进别人里头的弹窗（没有 WS_CHILD）不算子窗口，它自己到前台。
- 父子把两条线程的输入连着，所以**谁都能把焦点给对面**：外面 `SetFocus(里头那扇)`、里头自己 `SetFocus(自己)` 都成，
  外面的窗口收 WM_KILLFOCUS，按键从这时起归里头的进程。没连着的线程照旧答错误 5。
- 里头那扇自己要焦点，而前台在别的窗口时，外面那层顶层窗口跟着到前台。
- 父窗口成批摆（BeginDeferWindowPos）里可以带别的进程的窗口；外层挪动时里头跟着走、不收消息。

现在两种位数各 161 行，只差一行：`MoveWindow(…, TRUE)` 时真机里头先收 WM_PAINT 再收 WM_MOVE、WM_SIZE，我们反过来。没追：
靠这个先后的程序没见过。

## 第三轮，按 136 行答案核对消息先后

[64 位](../../tools/nt-answers/farchild/windows-2025.txt)和[32 位](../../tools/nt-answers/farchild/windows-2025-32.txt)的 Windows Server 2025 答案只有第 85 行不同。改前交来的两份底座输出分别对上 118、120 行。改后只跑了[双表测试](../../base/crates/host/src/calls/family.rs)和单进程计时，未跑双进程整题。下文前两轮的行号、待补问项以当时的题为准。

- 第 65 行，孩子藏好才交焦点。父线程补画后用 SetFocus 激活 B，默认窗口过程也交一次焦点。第 92、93、106、107 行，原先的活动窗口改成 WS_CHILD 再跨进程挂上时，暂藏期间不另激活 B。
- 第 84～87 行，父窗口藏好、发 DESTROY，服务线程只记下请求。孩子的线程取消息时看到父窗口已经消失，才收 DESTROY、NCDESTROY。忙着时两表都能看到隐藏的孩子和原父句柄，收完就查不到。父进程突然退出仍只有 NCDESTROY。
- 第 58、82 行，让父表在转交之间立即处理重画，先前能复现先画后失焦。现在先交焦点，重新建在兄弟下面的孩子也扣掉了被挡住的地方。第 129、130 行，直接建孩子也更新进程默认感知，在 NCCREATE 前重算边框。
- 第 1、97、115、122 行，S 是同进程的孩子。只在带 WS_VISIBLE 和 WS_CLIPSIBLINGS 建窗、同线程父弹窗带 WS_CLIPCHILDREN 且还欠画时提前擦背景。另测了同一个孩子藏起再显示，仍在 PAINT 里擦。

每组先见测试失败。以下是改后摘录。两表共用测试线程，跨表 SendMessage 记录入参，本地窗口调用默认过程。主动取画代替真实队列调度。没有量实际进程交接的时机。

```text
drop/main B.PAINT B.ERASEBKGND B.WINDOWPOSCHANGING B.WINDOWPOSCHANGED B.SETFOCUS B.KILLFOCUS B.SETFOCUS
dropped prev=- next=B
ordinary/change/main -
dpi/hang/main -
close/helper-tree/main A.CLOSE A.WINDOWPOSCHANGING A.WINDOWPOSCHANGED A.DESTROY S.DESTROY S.NCDESTROY A.NCDESTROY
close/helper-tree/helper C.DESTROY C.NCDESTROY
change/main A.KILLFOCUS A.PAINT A.ERASEBKGND S.PAINT S.ERASEBKGND B.PAINT
recreate/main A.notify-create A.PAINT A.ERASEBKGND
dpi/create/helper ?.WINDOWPOSCHANGING ?.WINDOWPOSCHANGED C.NCCREATE C.CREATE C.size C.MOVE C.show C.WINDOWPOSCHANGING C.ERASEBKGND C.WINDOWPOSCHANGED C.PAINT
dpi/after-create thread=2 A=2/96 C=2/96
test result: ok. 17 passed; 0 failed; 0 ignored; 0 measured; 816 filtered out; finished in 0.52s
test result: ok. 136 passed; 0 failed; 1 ignored; 0 measured; 877 filtered out; finished in 1.97s
```

**还要问 Windows 第 67、68 行。** 两个 `?` 只说明紧挨 C 的不是 A、B、S、C 或桌面。两表里只有 A、B、C 三扇顶层窗口。没有为这两行添假窗口。请在同样的桌面上分别运行两种位数的 [farchild](../../tools/nt-answers/farchild.c)，加 `--neighbors`，带回 `neighbor/prev` 和 `neighbor/next`。看两边邻居归哪个进程、可见和置顶与否、是否外壳，以及各个方向上 A、B 的先后。两种位数都编过，未在 Windows 上运行。不带参数仍问原题。

### 普通窗口复测

沿用下文 farchild-cost 的方法。改前 abaca2db 和改后各留一套 x86_64 底座，每次另建管理目录，每项每批 500 次，6 批去掉头一批。最初单跑的纳秒中位数是改前 273156、94856、19652，改后 89140、30820、1350。改前空取消息五批从 2492 到 53256，波动过大。另做两组交替复测，第一组按旧新、新旧、旧新，第二组顺序反过来。每行依次是每批 Unix、Mach 次数和每次纳秒的中位数，合计每版每项 30 批。分组看第一组空取消息多了 10 纳秒，合并后三项都未见回退。计数含管道和后台线程。

```text
old[1-3] create 7 0 88818
old[1-3] move 6 0 30156
old[1-3] peek 5 0 1350
new[1-3] create 7 0 86692
new[1-3] move 5 0 29980
new[1-3] peek 4 0 1360
old[4-6] create 7 0 86816
old[4-6] move 5 0 30102
old[4-6] peek 4 0 1302
new[4-6] create 7 0 84346
new[4-6] move 5 0 29286
new[4-6] peek 4 0 1234
old create 7.0 0.0 87837.0
old move 5.0 0.0 30142.0
old peek 4.0 0.0 1322.0
new create 7.0 0.0 86287.0
new move 5.0 0.0 29748.0
new peek 4.0 0.0 1270.0
```

格式、x86_64 两个库的 Clippy 和宿主构建通过。原生架构库的 Clippy 停在未改的管道代码。未跑整仓检查。沙盒拒绝调优先级和跨进程放句柄，nice 和单进程测量自行继续，未提权。

```text
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
error: method `sweep_all` is never used
   --> crates/host/src/pipes/names.rs:104:19
```

## 第二轮，Windows Server 2025 已答

[64 位](../../tools/nt-answers/farchild/windows-2025.txt)、[32 位](../../tools/nt-answers/farchild/windows-2025-32.txt) 和[交换链](../../tools/nt-answers/farswap/windows-2025.txt) 与交来的三份文件逐份 cmp 相同。保留了日志行尾的空格。两种位数的孩子都收 DESTROY、NCDESTROY，只有第 79 行取快照时孩子在不在有差别。下面是两份 Windows 输出互比的结果。

```text
windows-2025-32.txt 逐字相同 104/105，实得 105 行
  第 79 行是另一种已见的关窗时机
```

底座启动时报下面的错。按本轮规矩停在进程间服务这一步，没跑三份双进程整题。small.txt 的三项暂记 0，表示尚无实得整题分，不把下面的双表断言充作整题得分。没有开真窗口。

```text
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
```

nice 未能调优先级，命令自行继续。没有提权。用同一进程两份 Calls、两张窗口表和一张共享桌面做了[定向测试](../../base/crates/host/src/calls/family.rs)。分支请求经过 Parcel，画布在两表间直传。父进程收的 SendMessage 只记录参数，子窗口的消息交底座默认窗口过程，欠画时测试直接送 WM_PAINT。没有验证 Wine 回调、跨进程投递耗时和真实队列调度。

### 对照 farchild 的行号

| 行 | 双表实际核到的部分 | 还没逐字核到的部分和原因 |
|---|---|---|
| 1–2、82–83、99–100 | 两表共用桌面 | A、B、S 直接放进表，没跑三轮 ready 的建窗、激活、重画 |
| 3–9、101–102 | create_window 返回有效句柄，父收 notify-create，C 建窗消息对上。两边都枚举 SC，根、前一个兄弟、命中一致 | 没有跑两个方向的进程启动、GetLastError 和完整快照输出 |
| 10–16 | 三行九点全对 | 直接安排 S 在上面，没核 green 的调序和 over 的空日志 |
| 17–20 | 鼠标处理后 A 收 notify-click、MOUSEACTIVATE，C 收 MOUSEACTIVATE、LBUTTONDOWN、LBUTTONUP | 测试从硬件消息处理开始，没走 SendInput 和前面的前台切换，缺 A 的两条位置消息、B.KILLFOCUS、A.SETFOCUS 的核对 |
| 21–32 | SetFocus 返回 A，A.KILLFOCUS、C.SETFOCUS。断、连、再断都成功，断开后 A 只留活动窗口 A，C 只留焦点 C | 查两边的输入状态，没穿过真实 GetGUIThreadInfo 和并发队列。捕获和第三个进程串接没有题据 |
| 33–36 | 父线程没取信，孩子能移到 85,85 并重新画绿，C 只有两条位置消息和 MOVE | 测试没有计 600 毫秒，也没让父线程取出 A.PAINT、A.ERASEBKGND。若整个父进程被挂起，服务线程也无法应答 |
| 37–40 | 父窗口平移后两边都见 125,125,285,225，C 没收到消息 | 直接改父矩形再调 shift_branch，没有走父窗口过程 |
| 41–56 | 让父窗口重新要求孩子画，C 依次 PAINT、ERASEBKGND | 没有用真实父线程跑 resize、hide、show、minimize、restore，父端激活次序、最小化坐标、隐藏命中和各次空消息待核 |
| 57–63 | 旧父 A，换到 B，左边 505。第 59 行消息逐项相同 | 第 58 行 A 失焦后 A、S、B 的重画顺序要靠父端取消息。子表和父表只核了父句柄与位置 |
| 64–70 | 旧父 B，摘回桌面，左边 25。第 66 行的 KILLFOCUS 在第一条 WINDOWPOSCHANGED 后 | 第 65 行 B 的重画、提到前面和两次 SETFOCUS 没有完整复现，双表不能给出前台切换次序 |
| 71–77 | 旧父桌面，挂回 A，左边 125，顺序 CS。第 73 行先 PAINT 后 ERASEBKGND | 第 72 行 A 和 S 的重画没取，没逐字段核桌面兄弟和命中 |
| 78–81 | 单独走孩子两步销毁，核到 DESTROY、NCDESTROY | 没走 A.CLOSE 到另一线程收信的全过程。第 79 行只在诊断中接受已见的两个快照，不改 small.sh 计分 |
| 84–95 | 从不感知的孩子调用 SetParent 返回桌面，线程和窗口都改用父窗口的感知 | 隐藏窗口测试，没跑原有顶层弹窗抢焦点及重新显示那一串，也没实测 96 DPI 的返回值 |
| 96–98、103–105 | 撤掉子表后 A、S 留下。撤掉父表后 C 只收 NCDESTROY，句柄失效 | 用表消失模拟进程退出，没量实际进程锁释放时机或第 96 行 A、S 的四条重画消息 |

以下摘自最终的测试输出。宿主 9 项含原有转交和台子测试。窗口表 98 项通过，忽略的计时题另跑了。格式检查、x86_64 宿主构建及两个库的 Clippy 通过。加上 --tests 的 Clippy 停在未改动的 paint/bitmap/text.rs:547，报 `using chunks_exact with a constant chunk size`。未跑整仓检查。

```text
test calls::family::tests::create_click_close ... create/helper C.NCCREATE C.CREATE C.size C.MOVE C.show C.WINDOWPOSCHANGING C.ERASEBKGND C.WINDOWPOSCHANGED C.PAINT
test calls::family::tests::farchild ... clip/pixels 00ff00 ff0000 ff0000
no-siblings/pixels 00ff00 00ff00 ff0000
no-children/pixels 0000ff 0000ff 0000ff
change/helper C.hide C.WINDOWPOSCHANGING C.WINDOWPOSCHANGED C.WINDOWPOSCHANGING C.WINDOWPOSCHANGED C.MOVE C.show C.WINDOWPOSCHANGING C.ERASEBKGND C.WINDOWPOSCHANGED C.PAINT
drop/helper C.hide C.WINDOWPOSCHANGING C.WINDOWPOSCHANGED C.KILLFOCUS C.WINDOWPOSCHANGING C.WINDOWPOSCHANGED C.MOVE C.show C.WINDOWPOSCHANGING C.ERASEBKGND C.WINDOWPOSCHANGED C.PAINT
hang/helper C.hide C.WINDOWPOSCHANGING C.WINDOWPOSCHANGED C.WINDOWPOSCHANGING C.WINDOWPOSCHANGED C.MOVE C.show C.WINDOWPOSCHANGING C.WINDOWPOSCHANGED C.PAINT C.ERASEBKGND
test result: ok. 9 passed; 0 failed; 0 ignored; 0 measured; 788 filtered out; finished in 0.36s
test result: ok. 98 passed; 0 failed; 1 ignored; 0 measured; 913 filtered out; finished in 1.94s
子窗口=false 建完拿走中位数 1674 纳秒
子窗口=true 建完拿走中位数 1754 纳秒
test window::tests::far_child_cost ... ok
```

### 普通窗口的系统调用

改前 e802599b 和改后用同一个单进程探针。隐藏的本地弹窗里创建并销毁孩子、水平挪弹窗、空队列 PeekMessage，分别每批 500 次。Mac 读整个子进程的 PROC_PIDTASKINFO，相邻两次管道交接作差。各跑 6 批，去掉第一批取中位数。下列三列是每批 Unix 次数、每批 Mach 次数、每次操作纳秒数，后面是五批原数。

```text
before create 8 0 89580 [(8, 0, 91594), (6, 0, 88470), (8, 0, 89580), (9, 0, 92440), (7, 0, 89036)]
before move 5 0 30452 [(4, 0, 30588), (5, 0, 29546), (7, 0, 30986), (5, 0, 30264), (5, 0, 30452)]
before peek 5 0 1292 [(5, 0, 1210), (4, 0, 1206), (7, 0, 1292), (6, 0, 1362), (4, 0, 1356)]
end create 7 0 88688 [(6, 0, 89530), (7, 0, 88688), (9, 0, 88688), (7, 0, 88530), (7, 0, 88412)]
end move 5 0 30554 [(5, 0, 30910), (7, 0, 30524), (5, 0, 30636), (5, 0, 30554), (5, 0, 30424)]
end peek 4 0 1332 [(4, 0, 1332), (4, 0, 1296), (3, 0, 1334), (4, 0, 1350), (4, 0, 1330)]
```

无跨进程父子时查父线程在窗口表同一把锁里完成，取消息只读标志，没添进程查询、定时唤醒或收图线程。计数包含管道和后台线程，会波动。中途一版挪窗有一批读到 4 次 Mach 调用。最终版三项中位数没增加，不能用进程累计数证明每一趟都没有额外调用。计时也包含同步，不能据此说提速。

[测量程序](../../base/tests/farchild-cost.c) 把实测时的两份源码收在一起，补了出错检查。两端均已编过。复测沿用下文的环境和 SHOT_BASE、SHOT_RT，每版另建 KEAINIE_HOME。

```sh
nice make -j 4 -f - <<'MAKE'
all: cost reader
cost:
	x86_64-w64-mingw32-gcc -O2 -Wall -Wextra -Werror base/tests/farchild-cost.c -o target-cx/farchild-cost.exe -luser32
reader:
	cc -O2 -Wall -Wextra -Werror base/tests/farchild-cost.c -o target-cx/farchild-count
MAKE
export KEAINIE_HOME="$(mktemp -d "$PWD/target-cx/count.XXXXXX")"
export TMPDIR="$KEAINIE_HOME" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US
target-cx/farchild-count "$SHOT_BASE" --ntdll-start "$SHOT_RT/lib/wine/x86_64-windows/ntdll.dll" "$PWD/target-cx/farchild-cost.exe"
```

## 第一轮记录和复测环境

双表测试能枚举到另一进程的孩子和下一层孙窗口。无窗口台子的显卡验收没成，建子窗口过了，随后 D3D11 返回 80070057，没拿到图。真 Windows 和真窗口都没跑。分工见 [ADR 0352](../adr/0352-farchild.md)。

### 在真 Windows 补问

微软 Window Features、SetParent、AttachThreadInput 和 IDXGIFactory::CreateSwapChain 没有给出这组操作的完整消息次序和屏幕取色。两份题各自开第二个进程，桌面设 1024×768，保持在前台，不要点鼠标或按键。分别在 Windows 终端运行，等上一份结束再跑下一份。

```powershell
.\farchild.exe > farchild.txt
.\farswap.exe > farswap.txt
```

- [farchild.c](../../tools/nt-answers/farchild.c) 用 A、B 表示父窗口，S 是本地兄弟，C 是另一进程的孩子。看两边报出的树、命中、位置和先后。每行的 main、helper 各自有序，两行之间不能推断谁先到。reverse 一轮由 helper 建父窗口。程序只结束自己从 CreateProcess 拿到的辅助进程。
- 对照 clip、no-siblings、no-children 的三个屏幕点。看点击后两边的焦点、活动窗口，第一次解除输入关联能否成功，再关联和解除有何变化。busy/before-pump 表示父窗口暂停取消息期间孩子是否已答。另看父窗口移动、改大小、藏、最小化、关闭和两端突然退出。dpi 两轮各开一个默认感知的辅助进程，分别对比 SetParent 和直接建孩子前后的感知。click skipped、no-answer 或建窗失败不能算测到了后续行为。
- [farswap.c](../../tools/nt-answers/farswap.c) 在对方的 HWND 上分别试 DISCARD、SEQUENTIAL、FLIP_SEQUENTIAL 和 FLIP_DISCARD。每次换新窗口。记 CreateSwapChain、Present、ResizeBuffers 的 HRESULT 和客户区、后备缓冲的大小。屏幕颜色是 GetPixel 的 00BBGGRR，先画绿，再从 200×120 改到 240×160 画红。device 或 factory 失败时没有交换链结论。
- 两份题都不印句柄、进程号、线程号和时间。请保留原始输出，包括失败行。

在仓库根目录用本地 MinGW 重编，产物在 target-cx。下列环境也用于后面的离线测试。

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_BUILD_JOBS=4
mkdir -p "$CARGO_TARGET_DIR"
export KEAINIE_HOME="$(mktemp -d "$CARGO_TARGET_DIR/farchild.XXXXXX")"
export KEAINIE_BASE_HEADLESS=1 TMPDIR="$KEAINIE_HOME"
nice make -j 4 -f - <<'MAKE'
all: tree swap stage
tree:
	x86_64-w64-mingw32-gcc -O2 -Wall -Wextra -Werror tools/nt-answers/farchild.c -o target-cx/farchild.exe -lgdi32 -luser32
swap:
	x86_64-w64-mingw32-gcc -O2 -Wall -Wextra -Werror tools/nt-answers/farswap.c -o target-cx/farswap.exe -ld3d11 -ldxgi -ldwmapi -lgdi32 -luser32
stage:
	x86_64-w64-mingw32-gcc -O2 -Wall -Wextra -Werror base/tests/stage-shot.c -o target-cx/shot.exe -lgdi32 -luser32 -ld3d11 -ldxgi
MAKE
```

三份都编过。沙盒不许调整优先级，nice 自己继续执行了后面的命令，没有提权。实际输出首行如下。

```text
nice: setpriority: Operation not permitted
```

### 第一轮双表测试

同一台 Mac、同一工作目录，Rust 用仓库钉的版本。窗口表测本机架构，宿主测 x86_64-apple-darwin，无调试符号。没有另查机器型号、系统版本和负载。改前先加双表题，复现本地只能看到一个孩子。改后要求两边同序、祖先相同，提到顶后点到孙窗口，拆下后回到本地查询，进程消失后不再枚举其窗口。

```text
assertion `left == right` failed
  left: [65570]
 right: [65570, 65696, 65572]
test window::tests::far_child_tree ... FAILED
```

```sh
(
  cd base || exit 1
  nice cargo fmt --all --check &&
  nice cargo clippy --offline -j 4 -p base-host -p base-nt --lib -- -D warnings &&
  nice cargo clippy --offline -j 4 -p base-host -p base-nt --lib --target x86_64-apple-darwin -- -D warnings &&
  nice cargo build --offline -j 4 -p base-host --target x86_64-apple-darwin --lib --bin keainie-base &&
  nice cargo test --offline -j 4 -p base-host --lib --target x86_64-apple-darwin -- calls::family:: calls::abroad:: calls::stage::shot::tests:: --test-threads=1 --nocapture &&
  nice cargo test --offline -j 4 -p base-nt --lib -- window:: desk:: --test-threads=1 &&
  nice cargo test --offline -j 4 -p base-nt --lib far_child_cost -- --ignored --nocapture
)
```

far_child_cost 每轮做 20000 次本地建窗再移除，取九轮中位数。依次是改前、第一版和复测。复测两项都慢了，所以把建窗和移除时整张牌是否相同的检查省掉。占段时已经修好了上一个进程可能没写完的牌，换句柄时内容必定变。

```text
子窗口=false 建完拿走中位数 2320 纳秒
子窗口=true 建完拿走中位数 2468 纳秒
子窗口=false 建完拿走中位数 2299 纳秒
子窗口=true 建完拿走中位数 2453 纳秒
子窗口=false 建完拿走中位数 2382 纳秒
子窗口=true 建完拿走中位数 2513 纳秒
```

窗口表测试把两个过滤词放在 `--` 后面交给测试程序。先前放在 Cargo 参数里时只报了 `error: unexpected argument 'desk::' found`，那次没有运行窗口表测试。以下是实际运行的摘录。

```text
test window::tests::far_child_tree ... ok
test window::tests::walking_ones_own_children_does_not_look_abroad ... ok
test result: ok. 98 passed; 0 failed; 1 ignored; 0 measured; 913 filtered out; finished in 2.19s
test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 791 filtered out; finished in 0.29s
子窗口=false 建完拿走中位数 1711 纳秒
子窗口=true 建完拿走中位数 1840 纳秒
test window::tests::far_child_cost ... ok
```

最后给查祖先和裁剪加了遍历上限，让普通 WindowFromPoint 沿用一次读到的牌，再跑一遍。格式检查、本机和 x86_64 的 Clippy、x86_64 构建通过。以下分别是构建、台子合成、窗口和共享桌面、普通建窗的结果。

```text
    Finished `dev` profile [unoptimized] target(s) in 31.03s
test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 791 filtered out; finished in 0.30s
test result: ok. 98 passed; 0 failed; 1 ignored; 0 measured; 913 filtered out; finished in 2.21s
子窗口=false 建完拿走中位数 1675 纳秒
子窗口=true 建完拿走中位数 1803 纳秒
test window::tests::far_child_cost ... ok
```

普通窗口没有接头、收图线程或新端口。基准里另查别的进程是否在的次数为零。只量了窗口表的 add 和 remove，没有跟踪系统调用总数，也没量完整 CreateWindow 和真窗口的耗时。

### 第一轮台子停在哪

沿用 [B170 的五个点](stage-shot.md)。最初用工作目录现有的 cx-things/rt 和本轮的底座跑了 gpu。当时第二个进程只有建好孩子才会调用 D3D11。日志摘录如下。

```text
view 10022 378528 192
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
info:  Failed to set Metal cache path, fallback to system default
err:   Not a DXMT adapter
ready D3D11 80070057
RuntimeError: 进程 94692 已退出 3
```

沙盒拒绝跨进程放句柄。没有重试或绕开。还不能把适配器错误归因到这一项。后面扩充了台子模式，只编了 C、检查了 Python 语法，没再跑进程间的步骤。

## 沙盒外接着验

[0470](../../base/wine-patches/0470-user32-frame.patch) 用本地的 user32.spec 试贴通过。原来的 [0014](../../patches/dxmt/0014-d3d11-foreign-window.patch) 接在 0010 后贴不上。第二轮在本地裁出的交换链源码上按 0010、0014 顺序试贴，已通过。没有按全套顺序编 user32 或 DXMT。用本地 winemetal/Metal.hpp 和新头文件编调用 acceptsWindow 和 WindowView::open 的小程序，两种位数均生成目标文件。完整翻译单元缺头文件，没从外面补源码。

```text
patching file 'user32/user32.spec'
x86_64-w64-mingw32-g++ -std=c++20 -O2 -Isrc/d3d11 -I../../cx-things/dxmt/winemetal -c window.cpp -o x86_64.o
i686-w64-mingw32-g++ -std=c++20 -O2 -Isrc/d3d11 -I../../cx-things/dxmt/winemetal -c window.cpp -o i686.o
../../cx-things/dxmt/d3d11/d3d11_device.hpp:3:10: fatal error: com/com_guid.hpp: No such file or directory
```

沙盒外有完整开发包时，用新的空工作目录跑 `scripts/build-dxmt.sh "$PWD/target-cx/dxmt-full" "$WINE_DEVKIT"`，WINE_DEVKIT 指向本机开发包。脚本会取源码、清理该构建目录里的源码树。验收要看两种位数的 d3d11 都编完。把对应的 winemetal.so、DXMT 和含 0470 的底座 user32 装进测试运行时，SHOT_RT 换成它的绝对路径。两端用同一版底座。

```sh
export SHOT_BASE="$PWD/target-cx/x86_64-apple-darwin/debug/keainie-base"
export SHOT_RT="$PWD/target-cx/rt-farchild"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
work=$(mktemp -d "$PWD/target-cx/answers.XXXXXX")
SMALL_COUNT=1 tools/nt-answers/small.sh "$SHOT_BASE" "$SHOT_RT" "$work" farchild.c farswap.c
python3 -I tools/nt-answers/farchild/compare.py "$work"
```

看每条差异的答案行号、实得行号和完整字符串。small.sh 的分数按重复次数算，比较脚本另看顺序。现有 farchild.c 比这批答案多问了 destroy、recreate、ordinary、dpi/before-create 到 dpi/created、reverse created。脚本会报多行，重建也会影响 close 的上下文。请用当前题再问 Windows 两种位数，特别是直接建孩子时线程感知是否也跟着变。两份答案没覆盖的行为不据此定规矩。

farswap 共 48 行，每种交换方式 12 行。设备、建链、两次 Present 和 ResizeBuffers 都要答 00000000，移动答 1，客户区和缓冲从 200×120 一起变到 240×160。四种方式第一次取色都要看到 `00ff00 cccccc`，第二次都是 `0000ff 0000ff`。未取得底座画面，尤其不能保证首帧右下点相同。请在真 Windows 保持窗口大小不变，把第二点从客户区 (190,110) 向左、向上各移 10 和 20 像素再量一次，并记下屏幕大小，先查清灰色覆盖范围。

再验五点取图。不要沿用计时用的单显示器设置。

```sh
unset KEAINIE_BASE_ONE_DISPLAY
python3 -I base/tests/stage-shot.py child-gdi
python3 -I base/tests/stage-shot.py gpu
python3 -I base/tests/stage-shot.py direct
```

child-gdi 是在对方窗口下面建孩子用 GDI 画，gpu 是建孩子再在自己这边建交换链，direct 是直接用对方的 HWND 建交换链。每轮都应看到 view 和 ready 的进程号不同，out 里没有 missing，最后一行应为

```text
2400 1600 ff0000 00ff00 00ff00 0000ff 0000ff
```

出现 window 1400 就从父句柄和共享牌查起。只有 direct 失败先看 0470 的导出和 0014 是否用上。出现 D3D11 或 Present 错误先保留两端日志。已有 ready 而点色错，再查取图、比例和裁剪。

### 真窗口只由用户在外面试

仍在仓库根目录，沿用上面的 SHOT_BASE、SHOT_RT 和编好的 shot.exe。下面在子 shell 里开真窗口，每次只试一种模式。先跑 child-gdi，接着分别换成 gpu 和 direct。示例等第一行 view 的十六进制句柄，两个程序到期自己退出。

```sh
(
  unset KEAINIE_BASE_HEADLESS KEAINIE_BASE_STAGE
  export KEAINIE_HOME="$(mktemp -d "$PWD/target-cx/live.XXXXXX")"
  export TMPDIR="$KEAINIE_HOME" HOME="$KEAINIE_HOME"
  nt="$SHOT_RT/lib/wine/x86_64-windows/ntdll.dll"
  exe="$PWD/target-cx/shot.exe"
  mode=child-gdi
  "$SHOT_BASE" --ntdll-start "$nt" "$exe" > "$KEAINIE_HOME/view" &
  owner=$!
  for i in {1..400}; do
    hwnd=$(awk '$1=="view" { print $2; exit }' "$KEAINIE_HOME/view")
    if [ -n "$hwnd" ]; then
      "$SHOT_BASE" --ntdll-start "$nt" "$exe" "$mode" "$hwnd"
      break
    fi
    sleep 0.1
  done
  wait "$owner"
)
```

应只有一扇顶层 Mac 窗口，红底、左上偏内一块绿色、蓝色兄弟盖住绿色右下角。画图进程退出后不应留下独立窗口或旧面板。只在真窗口看不到绿块，检查端口注册、贴图格式、呈现回调和 Panel 的位置。当前只接单平面 BGRA8，未验证端口能否在目标系统登记。换到另一个顶层进程后已有交换链还不会自动重接。
