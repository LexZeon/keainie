# 键盘钩子里又来了消息（B133⑥）

微软 [KeyboardProc](https://learn.microsoft.com/windows/win32/winmsg/keyboardproc) 规定 HC_NOREMOVE 表示只看，
回调返回非零可阻止这条按键继续传递。[PeekMessageW](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-peekmessagew)
的 PM_NOREMOVE 把消息留在队列里。[PostQuitMessage](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-postquitmessage)
把退出码交给消息循环。[真 Windows 2025](../../tools/nt-answers/window/windows-2025.tsv) 的 hook_keyboard_noremove
先报 3 再报 0，hook_keyboard_block 里窗口收不到被拦的键，queue_quit 只看后再取仍得 37。

## 两次取消息之间

复查[按父窗筛投递](parent-peek.md)时，沿着一次只看的 PeekMessageW 找到另一处会再筛队列的地方。
[计时器那一处](timer-pick.md)写完 MSG 就取，两步一直拿着锁。这里还要放锁调用本线程的 WH_KEYBOARD。
旧版在回调要求拦下原键后，用原筛选条件再取一次，投递的消息排在输入前面。回调投给子窗口的消息就被丢了，
本该拦下的按键却又送回去。不限窗口时还会吞掉 WM_QUIT。回调自己取走了按键，外层还会再取走下一键。

[队列](../../base/crates/nt/src/queue.rs)给每条入队的输入记一个队列内的 64 位序号。
[宿主](../../base/crates/host/src/calls.rs)在调用钩子前记下刚看到的键，放锁后才问钩子。
需要丢弃时只在还存在的队列里找原序号。已经取走、窗口销毁清掉的都不再取。
按键状态、左右键、VK_PACKET 和组字仍走同一个取输入的函数。拦下的组字键同时丢掉对应的文字。
没有改消息筛选范围、投递优先级，或 HC_NOREMOVE 返回非零时原来就有的拦键决定。

[单测](../../base/crates/nt/src/queue.rs)让投递、第一键、第二键的 MSG 每个字段都相同，连时间也一样。
另测回调里再次只看、取走、换焦点、销毁窗口和连续两条组字。序号只在底座内部用，不写进程序的 MSG。
用 Rust 的 size_of 量输入队列原来的 (Message, u8, Origin) 和加上 KeyId 的四元组，
x86_64、aarch64 都是 48 → 56 字节。每 1024 个已分配的输入槽多 8 KiB，鼠标和原始输入也算。
普通投递用另一张表，大小不变。未量进程实占和按键延迟。

## 单屏无头对照

起点 b0c71f609，改前和改后都编 x86_64 发布版宿主，用本线 rt 和同一个新建的测试家。
[本线程题](../../tools/nt-answers/keyagain.c)给前台子窗送 F23，先只看 WM_KEYDOWN，再不限窗口取尽按下，最后数松开。
每组只在第一次 HC_NOREMOVE 决定是否拦键。P 是回调新投的 WM_KEYDOWN，K 是 F23 按下，Q 是退出码 37。
表中依次为只看所得、随后取走的内容、HC_NOREMOVE 次数。两种位数结果相同。改前和改后各跑三次，结果稳定。

| 题 | 改前 | 改后 |
|---|---|---|
| 放行 | K K 1 | K K 1 |
| 拦下 | – – 1 | – – 1 |
| 拦下并投给子窗，按父窗看 | K K 2 | P P 1 |
| 同上，直接按子窗看 | K K 2 | P P 1 |
| 两次按下，回调取走第一次 | – – 1 | K K 2 |
| 拦下并投退出，不限窗口 | K K 2 | Q Q 1 |

嵌套组两版都在回调内取到 K，松开两次。其他各组都松开一次。没有测到文件丢失或进程崩溃。
原卷按 [probe_queue](../../tools/nt-answers/w_queue.h) 九行、[probe_focus](../../tools/nt-answers/w_focus.h) 29 行、
[窗口和本线程键盘钩子](../../tools/nt-answers/w_hook.h) 四行比对，两种位数前后各对上 42/42。
另跑 childfilter 四行、timerpick 七行，两种位数前后逐字相同。
沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，未验跨进程。
实屏、实际软件和真 Windows 的嵌套次序未验，见[补问和真机命令](questions-for-windows.md#self-a-022b133)。

## 复测

在有本线 rt、MinGW 的 Mac 仓库根用 bash 跑。先建一个新的测试家。旧版也用本轮的 keyagain.c。
原题只摘出本线程键盘部分，不跑全局钩子和鼠标题。

~~~bash
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
unset KEAINIE_BASE_HOME KEAINIE_BASE_STAGE KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
d=$(mktemp -d "$CARGO_TARGET_DIR/keyagain.XXXXXX")
export TMPDIR="$d" KEAINIE_HOME="$d/home"
mkdir "$KEAINIE_HOME"
trap 'rm -rf "${KEAINIE_HOME:?}"' EXIT
(cd base && cargo build --locked -j 3 --release --target x86_64-apple-darwin -p base-host --lib --bin keainie-base)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/release"
out=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$out"
cp "$b/keainie-base" "$b/libbase_host.dylib" "${out%/*}"/*.so "$d/"
{
    printf '%s\n' '#include <windows.h>' '#include <stdio.h>' '#include <string.h>' '#include "w_queue.h"' '#include "w_focus.h"' '#include "w_hook.h"' 'int main(void) { probe_queue(); probe_focus();'
    sed -n '293,315p;373,397p' tools/nt-answers/w_hook.h | sed 's/        return;$/        return 1;/'
    echo 'DestroyWindow(hk_top); return 0; }'
} > "$d/portions.c"
for a in x86_64 i686; do
    for t in portions keyagain childfilter timerpick; do
        src="tools/nt-answers/$t.c"
        if [ "$t" = portions ]; then src="$d/portions.c"; fi
        "$a-w64-mingw32-gcc" -std=c11 -O1 -static -Itools/nt-answers "$src" -o "$d/$t.exe" -luser32 -lgdi32
        (cd "$KEAINIE_HOME" && HOME="$d" timeout --foreground 25 "$d/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$d/$t.exe") > "$d/raw"
        tr -d '\r' < "$d/raw" > "$d/$a-$t"
    done
    cat "$d/$a-keyagain"
    test "$(grep -Fxf "$d/$a-portions" tools/nt-answers/window/windows-2025.tsv | wc -l)" -eq 42
done
cmp "$d/x86_64-keyagain" "$d/i686-keyagain"
echo "$d"
~~~
