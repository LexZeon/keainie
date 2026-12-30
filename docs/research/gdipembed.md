# EMF+ 中的嵌图（B236）

据微软 [Graphics::DrawImage](https://learn.microsoft.com/windows/win32/gdiplus/-gdiplus-graphics-flat)、[Unit](https://learn.microsoft.com/windows/win32/api/gdiplusenums/ne-gdiplusenums-unit) 和 [MS-EMFPLUS](https://learn.microsoft.com/openspecs/windows_protocols/ms-emfplus/) 的 EmfPlusDrawImage、EmfPlusDrawImagePoints，来源选区属于图片，目标是矩形或三个点指定的平行四边形。旧库自己录一张不带属性的图，逐条回放答 2。整页交给 DrawImage 仍答成功，图片却不见了。带属性的矩形能回放，左下角却被推到了右下角。

## [0771](../../base/wine-patches/0771-gdiplus-embed.patch) 怎么改

- 两种记录共用图片编号、可选的图像属性和来源选区的检查。属性编号 0xffffffff 传空指针，其他编号需在表内且类型匹配。短整数和浮点矩形都取左上、右上、左下。三点走 0769 的点列读取，支持短整数、浮点、带符号 Integer7 相对位移，补齐字节不计入坐标。
- 据 EmfPlusObject 和 EmfPlusBitmap，后面的绘图记录可以继续引用图片。旧库直接借用 PlayRecord 调用方的未压缩像素，换一条记录时内容可能已经变了。现在先核对调色板、行距、宽高与剩余长度，逐行复制到位图自己的内存，随对象表释放。代价是表内每张未压缩图多一份按四字节对齐的像素。压缩图仍走原有解码器。
- 录制时仍统一写像素。把磅、英寸、文档单位和毫米换成像素时按来源图各轴的 DPI。旧库用了录制设备的 DPI。例题横向 144、纵向 72，inch v=3 的 src 从 1.33300543,2.66929388,5.33202171,5.33858776 变成 2,2,8,4。

## 2026-12-29 同进程离屏实测

在 e9616bb09 的夜跑树用现有 wine/src，留存改前的 dlls/gdiplus/metafile.c。补丁用 patch -F 0 正、反、正三次，每次 cmp 一致。前后 make -j3 编两种位数的 gdiplus.dll 换入 rt。未读外部源码目录，未重打全套补丁。

[gdipembed.c](../../tools/nt-answers/gdipembed.c) 手写五种记录，各 16 张半透明真彩图、16 张 4 位索引图。另用五种单位各录 16 张图，取 HENHMETAFILE 后释放原对象再读。含 EMF+ Only 和 Dual、有无属性、整张与局部、负起点、斜放、原大和放大一倍。每张图逐条调用 PlayRecord，再单独用 DrawImage 画整页。都与同一底座直接画的 96×80 位图逐点比较，另核参照图非空和保护区。

初测以整数像素作全部参照，毫米斜放的四组还差八个点。打印九位有效数字，mm v=4 的来源宽换回像素为 12.000001。终卷两边传入相同的物理量，仍要求逐点相等。--check 另要求录制单位为像素、四个选区值各与手算值相差小于 0.00001 像素。未改舍入规则。

下表为终卷每种位数、每个入口各自的结果。两种位数的默认输出改前、改后分别 cmp 相同。逐条和整图的错组、错点分别汇总如下。

| 记录或来源单位 | 组数 | 旧库错组 | 旧库错点 | 新库错点 |
|---|---:|---:|---:|---:|
| 浮点矩形 | 32 | 32 | 41874 | 0 |
| 短整数矩形 | 32 | 32 | 41027 | 0 |
| 浮点三点 | 32 | 16 | 17340 | 0 |
| 短整数三点 | 32 | 16 | 17342 | 0 |
| 相对三点 | 32 | 32 | 34724 | 0 |
| 像素 | 16 | 8 | 8671 | 0 |
| 磅、英寸、文档单位各 | 16 | 16 | 17362 | 0 |
| 毫米 | 16 | 16 | 17370 | 0 |

~~~text
旧库
draw=0 failed=200 wrong=230434
draw=1 failed=200 wrong=230434
errors=0 blank=0 guard=0 cuts=0 accepted=0
新版 --check
draw=0 failed=0 wrong=0
draw=1 failed=0 wrong=0
errors=0 blank=0 guard=0 cuts=66240 accepted=0
~~~

--check 还在合法记录前逐字节截短未压缩图和绘图记录，试错号、错类型、无效点数、非有限坐标、过短行距和异常调色板长度。交完未压缩图立刻清空传入的临时缓冲区。两种位数输出相同。另跑下面十五份 GDI+ 旧题，两种位数各自退出 0。为控制磁盘用量，另在本轮测试家逐个跑 gdipalpha 和 dcmem，按 small.sh 的非空行排序计重。两种位数各 23/29 和 71/71，均达到 small.txt 的下限。

## 范围和复验

[真机题](questions-for-windows.md#self-b-063b236)留问 Windows 录制时怎样写可选属性、选区和相对点补齐，尚未验证互读。未接 Integer15、图片特效或跨记录分块图片，未验负行距、真实文档或打印。沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，只验同进程。沙盒外在有 night-tools、Wine 构建目录和 rt 的干净夜跑树根执行。

~~~bash
(
    set -eu
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US SMALL_JOBS=1
    export KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_PRINT_TEST=1
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/embed.XXXXXXXX")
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
        "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/gdipembed.c -lgdiplus -lgdi32 -o "$work/$a.exe"
        run_case "$a" > "$work/$a.txt"
        run_case "$a" --check > "$work/$a.check"
        cat "$work/$a.check"
        for t in gdipclip gdippoints gdiplabel gdipradial gdipdash gdiptexture gdiprecord gdipenum gdipgradient gdipstops gdipadjust gdiplock gdipformat gdipeffect gdipcaps; do
            "$a-w64-mingw32-gcc" -std=c11 -O1 -static "tools/nt-answers/$t.c" -lgdiplus -lgdi32 -luser32 -lole32 -luuid -lwindowscodecs -loleaut32 -lshlwapi -o "$work/$a-$t.exe"
            run_case "$a-$t" --check
        done
    done
    cmp "$work/x86_64.txt" "$work/i686.txt"
    cmp "$work/x86_64.check" "$work/i686.check"
    bash tools/nt-answers/small.sh "$work/keainie-base" "$KEAINIE_BASE_RT" "$work/small" gdipalpha.c dcmem.c
)
~~~
