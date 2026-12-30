# 子窗口醒来，在销毁过程里又取信（B181）

微软 [WM_DESTROY](https://learn.microsoft.com/windows/win32/winmsg/wm-destroy) 说，处理这条消息时可以认为子窗口都还在。
[WM_NCDESTROY](https://learn.microsoft.com/windows/win32/winmsg/wm-ncdestroy) 在子窗口销毁以后。
[真 Windows 2025 的 Window/destroy_tree](../../tools/nt-answers/window/windows-2025.tsv) 记下了 `p:02 c:02 c:82 p:82`。
[PeekMessageW](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-peekmessagew) 即便只看投递的某个号，也会先处理发来的消息。

## 漏在第二遍

[ADR 0355](../adr/0355-hangs.md) 让父线程不必一直等无响应的孩子。孩子的线程要分两遍处理连带销毁，
第一遍从上往下发 WM_DESTROY，第二遍从下往上发 WM_NCDESTROY 并拿掉窗口。父线程等不到第一遍结束时，第二遍也会排进来。

[原题](../../tools/nt-answers/hangs.c) 只看孩子有没有收过两条。[新题](../../tools/nt-answers/hangtree.c) 给孩子加一个同线程的孙窗。
孩子在 WM_DESTROY 里调用一次 PeekMessageW。旧版这时就做了第二遍，孙窗只收到 WM_NCDESTROY。
取信返回，孩子自己的句柄也已失效。若程序在 WM_NCDESTROY 释放数据，外层过程就可能接着用已经释放的数据。没有实测程序崩溃。

[队列](../../base/crates/nt/src/queue.rs) 现在看整个收信栈。只要同一对子、父完整句柄的第一遍还在做，第二遍就留在原位。
等回信、按条件取信、查状态和等输入都跳过它，别的信照收。第一遍退出时恢复可能已清掉的来信和唤醒记号。
窗口中途被拆或线程退出，仍走原来的清理。没动普通 DestroyWindow 的重入、窗口过程调用和父线程的等待期限。

## 2026-12-28 无窗口实测

从 `f042a27cd` 起步。表里改前、改后用同一份题的可执行文件，两种位数各跑三次独立程序。D、N 是孩子收到的两条，R 是 PeekMessageW 返回，d、n 是孙窗收到的两条。
peek 的十位、个位分别是取信返回时孩子、孙子是否仍在。end 是孩子的线程退出前再查。各组 end 均为 00。
停顿组用事件等父线程返回，均为 resumed=0，没等到题设上限。毫秒取自 GetTickCount，0 表示没有跨过一个刻度。

| 子线程 | 64、32 位改前 | 64、32 位改后 | 64 位父线程毫秒，前 → 后 | 32 位父线程毫秒，前 → 后 |
|---|---|---|---:|---:|
| idle 正常取信 | DRdnN, 11 | DRdnN, 11 | 0 → 0 | 0 → 0 |
| before 取信前停 | DnNR, 0 | DRdnN, 11 | 0 → 0 | 0 → 0 |
| inside 进 WM_DESTROY 才停 | DnNR, 0 | DRdnN, 11 | 5016 → 5015 | 5016 → 5016 |

两项队列测试先在旧实现上失败。覆盖第二遍已排队或稍后才来、嵌套收信、其他窗口和不同父句柄、普通消息与系统事件、查空后唤醒、销窗和退线程。
下方脚本另跑一轮，两种位数各三组均通过。原题 `hangs.c --destroy` 两种位数都得到：

~~~text
destroy=1 ms=0 child=1
awake child=0 destroy=3 cancel=0
END
~~~

以上只说明底座同进程的次序。Windows 在这两种停顿下父线程是否等孩子、具体等多久，见[补问](questions-for-windows.md#self-a-005b181)。
未测跨进程、真屏、三代分属三个线程。其余等待入口和外验步骤仍见[等待表](hangs.md)。

## 在有 rt 和两套 MinGW 的 Mac 工作树根复测

~~~bash
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
d=$(mktemp -d "$CARGO_TARGET_DIR/hangtree.XXXXXXXX")
trap 'rm -rf "${d:?}"' EXIT
export TMPDIR="$d" KEAINIE_HOME="$d/home"
mkdir "$KEAINIE_HOME"
(cd base && cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
out=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$out"
cp "$b/keainie-base" "$b/libbase_host.dylib" "${out%/*}"/*.so "$d/"
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/hangtree.c -luser32 -o "$d/$a.exe"
    for m in idle before inside; do
        echo "$a $m"
        (cd "$KEAINIE_HOME" && "$d/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$d/$a.exe" "$m") > "$d/result"
        cat "$d/result"
        grep -q "parent $m destroy=1 " "$d/result"
        grep -q 'branch trace=DRdnN peek=11 end=00 ' "$d/result"
        if [ "$m" != idle ]; then grep -q 'resumed=0' "$d/result"; fi
    done
done
~~~
