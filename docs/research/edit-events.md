# 单行编辑框的值和插入符事件（B139①）

[真 Windows 2025 的 64 位](../../tools/nt-answers/events/windows-2025.tsv)和[32 位](../../tools/nt-answers/events32/windows-2025.tsv)
在 Events/edit 一行的次序相同。[原题](../../tools/nt-answers/events.c)用进程内的异步钩子，
给普通单行编辑框初值 c，换成 abc，打 x，选中头两个字，再销毁。
按微软 [Event Constants](https://learn.microsoft.com/windows/win32/winauto/event-constants) 和
[Object Identifiers](https://learn.microsoft.com/windows/win32/winauto/object-identifiers)，
值变化用客户区（−4），插入符另有对象号（−8）。孩子号都是 0，事件里不带文字。

| 操作 | 真机次序 | 原底座缺的 |
|---|---|---|
| 建窗 | 值、建窗、显示窗口 | 值 |
| 拿焦点 | 焦点、建插入符、挪、显 | 无 |
| 换整串 | 值、藏、显 | 三件全缺 |
| 打字 | 藏、挪、显、值 | 只报了挪 |
| 选区 | 藏、挪、显 | 只报了挪 |
| 销毁 | 藏窗口、藏插入符、毁插入符、父窗获焦、毁窗口 | 无 |

[补丁 0536](../../base/wine-patches/0536-user32-edit-events.patch) 改 user32 的单行框。
整串写入完成和编辑提交各在自己的位置报值，选区移动只管插入符。实际调用
[HideCaret](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-hidecaret) 和
[ShowCaret](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-showcaret) 配对。
同步回调能换掉文字、焦点和字体，回来再看选区和窗口是否还在。每次控件重建插入符都换号，外层只补自己藏的一层。
没有给多行和第六版套这个次序。整串相同按原串比较，不涵盖强制转大小写后才相同的情形。

[ADR 0328](../adr/0328-resident.md) 和微软 [SetWinEventHook](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-setwineventhook)
说明另外一个进程也可以异步听。[共享表](../../base/crates/host/src/shared/events.rs)在原来十一位后追加焦点、值两位。
[插入符](../../base/crates/host/src/calls/paint/caret.rs)在只有别的进程订阅时也记旧状态，释放队列锁后按原路发通知。
本机测试用同一张表的两个打开分别订阅和写入，焦点、藏、挪、显、值的订阅位数先是 3，改后是 5。
逐次断言尾号前进一位、撤销后掩码归零。未测真正的跨进程接收。

## 单屏无头实测

基线 62e40d04c，x86_64 调试宿主，本地两种位数 user32。只在工作树内用已有 Wine 构建目录重编 edit.o 和对应的库。
补丁在原文件副本回放后 cmp 相同。events.c 的临时副本只省 main 最后调用 elsewhere 的一行。
前后两种位数各 23 行，与各自真机答案逐行相同的从 15 到 16。每份只变 Events/edit。摘录如下，先旧后新。

~~~text
text: - char: k:800b:-8:0 select: k:800b:-8:0
text: k:800e:-4:0 k:8003:-8:0 k:8002:-8:0 char: k:8003:-8:0 k:800b:-8:0 k:8002:-8:0 k:800e:-4:0 select: k:8003:-8:0 k:800b:-8:0 k:8002:-8:0
~~~

另加 events.c 的 edit 参数，沿用同一段操作和真机答卷，单列两条 1/1，原整卷的底未改。
直接从空线程开始少一次获焦时的挪动。原卷 Events/kid 销毁插入符前把它放在 (5,3)，
Window/mo_caret 也说明位置在线程里留着。单跑时先建立同样的起点，两种位数才都与原卷逐字相同。

[补题](questions-for-windows.md#self-a-032b139)两种位数各 24 行，输出相同。
四个回调时机各试五种动作，逐行检查销毁后无窗口、重选保留 1 到 3、失焦后没有插入符、
换字体后主动显示才发 SHOW、重设后保留 second。两份各过 20 组。这些是本地检查，真机次序待答。
第六版整串换字在本机报两次值，普通多行框没报值，均留给真机核对。

另用本轮底座和库跑下列相邻题。SMALL_JOBS=1，SMALL_STRICT=1。共 16 份，得 2449，原底 2449。底是回归下限，仍有未对上的真机行。

| 题 | 得（同一题两种编法按 64、32 位列） |
|---|---|
| breakproc、changeseen、comboitem | 366、366 和 138、138 和 414、414 |
| caret、ends、hidden、scrollmargin | 各一份，依次 52、72、16、30 |
| relayout、scroll | 各 16、16 |
| sequence | 188、191 |

## 沙盒外复验

在有 night-tools、Wine 构建目录和 rt 的干净 Mac 验收副本根运行。脚本会换入两种位数的 user32。
本轮沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。
未跑跨进程部分，未改整卷下限。验收时 events.c 整卷应各至少 16 行，另两份 edit 参数各 1 行。
看 Events/abroad 和 resident-events 的次序及过滤。另用同一环境里的辅助程序订阅目标进程的
EVENT_OBJECT_FOCUS 到 EVENT_OBJECT_VALUECHANGE 以及插入符的 SHOW、HIDE，确认只在另一进程装钩子时也能收到表中事件。
真实桌面上看选区移动、快速连续打字、换焦点后有没有残留插入符。

~~~bash
set -euo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 SMALL_JOBS=1 SMALL_STRICT=1
mkdir -p "$CARGO_TARGET_DIR"
KEAINIE_HOME=$(mktemp -d "$CARGO_TARGET_DIR/edit-events.XXXXXX")
export KEAINIE_HOME
trap 'rmdir "$KEAINIE_HOME"' EXIT
bash night-tools/dll.sh user32
bash night-tools/small.sh events.c resident-events.c edit/caret.c edit/changeseen.c edit/scroll.c edit/sequence.c edit/comboitem.c edit/relayout.c edit/hidden.c edit/breakproc.c edit/ends.c edit/scrollmargin.c
~~~
