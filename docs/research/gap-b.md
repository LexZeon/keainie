# 组合符和替代字体（B231）

从 [small.txt](../../tools/nt-answers/small.txt) 逐份数真机答案的非空行，减去各跑法的底。没有现成的 gap.md。
两个位数各差 286 行的 [shapemarks](../../tools/nt-answers/shapemarks.c) 和 274 行的 [shaperoom](../../tools/nt-answers/shaperoom.c) 排在前面。
也复查了编辑框边距（234）、字体家族（203）、替代字体（179）。WIC 第一卷 64 位的 598 行包含别的参数问的登记信息，无参数程序只输出 350 行。

## 抬底和复验

| small.txt 的题 | 原底 | 新底 | 门槛合计增加 |
| --- | ---: | ---: | ---: |
| shaperoom 两种位数 | 341、341 | 496、496 | 310 |
| shapemarks 两种位数 | 66、66 | 99、98 | 65 |
| glyphs/standin | 901 | 1071 | 170 |
| glyphs/families | 127 | 129 | 2 |
| dcmem 两种位数 | 65、65 | 71、71 | 12 |
| fullname 两种位数 | 145、145 | 149、149 | 8 |

合计 567 行。只改了 10 个门槛。fullname 没有单独测改前值，shapemarks 的输出会截断，不能把这个数当作整卷实测的净增量。
最终在 0596 的运行时合跑 46 组，合计对上 11382 行，44 组达底。两份 shapemarks 分别得到 91、95，截断位置见文末。
五份补题和字符范围题都在这套运行时分别跑了 64、32 位，去掉回车逐字节相同。补题在真 Windows 上还没有答案。

## ScriptShape

[容量答案](../../tools/nt-answers/shaperoom/windows-2025.txt)每组逐格增加输出区，比较返回值、字形数和两端哨兵。
[组合符答案](../../tools/nt-answers/shapemarks/windows-2025.txt)还记每个字形能不能拉宽、是不是簇首、附标、零宽，原字到簇的下标和光标能停的地方。
改动都在 gdi32 的 Uniscribe。补丁依次应用在同一份开源 Wine 上。

- [0588](../../base/wine-patches/0588-gdi32-joiners.patch) 据 22 组的第 9 行和 latin 7、8。独立的零宽非连接符在真机是 `0c-z`，原来答 `4c-z`，把它算成了空格。段首的零宽连接符可以随右边的拉丁字。
- [0589](../../base/wine-patches/0589-gdi32-script-font.patch) 据三种字体的 0dde、0d9a、0780。僧伽罗文和它拿文整段都没有字形，先答 `80040200`，不拿缺字符拆元音或插虚线圆。调用者改用 SCRIPT_UNDEFINED 重试不受影响。两种位数各从 341 到 449。
- [0590](../../base/wine-patches/0590-gdi32-thai-marks.patch) 据两组 thai 0～6、12 和 0e33。独立的泰文附标各有虚线圆，辅音上的重复附标可以同簇。先计数、检查容量，从尾往前挪，给字体继续拆字，最后补簇首、附标属性和停点。只改顺排且至多 32768 字的段，插圈后下标仍放得进 WORD。Tahoma 的四个 ำ 原来十格成功，现在和真机一样，十一格答 `8007000e`，十二格成功。
- [0591](../../base/wine-patches/0591-gdi32-arabic-marks.patch) 据 0628、arabic 12。阿拉伯字母上重复同一个元音符，不在中间插圆。Tahoma 和 Microsoft Sans Serif 的一个字母加四个元音符，五格就够。连同泰文，两种位数各从 449 到 496。
- [0592](../../base/wine-patches/0592-gdi32-diacritical.patch) 据 latin 0～6。组合符段逐字对应时，按非占位属性补零宽和附标，首字仍开簇。合字不走这里。复验均保留原题的哨兵和堆检查。
- [0593](../../base/wine-patches/0593-gdi32-thai-clusters.patch) 据 ScriptShape 对 pwLogClust 的定义，以及 thai 2 每个独立附标自成一簇的答案。连续 ำ 各拆成三个字形时，第二个字符原来指向第一个字的尾巴。虚线圆本身没有输入字符，拆开一个字形后要移动后面所有簇号，不能只找紧接着的那一格。新下标超过 WORD 时走现有的容量不足出口，未实测超长输入。
- [0594](../../base/wine-patches/0594-gdi32-ccmp-clusters.patch) 据同一接口和 OpenType GSUB 的合字规则。阿拉伯文字体用 ccmp 合了两个附标，后续上下文替换没命中，原代码漏挪簇号。合并时立即更新下标和已消费的字符数，搬动字形时只搬剩下的部分。

容量卷每种位数完整输出 615 行，18 次 `heap whole`，三次 `60 in a row: 0 of another width`，没有非零 outside。
余 119 行按输入归类，希伯来叠标 30，老挝文 27，Segoe UI 的泰文 27、泰米尔文和马拉雅拉姆文各 11、阿拉伯文 13。
希伯来文给八格才成功却只返回三个字形，从总数推不出实际簇号。补问 [shapepile](../../tools/nt-answers/shapepile.c)，暂不改。

## GDI 替代字体

[真机答卷](../../tools/nt-answers/glyphs/standin.windows-2025.txt) 里的 H 由 GetOutlineTextMetricsW 量，W 先问 GetGlyphIndicesW，缺字记为短横线，其余才问 GetCharWidthI。
原来 [Face::standing_for](../../base/crates/nt/src/font.rs) 已经换了行度量，但 [轮廓查询](../../base/crates/host/src/calls/paint/bitmap/glyph.rs) 又从本机字体读了一遍。
现在三项按替代度量自己的单位换算，轮廓和 EM 方格继续用文件单位。测试用每 em 1000 的轮廓配 2048 单位的行度量。

[生成脚本](../../tools/nt-answers/glyphs/standin.py) 把明确缺字的码点另存为 N 行，没问过的空位不算。W 行用短横线填空，数字 0 仍是有效字宽，例如 PMingLiU 的 U+00A0。
选中字体的[逐字查询](../../base/crates/host/src/fonts.rs)和字符范围共用缺字判断，实际绘制仍可用本机字体。
[表](../../base/crates/nt/src/standin.tsv)可用 `python3 tools/nt-answers/glyphs/standin.py | cmp - base/crates/nt/src/standin.tsv` 复核。

一开始 901 → 964/1080，H 多 22，W 多 41。余下的 W 行中，110 行涉及真机有字而主替身缺字。按三步补。

1. 只给 W 里实测有字、主替身缺字的码点，从已经装好的轮廓字体找字形。字形号从 0xfffe 往回编，0xffff 留给缺字，避开主字体和原有的表情、图标替身。没找到轮廓仍答缺字。每种字号按需建一次表。到 1049。
2. 同一字形对应多个字符，真机给的宽不同时也另找轮廓。例如 MS Gothic 的 U+2010 要 2048，原来和别的字共用 1024。一并补 Tahoma 老版本没有的标点、末字和粗体字宽，保留原文件的微调。到 1070。
3. 分开空位和真机明确答零宽的字。按字符、按字形号排都能找回对应的字体。单测用主字体只剩缺字符的例子，核对 U+2190 借到的轮廓、按两条路排出的宽度 1767、字符范围和缺字。

最后一次实测 1071/1080。余下九行都是从 U+0370 起的希腊文，有些字在选用的本机字体里找不到。
字形号是底座的内部编号，不能拿它在主替身原始字体文件里查到补字的轮廓。原文件的 GetFontData 保持不变。
字体家族改 GDI 后仍为 127/330，107 行涉及实际墨框。本机字体、项目自画图标和真机的字形本来就有差异，不改图形凑尺寸。
[编辑框边距](../../tools/nt-answers/edit/margin.c) 仍为 300/534，另问 [sidegap](../../tools/nt-answers/glyphs/sidegap.c)。五道新题的真机命令在[问题单](questions-for-windows.md#gap-bb231)。

## DirectWrite 键帽

[真机字体家族卷](../../tools/nt-answers/glyphs/families.windows-2025.tsv)的 icons_map_en 和 icons_map_zh 都把 0031 FE0F 20E3 放进同一段，选择 Segoe UI。
单独的 20E3 在两种语言里都出现在 icons_fall_symbol。按 Unicode UTS #51 的键帽序列，[0595](../../base/wine-patches/0595-dwrite-keycap.patch) 在 MapCharacters 中把键帽附标跟在数字、星号或井号和 FE0F 后面。
单独出现优先找符号字体，仍找不到再找表情字体。重编两种位数的 dwrite 后，analyzer.c 与单独用 `patch -F 0` 应用的结果一致。

原题只有上述两个序列改变，127 → 129/330。两种语言各从 `00000000/2/Segoe_UI/1 00000000/1/Segoe_UI_Emoji/1` 变为 `00000000/3/Segoe_UI/1`。
[补题](../../tools/nt-answers/glyphs/keycaps.c) 的 160 行两个位数相同。本机的 Segoe UI 替身答 `mark=0`，单独的键帽仍落在表情字体。分段对上了，键帽的实际画面未验。
符号、表情范围仍有差异，保留本机能画的较新表情。字体登记表也仍报告实际文件名。

## 删掉的内存 DC 和位图

[dcmem](../../tools/nt-answers/dcmem/windows-2025.tsv) 的 after、ordinary_deleted 和 [Window](../../tools/nt-answers/window/windows-2025.tsv) 的 memdc_delete_dc、screen_dc 给了三种结果。
刚删的内存 DC 从 OBJ_MEMDC 变为 OBJ_DC，位图仍答 OBJ_BITMAP，屏幕 DC 释放后答 0。内存 DC 即使还能问出 3，也不能再删一次。

[宿主表](../../base/crates/host/src/gdi.rs)只在前两种对象刚删掉时保留两个字节的 Unique，包含类型和代数。Type 清零，UserPointer 清零，对象立即移出表。
[0596](../../base/wine-patches/0596-gdi32-deleted-type.patch) 只在 GetObjectType 找不到活对象时核对完整代号。原来选入对象、取指针和查句柄的路径都不认空槽。复用整格后不再认上一代。
本机[补题](../../tools/nt-answers/gdilast.c)在两个位数各 5 行，以下摘自 64 位。复用后旧句柄的类型和错误码仍待真机答。

~~~text
screen live=3/dead release=1 gone=0/6
memdc by_object=1 live=10/dead delete=1 gone=3/dead again=0 last=3/dead old=0/6 new=10/dead cleanup=1
bitmap dib=0 live=7/dead delete=1 gone=7/dead get=0 again=0 last=7/dead old=0/6 new=7/dead cleanup=1
~~~

两个位数的 dcmem 均从 65 到 71，去掉回车后分别与真机答案逐字节一致。另用 MinGW 的 `-O1 -static -lgdi32 -luser32` 编译 gdirace.c，
每个程序单独运行，传 250，每轮分别开 1、4、8 条线程，限时 50 秒。两种位数各 24 行均和真机相同。没有跑默认的 6000 圈。
调色板补题 palreduce 两个版本各 36 行，两边逐字节相同，各 108 次 `outside=0`。暂不改匹配颜色的办法。

## 补题的本地核对

[字符范围卷](font-ranges.md) 在两个位数都答 `outline=5/5 restored=1`，逐字与范围一致。
shapepile 456 行、sidegap 220 行。每份去掉回车后，两种位数逐字节相同。尚无这两份题的真机输出，不能把本地自洽当成对上 Windows。

shapepile 用 GetGlyphIndicesW 标明当前选中字体里有没有原字，再逐格增加 ScriptShape 的容量。只检查两件事。

1. 成功时所有簇号都应小于输出字形数。阿拉伯文 U+0628 U+064E U+0651 U+064E 合到三个字形，原来答 `cl 3 2 2 2`。
2. 只含 ำ 且实际拆成每字符三字形的段，检查每个簇首是否落在本组的虚线圆。Tahoma 两个 ำ 改前 `cl 0 2`，改后 `cl 0 3`。这项是对本机字形排列的检查，不断言所有字体都要这么拆。

| 本地运行 | 塑形成功 | 簇号越界 | 泰文每字拆三形 | 其中簇首错位 |
| --- | ---: | ---: | ---: | ---: |
| 到 0592 | 279 | 3 | 12 | 10 |
| 到 0593 | 279 | 3 | 12 | 0 |
| 到 0594（两种位数各自） | 279 | 0 | 12 | 0 |

最后一步只有上述阿拉伯文三行的簇号变成 `cl 2 2 2 2`，字形和停点没变。
0588～0596 九份补丁从各自改前的源码用 `patch -F 0` 复放，涉及的六个文件与本地重编用的源码逐字节相同。

## 复测办法和限制

在备好 rt、wine/build 和 night-tools 的工作目录根运行。保持单并发、无窗口和单屏。
下面自建的空目录只给最外层命令，small.sh 在自己的工作目录下另建各题的家并清理。最后逐份看输出和 .err，再清理本轮目录。

~~~sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx" CARGO_BUILD_JOBS=3
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 SMALL_JOBS=1
export KEAINIE_HOME=$(mktemp -d "$CARGO_TARGET_DIR/b231.XXXXXX")
bash night-tools/dll.sh gdi32 dwrite &&
KEAINIE_BASE_PRINT_TEST=1 bash night-tools/small.sh dcmem.c gdipalpha.c paletteuse.c wic.c wic2.c print.c \
    glyphs/standin.c glyphs/families.c glyphs/seen.c glyphs/mono.c glyphs/gdipic.c glyphs/sbix.c glyphs/broken.c \
    fullname.c fontedge.c edit/margin.c edit/marks.c edit/items.c edit/pairs.c edit/softbreaks.c shaperoom.c shapemarks.c
~~~

`shapemarks` 每种文字起一个进程，沙盒内 stderr 有 `底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)`。
脚本只按现有行计分，缺尾不能当整卷通过。改前 64、32 位分别 304、303 行，对上 57、56 行。
五份补丁后同样行数对上 99、98 行，分别完整跑完 19、18 组。两种位数各多对 42 行，19 行是独立连接符，8 行是拉丁字和组合符，15 行是两组泰文。
替代字体改后再联跑，64 位 319 行对上 102，32 位 304 行对上 99。两份各有 19 个完整组。取头两轮较低值 99、98 抬底。
到 0594 再跑 64 位仍为 102，32 位在第 18 组后截断，只得 95，低于新底 98。留下的 288 行和上一轮前 288 行逐字节相同。0595 后再验，64 位 304 行对上 99，32 位 303 行对上 98。
0596 后最终联跑，64 位只出 272 行对上 91，32 位 288 行对上 95，均低于新底。分别在第 17、18 组后截断，前 272 行逐字节相同，已输出的组均无哨兵异常。
沙盒外要核对 352 行都在、22 次 `random ok, outside 0`，不能只看脚本退出码。窗口题 shape.c 在基线上为 24/25、22/23，涉及跨进程，不降底。

编辑框 items、marks、pairs、softbreaks 各 40、97、237、178。fullname 两份都测到 149，旧底都是 145，未单独量改前值。
fontedge 两份各 56，带 --raster 各 21。glyphs/gdipic、seen、mono 依次为 26、74、118。
重编 dwrite 后另验 glyphs/sbix 111、broken 14。以上无一低于原底。

~~~sh
export KEAINIE_BASE_PRINT_TEST=1
bash night-tools/small.sh gdipalpha.c paletteuse.c dcmem.c wic.c wic2.c print.c glyphs/standin.c
~~~

这批在 0595 之前跑，25 组均达到底。两种位数的 gdipalpha 各 23、paletteuse 各 72、dcmem 各 65。
WIC 两卷分别为 349/350、303/303，按原判分脚本忽略未初始化的 first。虚拟打印默认 268/266，另 12 组也都持平。
没有实测显卡和 Direct2D 的 print2d。GDI+ 平滑边缘的极值不足以还原每个像素，仍待问题单里已有的 --pixels、--clip。
当时内存 DC 余下六行含已删除句柄的 GetObjectType，后由 0596 补齐。调色板只有 read_0_2_4 和 read_0_2_1 不同，另问[真彩转小位深](../../tools/nt-answers/palreduce.c)。

两架构分别做底座 clippy 和下列相关单测，每种架构 base-nt 33 项通过、base-host 121 项通过，另 2 项默认忽略的计时测试未跑。保留原有的老版本字体单位测试，它曾查出补字时误换了本体单位，改在选本机字体时区分本体与补字。

~~~sh
cd base
cargo fmt --all --check
for arch in x86_64 aarch64; do
    cargo clippy --all-targets --target "$arch-apple-darwin" -j 3 -- -D warnings
    cargo test --target "$arch-apple-darwin" -j 3 -p base-nt --lib -- --test-threads=1 font:: standin::
    cargo test --target "$arch-apple-darwin" -j 3 -p base-host --lib -- --test-threads=1 fonts:: gdi:: calls::paint::bitmap::
done
rmdir "$KEAINIE_HOME"
~~~
