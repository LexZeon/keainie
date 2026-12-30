# GDI+ 自定义线帽的描边和复制（B197）

导出桩表（用 `tools/wine-checks/stubs.py` 生成）在 gdiplus 第 241 号列出 GdipGetCustomLineCapStrokeCaps。图表编辑器可用一条路径描述箭头或尺寸标记，再单独指定这条路径两端的形状。旧库能设置，读回会落到桩。即使只画图，也会把起点和终点的样式用反，给两段分开的标记多画一道连线。

## 依据和修法

- 微软 [CustomLineCap](https://learn.microsoft.com/windows/win32/api/gdipluslinecaps/nl-gdipluslinecaps-customlinecap) 的 GetStrokeCaps、SetStrokeCaps 和 SetStrokeJoin 分别对应描边路径的两端和接角。[0764](../../base/wine-patches/0764-gdiplus-caps.patch) 补平面入口及声明，按路径方向读写。线帽放在主线起点也按线帽自己的次序。
- 据 GraphicsPath::Widen 和 Flatten，先把描边路径转到线端，再按主线使用的精度展平。抽出原本给普通笔用的逐段描边循环，闭合的段接角，开放的段各自画两端。原先取最后一个点的闭合标记决定整条路径，三次曲线的两个控制点也当成经过的点。现在给线帽单独设接角，沿用主笔的斜接限制。临时路径创建和展平失败向上传递，原图形和笔不改。没有新锁或回调。
- 据 CustomLineCap::Clone 和 AdjustableArrowCap::SetFillState，副本可独立从空心切换到实心。原件为四点留空间，空心时用三点。旧版复制只分配三点，切换后要写第四个坐标和类型。新版给箭头副本始终留四点，只复制有效的点和类型，完成后才交给调用方。普通线帽仍按实际点数分配。

## 两种位数离屏实测

2026-12-29，从 d417e862a 夜跑树上已打前序补丁的 Wine 源码开始。四份文件用 patch -F 0 正向、反向、再正向，每次 cmp 相同。改前改后均 make -j3 重编两种位数的 gdiplus.dll 换进 rt。[题](../../tools/nt-answers/gdipcaps.c) 的 --draw 只测两版都有的绘制入口。旧版没有调用导出桩，也没有触发上面的越界。下表 64 位、32 位各一份，两份输出逐字相同。

| 每类 256 组 | 改前失败 | 改前错点 | 改后失败 | 改后错点 |
| --- | ---: | ---: | ---: | ---: |
| bar 直线 | 192 | 2688 | 0 | 0 |
| corner 折角 | 256 | 3272 | 0 | 0 |
| pair 两段断线 | 256 | 28480 | 0 | 0 |
| curve 三次曲线 | 256 | 139392 | 0 | 0 |
| mixed 闭环和折线 | 256 | 47584 | 0 | 0 |
| loops 两个闭环 | 256 | 12352 | 0 | 0 |

每条路径试平、方、圆、三角四种起止样式的 16 个组合，斜接和斜切两种接角，四个方向，分别放在主线起点（宽 4）和终点（宽 6）。用普通笔画手工换好坐标的路径作参照，逐点核对主线端点以外的半幅图。主笔故意用另一种接角。两幅图共用展平和描边代码，另据 LineCap 的平头、方头定义直接核对端点外一像素、线内和断线间隙。guard 查行尾和上下保护行。

~~~text
改前 --draw  probes=1280 missed=384
改前 --draw  total cases=1536 failed=1472 wrong=233768 errors=0 guard=0 reads=0 stale=0
改后 --draw  probes=1280 missed=0
改后 --draw  total cases=1536 failed=0 wrong=0 errors=0 guard=0 reads=0 stale=0
改后 --check total cases=1600 failed=0 wrong=0 errors=0 guard=0 reads=3136 stale=0
~~~

--check 还从线帽副本及复制后画笔取回的线帽读两端。改原件、释放原笔后复核，另 64 组从空心箭头复制、改实心和凹口，核原件与副本的填充状态，并与直接创建的实心箭头比较整幅图。默认卷及 --check 输出也分别按位数用 cmp 比过。没有做内存故障注入，保护行只能检查画布写入范围。

两种位数各跑 gdiprecord、gdipenum、gdipgradient、gdipstops、gdipadjust、gdiplock、gdipformat、gdipeffect 的 --check，退出码均为 0。小题 dcmem 各 71，gdipalpha 各 23，合计「小题 4 份，一样 188 行，没有退步」。两架构底座单测用 base-nt 的 gdi、bitmap、path、region 过滤，base-host 的 gdi、calls::paint 过滤，另跑两项默认忽略的 gdilife 计时。

只验同进程离屏。沙盒报「别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。未测普通窗口 DC 的 GDI 画法。圆接角仍受普通笔的限制，未改线帽缩放、基部缩进或填充和描边同时指定的行为。没有[真机答卷](questions-for-windows.md#self-b-056b197)，边缘覆盖、箭头读回以及 Windows 对两种画法是否逐点相同待核。

## 沙盒外复验

在带 night-tools、Wine 构建目录和 rt 的干净夜跑树根重打全套补丁，核对无跨进程限制时的输出。

~~~bash
(
    set -eu
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US SMALL_JOBS=1
    export KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_PRINT_TEST=1
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/caps.XXXXXXXX")
    trap 'rm -rf "${work:?}"' EXIT
    export TMPDIR="$work" KEAINIE_HOME="$work/home" KEAINIE_BASE_TRASH_TEST="$work/trash"
    mkdir "$KEAINIE_HOME" "$KEAINIE_BASE_TRASH_TEST"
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
    for a in x86_64 i686; do
        "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/gdipcaps.c -lgdiplus -lole32 -o "$work/$a-caps.exe"
        run_case "$a-caps" > "$work/$a.txt"
        run_case "$a-caps" --draw
        run_case "$a-caps" --check > "$work/$a.check"
        cat "$work/$a.check"
        for t in gdiprecord gdipenum gdipgradient gdipstops gdipadjust gdiplock gdipformat gdipeffect; do
            "$a-w64-mingw32-gcc" -std=c11 -O1 -static "tools/nt-answers/$t.c" -lgdiplus -lgdi32 -luser32 -lole32 -luuid -lwindowscodecs -loleaut32 -lshlwapi -o "$work/$a-$t.exe"
            run_case "$a-$t" --check
        done
    done
    cmp "$work/x86_64.txt" "$work/i686.txt"
    cmp "$work/x86_64.check" "$work/i686.check"
    bash tools/nt-answers/small.sh "$work/keainie-base" "$KEAINIE_BASE_RT" "$work/small" gdipalpha.c dcmem.c
)
~~~
