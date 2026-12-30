# 跨屏询问尺寸时又挪窗口（B187）

微软 [GetDpiForWindow](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getdpiforwindow)
规定每显示器感知的窗口按所在屏报 DPI。[WM_GETDPISCALEDSIZE](https://learn.microsoft.com/windows/win32/hidpi/wm-getdpiscaledsize)
让程序指定新 DPI 下的尺寸，[WM_DPICHANGED](https://learn.microsoft.com/windows/win32/hidpi/wm-dpichanged) 再带上建议矩形。
子窗口在父窗[之前](https://learn.microsoft.com/windows/win32/hidpi/wm-dpichanged-beforeparent)和[之后](https://learn.microsoft.com/windows/win32/hidpi/wm-dpichanged-afterparent)各收通知。
[ADR 0339](../adr/0339-per-monitor-dpi.md) 要求从窗口过程回来核对窗口和布局。

## 怎么丢了新 DPI

在 428ff7690 上，主屏一倍、右屏两倍。把一扇隐藏弹窗从主屏挪到右屏，窗口在询问尺寸时把自己再往右挪 40 像素。
窗口表中的位置已经正确，但内部发现正在问同一扇窗，不再问。外层看见位置变了就丢掉整个结果。父子窗都还报 96。
把挪窗改在子窗收到变更前通知时做，子窗还能遇上只有前通知、没有后通知的情形。

[补题](../../tools/nt-answers/multi.c) 的 dpi 是第一扇窗、它的子窗、第二扇窗。ask 是两扇顶层窗收到的尺寸询问总数，
peak 是这些询问最多套几层，msgs 依次是子窗前通知、第一扇窗的变更通知、子窗后通知的次数。以下为改前 64 位节选。

~~~text
nested 1 case=0 live=1 dpi=192,192,96 ask=1 peak=1 msgs=1,1,1 at=1120,120 offer=1120,120,1342,264
nested 1 case=1 live=1 dpi=96,96,96 ask=1 peak=1 msgs=0,0,0 at=1120,120 offer=0,0,0,0
nested 1 case=2 live=1 dpi=96,96,96 ask=1 peak=1 msgs=1,0,0 at=1120,120 offer=0,0,0,0
nested 1 case=3 live=1 dpi=192,192,192 ask=7 peak=7 msgs=1,1,1 at=1144,120 offer=1144,120,1366,264
~~~

第 3 组两窗相互挪动，旧实现只记得正在问的最后一扇窗。第一扇问到一半挪第二扇，第二扇再挪第一扇，就又开始问第一扇。
题里只允许互挪六次，七层是题设限制。没测到崩溃。

## 复核什么

[宿主](../../base/crates/host/src/calls/dpi.rs) 在询问尺寸后、通知子窗后各核对一次。只平移、仍在原目标屏，
就按最后的位置算建议矩形。程序答 TRUE 时仍用它交的尺寸。窗口已销毁、改成子窗、最小化、换了感知或倍数、
换了布局或目标屏、尺寸不同，都不用这份答复。比较宽高先把两端扩到 64 位。

每条线程记住还在问尺寸或通知子窗的各扇窗口。进出时才借用列表，放开后再回调。中途返回也撤掉本次记录。
向父窗发 WM_DPICHANGED 时已经撤掉，程序能再调 SetWindowPos 采纳建议。
第一版只按窗口判断，第 6 组发现第二扇改了第一扇的大小后，新询问被拦、旧答复又失效，64 位第一扇和子窗退回 96。
现在隔着别的窗口时，只合并同一布局、同一屏、原倍数和感知相同、宽高没变的询问。

## 无头台子对照

按[多屏复现命令](multi.md#复现)。本轮为节省构建空间，台子脚本的临时副本从 target-cx/a017 取已编好的程序和库。
同一份 rt，32、64 位依次各跑主一右二、主二右一、主二左一上二。每次单独建家，用完移除。
六组各从 5 个断言失败到 0。除新增记录、断言和汇总外，连同架构和布局名的 416 行前后逐行相同。
新增的 32 行和 3 行重试两种位数一致。两种位数再用 -std=c11 -O2 -Wall -Wextra -Werror 编译，单跑 --nested，合计 70 行与台子逐行相同。下表为每种位数三套布局中倍数不同的三块副屏。上方同倍屏八组都没触发询问。

| 组 | 操作 | 改前 | 改后 |
|---|---|---|---|
| 0 | 直接移到终点 | 3 次都收到 222×144 建议 | 相同 |
| 1、2 | 自己或子窗回调里移到终点 | 6 次都留在旧 DPI | 6 次的矩形、建议和父子 DPI 都与直接移动相同 |
| 3 | 两窗交替挪 | 3 次各套 7 层 | 各 2 层，三扇窗都报新 DPI |
| 4 | 回到原屏，再试一次 | 撤回时不变，重试换到新 DPI | 相同 |
| 5 | 询问里销毁 | 没有变更通知 | 相同 |
| 6 | 第二扇改第一扇大小 | 3 层，新 DPI | 相同 |
| 7 | 第一扇直接改自己大小 | 旧 DPI | 仍待真机 |

~~~text
nested 1 case=2 live=1 dpi=192,192,96 ask=1 peak=1 msgs=1,1,1 at=1120,120 offer=1120,120,1342,264
nested 1 case=3 live=1 dpi=192,192,192 ask=2 peak=2 msgs=1,1,1 at=1128,120 offer=1128,120,1350,264
nested 1 case=6 live=1 dpi=192,192,192 ask=3 peak=3 msgs=1,1,1 at=1120,120 offer=1120,120,1342,264
nested 1 case=7 live=1 dpi=96,96,96 ask=1 peak=1 msgs=0,0,0 at=1120,120 offer=0,0,0,0
result errors=0 changes=4 powers=6 offers=5 menus=2
~~~

通知次数、嵌套层数和精确落点是底座的观察。第 7 组究竟重新询问还是采用别的尺寸，[留给真机](questions-for-windows.md#self-a-017b187)，
没改直接重入改大小的规则。沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。
只验同线程隐藏窗口，未验跨进程、真实屏幕和显卡。
