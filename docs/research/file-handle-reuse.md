# 同一次文件查询用同一个打开对象（B200，2026-12-28）

## 依据

微软「NtQueryInformationFile」「FILE_ALL_INFORMATION」和真机 [q_stat.h](../../tools/nt-answers/q_stat.h)。
[64 位](../../tools/nt-answers/windows/windows-2025.tsv)和 [32 位](../../tools/nt-answers/windows32/windows-2025.tsv)
的 all_fields 都把同一文件的各项单查一遍，再和第 18 类比较。access_duplicated 表明权限看这次打开。
all_104、all_exact、all_one_short 和 all_sync_only 分别核对放不下、刚好、少一个字和只有同步权限。

同两份答卷的 basic_ra_only、rename_without_delete、dispose_no_delete_access、alloc_read_only 和 eof_read_only
给了设属性、改名、设删除、设分配量和文件尾的权限要求。[管道题](../../tools/nt-answers/chromium/pipemode.windows-2025.txt)
的 PM/server_80、PM/server_100 和客户端两行把读属性和写属性分开。没规定两个线程谁先取得句柄。

## 复现和修正

复查第 9、48 类查名时，沿着同样带名字的第 18 类往回看，发现它先按号码取文件，再查一次权限，最后又按号码取文件查名字。
另一线程在中途关掉这个号码，下一次打开可以立刻拿回它。此时成功的答复里，文件号和名字可能属于两个文件。
同样分开取权限的设置调用也需要修，尤其是截短文件、改名和删除。只在查询上复现了混用，没有观察到用户文件被改动。

[句柄表](../../base/crates/nt/src/handles.rs)的 get 已经在锁内取出对象和权限。[文件调用](../../base/crates/nt/src/file.rs)
和[管道调用](../../base/crates/nt/src/pipe.rs)保留这两项，[宿主](../../base/crates/host/src/calls.rs)拿同一个文件对象接上名字。
不延长句柄表的持锁时间，不在锁内查路径。并发改名、内容变化仍各有时序，这里只保证不混入其他打开对象。

[入口测试](../../base/crates/host/tests/file_identity.rs)用两个临时文件，长度分别为 1、3，权限为 0x80、0x100080。
一个线程交替放回同一号码 4096 次，另一个线程查 512 次。号码暂时空着时允许 INVALID_HANDLE。
成功时核对长度、文件号、权限和卷内名字。下列是 aarch64 改前一次的实际输出，次数随调度变化。

```text
assertion `left == right` failed: 答了 502 次，第一份混用 Some((3, 278604396, 1048704, "\\a"))，应为 [(1, 278604393, 128, "\\a"), (3, 278604396, 1048704, "\\two")] 之一
  left: 6
 right: 0
```

另一题用同一文件，依次给 100、104、108、110、128 字节，核对名字、写入长度、缓冲区和状态块。
只给读属性权限时检查六种设置遭拒，关掉后同一号码只给同步权，查全部应拒绝，原内容保留。

## 结果和待核对的地方

两架构各跑 base-nt 的 file 和 pipe 单测 22 项，base-host 的 file_identity 5 项、symlinks 43 项通过。
跳过挂盘、跨进程删除和并发改名。复用测试最后一轮的输出如下。

```text
aarch64 复用期间答了 508/512 次，混用 0 次
x86_64 复用期间答了 512/512 次，混用 0 次
```

原卷按两种位数分开跑，表内是得分和原下限。fclasses 的 query_18（0～120 字节）和 bad_handle_18 两种位数都逐行等于真机。

| 题 | 64 位 | 32 位 |
|---|---|---|
| fclasses.c | 452 / 452 | 455 / 455 |
| chromium/pipemode.c | 32 / 32 | 32 / 32 |
| rename.c | 95 / 95 | 95 / 95 |
| deleting.c | 16 / 16 | 16 / 16 |
| linkroot.c | 139 / 139 | 139 / 139 |

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。没有验证跨进程转交或真实应用。

另一件事见[补题](questions-for-windows.md#self-d-018b200)。第 18 类原来只检查前 104 字节可写，后面写名字时没看写入是否成功。
两种位数本地各 12 行，退出码 0。下面的 info 是十六进制。split 只有开头可写，18 报写了 280 字节，实际可写 104 字节。
extra 只有多给的部分不可写，三类都成功。真机对齐、检查多少和失败时已写的范围还没问到，未改这部分。

```text
NamePage/9_split    c0000005 io=a5a5a5a5 info=a5a5a5a5 changed=0
NamePage/18_split   00000000 io=00000000 info=118 changed=1
NamePage/48_split   c0000005 io=a5a5a5a5 info=a5a5a5a5 changed=0
```

## 沙盒外复测

在带 rt 和 night-tools 的工作目录根运行。pipes.c 含跨进程，两个版本原下限各 200。每题结束核对打印的分数和细账路径，确认收尾成功后清掉该题细账。

```sh
(
set -e
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/reuse.XXXXXX")
export TMPDIR="$work" KEAINIE_HOME="$work"
for arch in aarch64 x86_64; do
    (cd base && cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-host --test file_identity -- --test-threads=1 --nocapture)
done
for test in fclasses.c chromium/pipemode.c rename.c deleting.c linkroot.c pipes.c; do
    bash night-tools/small.sh "$test"
done
base="$CARGO_TARGET_DIR/bin/keainie-base"
mkdir "$work/guest"
for arch in x86_64 i686; do
    exe="$work/namepage-$arch.exe"
    "$arch-w64-mingw32-gcc" -std=c11 -O1 -static -Wall -Wextra -Werror tools/nt-answers/namepage.c -o "$exe"
    (cd "$work/guest"
     export KEAINIE_HOME="$PWD"
     result=0
     "$base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$exe" || result=$?
     "$base" --stop 1
     exit "$result")
done
case "$work" in "$CARGO_TARGET_DIR"/reuse.??????) rm -rf "$work" ;; esac
)
```
