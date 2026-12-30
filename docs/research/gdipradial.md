# GDI+ 在 EMF+ 中保存路径渐变（B236）

微软 [EmfPlusPathGradientBrushData](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-emfplus/cfe9439a-f2b6-4663-9032-67ce8feea5aa) 规定了中心、边界色和两种边界写法。这里接[嵌入路径](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-emfplus/2065ba3d-b70f-4bc0-b025-6978b1aa7311)，再按[可选字段](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-emfplus/0008fc6a-b678-41a6-ab99-9be99fc14092)的顺序放矩阵、混合表和焦点。

[直接绘制](gdipstops.md)已有渐变。改前把同一把画刷交给录制图形，第一张矩形返回 6（NotImplemented），回放时原本有色的 713 点全空。笔里装这把画刷也一样。

## 位置从哪头算

微软 [SetInterpolationColors](https://learn.microsoft.com/en-us/windows/win32/api/gdipluspath/nf-gdipluspath-pathgradientbrush-setinterpolationcolors) 和 [SetBlend](https://learn.microsoft.com/en-us/windows/win32/api/gdipluspath/nf-gdipluspath-pathgradientbrush-setblend) 从边界往中心量。文件里的[颜色表](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-emfplus/bab3d8e7-cc3c-44a4-a6be-2b4b88ab389c)和[比例表](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-emfplus/c8a8d3db-09ed-4b79-b7b4-f2c502df1869)从中心往边界量。两边都按中心色所占份额记比例。

[0767](../../base/wine-patches/0767-gdiplus-path-gradient.patch) 在副本上把位置换成 1 减原值，配对的值一起倒序。位置 0、1/4、7/8、1 的四色在文件里是 0、1/8、3/4、1，颜色次序反过来。三项比例表的中间位置 1/4 变为 3/4，比例值保持。只比画完的像素看不出读写两头同时弄反，题里另按手算的位置拼出整段画刷数据。

[路径](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-emfplus/b539cf16-6232-4705-9f6e-6f914705145f)沿用独立对象的读写，整数点写有符号短数，其他点写单精度数。算总长先用 64 位。读每段只看剩余字节，内层点数还要放得下每点的类型，短坐标展开失败就传回错误。两张混合表不能同时写。[焦点](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-emfplus/d90f9243-3d44-48e5-9baa-1db4ae5394b4)有值时两个比例都要在 0 和 1 之间，不含两端。

## 2026-12-29 离屏实测

从 2abce4f7e 夜跑树的 wine/src 留底。只改 dlls/gdiplus/metafile.c，patch -F 0 正向、反向、再正向，分别和新旧文件 cmp 一致。改前和改后分别 make -j3 编两个位数的 gdiplus.dll，换进 rt。未从目录外读源码重打全套。

[gdipradial.c](../../tools/nt-answers/gdipradial.c) 用 EMF+ Only 和 Dual 各录一遍。先改掉中心色并释放笔和画刷，取增强图元文件句柄重建，再枚举和回放。矩形、椭圆、多边形各做填充和描边。渐变边界分别用带负坐标的四边形、浮点椭圆、三点数组。每种组合再试三种混合、四组矩阵、五种平铺设置。比较 36×28 个像素、首尾保护行和每行末尾三点。下面是每个位数的 --check 输出节选。

~~~text
改前
rect type=4 boundary=0 blend=0 wrap=0 matrix=0 record=6 play=0 paint=713 diff=713 hash=00000000
total cases=2160 failed=2160 rejected=2160 wrong=719370 objects=0 bad=0 empty=0 errors=0 guard=0 cuts=0 accepted=0
改后
total cases=2160 failed=0 rejected=0 wrong=0 objects=2160 bad=0 empty=0 errors=0 guard=0 cuts=6828 accepted=0
limits cases=8 failed=0 rejected=8
~~~

截断题只取带矩阵、四色和焦点的独立矩形画刷，依次交给回放入口从 1 字节到差 1 字节的长度，再回放完整对象。limits 单列两张表并存和单轴非零焦点，仍答未实现且没写画刷或笔对象。

默认卷主项各 54 组通过，末尾按能否录下计分，输出「limits cases=8 failed=8 rejected=8」。--check 按是否明确拒绝且不留对象计分，所以同八组 failed=0。两种位数默认卷和 --check 输出分别 cmp 相同，下面列出的十一份旧题 --check 均退出 0。另有「小题 4 份，一样 188 行，没有退步」。沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，只核同进程离屏。

## 还没核对

- 未拿到真 Windows 的文件或像素。上述记录按公开格式核对，画面对照沿用底座直接绘制。焦点和伽马只保存设置，直接绘制仍不应用这两项。没有改边界外的着色和 Dual 的普通 EMF 备份。
- 输入是点数组时，按当前画刷内部的路径写。读取另一种闭合样条边界、相对坐标和游程压缩仍报未实现。两种表共存和单轴焦点等[真机题](questions-for-windows.md#self-b-059b236)。非二进制整分数的位置换向后可能有单精度舍入，极近的相邻位置未测。

## 沙盒外复验

在带 night-tools、Wine 构建目录和 rt 的干净夜跑树根执行，重打全套补丁并核对无跨进程限制时的结果。

~~~bash
(
    set -eu
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US SMALL_JOBS=1
    export KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_PRINT_TEST=1
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/radial.XXXXXXXX")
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
        "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/gdipradial.c -lgdiplus -lgdi32 -o "$work/$a.exe"
        run_case "$a" > "$work/$a.txt"
        run_case "$a" --check > "$work/$a.check"
        cat "$work/$a.check"
        for t in gdipdash gdiptexture gdiprecord gdipenum gdipgradient gdipstops gdipadjust gdiplock gdipformat gdipeffect gdipcaps; do
            "$a-w64-mingw32-gcc" -std=c11 -O1 -static "tools/nt-answers/$t.c" -lgdiplus -lgdi32 -luser32 -lole32 -luuid -lwindowscodecs -loleaut32 -lshlwapi -o "$work/$a-$t.exe"
            run_case "$a-$t" --check
        done
    done
    cmp "$work/x86_64.txt" "$work/i686.txt"
    cmp "$work/x86_64.check" "$work/i686.check"
    bash tools/nt-answers/small.sh "$work/keainie-base" "$KEAINIE_BASE_RT" "$work/small" gdipalpha.c dcmem.c
)
~~~
