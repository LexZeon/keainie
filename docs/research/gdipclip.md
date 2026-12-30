# EMF+ 图内裁剪和画框（B236）

微软 Graphics::SetClip 接受矩形、路径、区域、GDI 区域句柄和另一个 Graphics。Graphics::ResetClip 把当前裁剪恢复为无限区域。[MS-EMFPLUS] 的 EmfPlusSetClipRegion 用编号引用区域对象，EmfPlusResetClip 不带数据。旧库有两个缺口，症状相反。

- 录图时从 HRGN 或另一个 Graphics 取裁剪，只改变了当时的绘图对象。保存后区域不见了，重新打开会把孔洞也涂上。
- 重置有记录，回放却答 6。后半页仍受前一幅小图的裁剪限制。整图绘制对这样的文件会答成功。

## [0770](../../base/wine-patches/0770-gdiplus-clip.patch) 的处理

- 沿用直接绘图的坐标转换。HRGN 先从 GDI 设备坐标转到绘图对象的设备坐标，另一个 Graphics 的裁剪已经在设备坐标中。录 EMF+ 时把新区域的副本转回当前世界坐标再写，保留合并方式。回放时只做一次正向变换。来源可以立即释放或重设。区域对象和裁剪记录一起分配，后一条分配失败就退回长度和编号。写出成功后换上新的裁剪。
- 回放时分开存图内裁剪和外层边界。后者是调用者的裁剪与目标平行四边形的交集。重置时把外层边界复制给绘图对象，再把图内裁剪设为无限。保存的状态仍可恢复。
- 按 EmfPlusRegionNode 读区域。组合节点须有两支，右支没读完时释放左支，路径读失败也向上报。整棵树读完才更新对象表。递归深度超过 256 时本实现返回未实现，这是本地栈保护，未测超深文档。

## 2026-12-29 离屏实测

后续[0773 复测](gdip-parent-clip.md)发现本节旧题的第一条绿带期望有误。子容器重置裁剪仍受父层约束。下表保留当时的计数，新题已改用各层交集。

在 8a6302a5e 的夜跑目录留存 wine/src 里的 graphics.c 和 metafile.c。补丁按正、反、正用 patch -F 0 回放，每步 cmp 一致。改前改后用 make -j3 重编两种位数的 gdiplus.dll 换入 rt。未从目录外取源码重打全套。

[gdipclip.c](../../tools/nt-answers/gdipclip.c) 录图后取出 HENHMETAFILE，释放原对象再读入。按像素所在位置独立算矩形的布尔运算和颜色，不调用被测库算期望图。五种来源各试六种合并、是否重置、四种画框。含 EMF+ Only 和 Dual、原大和两倍、整页和局部、录制时的平移和缩放。重置组在 Save 里另开容器，先重置画绿带，结束容器再画蓝带，再次重置、恢复保存状态、画蓝带，最后重置画到框外。另查调用方裁剪、画框外、行尾和首尾保护行。

下面每列都只计一个位数的一个入口。64 位和 32 位输出经 cmp 相同。逐条枚举调 PlayRecord 和 DrawImage 整图绘制各自都得到下表。

| 裁剪来源 | 旧库错组 / 48 | 旧库错点 | 新库错点 |
|---|---:|---:|---:|
| 矩形 | 24 | 18838 | 0 |
| 路径 | 24 | 18838 | 0 |
| 区域 | 24 | 18838 | 0 |
| HRGN | 48 | 49278 | 0 |
| Graphics | 48 | 49278 | 0 |

另有两页各 160 格，轮换空 HRGN、无限裁剪、挖孔区域、挖孔 HRGN 和挖孔 Graphics。每页保存第一份裁剪，区域编号循环复用两轮后恢复它。旧库各只有 32 条区域裁剪。新版 --check 在合法记录前逐字节截短区域和矩形，另试无效组合方式和多带数据的重置，要求拒绝且后续图像仍对。

~~~text
旧库
rect m=0 reset=1 v=0 draw=0 play=6 records=3/0 diff=330 missing=330 extra=0
tiles scale=1 regions=32 play=0 ink=536 diff=312
tiles scale=2 regions=32 play=0 ink=2144 diff=1248
draw=0 cases=240 failed=168 wrong=155070 missing=115470 extra=36000
draw=1 cases=240 failed=168 wrong=155070 missing=115470 extra=36000
新版 --check
tiles scale=1 regions=161 play=0 ink=544 diff=0
tiles scale=2 regions=161 play=0 ink=2176 diff=0
draw=0 cases=240 failed=0 wrong=0 missing=0 extra=0
draw=1 cases=240 failed=0 wrong=0 missing=0 extra=0
errors=0 guard=0 leaks=0 changes=0 cuts=31266 accepted=0
~~~

另跑下列十四份 GDI+ 旧题，两种位数各自退出 0。gdipalpha 和 dcmem 答「小题 4 份，一样 188 行，没有退步」。

## 还缺的和复验

默认卷另问 OffsetClip。录制和回放各取一倍、两倍，四行都答 play=6。位移随哪一层变换还需[真机答卷](questions-for-windows.md#self-b-062b236)，未改这条记录。未核真 Windows 互读、普通 EMF、真实文档和打印。未模拟内存分配失败。沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，只验同进程离屏。

沙盒外在有 night-tools、Wine 构建目录和 rt 的干净夜跑树根重打全套补丁，复核无跨进程限制时的结果。

~~~bash
(
    set -eu
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US SMALL_JOBS=1
    export KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_PRINT_TEST=1
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/clip.XXXXXXXX")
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
        "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/gdipclip.c -lgdiplus -lgdi32 -o "$work/$a.exe"
        run_case "$a" > "$work/$a.txt"
        run_case "$a" --check > "$work/$a.check"
        cat "$work/$a.check"
        for t in gdippoints gdiplabel gdipradial gdipdash gdiptexture gdiprecord gdipenum gdipgradient gdipstops gdipadjust gdiplock gdipformat gdipeffect gdipcaps; do
            "$a-w64-mingw32-gcc" -std=c11 -O1 -static "tools/nt-answers/$t.c" -lgdiplus -lgdi32 -luser32 -lole32 -luuid -lwindowscodecs -loleaut32 -lshlwapi -o "$work/$a-$t.exe"
            run_case "$a-$t" --check
        done
    done
    cmp "$work/x86_64.txt" "$work/i686.txt"
    cmp "$work/x86_64.check" "$work/i686.check"
    bash tools/nt-answers/small.sh "$work/keainie-base" "$KEAINIE_BASE_RT" "$work/small" gdipalpha.c dcmem.c
)
~~~
