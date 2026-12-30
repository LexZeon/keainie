# 光标、插入符、窗口图标和提示气泡（B186）

依据 [Windows 2025 窗口卷](../../tools/nt-answers/window/windows-2025.tsv)、[Windows 2022 卷](../../tools/nt-answers/window/windows-2022.tsv)和 [ADR 0287](../adr/0287-cursor-and-icon.md)。
2026-12-28 在 dcecf446 上先编 base-host，再跑旧卷和[补题](../../tools/nt-answers/cursoredges.c)。以下都不开 Mac 窗口。
BACKLOG 原来没有单列这四项。B161 的混合屏和 B139① 的编辑框与这里相邻，B180 的拖动计时不等于提示延时。
B137③ 的灰图标未定位到窗口标题栏，B145② 说的是程序坞，均未当成本轮修好。

## 已有真机答案

只取 [w_cursor.h](../../tools/nt-answers/w_cursor.h) 的同进程部分和 [w_defproc.h](../../tools/nt-answers/w_defproc.h) 的 df_icons。
共 77 行，其中 cursor_set、cursor_set_thread 在合过的表里没有同名行，单列。其余 75 行按键和值完整比较，没有扣掉结构大小差异。

| 程序 | 改前 | 改后 | 原来对、后来错 |
|---|---:|---:|---:|
| 64 位 | 40/75 | 75/75 | 0 |
| 32 位，参照同一份 64 位卷 | 39/75 | 74/75 | 0 |

32 位剩一行。CURSORINFO 的 cbSize 本来就是 20，64 位是 24。补丁 0521 在 wow64win 放宽指针前检查调用者给的大小。旧的会把零和过大的值都当成正确的。

```text
Window/cursor_info	ok=1 size=20 same_pos=1 zero=0/87 bigger=0/87
Window/cursor_show	mouse=1 --1 --2 +-1 +0 +1 -0 --1 +0
Window/cursor_show_thread	hide=-1 show=0 left=-1 main_show=1
Window/cursor_set	first_prev=wait get=cross info=cross null_prev=cross get=0 info=0 bad_prev=0 err=1402 get=0 back_prev=0 get=arrow
Window/cursor_set_thread	seen=wait info=wait before=wait main_get=cross main_info=cross
Window/cursor_clip	 start=screen set:1 got=10,20,110,220 0,0>10,20 500,500>109,219 50,60>50,60 110,220>109,219 109,219>109,219
Window/defproc_icon_from_big	small=0 small2=1 same=0
```

- SetCursor、ShowCursor 各线程分开，坏句柄不替换。ClipCursor 右下不含、空矩形、反向、同进程换前台和最小化沿用原实现。补了减一到整数下界的单测和计数的溢出保护。跨进程两行没跑。
- 微软「LoadImageW」「GetIconInfo」和 cursor_sys_*、cursor_shape_*。补丁 0520 把系统号与显式给模块的资源分开，系统光标按号共享。18 个号中 16 个有图，SIZE、ICON 没有。13 种位图按热点、单色或彩色类型自画，其余沿用 Wine。旧卷只比元数据，不比每个点。Mac 自带有的仍优先用 NSCursor。
- 微软「WM_SETICON」「WM_GETICON」「CopyImage」。只设大图时 SMALL 仍空，SMALL2 是另一张图。回调 user32 缩图时放开窗口锁。撤换大图、销毁窗口时收回副本。设过小图就用小图。标题栏没有窗口图时沿用类小图、类大图。WNDCLASSEXW 说明小图缺省时会找资源，没有说明 GetClassLongPtr 读回的句柄。没有推断 GCLP_HICONSM 返回值。
- 另跑 edit/caret.c，64、32 位各对上 40/56，达到 small.txt 原下限 40。其余 16 行仍不同。没有提高下限。

## 无头补题和单测

这些数字是底座的结果，不能当真 Windows 答案。每次新建自己的 KEAINIE_HOME，跑完删除。

- 微软「CreateCaret」「SetCaretPos」「GetCaretPos」。按所属窗口的逻辑坐标读写，不再依据事件钩子或调用线程换算。两倍窗口切到不感知线程设 17,23，前后两次读从 34,46、34,46 变成 17,23、17,23。
- 「GetCaretBlinkTime」「SetCaretBlinkTime」。停闪时亮着的保持，灭着的由所属队列补画。恢复有限间隔时重新排期。只对本进程有效。第一次单测停闪还翻了一次，已修。下列两行分别为 64、32 位首次显示、变白、移动后原位置、新位置、再变白和隐藏后的颜色，时间是采样毫秒。
- 「DrawIconEx」按步选 ANI 图。借来的 user32 把时长以 1/60 秒交给底座。原先同帧第 3 步得 5，单测给的是 11，改成逐步记时。主线程照经过的时间找帧，复用同图的 NSCursor。额外帧像素预算 16 MiB，超出退回第一帧。单测核了步界和跨周期，C 题核了三步的颜色。没有看过 Mac 上的实际播放。
- 两倍屏 16 个系统光标都宽 64，I 形热点 16,18；96 DPI 这一项是 8,9。两倍屏的窗口大图 64、后备 32，显式设 16 的小图仍是 16。

```text
Caret/blink	530 0/000000 547/ffffff moved=797/ffffff 797/000000 1312/ffffff hidden=ffffff
Caret/blink	530 0/000000 546/ffffff moved=796/ffffff 796/000000 1328/ffffff hidden=ffffff
Ani/draw	1 1/0000ff 1/ff0000 1/0000ff
Cursor/32513	64 hot=16,18 color=0 other=64 same=1
Icons/big	class=64,16 same=0 info=16 win=64,0,32 alt=other stable=1
```

补丁 0522 按「TTM_SETDELAYTIME」保留低字的符号。初次、重显、消失三项先单设为 103、101、102 后分别给 -1，原来全是 65535，现为 500、100、5000。自动给 250 时仍为 250、50、2500。
按「TTM_TRACKPOSITION」「MonitorFromPoint」「GetMonitorInfoW」保留负坐标，从定位点、工具矩形或鼠标选工作区。
模拟 1,2 排列，主屏右下的两种提示原来都在副屏。改后 1,2 和 2,1 两种排列、两种位数、两种样式、每屏两个点，32/32 都在目标屏。未测负原点真屏，也没有据此确定 Windows 离边几像素。

```text
Tip/screen	0,0 995,795 -> 998,776,1038,797 same=0
Tip/screen	0,0 995,795 -> 954,775,999,796 same=1
```

## 重跑

初编 16.99 秒。按序打补丁后，night-tools/dll.sh 对 wow64win 会多要一个不存在的 i386 目标。
本次继续用已打好补丁的 wine/build 跑 make -j3，user32 和 comctl32 各两种，wow64win 只编 x86_64，按脚本去调试信息后换入 rt。
下列命令在已配好同版底座和 DLL 的夜班克隆根目录运行，bin 沿用 night-tools/small.sh 摆好的文件。不要拿旧 user32 和新底座混测。

```bash
set -eu
root=$PWD
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$root/rt"
unset KEAINIE_BASE_HOME
d=$(mktemp -d "$root/target-cx/cursor.XXXXXX")
export TMPDIR=$d
{
  printf '%s\n' '#include <windows.h>' '#include <stdio.h>' '#include <stdlib.h>' 'static HWND df_top;'
  sed '/^    cu_child_run(/d' tools/nt-answers/w_cursor.h
  sed -n '/^static void df_icons(void)/,/^}/p' tools/nt-answers/w_defproc.h
  echo 'int main(void){probe_cursor();df_top=CreateWindowW(L"kcur",L"x",WS_POPUP,0,0,64,64,0,0,GetModuleHandleW(NULL),0);df_icons();DestroyWindow(df_top);return 0;}'
} >"$d/old.c"
run_cursor_probe() (
  export KEAINIE_HOME=$(mktemp -d "$d/home.XXXXXX")
  cd "$KEAINIE_HOME"
  "$root/target-cx/bin/keainie-base" --ntdll-start "$root/rt/lib/wine/x86_64-windows/ntdll.dll" "$@"
  cd "$d"
  rm -rf "${KEAINIE_HOME:?}"
)
for a in x86_64 i686; do
  "$a-w64-mingw32-gcc" -O1 -static "$d/old.c" -o "$d/old.exe" -lgdi32 -lcomctl32 -limm32 -luser32
  run_cursor_probe "$d/old.exe" >"$d/$a.raw"
  tr -d '\r' <"$d/$a.raw" >"$d/$a.txt"
  awk -F '\t' 'NR==FNR{a[$1]=$2;next} ($1 in a){n++;ok+=($2==a[$1])}END{print ok,n}' tools/nt-answers/window/windows-2025.tsv "$d/$a.txt"
  "$a-w64-mingw32-gcc" -O1 -static tools/nt-answers/cursoredges.c -o "$d/edge.exe" -lgdi32 -lcomctl32 -limm32 -luser32
  KEAINIE_BASE_SCALE=2 run_cursor_probe "$d/edge.exe" --blink
  for pair in 1,2 2,1; do KEAINIE_BASE_TEST_DISPLAYS=$pair run_cursor_probe "$d/edge.exe"; done
done
```

[真机补问和命令](questions-for-windows.md#cursorb186)。沙盒里每份 PE 都有「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。跨进程裁剪要在允许进程间服务的隔离环境跑带子进程的光标题，命令在夜班记录。
