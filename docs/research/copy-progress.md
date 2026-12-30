# 复制和跨盘移动时取消（B209、B141⑩）

微软 [CopyFileExW](https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-copyfileexw) 和
[CopyProgressRoutine](https://learn.microsoft.com/windows/win32/api/winbase/nc-winbase-lpprogress_routine)
区分取消、停止和静默。取消要删除未完成的目标，停止留下已写部分，静默只关掉后续回调。
[MoveFileWithProgressW](https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-movefilewithprogressw)
在允许跨卷时可以复制后删源。旧清单（用 `tools/wine-checks/stubs.py` 生成）中 kernel32 和 kernelbase 的 CopyFileExW 都只有部分实现。
[0789](move-copy.md) 接住了读写失败，仍会忽略取消标志和回调，跨盘时照常删源。

## 这次接了哪一段

[0790](../../base/wine-patches/0790-copy-progress.patch) 只接普通文件缺省流。CopyFileEx 的 A、W 版和跨盘移动共用一次复制。
开始时报告流号 1、总长和两个打开的句柄。每次读到的一块写完才报告进度，短写按实写量累计。
底座每次最多读 65536 字节，这个大小不是接口保证。最后一次回调也在删源前。回调只用本次调用的参数，返回时才继续读写。
MoveFileWithProgressA 有回调时另存转换后的源名，否则回调再转一次路径就能改掉收尾时要核对的名字。

- 开目标前已取消就保留旧稿。复制中即使回调已要求静默，也逐块检查取消标志。停止和取消均答 1235（ERROR_REQUEST_ABORTED），不进删源分支。
- 只有传回调或取消标志才让目标共享删除。取消时按目标名打开链接本身，依[文件号](../adr/0294-file-information-by-handle.md)和已写长度核对，
  用[第 64 类](../adr/0249-dispose-on-close.md)按核过的句柄删除。换成别的文件、长度变了、无法确认或不能删就保留。单凭文件号会误删被原地截短的新稿，见第 36 组。
- 以上保留新稿是底座的保护措施。共享方式、空文件的回调次数、取消标志与回调同一刻变化的顺序、最后一块停止等细节待[真机答卷](questions-for-windows.md#self-c-029b209)。
  同长度改写、核对后的换件仍有空当。覆盖已经开始就无法还原原有目标。未做命名流、断点续传。CopyFile2 的消息和 pfCancel 见[后续实测](copy2.md)。

## 两种位数的结果

从 9a02236f4 上留的 wine/src 和 rt 起。两文件各从改前源码用 patch -F0 回放并 cmp 一致，用 make -j3 重编 kernelbase 和 kernel32 的两种位数，换入 rt。
没重打全串。测试宿主临时把系统卷缓存、卷时间和字体目录限在工作树，已还原。沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，只测同进程。

[跨盘夹具](../../base/tests/move-copy.py) 让改名答 STATUS_NOT_SAME_DEVICE，实际读写和回调都用底座。
旧版取改前两个源文件，略过当时还没有的 cancel_copy。x86_64 和 i686 各从 13/37 失败到 0/37。原 24 组都通过。
新增 13 组包括进度参数、取消和停止、静默、最后一块、换源和目标、清理失败、短写、读错、A 版重入、静默后取消和原地截短。
13 组都要求收到流开始通知，所以不能算成 13 个独立缺陷。以下是两边相同的行。-1 是名字不存在，3 是核过内容的新稿。

~~~text
25 ok=1 err=0 from=-1 to=131079 saved=-1 swap=0 deny=0 FAIL
26 ok=1 err=0 from=-1 to=131079 saved=-1 swap=0 deny=0 FAIL
move-copy failed=13/37

25 ok=0 err=1235 from=131079 to=-1 saved=-1 swap=0 deny=0 PASS
26 ok=0 err=1235 from=131079 to=65536 saved=-1 swap=0 deny=0 PASS
30 ok=0 err=1235 from=131079 to=3 saved=65536 swap=1 deny=0 PASS
36 ok=0 err=1235 from=131079 to=3 saved=-1 swap=1 deny=0 PASS
move-copy failed=0/37
~~~

[实库题](../../tools/nt-answers/two-files/copy-progress.c) 直接调用 CopyFileEx。两边改前都没有回调，预置取消标志仍把原有的三字节目标覆盖。
改后第二组中，stop-part 的目标内容等于源的前 65536 字节，nested 在回调里又复制了一份。

~~~text
pre-existing ok=1 err=0 from=1048583 to=1048583 starts=0 chunks=0 last=0 bad=0 inner=0

pre-existing ok=0 err=1235 from=1048583 to=3 starts=0 chunks=0 last=0 bad=0 inner=0
cancel-part ok=0 err=1235 from=1048583 to=-1 starts=1 chunks=1 last=65536 bad=0 inner=0
stop-part ok=0 err=1235 from=1048583 to=65536 starts=1 chunks=1 last=65536 bad=0 inner=0
nested ok=1 err=0 from=1048583 to=1048583 starts=1 chunks=17 last=1048583 bad=0 inner=1
copy-progress failed=0/15
~~~

原同卷复制到自己、硬链接和覆盖也过。旧题 deleting、linkroot、rename 两种位数各 18、139、95 行，corners 8、posix 51 行，都达到原底。
两架构各跑宿主 37 项、NT 21 项，含跨盘返回、父目录换位、共享删除、只读、关时删和改名。

## 沙盒外复测

在备好 night-tools、Wine 构建树和 rt 的独立验收树根，运行[跨盘移动的整串命令](move-copy.md#沙盒外复跑)，两库一起重建。
另验真双卷时，先导出 KEAINIE_TEST_OTHER_VOLUME 指向另一测试卷上的空目录。两个方向都看 cancel、stop 的源是否完整，
cancel 的目标是否消失，stop 的 length 是否等于 last。last 为零时没测到块完成回调。跨进程同时改写仍需另验。
