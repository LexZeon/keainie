# EMF+ 图表里的折线、曲线和填色（B236）

微软 [MS-EMFPLUS] 的 Drawing Record Types 规定了点数、坐标形式和对象编号。图表可以把折线直接记成 DrawLines，无需先建路径。旧库回放 DrawPath 已能画，但碰到 DrawLines 等五种点列记录会答 6。应用直接用 Graphics::DrawImage 画整张图时，内部枚举继续往下走，最后答成功，图上却可能少掉整条线。

## [0769](../../base/wine-patches/0769-gdiplus-points.patch) 怎么画

- 按 EmfPlusPointF、EmfPlusPoint、EmfPlusPointR 读取浮点、带符号短整数和相对点。相对点先从原点走到第一点，以后逐次累加。每个 Integer7 单独取符号，最后的补齐字节不算点。旧 FillClosedCurve 把第一个点固定在原点，后面又把负数读成正数。
- DrawLines 按 L 位决定是否连接首尾。DrawBeziers 读一个起点，之后每三个点一段。DrawClosedCurve 走闭合样条。DrawCurve 的 Offset、NumSegments 指定要画的区间，用微软 GraphicsPath::AddCurve 的选段形式保留区间两侧的点供求切线。
- FillPolygon、FillClosedCurve 都能就地取 ARGB 或引用画刷。后者按 W 位选填充规则。临时纯色画刷画完释放，引用的对象留给下一笔。
- 先核对固定字段、编号和类型、点数及展开成路径所需的长度，再分配点列。检查选段时用剩余点数作上限。没有改写文件的一侧。

## 2026-12-29 离屏实测

在 9ef057465 的夜跑目录留存 wine/src 里的 metafile.c。补丁用 patch -F 0 正向、反向、再正向各打一遍，分别 cmp 新旧文件一致。改前改后用 make -j3 重编两种位数的 gdiplus.dll，换进 rt。没从外部目录取源码重打全套。

[gdippoints.c](../../tools/nt-answers/gdippoints.c) 通过 CreateEnhMetaFileW 和 GdiComment 手写 EMF+，不依赖 GDI+ 选用哪种记录来存图。每幅先按点直接画，再把文件分别交给 EnumerateMetafile 逐条调用 PlayRecord 和 DrawImage 整图回放。逐点比 128×128 的 ARGB 图，检查参照图有笔迹，首尾行和行尾三个点没被改。初测用缺省页面单位，连旧库的浮点填充都缩放了。终卷用 SetPageTransform 明确指定像素。

每种记录有三种点列、八组图。包含原大和放大一倍、半透明色、阴影线画刷、粗细笔、奇偶点数、负首点、相对位移 −64 和 +63、只画中间几段等。以下是每种位数每个入口单独的数字，两个入口没有相加。

| 记录 | 旧库画错组数 / 24 | 旧库错点 | 新库错点 |
|---|---:|---:|---:|
| DrawLines | 24 | 17935 | 0 |
| FillPolygon | 24 | 61835 | 0 |
| DrawBeziers | 24 | 6712 | 0 |
| DrawCurve | 24 | 13280 | 0 |
| DrawClosedCurve | 24 | 20227 | 0 |
| FillClosedCurve | 8 | 34983 | 0 |

两种位数各自的默认输出经 cmp 相同。旧库 144 组的 draw 全为 0，前五类的 play 全为 6。新版 --check 另在合法回放前截短数据，试错号、超大点数、非有限坐标、残缺贝塞尔段和选段越界等，核对没有误画。两个位数的 --check 也逐字相同。

~~~text
旧库
type=400d flags=003f v=0 seen=1 play=6 ink=223 diff=223 draw=0 image_diff=223
image_failed=128 image_wrong=154972
cases=144 failed=128 wrong=154972 blank=0 guard=0 errors=0 cuts=0 accepted=0
新版 --check
image_failed=0 image_wrong=0
cases=144 failed=0 wrong=0 blank=0 guard=0 errors=0 cuts=6352 accepted=0
~~~

另跑下列十三份旧题，两种位数各自退出 0。gdipalpha 和 dcmem 答「小题 4 份，一样 188 行，没有退步」。

## 范围和复验

参照图来自同一底座的直接绘图，还没比真 Windows。默认卷另有两行 wide 探问混合 Integer7 和 Integer15 的字节次序，不计入 144 组。底座两行仍是 play=6、draw=0、image_diff=72，未接 Integer15。另待核选段切线、自交多边形的填充和相对点的补齐，见[真机题](questions-for-windows.md#self-b-061b236)。未改 DrawImagePoints 的坐标读取，也没有验真实办公文档或打印。

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，只验同进程。沙盒外可在有 night-tools、Wine 构建目录和 rt 的干净夜跑树根重打全套补丁，复核没有跨进程限制时的输出。

~~~bash
(
    set -eu
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US SMALL_JOBS=1
    export KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_PRINT_TEST=1
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/points.XXXXXXXX")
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
        "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/gdippoints.c -lgdiplus -lgdi32 -o "$work/$a.exe"
        run_case "$a" > "$work/$a.txt"
        run_case "$a" --check > "$work/$a.check"
        cat "$work/$a.check"
        for t in gdiplabel gdipradial gdipdash gdiptexture gdiprecord gdipenum gdipgradient gdipstops gdipadjust gdiplock gdipformat gdipeffect gdipcaps; do
            "$a-w64-mingw32-gcc" -std=c11 -O1 -static "tools/nt-answers/$t.c" -lgdiplus -lgdi32 -luser32 -lole32 -luuid -lwindowscodecs -loleaut32 -lshlwapi -o "$work/$a-$t.exe"
            run_case "$a-$t" --check
        done
    done
    cmp "$work/x86_64.txt" "$work/i686.txt"
    cmp "$work/x86_64.check" "$work/i686.check"
    bash tools/nt-answers/small.sh "$work/keainie-base" "$KEAINIE_BASE_RT" "$work/small" gdipalpha.c dcmem.c
)
~~~

## 记录头写坏（2026-12-29 验收）

enum_metafile_proc 原来不核 Size、DataSize：Size 为 0 时原地打转，画图永远不返回；DataSize 是假的时，上面这些长度检查也跟着放行。现在注释里碰到不够一个头的 Size、超出注释的 DataSize，就不认这条注释余下的部分，后面的普通记录照画。[gdiprough.c](../../tools/nt-answers/gdiprough.c) 的 record_* 改前 4 秒没返回，改后都画出黑块。
