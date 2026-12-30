# B187　窗口过程改位置后按哪块屏换算

带 SWP_NOSIZE 挪窗时，窗口过程写回的宽高不再影响选屏。两种位数、三种布局里，五种回调走法和直接移动相比，矩形或 DPI 不同的从 18 次降到 0 次，共比 30 次。

## 依据和改动

微软 [SetWindowPos](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-setwindowpos) 规定 SWP_NOSIZE 忽略 cx 和 cy。
[WM_WINDOWPOSCHANGING](https://learn.microsoft.com/windows/win32/winmsg/wm-windowposchanging) 允许窗口过程改写 WINDOWPOS。
真 Windows 2025 的 [Window/layout_defer_no_size](../../tools/nt-answers/window/windows-2025.tsv) 里，0046 带 99×99，0047 仍是 44×54。
所以不能为了选屏把交给程序的宽高也改了。

[ADR 0339](../adr/0339-per-monitor-dpi.md) 按整窗交集选屏。以前调用入口、发消息和从窗口过程回来各算一次矩形，
最后一次直接读返回的宽高。程序把它们填成零，整窗就按左上角一个点选屏了。两屏倍数不同时，换算出来的位置会变。
现在[三处共用选屏矩形](../../base/crates/host/src/calls/dpi.rs)，直接挪和回调改位置也共用从桌面换回窗口坐标的一步。
[回来时](../../base/crates/host/src/calls.rs)先还原原窗口句柄，坐标没改仍保留内部原值，避免往返取整。
改了位置则重读这扇窗口的尺寸和倍数，回调里又调过 SetWindowPos 也能用上新尺寸。只在读窗口时持锁。

## 同进程复测

在 d1c418420 和改后版本用同一份 rt、同一份[题](../../tools/nt-answers/multi.c)。Apple 芯片 Mac，单项串行，无头替身，不计时。
每次在主屏新建隐藏弹窗，目标在接缝左边 60 像素、共同顶边下方 40 像素。以直接挪动宽 180 高 120 的窗口（0）为对照。
其余让窗口过程改到同一点。1 和 2 都带 SWP_NOSIZE，分别写零和原尺寸。3 在回调里才加标志。
4 从宽 60 起步，在回调里另调一次改宽到 180。5 从宽 60 起步，在回调里撤掉标志并写 180×120。
替身要求每组五次的 GetWindowRect 和 GetDpiForWindow 都与本组对照相同，原题也要零失败。

两种位数结果相同。改前 1、3、4 相同，2、5 跟对照相同。改后六种走法都跟对照相同。表内为 DPI 和四条边。

| 布局 | 改前 1、3、4 | 对照及改后全部 |
| --- | --- | --- |
| 主一右二 | 192　940,40,1030,100 | 192　940,40,1120,160 |
| 主二右一 | 96　1970,20,2150,140 | 192　1880,80,2060,200 |
| 主二左一上二 | 96　-120,280,240,520 | 192　-60,240,120,360 |

主二右一组的请求是 (1940,40)，直接挪也落在 (1880,80)。本轮只消除被忽略的尺寸造成的分歧。
精确落点、跨屏 DPI 和重入时序留给[真机题](questions-for-windows.md#self-a-011b187)。未验跨进程、实屏和显卡。
沙盒提示「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。

去掉新增的 pos、失败和汇总行，改前后多屏输出逐行相同。另在单屏独立调用 [probe_layout](../../tools/nt-answers/w_layout.h)，
两种位数改前后各 28 行完全相同，均对上 Windows 2025 的 24 行。其余 layout_parent、layout_parent_desktop、
layout_parent_popup、layout_parent_moved 仍差重算边框标志、激活或取图标等消息。

在有 rt 的仓库根复跑替身。脚本逐组新建测试家，用完清掉。

~~~bash
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
mkdir -p "$CARGO_TARGET_DIR/tmp"
export TMPDIR="$CARGO_TARGET_DIR/tmp"
(cd base && cargo build --locked -j 3 -p base-host --target x86_64-apple-darwin) && python3 -I -B tools/dpi-probe/multi.py
~~~
