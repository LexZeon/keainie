# 底座标题栏按钮，2026-12-27

## 真 Windows 答了什么

[原题](../../tools/nt-answers/chromium/caption.c)和 [Windows 2025 的答案](../../tools/nt-answers/chromium/caption.windows-2025.txt)
从 `6b103f8a` 原样取回。13 行问 WM_GETTITLEBARINFOEX，74 行问按下、移动、放开、连续点、直接调用、换命中、子窗口转交、菜单和样式。
`h` 是程序在 WM_NCHITTEST 里改变了回答，`a1` 是 WM_NCLBUTTONDOWN，方括号是这次 DefWindowProc 的起止，
`215` 是 WM_CAPTURECHANGED，`sys` 是 WM_SYSCOMMAND。没有 h 的行单独看不能证明没有询问，原题只记回答的变化。

从 `c57c0d08` 编的 64 位底座跑 64 位题，87 行全有，逐行相同 0 行。第一扇标准窗口的矩形全是零，旧题据此去点的位置也就不对。
即使点在窗口中间、程序明确回答关闭，底座也立刻从按下返回。

```text
CB/rect_full	0,0,0,0:0 0,0,0,0:0 0,0,0,0:0 0,0,0,0:0
CB/close_middle	h20 down a1:20:down [ ]=0 (capture=none flags=0) up a2:20:up
CB/close_click	down (capture=none flags=0) up
```

改动在 Rust 的窗口、输入和菜单处理里，[ADR 0342](../adr/0342-caption-buttons.md)。借来的 user32 已把默认过程交给底座，没改 Wine，0360～0362 都没用。
按下后抓住鼠标，按住移出再移回还能点，移出后松开不发命令。WM_CAPTURECHANGED 先于命令，命令带按下时的坐标。
初版最小化后多问了一次命中，改成命令执行完再查光标下的窗口。实录节选如下。

```text
CB/rect_full	-54,1,-7,31:0 -147,1,-100,31:0 -100,1,-54,31:0 0,0,0,0:8000
CB/close_middle	h20 down a1:20:down [ (capture=win flags=0) up 215 ]=0
CB/close_click	down a1:20:down [ (capture=win flags=0) up 215 sys:f060:down ]=0
CB/close_away	down a1:20:down [ (capture=win flags=0) up 215 ]=0 h2
CB/close_gray	down a1:20:down [ (capture=win flags=0) up 215 ]=0
CB/max_zoomed	down a1:9:down [ (capture=win flags=0) up 215 sys:f120:down ]=0
CB/min_pass	down a1:8:down [ (capture=win flags=0) up 215 sys:f020:down size:1 ]=0
```

## 图形和菜单

[像素自测](../../tools/dpi-probe/caption.c)用 GetWindowDC、GetPixel 读底座画的子窗口。
按下时从同一线程的消息里读颜色，发 WM_CANCELMODE 取消，再把关闭置灰看移上去会不会亮。
给顶层窗口发图标双击，再给标题栏发右键松开，在系统菜单里用上箭头和回车选最后的关闭。
两条路径各收一次 WM_CLOSE。改前第一版自测输出是
`scale=1 plain=e4d6c8 hot=e4d6c8 left=e4d6c8 close=1 menu=0`，图标双击原来就会发 f063。
扩充测试后的输出如下。

```text
scale=1 plain=e4d6c8 hot=3343e5 left=e4d6c8 pushed=28328b canceled=e4d6c8 gray=e4d6c8 close=2 menu=1 icon=1 command=1
scale=2 plain=e5d7c9 hot=3343e5 left=e5d7c9 pushed=28328b canceled=e5d7c9 gray=e5d7c9 close=2 menu=1 icon=1 command=1
```

两倍的叉逐行挪一个像素，方框线宽两像素。颜色沿用底座的画法，没有 Windows 的逐像素答案。
普通顶层窗口仍由 AppKit 画，点它的关闭也检查菜单和 CS_NOCLOSE，没改原生按钮的外观。
没开真实窗口，没验 Mac 原生按钮、触控板和跨屏拖动。没有实现问号按钮的帮助流程。

## 检查和限制

全程无窗口。base 工作区 fmt、x86_64 的 base-host 和 base-nt 全目标 Clippy（警告当错误）通过。
前两行分别是 base-nt 和标题栏、画框的单测。扩到 host 的 calls 测试时已有的系统测试取不到 kern.boottime，停在该项。
总检查会访问工作区外的运行时并跑其他组件，没跑。

```text
test result: ok. 986 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 5.92s
test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 705 filtered out; finished in 0.00s
---- calls::system::tests::the_mac_answers_make_sense stdout ----
thread 'calls::system::tests::the_mac_answers_make_sense' (125370220) panicked at crates/host/src/calls/system.rs:369:56:
called `Option::unwrap()` on a `None` value
test result: FAILED. 78 passed; 1 failed; 1 ignored; 0 measured; 629 filtered out; finished in 0.31s
```

沙盒提示如下。编译命令都加了 nice，调低优先级失败，工具仍执行了命令。底座的跨进程句柄操作不可用，本次题在一个进程内。没有提权或换办法重试受限操作。

```text
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
```

## 等答案

64 位和 32 位程序各对同一份 Windows 2025 记录，两个位数都留下这行。减号是真机，加号是底座。
比较器遇到差异会退出 1，没有跳过这道题。

```text
- CB/kid_max_middle	kh9 down (capture=none flags=0) up size:0
+ CB/kid_max_middle	kh9 down a1:9:down [ (capture=win flags=0) up 215 ]=0
相同 86/87，多答 0
```

窗口没有 WS_SYSMENU，整个客户区盖着一个子窗口，点在中间，孩子答 HTMAXBUTTON。
真机没记到按下，最后出现 size:0。相同条件的最小化、关闭都收到了按下。没有为这一行吞按下或补 WM_SIZE。
另外把 [w_edges.h](../../tools/nt-answers/w_edges.h) 的 probe_edges 单独编成 64 位题，直接问默认过程，
改前改后 333 行逐字一致。跟 Window/he_* 真机记录各差 22 行，含固定边框底边一像素的旧差异。

[captionmore.c](../../tools/nt-answers/captionmore.c)（`-luser32`）已有主屏 100% 的[答案和复测](window-font-print.md)。
还缺 200%，用 32 位和 64 位各编一个，不带参数，带回完整输出。
它不显示窗口，不发全局输入，菜单在 WM_CONTEXTMENU 截住。额外问灰掉、删掉关闭后双击图标，标题栏右键的消息，
第 0 格和保留格、两倍按钮位置、直接问命中、隐藏子窗口转交按下时谁抓住鼠标。
最后一组最多等十秒，超时也请保留输出。两种位数和两个倍数在底座上都跑完了，底座的输出不能当作真机答案。
要复查旧题最后那行，另在可独占的 Windows 桌面用 100% 缩放运行旧题 `cb.exe kid` 数次（`-luser32 -lgdi32`）。
**旧题会显示窗口和移动鼠标**，请不要在日常桌面跑。

Mac 实机另试一个带子文档标题栏的窗口。分别移到三个按钮，按住，移出松开，再移出、移回、松开。
看悬停、按住、还原图形以及是否只有第二种触发。试窗口菜单里把关闭置灰，再试恢复，双击左上角图标前先保存。
顶层窗口用系统菜单时试右键标题栏、选关闭和 Esc 取消。两倍屏看斜线逐行是否清楚。

## 平常鼠标移动的开销

[captioncost.c](../../tools/dpi-probe/captioncost.c) 在标准窗口客户区量三项。每次进程里空消息 16 万次，命中查询 10 万次，移动一像素、取消息和分派 8000 次，收不到 8000 次移动就报错。
同一套运行时、release 和无窗口设置，旧版为改前保存的可执行文件和动态库。每个倍数交替先后各跑 12 轮，取中位数。
每行依次是倍数、项目、改前纳秒、改后纳秒、变化。下面是两批原始汇总，期间也在跑有定时等待的旧题。

```text
1 null 326.45 313.65 -3.92%
1 hit 356.85 327.70 -8.17%
1 move 2656.20 2525.95 -4.90%
2 null 342.90 316.40 -7.73%
2 hit 371.55 327.95 -11.73%
2 move 2786.05 2626.50 -5.73%

1 null 342.85 336.55 -1.84%
1 hit 353.70 324.80 -8.17%
1 move 2638.30 2505.55 -5.03%
2 null 323.90 312.60 -3.49%
2 hit 370.95 333.60 -10.07%
2 move 2861.00 2660.20 -7.02%
```

中间一版命中查询反而从 364.40 到 405.25 纳秒（一倍复测）。最后把默认命中查询单独取出来，
一次拿句柄、矩形和倍数，没按键就不查前台线程。普通移动和空消息到默认过程直接答 0，程序自己的窗口过程照常收到。
两批移动都少了约 5%～7%，没测有画面的帧率、空闲 CPU 或实际显示延迟。

## 复跑

在仓库根目录执行，使用本地备好的底座运行时。旧版和新版要各留一份同目录的启动器、动态库和三个 so。
`OLD` 指向改动前那份启动器。只有 captionmore 适合在有人用的真 Windows 桌面上运行。

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_HOME="$(mktemp -d "$CARGO_TARGET_DIR/caption.XXXXXX")"
export TMPDIR="$KEAINIE_HOME" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_SCALE=1
export KEAINIE_BASE_RT="$CARGO_TARGET_DIR/mixed/rt"
nice cargo build --manifest-path base/Cargo.toml --offline --locked -j 4 --release \
  --target x86_64-apple-darwin -p base-host --lib --bin keainie-base
nice make -j 4 -f tools/dpi-probe/Makefile caption
P="$CARGO_TARGET_DIR/dpi-probe"
B="$CARGO_TARGET_DIR/x86_64-apple-darwin/release/keainie-base"
NT="$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll"
for exe in cb cb32
do
    python3 -I -B tools/dpi-probe/caption.py "$B" "$NT" "$P/$exe.exe"
done
for scale in 1 2
do
    KEAINIE_BASE_SCALE=$scale "$B" --ntdll-start "$NT" "$P/caption.exe"
done
python3 -I -B tools/dpi-probe/captioncost.py "$OLD" "$B" "$NT" "$P/captioncost.exe"
```
