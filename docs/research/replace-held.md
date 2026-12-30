# 另一个进程占着文件时替换和删除（B173）

2026-12-28，基线 `43d5e2a00`。依据 [Server 2025 原卷](../../tools/nt-answers/two-files/replace.windows-2025.txt)、
微软 CreateFileW、CreateEventW、OpenEventW、WaitForMultipleObjects、WaitForSingleObject 和 GetExitCodeProcess。
本次只改测试。底座的共享、替换和删除规则、真机答案和 small.txt 的下限都没改。

## 只看答案会漏掉什么

[上次测万件替换](replace-check.md)在同一进程逐行核对了标题和 91 道题。另起进程的 48 道按原卷分成下面几种。
每种有 8 档打开权限和共享方式。把每个题名中的 `_far_` 换成 `_own_` 后，48 行都能在同进程答案里逐字找到。

| 哪个文件被占 | 操作 | 题数 |
|---|---|---:|
| doc | 删掉就用原名新建 | 8 |
| doc、new 分开问 | 拿 new 换 doc，再写 doc | 16 |
| doc、new 分开问 | 换时还要备份，再写 doc | 16 |
| bak | 备份到已经有的名字 | 8 |

例如 `RP/del_far_r7 0 look=2 again=0 doc=NEW` 允许删除和重建。旧题里子进程即使没开成文件也照样通知父进程，等待超时也会继续。
正好答成这一行，看不出有没有人占着文件。另一个方向，`RP/bak_far_r3 1175 doc=old new=new bak=BAK` 除了错误号还要看三份内容。

## 怎么确认占用

[replace.c](../../tools/nt-answers/two-files/replace.c) 的删除、换正文和覆盖备份共用打开和收尾。父进程用进程号和题序建两个新事件，重名即停。
子进程按同一张表打开指定文件，成功才通知父进程，拿着句柄等父进程做完。父进程同时等子进程和就绪事件，先退出、超时或等待失败都不能答题。
操作后先查子进程仍在，再通知它关文件，等到退出且退出码为零才记一笔。单次等待上限沿用 20 秒。整卷收尾必须有 48 笔，同进程必须为零。

默认卷、`--local` 和 `--links` 都在新建的临时目录下出题。给定目录时也要求题目目录尚不存在，避免清理已有文件。
从临时目录换入的稿子也在这次新建的目录里，换盘题仍从临时盘换入。没有运行建虚拟盘的选项。

[replace.py](../../tools/base-bench/replace.py) 默认仍跑同进程和万件替换。加 `--cross` 只跑完整原卷，按原序核对 140 行，另查退出状态，单种位数答卷最多等 55 秒。
已知差异仍只接受同进程 `del_other_name_no_delete` 那一整行，见[硬链接补问](questions-for-windows.md#b141-硬链接的删除共享)。跨进程没有例外。

## 这次验到哪

[离线自测](../../tools/base-bench/test_replace.py)直接拿原卷和只改已知行的副本当输入。每份把 48 行各改七种，少一行、重复、改错误号、改正文、加字段、换成同进程、与下一行对调，672 份全拒绝。
另测错卷、标题、尾行、已知差异的错误号和内容、备份改坏。以下为离线判卷输出和只改备份的差异节选，不是底座实跑得分。

~~~text
ReplaceFile 115/115，DeleteFile 24/24，跨进程 48/48
ReplaceFile 115/115，DeleteFile 23/24，跨进程 48/48，已知差异 RP/del_other_name_no_delete 32 doc=old new=new other=old
-RP/bak_far_r3 1175 doc=old new=new bak=BAK
+RP/bak_far_r3 1175 doc=old new=new bak=new
~~~

临时把打开、等待和收尾函数及题数检查原样取出，Mac 上用预设返回值代替系统调用。arm64 和 x86_64 各答以下两行。
含文件没打开、事件重名、创建失败、超时、等待失败、提前退出、取不到退出码、非零退出和关文件失败。
另用替身检查 Python 启动参数和返回值，两种位数的两种模式都拒绝超时、非零退出及错卷。

~~~text
两种模式分别核对 0、1、47、48、49 次，10/10
8 种占用、23 个失败分支符合预期
~~~

两套 MinGW 各用 `-O1`、`-O2` 加 `-Wall -Wextra -Werror -static` 编过。没有启动 Windows 程序，未验真实跨进程事件、传句柄、其他卷和真 Windows。
这批问的是一方占着、另一方替换，两个写者同时存同一份仍要另测。

## 复验

在仓库根跑第一行即可验判卷。第二行在沙盒外、有配套 rt 和两套 MinGW 的独立 Mac 副本根跑。每种位数用新家，结束清理。

~~~sh
python3 -I tools/base-bench/test_replace.py
python3 -I tools/base-bench/replace.py --cross
~~~

两种位数都要退出 0、跨进程 48/48，整卷只容许上面两种分数。另看标准错误，出现传句柄失败、占用失败或等待超时就不能算通过。
