# GDI+ 渐变画刷的角度和变换（B238）

微软 [LinearGradientBrush](https://learn.microsoft.com/windows/win32/api/gdiplusbrush/nl-gdiplusbrush-lineargradientbrush) 的 Rect、RectF 构造函数都接受角度和是否随矩形缩放。
RotateTransform 依 [MatrixOrder](https://learn.microsoft.com/windows/win32/api/gdiplusenums/ne-gdiplusenums-matrixorder) 在原矩阵前或后乘旋转。
[PathGradientBrush](https://learn.microsoft.com/windows/win32/api/gdiplusbrush/nl-gdiplusbrush-pathgradientbrush) 的 SetTransform 设置局部变换。
画刷到世界再到设备的顺序见微软 GDI+ 的 Types of Coordinate Systems 和 Using a Transformation Matrix。

桩表（用 `tools/wine-checks/stubs.py` 生成）里 GdipRotateLineTransform 只答 6。另有两条答成功的路画错了。
整数矩形角度入口固定调用可缩放的正对角线。路径渐变的矩阵能设、能复制、能读回，画的时候却没用。
[小题](../../tools/nt-answers/gdipgradient.c)把中心 (23,20) 平移 (20,10)，边界是 36×32 的矩形。
读 (43,30)，旧库答 ff4ca211，直接移动顶点和中心画出来是 ffff0022。新库两张图都答 ffff0022。

## [0760](../../base/wine-patches/0760-gdiplus-gradient.patch) 的做法

- brush.c 把整数矩形转成浮点矩形，保留角度、缩放选择和环绕方式。两个整数入口都先检查矩形指针。旋转交给同库的 GdipRotateMatrix。
- graphics.c 画路径渐变时，先把画刷矩阵乘到世界到设备的矩阵前面。中心、顶点、控制点都用这份矩阵，曲线在设备坐标里按原精度展平。
  只改路径副本。跳过零面积三角形，先裁扫描线和交点再转整数，避免大幅平移和拉伸后坐标超出 INT。非有限坐标在展平前拦下，具体错误码未核。
- 线性渐变从设备点倒推画刷中的位置。旧代码每个填充块取左上和相邻两点，浮点相减估计步长，块的位置会影响颜色。
  现在把设备到世界、世界到画刷两个逆变换合起来，用设备绝对坐标和矩阵第一列直接算位置，整画和分块用同一算式。没有新增锁和回调。

## 2026-12-29 离屏实测

从 f77e04d2d 的夜跑树开始，留出本地 Wine 已打补丁的两个源文件。旧版和新版分别用 make -j3 重编，换进 rt。
0760 对这两个文件零容差正反回放，逐字一致。两种位数改前、改后各自默认卷和 --check 卷均用 cmp 核对相同。以下每行是一个位数的结果。

~~~text
旧
edges cases=7 failed=7 matrices=0 pixels=0
angle cases=216 failed=200 matrices=200 pixels=665509
rotate cases=36 failed=18 matrices=16 pixels=25451
path cases=216 failed=96 matrices=0 pixels=128628
tiles cases=27 failed=20 matrices=0 pixels=791
total cases=502 failed=341 errors=18 guard=0
新
edges cases=7 failed=0 matrices=0 pixels=0
angle cases=216 failed=0 matrices=0 pixels=0
rotate cases=36 failed=0 matrices=0 pixels=0
path cases=216 failed=0 matrices=0 pixels=0
tiles cases=27 failed=0 matrices=0 pixels=0
total cases=502 failed=0 errors=0 guard=0
~~~

- angle 用三种矩形、九个角度、两种缩放选择和四种环绕方式。rotate 从带平移和错切的矩阵开始，对照独立旋转矩阵后再设置的画法，另核重置。两组核六个矩阵元素和 80×64 整图。旧库转 0 度也报错，故矩阵错 16 组、操作失败 18 组。
- path 的八种局部变换 × 三条路径 × 开关世界变换 × 开关裁剪共 96 组。矩形、四边四色和三次曲线各与手工变换中心及边界的图逐点比。另 96 组核复制后原件重置，再有 24 组核分块。tiles 用线性渐变比 27×19 分块和一次填满。
- edges 只核覆盖数和重置，未计入错点。横、纵、双向放大 2 的 29 次方，旧库总画 1152 点，新库分别 2560、2304、5120 点。另四次整张平移到画布外均无着色。guard 查首末保护行、行尾和裁剪框外。
- 两种位数另跑 gdipenum、gdiplock、gdipeffect、gdipformat、gdiphist 的 --check 通过。小题 gdipalpha 各 23，dcmem 各 71，wic 349 / 350，wic2 各 303。「小题 8 份，一样 1493 行，没有退步」。

以上是等价画法对照。未拿到[真机答案](questions-for-windows.md#self-b-052b238)，不能据此断定角度缩放、边界像素和色阶舍入逐点符合 Windows。
没有补路径渐变的焦点缩放、预设混色和伽马校正。极端坐标只试了直边，未验证极大曲线和实际窗口。沙盒拒绝跨进程放句柄，测的是同进程。

## 沙盒外复验

在带 night-tools、Wine 源码和 rt 的干净夜跑树根重打全部补丁，核对没有跨进程限制时的输出。

~~~bash
(
    set -eu
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US SMALL_JOBS=1
    export KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_PRINT_TEST=1
    mkdir -p "$CARGO_TARGET_DIR"
    test "$(du -sm "$CARGO_TARGET_DIR" | cut -f1)" -lt 1000
    work=$(mktemp -d "$CARGO_TARGET_DIR/gradient.XXXXXXXX")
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
        "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/gdipgradient.c -lgdiplus -lole32 -o "$work/$a-gradient.exe"
        run_case "$a-gradient" > "$work/$a.txt"
        run_case "$a-gradient" --check
        for t in gdipenum gdiplock gdipeffect gdipformat gdiphist; do
            "$a-w64-mingw32-gcc" -std=c11 -O1 -static "tools/nt-answers/$t.c" -lgdiplus -lgdi32 -lole32 -luuid -lwindowscodecs -loleaut32 -lshlwapi -o "$work/$a-$t.exe"
            run_case "$a-$t" --check
        done
    done
    cmp "$work/x86_64.txt" "$work/i686.txt"
    bash tools/nt-answers/small.sh "$work/keainie-base" "$KEAINIE_BASE_RT" "$work/small" gdipalpha.c wic.c wic2.c dcmem.c
)
~~~
