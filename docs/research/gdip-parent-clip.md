# GDI+ 子容器改裁剪时保住父层边界（B236）

按微软 [Nested Graphics Containers](https://learn.microsoft.com/windows/win32/gdiplus/-gdiplus-nested-graphics-containers-use)，绘制范围是各层裁剪的交集。[手写 EMF+](print-container.md) 中，父层只许画到横坐标 50。子层一重置裁剪，底座 GDI+ 却一直涂到 54。换成另一个区域也一样。旧库直接画在位图上就能复现，录制再读同样会错。

## [0773](../../base/wine-patches/0773-gdiplus-parent-clip.patch) 改了两处

- 据 Graphics::BeginContainer、ResetClip、GetVisibleClipBounds，graphics.c 在新容器里从无限区域开始，保留栈中已有的父层裁剪。画路径、填区域、查询可见范围都在设备坐标里求交集，跳过 Save 快照。超过八个栈项就分半合并，限制临时区域树新增的深度。原先的区域内部有多深不在这个限制内。
- 据微软 [MS-EMFPLUS](https://learn.microsoft.com/openspecs/windows_protocols/ms-emfplus/) 的 State Record Types 和 Clipping Record Types，metafile.c 进入容器时也重置本层裁剪。调用者的裁剪由绘图端保存。最外层回放把目标平行四边形和图内裁剪合在一起，进入子层后它随父层生效。先准备新区域和实际绘制用的副本，两份都成功才替换。退栈时沿用 [0772](gdipcontainer.md) 的恢复规则。

第一版补丁跑到 gdipalpha 的 ddb_ellipse 超时，45 秒退出码 124。给兼容位图临时打开透明度的画布浅拷贝了循环链表，遍历时回不到新表头。终版先在原画布合好裁剪，临时对象用自己的空栈。另加兼容位图的椭圆对照，先不剪画一遍，再比较两层交集内外的全部 32 位颜色。

## 2026-12-29 同进程离屏对照

在 008c6148e 的夜跑工作树留存 wine/src 两个文件。补丁用 patch -F 0 正、反、正各一次，每步 cmp 两文件。用原文件和重放产物分别 make -j3 编两种位数，换入 rt。未从目录外取源码重打全套。下列数字每项都只计一个位数，两种位数默认输出和 --check 分别 cmp 相同。

[gdipclip.c](../../tools/nt-answers/gdipclip.c) 的[旧卷](gdipclip.md)把子层重置后的绿带算成整行。保留绘图次序，按交集改预期，最后退出容器再重置的绿带仍是整行。新卷四类父层是矩形、反选、空和带孔区域。三种子层来源分别用六种合并，另试重置、重置再排除。两类容器各跑一次。分色带核对进入孙层、越过孙层恢复与退出容器后的区域。直接画的绿带用 FillRegion，另用 IsVisiblePoint 对照 3840 个坐标的手算结果。两条回放路径都检验调用者的裁剪、原大和两倍画框。

| 每种位数 | 组数 | 原库错组 | 原库多涂点 | 修后错点 |
|---|---:|---:|---:|---:|
| 原卷逐条或整图，各 | 240 | 120 | 58400 | 0 |
| 新卷逐条或整图，各 | 192 | 192 | 126876 | 0 |
| 新卷直接画 | 192 | 192 | 59844 | 0 |

另在内存位图和内存 DC 上分别开 9、17、128、257 层，夹入只含一格的 Save。末层挖孔、平移，再一次退回最外层。原库八份各错 221 点。下列摘自 --check，local 和 visible 各为左、上、宽、高。local 的具体返回值只记下，待[真机核对](questions-for-windows.md#self-b-073b236)。

~~~text
改前
depth=257 dc=1 status=0 local=1,3,29,25 visible=1,3,29,25 diff=221
ellipse status=0 ink=240 diff=255
draw=0 cases=240 failed=120 wrong=58400 missing=0 extra=58400
draw=1 cases=240 failed=120 wrong=58400 missing=0 extra=58400
layers draw=0 cases=192 failed=192 wrong=126876 missing=0 extra=126876
layers draw=1 cases=192 failed=192 wrong=126876 missing=0 extra=126876
layers draw=2 cases=192 failed=192 wrong=59844 missing=0 extra=59844
visibility=2387
errors=9 guard=0 leaks=0 changes=0 cuts=45466 accepted=0
改后
depth=257 dc=1 status=0 local=-4194304,-4194304,8388608,8388608 visible=12,3,16,25 diff=0
ellipse status=0 ink=240 diff=0
draw=0 cases=240 failed=0 wrong=0 missing=0 extra=0
draw=1 cases=240 failed=0 wrong=0 missing=0 extra=0
layers draw=0 cases=192 failed=0 wrong=0 missing=0 extra=0
layers draw=1 cases=192 failed=0 wrong=0 missing=0 extra=0
layers draw=2 cases=192 failed=0 wrong=0 missing=0 extra=0
visibility=0
errors=0 guard=0 leaks=0 changes=0 cuts=45466 accepted=0
~~~

[手写记录](../../tools/nt-answers/gdipprintcontainer.c)重置后 ink=64 → 32，换框后 48 → 16，逐条和整图的右界都从 54 回到 50。kind=2 重置世界变换后左边仍是 42，没改变换的分层规则。默认卷的四行 offset 仍为 play=6，见[原题](questions-for-windows.md#self-b-062b236)。这次只验了直接绘制里原大画布上的平移，未接 EmfPlusOffsetClip 回放。

[矩形映射卷](../../tools/nt-answers/gdipcontainer.c) 三路各 432 组全过，cuts=54432 accepted=0。另按[上一轮命令](gdipcontainer.md#留给沙盒外)中的旧题清单跑其余 15 份 --check，两种位数均退出 0。沿用本轮新建的家串行跑 gdipalpha 和 dcmem，按 small.sh 排序计重，各 23/29 和 71/71。未按吞吐量做优化，未测长文档耗时和分配失败。

## 沙盒外复验

沙盒提示「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。此处只验同进程。以下在配好 rt、night-tools 和 Wine 构建树、有足够空间的干净夜跑目录执行，重打全套补丁。未跑真 Windows，未验真实文档、跨进程和打印。

~~~bash
(
    set -eu
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1
    export KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/parent-clip.XXXXXXXX")
    trap 'rm -rf "${work:?}"' EXIT
    export TMPDIR="$work" KEAINIE_HOME="$work/home"
    mkdir "$KEAINIE_HOME"
    bash night-tools/dll.sh gdiplus
    (cd base && cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host)
    b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
    cp "$b/keainie-base" "$b/libbase_host.dylib" "$work/"
    for f in ntdll.so win32u.so winemac.so fixture.so webview.so; do
        cp "$(find "$b/build/base-host" -name "$f" -exec ls -t {} + | head -1)" "$work/"
    done
    run_case() {
        (cd "$work" && timeout --foreground 45 ./keainie-base --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/$1.exe" "${@:2}")
    }
    for t in gdipclip gdipcontainer gdipprintcontainer; do
        for a in x86_64 i686; do
            "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static "tools/nt-answers/$t.c" -lgdiplus -lgdi32 -luser32 -o "$work/$a.exe"
            run_case "$a" > "$work/$a.txt"
            if [ "$t" = gdipprintcontainer ]; then
                cat "$work/$a.txt"
            else
                run_case "$a" --check > "$work/$a.check"
                cat "$work/$a.check"
            fi
        done
        cmp "$work/x86_64.txt" "$work/i686.txt"
        if [ "$t" != gdipprintcontainer ]; then cmp "$work/x86_64.check" "$work/i686.check"; fi
    done
)
~~~
