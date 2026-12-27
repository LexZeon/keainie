# Direct2D 颜色配置和特效精度（B151 第四轮，2026-12-27）

依据 [d2dprops](../../tools/nt-answers/d2dprops/windows-2025.tsv) 的六项属性、
[d2dcolor1](../../tools/nt-answers/d2dcolor1/windows-2025.tsv) 的上下文、
[d2dround2](../../tools/nt-answers/d2dround2/windows-2025.tsv) 的标准空间和
[上轮末尾的两处失败](d2deffects.md)。ICC 按 ICC.1:2010 第 7 至 10 章。
公开接口按 Microsoft Learn 的 Color management effect、ID2D1ColorContext1、
DXGI_COLOR_SPACE_TYPE、D2D1_BUFFER_PRECISION、IsBufferPrecisionSupported 和
Controlling precision and numerical clamping。离线工作，没有联网复核。本轮的新题还没有 Windows 答案。

**目前测到**两种位数的属性、格式选择、表的复用和着色器编译。硬件和 WARP 都没建成设备，
没有测到新效果的 EndDraw、像素或 1080p 耗时。没有复测原先退出的软件。

## 怎样问真 Windows

本工作区的 `target-cx/color/windows-d2dcolor2.zip` 解到空文件夹，运行 `d2dcolor2.cmd`，
回传目录里的 `d2dcolor2-*.tsv`，空文件和没到 END 的也留着。包里只有两种位数的题、基准和批处理。
[批处理](../../tools/nt-answers/d2dcolor2.cmd) 每个来源单开进程，遇到异常继续下一段。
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
