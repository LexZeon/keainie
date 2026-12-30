# B197　GDI+ 往内存位图画字、线和椭圆

## 依据

[真 Windows 2025 的原卷](../../tools/nt-answers/gdipalpha/windows-2025.tsv)给出[画法](../../tools/nt-answers/gdipalpha.c)和结果。
底色 00102030，画到的点以 RGB 有没有变化来认，另读右下角。表里的数是画到的点的第四字节。0 全透明，255 不透明。
兼容位图（DDB）和可直接读写像素的位图（DIB section）都选在内存 DC 上。普通 GDI 的 FillRect 和 TextOut 两边都答 0。
在按第四字节合成的窗口里，写进了颜色却留下 0，标签上的字就会消失。

| GDI+ 画法 | 真机 DDB | 真机 DIB | 原来 DDB / DIB | 0581 后 DDB / DIB |
| --- | --- | --- | --- | --- |
| 实色矩形、清屏 | 0 | 255 | 0 / 255 | 0 / 255 |
| 半透明矩形，混合或复制 | 128 | 128 | 128 / 128 | 128 / 128 |
| 实线、实心椭圆 | 255 | 255 | 0 / 255 | 255 / 255 |
| 平滑线、平滑椭圆 | 8～255 | 8～255 | 0 / 255 | 255 / 255 |
| 默认字、ClearType 字 | 255 | 255 | 0 / 3～255 | 255 / 255 |
| 灰度抗锯齿字 | 12～255 | 12～255 | 0 / 3～255 | 3～255 / 3～255 |

## 改了哪里

[0581](../../base/wine-patches/0581-gdiplus-alpha.patch) 只给底座的 gdiplus。依据 GetObjectW 和 dcmem/bits_* 区分位图。
32 位兼容位图上，实色不透明、源覆盖目标时，填椭圆和用平头实线像素笔画一段直线，借用一次已有的 DIB 路径。
只在栈上借同一份变换和裁剪，不改调用者的画图状态。若在创建 Graphics 时直接打开整把 DC 的透明度，矩形和清屏就会错。

DrawString 在两种内存图上用现有的字形覆盖率混色。默认和 ClearType 提示下，把临时图中有笔画的点换成 FF000000，其余归零，
用 SRCPAINT 按位或回去（[Window/al_dib_or 和 al_ddb_round](../../tools/nt-answers/window/windows-2025.tsv)）。两个步骤都受排版框和图形裁剪区限制。
灰度抗锯齿保留覆盖率。字框面积先用宽整数检查。临时位图等 DC 放开再删除。没有实现子像素分色，也没有改普通 GDI。
这次多一次文字掩码写回，没有量耗时。

第一次从干净源码生成 Wine 的 Makefile，报 `dlls/sechost/service.c:37: error: wine/keainie_recovery.h: No such file or directory`。
0606 创建了头文件，漏了 include/Makefile.in 的登记。参照 0435 补一行后两种位数都编过，未改服务行为。
用原底稿单独重放 0581 和整套重打后的 graphics.c 逐字节对照。

## 结果和限制

64、32 位共用上面一份真机答案，按整行含 END 比。两种位数的三组输出各自用 cmp 对过。旧版和新版都在无头底座上运行。

```text
x86_64 17 -> 23 lost 0
i686 17 -> 23 lost 0
GdipAlpha/ddb_ellipse (17,9) 笔画或空白处透明度不对
24 张 GDI+ 图裁剪正确，其中 8 张核过笔画和空白处的透明度
```

后两行是[逐点检查](../../tools/nt-answers/gdipalpha/check.py)分别读旧、新两组答卷。每组 28 张 64×32 图，含普通 GDI 的 4 张对照。
透明底不裁和半透明底裁剪两组，新旧各有 19 张全同。其余 9 张里，DIB 默认字和 ClearType 字只有第四字节变化。
DDB 七张现在分别与对应 DIB 全同。未裁剪时每张线的 RGB 没变，每张椭圆有 5 个点、每张字有 149 个点的 RGB 变化。
裁剪后相应是 0、1、85 个。原卷只给透明度范围，不能据此断定新轮廓和字色与真机逐点一样。
平滑边缘的采样位置、灰度字覆盖率和 32 位独立真机答案见[补题](questions-for-windows.md#self-b-005b197)。没有按最小值写死阈值。

WIC 第一卷用 wic.py --score 去掉新图未初始化的 first，64 位 349、32 位 350 行对上，含 GDI+ 存盘读回。两份均答 `Wic/plus_start 0`。
沙盒报「别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。未验跨进程、真实玻璃标题栏或应用的标签条。

## 在带 rt 和夜跑工具的仓库根重跑

以下无头复测会重建两份 gdiplus.dll 并换进 rt。最后一题要在允许跨进程放句柄的环境跑。桌面合成效果另需人工看。

~~~bash
(
    set -eu
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/alpha.XXXXXX")
    trap 'rm -rf "$work"' EXIT
    export KEAINIE_HOME="$work/home" TMPDIR="$work"
    mkdir "$KEAINIE_HOME"
    bash night-tools/dll.sh gdiplus
    (cd base && cargo build --offline -j 3 --target x86_64-apple-darwin -p base-host)
    b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
    so=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
    test -n "$so"
    cp "$b/keainie-base" "$b/libbase_host.dylib" "${so%/*}"/*.so "$work/"
    for arch in x86_64 i686; do
        "$arch-w64-mingw32-gcc" -O1 -Wall -Werror -static tools/nt-answers/gdipalpha.c -lgdiplus -lgdi32 -luser32 -o "$work/$arch.exe"
        (
            KEAINIE_HOME=$(mktemp -d "$work/drive.XXXXXX")
            export KEAINIE_HOME TMPDIR="$KEAINIE_HOME"
            trap 'rm -rf "$KEAINIE_HOME"' EXIT
            cd "$KEAINIE_HOME"
            for opt in '' --pixels --clip; do
                timeout --foreground 40 "$work/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/$arch.exe" ${opt:+"$opt"} > "$work/$arch$opt.raw"
                tr -d '\r' < "$work/$arch$opt.raw" > "$work/$arch$opt.txt"
            done
        )
        LC_ALL=C comm -12 <(LC_ALL=C sort tools/nt-answers/gdipalpha/windows-2025.tsv) <(LC_ALL=C sort "$work/$arch.txt") | wc -l
        python3 tools/nt-answers/gdipalpha/check.py "$work/$arch--pixels.txt" "$work/$arch--clip.txt"
    done
    for opt in '' --pixels --clip; do cmp "$work/x86_64$opt.txt" "$work/i686$opt.txt"; done
    bash tools/nt-answers/small.sh "$work/keainie-base" "$KEAINIE_BASE_RT" "$work/cross" chromium/xdraw.c
)
~~~
