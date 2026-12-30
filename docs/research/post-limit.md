# 窗口和线程共用的投递额度（B172）

据微软 [PostMessageW](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-postmessagew)、
[PostThreadMessageW](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-postthreadmessagew)
和[系统错误码](https://learn.microsoft.com/windows/win32/debug/system-error-codes--1700-3999-)，
每个消息队列默认容纳 10000 条投递。满了再投返回零，GetLastError 为 ERROR_NOT_ENOUGH_QUOTA（1816）。
两种接口都列出 HKLM 下的 `SOFTWARE\Microsoft\Windows NT\CurrentVersion\Windows\USERPostMessageLimit`，最小可设 4000。
[PeekMessageW](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-peekmessagew) 的 PM_NOREMOVE 和
[Window/peek_keep](../../tools/nt-answers/window/windows-2025.tsv) 表明只看不取仍保留原消息。

旧版给窗口事件设了保护上限，普通程序却能一直往停住的线程投。接收方内存继续涨，发送方也收不到该停的错误。
[队列](../../base/crates/nt/src/queue.rs)现在在同一次独占访问中查实际长度并入队。按号取走中间一条、销窗清掉多条都直接腾出位置。
拒收时不写新消息标志、不增加热键计数、不唤醒线程。已入队的消息和单独记录的退出码都保留。

[调用入口](../../base/crates/host/src/calls.rs)在取队列锁之前读底座自己的登记项。本轮只采纳至少 4000 的 DWORD，其他情况沿用默认值。
每个进程初次处理普通投递时取一次，不预分配。运行中改值何时生效没有真机依据，未做热更新。
[给另一进程的线程投递](../../base/crates/host/src/calls/abroad.rs)原先只问有没有投成。现在收到 1816 就停止查找，保留原错误。
没找到线程仍答 1444。双表单测在接收表设 4000，发送表用默认值，第 4000 条经窗口投成，再走两种入口都报 1816，撤掉该窗口的消息后又能投一条。

## 同进程实测

从 7854f41bc 起，x86_64 调试版配本线 rt。用[投递题](../../tools/nt-answers/postlimit.c)给两扇消息窗口和线程交替投递，
满后再投给窗口、只看一次再投给线程、给空窗口投递。取一条补一条，再取一条，两条工作线程各自先往自己队列投取，然后争最后一格。
按顺序核对所有余下消息的目标和序号。数字 0 表示投成，race 两列为成功数和因配额失败数。两种位数各自输出相同，先旧后新。

~~~text
PostLimit/full	accepted=10000 window=0 peek_thread=0 null=0
PostLimit/drain	refill=0 race=2,0 count=10004 bad=8
PostLimit/full	accepted=10000 window=1816 peek_thread=1816 null=1816
PostLimit/drain	refill=0 race=1,1 count=10000 bad=0
~~~

改后两种位数各对上原卷 Window 的 probe_queue 和 se_peeked 16/16、msgall 5/5、keydrag 5/5。
沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。双表不经过系统进程间服务。
普通广播各接收队列也检查容量，整体返回沿用原处理。未改变系统产生的消息、退出请求和另走文件交接的跨进程 WM_DROPFILES。
实际跨进程、广播部分失败和系统生成消息在满队列时的行为待核。

## 复跑

在有 rt 和 MinGW-w64 的 Mac 验收副本根目录跑。最后一次带 --peer 要在沙盒外。
[真 Windows 核对](questions-for-windows.md#self-a-046b172)用同一份题。

~~~bash
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
d=$(mktemp -d "$CARGO_TARGET_DIR/limit.XXXXXXXX")
export TMPDIR="$d" KEAINIE_HOME="$d/home"
mkdir "$KEAINIE_HOME"
trap 'rm -rf "${d:?}"' EXIT
(cd base && cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
out=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$out"
cp "$b/keainie-base" "$b/libbase_host.dylib" "${out%/*}"/*.so "$d/"
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -std=c11 -O2 -Wall -Wextra -Werror -static tools/nt-answers/postlimit.c -luser32 -o "$d/$a.exe"
    for arg in '' --peer; do
        (cd "$KEAINIE_HOME" && "$d/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$d/$a.exe" $arg)
    done
done
~~~

## 相关检查和额外全卷

根和底座的 `cargo fmt --all --check` 通过。底座 x86_64、aarch64 的 `cargo clippy --all-targets` 均带 `-j 3`、`--target` 和 `-- -D warnings` 通过。
这两个架构依次通过相关 NT 单测 303、303 项，宿主 151、150 项，window_calls 各 6 项。
其中包括满队列无新唤醒、销窗腾位和双表回信。略过标为忽略的计时与独立盘符题，message_range 四项均为手动计时。
x86_64 的 windows 集成测试略过 stage_*、idle_window 和 placement_cost，59 项通过。

x86_64 另跑过一次 `cargo test -j 3 --target x86_64-apple-darwin -p base-nt -p base-host --lib -- --test-threads=1`。
先跑宿主，输出 `test result: FAILED. 1265 passed; 81 failed; 45 ignored; 0 measured; 0 filtered out; finished in 103.51s`，该命令未继续跑 NT。
失败按模块分为 adapters 3、calls::system 1、cocoa::pasteboard 1、net 29、peer 14、times 1、watch 32。
例如 peer 有 `Os { code: 1, kind: PermissionDenied, message: "Operation not permitted" }`，
net 有 `Status(3221225506)`，系统开机时间和部分文件监看返回空。times 的两数是 8995471 和 374811800。
未逐项确认原因，没在沙盒内重试受限服务。要在沙盒外核对宿主全卷可在上面脚本末尾、临时家仍在时执行
`(cd base && cargo test --locked -j 3 --target x86_64-apple-darwin -p base-host --lib -- --test-threads=1)`。
