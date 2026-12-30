# 同步管道的查看和断开（B241）

[pipewait.c](../../tools/nt-answers/pipewait.c) 的 [Server 2025 64 位卷](../../tools/nt-answers/pipewait/windows-2025.tsv)
和 [32 位卷](../../tools/nt-answers/small32/pipewait.windows-2025.txt) 在下列各题答得一样。
[上次补差](gap-c.md)剩的三行都是第二条线程来早了。这里的 stuck 是题目等两秒还没返回，随后会从另一端解除等待。

| 题 | 改前两种位数 | 改后两种位数，和真机相同 |
|---|---|---|
| peek_other | 1 e0 / waiting | stuck / waiting |
| peek_other_after | 1 e0 n5 / 1 e0 | 1 e0 n5 / 1 e0 |
| flush_disconnect_sync | 1 e0 / 0 e233 | stuck / stuck |
| flush_disconnect_sync_after | 1 e0 / 0 e233 | 1 e0 / 0 e109 |
| flush_disconnect | 1 e0 / 0 e233 | 1 e0 / 0 e233 |

- 匿名管道先读，另一线程 PeekNamedPipe 要等。对端写入 hello，读拿走五字节，查看也成功。
- 同步服务端写入 ab 后调用 FlushFileBuffers。按微软公开文档 FlushFileBuffers，服务端等客户端读完。
  此时另一个线程来 DisconnectNamedPipe，若立即断开，未读内容就丢了。真机两边都等。客户端直接关闭，刷新报 109，断开成功。
  异步服务端允许断开先做，刷新报 233。客户端正在刷、服务端断开也是 233。

## 在哪儿等

[控制码入口](../../base/crates/nt/src/control.rs)先核权限、状态块和输出，再按打开方式把同步查看交给
[文件](../../base/crates/host/src/files.rs)。[断开入口](../../base/crates/host/src/calls/pipe.rs)只在同步服务端等待。
两者都保留原来的文件对象，醒来不用重查可能已复用的句柄号。其他内部查看（第 24 类查量等）、异步查看和异步断开不走这条路。

[管道端](../../base/crates/host/src/pipes/end.rs)读队记等待查看的线程，写队记等待断开的线程。
在原来那把队锁内看有没有先前的同步读或刷新，有才登记。等的时候一把锁都不拿。前一笔完成或被撤时唤醒，
醒来再拿队锁，按[等候者编号](../../base/crates/host/src/pipes/sleep.rs)核对还有没有更早的请求。
后来又有读在等，也不让先来的查看一直等下去。换连接时，仍在队里的命令和原连接一起收尾。
这是同进程两个有答卷的先后关系。没有把其他读写、等连接、收发一问一答都串起来。出队到实际操作之间仍可能有别的线程先动。

## 本机复测

起点 88177bffe，同一份 rt，临时将字体扫描、系统卷缓存和卷时间限制到工作树，客体跑完还原。无头单屏串行运行。
按非空行和重复次数核对原卷，不改题目和计时阈值。每份共 43 行，含五行 default_ 开头的计时题。

| 位数 | 改前 | 改后 | 原程序再跑 | 保留原查看接口后定稿 | 除五行默认等待外 |
|---|---:|---:|---:|---:|---:|
| 64 | 38 | 40 | 41 | 40 | 35 → 38 → 38 → 38 |
| 32 | 38 | 41 | 42 | 42 | 35 → 38 → 38 → 38 |

同一份新版程序，default_0 两次分别落在 about 250、about 50，default_0_250 刚好相反。
部分 250 毫秒题也会落到 long。旧版 default_0 和 default_250 就已经偏晚。没有确定原因，small.txt 两行仍保留 40。

[入口单测](../../base/crates/host/src/calls/pipe/order.rs)最早两项在旧版分别提前返回和得到 0xc00000b0。
改后直接看队列登记，另测读走 ab 后正常刷新、撤掉先前的读、后来的读、按线程撤掉等待、两笔查看一起随旧连接收场。
[补题](questions-for-windows.md#self-c-038b241)两种位数各跑两遍，定稿再跑一遍，八行相同，以下只是底座自测摘录。复制句柄和组合撤销的真机错误号、次序仍待核。

~~~text
Order/rp0	before=258,258 cancel=0 then=258 peer=0,2 a=0,2 b=0,0
Order/rp2	before=258,258 cancel=0 then=0 peer=0,2 a=0,2 b=995,0
Order/fd0	before=258,258 cancel=0 then=258 peer=0,2 a=0,0 b=0,0
Order/fd3	before=258,258 cancel=0 then=0 peer=233,0 a=995,0 b=0,0
~~~

## 沙盒外复跑

本机报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。
在有 rt、两套 MinGW 和 timeout 的独立验收树根跑下面这组。含本轮跳过的 /dev/null 旧题和整份跨进程 pipes.c，
看 pipewait 的三行是否仍对，另查 default_ 的计时。真实安装器和真机复制句柄题另验。

~~~bash
(
set -euo pipefail
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/order.XXXXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work" KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$KEAINIE_HOME" "$work/trash" "$work/bin"
for arch in aarch64-apple-darwin x86_64-apple-darwin; do
    (cd base && cargo test -j 3 --target "$arch" -p base-host --lib -- pipes:: calls::pipe:: --test-threads=1)
done
(cd base && cargo build -j 3 --target x86_64-apple-darwin -p base-host)
b=$CARGO_TARGET_DIR/x86_64-apple-darwin/debug
so=$(find "$b/build" -name winemac.so -exec ls -t {} + | sed -n '1p')
test -n "$so"
cp -c "$b/keainie-base" "$b/libbase_host.dylib" "${so%/*}"/*.so "$work/bin/"
SMALL_JOBS=1 bash tools/nt-answers/small.sh "$work/bin/keainie-base" "$PWD/rt" "$work/check" pipewait.c pipes.c
find "$work/check" -name 'pipewait*.txt' -exec grep -E '^Wait/(default_|peek_other|flush_disconnect)' {} +
)
~~~
