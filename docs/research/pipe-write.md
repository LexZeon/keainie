# 本地字节管道写满以后（B208）

[原题](../../tools/nt-answers/pipes.c)的 [Server 2025 64 位答卷](../../tools/nt-answers/pipes/windows-2025.tsv)
和 [32 位答卷](../../tools/nt-answers/small32/pipes.windows-2025.txt)都给出同一个顺序。
配额 4096，连写两笔 4000。第二笔挂起时，读端已经能看见 8000。读走 1000，第二笔仍挂着。
再读 3500，写端报告整笔 4000 成功。配额为零时，写 hello，读走 hel 仍要等，读完 lo 才完成。
[前次](pipe-quota.md)只修了查量，[gap-c](gap-c.md)处理了不等写。这次改愿意等的那条路。

## 怎样等

- [实例](../../base/crates/host/src/pipes.rs)在两头都包成文件后，把读端的描述符借给对面的写队。
  每个方向独立。写队里查量，只要读端的借用锁。关文件和交给别的进程前撤回，断开时先收旧写队再换描述符。
  不用写队回头拿实例锁，也不用写队去拿对面的读队。
- [写队](../../base/crates/host/src/pipes/end.rs)沿用原来的套接字。最近查到的未读字节加上后来交来的写，仍在配额内就能直接完成。
  可能超额才查对面 FIONREAD。确实满了，把 SO_SNDLOWAT 调成发送缓冲大小减配额。
  按 macOS 的 setsockopt(2)、kqueue(2)，同步线程和异步引擎都等可写通知。醒了核对门槛，不重发。
  本机 socketpair 试了 65536 字节缓冲，低水位 61440。未读 4097 时没有事件，4096 时 EVFILT_WRITE 报 61440。
- 真机 sync_write_full 只等腾出配额，flush_waits 要等读空。写队有超额的请求时先用它的门槛，完成或撤销后再换回去。
  等待中对面关闭答 c000014b，主动断开答 c00000b0。重连重新登记。
- 真机 big_cancel 读走 50000 后撤掉写入的 60000，剩下的 10000 也消失。写队一次只送队首一笔。
  取消时持写队锁和接收端借用锁，未读量不超过本笔已送量才能确定是它的尾段，用非阻塞 recv 取走。
  还有上一笔混在前面时保留缓冲，避免丢掉已成功的字节。第三笔还排在后面时真机能看到多少、撤掉中间一笔怎么读，
  等[混排题](questions-for-windows.md#self-c-036b208)答卷。两种位数都用 MinGW 加 -Wall -Wextra -Werror 编过。

## 前后对照

从 6785cd11f 的宿主开始，用同一个 rt。临时副本只去掉 pipes.c 的 across() 调用，无头单屏串行跑，
宿主的字体目录、卷缓存和卷时间临时限制到工作树，测后还原。总卷 228 行，本轮只比同进程 208 行，按非空行及重复次数核对。
两种位数各 188 → 200，原来对的没少。新版各跑两遍，输出逐字相同。原卷的 20 行跨进程题没跑，small.txt 的底不改。
以下摘两种位数都相同的输出，先旧后新。

~~~text
Pipes/full_waits	1 e0 st=0 set=1
Pipes/big_cancel_peek	1 e0 got=4 all=10000 left=4294967292 zzzz
Pipes/sync_write_full	50 0

Pipes/full_waits	0 e997 st=103 set=0
Pipes/big_cancel_peek	1 e0 got=0 all=0 left=0
Pipes/sync_write_full	50 1
~~~

[逐行脚本](../../tools/nt-answers/pipes.sh)从例外里去掉这 12 行，另去掉 gap-c 后已相同的 nowait_write_big、
nowait_peek、anon_read_closed。还差 listening_state 和七行 raw_peek。跨进程、消息管道、外来的管道、
找不到本地接收端或不能设置水位时仍沿用原来的写完成时机。超过 Mac 缓冲的大笔写仍分段送入。
连接刚建立而本地读端还没登记的短时间里也可能提前完成。没测真实安装器。

[单测](../../base/crates/host/src/pipes/tests/quota.rs)的前五组改前在 aarch64 全失败。
改后还核了刷新、撤队尾、双向和重连。[第 24 类入口](../../base/crates/host/src/calls/pipe.rs)在第二笔挂起时查两端，读完核状态块和事件。
同进程同步写 64 字节再读回，aarch64 调试版每批一万次，七批中位从 773 到 818 纳秒，慢约 5.8%。
这个数含读回，没量真实程序。单独复测用下面的 round_trip。

## 沙盒外复跑

有 rt、night-tools、两套 MinGW 和 timeout 的独立 Mac 验收副本根目录。核对整卷下限和本次十二行。
另在真 Windows 运行[混排题](questions-for-windows.md#self-c-036b208)。

~~~bash
(
set -euo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/pipe-write.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home"
mkdir "$KEAINIE_HOME"
(cd base && cargo test --locked -j 3 --target aarch64-apple-darwin -p base-host --lib pipes::tests::quota::round_trip -- --ignored --nocapture)
SMALL_STRICT=1 bash night-tools/small.sh pipes.c | tee "$work/run"
awk '$1=="pipes.c" && $2~/^[0-9]+$/ && $2+0 >= $3+0 {n++} END {exit n!=2}' "$work/run"
out=$(sed -n 's/^细账在 \(.*\)（看完删掉）$/\1/p' "$work/run")
test -n "$out"
rows='^Pipes/(full_waits|full_read_1000|big_write|big_read|big_cancel(_peek|_read)?|no_quota_write|no_quota_read|other_closed_write|disconnect_write|sync_write_full)[[:space:]]'
for suff in '' -32; do
  ref=pipes/windows-2025.tsv
  if [ -n "$suff" ]; then ref=small32/pipes.windows-2025.txt; fi
  grep -E "$rows" "tools/nt-answers/$ref" > "$work/ref"
  grep -E "$rows" "$out/pipes$suff.txt" > "$work/got"
  test "$(wc -l < "$work/ref")" -eq 12
  diff -u "$work/ref" "$work/got"
done
)
~~~
