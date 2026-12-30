# 菜单弹到屏幕边上（B187）

[真 Windows 2025 答卷](../../tools/nt-answers/window/windows-2025.tsv)的 Window/menutall_* 记录弹出的窗口与菜单项、屏幕边和工作区的相对位置。
[原题](../../tools/nt-answers/w_menutall.h)用窗口矩形量边，不靠字体宽度推算。
[TrackPopupMenuEx](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-trackpopupmenuex) 分别指定横、纵方向怎么对齐。
[多屏替身](multi.md#选屏菜单和落点)曾量到左屏和上屏里的菜单，这次单独查靠边和翻向。

| 入口 | 答卷 | 保留的差别 |
|---|---|---|
| 菜单栏 | fits、low_hold、taller、edge_taller_hold | 先在项下，后在项上。都放不下时才看鼠标，按着就试右边再试左边 |
| 子菜单 | sub_fits、sub_low、sub_side、sub_neither | 右边重叠 6，改向左重叠 3。首项或末项对齐时也要算边框 |
| 指定点 | pop_work_edge、pop_up、pop_neither、pop_neither_bottom、pop_corner | 看工作区。刚好够就不翻，放不下试把下边对着原来的点。太高时保住上边 |

[menuplace.rs](../../base/crates/nt/src/menuplace.rs) 让三处共用上下试摆、贴底和横向收回的计算。
菜单栏和子菜单共用左右试摆。指定点仍先按标志对齐，保留原来对远点的限制。没有改选屏、测量菜单项、滚动或窗口消息。

## 先跑新测试

在 072fdafdf 加三项测试。x86_64 调试版菜单栏和子菜单分别在原第 91、110 行报 `attempt to add with overflow`。
把 1024×768 的屏幕右下角移到两个 i32 最大值，菜单栏项目下方只剩 228，想放 229 高的菜单。
旧代码先加出下边，来不及试上方。子菜单右边只剩 100 时试 101 宽也一样。
现在候选边用 i64 计算，最后写 RECT 时才限在 LONG 范围。两例最终矩形都完全可表示。
这些是平移同一几何图形的算术测试，没有假定真 Windows 能把显示器摆到该处。

菜单栏六种、子菜单四种摆法各放到四个原点，另在负坐标工作区核对指定点的九种对齐和五个边界。
原五项和新三项在 x86_64、aarch64 都通过。两者都是 Rust 测试程序的架构。

## 普通坐标前后对照

临时程序用同一份 Rect，逐个比较旧、新三个函数返回的四条边。以 (0,0)、(-1024,-300)、(100,-768)、(-1920,120)
作屏幕原点。工作区从四边向内收 12、25、8、48。每屏取横向 13 点、纵向 17 点，含屏外及正好贴边的点。
相对原点，横坐标取 -5、0、3、12、100、728、890、924、925、990、1023、1024、1050，
纵坐标取 -50、0、1、3、25、186、360、520、615、626、627、700、720、750、767、768、780。
菜单项 34×20，父菜单从项左上往左 3、往上 25，右下往右 3、往下 25。菜单宽取 1、99、100、101、200、900、1024、1200，
高取 1、28、93、94、95、228、229、520、521、710、720、768、780。菜单栏分按住、松开，指定点遍历四个对齐位的 16 种组合。
两架构输出相同，包含冲突标志在内的前后比较只查回归，不代表 Windows 的答案。

~~~text
under=183872 beside=91936 at_point=1470976 equal=1746784
~~~

## 复测

沙盒外在有 rt、MinGW 和 timeout 的 Mac 测试树根用 bash 跑，给 target-cx 留出空间。
[补题](../../tools/nt-answers/menuedge.c)用一条分隔线让菜单高度有机会为奇数。
先看两种位数输出，再与[隔离 Windows 桌面的记录](questions-for-windows.md#self-a-024b187)对照。居中遇到工作区边缘和奇数高度的取整还没真机答案。

~~~bash
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_STAGE
mkdir -p "$CARGO_TARGET_DIR"
d=$(mktemp -d "$CARGO_TARGET_DIR/menuedge.XXXXXX")
export TMPDIR="$d" KEAINIE_HOME="$d/home"
mkdir "$KEAINIE_HOME"
trap 'rm -rf "${d:?}"' EXIT
for a in x86_64 aarch64; do
    (cd base && cargo test -j 3 --locked --target "$a-apple-darwin" -p base-nt --lib -- menuplace:: --test-threads=1)
done
(cd base && cargo build -j 3 --locked --release --target x86_64-apple-darwin -p base-host --lib --bin keainie-base)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/release"
out=$(find "$b/build" -name winemac.so | head -1)
test -n "$out"
cp "$b/keainie-base" "$b/libbase_host.dylib" "${out%/*}"/*.so "$d/"
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/menuedge.c -luser32 -o "$d/$a.exe"
    (cd "$KEAINIE_HOME" && timeout --foreground 30 "$d/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$d/$a.exe") > "$d/$a.raw"
    tr -d '\r' < "$d/$a.raw" > "$d/$a.txt"
    cat "$d/$a.txt"
done
diff -u "$d/x86_64.txt" "$d/i686.txt"
~~~
