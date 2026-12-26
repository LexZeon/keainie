# 带字的消息在 A 版和 W 版之间怎么换

窗口过程收 A 版（代码页的字节）还是 W 版（UTF-16）的字，消息是另一版的时候由 user32 换（文档「Conventions for Function Prototypes」「CallWindowProcW」）。
换在两张表里：借来的 user32 的 `winproc.c`，`WINPROC_CallProcAtoW`（发来的是 A 版、过程收 W 版）和 `WINPROC_CallProcWtoA`（反过来），改动是补丁 0034。
下面每一格都问过真 Windows（Server 2025，64 位和 32 位的程序；`windows-2025.tsv`、`../small32/ansimap.windows-2025.txt`），题是 `../ansimap.c`，行名写在括号里。
「同」是底座和真 Windows 一样；不一样的写明白差在哪、为什么。

## 取字：给过程多少地方，答多少

数都是「字」：A 版的是字节数，W 版的是 UTF-16 的个数，都算上结尾的 0。

| 消息 | A→W 告诉过程 | W→A 告诉过程 | 装不下、答得怪的时候 | 底座 |
|---|---|---|---|---|
| WM_GETTEXT（`Out/*_GETTEXT_*`） | 原数 | 两倍（一个字最多两个字节） | 照放得下的给、答放了几个；过程答 0 给空串；说有 0 的一个字不碰 | 同。真 Windows 上 W→A 只有 1、2、4 个地方时不放结尾的 0，底座总放，少给一个字 |
| WM_ASKCBFORMATNAME（`Out/*_ASKCBFORMATNAME_*`） | 原数 | 原数，不加倍 | 同上；说只有 0、1 个地方时真 Windows 不发给过程 | 同，只是 0、1 也发，过程多看见一条，答的一样 |
| EM_GETLINE（`Line/*`；头一个字里放着地方的大小） | 原数 | 原数 | 答 0 也把缓冲开头清 0；0x8000 以上 W→A 当 0；A→W 只有 0、1 个地方，W→A 只有 0 个时不发 | W→A 说两倍：照原数，一行中文只取得回一半。地方少的也发，过程多看见一条。别的同 |
| LB_GETTEXT、CB_GETLBTEXT（`Item/*`） | 先问长度，照它要地方，再取 | 同左 | 长度答 -1（没有这一项）就答 -1，不取、缓冲不碰；取答 -1 也一样；取答 0 给空串 | 同。真 Windows 问长度时又取一遍（`Len/*`），底座只取一遍；缓冲给空指针时真 Windows 答 -1，底座照样交给过程 |

答得比放的还多（`*_说50`、`*_说2000`、`*_说-1`）：真 Windows 夹到「地方加 2」（60 答 62、两倍的 120 答 122），底座夹到地方减 1，两样都不越界。
说有 0x7fffffff 以上的地方（`Huge/*`）：隔着一层另一版的过程，真 Windows 答 0、一个字不给；底座照字的长度要地方，全给。编辑框、RichEdit 直接收到的，两边都给（`../ansiold.c` 的 `Edit/`）。

## 问长度

| 消息 | A→W、W→A | 底座 |
|---|---|---|
| WM_GETTEXTLENGTH（`Len/*_GETTEXTLENGTH_*`） | 过程答 0、-1 就照答；别的按答的数加 1 要地方，发一条 WM_GETTEXT 把字取来，数换过以后有几个 | 同。W→A 按「答的数乘这个代码页一个字最多几个字节，加 1」要地方：RichEdit 答的是字数不是字节数，照原数加 1 只要有一个中文字就装不下、答 0。西文的机器上和真 Windows 是同一个数 |
| LB_GETTEXTLEN、CB_GETLBTEXTLEN（`Len/*`） | 一样，取字用 LB_GETTEXT、CB_GETLBTEXT | 同 |
| 上面两条，列表不存字（自绘又没有 HASSTRINGS） | 答一个指针的大小：64 位 8，32 位 4 | 照过程答的（系统的列表框本来就答这个数） |

## 带去的字

| 消息 | 换不换 | 空指针 | 底座 |
|---|---|---|---|
| WM_SETTEXT、WM_SETTINGCHANGE、WM_DEVMODECHANGE、EM_REPLACESEL、CB_DIR、LB_DIR、LB_ADDFILE（`In/*`） | 都换 | 原样 | 同 |
| CB_、LB_ 的 ADDSTRING、INSERTSTRING、FINDSTRING、FINDSTRINGEXACT、SELECTSTRING | 存字的、程序自己的类都换；系统的列表框、下拉框不存字的（自绘又没有 HASSTRINGS），lParam 是程序自己的值，一个字节不碰 | 原样 | 同 |
| WM_NCCREATE、WM_CREATE 的 lpszName（`Name/*`） | 换 | 原样 | 见下 |
| WM_MDICREATE 的 szTitle、szClass（`Mdi/*`） | 标题换，不认资源号；类名是原子的原样 | 原样 | 同 |

**资源号**：名字是 `ffff 号`（W 版）、`ff 低 高`（A 版）的是资源号，不是字（文档「CREATESTRUCT」）；真 Windows 两头都认，来回以后号不变，低的一半是 0 的号在 A 版那边只剩 `ff`。
底座也这样换。不同的一处：A→W 时真 Windows 见到 0xff 打头就当资源号，俄语「я」打头的标题隔一层 A 版的过程就没了（`../langtype.c` 的 `title_W_1`）；
底座只认自己换过去的那块（前面写着记号），别的照字换。

**尾巴是半个字**：A 版的字最后一个字节是双字节字的前一半（西文的老程序在中文系统上写 café 就是），换过去是问号（日文是中点）、到此为止；W→A 取回来的也一样。
真 Windows 的几个字、到哪为止见 `../langtype.c` 的 `tail_*`。底座同；只有建窗口时给的名字，借来的 ntdll 把尾巴那半个字丢掉，少一个问号。

## 一个字放在 wParam 里

| 消息 | A→W（`Char/AW_*`） | W→A（`Char/WA_*`） | 底座 |
|---|---|---|---|
| WM_CHAR | 低字节在前，两个字节一起换；双字节字的前一半先记着，等后一半到了一起发 | 双字节字拆成两条，先前一半 | 同 |
| WM_DEADCHAR、WM_SYSCHAR、WM_SYSDEADCHAR、WM_CHARTOITEM、WM_MENUCHAR、EM_SETPASSWORDCHAR | 低的两个字节一起换 | 双字节字的两个字节放在一条里，前一半在低字节 | 同 |
| WM_IME_CHAR | 同上（西文的机器上问的） | 同上 | 双字节字的前一半在高字节（文档「WM_IME_CHAR」），两头都是 |
| WM_UNICHAR、EM_GETPASSWORDCHAR 的答 | 不换 | 不换 | 同 |

代码页里没有的字：W→A 是 `?`，两边都是。wParam 的高 16 位本来没有意思：真 Windows W→A 当成第二个字一起换（0x50061 成了 0x561），A→W 丢掉；底座 WM_CHAR、EM_SETPASSWORDCHAR 丢掉，别的原样留着。
照哪个代码页换：输入法的键盘布局说的那个；装着美式键盘的，照系统的（`../langtype.c`）。

WM_GETDLGCODE 的 lParam 里那条 MSG（`Code/*`）：真 Windows 整条原样，里头的字不换；底座照这条消息的规矩换 wParam。

## 对话框

DLGPROC 用 A 版的函数登记的（`Dlg/WA_*`），真 Windows 照 A 版给它字；底座给的总是 W 版的（`../ansidlg/known`）。
对话框过程答 FALSE 的（没处理）：给对话框过程换字的那一层，缓冲两边都不碰。外面那层窗口过程换字时，真 Windows 会把缓冲开头清 0，底座也会，可是隔不隔这一层不一样：
真 Windows 的对话框分 A 版、W 版，底座只有 W 版那一个，所以 A 版建的对话框，A 版发来的取字消息会清、W 版发来的不会，正好反过来（`../ansiold.c` 的 `Quiet/`）。没人答的消息，缓冲里是什么本来就没说好。

## 对几行

一共 369 行，对的行数（64 位 / 32 位）：没有这些改动的时候 186 / 186，现在 264 / 260。不对的逐类写在 `known` 里。
