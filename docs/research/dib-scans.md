# GDI 直接贴扫描线（B196）

依据微软「SetDIBitsToDevice」「Clipping Regions」「BITMAPINFOHEADER」和
[Windows 2025 答卷](../../tools/nt-answers/window/windows-2025.tsv)的 Window/dib_to_device、al_setdev_rgb、clip_exclude。
程序可以一次只给几条扫描线。来源纵坐标从图下边往上数，扫描线编号按图的存储方向数。裁剪不改变来源的位置，标准 32 位图的最高字节也要一起贴。
沿用 ADR 0282、0289。

## 复查哪条路

[局部读 DIB](dib-rows.md)核对了读出的颜色。[缩窗时贴图](blt-shrink.md)核对了 BitBlt、StretchBlt 和 StretchDIBits。
SetDIBitsToDevice 也会取来源快照，写回时单独用 Surface::blt。窗口在取范围以后变小，画面装不下整块时它直接答 false，余下的点也没画。
[修改](../../base/crates/host/src/calls/paint/bitmap/stretch.rs)把写回改为 Surface::paste。先取得实际画布，裁掉右边、下边，再按原快照的宽度逐行贴。仍在 edit_clipped 里保护裁剪孔洞。

取范围时还发现两种算错的情形。原来把来源与目标的距离取负，遇到最小的 32 位整数会溢出。另一个是算来源上边时，图高减来源纵坐标先截到最大整数，再减请求高度，本来在图外的行就跑进图里了。
现在用 64 位算完再检查。来源和目标有效范围里的点都是非负的 32 位有符号整数，两点之差的绝对值超过 2147483647 就不可能相交。沿用原先无交集时的返回条数，极远坐标的返回值和最后错误留[真机题](questions-for-windows.md#self-b-018b196)。

## 复现和复测

在 822f31081 上先把读来源到写回的几行原样提成 draw_scans，配合[五项宿主测试](../../base/crates/host/src/calls/paint/bitmap/gdilife/dib_rows.rs)固定次序。x86_64 调试版改前、改后分别答：

~~~text
test result: FAILED. 0 passed; 5 failed; 0 ignored; 0 measured; 1177 filtered out; finished in 0.01s
test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 1177 filtered out; finished in 0.01s
~~~

- 前三项取 8×5 画布范围后，改变窗口和客户区，再读来源、写回。11×5 的图只给中间三行，从横坐标 3 起取 6 列贴到 (1,1)。改前缩到 5×5、8×3 和带孔洞的 5×4 都读回全零。修后两种行序各核七种画布和裁剪，包括没有缩、缩到只剩一条竖带可画和全在图外。
- 后两项走完整入口。2×2 图贴到 (1,1)，来源横坐标 −2147483647 时原先报 `attempt to negate with overflow`。来源纵坐标 −2147483647、请求高度 2147483647 时原先误写四个 0xc0112233。另测纵坐标 2147483647。修后三组都未改画布。
- 两架构各过宿主位图 48 项、NT 的 dib、gdi、paint、stretch 共 43 项。未跑宿主文字和两项计时。
- [离屏题](../../tools/nt-answers/dibscans.c)经 rt 里的 GDI 入口画到内存 DC。正反行序各 15 种连续行、七种横坐标、挖洞和不挖洞。每组查返回值和全部 40 个像素，颜色按整图坐标计算。64 位、32 位各 16800 点，输出相同。

~~~text
rows total=420 bad=0
far x=-2147483647 y=0 height=2 ret=2 error=4660 changed=0
far x=0 y=2147483647 height=2 ret=2 error=4660 changed=0
far x=0 y=-2147483647 height=2147483647 ret=0 error=4660 changed=0
~~~

旧卷复用[局部读 DIB 的 22 行](dib-rows.md)。64 位 22/22，32 位 19/22。后者三行 dm_bitfields 的 object 为 84，按结构大小单列后 22/22。两者均对同一份 64 位真机答案，缺独立的 32 位卷。
旧题未调用的 w_more.h:629 有 LONG 截断警告。沙盒拒绝跨进程放句柄，未测真实拖动、子窗同时移动和跨进程绘制。

## 沙盒外复测

在带 rt、两种 MinGW 和 timeout 的仓库根跑，先留至少 400 MiB 编译和建测试盘。末项在临时目录把 xdraw 的一次 BitBlt 换成同位置的 SetDIBitsToDevice，核对另一进程看见的首尾点和右邻点。这里只编过这项，尚未运行。

~~~bash
set -eu
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
test "$(du -sm "$CARGO_TARGET_DIR" | cut -f1)" -le 1648
work=$(mktemp -d "$CARGO_TARGET_DIR/scans.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work"
mkdir "$KEAINIE_HOME"
(
    cd base
    cargo test --offline -j 3 --target x86_64-apple-darwin -p base-host --lib gdilife::dib_rows::scan -- --test-threads=1
    cargo clean -p base-host --target x86_64-apple-darwin
    cargo build --offline -j 3 --target x86_64-apple-darwin -p base-host --lib --bin keainie-base
)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
so=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$so"
ln "$b/keainie-base" "$b/libbase_host.dylib" "${so%/*}"/*.so "$work/"
(cd base && cargo clean -p base-host --target x86_64-apple-darwin)
sed 's/ok = BitBlt(dc, 50, 40, 20, 10, mem, 0, 0, SRCCOPY);/ok = SetDIBitsToDevice(dc, 50, 40, 20, 10, 0, 0, 0, 10, bits, \&bi, DIB_RGB_COLORS) == 10;/' tools/nt-answers/chromium/xdraw.c > "$work/remote.c"
grep -q 'ok = SetDIBitsToDevice' "$work/remote.c"
for arch in x86_64 i686; do
    "$arch-w64-mingw32-gcc" -std=c11 -O2 -Wall -Wextra -Werror -static tools/nt-answers/dibscans.c -o "$work/scans.exe" -lgdi32
    "$arch-w64-mingw32-gcc" -O2 -static "$work/remote.c" -o "$work/remote.exe" -lgdi32 -luser32
    (
        cd "$work"
        dll="$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll"
        timeout --foreground 55 ./keainie-base --ntdll-start "$dll" "$work/scans.exe"
        timeout --foreground 55 ./keainie-base --ntdll-start "$dll" "$work/remote.exe" > "$work/remote.txt"
        grep '^XG/blt.*1 .*his=302010,f72010,030201' "$work/remote.txt"
    )
done
~~~
