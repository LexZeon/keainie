# 真 Windows 补题包（B250）

据 [nt-answers](../../tools/nt-answers/) 的原卷和各题头的公开接口说明，按输入、位数、权限、对象状态、观察时点和要看的字段核题。
原清单有 96 个标题，含补记和找回旧题的说明。[总表](questions-for-windows.md)保留 79 组待答条件，前 40 组共 319 问。问数按行为计，譬如第 12 卷的八个缓冲区各有首查和续查两行。
本次只整理问题，没有新增真机答案，也没有改底座行为。

## 哪些不用再问

初筛读了 515 份 TSV 或 windows-2025 文本，用题名前段找候选，再看同一题的实际输入和记录字段。压缩的布局卷另看。
题名前段相同也可能是两件事。例如 ansiold 的 Tip 问控件文字，cursoredges 的 Tip 问延时和位置。
下表的数值来自仓库里的真机输出。只有部分字段已答时，补题仍可带上原字段帮助比对。

| 原答和依据 | 划掉的条件及保留的差别 |
|---|---|
| [notconn](../../tools/nt-answers/notconn/windows-2025.tsv) 的 tcp_fresh、nonblock、bound、listening | IPv4 这四态 recv 均为 10057，非取址 recvfrom 依次为 10022、10022、10057、10057，FIONREAD 均为 0。第 13 卷从 48 组去掉这 12 组。 |
| [原生](../../tools/nt-answers/windows/windows-2025.tsv)和 [WOW64](../../tools/nt-answers/windows32/windows-2025.tsv) 的 link2_ex_open_target_replace、posix | 同步源、共享 7 的第 72 类标志 1 答 C0000022、3 答 0，旧柄仍读 Y。18 不重问这两行。第 11 类旧答漏旧柄，保留。带 DELETE 的源与同步源分开。 |
| [rename](../../tools/nt-answers/rename/windows-2025.tsv) 和 [32 位](../../tools/nt-answers/small32/rename.windows-2025.txt) | open_no_delete_3 为 C0000043，folder_over_open_folder_3 为 0。旧源另要 GENERIC_READ。18、22 对照不同源权限与共享方式，不由第 65 类推第 72 类。 |
| [repaint](../../tools/nt-answers/repaint/windows-2025.tsv) 的 Order、Restyle | 父不裁时掩码 0、7 和父裁时的 7 已有移顶移底结果，36 留 26 行。去标题后取消息和平移仍为 404×291，16 还要原点和每段消息数。 |
| [fclasses](../../tools/nt-answers/fclasses.windows-2025.txt) 和 [32 位](../../tools/nt-answers/small32/fclasses.windows-2025.txt) | 第 28、48、51、54 类最小长度分别为 16、8、1、12。卷第 14 类给 0～80 字节都答 C0000004。补内容、状态块、名字和大于 80 的分界。 |
| [wowmark](../../tools/nt-answers/wowmark/windows-2025.tsv) 和 [32 位](../../tools/nt-answers/wowmark32/windows-2025.tsv) | classes_low_none 都到低视图，system_none_none 都到编号 001。05 合并 wowbelow 和 viewchain，40 比枚举和不跟链接。复制到子进程仍单列。 |
| [窗口卷](../../tools/nt-answers/window/windows-2025.tsv)、[事件卷](../../tools/nt-answers/wakeone/windows-2025.tsv)、[管道卷](../../tools/nt-answers/pipes/windows-2025.tsv) | watch_pending 实交 26 字节，短答交零。auto_twice 无等待者时后取为 0、258。匿名管道写 3 后余 4093。分别缺相邻容量、连发前值和双向半读。 |
| [删除](../../tools/nt-answers/deleting.windows-2025.txt)、[替换](../../tools/nt-answers/two-files/replace.windows-2025.txt)、[存盘](../../tools/nt-answers/two-files/save.windows-2025.txt) | 映像仅 section 和另有视图的 DeleteFile 都答 5。同名 r3 删除答 32、异名答 0。普通存盘四行 MoveFileEx 均答 5。未推导只剩视图、先开失败、满表和跨进程搬名。 |
| [布局](../../tools/nt-answers/layouts/windows-2025.tsv.gz)、[代码页](../../tools/nt-answers/langtype/answers.tsv)、[动画](../../tools/nt-answers/uianim2/windows-2025.tsv) | 布局已有五个 load，系统页 1252 切进程清单的标题已有答案，动画第二卷已有 64 位。分别补西语及其他位数与实物键盘、本地系统页、32 位和新截止条件。 |

旧清单提到的 3f792b0d 在这份工作树中无法解析，two-files/link-delete.c 也不在树里。保留直接 NT 入口的缺口，不拿 Win32 错误号代答。
两段交错的 files 和 hangs 已拆开。控制台、动画、XAML、同一套 Adam7 样本的多次补记各自汇合。

## 排序和读法

两项分值都是维护估计。覆盖面 5 是多数桌面程序会走的消息、同步、路径和枚举，4 是常见窗口、文件、网络和绘图分支，3 是特定框架或设备，2 是少见边界，1 留给单一配置。
改变实现的可能性 5 是还缺决定分支或数据结构的证据，4 是会改变状态、错误处理或字节结果，3 是补变体，2 是限额或环境观察，1 是复核。同积先排能用普通账号直接问的。同一机制保留对照，不按矩阵行数加权。

- 02 的 ChildFilter 后有旧题的 END，后面还应有七行 TimerPick。quick 只表示是否赶在下一周期前，0 时另跑一轮。03 的报到不保证已经睡下，四轮都留。
- 04 的 path 是末两段和自建名字是否一致，cuts 是短答差异次数。05 的 0、1、2 分别选默认、32、64 位，c 是经 Classes，d 是直开，mid 中间值为 1 表示共用分支。
- 06 每项依次是错误、长度、事后属性。07 的位序看源码 names。09 的 11 是原默认，12 隐藏、13 禁用、14 编辑、15 另一按钮、16 不停靠。14 的 warm1 先用大缓冲收一个短名。
- 15 的 0～3 添第二名，4～9 添第三名。D 是子目录，O 是原名，N 是新增，H 是另一硬链接，问号是其他。竖线分批，quiet 表示停止等，incomplete 单列。
- 20 每个十六进制起号后从低到高每号一位。21 逐个印 UTF-16 码元。24 三位依次为重开下一行、毁编辑框、开始毁列表、结束毁列表四选一，A/W，拒绝/接受。各组合各版各位数独立启动。
- 30 的 CH 前五格是换前副本、另开、另开副本、换后副本、孙进程标准出。位 1/2/4/8 分别为字符设备、可继承、可问模式、可查屏，末格为有无窗口。
- 38 的 s、q 区分同步与排队，每项另起进程。39 的低三位是 Shift、Ctrl、Alt，斜线左右是 NumLock 关和开。40 的 0～7 按别名、编号 001、各自的 Services 排，奇数不跟链接。other 不能推定编号。

## 复验

在仓库根运行。只需源码时在打包命令末加 `--sources-only`。生成器展开本项目的引号包含，系统头仍由 MinGW 提供。每个独立 C 文件按两种位数编，24 的第六版另链一份清单。
包内命令文件每次启动都换空目录，TEMP 和 TMP 只在子命令环境内设置。每份标准输出关闭缓冲，标准错误另收。已有回卷目录就停。不要在个人桌面做。

```sh
mkdir -p target-cx
export TMPDIR="$PWD/target-cx"
python3 -B tools/nt-answers/askpack/pack.py target-cx/askpack
python3 -B tools/nt-answers/askpack/test_pack.py
python3 -B tools/nt-answers/askpack/check.py target-cx/askpack/askpack.zip
```

真机解压后在 cmd 运行 `run.cmd`，按包内 README.txt 留环境条件。把 answers 放回 target-cx/askpack 下，另跑
`python3 -B tools/nt-answers/askpack/check.py target-cx/askpack/askpack.zip target-cx/askpack/answers`。
检查只看收齐情况。行数按源码正常路径数，诊断和不同分支可能增减。非零退出、提前中断、额外行都要保留，不能自动判成系统错误。看过原始回卷以后再决定实现。
