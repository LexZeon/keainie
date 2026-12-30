# 0345 底座还原屏外窗口和六份日常题

- 日期：2026-12-27
- 状态：试做，见 B165

## 窗口放回哪

微软的 [SetWindowPlacement](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-setwindowplacement)
说明整扇落到屏外会调位置。[WINDOWPLACEMENT](https://learn.microsoft.com/windows/win32/api/winuser/ns-winuser-windowplacement)
区分工作区和屏幕坐标。[dailyplace](../../tools/nt-answers/dailyplace/windows-2025.tsv) 两种位数相同。
普通顶层窗口在左边、上面、右边和右下角全出界时，平移到工作区边上。只露一列不挪，工具窗口不挪。
例如右下角的普通窗口止于工作区底边，工具窗口的顶边仍在整屏下方 80 像素。

只在设置普通位置时处理。先在调用方的单位里比各块屏幕，再照 [0339](0339-per-monitor-dpi.md)
换到窗口的单位。工作区偏移只算屏内留出的部分，保留副屏在虚拟桌面上的原点。照
[Window/zm_placement_normal](../../tools/nt-answers/w_zoom.h)，已经最大化、最小化时只改记住的普通位置。
放开窗口表的锁再摆窗口、发消息。建窗、SetWindowPos 和单独的 ShowWindow 沿用原路。

单屏答案没定的地方，底座沿用 [MonitorFromRect](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-monitorfromrect)
的最近屏规则。比工作区大的那一轴保留大小，尽量让工作区落在窗口里。测试核对本地约束。
还要问真 Windows，双屏之间的空隙、两屏等距、只碰到任务栏时选哪块，超大窗口靠哪边，
已最大化或最小化时给屏外位置是马上改还是还原时改，一倍屏到两倍屏时奇数像素怎么取整。

## 另外五题

- [deskowner](../../tools/nt-answers/deskowner.c) 的桌面进程允许有限查询和同步。只开同步权读不到映像名，完整查询拒绝访问。
  网格里 64 位是 64 个 other，32 位是 8 个 shell_child、56 个 other。没有一格直接命中外壳。
  other 里可能有挡在上面的窗口，原题没记录进程。先保留底座空处的外壳兜底。请在收起别的窗口后两种位数各问一次
  `deskowner --layers`，看命中的窗口有多少归外壳进程。
- [httpqueue](../../tools/nt-answers/httpqueue.c) 和 httpd 的 named 问了同名创建、打开、读长度、各自关闭。
  用 [CreateFileMappingW](https://learn.microsoft.com/windows/win32/api/memoryapi/nf-memoryapi-createfilemappingw)
  和 OpenFileMappingW 共用一个 32 位长度，句柄、等待和连接留在各进程。还没做跨进程分发请求。
  [httpcache](../../tools/nt-answers/httpcache.c) 没登记地址，同步读不到答 3、写回零字节，添加答 87。
  登记了地址再加、范围读和刷新还要另问。
- [bindall](../../tools/nt-answers/bindall/windows-2025.tsv) 两种位数原来就全对。
- [dailyedit](../../tools/nt-answers/dailyedit.c) 每行占七个 UTF-16 单元。起点 1 和 0 差一个字，终点 45 和 52 都在列 3，差一行。
  `Window/text_metrics_system` 给行高 16、平均宽 7，[edit/unit](../../tools/nt-answers/edit/unit.windows-2025.txt)
  的 font7 也给了行高。底座拿加粗的替代字体画 System。多行编辑框按格式矩形原点和行高算行，横向交给
  ScriptStringXtoCP。单个从左往右的字，点到一半算后面。若起点为 0、字宽为 8，点 4 应到 1。
  现有答案没有小写 a 的实际宽度和原点，不能据此判定字体或取整。两边补问 `dailyedit --measure`，
  比首字两边、逐像素的命中与按下结果、拖动换行的分界。先不改编辑框。

## 本轮实测

没有运行时的 ntdll.dll。六题都编了两种位数，small.txt 的底按给的改前输出逐行比，两种位数相同。
依次是 dailyplace 4/13、deskowner 2/5、httpqueue 6/9、httpcache 2/4、bindall 24/24、dailyedit 0/6。
dailyplace 两边桌面不同，按各自屏幕和工作区比，改前十二个位置中八个相符。改后用底座的 windows 测试入口核对十二个位置的
窗口矩形和普通位置。另测了显示器、改显示状态、桌面权限、命名对象和映射。HTTP 局部测试用 Mac 文件映射替代 Win32 映射，
子进程另开后读长度，关闭后父进程再读。没有用这些结果提高整题的底。

```text
test only_placement_recovers_a_lost_window ... ok
test display::mixed_tests::restore_on_a_double_density_second_display ... ok
test calls::tests::desktop_process_access ... ok
child and parent length=321 bytes=4
missing=3 count=0 add=87
```

x86_64 release 的 placement_cost 用同一隐藏窗口和 SW_HIDE，含测试入口、线程准备和回调。
每组 2000 次，七组取中位数，改前改后交替跑五轮。单位为纳秒每次，末列为五轮中位数。
沙盒报 `nice: setpriority: Operation not permitted`，命令继续运行。轮间波动大，不据此判断提速。

```text
before SetWindowPlacement [15253, 12553, 12889, 17433, 22484] 15253
before 屏外 [18728, 18821, 15518, 13712, 13836] 15518
before ShowWindow [15589, 10506, 13024, 11524, 11916] 11916
after SetWindowPlacement [16199, 12036, 15274, 17458, 18340] 16199
after 屏外 [13432, 12756, 16890, 15647, 15997] 15647
after ShowWindow [10577, 10453, 12896, 14920, 11061] 11061
```
