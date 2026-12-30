# 未连接的 IPv4 TCP 上收数据和查可读字节（B140①）

2026-12-28。Server 2025 的 [notconn.c](../../tools/nt-answers/notconn.c) 把每次调用放在新套接字上。
[原卷](../../tools/nt-answers/notconn/windows-2025.tsv)中，没绑过的 recv、WSARecv 和重叠接收都答 10057。
同一个状态换 recvfrom，即使两个来源参数都传 NULL，答案也不同。绑过、在听、绑过后连接被拒时，recvfrom 都答 10057。

~~~text
答 NC/tcp_fresh_recvfrom -1 e10022
答 NC/tcp_listening_fionread 0 e0
答 NC/tcp_nonblock_recvfrom -1 e10022
~~~

## 怎样分清两个入口

微软《recvfrom》的 WSAEINVAL 包括尚未绑定。旧 ws2_32 的 recv 和不取地址的 recvfrom 交给底座的请求完全相同。
[0643](../../base/wine-patches/0643-ws2-recvfrom.patch)给 recvfrom 和 WSARecvFrom 在 48 字节后附上八个字节的入口名。
[读参数](../../base/crates/nt/src/socket.rs)要求尾部完全相符，保留原地址、标志和长度的解释。旧 DLL 不会发这八个字节，
旧底座只读前 48 字节。两边都换才有这两行的改动。直接用 AFD 的接收不带该记号。

[宿主](../../base/crates/host/src/net.rs)在原来查连接状态的地方核对绑定，避免另查一次句柄。没绑过的 TCP 用 recvfrom、WSARecvFrom 时答 C000000D，
由 ws2_32 换成 10022。普通接收仍答 C0000140，换成 10057。沿用接收失败时重开通知的路径。
听着的 TCP 查 FIONREAD 直接答四字节零。
2026-12-29 的[真 Windows 答案](../../tools/nt-answers/askpack/tcp.windows-2025.txt)把当时没问的都问到了：IPv6、取来源地址、WSARecvFrom 全和 recvfrom 一样，
0643 改成两个入口都附记号，判断里不再分地址族和取不取地址。
没有改默认运行时 k9、原题、原卷或 small.txt 的 77 行下限。

## 离线实测

aarch64 加[回归](../../base/crates/host/src/net/tests.rs)后先跑旧实现，结果如下。首项为监听查询，次项是未绑定时不取来源地址。

~~~text
  left: Err(Status(3221225485))
 right: Ok(0)
  left: Status(3221225792)
 right: Status(3221225485)
test result: FAILED. 0 passed; 2 failed
~~~

改后用七种状态各试普通、重叠和 recvfrom 三次，逐项查返回、读队列、事件和状态块。另验监听端、尚未建成的套接字、
绑好的 UDP 和已连接的流。只给状态，不开端口。NT 另验尾部少一个字节、多一个字节及同长异文。
两工作区格式和两种架构全目标 Clippy 禁警告通过。aarch64 和 x86_64 各自的宿主和 NT 输出节选如下。

~~~text
test result: ok. 12 passed; 0 failed
test result: ok. 26 passed; 0 failed
~~~

本目录的 Wine 源码副本已有 0054、0066，另给 socket.c 补上 0601、0643。照 wine/build/Makefile 的两套规则编译和链接，
socket.o 加 -Werror，得到 PE32 和 PE32+ 的 ws2_32.dll，没换进 rt。原题和[补题](../../tools/nt-answers/notconn/entry.c)两种位数均编过。
另在临时目录取出补前补后的 WS2_recv_base 和五个入口，用记录参数的函数代替 NtDeviceIoControlFile。
检查 recv、recvfrom 两种来源参数、WSARecv、WSARecvFrom 两种来源参数、WSARecvMsg，后三种各测普通和重叠。
核对参数长度、尾部、来源指针、缓冲区个数和重叠标志。Mac arm64、x86_64 各得以下两行。未执行 PE。

~~~text
入口 5，检查 11，错误 2
入口 5，检查 11，错误 0
~~~

## 沙盒外复验

在有 night-tools、配套 Wine 构建树、rt、timeout 和两套 MinGW 的独立 Mac 验收副本根运行。第一步会重打补丁并更新验收副本的 rt。
完整启动需读工作目录外的字体，监听需绑定本机端口，本轮没有运行。补题串行，只绑回环。
两种位数各 48 行，取原卷覆盖的 12 行逐行比较。其余行待[真 Windows](questions-for-windows.md#self-d-090b140)核对，
特别是 IPv6、取来源地址和 WSARecvFrom。这个子集不含拒绝连接和挂起取消，不能据此写成 80/80。

~~~bash
set -eu
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt"
export KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_LANG=en-US
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/notconn.XXXXXX")
trap 'rm -r -- "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/managed" KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$KEAINIE_HOME" "$work/trash"
bash night-tools/dll.sh ws2_32
(cd base && cargo build --locked --offline -j 3 --target x86_64-apple-darwin -p base-host)
debug="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
out=$(find "$debug/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$out"
cp "$debug/keainie-base" "$debug/libbase_host.dylib" "${out%/*}"/*.so "$work/"
pattern='^答 NC/tcp_(fresh|nonblock|bound|listening)_(recv|recvfrom|fionread) '
grep -E "$pattern" tools/nt-answers/notconn/windows-2025.tsv | LC_ALL=C sort >"$work/want"
test "$(wc -l <"$work/want")" -eq 12
for arch in x86_64 i686; do
    export KEAINIE_HOME="$work/$arch"
    mkdir "$KEAINIE_HOME"
    "$arch-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/notconn/entry.c -lws2_32 -o "$KEAINIE_HOME/entry.exe"
    (cd "$KEAINIE_HOME" && timeout --foreground 30 "$work/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$KEAINIE_HOME/entry.exe") >"$work/raw"
    tr -d '\r' <"$work/raw" | tee "$work/lines"
    test "$(grep -c '^答 NC/' "$work/lines")" -eq 48
    grep -E "$pattern" "$work/lines" | LC_ALL=C sort >"$work/got"
    diff -u "$work/want" "$work/got"
    echo "$arch 12/12"
done
~~~
