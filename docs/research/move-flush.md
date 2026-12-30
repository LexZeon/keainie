# 跨盘移动要求写到盘上（B141⑩）

微软 [MoveFileExW](https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-movefileexw)
和 [MoveFileWithProgressW](https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-movefilewithprogressw)
说明，允许跨卷时可以复制再删除。MOVEFILE_WRITE_THROUGH 要等复制的内容写到盘上。复制已成功而源件删不掉，仍答成功。
[FlushFileBuffers](https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-flushfilebuffers)
要用能写的句柄。[Server 2025 原卷](../../tools/nt-answers/windows/windows-2025.tsv)中 NtFlushBuffersFile/file
答 `00000000 io=00000000 info=0`，read_only 答 `C0000022`。

## 哪一步会丢错

[原跨盘移动](move-copy.md)在改名答跨卷后，只把是否准许覆盖传给复制函数。哪怕要求写盘，最后一块交完、设完属性就去核对两头和删源。
[0794](../../base/wine-patches/0794-move-write-through.patch)把原改名句柄和写盘要求一起传下去，和复制标志分开。
只在要求写盘且跨卷复制成功时，用原目标写句柄刷一次。等刷完才核对两头和决定删源，避免按等待前的名字删。
刷失败就保留源件，把错误存到两个文件句柄都关完后交回。取消、停止、读写失败沿用原有收尾。

[宿主](../../base/crates/host/src/files.rs)原先见 F_FULLFSYNC 失败就试 fsync，后者成功会把设备错也变成成功。
按 [ADR 0242](../adr/0242-file-locks-for-sqlite.md) 和 Apple fcntl(2)、fsync(2)，已打开的普通文件只在不认命令或不支持时
（EINVAL、ENOTSUP、EOPNOTSUPP）退到 fsync。其余直接沿用 status_of，EIO 报 IO_DEVICE_ERROR，ENOSPC、EDQUOT 报 DISK_FULL。
这里影响普通文件的所有 FlushFileBuffers 调用。单测抽出完整刷盘失败后的分支，给它错误号，普通刷盘用真实可写文件。
旧分支在 EIO 时答 `left: Ok(())`，应为 `right: Err(Status(3221225861))`。改后两架构都过，另在同一文件上正常刷盘并读回。

## 同卷实测

本地 Wine 源码到 0792。先补 0820 测改前，再从 0792 按顺序回放 0794、0820，patch -F0 通过，与在 0820 上作同样改动的文件 cmp 一致。
另用两份源码倒退并重放 0789～0792、0794、0820，kernelbase/file.c、kernel32/path.c 均与编译树一致。
make -j 3 重编两种位数的 kernelbase.dll，去调试信息换入 rt。没重放全部补丁。客体测试宿主临时限制卷缓存、卷时间和字体目录，源已还原。
沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，只验同进程。

[夹具](../../base/tests/move-copy.py)把改名答成跨卷，检查写句柄、长度、属性设置与刷盘、删除的先后，逐字节读回。
以下两种位数结果相同。73 模拟设备错误，74 模拟盘满，84 刷只读的源句柄。改前根本没走到这三处。
82、83 分别在进入刷盘时换掉源名、目标名。3 是另存的新稿，-1 是没这个名字。旧版 11 个失败都与同一处漏刷有关。

~~~text
flush=0 delete=1 order=1 73 ok=1 err=0 from=-1 to=131079 saved=-1 swap=0 deny=0 FAIL
move-copy failed=11/85

flush=1 delete=0 order=0 73 ok=0 err=1117 from=131079 to=131079 saved=-1 swap=0 deny=0 PASS
flush=1 delete=0 order=0 74 ok=0 err=112 from=131079 to=131079 saved=-1 swap=0 deny=0 PASS
flush=1 delete=0 order=0 82 ok=1 err=0 from=3 to=131079 saved=131079 swap=1 deny=0 PASS
flush=1 delete=0 order=0 83 ok=1 err=0 from=131079 to=3 saved=131079 swap=1 deny=0 PASS
flush=1 delete=0 order=0 84 ok=0 err=5 from=131079 to=131079 saved=-1 swap=0 deny=0 PASS
move-copy failed=0/85
~~~

两边各 `copy-target failed=0/11`、`copy-progress failed=0/15`、`copy2 failed=0/18`。
[字节锁题](../../tools/nt-answers/two-files/move-copy-locks.c)各实库 4 行、[临时 DLL](../../base/tests/move-copy-locks.py)
20 行通过（含前 4 行）。临时 DLL 只在 through-deny 把刷盘句柄换成只读的，让底座真正拒绝，核对错误一路传回 MoveFileExW。

~~~text
MC/through ok=1 err=0 src=- dst=old saved=- alias=-
MC/through-lock ok=0 err=33 src=old dst=part saved=- alias=-
MC/through-deny ok=0 err=5 src=old dst=old saved=- alias=-
~~~

单卷旧题 10 份都达原底。deleting 各 18，fclasses 477、480，linkroot 各 139，rename 各 95，corners 8，posix 51。
达底仍有差异，Linkroot/itself_dot_dot 两边均答 c0000033。旧卷另报未做的用法，NtDeviceIoControlFile 0x7、NtQueryInformationFile 0x11、NtQueryVolumeInformationFile 0x49 和 NtSetInformationFile 0x27。

## 等刷盘花多久

同一无头调试宿主里，临时把改前和改后的复制、移动函数一起编进夹具（-O1），不替换 FlushFileBuffers。
改名答跨卷，每次搬 131079 字节到空名，带 COPY_ALLOWED 和 WRITE_THROUGH，无回调。用 QueryPerformanceCounter 只计移动，
建源、读回核对和删目标在计时外。每批 8 次，交替先后，去掉第一对后各 8 批取单次中位数。

| 客体 | 改前 | 改后 |
| --- | ---: | ---: |
| x86_64 | 860.84 微秒 | 3415.63 微秒 |
| i686 | 927.68 微秒 | 3375.74 微秒 |

未要求刷盘的原 70 组没多刷，未量实际软件。没改同卷改名、目录项持久化、设属性失败的处理。刷错不回滚已覆盖的目标。
同长改写、最后核对后换名仍有风险。未测真盘满、设备故障、断电、跨进程和真实双卷。刷失败保留源件是底座防丢稿的取舍。
沙盒外在独立验收树根按[跨盘移动脚本](move-copy.md#沙盒外复跑)重编重跑，另验 [Windows 双卷题](questions-for-windows.md#self-c-033b141⑩)。
