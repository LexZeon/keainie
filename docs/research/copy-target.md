# 复制覆盖前核对写句柄（B141⑩）

微软 [FILE_ID_INFO](https://learn.microsoft.com/windows/win32/api/winbase/ns-winbase-file_id_info)
以卷号和文件号认同一文件。[Server 2025 的 FileByHandle/ex_id](../../tools/nt-answers/windows/windows-2025.tsv)
答 `ok=1 same_as_nt=1`（[ADR 0294](../adr/0294-file-information-by-handle.md)）。
[0789](move-copy.md) 能认出已经存在的硬链接，但查完目标就把句柄关了。再按名打开写入时，
CREATE_ALWAYS 在拿到写句柄之前已经清空文件。此时目标如果换成了源的另一个名字，清空的是源件。
查不出文件号时，旧代码也会当作两个不同文件继续覆盖。

## 先核对，再动正文

[0792](../../base/wine-patches/0792-copy-target.patch) 改 kernelbase 的共用复制入口，沿用原有的共享方式。

- 据 [CreateFileW](https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-createfilew)
  和 [SetEndOfFile](https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-setendoffile)，允许覆盖时先用 OPEN_EXISTING 取写句柄。
  盘上已有文件先比两把句柄的身份，再查目标属性，最后在写句柄的起点截短，接着用它写。相同沿用原来的错误 32，查失败传回原错。
  只有缺名才转为 CREATE_NEW，防止开写前另一个程序已经存好文件。不许覆盖仍直接 CREATE_NEW。
- 据 [CopyFileExW](https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-copyfileexw)，隐藏或只读的目标拒绝覆盖。
  保留底座原有的 FILE_ATTRIBUTE_NORMAL 覆盖系统文件限制。核对中取消，在截短或补建之前停下。
  2026-12-30 问到真机（[overcopy.c](../../tools/nt-answers/overcopy.c)）：和 CREATE_ALWAYS 带着源件的属性盖写一样，
  源件也隐藏、也是系统文件的就盖得了，盖成了旧属性留着、加上源件的和存档。[0840](../../base/wine-patches/0840-kernelbase-file.patch) 照它改。
  准备失败先关掉写句柄，再报 CopyFile2 的 PREPARE_DEST，回调改 LastError 不影响返回值。
- 据 [GetFileType](https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-getfiletype)，字符设备和管道不按磁盘文件截短。这两类未单测。

## 0792 工作树内实测

从 1093f8262 的本地 Wine 树起，拷出两个源文件，倒退后用 patch -F0 重放 0789～0792，cmp 都一致。
make -j 3 重编 kernelbase.dll 的 x86_64 和 i386 两份，去调试信息换进 rt。未从头重打所有补丁。
跑客体时临时把宿主的卷缓存、卷时间和字体目录限于工作树，源码已还原。沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，只验同进程。

[夹具](../../base/tests/move-copy.py)用真实文件和硬链接，在固定步骤换名字、置取消或让单次调用报错。
改前从原 file.c 提取函数，略过当时还没有的 query_same_file。两种位数输出相同。以下先列改前，再列改后。
from、to、saved 是逐字节核对过的长度，3 表示正文是 new，-1 表示不存在。

~~~text
45 ok=1 err=0 from=0 to=0 saved=3 swap=1 deny=0 FAIL
50 ok=1 err=0 from=0 to=0 saved=-1 swap=0 deny=1 FAIL
52 ok=1 err=0 from=131079 to=131079 saved=-1 swap=1 deny=0 FAIL
move-copy failed=10/61

45 ok=0 err=32 from=131079 to=131079 saved=3 swap=1 deny=0 PASS
50 ok=0 err=50 from=131079 to=131079 saved=-1 swap=0 deny=1 PASS
52 ok=0 err=80 from=131079 to=3 saved=-1 swap=1 deny=0 PASS
59 ok=0 err=1235 from=131079 to=3 saved=-1 swap=0 deny=0 PASS
move-copy failed=0/61
~~~

45、46 是 CopyFileExW 和 CopyFile2 写前换入源件的硬链接，50 是已有硬链接又查不到身份。
52 在创建前抢先存稿。53 在打开后把目标移到 saved，原处新建源件的硬链接，写入落到 saved。
59 在核对中取消，第一版改动曾删掉三字节旧稿，补查取消后保住。51、53、60 的插入点旧代码没有走到，不能把 10 个失败都算成独立缺陷。
47 模拟跨卷分支，同卷硬链接在旧版也被共享检查拦住，真双卷不能这样建硬链接。

[实库题](../../tools/nt-answers/two-files/copy-target.c)两边各 11 行，脚本核对其中 9 行。
隐藏和只读目标都答 5 并保留原文。禁止共享写答 32。长改短和空源均无旧尾。
覆盖有另一名字的目标，两个名字都读到新稿。以下两行只记录，等[真机答卷](questions-for-windows.md#self-c-031b141⑩)。

~~~text
system ok=1 err=0 src=new dst=new other=- attr=4
hidden-src ok=1 err=0 src=new dst=new other=- attr=0
~~~

两边各 `copy-progress failed=0/15`、`copy2 failed=0/18`，字节锁实库 4 行、临时 DLL 17 行通过。
旧卷 deleting 各 18、rename 各 95、linkroot 各 139、fclasses 477 和 480、corners 8、posix 51，都达底。
linkroot 的 itself_dot_dot 仍答 c0000033，真机答 00000000。两架构文件、共享和锁的 NT 单测各 26 过，宿主筛选各 20 过。

## 合并 0792 和 0820

微软 [CreateFileW](https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-createfilew) 允许只查信息地打开文件。
[0820](../../base/wine-patches/0820-copy-target.patch) 接在 0792 后，改 CopyFileW、CopyFileExW、CopyFile2 和跨卷移动的共用入口。
允许覆盖时，先以零访问权限、共享读写删除打开目标。保留这把句柄到核对结束，防止文件号复用。
若第一次查名缺文件，查取消后只准新建。若查到了，用 OPEN_EXISTING 取写句柄，查源、初查目标和实际写句柄的卷号与文件号。
写句柄必须指向初查目标，且不能指向源。对不上沿用错误 32，查不到就传回原错。核对成功才在写句柄上检查属性、取消和截短。
失败先保存错误号，关完目标句柄再报 CopyFile2 的准备错误。核对中取消仍直接报 1235，不发流开始消息。

[同卷夹具](../../base/tests/move-copy.py)保留 0792 的 0～60。上轮 14 组中，已有目标换成源的硬链接、抢先存稿、长改短、空稿、禁止覆盖分别沿用 45、52、54、55、58。
61～64 在缺名后写打开前添上源的硬链接，依次走普通复制、CopyFile2、带进度复制、模拟跨盘移动。
65 把已有目标移到 saved，再放进三字节新稿。66～68 分别让硬链接查号、写句柄查号、截短失败。69 读回被覆盖目标的另一个名字。

从 b0d45a6ec 工作树内的 Wine 副本撤下上一轮 0820、0791、0790、0789，正序回放 0789～0792 和本轮 0820。
每步用 `patch -F0`，两份源文件与编译用的逐字节相同。两种位数重编 kernelbase、kernel32 换进 rt。
夹具先取 0792 的函数，再取合并后的函数。两种位数都只有第 65 组变了结果，前两行是 0792，后两行是合并后。

~~~text
65 ok=1 err=0 from=131079 to=131079 saved=131079 swap=1 deny=0 FAIL
move-copy failed=1/70
65 ok=0 err=32 from=131079 to=3 saved=131079 swap=1 deny=0 PASS
move-copy failed=0/70
~~~

[实库题](../../tools/nt-answers/two-files/copy-target.c)每种位数先跑 CopyFileExW 11 行，沿用脚本核对其中 9 行。
另跑 CopyFileW 11 行，标 CT/。据微软 [CopyFileW](https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-copyfilew)
及 [q_eof.h](../../tools/nt-answers/q_eof.h) 的 eof_section_no_view_shrink（真机答 C0000243），
底座拒绝覆盖隐藏或只读目标，也拒绝截短有映射对象的文件（[ADR 0243](../adr/0243-file-end-and-allocation.md)）。
mapped 只建立映射对象，未映入地址空间。系统位和映射错误号仍待[真机题](questions-for-windows.md#self-d-103b141)。

~~~text
CT/hidden ok=0 err=5 src=new dst=old alias=- attrs=2
CT/mapped ok=0 err=1224 src=new dst=old alias=- attrs=20
CT/from-readonly ok=1 err=0 src=new dst=new alias=- attrs=1
copy-target failed=0/11
copy-progress failed=0/15
copy2 failed=0/18
~~~

两种位数的锁题各过实库 4 行、临时库 17 行。旧卷 10 份达底，linkroot 仍各差上面那一行。
测试宿主临时把卷缓存、卷时间和字体目录限在工作树，源码已恢复。未验跨进程、真双卷和全部补丁。

## D 线合并前的记录

最初一轮在 6a3069bbe 上接 0790，两种位数各从 `move-copy failed=9/52` 到 `move-copy failed=0/52`。
第 39 组换入源的硬链接，源和目标从都变成零字节到都保住 131079 字节。第 43 组换入独立新稿，对应现在的 65。
当时实库的 mapped、hidden 都从成功覆盖改为报错并保留旧稿。
上一轮在 1093f8262 上接 0791，保留 CopyFile2 的消息与取消，原 38～51 顺延为 45～58，
两种位数各从 `move-copy failed=9/59` 到 `move-copy failed=0/59`。两次用的是当时独立的 0820。

以下为最初一轮的耗时，本轮没有重测。在同一个无头调试宿主内，用临时夹具把改前、改后的 copy_file 编进同一程序（-O1），不制造错误，不带回调。
每批连续 64 次把 4096 字节覆盖到已有的 4096 字节目标，用 QueryPerformanceCounter 计时，批末读回两头。
交替先后，去掉第一对后各 8 批取每次中位数。x86_64 为 288.45 → 305.62 微秒（+6.0%），i686 为 308.02 → 319.65 微秒（+3.8%）。
没有量真实安装、大文件和发布版。额外查号、查属性、改尾留在覆盖分支。

## 余项和复测

同一把写句柄可以避免重新按名清空源件。允许覆盖时，第一次查名前已换成另一份无关文件仍可能覆盖它。
查不到文件号的卷可能无法覆盖。字符设备和管道仍跳过截短，多一次查名打开对它们的影响未测。
打开后换名会跟着原目标写，不能保证原路径最后指向这份副本。截短后的读写失败仍可能只留下部分正文。
同长改写、跨卷删源前最后一次核对后的换名、非固定文件号盘和跨进程待测。

在独立验收树根按[原脚本](move-copy.md)运行，已含新题。另验真双卷先导出 KEAINIE_TEST_OTHER_VOLUME，指向另一测试卷的空目录。
本次另用同一宿主串行测了 fclasses.c。

~~~sh
sed -n '/^~~~bash$/,/^~~~$/p' docs/research/move-copy.md | sed '1d;$d' | bash
~~~
