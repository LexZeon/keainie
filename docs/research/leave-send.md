# 停环境时等发送收尾（B142㉑，2026-12-28）

> 以下为旧提交 `70fc2c63` 的 self-d-024 记录。第二批复验另列。

微软 [send](https://learn.microsoft.com/windows/win32/api/winsock2/nf-winsock2-send) 说发成只表示收下了。
[closesocket](https://learn.microsoft.com/windows/win32/api/winsock2/nf-winsock2-closesocket) 的默认关法在后台接着送。
[net.c](../../tools/nt-answers/net.c) 的真 Windows 答卷（[64 位](../../tools/nt-answers/net/windows-2025.tsv)、[32 位](../../tools/nt-answers/small32/net.windows-2025.txt)）把进程退出也问了。

```text
Net/exit_sending_big_closed	0 all=1 bad=0 end=0
Net/exit_sending_huge_shut	0 all=1 bad=0 end=0
Net/exit_sending_big	0 all=0 bad=0 end=-10054
```

头两行分别是关套接字、只说不再发。第三行没关，不能看到发送队列非空就等。
这是程序自己退出的题。停环境给多久照 [ADR 0320 第四条](../adr/0320-one-home-per-environment.md)，真机题没量这段时间。

## 同进程复现

用一对本机流套接字，不监听端口。一次给底座 4 MiB，检查它已答整块收下、队列还有东西。先关，再从没开过窗口的宿主取要回给叫停者的答复，最后才让另一头读。
改前在 aarch64 上，接着让它跑能收全，这时叫停却看不出它忙。这里没实际结束进程。

```text
test net::tests::stop_sees_the_last_send ... FAILED
还没送完，答了 Standing { how: NotAsked, works: false, awaits: {} }，close=true
```

原来帮手会答最近有没有写文件，单独的命令行连这也不问。现在流的发送队列持有一份记号，关句柄转给后台接着发时连记号一起交过去。
重复关发送端不多算。送完、撤完、超时、出错或放掉队列，记号也放掉。叫停时只读本进程还有没有这类记号，不逐个拿套接字的锁。
原来报忙的字节仍然非零算忙，第二位单说还有没有这类收尾，后面的进程号不挪。旧程序不会报这一位。

窗口的帮手照原规矩看整家闲不闲。独立命令行只为发送收尾等，同一串上下一起等，免得停父程序时连孩子带走，或先停孩子让批处理接着走。
等的时间从这一轮开始收后台程序算，共用五秒，硬停取更早的期限。后来的连接不续时。这个上限只管等发送，另有问话、等进程消失的时间。

改后逐字节核对并读到末尾。两种架构都得到以下结果。最后一列是进程合计，和别的发包测试并排跑时也会数上它们。

```text
shut=false close=true 收到 4194304 还在送=false
shut=true close=false 收到 4194304 还在送=false
shut=true close=true 收到 4194304 还在送=false
```

另验只关读、两次关发送、撤最后一笔、直接触发超时处理、硬关不送完。x86_64 上用临时表验独立命令行会被问，模拟祖孙、兄弟、另一家、窗口帮手及截止前一毫秒、正好到点和零等待。
底座两架构构建和全目标 Clippy 禁警告、格式检查通过。宿主选上述两道队列题、四道本机网络题、parting 五道，x86_64 另跑 leaving 四道分组题。
nt 选 session、socket、traffic、idle。x86_64 宿主 15 项、nt 24 项通过，aarch64 宿主 11 项、nt 24 项通过。
没测系统强停、真正父子进程、TCP 或整套联网题。程序报完状态才关、没答上来、孩子还没登记、到了期限仍有数据时，仍可能截短。交给 Mac 也不能保证对面已经收到。

## 沙盒外复测

在有配套 rt、MinGW 和 Python 3 的 Mac 仓库根执行。仅监听本机回环，每格用一个新家，核对只有刚启动的进程才叫停。
[发送端](../../tools/nt-answers/leave-send.c)和[收取、判卷](../../tools/nt-answers/leave-send.py)每格给 8 MiB，按 0 到 250 重复填。
close 和 shut 在叫停后等 0.4 秒再慢慢读，要在五秒前收全且内容相同；open 不关也不读，应在三秒内停完。
blocked 关后不读，应在 4.9 到 8 秒停完；hard 同样不读，给一秒硬停，应在 0.9 到 3 秒停完。时间含叫停命令启动。两种位数各五行，末两列应为 0、-9。
沙盒内只编了两个控制台程序，离线给判卷函数五组正样、十四组错样，含少字节、多字节、错位和不合时限。

~~~bash
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/leave-send.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home" KEAINIE_BASE_RT="$PWD/rt"
mkdir "$KEAINIE_HOME"
(cd base && cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host)
for arch in x86_64 i686; do
  "${arch}-w64-mingw32-gcc" -O1 -Wall -Wextra -Werror -static tools/nt-answers/leave-send.c -o "$work/$arch.exe" -lws2_32
  python3 -B tools/nt-answers/leave-send.py "$CARGO_TARGET_DIR/x86_64-apple-darwin/debug/keainie-base" "$PWD/rt/lib/wine/x86_64-windows/ntdll.dll" "$work/$arch.exe"
done
~~~
