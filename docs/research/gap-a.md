# 窗口小题补差（B221）

从 6f38e33aa 的 [small.txt](../../tools/nt-answers/small.txt) 算。按每个编法的下限与答案非空行数排，抽出窗口、控件、键鼠、消息和对话框。
565 个跑法共用不少答案。layouts 无参数只预览当前布局，[六布局另验](keys.md)。
langtype 每次一种语言，edit/nested 的 9280 行按 PART 拆四份，每份 2320 行。classes 和 nolen 问的是内核对象。
先用基线重跑组合框、过程等大项，改后仍用原卷。下表两种位数按 64、32 排。只写一个数的是题单只有一个编法。
20 题的 39 个跑法合计抬底 2487 行。这里算的是新旧下限之差，含原先就超过下限的行，例如 dailyplace。

| 真机卷 | 原底 | 本轮 | 每份答案 |
|---|---:|---:|---:|
| edit/top | 1022、1022 | 1650、1650 | 1650 |
| edit/comboitem | 326、326 | 414、414 | 414 |
| edit/listcreate | 18 | 21 | 21 |
| ansidlg | 13、13 | 21、17 | 21 |
| ansimap | 264、260 | 346、342 | 369 |
| ansinote | 216、216 | 228、228 | 238 |
| ansiold | 295、295 | 315、313 | 315 |
| ansilayer | 289、289 | 291、291 | 306 |
| edit/breakproc | 316、316 | 366、366 | 390 |
| edit/caret | 40 | 52 | 56 |
| richsmall | 12 | 14 | 21 |
| langtype（简中、繁中、韩文各两份） | 163 | 166 | 170 |
| langtype（日文两份） | 163 | 167 | 170 |
| glass | 62、62 | 66、66 | 69 |
| dailyplace | 4、4 | 11、11 | 13 |
| procinner | 380、372 | 396、388 | 413 |
| procways | 5570、4834 | 5593、5356 | 7787 |
| edit/rings | 43 | 57 | 57 |
| ncclip | 258 | 261 | 319 |
| movepaint | 506 | 549 | 580 |
| scrollsmall | 306 | 317 | 331 |

## 改动和依据

- [top](../../tools/nt-answers/edit/top.windows-2025.txt) 的 COMBOBOX_2 k0 f00040000，第 5 版宽 300、客户区 288，第 6 版 284。前者去凸边，后者收起后高 24。补丁 0526 把前者的私有控件号和列表框分开，底座在 WM_NCCREATE 返回后去凸边，保留浅边和调大小的边。普通窗口仍照 edges。
- [comboitem](../../tools/nt-answers/edit/comboitem.windows-2025.txt) 的 s2、s3 在 x1000 两版按钮都靠左，x4000 只有第 6 版。布局按窗口宽算，实际编辑子窗和按钮命中一起动。简单组合框窄到零时报告负右边，子窗宽仍非负。
- [listcreate](../../tools/nt-answers/edit/listcreate.windows-2025.txt) 的 s00200200 建子窗只有一轮 46、83、47、5。补丁 0527 在首轮算客户区前去掉多列列表框的竖滚动条。
- [ansidlg](../../tools/nt-answers/ansidlg/windows-2025.tsv) 的 Back 八种顺序和 [procways](../../tools/nt-answers/procways/windows-2025.tsv) 的 DlgProc。系统对话框按建窗、子类转交的地址、还原用的函数分别选 A 或 W。保留程序自己登记的单版本类。32 位真机跨版拆时有四行把 title 截成 t，底座保留全串。
- [ansimap](../../tools/nt-answers/ansimap/windows-2025.tsv) 的 Item、Len、Code、Line、Out 和 [ansinote](../../tools/nt-answers/ansinote/windows-2025.tsv) 的 Item。补丁 0528 跨版本取列表项，正长度时先取一次核长度，空目标不交付。自绘无字的项以本程序指针宽取数据，真机两种位数问长度都答 8。WM_GETDLGCODE 里的 MSG 保留字符。Out/AW_ASKCBFORMATNAME_60_说0 和 ansiold 的 Quiet/WA_30c 两边都核对，格式名答零时有地方就清两字节。单字节页取行按原数，自带编辑框只给一格仍可取字（ansitext 的 Line）。
- [ansilayer](../../tools/nt-answers/ansilayer/windows-2025.tsv) 的 Lay/Edit_Wa1 到 Wa3。内层把 A 串按宽串转交时，转换缓冲末尾留足宽零。原树本次实得 288、288，比底各少一行。补后这三行都对上。
- 真机 [edit/caret](../../tools/nt-answers/edit/caret.windows-2025.txt) 的 multi vis0、breakproc 的 align，隐藏的多行编辑框拿到焦点时插入符沿用线程原位置。补丁 0529 还照 hidden 的 replace、type 区分隐藏单行框收 EM_REPLACESEL 和 WM_CHAR 时跟滚的时机。
- [richsmall](../../tools/nt-answers/richsmall/windows-2025.tsv) 的 20_0_1、20_1_1，零高的富文本框保留竖条，页为零。补丁 0530 在交给滚动条前夹住负页长。50 剩的 7 行尺寸、页和次数都对，WM_WINDOWPOSCHANGED 嵌套深度是 2，真机 1。
- [langtype](../../tools/nt-answers/langtype/answers.tsv) 的 own_A_sendW、postW_loopA、postW_loopW、list_direct 和 ansimap 的 Char。补丁 0531 直接发和从队列取都把一个字打包进一条 WM_CHAR，首字节在低位。直接叫原来的列表框过程也收得下，分两条送的仍保留首字节。真机把分送的部分字节变成问号，这里仍能拼成原字。
- [ansiold](../../tools/nt-answers/ansiold/windows-2025.tsv) 的 Mdi：64 位子窗口通知格式跟着多文档客户窗口现用的过程。32 位两种 subW 都答 A，改后仍差两行。要再分清转交版本。
- [procinner](../../tools/nt-answers/procinner/windows-2025.tsv) 的 ComboBoxEx32.简单。补丁 0532 让里面的组合框保留常驻的编辑框和列表，不再强制只选。64 位、32 位各多对 12 行。消息框_A、消息框_W 不带图标时只留正文一个静态控件。补丁 0533 量完模板边距移除占位窗，两份各再多对 4 行。[staticimage](../../tools/nt-answers/staticimage/windows-2025.tsv) 带图标的两份都仍是 8 行。
- [glass](../../tools/nt-answers/glass/windows-2025.tsv) 的六组 bounds。补丁 0534 只改 96 DPI 下正常显示的工具窗口。DWMWA_EXTENDED_FRAME_BOUNDS 的上边不动，左、右、下各扣 7 像素（粗框和标题同时有）、6（仅粗框）、2（仅标题）。只有细边或对话框边不扣。blur 三行颜色未对上，没改混色。
- [dailyplace](hands.md) 此前已测到 11 行，这次两份都是 11。桌面和普通窗挪回右下角两行不同，底座工作区高 768，真机高 720。只抬下限。
- [procways](../../tools/nt-answers/procways/known) 的跨版转交。基线实际 5578、4838，系统对话框改后 5593、4853，0528 后 5593、5356。两轮输出逐字节比较相同，原题中的错读内存仍会让分数随环境波动。大部分剩余格子，真机自己也把 A 字符当 W 读或相反，结果受串结束后内存影响。保留正确的字，不读过界。
- [edit/rings](../../tools/nt-answers/edit/rings.windows-2025.txt) 的 s00c00000、s00c40000 和 [scrollsmall](../../tools/nt-answers/scrollsmall/windows-2025.tsv) 的 caption_vh。非活动子窗的标题两侧是 4d，下面两侧和底边是 4c。高度不够时裁去标题下部，客户区的凹边仍画。横条与交角优先于客户区，竖条相反。底边紧挨横条的一行答 HTCLIENT。
- [ncclip](../../tools/nt-answers/ncclip/windows-2025.tsv) 的 Told/border_4、bare_border_4、caption_4。父窗没裁到的窗口，带 RDW_FRAME 的区域伸出外框时，WM_NCPAINT 仍能看到伸出去的那段。
- [movepaint](../../tools/nt-answers/movepaint/windows-2025.tsv) 的 clean、part、fresh。窗口 DC 按窗口自己的倍数裁到虚拟桌面外框，保持原点不变。移回屏幕时只保留原来看得见的部分。WM_NCPAINT 带上先前欠的区域，WM_ERASEBKGND 仍按可画范围裁。左侧移出 60 列再回来，父窗客户区重画 57 列，子窗 46 列。原题和 host 单测都核对这组数。

## 复验

重编 user32、comctl32、comctl32_v6、riched20 和 dwmapi，换入 rt。最后在沙盒内单屏、无窗口、一次一份，用以下原题一起复验。49 个跑法实得 23440 行，原底 20953，新底 23440。包括 langtype 登记的另外十个不用抬底的跑法。这个合计只算表中题目，未覆盖整份 small.txt。

~~~sh
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 SMALL_JOBS=1
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_HOME="$(mktemp -d "$CARGO_TARGET_DIR/gap.XXXXXX")"
bash night-tools/small.sh edit/top.c procways.c edit/comboitem.c ansimap.c edit/breakproc.c movepaint.c ansiold.c procinner.c langtype.c ansinote.c edit/rings.c dailyplace.c ansidlg.c edit/caret.c scrollsmall.c glass.c ansilayer.c ncclip.c edit/listcreate.c richsmall.c
rmdir "$KEAINIE_HOME"
~~~

另验 chromium/sysmenu 两份各 33、focusgone 各 11、keydrag 各 5、captionmore 各 15、toolbartext 各 7。mixpaint、hidpi 各 150，repaint 434，reshape 183，updateclip 12。上述均过底。最后追加 edit 下 25 份同进程题（换行、撤销、位置、选区等），34 个跑法共 7014 行，全部达到原底。

## 待核对

[补题和编法](questions-for-windows.md#gap-ab221)列了组合框改样式、属性页和扩展组合框、取行容量、多文档子窗口、子窗位置、可见外框、富文本滚动条、延迟粘贴、插入符、断词范围、鼠标矩形和多边形命中。11 份各编两种位数，-Wall -Wextra 无警告。未拿到真机结果。

- [taskdlg](../../tools/nt-answers/taskdlg/README.md) 两种位数都是 102/105，未过原底。两份输出相同，和合并树复查一样，九行高 768 对 720，第 22 组宽 371 对 374。保留下限。dailyedit 两份仍是 0/6，按下到拖动选区是 0,0 → 0,52，真机 1,1 → 1,45。捕获、放开和第一行都相同，等 [--measure](daily.md)。
- 同进程仍有差距。edit/margin 的 234 行里，28 行返回的字体名不同，206 行同名字体的度量、边距不同。edit/rect 的 16 行都是未设字体时第一行放多少字。没有按字体名填数字。edit/around 的剪贴板重入和销毁、breakproc 的断词回调范围、滚动和选区还没齐。
- ncclip 261/319。真机部分用例把标题栏、滚动条画进自绘客户区，保留原先保护客户区的处理。movepaint 还差 WVR_* 和首次绘制次序，scrollsmall 还差极窄命中和像素颜色。这里按虚拟桌面外框裁，未验多屏之间的空隙。
- pointers 两份各 188/200，GetPointerDeviceRects 没有坐标答案，多边形触摸命中缺边界分数，触摸注入没做。跨进程的 two/fore、wparams、chromium/xmsg、farchild、farswap、postdrop 和 edit/nested、nestedrandom、nestedanywhere、limit、full 的子进程跑法都留外验。
