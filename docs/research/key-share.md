# 连着输入的线程共用键盘状态（B185）

微软《[GetKeyboardState](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getkeyboardstate)》说明线程取走消息时键盘状态才变，特别列出通过 AttachThreadInput 相连的线程共用这份状态。
《[SetKeyboardState](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-setkeyboardstate)》写的就是 GetKeyState 和 GetKeyboardState 查的表。
《[AttachThreadInput](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-attachthreadinput)》要求两边都有队列，接断后重置键状态。
[真机卷](../../tools/nt-answers/window/windows-2025.tsv)的 Window/out_link_* 还给出了连接次数和父子窗的关系，Window/input_* 区分只看与取走。

## 同一键在两条线程上翻成不同的字

[小题](../../tools/nt-answers/keyshare.c)开主线程和两个工作线程，用事件交班。给写入线程设 256 字节，读回并用 GetKeyState 核九个键。
每条线程各用 TranslateMessage 翻一次 A。题里没有给别的程序送键，也没有改 Mac 输入源。
接入前主线程按住 Shift，线程 1 按住 Ctrl，线程 2 只设大写锁的按下位。下面是底座改前主线程接上线程 1 后的一组。

~~~text
KeyShare/pair writer=0 keys=8 char=8 outside=0
KeyShare/pair writer=1 keys=8 char=8 outside=0
~~~

九种键表里，线程 0 写入八种时线程 1 看到的表和字符都不同。交换写入者也一样。
原来焦点已经合并，查键、翻字却还各用一张表。现在[宿主](../../base/crates/host/src/calls.rs)在两组真正合并时一起换表，
离开队列锁再通知失去激活的窗口。[拆组和退出](../../base/crates/host/src/calls/held.rs)沿用活动窗口那份连接关系。
中间线程退出时，剩下的每个连通组各换一张表。单条队列直接用自己的表。

[队列](../../base/crates/nt/src/queue.rs)把程序可见的字节、上次看过的桌面键位和还没取走的键盘、鼠标按键条数放在一起。
否则即使 SetKeyboardState 共享了，另一条线程也能从桌面读到已经按下、还没从队列取走的 Shift。
只看不扣，合并的滚轮只算一条，销窗、清组字和取走按实际移走的条数扣。
布局、重音、VK_PACKET 的字和消息仍在原队列，GetAsyncKeyState 仍查桌面。没有改跨进程输入。

## 单进程无头实测

从 33c91862d 起，64 位和 32 位各自的结果如下。每个写入者依次设九种键表，每次和另外两条线程各比一次。
同组和组外各 81 次。char 计翻译结果不同，没拿到 WM_CHAR 记零。组外只比键表。

| 每种位数 | 同组比较 | 键表不同，改前→改后 | 翻译不同，改前→改后 |
| --- | ---: | ---: | ---: |
| 两条相连，分别写 | 18 | 16→0 | 16→0 |
| 三条串联，依次写 | 54 | 48→0 | 38→0 |
| 断开一端后，余下两条 | 9 | 8→0 | 8→0 |
| 合计 | 81 | 72→0 | 62→0 |

组外均为 0 次改变。[清单](../../tools/nt-answers/small.txt)的 check 对[九行预期](../../tools/nt-answers/keyshare.expected.txt)。
这是按公开文档列的同组一致、组外隔离检查。没有拿底座输出冒充 Windows 答卷。

check 每种位数复跑三遍，九行都逐字相同。无参数、more 两种位数也分别相同。more 中间线程退出时，底座两端读到的 Shift 都是 00，主线程再设 Ctrl 只有自己读到 80。

~~~text
KeyShare/chain writer=2 keys=0 char=0 outside=0
KeyShare/exit shift=00,00
KeyShare/after ctrl=80,00
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
~~~

微软文档没有逐项规定重置时的键值。底座沿用新队列的可见范围（two/newkeys.c），重复接而没有换组时保留原表。
[补问](questions-for-windows.md#self-a-056b185)单列了重复接、断环和退出，不拿这些值计分。实体按住修饰键或已排着输入时接断的瞬间、跨进程和真实窗口没有验。

## 回归

两种位数各对上 activating 185、focusgone 11、keydrag 5、chromium/packet 38 行。逐题排序比较，keydrag 源码另印 END，先核它在末尾，去掉这一行才与五行原卷比。
根和底座格式、底座两个架构全目标 Clippy 禁警告通过。底座 cargo test 各目标用 -j 3 和 --test-threads=1。
base-nt 的 queue、attach、input、keyboard、layout 过滤共 120 项，base-host 的 held、family、send、imc 和 peek 过滤共 23 项，
keyboard_layouts 5 项、window_calls 6 项，以上每架构各过一遍。x86_64 另过 windows 62 项，略 stage_*、idle_window、placement_cost。

## 在有 rt 的验收副本根复跑

下面是分步执行的编译和对卷命令，另建临时家。预留足够的 target-cx 余量。

~~~bash
set -euo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_PASTEBOARD
mkdir -p "$CARGO_TARGET_DIR"
d=$(mktemp -d "$CARGO_TARGET_DIR/keyshare.XXXXXXXX")
export KEAINIE_HOME="$d/home" TMPDIR="$d"
mkdir "$KEAINIE_HOME"
trap 'rm -rf "${d:?}"' EXIT
(cd base && cargo build --offline --locked -j 3 --target x86_64-apple-darwin -p base-host)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
out=$(find "$b/build" -name winemac.so -print -quit)
test -n "$out"
cp "$b/keainie-base" "$b/libbase_host.dylib" "${out%/*}"/*.so "$d/"
for a in x86_64 i686; do
    cc="$a-w64-mingw32-gcc"
    run_probe() {
        (cd "$KEAINIE_HOME" && timeout --foreground 50 "$d/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$d/$a.exe" "$@") | tr -d '\r'
    }
    "$cc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/keyshare.c -luser32 -o "$d/$a.exe"
    run_probe > "$d/$a.final"
    run_probe more > "$d/$a.more"
    for n in 1 2 3; do
        run_probe check > "$d/$a.check$n"
        cmp tools/nt-answers/keyshare.expected.txt "$d/$a.check$n"
    done
    grep -E '/(pair|chain|exit|after)' "$d/$a.more"
    suffix=
    packet=chromium
    if [ "$a" = i686 ]; then suffix=32; packet=small32; fi
    for t in activating focusgone keydrag chromium/packet; do
        ref="tools/nt-answers/$t$suffix/windows-2025.tsv"
        case "$t" in
            keydrag) ref=tools/nt-answers/keydrag/windows-2025.tsv ;;
            chromium/packet) ref="tools/nt-answers/$packet/packet.windows-2025.txt" ;;
        esac
        "$cc" -O1 -static "tools/nt-answers/$t.c" -luser32 -o "$d/$a.exe"
        run_probe > "$d/$a.${t##*/}"
        LC_ALL=C sort "$ref" > "$d/ref"
        if [ "$t" = keydrag ]; then
            test "$(tail -1 "$d/$a.keydrag")" = END
            sed '$d' "$d/$a.keydrag" | LC_ALL=C sort > "$d/got"
        else
            LC_ALL=C sort "$d/$a.${t##*/}" > "$d/got"
        fi
        echo "$a $t $(LC_ALL=C comm -12 "$d/ref" "$d/got" | grep -c .)"
        cmp "$d/ref" "$d/got"
    done
done
cmp "$d/x86_64.final" "$d/i686.final"
cmp "$d/x86_64.more" "$d/i686.more"
~~~
