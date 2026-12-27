# Direct2D 的图形运算（B151，第一轮）

[第二轮实测和补题](d2dgeom2.md) 记录 0110～0119。两种位数各对 13392 / 13483，以下保留第一轮的记录。

依据 Microsoft Learn 的 [Geometries Overview](https://learn.microsoft.com/en-us/windows/win32/direct2d/geometries-overview)、
[ID2D1Geometry](https://learn.microsoft.com/en-us/windows/win32/api/d2d1/nn-d2d1-id2d1geometry)、
[ID2D1PathGeometry](https://learn.microsoft.com/en-us/windows/win32/api/d2d1/nn-d2d1-id2d1pathgeometry)、
[ID2D1PathGeometry1](https://learn.microsoft.com/en-us/windows/win32/api/d2d1_1/nn-d2d1_1-id2d1pathgeometry1)、
[ID2D1GeometrySink](https://learn.microsoft.com/en-us/windows/win32/api/d2d1/nn-d2d1-id2d1geometrysink)
和 [D2D1_STROKE_STYLE_PROPERTIES](https://learn.microsoft.com/en-us/windows/win32/api/d2d1/ns-d2d1-d2d1_stroke_style_properties)。
离线按公开接口和规格写，页名和链接未联网核对。
来自 [特效那一轮](d2deffects.md) 之后的 GetBounds 缺口。

**2026-12-27 问了真 Windows（Server 2025，64 位）**：13483 题对 9593，两种位数一样。答案在
[d2dgeom/windows-2025.tsv.gz](../../tools/nt-answers/d2dgeom/windows-2025.tsv.gz)。差得多的是负线宽（真的照画，我们答错误，
600 多题）、描边扩出去的轮廓、切线的起点、弧的边界（差千分之一）、NaN 和无穷（真的四种都答成功）。
真 Windows 自己过不了随机路径那份「并＋交＝A＋B」（六万对里 11574 对不成立，最大差 1503），所以那份只能证明我们自己没错，不能当答案。
真显卡上两张画都画得出来，非透明的点 1620 对 1690。paint.net 过了这一关，下一处停在动画库。

## 两台机器各跑一条

- 真 Windows 把工作区的 `target-cx/geom/windows-d2dgeom.zip` 解到空目录，在那里用命令提示符运行
  `windows.cmd`。包里有四个 exe 和批处理，没有 DLL。回传 d2dgeom 和 d2dgeomdraw 各自的 x86_64、i686 四份 TSV。
  看最后的 OK。主卷不需要显卡，空地址题在无窗口子进程里，单题最多等 15 秒。Windows 批处理尚未在真机试过。
- 有显卡的 Mac 在本工作区根目录运行 `bash target-cx/geom/gpu.sh`。第一行是新目录，回传里面两份 TSV 和 err。
  只在新 C 盘的题旁放 DLL，不换运行时。用底座无窗口模式，只画离屏目标。
  先看 device/hardware 和 device/context 是否都为 00000000。回落到 WARP 要另记。

回传后在仓库根运行，32 位把两处 x86_64 换成 i686。

~~~sh
python3 -B tools/nt-answers/d2dgeom.py d2dgeom-x86_64.tsv target-cx/geom/x86_64-all.tsv
~~~

[显卡题](../../tools/nt-answers/d2dgeomdraw.c) 复用 d2dpixels.h。64×64 BGRA8，第一张从矩形挖掉椭圆，
第二张把椭圆描宽 4。各自写到新路径、关闭、FillGeometry、读回。核对路径和绘制返回码、非透明像素数、首个非透明点和 64 个样点。
整图散列只用来认完全相同的图，不能当作误差。

## 题和判卷

[纯 C 主卷](../../tools/nt-answers/d2dgeom.c) 用 MinGW-w64 编。手动重编的参数如下，题和显卡题分开。

~~~sh
x86_64-w64-mingw32-gcc -O2 -static -Wall -Wextra -Werror d2dgeom.c -o d2dgeom.exe -ld2d1 -ldxguid -lole32
x86_64-w64-mingw32-gcc -O2 -static -Wall -Wextra -Werror -Wno-unused-function d2dgeomdraw.c -o d2dgeomdraw.exe -ld2d1 -ld3d11 -ldxguid -lole32
~~~

题名依次是图形、组号、方法。20 个输入包括矩形、椭圆、圆角矩形、自交、同向双环的奇偶和非零填充、
开口、三次接二次、旋转大弧、空心、跳过描边和强制圆角、组、变换路径、空路径及六类退化图形。
组号 0～5 的容差依次为 0.25、0.25、0.01、2、0、−1。第 1 组的矩阵是 (1,0.25,−0.4,1.5,3,−2)。
比较与组合按接口只变换第二个图形，第二个图形固定为奇偶双环。每组查 5 个点、5 个距离、两种简化、四种组合及越界枚举。
描边号 0 用默认样式，1～3 换线头和线角，4～7 用四种预定义虚线，8 用自定数组，9 和 10 问负线宽和零线宽。
路径另问 Stream 和新版按段量长。null 各选六类的一个实例，序号见 missing，值是等待结果和进程退出码，后者也可能是异常码。

[比对脚本](../../tools/nt-answers/d2dgeom.py) 检查 END、重复题、缺题和返回码。数字印六位有效数字。
路径和网格在第一列题名后，依次印调用结果、回读结果、段数（闭合边也算，网格数三角形）、面积、左上右下、
100 个格点，最后一列逐点。F 是填充规则，S 是段标志，M、E 带起止方式，L、Q、C、A、T 分别是直线、二次、三次、弧和三角形。
路径回调原样抄到新路径，以 0.005 容差读面积和点。网格由题自己按叉积求面积和覆盖。
格点从 (−5.37,−6.19) 起横竖每隔 4，先横后竖。回读失败单列。

逐点和段数只要求直线结果一致。坐标留六位打印误差和 0.0001 绝对误差，曲线细分额外按组容差初筛，
网格和路径面积按外框周长乘容差，独立面积和长度分别用 100 倍和 8 倍容差。格点有一处不同也列出。
这些是筛查尺度，未用真机调过。直线起点、方向、三角形顺序不同也会列出。

## 补丁

在已有 0104 的同版 Wine 根目录，按文件名顺序用 patch -p1 应用 [base/wine-patches](../../base/wine-patches) 中这五份。
本工作区 cx-things/wine 已应用。补丁按 LGPL-2.1-or-later，题按 MIT。

| 号 | 依据和改动 |
|---|---|
| 0105 | 按 Stream 和接收器的段类型，在拆分自交前保存原始段、控制点、弧参数、开闭和标志。 |
| 0106 | 按 Simplify、GetBounds 和弧长接口遍历六种图形。先合成矩阵，再解两个坐标导数的零点。弧按 [SVG 2 椭圆弧实现说明](https://www.w3.org/TR/SVG2/implnote.html) 换成中心和两根轴，驻点限制在扫过的角度内。 |
| 0107 | 按 FillMode 计有向穿越，参考 Vatti《A generic solution to polygon clipping》（1992）。顶点和边交点切成水平带，同横坐标一起改绕数。两个内部标志决定保留哪些区间，同时求面积、关系、三角形。抵消水平接缝后沿有向边拼轮廓。 |
| 0108 | 按 Close 的要求封好路径。复杂轮廓回读改用同一套填充网格，单个直线三角形保留原索引流程。补释放每个图的 vertex_types。 |
| 0109 | 参照 [SVG 2 描边形状](https://www.w3.org/TR/SVG2/painting.html#StrokeShape)。在图形本地偏移半线宽，补线头和连接，虚线按线宽走，最后施加世界变换。Widen、扩边、命中共用这些多边形。 |

拉直的依据是线性插值余项上界 max‖P″‖ h²/8。三次的二阶导在两端之间线性变化，椭圆弧用两根变换后轴长之和界定。
拉直预算不够就返回失败。GetBounds 不靠细分。矩形和椭圆的边界、面积、填充命中及默认实线扩边、命中不分配内存。
椭圆支撑宽度取两根轴在该坐标投影的平方和开根；面积乘矩阵行列式绝对值。
默认实线的椭圆命中按 Xia、Wang、Sheu《S-lemma with equality》把单位圆上的距离问题化为三阶行列式是否能为正，只验一个局部极大点。

## 本机验证

用工作区里的 Wine 源文件和 include，按 [上轮单独构建](d2deffects.md) 的办法用 widl、dlltool 和 MinGW 链接。
用 nice make -j 4，三项 Cargo 开关为 0，目标和临时目录都在 target-cx。i686 的 DLL 用 -msse2 -mfpmath=sse。
本地辅助文件提供接口号和空调试通道。这不是完整 Wine 构建。重放和编译材料保留在 target-cx/geom，未提交二进制。
两份主卷均用本机底座，KEAINIE_BASE_HEADLESS=1，KEAINIE_HOME 和 KEAINIE_BASE_HOME 指向新目录。没有运行仓库全套 Rust 和安装检查。

~~~text
target-cx/geom/x86_64/d2d1.dll: PE32+ executable (DLL) (console) x86-64, for MS Windows
target-cx/geom/i686/d2d1.dll:   PE32 executable (DLL) (console) Intel 80386, for MS Windows
base/wine-patches/0105-d2d1-stream.patch OK
base/wine-patches/0106-d2d1-curves.patch OK
base/wine-patches/0107-d2d1-scan.patch OK
base/wine-patches/0108-d2d1-close.patch OK
base/wine-patches/0109-d2d1-stroke.patch OK
一致
~~~

从原文件重放后逐份 cmp。geometry.c 搜 E_NOTIMPL 从 55 处到 0 处。第一次回读曲线时底座退出 253，
改用 0108 的网格后重跑至 END。两份主卷互比和独立检查的输出如下。四种面积关系只查未变换第二图形的组，
椭圆按细分网格面积核算。这里只比本机两种位数。

~~~text
共 13483 题，差异 0
x86_64 网格与轮廓格点一致 120 面积最大差 0 四种布尔面积检查通过
i686 网格与轮廓格点一致 120 面积最大差 0 四种布尔面积检查通过
比对脚本能识别面积、边界、格点和段数差异
~~~

主卷的几行原始输出。

~~~text
rect/0/bounds	00000000 0 0 20 16
rect/0/area	00000000 320
cross/0/area	00000000 160
hole/0/area	00000000 240
wind/0/area	00000000 320
open/0/length	00000000 56
curve/0/bounds	00000000 -0.392305 0 20.3923 20.5455
arc/0/bounds	00000000 0 -5.2534 22.7101 12
group/0/area	00000000 172.613
~~~

`d2dgeom.exe bench` 用 QueryPerformanceCounter 量 20 万次同一组带变换的 GetBounds、ComputeArea、FillContainsPoint。
依次是 64 位改前、64 位改后、32 位改后，每行中间是累计返回码。单次实测。旧椭圆有接口没做，不能据此算等价加速比。

~~~text
rect 200000 00000000 65.8933 ms
ellipse 200000 80004001 3932.72 ms
rect 200000 00000000 22.2685 ms
ellipse 200000 00000000 10.847 ms
rect 200000 00000000 265.133 ms
ellipse 200000 00000000 211.394 ms
~~~

`d2dgeom.exe stress` 从 0x151d2d 起，三遍重放同样的两万对路径。每条 3～8 个点，混入退回起点、三次和弧，
两种填充、开闭。交并结果由接收器按鞋带公式求面积，查并＋交＝A＋B、交不大于较小输入，绝对误差上限 0.001。
另验每对第一条的 1～5 宽描边返回码、有限面积和非空。最初 12 对失败，转为 float 后多条带可能落到同一行，
水平边按重数逐一配对后通过。heap 是 HeapWalk 的进程堆忙块字节数，预热期增长，末段稳定；没有测整个 Mac 进程常驻内存。
以下先 64 位再 32 位。

~~~text
pass=3 pairs=5000 bad=0 max=6.96076e-05 heap=929926
pass=3 pairs=10000 bad=0 max=6.96076e-05 heap=929926
pass=3 pairs=15000 bad=0 max=6.96076e-05 heap=929926
pass=3 pairs=20000 bad=0 max=6.96076e-05 heap=929926
pass=3 pairs=5000 bad=0 max=6.96076e-05 heap=623928
pass=3 pairs=10000 bad=0 max=6.96076e-05 heap=637336
pass=3 pairs=15000 bad=0 max=6.96076e-05 heap=637336
pass=3 pairs=20000 bad=0 max=6.96076e-05 heap=637336
~~~

为区分进程堆预热和图形对象泄漏，又用同一批目标文件单独链接计数版 DLL。
MinGW 链接器的 --wrap 只计 DLL 经 malloc、calloc、realloc、free 的未释放块数。
每种位数各跑一遍两万对，起点 129，每 5000 对回到 129。计数版没有放进交付的 DLL。
以下是两份 ledger 日志的末两行，先 64 位再 32 位。

~~~text
pass=1 pairs=20000 bad=0 max=6.96076e-05 heap=808204
live=129 delta=0
pass=1 pairs=20000 bad=0 max=6.96076e-05 heap=503835
live=129 delta=0
~~~

`d2dgeom.exe limits` 依次把 NaN、正负无穷和 FLT_MAX 放入曲线控制点及矩阵，另以 FLT_MIN 要求拉直。两种位数输出相同。

~~~text
limit 0 close=80070057 bounds=80070057 simplify=8007000e
limit 1 close=80070057 bounds=80070057 simplify=8007000e
limit 2 close=80070057 bounds=80070057 simplify=8007000e
limit 3 close=8007000e bounds=80070057 simplify=8007000e
~~~

沙盒拒绝了调度优先级、跨进程句柄操作，Metal 缓存路径也没设成。原命令继续执行，没提权。
显卡题两种位数都只到创建设备，没得到像素。

~~~text
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
info:  Failed to set Metal cache path, fallback to system default
err:   Not a DXMT adapter
device/factory	00000000
device/hardware	80070057
device/warp	80070057
device/context	80070057
END
~~~

## 限制和要问真 Windows 的事

- 扫描求交最坏为平方量级，双精度插值仍有舍入误差。嵌套最多 64 层，命令、顶点、事件和输出边各有 1048576 的上限，扫描比较和活动边合计约 3200 万次。Close 的绘制网格受原有 16 位索引限制，按每三角形三个顶点存，超过 21845 个三角形会失败。
- 复杂路径填充在 Close 时按 0.25 细分，放大后边缘可能变化。Simplify 允许曲线时保留贝塞尔，弧仍给折线。原来的直接 DrawGeometry 描边渲染没有重写，尤其原生弧的绘制和新查询可能不同。特殊描边变换模式和奇异矩阵仍需单测。
- 需要真机确定空图的边界和切线、相切和相等时的关系、边上的命中、零宽退化轮廓、闭合虚线接缝、负数及零容差、越界枚举、空地址的异常或返回码。当前比较按有面积的区域判关系，非正容差按 0.25 处理。尚未验证与真机相符。
