# 递归监看时，旧文件多了新名字（B141②）

微软 [CreateHardLinkW](https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-createhardlinkw) 和 [Hard Links and Junctions](https://learn.microsoft.com/windows/win32/fileio/hard-links-and-junctions) 说明同一文件可以有多个名字。
[ReadDirectoryChangesW](https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-readdirectorychangesw) 的 FILE_NOTIFY_CHANGE_FILE_NAME 包括新增文件名，bWatchSubtree 决定是否听子目录。
[FILE_NOTIFY_INFORMATION](https://learn.microsoft.com/windows/win32/api/winnt/ns-winnt-file_notify_information) 的 FILE_ACTION_ADDED 为 1，名字相对于监看根目录，不带末尾的空字符。
真 Windows 的 [watched 答卷](../../tools/nt-answers/two-files/watched.windows-2025.txt) 里有子目录文件移入和临时文件很快消失的次序。硬链接额外引起哪些属性及写入通知，另留[真机题](questions-for-windows.md#self-d-009b141)。

## 为什么漏

底座只列开始盯的那一层。更深的地方不逐层打开。APFS 上用开始盯时的文件号判断是不是后来新建的，别的盘还看建立时间。给老文件添名字，这两样都不新。只凭链接数又分不清新旧名字，Mac 的「建过」还可能是先前的标志。

同一进程里，底座知道哪次建链接成功。现在只在确实新增名字时，给动手以前已经开始盯的同卷监看者记下相对名和文件号。目标按目录句柄找的，问那个目录现在在哪。源文件的句柄可能给出另一个名字，见 [ADR 0254](../adr/0254-hard-links-and-delete-per-name.md)。
和普通新文件共用原来最多五万项的记录。Mac 先说到而且当时没认准，按同名同号补报一次。其他情况等事件队列按原次序处理。文件表和监看的锁都放开以后才交给等待者。没有在建链接时递归扫盘。

没有改覆盖别的文件、只改大小写、内容或属性通知的规则。别的进程或 Mac 程序建的链接没有本进程的记录，仍可能漏。监看根目录同时搬家、Mac 合并或漏掉消息，也还要实测。原报告 120 组随机场景里的 15 处差异没有在本轮重跑。

## 回放

宿主单测在新目录先写好 in/old，再经底座建硬链接，核对磁盘文件号。按 Mac 事件的格式回放，检查返回的每个字节。修前在中文名这一步失败。

~~~text
  left: None
 right: Some(Taken { status: Status(0), bytes: [0, 0, 0, 0, 1, 0, 0, 0, 10, 0, 0, 0, 105, 0, 110, 0, 92, 0, 176, 101, 13, 84] })
~~~

修后还测了单段名字、重复送达和比开始记号更早的事件编号。通知单测另测先听到后确认、两个新名字共用一个号、同名旧号先删、很快删掉、筛选和缓冲区放不下。随机测试是 notify 原有的 4000 串，和上面的 120 组分开算。

## 本轮结果

base 的 fmt 通过。x86_64、aarch64 的全目标 clippy 加 -D warnings 都退出 0，构建脚本回显过 xcrun 和 cc 的 confstr 警告。两边各有以下两组结果。第一组是宿主的五项链接回归和一项实盘加回放，第二组是全部通知单测。

~~~text
test result: ok. 6 passed; 0 failed
test result: ok. 29 passed; 0 failed
linkroot.c	139	139
linkroot.c	139	139
~~~

linkroot 两行是底座上 64、32 位 Windows 小题，日志有「别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」和「底座还没做这个系统调用的这种用法：NtDeviceIoControlFile（0x7）」。
新题两种位数均编过。64 位在沙盒里退出 1，停在请求监看这一步，没跑 32 位。以下不能当成没有变化。

~~~text
底座还没做 NtNotifyChangeDirectoryFile 的 Mac 不让盯这个文件夹（子号 1）
底座还没做 NtNotifyChangeDirectoryFile 的 Mac 不让盯这个文件夹（子号 21）
WL/1 tree=1 brief=0 watch=1450 incomplete
WL/1 tree=0 brief=0 watch=1450 incomplete
WL/1 tree=1 brief=1 watch=1450 incomplete
WL/15 tree=1 brief=0 watch=1450 incomplete
~~~

## 沙盒外复测

在有 rt 和 night-tools 的工作目录根运行。linkroot 两份各 139，watched 原卷 27。再看新题的四行，和同位数的真 Windows 逐条对照。WL/1 的第一行听整个目录树，应能看到新增名字。第二行只听顶层。后两行记录马上删除及混合筛选时的实际次序。小题脚本打印的细账另留。

```sh
(
set -e
mkdir -p target-cx
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx" CARGO_BUILD_JOBS=3
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
work=$(mktemp -d "$PWD/target-cx/check009.XXXXXX")
export KEAINIE_HOME="$work" TMPDIR="$work"
bash night-tools/small.sh linkroot.c two-files/watched.c
base="$PWD/target-cx/bin/keainie-base"
for arch in x86_64 i686; do
    exe="$work/watchlink-$arch.exe"
    "$arch-w64-mingw32-gcc" -std=c11 -O1 -static -Wall -Wextra -Werror tools/nt-answers/two-files/watchlink.c -o "$exe"
    mkdir "$work/$arch"
    (cd "$work/$arch"
     export KEAINIE_HOME="$PWD"
     result=0
     "$base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$exe" || result=$?
     "$base" --stop 1
     exit "$result")
done
case "$work" in "$PWD"/target-cx/check009.??????) rm -rf "$work" ;; esac
)
```
