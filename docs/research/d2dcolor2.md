# Direct2D 颜色配置和特效精度（B151 第四轮，2026-12-27）

依据 [d2dprops](../../tools/nt-answers/d2dprops/windows-2025.tsv) 的六项属性、
[d2dcolor1](../../tools/nt-answers/d2dcolor1/windows-2025.tsv) 的上下文、
[d2dround2](../../tools/nt-answers/d2dround2/windows-2025.tsv) 的标准空间和
[上轮末尾的两处失败](d2deffects.md)。ICC 按 ICC.1:2010 第 7 至 10 章。
公开接口按 Microsoft Learn 的 Color management effect、ID2D1ColorContext1、
DXGI_COLOR_SPACE_TYPE、D2D1_BUFFER_PRECISION、IsBufferPrecisionSupported 和
Controlling precision and numerical clamping。离线工作，没有联网复核。第四轮记录写下时还没有这份 Windows 答案，后来收到的[答卷](../../tools/nt-answers/d2dcolor2/windows-2025.tsv)见下文第五轮。

**目前测到**两种位数的属性、格式选择、表的复用和着色器编译。硬件和 WARP 都没建成设备，
没有测到新效果的 EndDraw、像素或 1080p 耗时。没有复测原先退出的软件。

## 怎样问真 Windows

当时把本地生成的 `target-cx/color/windows-d2dcolor2.zip` 解到空文件夹，运行 `d2dcolor2.cmd`，
回传目录里的 `d2dcolor2-*.tsv`，空文件和没到 END 的也留着。包里只有两种位数的题、基准和批处理。
包内批处理按[题目](../../tools/nt-answers/d2dcolor2.c)的来源分进程运行，遇到异常继续下一段。
坏配置分别跟 sRGB 配对，输入输出各问一次。基准另运行 `d2dcolorspeed-64.exe` 和 `d2dcolorspeed-32.exe`。
从源码编时，在 tools/nt-answers 里用 MinGW-w64，32 位把前缀换成 i686、输出名的 64 换成 32。

~~~bat
x86_64-w64-mingw32-gcc -O2 -static -Wall -Wextra -Werror d2dcolor2.c -o d2dcolor2-64.exe -ld2d1 -ld3d11 -ldxguid -lole32 -lwindowscodecs -luuid
x86_64-w64-mingw32-gcc -O2 -static -Wall -Wextra -Werror ../base-bench/d2dcolorspeed.c -o d2dcolorspeed-64.exe -ld2d1 -ld3d11 -ldxguid -lole32
d2dcolor2-64.exe srgb display
d2dcolor2-64.exe precision
~~~

[题](../../tools/nt-answers/d2dcolor2.c) 给一个来源就轮换目标，给两个名字只问这一对。
`create` 印创建结果、颜色空间和配置长度。WIC 前面另有初始化结果。unset 是空接口。
每行题名依次为源、目标、输出格式、源意图、目标意图、AlphaMode、Quality。
值依次为 CreateEffect、六个 SetValue、EndDraw、复制并 Map、16 点和 Unmap。
先看调用结果，设值失败仍画，不能把这种像素当成设置成功的答案。没有指针。

- srgb、scrgb、[自写的 CUSTOM](../../tools/nt-answers/d2dicc.h)，wic 用同一份 Display P3 字节
  初始化 IWICColorContext，exif1 和 exif2 用 Exif。dx 后接 0、1、2、3、12、14、17。
  simple0 至 simple2 用 Display P3 原色和三种 gamma。没有读取厂商配置文件。
- g18、g22 是单指数，p0 至 p4 是五种参数曲线，t256 和 t4096 是等距表。display 和 adobe
  用 CSS Color 4 中 Display P3、A98 的原色经 Bradford 适应到 D50。gray 用 kTRC。
  lut 和 ab 都交换红蓝，用 3×3×3 的 A2B0、B2A0，分别问 lut16Type 和 lutAToBType、lutBToAType。
  g18、adobe、black 是 v2，其余是 v4。black 另写 Y 为 0.02 的 bkpt。
  short、offset、missing 分别截尾、把偏移改到越界和省去 bTRC。
- RGBA32F 输入的 16 点按源码顺序，含透明、半透明、三原色、近黑、灰阶、负数和超过 1 的分量。
  AlphaMode 1 先预乘，2 保留原值。格式 0 逐点印 BGRA8 字节，1 印 RGBA16F 的四个半精度位串。
  意图 0 至 3 平常两端相同，有黑点或三维表时交叉。Quality 0 至 2 都问。
- precision 后接格式、属性值 0 至 5 和组号。support 先问设备。第 0 组只画一层，
  第一层产生负值和大于 1 的值。第 1 组再乘 0.25 加 0.25，把越界值拉回可见区。
  第 2 组把中灰附近的差放大 8192 倍。先比半浮点目标，再看 8 位结果。

## 新补丁

[0250](../../base/wine-patches/0250-d2d1-effect-precision.patch) 按 D2D1_BUFFER_PRECISION
把 1 至 5 对应到 RGBA8 UNORM、RGBA8 UNORM SRGB、RGBA16 UNORM、RGBA16 FLOAT、
RGBA32 FLOAT。0 沿用原来的自动选择。显式指定的中间图不并入下一层，按格式复用池里的贴图。
sRGB 由渲染目标和采样视图编码、解码。直通、源和自定义图的输出格式不同时补一次转换。
检查二维纹理、渲染目标、着色器采样能力，缺少时返回 D2DERR_INSUFFICIENT_DEVICE_CAPABILITIES。
这里只改特效的 Precision，变换自己的 SetOutputBuffer 仍有原来的限制。

[0251](../../base/wine-patches/0251-d2d1-effect-color.patch) 按 ICC 的 XYZ、curveType、
parametricCurveType 读入矩阵和曲线。先解码，再到 D50 XYZ，经过白黑点调整再走目标逆矩阵和反查曲线。
反查用固定 24 步二分。曲线为四行 4096 点 RGBA32F。线性 scRGB 一侧直接乘矩阵。
两端标准空间沿用上轮公式。两端均空时直通，依据两种目标上 ColorManagement/0 和 Brightness/0
的校验和都分别为 6bd0af88、f7eae849。

ICC 的三维表按意图找 0、1、2，绝对色度用 1，缺表回到 0。支持 XYZ PCS、三进三出的
mft1、mft2 和只有 A、CLUT、B 的 mAB、mBA。按原网格调换最快轴后上传 Texture3D。
只收等边 2 至 65 点的网格，单份配置副本限 16 MiB。未接 Lab PCS、CMYK、带 M 曲线或矩阵的
多段表。坏配置仍先过原来的创建检查，绘制时无法解析或不支持的配置返回 ERROR_INVALID_PROFILE 对应的 HRESULT。

缓存放在设备上下文，按两端内容和意图比较，四对循环替换。只在查找或换槽时拿锁，建表、接口调用、
释放都在锁外。命中仍读取配置作比较。换输入、换特效或换成内容相同的新配置不用重建表。
超过四对来回轮换会重新上传。普通特效不创建颜色表，也不加颜色采样声明。

## 本机实测

工作区 target-cx/color，nice make -j 4，三个 Cargo 开关都为 0，CARGO_TARGET_DIR 指到 target-cx。
沿用工作区的 MinGW 构建规则，优先使用本次 Wine 树的 keainie_icc.h。DLL 用本地链接测试用的导出表和日志替身。
底座用 cx-things/rt/bin/keainie-base、--ntdll-start 和给定的 64 位 ntdll，KEAINIE_BASE_HEADLESS=1，
KEAINIE_HOME 和 KEAINIE_BASE_HOME 指到新建的 color/home 和其下的 base。没有运行仓库整套检查。

[无设备测试](../../tools/nt-answers/d2dcolor2-test.c) 用 clang -O1 和
`-fsanitize=address,undefined,float-cast-overflow -fno-sanitize-recover=all`，加
`-Icx-things/wine/dlls/d2d1`，直接包含补丁的解析器。每个字节前截断一次，每个字节异或 255 一次，
用独立堆块。完整样本另建曲线、检查红蓝轴次序、反查、黑点和 D50。变异样本只做解析和抽点，
能解析的三维表另解包。没有消毒器报错，退出 0。输出末尾如下。

~~~text
short 497
offset 504
missing 476
truncated=35917 mutated=35917
red -> P3 0.917498 0.200352 0.138564
END
~~~

本工作区的 color/offline.c 和 context.c 用原来的属性、上下文和着色器生成代码，
用计数替身代替 D3D 纹理、视图和设备能力查询。每组重建三次上下文，记录每次新上传的张数，
每组第一次用底座 D3DCompile 编 ps_4_0。依次为 sRGB → P3、LUT → P3、P3 → LUT、
LUT → LUT、scRGB → 灰度、Adobe RGB → scRGB、第一对被换出后再来一次。live 是最后剩的视图数。
另查五种格式都阻止跨层合并，再让设备拒绝这五种格式。两种位数退出 0，16 行逐字相同。

~~~text
case 0 compile=00000000 uploads=1,0,0
case 1 compile=00000000 uploads=2,0,0
case 2 compile=00000000 uploads=2,0,0
case 3 compile=00000000 uploads=3,0,0
case 4 compile=00000000 uploads=1,0,0
case 5 compile=00000000 uploads=1,0,0
case 6 compile=00000000 uploads=1,0,0
live=0
precision 0 format 0
precision 1 format 28
precision 2 format 29
precision 3 format 11
precision 4 format 10
precision 5 format 2
precision barriers=5 unsupported=5
END
~~~

对改前副本按编号打补丁再逐文件比。正式设备题只跑 srgb display，标准输出仅有设备和 END。
下面的 identical 对设备题只说明两版都卡在同一步。

~~~text
0250 + 0251 replay identical
verify 16 identical
x86_64 color identical
x86_64 speed identical
i686 color identical
i686 speed identical
~~~

## 快慢

[1080p 基准](../../tools/base-bench/d2dcolorspeed.c) 每帧换输入并读回等 GPU，分别记首帧和接下来
100 帧平均毫秒。先跑普通 ColorMatrix，再跑 sRGB → Display P3。含提交和读回，不含创建位图及上下文。
两种位数、改前改后基准都是退出 1。沙盒拦下优先级调整和进程间放句柄，未提权，未绕过。
原命令继续执行时的输出如下。没有 1080p 数字，不能判断 GPU 上普通路径有无回退。

~~~text
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
info:  Failed to set Metal cache path, fallback to system default
err:   Not a DXMT adapter
err:   Not a DXMT adapter
device/factory	00000000
device/hardware	80070057
device/warp	80070057
device/context	80070057
result	80004005
END
~~~

另用临时的 measure.c 测无颜色管理的 ColorMatrix，预热一组，每组 50000 次 fx_versions、
fx_init、fx_operation 和补上 return。只计 CPU 准备工作，没有编译或画图。以下依次为 64 位改前和改后、
32 位改前和改后。中位数分别为 300.424 → 300.326 ms、322.059 → 317.791 ms。

~~~text
 300.424 302.323 301.543 298.472 297.608 ms size=1229
 299.572 299.675 302.474 300.326 302.276 ms size=1229
 321.671 322.059 322.900 324.432 321.233 ms size=1229
 315.832 317.791 322.088 319.189 311.891 ms size=1229
~~~

## 待真机

1. 先看 srgb display、wic display、exif2 srgb 和 precision。是否只缺一端时自动补 sRGB？
   目前只缺一端仍返回 E_NOTIMPL。坏配置要分开看创建、设值和绘制在哪一步拒绝。
2. 对照 black 的各个意图。绝对色度按 wtpt 调白点。矩阵配置感知意图一侧有 bkpt 时用固定 D50 的
   线性黑点补偿。何时自动补偿、是否从曲线估黑、混合意图的次序待真机。三种 Quality 当前共用一套表和线性采样。
3. 灰度输入暂取红通道，输出复制 Y 经反查后的值。核对灰度带色输入、透明像素、scRGB 越界、
   窄范围端点、PQ 的绝对亮度与 scRGB 白电平。目前 PQ 只按 ST 2084 归一化。
4. 核对显式精度在最后一层与中间层的区别、半格取整、是否夹紧以及不支持时的实际失败码。
   有设备时在本工作区根目录运行 `bash target-cx/color/gpu.sh`，首行给出新目录。
   脚本用前后两份 DLL 分开跑基准、precision 和 srgb display。脚本只做了语法检查。

## 第五轮，先读 Windows 2025 x64 答案

依据本轮回传的 windows-2025-x64.txt.gz（51979 行，含段头和退出信息）。先按题名分组，
只把有 EndDraw 的颜色行当作一次作答。压缩包里 precision 至 wic 有 20 个 exit 0，
exif1 在 wic 配对中断，exif2 到了 END，未记录退出码。没有 DXGI 和 Simple 作来源的整段，
也没有坏配置的创建结果。下文的点号从 0 起。

- precision 每个格式、每组的六行去掉题名后只有一种值。半浮点第 2 组点 11
  都是 38a8380036b03c00，第 0 组点 3 都是 afffb000b0003c00。
  这条 RGBA32F 输入的 ColorMatrix 链在转目标以前保留浮点，不强制逐层夹紧或舍入。
  support/0/0 为 0，1 至 5 为 1。create/scrgb 成功，空间 2，长度 964，原先生成的是 524。
- lut/lut、g22/g22 的半浮点点 8 和 9 能区分网格。质量 0 的 .001 约为
  3/256 × 17/255，.003 约为 11/256 × 17/255，.05 仍约为 .05。
  质量 1 的 lut/lut 则是 7/256 × 8/255、23/256 × 8/255，.05 约为 .04852。
  先试每轴 16、32 点，整个变换合成八位表，在相邻格间三线性采样。lut/display
  的点 8、9 是检验多轴插值的好题。配置自身的两张 3³ 表每个输出只依赖一个轴，
  四面体和三线性在这种表上等价，不能用它们断定 ICC 内部用哪一种。
- 质量 2 的 g22/g22 点 8 是 0、0、.0011702，.04 变 .036591。
  .04 的 2.199 次幂约 .000842，反查首段斜率约 43.5，符合在 0 和 1/1023
  之间连线。先试 1024 点、16 位曲线，分段做矩阵和表。p1 的零反查约 .09088，
  是平台右端；p2 的 0 得 0，.012 附近要跨反查表两个节点插值，p2/p2 黑色约 .03311。
  p4/p4 黑色约 .001302。t256 和 t4096 接近 p0，保留采样表的差异。
- 点 1、2、14、15 对照两种 AlphaMode，1 先除再变换再乘，.001 仍参与，透明黑最后为零。
  模式 2 直接变换，透明黑经 p1 也能有非零 RGB。灰度源看红，灰度目标三道相同。
  两端同一标准空间直通，点 13 保留 1.5、−.25。标准空间互转在双感知意图下夹紧，
  其余组合分别看质量。低两档查表夹输入，质量 2 的 scRGB 输入能带负数过矩阵，
  输出也能越界，ICC 曲线和 CLUT 在端点截止。
- black 和 g22 的 bkpt 不同却没有 .02 的偏移。black/black 源 0 目标 1 的黑色约 .076，
  反过来中灰变暗。g22/lut 和 black/lut 都只在源 0 抬黑，lut/g22 只看目标 0。
  对应 ICC 感知参考黑（XYZ 约 .00336、.00347、.00287），矩阵一侧独立进出，
  两端抵消；v2 和 v4 都见到。意图 1、2 在这些题中相同，3 分别按两端白点处理。
- unset、exif1 对照 srgb，wic 对照 display，exif2 接近 adobe。DXGI 0、1 能走标准空间
  直通或双感知互转。其余要用配置字节时，质量 0、1 遇到无配置的 DXGI、Simple
  都在 EndDraw 报 80070057，质量 2 全部能画。scrgb/dx0 的 −.25 得 −3.2285，
  是 sRGB 负半轴线性延伸。dx2、3、14 黑白映到窄范围，dx12 和 simple2 的白约 .48584，
  对应 ST 2084 的 80 cd/m²。

### 按题核对

[0253](../../base/wine-patches/0253-d2d1-precision-chain.patch) 保留原来的设备能力检查。
当 ColorMatrix 直接接 RGBA32F 位图时，五档都让逐像素链继续合并。合并时没有中间贴图，
要分开时沿用输入的 RGBA32F。最后按目标格式写出，BGRA8 在这一步夹紧，RGBA16F 保留越界。
题目无法分辨 Windows 合并了指令还是用了浮点贴图。其他输入格式、强制缓存和自定义变换沿用原来的选择。

[0254](../../base/wine-patches/0254-d2d1-color-quality.patch) 按上面的观察分路。缓存键增加质量，
区分带 ICC 的标准空间与没有 ICC 的 DXGI。颜色配置仍由本项目生成，scRGB 把末尾补零并写回长度。
审查了所有 create 行，原来只有 scRGB 长度不同，成功码没有不同。完整的重复题名没见到两份有分歧的答案。
一条 create/dx12 夹了「!! 退出码 124」，exif1/wic/0/2/2/1/2 在第六个 SetValue 后夹了退出信息，
都没有拿截断部分补答案。按循环推算另有 7 个题名在已跑完的来源里找不到，分母只算实际有结果的行。

1. 质量 0、1 的 RGB 表是 RGBA8 UNORM 的 16³、32³，灰度源单独用 256、1024 点一行。
   合成表包含源曲线、PCS、目标曲线和配置中的 CLUT。取 srgb、scrgb、display、gray、lut、ab
   作来源，半浮点、AlphaMode 2、质量 0 和 1 共 3264 行。依次只改变格数或插值方式，
   同一套算式三线性 3264 行对，改成 17³、33³ 对 2393 行，原格数改四面体对 2045 行。
   这能区别最后采样的合成表。ICC 内部独立的 CLUT 仍需非可分的题。
2. 三档共用 1024 点曲线，主曲线节点先舍入到 16 位归一化值，以浮点保存。
   g18、g22、p0 反查为幂 1/g。p1 在 0 取 −b/a。p2 在低于或等于偏移 c 的节点取 0，
   其上用 ((y−c)^(1/g)−b)/a。p3、p4 和采样表按正向曲线二分 24 次，
   饱和端点单独处理。反查结果再在相邻节点间线性插值。这些是能解释十六点的参数，
   没有从答案证明 Windows 也做了 24 次二分或使用同种纹理。
3. 质量 2 用独立的曲线、矩阵、原网格。ICC 一侧走曲线的端点夹紧。
   scrgb 和 DXGI 1 的线性 RGB 能越界，DXGI 0、2、3、17 和 Simple 0 用 sRGB 延伸，
   Simple 1 线性，DXGI 12、14 和 Simple 2 用 ST 2084。输入是 DXGI 或 Simple 时按相反次序解码，
   只依据公开传递函数，缺这一向的 Windows 答案。DXGI 2、3、14 输出再乘 219/255 加 16/255。
4. 对矩阵和灰度 ICC，源 0 把 XYZ 映到感知参考介质，目标 0 做反向，其他意图不做这步。
   一端的比例是 1−黑/白，偏移是黑，3 用介质白/参考白、无偏移。相同的两端抵消。
   lut/g22 点 4、8 能区分顺序，从参考黑减回来的负 XYZ 先归零，再乘目标矩阵。
   两档合成表的 scRGB 同其他矩阵配置，质量 2 线性 scRGB 在 3 用 D65 原色矩阵。
   display/dx1 的绝对色度也会截去负 Z。不同意图各管各端，不能用一端覆盖另一端。
   没有试过带多份意图表的配置。
5. 由 g22/dx1 三原色在非主通道的残差核对 Bradford 白点，浮点适应用 (.96422,1,.82521)，
   标签里的 D50 仍按 ICC。srgb/dx1、exif2/dx1 的相对色度三原色乘回 XYZ，结合 lut 目标
   的交换轴输出，按 s15Fixed16 拟合矩阵。Exif 2 绿色一列有多解，沿用公开原色。
   display 与 wic 作来源的 1920 对、srgb 与 unset 的 1920 对、lut 与 ab 的 5950 对
   都逐字相同。exif1 作来源能与 srgb 对照的 638 对也逐字相同。

### 离线分数

[离线题](../../tools/nt-answers/d2dcolor2-fit.c) 和真机题共用 [16 点](../../tools/nt-answers/d2dcolor2-points.h)。
直接包含打过补丁的 effect_icc.h 和 keainie_icc.h。标准输入只读题名。两档低质量只生成会取的邻居，
与上传共用 cm_node，按近黑点把插值权重的小数截到八位。质量 2 的 cm_convert 按 cm_shader 的顺序
算曲线、三维表和矩阵，CPU 用双精度插值，GPU 的 SampleLevel 交给硬件。最后按答案的半浮点向零取整。
CPU 假定设备、创建特效、设置属性和读回成功。它没有执行这些接口，不能预测设备故障。

在本工作区根目录用 target-cx/Makefile 的 fit 规则，clang -O3 -Wall -Wextra -Werror，
包含目录依次为 target-cx/new/include、target-cx/new/dlls/d2d1、tools/nt-answers。
在 target-cx 中，keys 为 win64.txt 中有 end= 的七段题名，按来源、目标、两端意图、质量排在一起。
运行 `./fit <keys >our/fit.txt`，再运行 `python3 -I cmp.py 1 0.004 fit`。
下面是按 cmp.py 输出各堆分子、分母相加的结果。原来 12 份样本只替换颜色、precision 和
create/scrgb，其他 355 项沿用回传的旧实测（含分段重复的创建、位图和设备支持项）。
全量颜色去重后有像素的 41893/41967，拒绝绘制的 9160/9160。所有数字都在同一批拟合题上算。

~~~text
orig.cmp all 8148 25550
orig.cmp color 7774 25148
orig.cmp create 319 330
orig.cmp precision 19 36
new.cmp all 25513 25550
new.cmp color 25111 25148
new.cmp create 330 330
new.cmp precision 36 36
fit.cmp all 51053 51127
alt0.cmp all 3264 3264
alt1.cmp all 2393 3264
alt2.cmp all 2045 3264
~~~

| 质量 | 对上 | 差异 |
|---|---:|---:|
| 0 | 17007 / 17043 | 36 |
| 1 | 17007 / 17045 | 38 |
| 2 | 17039 / 17039 | 0 |

剩下 74 行均为两端绝对色度。72 行来自 g22、p0、p1、p3、t256、t4096 到 srgb、
exif1、unset，质量 0、1，两种 alpha。点 5 的红通道真值 .188232421875，离线 .1842041015625，
差 .0040283203125。另两行都是点 1 的绿色差 2。没有按题名修色或扩大容差。

~~~text
p0/exif2/0 23/24 p0/exif2/0/3/3/2/1 点1 道1 032cde80 042ede80
t4096/exif2/0 23/24 t4096/exif2/0/3/3/2/1 点1 道1 032cde80 042ede80
~~~

### 短题和复测

[无参数的短题](../../tools/nt-answers/d2dcolor2.c) 在一个设备上问 47 组，每组 12 行，
另问全部创建、支持和精度。带来源、来源和目标或 precision 的用法不变。
[答案](../../tools/nt-answers/d2dcolor2/windows-2025.tsv) 的 648 行都能在回传文件里逐字找到。
两种位数共 1296 行，包含两类已知偏差。没有显卡，未验证半分钟目标。
[d2d.sh](../../tools/nt-answers/d2d.sh) 暂用老显卡样本能覆盖的 208 分作底，等第一次实测再提高。
[d2dscore.py](../../tools/nt-answers/d2dscore.py) 逐道比较，八位允许差 1，半浮点允许
.004 × max(1,|真值|)，给纹理过滤和量化留约一格八位的差。Map、Unmap 等返回码严格比。
短题离线算出的 601 项中 596 项对，其余 46 项沿用原实测可得 642/647。另试过错码、截断、
超出容差和刚好在容差内的行。

~~~text
rows 648 unique keys 648 not in source 0
642 647
score boundary checks OK
~~~

### 编译、边界和快慢

沿用上轮工作区 MinGW 的头文件适配、导出表和日志替身，改前用本轮开始的 Wine 树，
改后用 target-cx/fifth/src 和 inc。两种位数都编了 DLL 和短题。所有构建均用 nice make -j 4，
三个 Cargo 开关为 0，CARGO_TARGET_DIR 指到本工作区 target-cx。
[无设备题](../../tools/nt-answers/d2dcolor2-test.c) 用 clang -O1、
-fsanitize=address,undefined,float-cast-overflow、-fno-sanitize-recover=all。
对每个样本逐字节截断、异或 255，变异样本过解析和抽点。另给完整的灰度、矩阵、两种格点表
按上传长度分配内存，实际生成两档合成表。离线题也在同一组消毒器下跑了短题。
没有消毒器报错。向 0252 后的四个原文件副本按序打补丁，patch -p1 -F 0 后逐文件比较。

~~~text
short 497
offset 504
missing 476
truncated=35917 mutated=35917
red -> P3 0.917484 0.200353 0.138601
END
0253 + 0254 replay identical
x86_64 d2d1.dll color.exe OK
i686 d2d1.dll color.exe OK
51127 predictions identical
~~~

target-cx/fifth 的 before.c、offline.c 用原属性和上下文，换成计数用的纹理、视图和能力查询。
底座使用 cx-things/rt，KEAINIE_BASE_HEADLESS=1，KEAINIE_HOME 为工作区新建的
target-cx/fifth/home，KEAINIE_BASE_HOME 在它下面。沙盒拒绝调优先级和跨进程放句柄，
没有提权或改用其他方式。原命令继续执行，两种位数改前改后的无设备程序都退出 0。
初次检查发现低质量把常量数组缩到了 6，公共声明仍会访问 6 到 9，已保留公共声明要求的长度再编。
没有跑整仓检查或真显卡画图。

~~~text
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
info:  Failed to set Metal cache path, fallback to system default
~~~

用底座 D3DCompile 编本项目生成的 ps_4_0 和 vs_4_0。按本项目 base/d3d12/dxil/shex.h
的长度和编号数自写着色器的 DXBC，含 ret，不计声明。下列为改前默认质量，随后是改后
sRGB → Display P3 三档、Best 的 LUT → Display P3、Display P3 → LUT、LUT → LUT。
每例三次用相同内容重建上下文，uploads 依次是三次上传张数。另测过灰度、线性空间、PQ、窄范围和换槽，
13 组都编过。实际的 CreateColorContext 也查了 scRGB 长度。precision 另接一个 RGBA32F 位图，
查五档合并和设备拒绝五档时的失败路径。

~~~text
case 1 compile=00000000 uploads=0 ops=83 samples=7 decl=8,0,0
vs ops=11 samples=0 decl=3
case 0 compile=00000000 uploads=1 ops=31 samples=2 decl=8,0,0
case 1 compile=00000000 uploads=1 ops=31 samples=2 decl=8,0,0
case 2 compile=00000000 uploads=1 ops=80 samples=7 decl=8,0,0
case 3 compile=00000000 uploads=2 ops=111 samples=11 decl=9,0,0
case 4 compile=00000000 uploads=2 ops=103 samples=11 decl=9,0,0
case 5 compile=00000000 uploads=3 ops=126 samples=15 decl=10,0,0
scrgb size=964
live=0
precision 0 format 0
precision 1 format 0
precision 2 format 0
precision 3 format 0
precision 4 format 0
precision 5 format 0
precision fused=5 unsupported=5
END
~~~

[1080p 题](../../tools/base-bench/d2dcolorspeed.c) 每帧切换输入，按 1920 × 1080 个像素、
AlphaMode 1、双感知、全屏无裁剪估算。首帧和后续的像素指令数相同。改前 case 1 的上传为 0
是因为先跑的 case 0 已建过同一张表。单独冷启动时改前传 256 KiB，改后质量 0、1、2
分别传 16、128、64 KiB，连续命中不再传表。后续同一特效复用着色器。

| 每帧 | 颜色一趟指令 | 颜色一趟采样 | 含最终复制的像素指令 | 含复制采样 |
|---|---:|---:|---:|---:|
| 改前 | 172108800 | 14515200 | 246758400 | 16588800 |
| 改后 0、1 | 64281600 | 4147200 | 138931200 | 6220800 |
| 改后 2 | 165888000 | 14515200 | 240537600 | 16588800 |

复制着色器静态共 60 条、两次采样。按本题无源矩形走 else，计 if 和 endif，跳过未选分支及 else
指令，估计每像素 36 条、一次采样。两趟另有 2 × 3 × 11 条顶点指令。
这里按每条 SampleLevel 算一次，未展开纹素数，也未计清屏、读回和驱动编译优化。不能由此推出 Metal 耗时。

CPU 准备默认质量，计 fx_init、fx_operation、追加返回和放引用。build 每组 10 次清缓存重建，
hit 每组 10000 次命中。只用替身计上传，不含编译、GPU 或读回。每次微秒的中位数，
64 位建表 13450.590 → 9726.830，命中 10.347 → 9.420，
32 位建表 62341.110 → 50414.390，命中 10.983 → 10.296。以下依次为 64 位前后、32 位前后。

~~~text
build us 13407.720 13507.430 13450.590 13447.250 13566.810
hit us 10.409 10.327 10.350 10.312 10.347
build us 9726.830 9728.500 9722.970 9708.520 9761.960
hit us 9.420 9.400 9.426 9.362 9.482
build us 62341.110 62236.610 62450.610 62382.990 62186.830
hit us 10.994 10.988 10.983 10.960 10.957
build us 50292.810 50327.860 50414.390 50740.520 51105.050
hit us 10.811 10.296 10.303 10.142 10.198
~~~

### 下一次问真 Windows

1. 用一个只有 (1,1,1) 顶点非零的 2³ CLUT，在三个分量不相等的格内点问质量 2。
   三线性应给三分量乘积，四面体应给最小值。再给 A2B0、1、2 和 B2A0、1、2 不同内容，分开问意图。
2. 保持原输入，另加透明但 RGB 非零、alpha 为 1/65536 的点，问两种 alpha。将 DXGI、
   Simple 放在来源，另问坏配置，确认失败阶段和返回码。
3. 用 BGRA8、RGBA16F 作输入，第一层强制缓存或加不能合并的邻域效果，再做精度放大题。
   还需要实机核对短题两种位数的耗时、像素分数和基准首帧、后续帧。
