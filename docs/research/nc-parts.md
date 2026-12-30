# 窗口激活和滑块移动时，非客户区画到哪里（B221）

[真 Windows 2025 的答案](../../tools/nt-answers/ncclip/windows-2025.tsv)中，Clip 的最后三个数是给定区域内、区域外的非客户区和客户区各改了多少个像素。
[原题](../../tools/nt-answers/ncclip.c)每次先把整个窗口涂成同一种颜色，再单独调 DefWindowProcW 或 SetScrollInfo。
这里看 180×140 的普通窗口。对照 7518a2b1f 和改后的同一份 x86_64 题，下面八行的后两个数都是 0。

| Clip/ | 原来 | 现在，与真机相同 |
|---|---:|---:|
| border_activate | 636 | 0 |
| dlg_activate | 1884 | 0 |
| edge_activate | 1264 | 0 |
| bars_activate | 0 | 5151 |
| borderbar_activate | 636 | 2982 |
| menu_activate | 636 | 3560 |
| bars_bar | 5151 | 1513 |
| borderbar_bar | 2346 | 1768 |

## 画哪一块

- [激活](../../base/crates/host/src/calls/paint/frame.rs)以前只画窗口外框。现在保留单独的细边、对话框边和客户区凹边，继续画标题栏和粗框。两条滚动条连交角共占 180×140 − 163×123。带细边和竖条的还要画细边。菜单那组只有 178×20 的菜单栏，不包括外框。
- 微软公开文档 [WM_NCACTIVATE](https://learn.microsoft.com/windows/win32/winmsg/wm-ncactivate) 指定 lParam 为 −1 时不重画。入口同时认 64 位的全 1 和 Wine 的 wow64win 传来的零扩展值。更新活动标记后放开窗口表的锁，再画和问图标。
- [设置滚动位置](../../base/crates/host/src/calls/scroll.rs)时，原题从 40 调到 70，范围和页长不变。123 和 138 两种长度分别只改 17×89 和 17×104 个像素。沿用滚动条布局扣去两端按钮，把槽与本窗口非客户区求交。横竖共用这条规则，横条的独立计数仍等真机。范围、页长、禁用状态变化和位置没变的处理都保留。
- 自绘菜单激活时是否要再问程序、有无重复激活时的重画，现有卷没说，保留原处理。[补题](questions-for-windows.md#self-a-030b221)把消息次数和像素分开。没有放宽自绘客户区的保护。其余 50 行还涉及客户区铺满窗口、标题栏圆角和 WM_NCPAINT 区域。

## 回归

[窗口入口测试](../../base/crates/host/tests/windows.rs)先在旧树失败。左边框原本该保持黑色，移动竖条时右下角也不该改。两项修后通过，再验带 −1 的取消激活和重新激活。

~~~text
assertion `left == right` failed: 样式 800000
  left: [true, false, false, false, false]
 right: [false, false, false, false, false]
条 1 越界到 170,130
~~~

单屏无头，按原题名逐行比较，319 行中仅上表八行变化。第一次改后输出如下，末列是原下限。

~~~text
captionmore.c	15	15
captionmore.c	15	15
chromium/sysmenu.c	33	33
chromium/sysmenu.c	33	33
ncclip.c	269	261
scrollpage.c	59	59
scrollsmall.c	317	317
~~~

把下限调到 269 后再跑下列 10 题，13 个跑法全部达到各自下限，合计 2190 行。两次改后 ncclip 按题名比，319 行都相同。末轮另几份摘录如下。

~~~text
mixpaint.c	150	150
movepaint.c	562	562
ncclip.c	269	269
repaint.c	434	434
reshape.c	183	183
taskpaint.c	60	60
taskpaint.c	60	60
~~~

沙盒拒绝跨进程放句柄。直接跑补题和另编两种位数原题的组合命令在执行前被自动审批拒绝，补题只编译。真机收卷见上面的补问。
在有 rt 和 night-tools 的干净 Mac 验收副本根，下面先跑登记的原卷，再用两种位数并排核对。最后两次比较是底座自比。

~~~bash
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 SMALL_JOBS=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/ncparts.XXXXXX")
export KEAINIE_HOME="$work" TMPDIR="$work"
trap 'rm -rf "${work:?}"' EXIT
bash night-tools/small.sh ncclip.c scrollsmall.c scrollpage.c captionmore.c chromium/sysmenu.c movepaint.c repaint.c mixpaint.c reshape.c taskpaint.c
for q in ncclip ncparts; do
    for a in x86_64 i686; do
        home=$(mktemp -d "$work/home.XXXXXX")
        "$a-w64-mingw32-gcc" -O1 -static "tools/nt-answers/$q.c" -luser32 -lgdi32 -o "$work/$q-$a.exe"
        (cd "$home" && KEAINIE_HOME="$home" "$CARGO_TARGET_DIR/bin/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/$q-$a.exe") > "$work/$q-$a.out"
        rm -rf "${home:?}"
    done
    cmp "$work/$q-x86_64.out" "$work/$q-i686.out"
done
cat "$work/ncparts-x86_64.out"
~~~
