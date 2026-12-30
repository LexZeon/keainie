# 存盘替换后读回新稿（B173、B141）

> 以下为旧提交 `70fc2c63` 的 self-d-042 记录。第二批复验另列。

2026-12-28。依据微软 ReplaceFile、DeleteFile、CreateFile 和 [Windows Server 2025 原卷](../../tools/nt-answers/two-files/replace.windows-2025.txt)。
`RP/no 0 doc=new` 要求原名下是新稿，临时名不再能打开。留备份时 `RP/bak 0 doc=new bak=old`。
[上次小文件计时](files.md)缺 Windows 入口的 ReplaceFile 数字。这次用配套 rt、x86_64 release 底座，Windows 程序分两种位数。

## 原先漏了什么

[files.c](../../tools/base-bench/files.c) 的 small 组把 1～8 KiB 的文件改名成 g，再用 s 替换 g。
旧稿和新稿每个字节都一样，ReplaceFileA 答成功就计时，下一轮 MoveFileExA 又用新建的 s 盖到 g。
只在临时副本里把 N 从 10000 改成 8，把 ReplaceFileA 换成 DeleteFileA(other)。根本没写新稿，旧题仍然返回 0。

~~~text
1	replace	1	0	8	71.5625	-	-
1	move	1	0	8	227.3125	-	-
1	delete	1	0	8	87.3750	-	-
1	temporary	1	0	8	224.6875	-	-
END
~~~

现在按线程序号和本线程内的编号给每份新稿写一个不同的四字节编号，其余填 a5。
[共用流程](../../tools/base-bench/files-work.h)只在 Windows 版的 REPLACE 阶段用这份新稿。计时结束，下一轮动手前，
逐一查临时名是否答 ERROR_FILE_NOT_FOUND，打开原名，多要一个字节核对长度，再逐字节比。判通过要同时看退出码和 END，单有计时行还不能算。

同一反例改后退出 1。另在 64 位的八件临时副本试了复制后留临时名、新稿多一字节、写入时把编号最低位取反，也都退出 1。正常八件返回 0 和 END。

~~~text
ReplaceFile 读回新稿不符 files-248948-520342718/w0/g00000.bin
FAIL 1 replace q1 direct0
ReplaceFile 临时名没有消失 files-28776-520449828/w0/s00000.bin
FAIL 1 replace q1 direct0
~~~

## 同进程原卷

[replace.c](../../tools/nt-answers/two-files/replace.c) 加 `--local`，共用原题，跳过 48 道要另起进程的题。
新建私有目录，里面另建子目录做题，from_temp 仍从同卷上一级换入。没有改原答卷、无参数题数和 small.txt 的下限。
[复测脚本](../../tools/base-bench/replace.py)只从原卷按题名去掉含 `_far_` 的行，余下标题和 91 道题按顺序逐行比。
其中 75 道替换全对，含备份被占、只读、同名、硬链接、保留属性、时间和再写。16 道删除差一行。

~~~text
真机 RP/del_other_name_no_delete 0 new=new other=old
底座 RP/del_other_name_no_delete 32 doc=old new=new other=old
~~~

原题没记开 other 是否成功。[ADR 0245](../adr/0245-share-modes.md) 按设备号、文件号记共享，两名同号。
[补题](questions-for-windows.md#b141-硬链接的删除共享)要求先开成功，对调两个名字，另查读、写、DELETE 权限和删除后原句柄的内容。
底座两种位数的十二行和 END 相同，节选如下。等真机答复再定，不据这一行放宽共享。

~~~text
RP/links_other_doc_3 read=0 write=0 delete=32 remove=32 look=0 held=old doc=old new=new other=old
RP/links_other_doc_7 read=0 write=0 delete=0 remove=0 look=2 held=old new=new
~~~

脚本只单列上面完整的一行已知差异，若恢复真机答案就报 16/16。用原答卷和现输出都验过。
改坏备份、少一行、多一行、用重复行顶替、已知行改错错误号或内容，六份全拒绝。计时输出少 END、无替换行、件数不对、替换行重复，四份也全拒绝。

## 怎么复测

有配套 rt、两套 MinGW、x86_64 Rust 目标的 Mac，在仓库根运行。每种位数单独建家，结束清理。沙盒外核对传句柄提示是否消失。

~~~sh
python3 -I tools/base-bench/replace.py
~~~

脚本返回 0，标准输出如下。第六栏是每件微秒，单线程共一万件，含 Windows 入口和底座，不含备稿和事后读回。

~~~text
x86_64
ReplaceFile 75/75，DeleteFile 15/16，已知差异 RP/del_other_name_no_delete 32 doc=old new=new other=old
1	replace	1	0	10000	281.7062	-	-
END
i686
ReplaceFile 75/75，DeleteFile 15/16，已知差异 RP/del_other_name_no_delete 32 doc=old new=new other=old
1	replace	1	0	10000	318.1345	-	-
END
~~~

同机原计时题 64 位测得 296.2597 微秒，加核对后另一次 64 位 298.4559、32 位 291.4136。
这里只补数，没改底座、没测提速。读回会预热下一轮 MOVE，不能据此比较 MOVE 耗时。另在临时副本把 N 缩到 64，两种位数各跑 1、4、8 线程，都以 END 结束。

底座格式、两架构全目标 Clippy 禁警告通过。每架构 NT 文件、共享、列目录和路径 34 项，宿主文件、名字和改名 120 项，file_identity 1 项通过。
两项手动计时忽略。筛掉要碰目录外路径、另起程序等八项。Mac 与 FILES_NT 两种用到共用头文件的编法也通过，后者只编到目标文件。

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。没测跨进程。沙盒外另跑下句核对无参数原卷的总分（含标题，对照 small.txt 的底 139），不替代逐行比较。

~~~sh
bash night-tools/small.sh two-files/replace.c
~~~

未验其他卷、并发抢存、实际编辑器和断电。B173 的 24 组小题仍待整批核对。
