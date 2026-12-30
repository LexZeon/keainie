# GDI+ 回放 EMF+ 自定义虚线（B236）

桩表（用 `tools/wine-checks/stubs.py` 生成）列出 GdipPlayMetafileRecord 和 GdipWidenPath 的部分实现。图表把不同数据系列用长短不同的虚线标出来，保存为 EMF+ 再打开，细线全变成实线。旧库在 128×56 的图上，横线从 (8,28) 到 (119,28)，画三点、空两点。直接画有 68 点，回放答成功，却多画了 44 点。

## 从笔记录到像素

- 依据微软 [MS-EMFPLUS](https://learn.microsoft.com/openspecs/windows_protocols/ms-emfplus/) 的 EmfPlusPenOptionalData、EmfPlusDashedLineData 和 [Pen](https://learn.microsoft.com/windows/win32/api/gdipluspen/nl-gdipluspen-pen) 的 SetDashPattern、SetDashCap。旧库写出了线型、线帽和长度，回放只设了自定义线型，跳过线帽和长度。细线遇到空表就画实线，宽线照样要读第一项。旧库没有跑宽线回放。
- [0766](../../base/wine-patches/0766-gdiplus-dash.patch) 在 metafile.c 依次扣除定长字段、虚线表、对齐、复合线和两头的自定义线帽。表按项数算，线帽按字节数算，先和剩下的空间核对。回放时复制虚线表，恢复虚线帽。缺表、空表、非有限长度和超出记录的字段不交给描边。两端各用自己的记录长度。没有新增锁或回调。
- graphics.c 的细线仍逐项取整，改成记住下一项和当前段剩余点数。过去把整张表展开，每一点占一字节，长空隙也要分配，长度相加还可能超出整数范围。整轮都舍成零时沿用原来的实线画法。
- 据微软 [DashCap](https://learn.microsoft.com/windows/win32/api/gdiplusenums/ne-gdiplusenums-dashcap) 和 GraphicsPath::Widen，graphicspath.c 以笔宽为单位分段，内部用平、圆或三角虚线帽，开放路径两端另用笔的起止线帽。实段跨顶点时保留接角，在顶点结束时只交一次端点。切分位置用双精度累加，到达顶点用原坐标。无法继续前进或分配临时点失败时向上传递错误。

## 两种位数的离屏实测

2026-12-29，51e563ae4 夜跑树。用目录内已打前序补丁的 Wine，改前和改后各 make -j3 编两种位数的 gdiplus.dll 换进 rt。三个文件从留底开始，patch -F 0 正向、反向、再正向，每次和对应版本 cmp 相同。未在沙盒内从目录外的源码重打全套。

[题](../../tools/nt-answers/gdipdash.c) 从两条路画同一支笔。一路直接画，另一路录进 EMF+ Only 或 Dual，改回实线并释放原笔、路径，从增强图元文件句柄重建，再逐条回放。枚举时独立检查笔标志、线型、虚线帽和长度表。对比 128×56 个像素、两条保护行和每行末尾三点。下列输出两种位数逐字相同。

~~~text
改前 --before
width=1 cases=192 failed=192 wrong=11268
segments=36 failed=24 wrong=1144
total cases=192 failed=192 wrong=11268 pens=192 bad=0 samples=666 miss=276 errors=0 guard=0

改后 --check
width=1 cases=192 failed=0 wrong=0
width=2 cases=192 failed=0 wrong=0
width=4 cases=192 failed=0 wrong=0
segments=36 failed=0 wrong=0
turns=72 failed=0 wrong=0
total cases=602 failed=0 wrong=0 pens=602 bad=0 samples=1766 miss=0 errors=0 guard=0
~~~

- 每种宽度各 192 组，含直线、折线、闭合多边形和三次曲线，2、4、6、8 项表，三种虚线帽，纯色和带端帽、斜切接角的阴影画刷，两种文件模式。另验两头有箭头的 24 组，以及一像素实段后跟 2147483648 空隙和两段都舍成零的两组细线。后两组只验两条画法一致、非空及保护区。
- 为免直接画和回放犯同一个错，samples 另按整数表计算中线有无墨。segments 和 turns 把每段拆成独立实线，用方形起止帽、三种中间帽，笔宽 4、6、8，正反各画一次。直线另含内建虚线。折线向下走 2、3、4、5 个笔宽再横走，分别在实段内、实段末、空隙内和下一实段起点转向。

十份旧题见下方命令，两种位数 --check 退出码均为 0。小题输出「小题 4 份，一样 188 行，没有退步」。沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，只验同进程离屏。

## 尚未核对

上述结果是底座自测，未拿到真 Windows 的像素或跨库互读结果。虚线偏移仍然只设不画，细线没有单独画虚线帽。半格取整、奇数长度表的换轮、闭合处起点与接缝仍待核。极密的宽虚线仍需按段生成轮廓，未做资源上限测试。没有改普通 GDI 画法、复合线和双格式文件中的普通 EMF 备份。[真机题和命令](questions-for-windows.md#self-b-058b236)另列。

## 沙盒外复验

在有 night-tools、Wine 构建目录和 rt 的干净夜跑树根执行，重打全套补丁，核无跨进程限制时的结果。

~~~bash
(
    set -eu
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US SMALL_JOBS=1
    export KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_PRINT_TEST=1
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/dash.XXXXXXXX")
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
        "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/gdipdash.c -lgdiplus -lgdi32 -o "$work/$a.exe"
        run_case "$a" > "$work/$a.txt"
        run_case "$a" --check > "$work/$a.check"
        cat "$work/$a.check"
        for t in gdiptexture gdiprecord gdipenum gdipgradient gdipstops gdipadjust gdiplock gdipformat gdipeffect gdipcaps; do
            "$a-w64-mingw32-gcc" -std=c11 -O1 -static "tools/nt-answers/$t.c" -lgdiplus -lgdi32 -luser32 -lole32 -luuid -lwindowscodecs -loleaut32 -lshlwapi -o "$work/$a-$t.exe"
            run_case "$a-$t" --check
        done
    done
    cmp "$work/x86_64.txt" "$work/i686.txt"
    cmp "$work/x86_64.check" "$work/i686.check"
    bash tools/nt-answers/small.sh "$work/keainie-base" "$KEAINIE_BASE_RT" "$work/small" gdipalpha.c dcmem.c
)
~~~
