# GDI+ 在 EMF+ 里录制和回放图表标签（B236）

微软 [EmfPlusDrawString](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-emfplus/ae7927c3-e416-4069-a9b8-3200113d6c41) 用字体、画刷、排版框和一串有长度的文字描述一次绘制。[EmfPlusStringFormat](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-emfplus/9df612d2-fb87-44f7-93fb-0fa0b7b2f276) 另记横纵对齐、语言、快捷键、留白等设置。[可变部分](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-emfplus/9567fbcd-d999-4c70-873f-12d320f02dc3) 先写制表位，再写字符范围。

旧库能回放 DrawDriverString。遇到整段排版的 DrawString 和对应的格式对象，PlayRecord 却答 6，图表上的标签会整段消失。反向也有问题。录制时先排好字再拆成逐字定位记录，排版框丢了，短框里的文字可能与直接画不同。

## [0768](../../base/wine-patches/0768-gdiplus-label.patch) 的做法

- Graphics::DrawString 录入 EMF+ Only 或 Dual 时保存整段文字。长度为 -1 时先算实际长度，奇数个 UTF-16 码元再补两字节。即使调用方没给格式也明确写默认格式对象。纯色就地写 ARGB，其他画刷沿用原来的对象写法。
- 字体、格式、画刷和文字凑齐再一起交给 GDI。中间取画刷或分配失败，退回这组之前的字节位置和下一个对象编号。格式里的两张表直接写值，画完即可改掉、释放原格式。
- 回放先按带符号的计数和 64 位总长核对两张表，复制成功才换掉原编号的对象。文字核对长度、补齐和各个编号指向的对象类型。把明确的长度和排版框交回同一个 DrawString，回放时才做换行、对齐和裁剪。单独调用 DrawDriverString 的路径照旧。

## 2026-12-29 离屏实测

从 0861f33d0 夜跑树的 wine/src 留底。对 gdiplus_private.h、graphics.c、metafile.c 用 patch -F 0 正向、反向、再正向打补丁，每回与对应版本 cmp 相同。旧版和新版分别 make -j3 编两种位数的 gdiplus.dll，换进 rt。未从工作目录外取源码重打全套。

[gdiplabel.c](../../tools/nt-answers/gdiplabel.c) 每页 5 列 8 行，和直接画在 500×384 的 ARGB 图上逐点比，检查每格确有笔迹、首尾保护行和每行末尾三点。两种文件模式各用三套排列。包括奇偶长度、截取前四字、换行、快捷键、横纵对齐、短框、零边距、半透明色和阴影线画刷。印刷排版要求画满一行，初测 17 高的框连直接画也有一格空白，终卷印刷排版用 43 高，其他组保留短框。

- manual 在枚举回调里把手拼的数据直接交给 PlayRecord，每格重用第 63 号格式。奇数长度在末尾补非零值，检查没有多画一字。旧库 240 格全空。输出里的 formats 只数从文件里枚举的格式，所以这一组为 0。
- file 先录制，再改掉格式并释放，取增强图元文件句柄重建，枚举时按另一套手拼数据逐项核对，随后回放。每页至少 80 个对象，超过 64 个位置，覆盖了同编号替换。旧库 4 格画错，共 326 个错点。另插入 24 次暂不支持的单轴焦点画刷，检查失败后没有孤立字体或格式。旧库的 bad=30 含 24 次没报错和 6 页对象数不符。
- --check 在 manual 中另试截断、负数和过大的表长、错误类型和越界编号。旧库原本就不接这两种记录，仅看拒绝次数无法判定正确。还要在同一编号下成功画出后续合法记录。

两种位数每种各得以下输出节选。failed_pages 同时检查像素和记录结构，旧库用逐字定位写的页即使像素相同也没有整段记录。

~~~text
改前
manual type=4 v=0 play=6 formats=0 strings=40 bad=0 diff=7508 cells=40 blank=0 hash=00000000
file type=4 v=2 play=0 formats=0 strings=0 bad=0 diff=163 cells=2 blank=0 hash=2289200e
rollbacks=24 bad=30
total labels=480 failed_pages=12 wrong=48926 empty=0 guard=0 errors=0 cuts=3440 accepted=0
改后
manual type=4 v=0 play=0 formats=0 strings=40 bad=0 diff=0 cells=0 blank=0 hash=4948ab8a
file type=4 v=2 play=0 formats=40 strings=40 bad=0 diff=0 cells=0 blank=0 hash=300b50fe
rollbacks=24 bad=0
total labels=480 failed_pages=0 wrong=0 empty=0 guard=0 errors=0 cuts=3440 accepted=0
~~~

新版两种位数默认卷和 --check 分别 cmp 相同。下列十二份旧题两种位数均退出 0。gdipalpha、dcmem 答「小题 4 份，一样 188 行，没有退步」。

## 限制和复验

未验真 Windows 互读。可选格式省略时的编号未见明确说明，先只接明确引用的格式对象，见[真机题](questions-for-windows.md#self-b-060b236)。排版沿用底座现有能力，边距分普通和两侧为零两种，未按任意字距、边距或制表位重新排字。未改自动画框和 Dual 的普通 EMF 备份。沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，只验同进程离屏。

沙盒外在有 night-tools、Wine 构建目录和 rt 的干净夜跑树根运行，核重打全套补丁和无跨进程限制时的结果。

~~~bash
(
    set -eu
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US SMALL_JOBS=1
    export KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_PRINT_TEST=1
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/label.XXXXXXXX")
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
        "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/gdiplabel.c -lgdiplus -lgdi32 -o "$work/$a.exe"
        run_case "$a" > "$work/$a.txt"
        run_case "$a" --check > "$work/$a.check"
        cat "$work/$a.check"
        for t in gdipradial gdipdash gdiptexture gdiprecord gdipenum gdipgradient gdipstops gdipadjust gdiplock gdipformat gdipeffect gdipcaps; do
            "$a-w64-mingw32-gcc" -std=c11 -O1 -static "tools/nt-answers/$t.c" -lgdiplus -lgdi32 -luser32 -lole32 -luuid -lwindowscodecs -loleaut32 -lshlwapi -o "$work/$a-$t.exe"
            run_case "$a-$t" --check
        done
    done
    cmp "$work/x86_64.txt" "$work/i686.txt"
    cmp "$work/x86_64.check" "$work/i686.check"
    bash tools/nt-answers/small.sh "$work/keainie-base" "$KEAINIE_BASE_RT" "$work/small" gdipalpha.c dcmem.c
)
~~~
