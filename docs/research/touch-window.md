# 触控窗口登记（B209）

微软 [RegisterTouchWindow](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-registertouchwindow) 将登记和标志放在指定窗口上，
再次登记可换标志。[IsTouchWindow](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-istouchwindow) 可只问是否登记，也能取回标志。
[UnregisterTouchWindow](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-unregistertouchwindow) 撤掉这扇窗的登记。
导出桩清单（用 `tools/wine-checks/stubs.py` 生成）第二档的这三个入口，原来登记和撤销总答成功，查询一直答否。已有的[无触屏卷](../../tools/nt-answers/pointers/windows-2025.txt)没问这三项。

## 窗口上存什么

[窗口表](../../base/crates/nt/src/window.rs)每扇窗存一份可选标志。新窗没有登记，父子、兄弟各管各的。
登记 0 也能查到。两个标志分别是 TWF_FINETOUCH 和 TWF_WANTPALM。撤销清掉登记，销毁连着窗口丢掉，不用按窗口号另建表。
不占程序的属性名、额外字节或用户数据，也不改共享桌面的格式。

[0557](../../base/wine-patches/0557-user32-touch-window.patch) 和[底座](../../base/crates/host/src/wine.rs)约定 NtUserCallHwndParam 三个子号。
查到时答标志加一，没查到答零。user32 在调用方填一个 ULONG，传空指针也可查询。
[登记和撤销](../../base/crates/host/src/calls.rs)在窗口表锁里一起核对完整句柄、所属线程和改动，放锁后才写错误码。别的线程不能代办。
[跨进程](../../base/crates/host/src/calls/abroad.rs)只送查询的三个数，不传输出地址。收发两边都排除登记和撤销。

这里仅接登记。没有新增触控设备，不生成 WM_TOUCH，也不改变鼠标、笔或手势的处理。
不认识的标志按底座未实现的约定提示并答失败，未登记时再撤销保留原来的成功答复。这些边界和具体错误码留给[真机补问](questions-for-windows.md#self-a-063b209)。

## 在 ff4bdee03 上前后对照

[新题](../../tools/nt-answers/touchwindow.c)用隐藏窗口。每次读两遍，一次给输出格，一次传空指针。前后各留一个数检查写入范围。
工作线程只在主线程等它时查和改，不用延时猜次序。分别编 64、32 位，两边的 check 各从 1/10 到 10/10。
[十行预期](../../tools/nt-answers/touchwindow.expected.txt)依文档写，尚无这份题的 Windows 实测。-1 表示没登记。两种位数得到同样的前后变化。

~~~text
Touch/set0 ok=1 top=-1 child=-1
Touch/set0 ok=1 top=0 child=-1
Touch/thread seen=-1 set=1 after=-1 unset=1 owner=-1
Touch/thread seen=1 set=0 after=1 unset=0 owner=1
Touch/recreate fresh=64 registered=0 peer=-1
Touch/recreate fresh=64 registered=64 peer=-1
~~~

补丁在本目录已有的 Wine 源码上用 patch -F0 应用，逐字核对 input.c。make -j3 重编两种位数 input.o、重链 user32，去调试信息换进 rt。
底座用单屏无头方式逐题串行跑，check 每种位数三遍，完整同进程题两遍，输出逐字一致。
每种位数另对上 guithread 9、guiobjects 3、keyshare 9 行预期和 focusgone 11、activating 185 行真机答案。
原 rt 未带 0556。events local 各 18/23，改前后逐字不变。top_state 在 hide 多报桌面换序，gone 少报，置顶和主从关系还需分开问。

宿主两条新单测改前都失败。改后核对同一格换代仍拒绝旧句柄，另一张表能读到登记和撤销，但不能更改。
沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。两张表在同一进程，没跑真实跨进程的 pair。

## 沙盒外验收

在带 rt、night-tools 的一次性 Mac 验收树根执行。整套重打补丁并换入 user32 后，核对 check，另看 pair 是否答 reader=13 owner=3。

~~~bash
set -euo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_PASTEBOARD
mkdir -p "$CARGO_TARGET_DIR"
d=$(mktemp -d "$CARGO_TARGET_DIR/touch.XXXXXXXX")
export TMPDIR="$d" KEAINIE_HOME="$d/home"
mkdir "$KEAINIE_HOME"
trap 'rm -rf "${d:?}"' EXIT
bash night-tools/dll.sh user32
(cd base && cargo build --locked --offline -j 3 --target x86_64-apple-darwin -p base-host --lib --bin keainie-base)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
so=$(find "$b/build" -name winemac.so -print -quit)
test -n "$so"
cp "$b/keainie-base" "$b/libbase_host.dylib" "${so%/*}"/*.so "$d/"
run_touch() {
    (cd "$KEAINIE_HOME" && timeout --foreground 45 "$d/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$d/$1.exe" "$2") | tr -d '\r'
}
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/touchwindow.c -luser32 -o "$d/$a.exe"
    run_touch "$a" check | diff -u tools/nt-answers/touchwindow.expected.txt -
    run_touch "$a" pair
done
~~~
