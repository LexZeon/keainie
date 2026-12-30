# 窗口大乱斗（B220）

2026-12-28，基线 7c8f84439。依据微软 [GetClientRect](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getclientrect)、
[GetUpdateRect](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getupdaterect)、[BeginPaint](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-beginpaint)
及 [ADR 0339](../adr/0339-per-monitor-dpi.md)。三个调用要用同一套客户坐标。真机 [Window/sk_border_only、update_rgn_after_paint](../../tools/nt-answers/window/windows-2025.tsv)
说明只欠边框可能答有、客户区矩形却是空的，画过的区域应当清掉。输入上下文照同卷 Window/as_imc 和 [ime 的 off、restore](../../tools/nt-answers/ime/windows-2025.tsv)。

## 先跨屏，再换父

最初 12 个种子，3、4、6、8、12 在两种位数上分别到第 2、27、21、15、6 步时报更新区越界，都是换父。
把 3 号的第二条线程移到第一条，种子加 0x9e3779b9，前两步就够。主屏一倍，副屏两倍。
两扇顶层窗起初都在主屏。带孩子的那扇挪到副屏，采纳 WM_DPICHANGED 的建议矩形，然后把孩子交给留在主屏的另一扇。
用初编的库分别加 `--keep 1`、`--keep 2` 都能过，合在一起两种位数都失败。节选如下。

~~~text
dpi=192 parent=96
update=0,0,208,152 client=128,96
FAIL seed=2654435772 lane=0 step=2 op=parent line=189 error=0 0 && "update"
~~~

宿主单测把两倍子窗放在一倍屏，改前读到的客户区如下。

~~~text
  left: Rect { left: 0, top: 0, right: 128, bottom: 96 }
 right: Rect { left: 0, top: 0, right: 256, bottom: 192 }
~~~

表里记的已经是窗口自己的像素。GetClientRect 以前按所在屏又除了一次，GetUpdateRect 和画图仍用窗口的单位。
现在混合屏上每显示器感知的调用者问每显示器感知窗口的客户区大小，直接取表里的长度。屏幕坐标和其他感知模式仍用原来的换算。
这只解决内部坐标不一致。换父当下子窗该不该变 DPI、消息次序、窗口的实际大小留给[双屏题](questions-for-windows.md#stressuib220)，没有改这部分行为。

用同一份 `--observe` 题对照初编和修改后的宿主。两种位数相同。下面先旧后新，摘换父后尚未换回的读数。

~~~text
pass=1 dpi=192/96 client=128,96 window=128,96 update=0,0,208,152
paint=0,0,208,152
pass=1 dpi=192/96 client=256,192 window=128,96 update=0,0,208,152
paint=0,0,208,152
~~~

还有一处差别。两倍子窗在一倍父窗上，客户区像素数和桌面上整窗的像素数不同。真机上需要已有两块不同缩放的屏，
主屏和首个非主屏缩放不同。隔离桌面的 cmd.exe 在仓库根运行下行，记录桌面排列、缩放和完整输出，不改系统配置。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -static tools/nt-answers/stressui.c -luser32 -lgdi32 -limm32 -o stressui-%a.exe && stressui-%a.exe --observe > stressui-%a.txt)
~~~

## 怎样复跑

从有本地 rt 的仓库根运行。每批在 target-cx 下建新家，串行起进程，整批结束删家。首次开门也计入单进程 50 秒上限。
两种位数都用 x86_64 宿主。运行器用两块替身屏、固定语言，不调用系统切屏、输入源或鼠标控制。

~~~bash
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target-cx" TMPDIR="$PWD/target-cx/tmp"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
mkdir -p "$TMPDIR"
(cd base && cargo build -j 3 --target x86_64-apple-darwin -p base-host --features ui-audit)
python3 -I -B tools/nt-answers/stressui.py --seed 2654435772 --lanes 1 --steps 2 --verbose
python3 -I -B tools/nt-answers/stressui.py --seed 349 --lanes 1 --steps 2 --verbose
python3 -I -B tools/nt-answers/stressui.py --count 100
python3 -I -B tools/nt-answers/stressui.py --seed 101 --count 10 --lanes 4 --steps 256
~~~

[题](../../tools/nt-answers/stressui.c)用 32 位 xorshift，每线程一条序列。每轮由主线程放行，等全部工作线程交账后才开下一轮。
固定种子能重放动作和参数，不能固定线程在内核里谁先跑。每条线程两扇顶层窗，最多四扇子窗。回调销毁包括私有消息、改位置和改样式。
核对窗口过程收到的建销消息、父子和根、线程、每个输入队列的唯一焦点、更新区和绘制区。计时器必须真的投递，弹出菜单须收到初始化消息。
工作线程各自操作自己的树。输入上下文从默认切到临时、关闭、恢复默认，销毁临时上下文。焦点窗销毁后在 WM_NCDESTROY 清题里的记录。
[运行器](../../tools/nt-answers/stressui.py)可加 `--arch i686` 或 `--arch x86_64`，缩例用 `--steps 15 --keep 13,15` 只做两轮动作，其他轮仍推进随机数并检查。

## 资源核对

借来的 GetGuiResources 没有实现，见[光标题](cursor-frames.md)。ui-audit 只编在另开的测试构建中。
无头时每次查进程句柄顺带写一行，依次为进程句柄、GDI 总数、DC、画布、找不到主人的画布、静态共享图的位图、其余图标及菜单等、窗口。
快照在工作线程都停下时才有意义。拿完一张表再查下一张，不嵌套锁。预热后逐步比总数，窗口表对照题里的窗口和枚举出的辅助窗，线程退出后必须没有窗口和画布，每条线程另少三个句柄。
这是检查计数和归属，不能排除总数没变的对象替换，也不测进程退出后系统回收的内存。

首轮两种位数各有 30 组 GDI 从 29 到 32，60 次都在切输入上下文时。缩到 349 号第一步聚焦、第二步切这个窗口的上下文。下列是预热还没包含聚焦切换时的 64 位读数。

~~~text
ui-audit 13 29 1 2 0 4 0 4
check 13 focus
ui-audit 13 32 1 2 0 7 0 7
check 13 ime
ui-audit 10 32 1 0 0 7 0 0
~~~

三张都是 LR_SHARED 图里仍有引用的位图。保持同一窗口聚焦，单线程只留 1、2、28、132、137、181、243、329、374、382、396、419、481 步，两种位数都只在第一次多出三张，此后 11 次不再增长。
所以改成先在聚焦状态预热，再严格比较 GDI 总数和共享位图数。另用 FindWindowEx(HWND_MESSAGE) 数到输入上下文切换后出现的仅收消息的隐藏窗口，线程退出时也要求清空。

## 本机结果

双位数各跑一遍下表。1～100 号按种子轮换一、二、三、四条工作线程，各 25 组。101～110 号全用四条。
动作只数随机轮，预热和开树另计。每轮一次审计，另有预热、开树、退出各一次。单个进程均在时限内返回，没遇到崩溃、超时或未通过的检查。

| 种子 | 每线程轮数 | 每种位数动作数 | 每种位数审计次数 | 64 位 | 32 位 |
|---|---:|---:|---:|---:|---:|
| 1～100 | 48 | 12000 | 5100 | 100/100 | 100/100 |
| 101～110 | 256 | 10240 | 2590 | 10/10 | 10/10 |

第一批两种位数的动作计数相同。创建含替换原来的窗口，普通动作遇到空槽也会先补建。

~~~text
x86_64 passed=100/100 {'create': 729, 'dc': 694, 'destroy': 707, 'dialog': 684, 'dpi': 721, 'focus': 669, 'ime': 685, 'menu': 704, 'move': 679, 'open': 250, 'paint': 702, 'parent': 717, 'post': 723, 'self': 361, 'self-move': 169, 'self-style': 189, 'send': 710, 'style': 708, 'timer': 730, 'tree': 719, 'warm': 250}
i686 ok 100 4 48 11
~~~

改后两步例在两种位数上的结尾如下。另对这两份短例的第二轮记录逐列加数，分别删去审计行和收尾行。每份原输出通过，十种改动都被判错。

~~~text
ui-audit 10 32 1 0 0 7 0 0
ok 2654435772 1 2 10
ui-audit 11 32 1 0 0 7 0 0
ok 2654435772 1 2 11
~~~

另跑 `python3 -I -B tools/dpi-probe/multi.py`，两位数在 1,2、2,1 上都答
`result errors=0 changes=4 powers=6 offers=5 menus=2`，left-up 都答
`result errors=0 changes=2 powers=3 offers=4 menus=3`。
底座启动报 `底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)`，本次只核同进程。未验跨进程、实际显示器、系统输入法或真 Windows。

## 源码检查

根和 base 各跑 `cargo fmt --all --check`。base 在 x86_64-apple-darwin、aarch64-apple-darwin 各跑
`cargo clippy -j 3 --all-targets --target <目标> -- -D warnings`，再加 `--features ui-audit`，四次通过。
单测开 ui-audit，每个目标各跑 NT 窗口、队列、画图、区域、输入上下文等 251 项，宿主 DPI、摆窗、绘图、菜单、输入上下文及 GDI 等 102 项。
另设 `KEAINIE_BASE_TEST_DISPLAYS=1,2` 各复跑 9 项 DPI。手动计时 far_child_cost、cropped_cost 和 measure 没跑。

~~~text
test calls::dpi::tests::client_pixels_after_reparenting ... ok
test gdi::tests::shared_images_follow_the_generation ... ok
~~~
