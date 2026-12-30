# GDI+ 位图调色（B238）

据微软 [ColorLUTParams](https://learn.microsoft.com/en-us/windows/win32/api/gdipluseffects/ns-gdipluseffects-colorlutparams)
和 [ColorMatrixEffect](https://learn.microsoft.com/en-us/windows/win32/api/gdipluseffects/nf-gdipluseffects-colormatrixeffect-setparameters)，
位图现在可以按四张表或一个五阶矩阵调色。原图修改和另出新图原先一律失败，绘制预览则返回成功却漏掉效果。
[0748](../../base/wine-patches/0748-gdiplus-effects.patch) 解决这两种效果在三处入口的问题。其余九种效果没接。

## 选区和颜色

- [原地 ApplyEffect](https://learn.microsoft.com/en-us/windows/win32/api/gdiplusheaders/nf-gdiplusheaders-bitmap-applyeffect%28effect_rect%29)
  只改选区。保留原来的行距、位深和选区外的每一字节。接 24 位 RGB、32 位 RGB、ARGB、PARGB。
- [另出新图的 ApplyEffect](https://learn.microsoft.com/en-us/windows/win32/api/gdiplusheaders/nf-gdiplusheaders-bitmap-applyeffect%28bitmap_int_effect_rect_rect_bitmap%29)
  接一张来源。先取交集，再算尺寸。返回的矩形用来源坐标，新图从零起。用 LockBits 直接读进新图，成功后才交出。
  本轮用 32 位 ARGB 容纳四个输出通道。例子中来源 257×7，选区左上角 (1,2)、右下角 (254,6)，交出 253×4。
- [DrawImage](https://learn.microsoft.com/en-us/windows/win32/api/gdiplusgraphics/nf-gdiplusgraphics-graphics-drawimage%28image_rectf_matrix_effect_imageattributes_unit%29)
  用绘制时读出的那一块源像素。先调色，再应用 ImageAttributes、缩放和合成。没有另分整图，也不在源图上动笔。
  不带效果的绘制仍走原路。图元文件和不支持的效果仍沿用旧绘制行为，可能忽略效果。

据[像素格式](https://learn.microsoft.com/en-us/windows/win32/gdiplus/-gdiplus-constant-image-pixel-format-constants)，
预乘图的颜色已经乘过透明度。首版按 ARGB 锁图，解锁时三个通道都重新预乘。把红色清零，原本不用改的绿色和蓝色也会受两次取整影响。
改成按原格式锁图，在每个点上还原颜色。透明度没变的情况下，只写回值变了的颜色通道。透明度改变时三个通道都重算。
矩阵沿用 ImageAttributes 的定点算法。超出五项乘加能表示的范围或没有参数时，不让它改图。

## 离屏实测

[题](../../tools/nt-answers/gdipeffect.c)先按通道独立算出预期值。查表四个通道取不同的映射，矩阵用轮换和反色。
任一状态、颜色、矩形、选区外、行尾或保护字节不符都算失败。绘制用事先改好颜色的位图作对照，另加重映射、负平移、裁剪和两倍缩放。
2026-12-28 至 29，夜跑树 84ea63689 的 Mac 底座和 rt，单进程串行，未采集整机负载。下表为每种位数的结果，x86_64 和 i686 相同。

| 验什么 | 改前 | 改后 |
| --- | --- | --- |
| 原图修改 160 组 | errors=160 | errors=0 wrong=0 |
| 新图 160 组 | errors=160 | errors=0 wrong=0 |
| 预览 72 组 | errors=0 wrong=72 | errors=0 wrong=0 |
| 锁着图、解锁、重试，两种效果各一次 | apply=6 copy=6 unlock=0 retry=6 | apply=8 copy=8 unlock=0 retry=0 |
| 预乘色 32896 种组合，每种效果 | 首版 bad=15514 | bad=0 |

改后原图和新图共 `points=246912 source_bad=0 failures=0`。另测每种效果 1、4、8 位索引来源共 117 点、未设参数等 5 组保护条件，均为 bad=0。
默认和 --edges 两份输出分别在两种位数间逐字相同。相邻题 gdipformat 1944 组、gdiplock 19602 组、局部绘制 726 组、
gdipturn 4680 组、gdipprops 950 项、gdiprecord 150 组和 gdipenum 都无失败。
gdipalpha 仍对上真机 23/29 行，24 张裁剪和 24 组排版都过。沙盒拒绝跨进程放句柄，只验同进程。

没有真机答卷。输出格式、低位深、矩阵小数舍入、无参数、锁图和越界状态见[真机题](questions-for-windows.md#self-b-040b238)。
没有接辅助数据、索引和低位深原地写回、扩展位深转换。没有测分配失败、并发改同图、真实窗口和设备绘制。

## 沙盒外复测

本轮在工作目录里的 wine/src 改动，make -j3 编两种位数并换进 rt。对三个文件涉及的 11 份补丁逐份反打、正打，patch -F 0 后逐字一致。
全套补丁另在有空间的干净夜跑树根复测。

~~~bash
(
    set -eu
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/effect.XXXXXXXX")
    trap 'rm -rf "${work:?}"' EXIT
    export KEAINIE_HOME="$work/home" TMPDIR="$work"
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
    for a in x86_64 i686; do
        for t in gdipeffect gdipformat gdiplock gdipturn gdipprops gdipenum gdiprecord; do
            "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static "tools/nt-answers/$t.c" -lgdiplus -lgdi32 -lole32 -luuid -lwindowscodecs -loleaut32 -lshlwapi -o "$work/$a-$t.exe"
            run_case "$a-$t" --check
        done
        run_case "$a-gdiplock" --draw --check
        run_case "$a-gdipeffect" > "$work/$a.default"
        run_case "$a-gdipeffect" --edges > "$work/$a.edges"
        "$a-w64-mingw32-gcc" -O1 -Wall -Werror -static tools/nt-answers/gdipalpha.c -lgdiplus -lgdi32 -luser32 -o "$work/$a-alpha.exe"
        for opt in '' --pixels --clip --layout; do
            run_case "$a-alpha" ${opt:+"$opt"} > "$work/$a$opt.raw"
            tr -d '\r' < "$work/$a$opt.raw" > "$work/$a$opt.txt"
        done
        LC_ALL=C comm -12 <(LC_ALL=C sort tools/nt-answers/gdipalpha/windows-2025.tsv) <(LC_ALL=C sort "$work/$a.txt") | wc -l
        python3 tools/nt-answers/gdipalpha/check.py "$work/$a--pixels.txt" "$work/$a--clip.txt" "$work/$a--layout.txt"
    done
    cmp "$work/x86_64.default" "$work/i686.default"
    cmp "$work/x86_64.edges" "$work/i686.edges"
)
~~~
