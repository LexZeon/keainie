# 去掉标题栏，留着能拖大小的边框（B139⑫）

微软《SetWindowLongW》《SetWindowPos》说明样式可以缓存，带 SWP_FRAMECHANGED 能让窗口重新计算边框。
没有这个标志时看[真 Windows 2025 的 Restyle 组](../../tools/nt-answers/repaint/windows-2025.tsv)。
[原题](../../tools/nt-answers/repaint.c)建一扇 420×330 的重叠窗口，带粗边框，不带系统菜单。
里头有一扇 120×90 的子窗。显示后只去掉 WS_CAPTION，立即问客户区，仍是 404×291。

| 随后做的事 | 真机取完消息的客户区 |
| --- | --- |
| 只取消息，或者先平移到 (160,110) | 404×291 |
| 明确给 SWP_FRAMECHANGED，位置和大小不动 | 406×316 |
| MoveWindow 改成 1000×700 | 986×686 |
| 对照组，改成无边框弹窗再取消息 | 420×330 |

[Window/seam_plain_borderless、dialog、near_later](../../tools/nt-answers/window/windows-2025.tsv)
把顶层窗口改成弹窗或子窗，取消息时都问过 WM_NCCALCSIZE。原先[宿主](../../base/crates/host/src/calls.rs)
只要顶层窗口去掉了标题栏就排一次 Reframe，连保留粗边框的也算进去。取消息时客户区变大，
窗口过程却没收到 WM_SIZE。程序照原来的大小排控件，底部就会多出 25 个像素。

## 先测后改

[窗口入口测试](../../base/crates/host/tests/windows.rs)经 SetWindowLong、PeekMessage 和 SetWindowPos 读回客户区。
先验无边框弹窗，再验只取消息和平移，最后明确要求重算。旧版过了弹窗，在保留粗边框时失败。

~~~text
assertion `left == right` failed: 样式 70000，平移 false
  left: Some([0, 0, 406, 316])
 right: Some([0, 0, 404, 291])
~~~

现在只对显示着、没有系统菜单的重叠窗口，在保留 WS_THICKFRAME 且只去掉整个 WS_CAPTION 时省去这次排队。
比较的是 WM_STYLECHANGING 返回后实际存下的样式。没有撤销早已排好的其他事件。改大小和明确重算仍走原来的摆窗过程。

## 单屏无头复测

起点 0b0a8c94f。x86_64 发布版宿主配本线 rt。32、64 位顺次跑，每次用新家。
两种位数各跑一遍[旧题](../../tools/nt-answers/repaint.c)，改动前后逐行比，各只变了这两行，都和真机相同。先旧后新。

~~~text
Restyle/nocaption_pump	404x291 wrong 108 0 ; 406x316 wrong 108 0 ; 108 0
Restyle/nocaption_shift	404x291 wrong 108 0 ; 406x316 wrong 108 0 ; 108 0
Restyle/nocaption_pump	404x291 wrong 108 0 ; 404x291 wrong 108 0 ; 108 0
Restyle/nocaption_shift	404x291 wrong 108 0 ; 404x291 wrong 108 0 ; 108 0
~~~

wrong 分别数父窗和子窗取样点的颜色差异。子窗盖住父窗的 12×9 个取样点，真机同样是 108、0。
Restyle 从 40/42 到 42/42，Order 仍为 45/45。整卷从 432/450 到 434/450，余下 16 行都是 Mix。

[补题](../../tools/nt-answers/reframe.c)每种位数各 16 行。每种样式都先改样式，随后只取消息或者先平移再取消息，
最后明确要求重算。每段斜线前是客户区原点在窗口里的位置和宽高，后面是两次采样间的 WM_WINDOWPOSCHANGING、
WM_NCCALCSIZE、WM_WINDOWPOSCHANGED、WM_SIZE 次数。改后只变了 plain 两行，下面是底座输出。

~~~text
Reframe/plain_pump	 start=8,31+404x291/0,0,0,0 styled=8,31+404x291/0,0,0,0 later=8,31+404x291/0,0,0,0 frame=7,7+406x316/1,1,1,1
Reframe/plain_shift	 start=8,31+404x291/0,0,0,0 styled=8,31+404x291/0,0,0,0 later=8,31+404x291/1,0,1,0 frame=7,7+406x316/1,1,1,1
~~~

原点、消息次数、系统菜单、部分边框及同时改变窗口种类的组合另等[真机答卷](questions-for-windows.md#self-a-020b139)。
沙盒提示「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。未验跨进程、实屏和实际软件。

## 相邻题

同一套程序分别用改前和改后的底座跑。两种位数各 1235 行，逐份用 cmp 对比，改前和改后每个字节都一样。
下表是各自和真机逐行对上的数量。小题清单只提高 repaint 一行的下限。

| 题 | 64 位 | 32 位 |
| --- | --- | --- |
| ncclip | 258/319 | 258/319 |
| reshape | 183/186 | 183/186 |
| mixpaint | 150/150 | 150/150 |
| movepaint | 506/580 | 506/580 |

## 复测

在有 rt、两套 MinGW 和 Rust 的 Mac 仓库根运行。单屏无头，每次只开一份题。
下列命令只对 repaint 的 Restyle 组断言逐行相同，补题留输出比真机。用空闲的构建目录，预留构建和临时 C 盘的空间。

~~~bash
set -euo pipefail
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/reframe.XXXXXX")
export TMPDIR="$work" KEAINIE_HOME="$work/home"
mkdir "$KEAINIE_HOME" "$work/bin"
trap 'rm -rf -- "${work:?}"' EXIT
(cd base && cargo build --offline --locked --release -j 3 --target x86_64-apple-darwin -p base-host \
    --lib --bin keainie-base --message-format=json-render-diagnostics) > "$work/build"
out=$(python3 -I -c '
import json,sys
out, = (m["out_dir"] for m in map(json.loads, sys.stdin)
        if m["reason"] == "build-script-executed" and "#base-host@" in m["package_id"])
print(out)' < "$work/build")
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/release"
cp "$b/keainie-base" "$b/libbase_host.dylib" "$out"/*.so "$work/bin/"
for arch in x86_64 i686; do
    for name in repaint reframe; do
        "$arch-w64-mingw32-gcc" -std=c11 -O1 -static "tools/nt-answers/$name.c" -lgdi32 -luser32 -o "$work/$name.exe"
        (cd "$KEAINIE_HOME" && HOME="$work" "$work/bin/keainie-base" --ntdll-start \
            "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/$name.exe") | tr -d '\r' > "$work/$name.txt"
    done
    grep '^Restyle/' tools/nt-answers/repaint/windows-2025.tsv > "$work/want"
    grep '^Restyle/' "$work/repaint.txt" | cmp - "$work/want"
    echo "$arch 改样式组全对"
    cat "$work/reframe.txt"
done
~~~
