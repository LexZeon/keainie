# 跨卷移动时等长改写（B141⑩）

微软 [MoveFileWithProgressW](https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-movefilewithprogressw)
说明，允许跨卷时先复制再删除，复制已完成、删不掉源件时仍答成功。
[真机 basic_nomtime_then_write](../../tools/nt-answers/windows/windows-2025.tsv) 写了数据，最后写入时间能不变。
[ADR 0251](../adr/0251-file-attributes-and-times.md) 还允许改回时间。
[上轮](move-flush.md)刷完目标再查长度、源件写入时间和两头的文件号。两个文件都没换名字、写完只改三个字节，
这几项全对得上。改源会丢掉后存的三个字节，改目标会丢掉唯一完整的原稿。

## 什么时候才删

[0795](../../base/wine-patches/0795-move-verify.patch) 只改跨卷复制成功后的删除条件。以下是底座防丢稿的取舍。
Windows 并发时能否另开写句柄、允许写时是否还删源，见[补题](questions-for-windows.md#self-c-034b141⑩)。

- 据 [FILE_ID_INFO](https://learn.microsoft.com/windows/win32/api/winbase/ns-winbase-file_id_info) 和真机 FileByHandle/ex_id，
  目标另开读句柄，先和原写句柄比卷号、文件号。保持写打开时原有的权限和共享方式。
- 据 [SetFilePointerEx](https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-setfilepointerex)
  和 [ReadFile](https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-readfile)，把源读句柄移回开头。
  复用复制的 64 KiB 缓冲区，每边最多读 32 KiB，按实际已复制的总量逐块比到末尾。空文件省掉回读。
  不再报进度，读错、短读、定位失败、目标只许写不许读、文件号不清或正文不同都保留源。
- 回读前后再比两边的最后写入时间和变更时间，防止刚比完开头，读到末尾时开头又变了。
  回读后仍查长度、原写入时间、源名和目标名，删用最初改名的句柄。要求写到盘上时先刷，刷失败仍报错。
  同卷改名、普通复制、取消和停止不走回读。

## 实测

从 2c9cf7a6a 的本地 Wine 树取源码。副本倒退重放 0789～0792、0794、0795、0820，patch -F0，kernelbase/file.c 和 kernel32/path.c 逐字节一致。
用 make -j 3 重编两种 kernelbase.dll，去调试信息换进 rt。未重打全串。
无头单显示器，宿主临时把卷缓存、建卷时间和字体目录限在树内，事后还原。
沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，只测同进程。

[夹具](../../base/tests/move-copy.py)只让最初改名答跨卷，用真实文件，指定在哪一步改写或报错。两种位数各 101 组。
文件长 131079，-1 表示不在，-3 表示指定三个字节变了，其他字节都对。改前改后各摘三行。

~~~text
85 ok=1 err=0 from=-1 to=131079 saved=-1 swap=1 deny=0 FAIL
87 ok=1 err=0 from=-1 to=-3 saved=-1 swap=1 deny=0 FAIL
flush=1 delete=1 order=0 89 ok=1 err=0 from=-1 to=-3 saved=-1 swap=1 deny=0 FAIL
move-copy failed=13/101

85 ok=1 err=0 from=-3 to=131079 saved=-1 swap=1 deny=0 PASS
87 ok=1 err=0 from=131079 to=-3 saved=-1 swap=1 deny=0 PASS
flush=1 delete=0 order=0 89 ok=1 err=0 from=131079 to=-3 saved=-1 swap=1 deny=0 PASS
move-copy failed=0/101
~~~

85～89 分别改源件开头、目标开头、跨块边界、末三个字节、刷盘中的目标。旧版五组都删源。
90～97 测回读打开、身份、两头读错、短读、定位失败、读过后改开头和换名。旧版没走这些插入点，不能多算八个丢稿缺陷。
98～100 同内容重写、单字节、恰好 65536 字节仍能移走。后又加强时间读回和故障触发条件，改后两种位数重跑均为 0/101 失败。

[锁和链接题](../../tools/nt-answers/two-files/move-copy-locks.c)配[临时 DLL](../../base/tests/move-copy-locks.py)模拟跨卷。
最后一次块进度里另开句柄改六字节并恢复写入时间。两种位数在实库各过 4 行，临时库各过 23 行，含下面三行。

~~~text
MC/edit-source ok=1 err=0 src=edited dst=old saved=- alias=- tried=1 edit=0 restore=0
MC/edit-target ok=1 err=0 src=old dst=edited saved=- alias=- tried=1 edit=0 restore=0
MC/edit-through ok=1 err=0 src=old dst=edited saved=- alias=- tried=1 edit=0 restore=0
~~~

实库各过 copy-target 11、copy-progress 15、copy2 18 组。小题 10 份均达原底，deleting 各 18，fclasses 477、480，
linkroot 各 139，rename 各 95，64 位 corners 8、posix 51。达底不代表全对。

## 多读一遍的开销

本机调试宿主，临时把前后两版函数编进同一份夹具（-O1），单卷模拟跨卷。
空目标，仅 MOVEFILE_COPY_ALLOWED，无回调。QueryPerformanceCounter 只计移动，建源和逐字节验结果在计时外。
每组交替先后 9 对，丢第一对，其余 8 批的单次平均耗时取中位数。小两档每批 8 次，大档 3 次。单位为微秒。

| 字节 | 64 位改前 | 改后 | 增幅 | 32 位改前 | 改后 | 增幅 |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 4096 | 914.59 | 979.02 | 7.0% | 834.35 | 945.54 | 13.3% |
| 131079 | 938.38 | 1051.85 | 12.1% | 884.21 | 1031.87 | 16.7% |
| 2097155 | 1882.27 | 2657.05 | 41.2% | 1554.05 | 2374.39 | 52.8% |

非空文件多读两份正文。慢盘和冷缓存可能更慢。未测真实双卷、跨进程、Windows 和大文件。
回读不是原子快照。已比过的部分再被改写且两种时间都不变、末次核对后换稿仍有空当。原有目标已被覆盖时不还原旧内容。
沙盒外按[跨卷复跑命令](move-copy.md#沙盒外复跑)验证，给另一测试卷的空目录才能测真双卷。
