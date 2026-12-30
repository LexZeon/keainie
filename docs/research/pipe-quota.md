# 字节管道的可写余量（B208，2026-12-28）

[安装器和帮手之间的管道](installs.md)能查出两端的配额。写了数据，对面还没有读走，再查时底座一直答能写满额。
[Server 2025 的 64 位卷](../../tools/nt-answers/pipes/windows-2025.tsv)和[32 位卷](../../tools/nt-answers/small32/pipes.windows-2025.txt)
中以下六行逐字相同。[原题](../../tools/nt-answers/pipes.c)在第 24 类 FilePipeLocalInformation 查十个 ULONG。
按微软 [MS-FSCC] 的字段次序，第六项是本端可读量，第八项是本端可写余量。

| 题 | 可读字节 | 可写字节 |
|---|---:|---:|
| anon_read | 0 | 4096 |
| anon_write | 0 | 4096 |
| anon_read_3 | 3 | 4096 |
| anon_write_3 | 0 | 4093 |
| full_shape | 0 | 0 |
| full_shape_other | 8000 | 4096 |

## 怎么查

按 [ADR 0173](../adr/0173-named-pipes.md)，本地管道是一对 Mac 套接字。试了 socketpair，写 3 字节、对面读 2 字节、再写 7999 字节，
发送端 SO_NWRITE 都是 0。EVFILT_WRITE 在 8192 字节缓冲上先给 8192、8189、8191，余下 192 字节时没有事件。
另一轮把低水位和缓冲都设成 65536，写 8000 字节后就没有事件。余量查询不能靠这两种办法。

- [宿主](../../base/crates/host/src/pipes/end.rs)只在本地字节管道查对端 FIONREAD。实例锁保护连接身份、查数和关前摘名。
  [建、开实例](../../base/crates/host/src/pipes.rs)时先包成文件，成功后才登记。断开换描述符也拿实例锁。旧客户端晚到的查询和关闭都要比对当前客户端。
- [NT](../../base/crates/nt/src/pipe.rs)从建实例一端的出站配额、另一端的入站配额扣除发出去仍未读的字节，下限为零。相反方向的字节不扣。
- 两次查量之间仍可读写，十个字段不保证同一瞬间。只看到本进程一端、Mac 带进来的管道、消息管道、查量失败仍答原配额。
  消息管道有底座自己加的长度头。[补问](questions-for-windows.md#self-c-020b208)两端配额不同和半条消息的情形。
  仍按 Mac 缓冲决定写完和等待，不改写请求、撤销和唤醒时机。报零后写仍可能马上成功。

## 实测

[入口测试](../../base/crates/host/src/calls/pipe.rs)用 4096 字节配额的一对管道，检查状态块、十个字段、缓冲区后的哨兵及读回的 abc。
原题的后两行另建最多四个实例的管道，入口单测复用最多一个实例的管道，分两次各写 4000 字节。
改前 aarch64 在写端查量失败，改后同一题通过，反向超额也答零。

~~~text
  left: [0, 2, 1, 1, 4096, 0, 4096, 4096, 3, 0, 4294967295]
 right: [0, 2, 1, 1, 4096, 0, 4096, 4093, 3, 0, 4294967295]
~~~

[连接测试](../../base/crates/host/src/pipes/tests.rs)还查两端各有数据、读走一字节、断开再连、旧客户端迟关、文件关闭但还留着端点对象、
用复制的描述符读和只剩另一份时的回退。继承用本进程的独立描述符模拟。两架构的宿主和 NT 单测分别输出如下。

~~~text
aarch64 host  test result: ok. 40 passed; 0 failed; 0 ignored; 0 measured; 1079 filtered out; finished in 8.28s
aarch64 nt  test result: ok. 24 passed; 0 failed; 0 ignored; 0 measured; 1140 filtered out; finished in 0.00s
x86_64 host  test result: ok. 40 passed; 0 failed; 0 ignored; 0 measured; 1190 filtered out; finished in 8.78s
x86_64 nt  test result: ok. 24 passed; 0 failed; 0 ignored; 0 measured; 1140 filtered out; finished in 0.00s
~~~

首轮 aarch64 的旧测试 closing_on_the_move_leaves_the_number_alone 打开了 /dev/null 作字符设备，定稿两架构均跳过该题。
根与底座的格式、两架构全目标 Clippy 禁警告通过。[管道对答脚本](../../tools/nt-answers/pipes.sh)从已知差异中移除 anon_write_3 和 full_shape，
bash -n、ShellCheck 通过。未改 small.txt 的分数。新题两种位数用 MinGW 加 -Werror 编过，没在 Windows 运行。

## 沙盒外复验

带 rt、night-tools、两套 MinGW 和 timeout 的 Mac 验收副本根目录，另留足够空间给临时 C 盘。整题会开子进程，本轮未跑。
先查各自不低于原下限，再对两份原卷各核六行。细账目录由脚本打印。

~~~bash
(
set -euo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/quota.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home"
mkdir "$KEAINIE_HOME"
bash night-tools/small.sh pipes.c | tee "$work/run"
awk '$1=="pipes.c" && $2~/^[0-9]+$/ && $2+0 >= $3+0 {n++} END {exit n!=2}' "$work/run"
out=$(sed -n 's/^细账在 \(.*\)（看完删掉）$/\1/p' "$work/run")
test -n "$out"
rows='^Pipes/(anon_(read|write)(_3)?|full_shape(_other)?)[[:space:]]'
for suff in '' -32; do
  ref=pipes/windows-2025.tsv
  if [ -n "$suff" ]; then ref=small32/pipes.windows-2025.txt; fi
  grep -E "$rows" "tools/nt-answers/$ref" > "$work/ref"
  grep -E "$rows" "$out/pipes$suff.txt" > "$work/got"
  test "$(wc -l < "$work/ref")" -eq 6
  diff -u "$work/ref" "$work/got"
done
)
~~~
