# GetDCEx 交来的区域（B139⑧）

微软 [GetDCEx](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getdcex) 说明，
DCX_INTERSECTRGN 把能画的地方限制在给定区域里，DCX_EXCLUDERGN 从能画的地方扣掉它。
调用成功后区域归系统。[WM_NCPAINT](https://learn.microsoft.com/windows/win32/gdi/wm-ncpaint)
给了把 wParam 交给 GetDCEx 画边框的例子。

[真机原题](../../tools/nt-answers/chromium/xdraw.c)把窗口放在屏幕 (100,100)，客户区有 200×120，
传 (0,0) 到 (7,9) 的矩形取交集。若按客户区坐标，(5,5) 应在里面。
[64 位](../../tools/nt-answers/chromium/xdraw.windows-2025.txt)和[32 位](../../tools/nt-answers/small32/xdraw.windows-2025.txt)
都答空，GetPixel 取不到颜色。

~~~text
XG/dcx_region	dc=1 e0 mine=1 box=1 0,0,0,0 origin=0,0 first=ffffffff
~~~

## 系统裁剪和区域寿命

[GetDCEx 入口](../../base/crates/host/src/calls/paint.rs)原来没读第二个参数。现在先查窗口、领 DC，
成功后才接管带上述一种标志的区域。没有这两种标志仍忽略区域。Window/show_detail 里的 1 表示整个边框，按原来处理。
[裁剪](../../base/crates/host/src/calls/paint/clip.rs)把区域保存在系统这边，按屏幕坐标取交集或差集，
再照常处理窗口形状和父子遮挡。保留所有矩形，包含空区域和中间的孔。即使只给一个矩形，画图和读点也要走裁剪。
[GetRandomRgn](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-getrandomrgn) 的 SYSRGN 取到这份结果。
程序自己的裁剪另存，清掉它或恢复 SaveDC 都不会放开系统限制。

- 程序交来的普通区域按完整句柄从对象表取走形状。归还 DC 时，和它的其他裁剪一起释放。
- [发 WM_NCPAINT](../../base/crates/host/src/calls/paint/redraw.rs) 的一方已经约定返回时收回临时句柄。
  第一版提前还了这格。底座 GDI 表里代数从 1 到 255，回调里建删区域后，最后一只可能正好和原来的同号。
  消息返回时就会再删一次。现在标明哪只由发消息的一方持有，给 DC 留一份形状，原格保留到回调返回。
  发消息时没有拿着表锁。即使 DC 用得更久，它的裁剪也还在。

## 单屏无头实测

起点 978571b87。旧版宿主补三项单测，三项都失败。窗外区域答整个客户区，带孔区域答整窗，扣除空区域后对象仍在。
改后加一项边框回调先还区域、同格重用的测试，四项通过。

[同进程题](../../tools/nt-answers/dcxregion.c)先照原卷问窗外区域，再在顶层客户区、子窗客户区、子窗整窗上各做七组。
每处一组不带区域标志，另用矩形、带孔矩形、空区域各取交集和差集。先存 DC，另加裁剪，恢复，再清掉程序裁剪。
在 16×12 的黑底上整块刷白。逐点比 PtVisible、SYSRGN 和另一只普通 DC 读到的实际颜色。
三者有一个和题中几何计算不同就算一个错点。**这是按几何定义自查，新增题尚未在真 Windows 上跑。**

两个位数结果相同。21 组共 4032 点，旧版 15 组共 1728 点不合，修后为零。下为旧版、修后各两行。
最后两行是回调中另建区域，先列第一次修复，再列保留临时句柄后的结果。

~~~text
DCX/outside	dc=1 box=2 0,0,200,120 first=00ffffff
DCX/top_80_1	box=2 0,0,200,120 app=0 restore=1 want=84 visible=192 sys=192 white=192 bad=108
DCX/outside	dc=1 box=1 0,0,0,0 first=ffffffff
DCX/top_80_1	box=3 1,2,13,10 app=0 restore=1 want=84 visible=84 sys=84 white=84 bad=0
DCX/end	frame=1 kept=0
DCX/end	frame=1 kept=1
~~~

窗口向右平移 30 点，当前系统区域仍按原屏幕坐标算，原客户区上的点随窗移走。没有另定移动、缩放时的规则，
[待核对](questions-for-windows.md#self-a-047b139)。区域句柄为零、无效或两个区域标志同时给的情况沿用原处理。
带特殊标志的 GetDCEx 仍另领一只 DC，未改变 CS_OWNDC、CS_CLASSDC 的共享规则。

## 相邻题与复跑

- 同进程 13 份合计 2298 行达到原底。按题逐行和真机卷取相同的行，每行最多计一次。
  movepaint 562，updateclip 12，repaint 434，mixpaint 150，ncclip 269，scrollsmall 317，
  edit/caret 52，edit/rings 57，taskpaint 各 60，另三份见下。
- reshape 首次整卷 55 秒只取到 40 行。最终重跑把 main 里的前五种形状按 2、2、1 分开，
  后面的十种动作每两种一段，两条先取消息的放在第一段，Order 放在最后。八段共 186 行，对上 183。
- 目录内的 rt 缺已有的 [0596](../../base/wine-patches/0596-gdi32-deleted-type.patch)。dcmem 两份各 65/71，
  六行都差在删掉对象后查类型。临时只补这一份重编 gdi32，复跑各 71/71，新题两份输出均不变。
  源文件、两种位数的目标文件、库和 rt 共七个文件已还原，逐个 cmp 相同。
- 沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。
  只跑同进程。跨进程 xdraw、实屏留给外面验，原卷下限未动。

在带 night-tools、Wine 缓存和 rt 的一次性 Mac 验收副本根目录复跑。脚本会把重编的 gdi32 换入该副本。
最后两份 xdraw 在沙盒外跑，除过原底外还要看 dcx_region 那一行。Windows 的命令见问题页。

~~~bash
set -eo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx" CARGO_BUILD_JOBS=3
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_PASTEBOARD
mkdir -p "$CARGO_TARGET_DIR"
d=$(mktemp -d "$CARGO_TARGET_DIR/dcx.XXXXXXXX")
export TMPDIR="$d" KEAINIE_HOME="$d/home"
mkdir "$KEAINIE_HOME"
trap 'rm -rf "${d:?}"' EXIT
bash night-tools/dll.sh gdi32
(cd base && cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host --lib --bin keainie-base)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
out=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$out"
cp "$b/keainie-base" "$b/libbase_host.dylib" "${out%/*}"/*.so "$d/"
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/dcxregion.c -lgdi32 -luser32 -o "$d/$a.exe"
    (cd "$KEAINIE_HOME" && timeout --foreground 55 "$d/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$d/$a.exe") |
        tr -d '\r' > "$d/$a.txt"
    test "$(grep -c 'bad=0$' "$d/$a.txt")" -eq 21
    grep 'box=1 0,0,0,0 first=ffffffff' "$d/$a.txt"
    grep '^DCX/frame.*same=1$' "$d/$a.txt"
    grep '^DCX/end.*frame=1 kept=1$' "$d/$a.txt"
done
cmp "$d/x86_64.txt" "$d/i686.txt"
SMALL_JOBS=1 SMALL_COUNT=1 SMALL_STRICT=1 bash tools/nt-answers/small.sh "$d/keainie-base" "$PWD/rt" "$d/check" dcmem.c ncclip.c updateclip.c chromium/xdraw.c |
    awk -F '\t' '{print} NF==3 {n++; if ($2 !~ /^[0-9]+$/ || $2+0 < $3+0) bad++} END {exit (n != 6 || bad != 0)}'
for f in "$d"/check/run.*/chromium-xdraw*.txt; do grep '^XG/dcx_region.*box=1 0,0,0,0 origin=0,0 first=ffffffff$' "$f"; done
~~~

## Rust 验收

根和底座分别跑 `cargo fmt --all --check`。底座按 x86_64-apple-darwin、aarch64-apple-darwin 串行跑
`cargo clippy --locked -j 3 --all-targets --target <目标> -- -D warnings`，均过。
同样指定目标、锁文件和三路编译，单线程跑测试。两个架构各过以下各组。

- base-nt 的 window、paint、shape、region、xform、gdi、scroll、scroll_area、menu 共 175 项。
- base-host 的 calls 下 paint、dpi、scroll、edit、abroad、relate、family、menu、cursor 及 gdi 共 134 项。
  以上两组共略过三项默认忽略的手动计时。
- base-host 的 gdi、window_calls 两个集成测试分别 9、6 项。另在 x86_64 跑 windows 组，
  略过 stage_*、idle_window 和 placement_cost，59 项通过。
