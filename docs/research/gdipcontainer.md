# GDI+ 图形容器的坐标和裁剪（B236）

画图时把一个偏离原点的源框放大或缩小，旧库会把内容画到目标框外。两种位数的位图、EMF+ 逐条回放、整图绘制各 432 组，修后各从 420 组画错降到 0。这里的参照是按目标框手算的像素，尚未收真 Windows 答卷。

## 依据和改法

微软 [Graphics::BeginContainer](https://learn.microsoft.com/windows/win32/gdiplus/-gdiplus-graphics-flat) 把源矩形映射到目标矩形，单位用于源矩形。例题 kind=0、shape=0、v=1 的源框从 (8, −4) 开始，宽 16、高 12，目标从 (12, 10) 开始，宽 32、高 24。把源框左上角代进去，旧算法得到 (20, 6)，右移八点、上移四点。直接绘图与回放都有这个问题，只对比两幅图会漏掉。

[0772](../../base/wine-patches/0772-gdiplus-container.patch) 改 Wine 的 gdiplus，涉及 gdiplus_private.h、graphics.c 和 metafile.c。

- 两头共用矩形映射。横向先把源坐标换成像素，再算目标起点加上源点相对起点的距离乘以宽度比。纵向独立用高度比。最后再接父层变换。回放用 [MS-EMFPLUS](https://learn.microsoft.com/openspecs/windows_protocols/ms-emfplus/) EmfPlusHeader 的逻辑分辨率，与录制时一致。
- 据 State Record Types 和 Metafile::PlayRecord，五种状态记录单独处理。BeginContainer 从传入的 flags 取单位，从载荷读两框和层号，不依赖载荷前另有记录头。其余四种只读层号。先核固定长度，再读数据。源框无法做除法或组合出的变换不有限，底座拒绝入栈。
- 据 EndContainer 和 Restore，退出时一并丢掉上方的层。录制先检查记录写入结果，回放先检查绘图端的结果，再更新相应栈。恢复时接管保存的裁剪，释放替换下来的那份。图内裁剪和绘图端各用自己的副本。

## 2026-12-29 离屏实测

在 1a40a1f74 的夜跑工作树，留存 wine/src 的三个原文件。补丁在副本上 patch -F 0 正、反、正，三次 cmp 一致。原文件和最后一次回放产物分别 make -j3 编两种位数，换入 rt。仅跑一个重任务，没有量机器上其他负载。没有从目录外取源码重打全部补丁。

[gdipcontainer.c](../../tools/nt-answers/gdipcontainer.c) 用整数像素和浮点像素、磅、英寸、文档单位、毫米六种方式给出源框，九种横纵缩放组合，各八组起点、裁剪和嵌套。直接画在横向 144、纵向 72 DPI 的位图上。另录 EMF+ Only 和 Dual，取出 HENHMETAFILE 后释放原对象再读，逐条 PlayRecord 和整图 DrawImage 分别画到原大或两倍的目标。每组都要求目标框的四色图案、框外和退栈后的绿块完全相符，另查行尾和首尾保护行。

| 每种位数 | 旧库错点 | 漏画 | 多画 | 新库错点 |
|---|---:|---:|---:|---:|
| 直接画 | 195858 | 54118 | 54118 | 0 |
| 枚举回放 | 574134 | 167572 | 167572 | 0 |
| 整页绘制 | 574134 | 167572 | 167572 | 0 |

漏画和多画只算透明与有色互换，错点还包括颜色不对。两种位数的默认输出改前、改后各自 cmp 一致。下面摘录旧库的一个整数像素例子和终卷汇总。

~~~text
kind=0 shape=0 v=1 mode=1 play=0 stack=2/3 diff=912 missing=288 extra=288
mode=0 cases=432 failed=420 wrong=195858 missing=54118 extra=54118
mode=1 cases=432 failed=420 wrong=574134 missing=167572 extra=167572
mode=2 cases=432 failed=420 wrong=574134 missing=167572 extra=167572
errors=0 guard=0 cuts=0 accepted=0
~~~

新版 --check 两种位数输出也相同。把状态载荷复制到另一块内存后再播放。每次先逐字节截短、加长四字节，带源框的还试错单位、零宽和逐项非数，再传正确记录并逐点核图。

~~~text
mode=0 cases=432 failed=0 wrong=0 missing=0 extra=0
mode=1 cases=432 failed=0 wrong=0 missing=0 extra=0
mode=2 cases=432 failed=0 wrong=0 missing=0 extra=0
errors=0 guard=0 cuts=54432 accepted=0
~~~

初卷只有一次 Save，异常记录各 53352 次。终卷加了跨两次 Save 恢复、父层裁剪和退栈前改裁剪，用原库和新库重跑，错点数不变。下列十六份旧题两种位数均退出 0。另为节省磁盘，沿用本轮空家逐题跑 gdipalpha 和 dcmem，按 small.sh 排序计重，两种位数各 23/29、71/71，符合 small.txt 下限。

## 留给沙盒外

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，这里仅验同进程。未测打印、真实文档、分配和写盘失败。未改容器内 ResetWorldTransform 或页面单位切换的语义。物理单位取整、跨层结束的录制方式和父层裁剪留给[真机题](questions-for-windows.md#self-b-064b236)。下面在有 night-tools、Wine 构建目录和 rt 的干净夜跑树根运行。

~~~bash
(
    set -eu
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US SMALL_JOBS=1
    export KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_PRINT_TEST=1
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/container.XXXXXXXX")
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
        "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/gdipcontainer.c -lgdiplus -lgdi32 -o "$work/$a.exe"
        run_case "$a" > "$work/$a.txt"
        run_case "$a" --check > "$work/$a.check"
        cat "$work/$a.check"
        for t in gdipembed gdipclip gdippoints gdiplabel gdipradial gdipdash gdiptexture gdiprecord gdipenum gdipgradient gdipstops gdipadjust gdiplock gdipformat gdipeffect gdipcaps; do
            "$a-w64-mingw32-gcc" -std=c11 -O1 -static "tools/nt-answers/$t.c" -lgdiplus -lgdi32 -luser32 -lole32 -luuid -lwindowscodecs -loleaut32 -lshlwapi -o "$work/$a-$t.exe"
            run_case "$a-$t" --check
        done
    done
    cmp "$work/x86_64.txt" "$work/i686.txt"
    cmp "$work/x86_64.check" "$work/i686.check"
    bash tools/nt-answers/small.sh "$work/keainie-base" "$KEAINIE_BASE_RT" "$work/small" gdipalpha.c dcmem.c
)
~~~
