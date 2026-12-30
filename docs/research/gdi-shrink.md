# 缩窗时的 GDI 混合和裁剪（B194）

依据微软文档「Clipping Regions」「ExcludeClipRect」「AlphaBlend」和
[Windows 2025 答卷](../../tools/nt-answers/window/windows-2025.tsv)的 Window/be_alpha_stretch、
clip_exclude、clip_exclude_all、clip_intersect_simple_after_hole。裁剪只决定哪些点能写，不能改变来源行距。
沿用 [ADR 0289](../adr/0289-regions-and-clipping.md)。这里固定的是底座内部的执行顺序，真机题只提供像素与区域规则。

## 复查 42ed86f3

[B193](gdispeed.md) 让同尺寸的 AlphaBlend 直接把来源快照交给 put_block。
缩放的路也用它，旧代码在这个共用入口就已经按旧尺寸切片，不能把问题归因于那次提速。
程序取到画布大小后，读来源的工夫窗口可能缩小。画的时候 edit 按新尺寸分配画布，
put_block 却还按旧宽度写一整行。越过行尾但没到缓冲末尾会串到下一行，到末尾会崩。

[六个单测](../../base/crates/host/src/calls/paint/bitmap/gdilife.rs)用进程内窗口表建 8×5 画布，取 DC 和绘制范围，
将窗口和客户区一起缩小，再往左上角 (1,1) 写 6×3 块。来源编号 1 到 18，逐点查整张画布，未画的应为 0。
不靠线程调度碰运气，不建 Mac 窗口。

| 缩成 | 先前表现 | 修后核对 |
|---|---|---|
| 5×5 | 第三、四行行首多出 5、11，末行多出 17、18 | 三行分别从 1、7、13 起，各四点 |
| 8×3 | range start index 25 out of range for slice of length 24 | 留下两行各六点 |
| 1×1 | range start index 2 out of range for slice of length 1 | 目标唯一的点不变 |
| 5×5，挖 (3,2) 到 (6,3) | 洞里出现 9、10 | 洞内两点仍为 0 |
| 5×5，挖竖带 (3,0) 到 (6,5) | 只剩一块仍写到右边 | 每行只画 x 为 1、2 的点 |
| 5×3，挖 (0,0) 到 (6,4) | 裁剪已空仍写了八点 | 十五点全不变 |

首轮用 edit_in 单独测孔洞，另外三题走 put_block。结果为 `0 passed; 4 failed`。
修了两处。put_block 按实际画布裁掉越界部分，来源仍按原宽走。edit_in 保存和还原洞内像素用同一个交集，
因为 read 会截短，blt 却要求整块都放得下。四题通过后孔洞题也改走 put_block，并加最后两题。
此时 `4 passed; 2 failed`。原来 mask_of_dc 认为只剩一块时调用方已裁好，
但那是缩窗前的外框。现在传入原矩形，重新取到的单块包不住它时保留裁剪，裁成空就不写。
最后两架构六题都过。

## 离屏对照

沿用 B193 带 dump 的[离屏题](../../tools/base-bench/gdispeed.c)和十组 window.c 节选。
用上轮留在 target-cx/gdispeed 的同一批 exe 与 after 输出，对照本轮重新编的 x86_64 调试版。
各自 cmp 相同，原始像素各 12582912 字节。去掉行尾回车，按整行查同一份 64 位 Windows 2025 答卷。

| 程序 | 原题行数、字节 | 全部相同的行 | be_alpha_、be_transparent、clip_ |
|---|---:|---:|---:|
| x86_64 | 545、87461 | 509 | 67/67 |
| i686 | 545、87446 | 489 | 67/67 |

既有字体度量、HALFTONE 和结构大小差异仍在。[映射补题](questions-for-windows.md#self-b-001b194)两种位数仅跑 --control，
各四行相同。8×4 映射为 2×1 时，普通目标 alpha 两点为 FF203040、FF203041，镜像目标顺序相反。
两个轴都舍入到零时可能把空来源交给取样或翻行，未实跑，等真机的返回和错误码再决定。

## 复测

在仓库根先复跑固定时序。下列命令只建无头测试家。离屏题重建和比较见 [B193 的复测](gdispeed.md#复测)。
本次底座报告「别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。
未验跨进程绘制、真实桌面拖动时的调度和上屏，也未处理缩窗同时改变子窗口位置的情况。

~~~bash
(
    set -eu
    export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
    mkdir -p "$CARGO_TARGET_DIR"
    KEAINIE_HOME=$(mktemp -d "$CARGO_TARGET_DIR/shrink.XXXXXX")
    export KEAINIE_HOME
    trap 'rmdir "$KEAINIE_HOME"' EXIT
    cd base
    for target in x86_64-apple-darwin aarch64-apple-darwin; do
        cargo test --offline -j 3 --target "$target" -p base-host --lib -- --test-threads=1 gdilife::review_shrink
    done
)
~~~
