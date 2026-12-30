# 画图、打印、图片、动画和特效复查（B212）

取 `5f013922..b8bc6063f`，按提交说明找 b 线六个专题、26 个 self-b（没有 003），另筛四批 salvage-b 的交界。
按文件和行为抽查。表中 N、H 分别指 `base/crates/nt/src`、`base/crates/host/src`，P 指 H 下的 `calls/paint`，四位补丁号指 `base/wine-patches`。
未把 self-b-005 顺带改的服务构建登记、其他线的窗口和剪贴板文件管理算作绘图。没把已有缺口都归给本轮提交。

## 看过哪些

| 提交说明 | 文件与检查点 | 依据或限制 |
|---|---|---|
| d2dgeom 27ec14d56 | 0560～0565 的 geom_flat、geom_scan、geom_stroke。相切和空心链、子弧、单交点剖分转扫描带、虚线内折 | [第二卷](../../tools/nt-answers/d2dgeom2/windows-2025.tsv) 的 pair、hollow、cut、shift、pen。仅复测几何，未画到显卡 |
| anim 30e3cb950 | 0566～0571 的 engine、vector、composition、模块测试。负时长、交替播放、循环导出、压缩、交接和关闭 | [两卷与行号](uianimation3.md)。八段割线只用于贯穿整板的直线，未推广到多段 |
| wicleft 86f480c86，self-b-006 | 0572～0575、0582。wmphoto 的流和提交，windowscodecs 的帧属性、GIF 描述符、Exif 目录、PNG/JPEG 分行和 ICO 尺寸 | [原题](wicleft.md)、[写流](wmpfail.md)。四帧题的首帧恰好覆盖全图，漏查逻辑屏幕 |
| self-b-009、017、025、026 | 0583～0586 的 libpng.c。七遍取点、低位深跨字节重排、回读时的行号、PLTE 和 tRNS | PNG 扫描线、[换表题](wicpalette.md)。失败后下一行不能沿用旧读头 |
| fxthree 770a1aff9 | 0577～0580 的 effect_graph、effect_render、effect_shader 和 d2dmodel.py。阴影边界、各向异性输入范围、溶解和黑点 | [特效依据](d2dfx.md)。溶解阈值序列是本地选择，未宣称与真机图案相同 |
| printlast 262a7e339 | H/calls.rs、calls/paint.rs、wine.rs，P/bitmap.rs、map.rs，N/gdi.rs，base/tests/print-preview、print-status。独立录制 DC、参考页、裁剪回放 | CreateEnhMetaFileW、PlayEnhMetaFile、[打印两卷](printlast.md)。未测真实设备 |
| gdispeed 42ed86f3e，self-b-001、004、010 | P/bitmap.rs、bitmap 下 line、text、table、blend、gdilife，P/clip 和 N/blend。选图、直接写、缩窗后行距与孔洞 | Window/dibsec_delete、clip_exclude、dibdraw_tile、[缩窗](gdi-shrink.md) |
| self-b-005 ab05f1cd3 | 0581 的 gdiplus/graphics.c。一般文字和软件混色怎样重选裁剪，兼容位图和 DIB 的高字节 | [原卷](gdipalpha.md) 只量极值。排版框在原先的画字路径就会被替换，0581 仅保住部分模式 |
| self-b-002、007、008、011、012、016、018～020 | N/dib、gdi、stretch，P/bitmap、bitmap 下 stretch、blend、gdilife 及 ddb、dib_rows、skew、stretch_clip。方向、快照、透明色、掩码行距、缩半与镜像 | Window/stretch_mirror、stretch_pick、be_plgblt、be_transparent、al_setdev_rgb、[DDB](ddb-rows.md)。HALFTONE 非整数缩小保留原缺口 |
| self-b-013～015 | H/fonts、fonts/own、P/bitmap/glyph、N/font。cmap 4、12、maxp 限定字形号，逐字对 GLYPHSET | OpenType cmap、GetFontUnicodeRanges、[轮廓字体](font-ranges.md)。点阵和符号表另问 |
| self-b-021～024、027 | P/clip、afar、locked、map、bitmap/path、gdilife/{ext_region,clip_select}，N/region。变换后分带、裁剪相交、刷区和保存恢复 | Window/rgn_ext_create、clip_meta、clip_ext、path_clip、[刷区](brush-clip.md)。跨进程只读了路径 |
| re-re-salvage-b-1、salvage-b-2～4 | H/print、fonts 和 N/clipboard/convert、dib。交付目标改变、字体家族索引、DIB 掩码和 TIFF；第四批查移交表 | 仅限与打印、字体、图片相交的部分。没访问系统剪贴板 |

## 改了哪些

| 可重现的测试 | 两种位数各自的改前结果 | 改动与改后结果 |
|---|---|---|
| [gdipalpha.c](../../tools/nt-answers/gdipalpha.c) 加 `--layout`。同一行字分别画长框、8 像素高的短框、短框加 NoClip、短框再加 SetClip。逐点比 ARGB，框外应留底色 | 已打 0581，原统计 23/29，原裁剪 24 张全过。新题 18/24 组失败，单裁多画 1149 点，双裁多画 717 点。例 `Layout/ddb_1_0 ink=82/64 short=64 noclip=0 both=40` | [0644](../../base/wine-patches/0644-gdiplus-layout.patch) 在内存 DC 的 SaveDC 范围内用 SetMetaRgn 保住排版框。[检查器](../../tools/nt-answers/gdipalpha/check.py) 核六种提示、两种底图和两种墨色透明度。各 24 组差 0，每组四次 PtVisible 恢复。旧统计、两组原图与 0581 逐字节一致 |
| [wicleft.c](../../tools/nt-answers/wicleft.c) 加 `screen`。三张 2×2 图轮流有一张移到 (3,1)，查文件头，再解出每帧的位置和四个色号 | `screen0 2x2 pixels=ok line=356 mismatch`。首、中、末帧分别移位均过了像素检查，三次画布都太小，`errors=3` | [0645](../../base/wine-patches/0645-wic-gif-screen.patch) 首帧计入偏移，后续按各轴最大右下边回填，恢复流位置。三组均为 5×3。另加第 4 组保留流首 7 字节、先扩宽后扩高，`screen3 5x3 pixels=ok fits=ok`。接入 [wicleft.sh](../../tools/nt-answers/wicleft.sh) |

据微软 Graphics::DrawString、StringFormatFlagsNoClip、Graphics::SetClip、SetMetaRgn、SaveDC、RestoreDC 及
[Window/clip_meta](../../tools/nt-answers/window/windows-2025.tsv)，普通画字仍受排版框限制。两条画字路径都可能用 RGN_COPY 重选程序裁剪区，
元区域仍与它取交。直接调用 DrawDriverString、未设排版框和 NoClip 沿用原路。新题不以某种字体的具体笔画作为真机答案。

据 GIF89a 第 18、20 节，逻辑屏幕要容得下每一帧。这里没指定画布时取能容纳全部帧的最小尺寸。
按 IStream::Seek、ISequentialStream::Write 在放锁后保存实际文件起点，需扩大才回填宽高。不能定位的流可顺序写容得下的帧，
需要回填则传递定位失败。超出 GIF 的 16 位尺寸时本实现不支持。上述是文件格式约束与实现限制，Windows 的具体尺寸选择和失败结果未核定。
未发现本轮还需整项撤回的新增行为。跨格式或平台特有细节没有按测试样点硬配。

## 放心哪些

| 本轮实跑 | 结果与可以放心的范围 | 仍未覆盖 |
|---|---|---|
| base 的 NT 与宿主单测，x86_64、aarch64 | 每架构 87 + 106 过，0 失败。含截短 cmap、奇偏移、缺字、TIFF、画图时删图、256 种光栅操作、分带相交、裁剪和打印。各忽略 3 项计时、1 项 PDF 内存 | 未跑全仓。服务限制下未主动挖掘漏洞或构造崩溃输入，既有异常输入回归不代表排除全部崩溃或越界 |
| 64、32 位 ranges、rg_objects、d2dgeom2 | 各 `outline=5/5 restored=1`，rgn_ext 各 9 行相同，几何各 `409 409` | Symbol 仍 size=0。未跑几何主卷及真实跨进程写回 |
| 动画 uianim.sh | 第一卷 2535/2536、2531/2532，固定部分与计时事件配对过。第二卷各 `1569/1569 extra=0` | 第一卷帧数不同。第二卷共用 64 位答案，未接真实合成设备 |
| 虚拟打印 print-preview.sh | 各 `matched=108 status=30`，`pdf_bytes=325952 pages=500 errors=0`，`pdf_bytes=13289506 pages=1 errors=0` | 不等于整卷 print2d。未碰真实队列 |
| WIC 旧卷和往返 | 第一卷 349、350 行。第二卷两边均 303/362，与替换前输出 cmp 相同，退出 1，`tested=159 bad=14 skipped=4`。ICO、PNG/JPEG/TIFF 属性、GIF 四帧、灰/BGR/RGB JPEG XR、CMYK、129 MiB PNG/JPEG 各五次取矩形，均 errors=0 | WIC 第二卷仍差 59 行。未以小题最低分当满分 |
| wicadam、wmpfail | 各 `passed=21/21`。两边写失败 133、短写 133、定位失败 47 次均 `success=0 later=0 refs_bad=0 split=0` | 失败流题测的是 JPEG XR。GIF 新题只用可定位内存流 |
| d2dmodel.py | CPU 复算 `bgra8 graph 2`、`rgba16f graph 0.00824`、`Brightness/2 0 0.000468` | 溶解半浮点 (20,12)、(20,20) 超差。阴影串联边界、各向异性采样和实际显卡输出仍见[原记录](d2dfx.md) |

## 复测

原 rt 的 gdipalpha 两边只有 17 行。本轮在工作树的 Wine 源上补齐 0581～0586，分开用 make -j3 重编对应的两种位数。
0644、0645 各自从修改前副本用 `patch -p1 -F0` 重放，结果与编译用源文件 cmp 一致。未用树外的干净 Wine 源重打整套。
新补丁反向应用后也与各自原件一致。两工作区 fmt、base 双架构全目标 Clippy 禁警告、wicleft.sh 和下段脚本的 bash -n 和 ShellCheck 通过。
交接检查先报起始树 B126 重复，正文相同，保留含首轮清单和补题链接的记录后 9/9。自动审批拒绝清理基线构建缓存，未重试。测试家已清。

沙盒外在备好夜跑工具、rt 和干净 Wine 源的隔离 Mac 工作树根运行下段。会替换该树 rt 的库。
先跑两道新增题，再跑原卷和需要显卡、跨进程的部分。临时家在 target-cx 下。预留空间给构建和判卷。

~~~bash
(
    set -eu
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_LANG=en-US
    export KEAINIE_BASE_RT="$PWD/rt" SMALL_JOBS=1
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/review-d.XXXXXX")
    trap 'rm -rf "${work:?}"' EXIT
    export KEAINIE_HOME="$work/home" TMPDIR="$work"
    mkdir "$KEAINIE_HOME"
    bash night-tools/dll.sh gdiplus windowscodecs wmphoto uianimation d2d1 prntvpt
    bash night-tools/small.sh gdipalpha.c wic.c wic2.c
    base="$CARGO_TARGET_DIR/bin/keainie-base"
    t="$PWD/tools/nt-answers"
    probe() (
        cd "$KEAINIE_HOME"
        timeout --foreground 55 "$base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$@"
    )
    for a in x86_64 i686; do
        "$a-w64-mingw32-gcc" -O1 -Wall -Werror -static "$t/gdipalpha.c" -lgdiplus -lgdi32 -luser32 -o "$work/text.exe"
        "$a-w64-mingw32-gcc" -O1 -Wall -Werror -static "$t/wicleft.c" -lole32 -loleaut32 -lwindowscodecs -lshlwapi -luuid -o "$work/gif.exe"
        for opt in pixels clip layout; do probe "$work/text.exe" "--$opt" > "$work/$opt"; done
        python3 -B "$t/gdipalpha/check.py" "$work/pixels" "$work/clip" "$work/layout"
        probe "$work/gif.exe" screen
    done
    bash base/tests/print-preview.sh "$base" "$KEAINIE_BASE_RT"
    bash "$t/uianim.sh" rt "$work/anim" "$base"
    bash night-tools/small.sh print2d.c chromium/xdraw.c
    bash "$t/d2dfx.sh" rt
)
~~~

真 Windows 的两份补问见[问题单](questions-for-windows.md#bigreview-db212)。
