# 异步消息管道的查看结果（B241）

[原题](../../tools/nt-answers/pipes.c)的 Server 2025 [64 位卷](../../tools/nt-answers/pipes/windows-2025.tsv)和
[32 位卷](../../tools/nt-answers/small32/pipes.windows-2025.txt)在 raw_peek 七行答得一样。
两端异步，客户端按字节读。NtFsControlFile 返回 103（十六进制 STATUS_PENDING），
紧接着看状态块，已经是成功或 80000005（STATUS_BUFFER_OVERFLOW）。没消息和头一条是空消息，字节数都是零，条数不同。
同样是消息管道，bytes_across_peek 同步查看，直接返回 0。

## 哪一层答什么

- 据微软 NtFsControlFile 和 [MS-FSCC] FSCTL_PIPE_PEEK Reply，沿用[查看命令](../../base/crates/nt/src/control.rs)。
  已查到的管道直接交给它，头四项和数据都从同一端取。同步查看仍[等先前的读](pipe-order.md)。
- [宿主入口](../../base/crates/host/src/calls/pipe.rs)按管道类型区分，不能只看读模式。
  异步消息查看只在成功或短答时按挂起请求收尾，先把结果写到程序自己的状态块，再按原有请求规则通知。
  管道锁在通知前已经放开。没有后台线程。无读权限不碰状态块，连头也放不下沿用参数错。
- [0800](../../base/wine-patches/0800-pipe-peek.patch) 配套改 kernelbase。PeekNamedPipe 遇到 103 取这次状态块里的结果。
  底座在返回前完成这一点是前提。将来如果改成真正延迟完成，就要一起改这里，给这次查看单独的等待对象。
  按微软 PeekNamedPipe，短答也交出抄到的部分。另据 listening、listening_state，实例数不限时第 24 类仍答 4294967295，
  GetNamedPipeInfo 换成 PIPE_UNLIMITED_INSTANCES（255）。
- [入口单测](../../base/crates/host/src/calls/pipe/order.rs)查空队、零容量、短答后的哨兵、原文还能读、复制句柄的权限和端口。
  事件和端口按微软 NtFsControlFile、I/O Completion Ports 及已有的[请求收尾规则](../../base/crates/host/src/request.rs)核对。
  两者同用时的真机细节、异步字节管道另有[补题](questions-for-windows.md#self-c-042b241)。带完成例程仍未接。

## 实测

从 e91b3919a 和本地 rt 开始。用 patch -F0 在本树 Wine 的 kernelbase/sync.c 回放，和编前预期文件逐字相同。
用 make -j 3 重编 x86_64、i386 两份 kernelbase.dll，去调试信息后换进 rt。未从树外重新取 Wine。
客体无头、单显示器，测试期间将卷缓存、卷时间和字体路径临时限到本树，测后还原再编。

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。
原卷共 228 行，只在临时副本去掉 across() 那一次调用。按非空行和出现次数对照，同进程两种位数各从 200/208 到 208/208，
改后两遍逐字相同，再按顺序和两卷各自的前 208 行比也相同。下列先旧后新，摘两种位数都相同的输出。

~~~text
Pipes/listening_state	1 e0 0 1 | 1 e0 5 0 0 4294967295
Pipes/raw_peek_part	80000005 st80000005 i19 state=3 all=5 count=1 length=5 ghi
Pipes/listening_state	1 e0 0 1 | 1 e0 5 0 0 255
Pipes/raw_peek_part	103 st80000005 i19 state=3 all=5 count=1 length=5 ghi
~~~

[逐行脚本](../../tools/nt-answers/pipes.sh)去掉这八条例外。跨进程 20 行没测，small.txt 整卷底不动。
pipewait.c 单跑 peeks 两种位数各两次都答 `Wait/peek_while_reading	1 odd=0`。
[新题](../../tools/nt-answers/pipepeek.c)两种位数 12 行相同。其中一行如下。

~~~text
Peek/m31	ret=103 now=80000005 wait=0 final=80000005,19 header=3,5,1,5 next=cc packet=234,19,13,1 win=1,3,5,2,ghi extra=258
~~~

五字节消息，抄出三个，状态块长度 19 含 16 字节头。事件已触发，取到一个短答包，Win32 再看还有五字节。
异步字节管道带事件三行仍答 c0000002，日志说「底座还没做这个系统调用的这种用法：NtFsControlFile（0x39）」。新题尚无真机答案。

## 沙盒外复跑

在备好原始 Wine、night-tools、rt、两套 MinGW 和 timeout 的独立 Mac 验收树根运行。含整卷和本轮未跑的 /dev/null 旧题。
检查两种位数实得和逐行脚本剩下的跨进程差异。新题再按问题单对真机。

~~~bash
(
set -euo pipefail
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 SMALL_JOBS=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/peek.XXXXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work"
mkdir "$KEAINIE_HOME" "$work/bin"
bash night-tools/dll.sh kernelbase
for arch in x86_64-apple-darwin aarch64-apple-darwin; do
    (cd base && cargo test -j 3 --target "$arch" -p base-host --lib -- pipes:: calls::pipe:: request::tests:: --test-threads=1)
done
(cd base && cargo build -j 3 --target x86_64-apple-darwin -p base-host)
b=$CARGO_TARGET_DIR/x86_64-apple-darwin/debug
so=$(find "$b/build" -name winemac.so -exec ls -t {} + | sed -n '1p')
test -n "$so"
cp -c "$b/keainie-base" "$b/libbase_host.dylib" "${so%/*}"/*.so "$work/bin/"
base=$work/bin/keainie-base
SMALL_COUNT=1 bash tools/nt-answers/small.sh "$base" "$PWD/rt" "$work/check" pipes.c pipewait.c
bash tools/nt-answers/pipes.sh "$base" "$PWD/rt"
)
~~~
