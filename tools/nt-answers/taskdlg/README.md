# B156 任务对话框的尺寸、滚动和空转

依据是 [taskdlg.c](../taskdlg.c) 的 [Windows Server 2025 答案](windows-2025.tsv) 和 Learn 的 TASKDIALOGCONFIG、WM_PAINT、RedrawWindow、GetScrollInfo。下面的“改前”和“改后”都是本机底座无窗口运行的结果。没有原软件的消息记录，也还没有第二份题的真机答案。

## 还要问真 Windows

在和原题相同的工作区运行。第一条不带参数的测试已经包含计时组，单独测速度可用 `taskdlg2.exe perf`。

```sh
gcc -O2 taskdlg2.c -o taskdlg2.exe -lcomctl32 -lgdi32
gcc -O2 taskpaint.c -o taskpaint.exe -luser32
./taskdlg2.exe
./taskdlg2.exe paint
./taskpaint.exe
```

- 0～9 问正文从短到长、按内容定宽和指定宽度。10～25 问展开、收起、页脚、空详情、链接和宽度同时指定时的优先顺序。26～29 问两段都要滚、中文换行和一整段连续文字。30 预热，31～33 各一万行。
- `题号/阶段/序号` 的序号 0 是顶层，余下按 EnumChildWindows 顺序列出。记录类名、控件号、可见性、样式、字数、左上宽高和滚动范围。顶层用屏幕坐标，子孙都相对对话框客户区。阶段 0 是初始状态，1、2 是两次切换后。没有独立按钮时试助记键 D，`missing` 表示没收到切换通知，不能把它算成切换成功。
- 要核对的还有宽度小于默认值时是否夹住、展开后收起是否回到原位置、两段长文怎样分高度、每次切换是否记住滚动位置。若系统把几个元素画在同一个 HWND 内，枚举只能看见这个 HWND。

## 尺寸

原题 112 行，按 small.sh 的办法逐行比，改前 72 行相同，改后两个位数都是 102 行相同。28 组的 `fits` 从 16 组为 1 变成全部为 1，全部 `calm` 仍通过。b2b1919b 在 small.txt 登记的下限是 105，与这里的 102 不同。合并树复查仍保留 105。摘录如下。

```text
0/size	366 146
1/size	366 176
2/size	366 296
3/size	587 596
4/size	786 768
5/size	1024 768
13/size	601 621
22/size	371 331
23/size	606 631
31/size	434 156
36/size	446 156
```

九行高度碰到工作区上限，真机是 720，本机 GetMonitorInfoW 报 768。另有 22 真机是 374×331，宽差 3。自动宽度按 3/4、13/14、23/24 的宽度平方随未折行文字高度的变化估算，尚不知真机对任意字体和行长的算法。0230 先扣掉外框、按钮等空间，再给正文和详情分配高度。新题 12 的两次切换如下。收起后左上角仍在工作区原点，这一点待真机核对。

```text
12/0/0	#32770 id=0 visible=1 style=14c802c4 length=5 rect=329,306,366,156 scroll=0,0,0,0
12/1/0	#32770 id=0 visible=1 style=14c802c4 length=5 rect=0,0,1024,768 scroll=0,0,0,0
12/2/0	#32770 id=0 visible=1 style=14c802c4 length=5 rect=0,0,366,156 scroll=0,0,0,0
```

## 空转

Learn「WM_PAINT」说内部重画只来一次。没有更新区时程序可以不调 BeginPaint。底座原先在 BeginPaint 等处才清掉内部重画标志。取走消息后这个标志还在，队列就一直生成 WM_PAINT，排在它后面的计时器也拿不到。

[taskpaint.c](../taskpaint.c) 的高度取 300、13413、40000。样式位 1 表示有标题，2 表示右边有滚动条，4 表示传入已经销毁的所有者。失效的所有者得到 `failed 1400`。其余 12 组光改高度和样式没有重现空转。每组只请求一次内部重画，都能取到测试上限 64 条。下面是 587×13413、无标题、有滚动条的改前和改后输出。末位 2 是内部重画，1 是有更新区，3 是两者都有。有更新区的故意取两次才派发，确认没吞掉还要画的部分。

```text
13413/2/size	587 13413
13413/2/2	seen=2 paint=64 pending=0
13413/2/1	seen=2 paint=2 pending=0
13413/2/3	seen=2 paint=2 pending=0

13413/2/size	587 13413
13413/2/2	seen=2 paint=1 pending=0
13413/2/1	seen=2 paint=2 pending=0
13413/2/3	seen=2 paint=2 pending=0
```

[taskdlg2.c](../taskdlg2.c) 的 paint 模式在第 13 组任务对话框上装一个只在更新区为空时略过绘制的窗口过程，主动请求一次内部重画。两个位数的改前、改后分别是

```text
paint/internal	count=64 pending=0
paint/internal	count=1 pending=0
```

修正在底座 Rust 队列，系统生成的 WM_PAINT 真正取走时才消耗内部重画。只看不取、程序自己投递的消息不碰它，边框和更新区另算。这个复现需要上述附加条件，不能由此断定原软件的空转也是这个原因。

## 一万行

同一份题和同一台机器，先用一行预热。QueryPerformanceCounter 从调用 TaskDialogIndirect 前量到 TDN_CREATED，造字、读回和滚动都不计入。三次原始结果按微秒记。

| 位数 | 改前 | 改后 | 中位数变化 |
|---|---|---|---|
| 64 | 4657、3933、3867 | 2004、1815、1738 | 3.933 → 1.815 毫秒 |
| 32 | 5428、4720、5001 | 2722、2592、2463 | 5.001 → 2.592 毫秒 |

改前只读到 32766 个字符。改后保留原串，普通拉丁文本一次取字宽，不需要折行就复用这次测量。两个位数都读回全部文字，SB_BOTTOM 到最后一页。这里验的是字串和滚动位置，没有看屏幕，也没有真 Windows 计时可比。带链接和复杂排字的长文没有计时。

```text
31/0/3	Static id=0 visible=0 style=50000000 length=32766 rect=9,62,398,12825 scroll=0,0,0,0
31/0/3	Static id=0 visible=0 style=52210100 length=768890 rect=9,73,1000,612 scroll=0,150014,612,0
31/end	length=768890 got=768890 equal=1 pos=149403 last=149403
```

## 本地检查

0230 在原 taskdialog.c 上重新打过，和实际编的文件逐字节相同。两种位数的 comctl32_v6.dll 和三份题都编过。底座 x86_64 的 release 构建和 paint_order 单测通过。运行限制和可完成的单测输出如下。

```text
test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 958 filtered out; finished in 0.00s
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
```

沙盒没允许调优先级和跨进程放句柄，命令本身继续运行。后来在工作目录内的临时 HOME 下运行 cargo fmt 和 base-nt 全库单测时，rustup 尝试同步工具链，报 `dns error: error resolving DNS: failed to lookup address information: nodename nor servname provided, or not known`，这两项未完成。没有提权，没有跑全仓 scripts/check.sh。

## 真 Windows 问回来以后（2026-12-27）

`taskdlg2.c` 1048 行、`taskpaint.c` 60 行问过了。34 种对话框的外框大小现在只差一种 1 像素（桌面宽不一样的不算）。里面的控件不比：真 Windows 整块用一个 DirectUIHWND 画，我们是一个个控件。改了四处：

- 收着的时候也把展开的字算进宽度，点开、收起宽度不变（按内容定宽又放在页脚里的除外）。
- `cxWidth` 的单位是系统字体的对话框单位（`GetDialogBaseUnits`），再加两边的框：300 答 606。
- 展开的字放在页脚里、又没有页脚的，收着时不留那一截。
- 内部重画只看不取（`PM_NOREMOVE`）也算用掉：头一回看得到，第二回就没有了。先前猜的是取走才算。

一万行的正文真 Windows 开出来要 4.4 秒，我们 4 毫秒以内。
