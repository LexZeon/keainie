# GDI+ 图像属性何时继承默认调色（B238）

微软 [ImageAttributes::Reset](https://learn.microsoft.com/windows/win32/api/gdiplusimageattributes/nf-gdiplusimageattributes-imageattributes-reset)
把位图、画刷、画笔、文字分成四类。没单独设置的类别用默认值，单独设置任一项后，整套默认值都不再生效。
[ClearColorMatrix](https://learn.microsoft.com/windows/win32/api/gdiplusimageattributes/nf-gdiplusimageattributes-imageattributes-clearcolormatrix)
只清本类的矩阵。即使它是最后一项，也要等 Reset 才恢复继承。

## 默认映射把位图改了两次

[题](../../tools/nt-answers/gdipadjust.c)把默认映射设为 ff204080 → ff991133。位图另设矩阵，把蓝、红、绿依次放进红、绿、蓝。
旧版先映射再换通道，位图第一色变成 ff339911。画笔没设过，仍应只映射。下面取默认卷每行的第一色。

| 操作 | 改前 | 改后 |
| --- | --- | --- |
| bitmap 单设位图矩阵 | ff339911 | ff802040 |
| pen 读画笔 | ff991133 | ff991133 |
| clear 清位图矩阵 | ff991133 | ff204080 |
| reset 复位位图 | ff991133 | ff991133 |
| identity 指定位图单位矩阵 | 返回 6 | 返回 0，ff204080 |

## [0763](../../base/wine-patches/0763-gdiplus-adjust.patch) 的做法

- GpImageAttributes 逐类记下是否已单独设置。颜色键、颜色映射、矩阵和伽马成功启用才记。清单项保留记号，Reset 同时清除设置和记号。复制属性时随结构复制，映射表仍单独复制。
- [SetToIdentity](https://learn.microsoft.com/windows/win32/api/gdiplusimageattributes/nf-gdiplusimageattributes-imageattributes-settoidentity) 用本类的单位矩阵，绘制时跳过矩阵运算，保留同类其他设置。
  [SetNoOp](https://learn.microsoft.com/windows/win32/api/gdiplusimageattributes/nf-gdiplusimageattributes-imageattributes-setnoop) 临时暂停调色，解除后原有调整还在。
- apply_image_attributes 在入口一次选定类别，调色板、预乘色锁图前的格式选择、实际调色走同一判断。未增加分配、锁或回调。未改变同一类别内的运算次序。
- [SetThreshold](https://learn.microsoft.com/windows/win32/api/gdiplusimageattributes/nf-gdiplusimageattributes-imageattributes-setthreshold) 的示例只给出大于和小于阈值的分量。等号、透明度和多项混用次序放进[真机卷](questions-for-windows.md#self-b-055b238)，仍未接阈值。未改初次就清单项的行为。

## 2026-12-29 离屏实测

从 6ceac92a9 的夜跑树开始。保留已打前序补丁的三个文件，0763 用 patch -F 0 正向、反向再正向重放，每次逐字比对。改前改后分别 make -j3 编两种 gdiplus.dll 换入 rt，默认卷和 --check 各用 cmp 比过两种位数。下表每个位数各一份。

| --check | 检查次数 | 改前失败 | 改前实际比较点次 | 改前错点 | 改后实际比较点次 | 改后错点 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 四类调色板 | 4056 | 1824 | 516528 | 84896 | 620568 | 0 |
| 32 位 ARGB 绘制 | 1014 | 456 | 129132 | 20470 | 155142 | 0 |
| 32 位预乘绘制 | 1014 | 456 | 129132 | 20730 | 155142 | 0 |
| 32 位 RGB 绘制 | 1014 | 456 | 129132 | 21200 | 155142 | 0 |

~~~text
改前 total cases=7098 failed=3192 errors=1190 guard=0
改后 total cases=7098 failed=0 errors=0 guard=0
~~~

每次检查 17×9 点，含灰度、透明、半透明。设置失败的检查计入 failed 和 errors，不计比较点次。同一次设置可能用于四次检查。
先试单项，核对几个已知结果，再把每种单项的输出当参照，交叉变换默认和本类设置的先后、暂停、清除、复位、复制后释放原件。另验多项逐一清空再复制。
核对源图和行尾、绘制区域外、色表长度和表尾。只比较类别选择，没独立验证每个调色公式或舍入。

两种位数各跑 gdipeffect、gdipformat、gdiplock、gdipstops、gdipgradient、gdipenum、gdiphist 的 --check，退出码均为 0。
同一测试家直接跑 gdipalpha 和 dcmem，计重复非空行，分别仍对 23/29、71/71。沙盒报跨进程放句柄 Operation not permitted，只验同进程。未测真 Windows、真实窗口或并发修改。

## 沙盒外复验

在带 night-tools、Wine 构建目录和 rt 的干净夜跑树根重打全套补丁，核对没有跨进程限制时的结果。真 Windows 另跑上面的默认卷。

~~~bash
(
    set -eu
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US SMALL_JOBS=1
    export KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_PRINT_TEST=1
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/adjust.XXXXXXXX")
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
        "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/gdipadjust.c -lgdiplus -lole32 -o "$work/$a-adjust.exe"
        run_case "$a-adjust" > "$work/$a.txt"
        run_case "$a-adjust" --check > "$work/$a.check"
        cat "$work/$a.check"
        for t in gdipgradient gdipenum gdiplock gdipeffect gdipformat gdiphist gdipstops; do
            "$a-w64-mingw32-gcc" -std=c11 -O1 -static "tools/nt-answers/$t.c" -lgdiplus -lgdi32 -luser32 -lole32 -luuid -lwindowscodecs -loleaut32 -lshlwapi -o "$work/$a-$t.exe"
            run_case "$a-$t" --check
        done
    done
    cmp "$work/x86_64.txt" "$work/i686.txt"
    cmp "$work/x86_64.check" "$work/i686.check"
    bash tools/nt-answers/small.sh "$work/keainie-base" "$KEAINIE_BASE_RT" "$work/small" gdipalpha.c dcmem.c
)
~~~
