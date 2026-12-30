# 多屏、换分辨率和唤醒（B187）

依据见 [ADR 0339](../adr/0339-per-monitor-dpi.md)。微软 MonitorFromPoint、MonitorFromRect、MonitorFromWindow 按屏幕位置、交集和标志选屏。
最小化按最小化以前的位置。EnumDisplayMonitors 给裁剪后的交集。WM_DISPLAYCHANGE 带色深、宽和高。
WM_DPICHANGED 给建议矩形，程序可以另定。下面的次序和精确落点是底座输出。没有真 Windows 多屏对照的地方见[补问](questions-for-windows.md#multib187)。

## 复现

以 4664e9d1 为起点。在本克隆根目录用提供的 rt，底座为 x86_64，题各编 x86_64 和 i686。
[脚本](../../tools/dpi-probe/multi.py)每组在 target-cx 下新建 KEAINIE_HOME、台子和临时目录，用完删除。
[新题](../../tools/nt-answers/multi.c)只在台子上开窗口。没有请求系统休眠、设置显示模式或移动真实鼠标。

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_NET_OFFLINE=true
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US
mkdir -p "$CARGO_TARGET_DIR/tmp"
export TMPDIR="$CARGO_TARGET_DIR/tmp"
(cd base && cargo build -j 3 -p base-host --target x86_64-apple-darwin) && python3 -I -B tools/dpi-probe/multi.py
```

台子命令 screens 发布指定布局并显式通知。resume 用已有的 NSWorkspace 回调依次送睡前、自动恢复、屏幕醒来三次事件。
此时 KEAINIE_BASE_TEST_DISPLAYS 的启动值代表醒来后查到的显示器，和上一次 screens 给出的布局可以不同。
每步等窗口消息，最多等 2.5 秒，再观察 80 毫秒有没有多送。操作系统本身没有睡过去。

## 恢复后读到的旧布局

先只加台子入口。在两种位数的 1,2 和 2,1 上，显式换成单屏 2 以后，不另外发屏幕参数变化，直接模拟唤醒。
旧实现收到了三个电源事件，仍然报单屏。1,2 的第一轮输出节选如下。

```text
power 4 width=2400
power 18 width=2400
power 7 width=2400
FAIL 179 changes==d && powers==p
FAIL 180 GetSystemMetrics(0)==width && GetSystemMetrics(SM_CMONITORS)==monitors
enum 0 \\.\DISPLAY1 primary=1 rect=0,0,2400,1600
```

现在在自动恢复、用户回来两个时点重读布局。第一个读到变化的入口更新快照、放锁、通知窗口。
下面是 1,2 的一次运行。恢复后主屏宽 1000，窗口在右屏上，DPI 192。第二轮恢复看到同一布局，计数没有再涨。
三次电源事件连续入队，睡前消息处理时可能已经读到新值。没有依赖这个时机。

```text
display top 32 1000x800 dpi=192 rect=1120,100,1342,244
power 18 width=1000
power 7 width=1000
```

| 初始布局 | 换屏顺序 | 每种位数的显示消息 | 电源消息 | DPI 建议 | 菜单 | 失败 |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| 1,2 | 2,1 → wide → 2 → 恢复两轮 | 4 | 6 | 5 | 2 | 0 |
| 2,1 | 2,1 → wide → 2 → 恢复两轮 | 4 | 6 | 5 | 2 | 0 |
| left-up | 2 → 恢复一轮 | 2 | 3 | 4 | 3 | 0 |

显式屏幕参数通知即使宽高相同也走原路径。表里统计顶层窗口。测试还核对了消息中的 32 位色深、宽高和当时主屏指标。
新增的跨屏往返使最终题比改前多两次 DPI 建议。

## 选屏、菜单和落点

三屏的回调次序为主、左、上。按接缝裁剪后依次得到 0、1 和 0、2。等面积时本次选主屏，多出一列或一行就选交得多的。
检查了每屏左上和右下最后一个像素、屏外三种回退、最小化时选屏。子窗口移到父客户区 (17,19)，以子客户区 (7,9)
为菜单锚点，在 WM_ENTERIDLE 用 GetWindowRect 和 GetMenuItemRect 读实际菜单和首项，再用 EndMenu 关掉。

```text
enum 1 \\.\DISPLAY2 primary=0 rect=-800,200,0,800
enum 2 \\.\DISPLAY3 primary=0 rect=400,-1200,2000,0
visit 1 dpi=96 top=-680,300 child=-663,319 pt=-656,328
menu at=-656,328 popup=-656,328,-536,356 item=-653,331,-539,353
visit 2 dpi=192 top=520,-1100 child=537,-1081 pt=544,-1072
menu at=544,-1072 popup=544,-1072,778,-1022 item=547,-1069,775,-1025
```

普通窗口跨屏时由 WM_GETDPISCALEDSIZE 指定 222×144，检查了建议大小。最大化跨屏时程序主动给目标工作区，
收到建议后仍选目标工作区。1,2 往返后回到原来普通位置。第一条建议比工作区大，是否应该再缩放待答，没改算法。

```text
offer 192 rect=1000,0,4200,2400
cross 1 zoom=1 dpi=192 rect=1000,0,2600,1200
offer 96 rect=0,0,500,400
cross 0 zoom=1 dpi=96 rect=0,0,1000,800
cross restore=80,80,260,200
```

右屏最大化时加宽主屏，窗口跟到 x=2400。拔右屏后主屏接住最大化窗口。2,1 还原矩形右边到 2684，仍有部分在屏上。
三屏那组拔掉左、上两屏，原本在上方的普通窗口整扇移回 (0,0)。

```text
display top 32 2400x1600 dpi=96 rect=2400,0,3200,600
display top 32 2400x1600 dpi=192 rect=0,0,2400,1600
restore rect=2240,200,2684,488
display top 32 2400x1600 dpi=192 rect=0,0,222,144
```

还跑了[原双屏题和画点题](hidpi.md#⑨-一倍和两倍屏之间拖动)，两种位数的隐藏窗口题和 64 位画点题通过。
沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。只验同进程。
实屏时序、CoreGraphics 短暂读不到显示器、跨进程和 GPU 画面均未验。
