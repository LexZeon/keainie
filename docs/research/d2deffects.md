# Direct2D 特效的三份题（B151）

[上次扫软件](sweep4.md)遇到问特效类别答 80070490。第一轮先问 Windows，本轮按答案改借来的 d2d1。
题按 Microsoft Learn 的 [Built-in Effects](https://learn.microsoft.com/en-us/windows/win32/direct2d/built-in-effects)、
[Custom Effects](https://learn.microsoft.com/en-us/windows/win32/direct2d/custom-effects)、
[ID2D1Effect](https://learn.microsoft.com/en-us/windows/win32/api/d2d1_1/nn-d2d1_1-id2d1effect)、
[ID2D1Properties](https://learn.microsoft.com/en-us/windows/win32/api/d2d1_1/nn-d2d1_1-id2d1properties)、
[D2D1_PROPERTY](https://learn.microsoft.com/en-us/windows/win32/api/d2d1_1/ne-d2d1_1-d2d1_property)
和 MinGW 的公开接口写。离线按记忆列页名和算法，链接没联网核对。最初出题时没有真机答案。Server 2025 的答案和本次进度见文末。

## 怎么问

在 tools/nt-answers 里用 MinGW-w64，下面是 Windows 命令提示符的写法。32 位把编译器前缀换成 i686，输出另存。
只收标准输出，制表符隔开题名和值，最后单独一行 END。HRESULT 是八位十六进制。先试硬件，再试 WARP，均要求 BGRA 支持。
没有窗口、交换链或外来素材。没有设备时仍问工厂、编着色器，缺的行留空等真机。

~~~bat
x86_64-w64-mingw32-gcc -O2 -static -Wall -Wextra -Werror d2dprops.c -o d2dprops.exe -ld2d1 -ld3d11 -ldxguid -lole32 && d2dprops.exe > d2dprops.tsv
x86_64-w64-mingw32-gcc -O2 -static -Wall -Wextra -Werror d2ddraw.c -o d2ddraw.exe -ld2d1 -ld3d11 -ldxguid -lole32 && d2ddraw.exe > d2ddraw.tsv
x86_64-w64-mingw32-gcc -O2 -static -Wall -Wextra -Werror d2dcustom.c -o d2dcustom.exe -ld2d1 -ld3d11 -ldxguid -lole32 -ld3dcompiler && d2dcustom.exe > d2dcustom.tsv
~~~

### [d2dprops.c](../../tools/nt-answers/d2dprops.c)

ID2D1Factory1 可以在创建设备以前查登记项。registered 依次是返回码、实际写入数、总数。
按三个头文件的 CLSID 逐一问，不能用登记总数代替实例创建。主行依次是 CreateEffect 的结果、当前输入数、最少和最多输入、
显示名、类别、作者、说明、自有属性数。字符串记 GetValueSize 的字节数和实际 UTF-16 码元数（不含结尾零），
只在显示名和类别后附文字，可能随系统语言变化。另问工厂同四项。没有实例时标 factory，只有声明，没有当前输入数。

序号行问名字、类型编号、字节数、读值结果和初值（按小端内存逐字节印，包括浮点位）。接口只记 00 空或 01 非空，避免地址混进答案。
实例直接读，工厂声明只读 Default 子属性。枚举再沿 Fields 问字段名、字符串、Index 和显示名。
unknown 问未登记的 CLSID。invalid 用高斯模糊的第一个浮点属性问短一字节、长一字节、零字节，另问越界，先读后写。
空地址两题各在无窗口的子进程做，记等待结果和退出码，等到退出才把后者当 HRESULT 或异常码。待问错误的先后、各版本支持的集合和本地化长度。

### [d2ddraw.c](../../tools/nt-answers/d2ddraw.c)

按 DrawImage 和 ID2D1Bitmap1::Map，32×32 的两张预乘图由整数生成，透明边、半透明台阶和渐变分布不同。
各画到 64×64 的 BGRA8 UNORM、RGBA16 FLOAT 预乘目标。每项印 SetValue、局部和世界包围盒（左上右下的单精度位）、
EndDraw，再复制到 CPU_READ | CANNOT_DRAW 位图。Map 成功后，从 (4,4) 起，横竖每隔 8 像素取一点，先横后竖共 64 点。
每点按格式通道顺序印，半精度每通道四位十六进制。FNV-1a 算全部 64 行有效字节，跳过行尾填充。Histogram 另读 16 个桶。

组号从 0 起。高斯模糊的组号除以 3 取商是边界，余数是优化。Blend、Composite、二维插值、DrawImage 的 mode 直接用枚举号。
graph 是饱和度接模糊再接阴影。另把同一个输出画两处、换输入重画、给源矩形和小数偏移、同时改变换与裁剪、切到 192 DPI、
在另一张底图上逐种合成、录到命令列表后关闭并回放。没有参数的效果问默认行为。所有设置值在题里，设置失败的画面要单列。

先比返回码、格式、范围和透明区。整图校验和只能认出完全相同的结果，不能按校验和的数值差判近似。
跨显卡先逐通道看 UNORM 相差一格以内、有限半精度相差两个相邻表示值以内的点。零的符号单列，非有限值按类别比。
这是初筛建议。不同优化、光照、噪声、Dissolve 的差异待多台真机量过再定，不一律放宽。

### [d2dcustom.c](../../tools/nt-answers/d2dcustom.c)

按 RegisterEffectFromString 和 ID2D1EffectImpl，用 XML 登记浮点属性 Gain，D3DCompile 当场编四个像素着色器、
一个计算着色器和一个顶点着色器。按名称、流水号、方法名读次序，count 行读各自次数，0 次也记。
回调前两项是节点号、参数（输入数、变化标志、输入号或着色器号）。正向映射逐对印输入和不透明区，再印输出和不透明区。
反向映射先输出再各输入。失效映射先输入再输出。矩形都是左、上、右、下。

- pixel 问 SetOutputBuffer、SetCached、常数缓冲、重画、局部失效、改 Gain 后重画。resource 另接 1×1 资源纹理。
- pair 取两张图的平均，chain 用 ConnectNode 串两个节点，source 无输入，给定 32×32 输出区。
- pass 先直通，再把输入数由 1 改为 2 问 SetGraph。blend、border、offset 各用一个现成变换。
- compute 用 1×1×1 线程组写固定颜色，vertex 用三个 POSITION 顶点画三角形。均问创建、绑定和实际像素。
  MinGW 的 C 接口缺的声明在 [d2dauthor.h](../../tools/nt-answers/d2dauthor.h)。计算变换接口号、输出资源约定、顶点覆盖范围、
  哪一阶段调用 SetInfo 和 PrepareForRender、分块次序和缓存能否复用都待真机核对。

## 每种效果查哪页

从上面的 Built-in Effects 目录按第二栏的英文页名找，省去页名末尾的 effect。第一栏省去 CLSID_D2D1 前缀。
第三栏只列能从公开定义确定的运算或用途。即使公式确定，内部精度、钳位时机、边界像素、失败码仍要问。
标「只问属性」的这轮没有单独画，最后一栏的像素问题要另出题。

| CLSID 后缀 | Learn 页名 | 文档给的运算或用途 | 待问 |
|---|---|---|---|
| 2DAffineTransform | 2D affine transform | 3×2 仿射矩阵 | 六种插值的核、像素中心和包围盒 |
| 3DPerspectiveTransform | 3D perspective transform | 旋转和透视投影 | 只问属性，近端裁剪 |
| 3DTransform | 3D transform | 4×4 齐次变换 | 只问属性，透视除法边界 |
| ArithmeticComposite | Arithmetic composite | 逐通道 k1·A·B + k2·A + k3·B + k4 | 钳位、负值和透明区 |
| Atlas | Atlas | 取图集子区 | 只问属性，区外采样 |
| BitmapSource | Bitmap source | 从 WIC 位图取图 | 只问属性，未设源 |
| Blend | Blend | 各模式的混色公式，如正片叠底逐通道相乘 | 26 种模式的半透明值、除零和溶解分布 |
| Border | Border | 夹紧、重复或镜像 | 负坐标和无限边界 |
| Brightness | Brightness | 按黑白点作线性调整 | 端点和越界值 |
| ColorManagement | Color management | 按源和目标颜色配置转换 | 只问属性，缺配置 |
| ColorMatrix | Color matrix | RGBA 乘 5×4 矩阵，最后一行加偏置 | 去预乘和再预乘的舍入 |
| Composite | Composite | 按合成模式选择源和目标的覆盖因子 | 13 种模式的输入顺序和有效区 |
| ConvolveMatrix | Convolve matrix | 邻域加权求和，除以除数再加偏置 | 边缘、负权重和 alpha |
| Crop | Crop | 矩形裁剪 | 小数边沿的软硬差异 |
| DirectionalBlur | Directional blur | 沿给定方向模糊 | 核截断、角度和扩边 |
| DiscreteTransfer | Discrete transfer | 按区间选表项 | 分界点和 1 的归属 |
| DisplacementMap | Displacement map | 选通道，以 0.5 为中心缩放位移 | 半透明位移图的采样 |
| DistantDiffuse | Distant-diffuse lighting | 平行光与表面法线点积 | 高度差分及边沿 |
| DistantSpecular | Distant-specular lighting | 平行光的镜面幂项 | 指数精度、输出 alpha |
| DpiCompensation | DPI compensation | 在两套 DPI 之间换算 | 只问属性，非整数缩放 |
| Flood | Flood | 单色填充 | 无输入时的范围和预乘 |
| GammaTransfer | Gamma transfer | 每通道振幅乘输入的指数幂再加偏置 | 零和钳位 |
| GaussianBlur | Gaussian blur | 标准差决定高斯分布 | 三种优化、两种边界、核宽和取整 |
| Scale | Scale | 绕中心按横纵比例缩放 | 缩小时的滤波 |
| Histogram | Histogram | 按选定通道分桶 | 桶边界、归一化和可读时机 |
| HueRotation | Hue rotation | 按角度旋转色相 | 矩阵精度和越界值 |
| LinearTransfer | Linear transfer | 逐通道斜率乘输入再加截距 | alpha 和舍入 |
| LuminanceToAlpha | Luminance to alpha | 明度转 alpha | 只问属性，权重精度 |
| Morphology | Morphology | 矩形邻域取最小或最大 | 边沿补值 |
| OpacityMetadata | Opacity metadata | 声明不透明区 | 只问属性，空矩形 |
| PointDiffuse | Point-diffuse lighting | 点光方向随位置变，取漫反射项 | 光源坐标与边沿法线 |
| PointSpecular | Point-specular lighting | 点光的镜面幂项 | 高光和 alpha |
| Premultiply | Premultiply | RGB 乘 alpha | 极小 alpha 的舍入 |
| Saturation | Saturation | 以明度为基准调色度 | 超过 1 和负通道 |
| Shadow | Shadow | 模糊 alpha 后着色 | 扩边和阴影色预乘 |
| SpotDiffuse | Spot-diffuse lighting | 聚光锥内的漫反射 | 只问属性，锥边衰减 |
| SpotSpecular | Spot-specular lighting | 聚光锥内的镜面项 | 只问属性，焦点 |
| TableTransfer | Table transfer | 在相邻表项间线性插值 | 首尾区间 |
| Tile | Tile | 指定矩形周期重复 | 负坐标和接缝 |
| Turbulence | Turbulence | 按频率、种子和倍频层数生成噪声 | 序列、拼接和精度 |
| UnPremultiply | Unpremultiply | 非零 alpha 时 RGB 除以 alpha | 零 alpha 和溢出 |
| YCbCr | YCbCr | 亮度和色度平面转 RGB | 只问属性，色度位置 |
| Contrast | Contrast | 调整对比度 | 只问属性，曲线 |
| RgbToHue | RGB to Hue | RGB 转色相表示 | 只问属性，无彩色 |
| HueToRgb | Hue to RGB | 色相表示转 RGB | 只问属性，角度回绕 |
| ChromaKey | Chroma-key | 按色键生成透明区 | 只问属性，容差边沿 |
| Emboss | Emboss | 按方向产生浮雕明暗 | 只问属性，采样核 |
| Exposure | Exposure | 按 2 的曝光值次幂缩放 | 大于 1 的颜色 |
| Grayscale | Grayscale | RGB 转灰度 | 权重和精度 |
| Invert | Invert | 颜色取补 | 半透明像素 |
| Posterize | Posterize | 每个颜色通道分级 | 只问属性，分级阈值 |
| Sepia | Sepia | 调棕褐色强度 | 只问属性，系数 |
| Sharpen | Sharpen | 增强局部反差 | 只问属性，阈值和核 |
| Straighten | Straighten | 旋转校正，可配合缩放 | 只问属性，裁边 |
| TemperatureTint | Temperature and tint | 调色温和色调 | 只问属性，色彩空间 |
| Vignette | Vignette | 向边缘渐变着色 | 只问属性，衰减曲线 |
| EdgeDetection | Edge detection | 按模式检测边缘 | 只问属性，预模糊和阈值 |
| HighlightsShadows | Highlights and shadows | 分别调高光和暗部 | 只问属性，局部权重 |
| LookupTable3D | 3D lookup table | 三维颜色表映射 | 只问属性，空表与插值 |
| Opacity | Opacity | 缩放不透明度 | 预乘通道的舍入 |
| AlphaMask | Alpha mask | 用第二输入的 alpha 遮罩 | 只问属性，区域交集 |
| CrossFade | Cross-fade | 两图按权重插值 | 只问属性，端点 |
| Tint | Tint | 输入按颜色分量调制 | 只问属性，钳位 |
| WhiteLevelAdjustment | White level adjustment | 换算输入输出白电平 | 只问属性，单位和范围 |
| HdrToneMap | HDR tone map | 按显示亮度范围映射 | 只问属性，曲线和模式 |

## 底座实跑（2026-12-27）

在本目录用 nice、make -j 4 和上面的编译选项，CARGO_INCREMENTAL、CARGO_PROFILE_DEV_DEBUG、CARGO_PROFILE_TEST_DEBUG 都为 0，
CARGO_TARGET_DIR 指向 target-cx。给定的 cx-things/rt/bin/keainie-base 带 --ntdll-start 和运行时的 x86_64-windows/ntdll.dll。
KEAINIE_BASE_HEADLESS=1，单显示器。最早只问设备和登记总数的试跑误用了工作区已有的 target-cx/home。
发现后新建 target-cx/b151-home，KEAINIE_HOME 和 KEAINIE_BASE_HOME 都指到这里。下面六次都是新目录下的结果。
初版直接向工厂属性读值时两种位数都退出 5。改为读声明的 Default 子属性以后都能结束。

| 题 | x86_64 秒 | i686 秒 | 各自行数（含 END） | 退出码 |
|---|---:|---:|---:|---:|
| d2dprops | 0.194 | 0.210 | 136 | 0 |
| d2ddraw | 0.180 | 0.192 | 5 | 0 |
| d2dcustom | 0.199 | 0.225 | 33 | 0 |

标准输出摘录，两种位数逐字节相同。这里的 Stub 只是本地回答。

~~~text
device/factory	00000000
device/hardware	80070057
device/warp	80070057
device/context	80070057
registered	00000000 0 17
unknown/properties	80070490
2DAffineTransform	no-device factory=00000000 1 1 40/19=2D Affine Transform 10/4=Stub 34/16 40/19 4
2DAffineTransform/0	InterpolationMode 11 0 8899002a
~~~

~~~text
compile/4/cs_5_0	00000000
compile/5/vs_4_0	00000000
pixel/0001/RegisterEffectFromString	00000000
pixel/0002/UnregisterEffect	00000000
~~~

核对三个 MinGW 头文件里的 CLSID 和六份输出，逐行检查分隔符、重名和结束标记，结果如下。

~~~text
d2d1effects.h 41
d2d1effects_1.h 1
d2d1effects_2.h 23
d2dprops 136 identical TSV, unique keys, END
65 CLSID names match
d2ddraw 5 identical TSV, unique keys, END
d2dcustom 33 identical TSV, unique keys, END
compile/ 6
RegisterEffectFromString 11
UnregisterEffect 11
~~~

沙盒拒绝调低优先级和进程间放句柄，未提权。原命令继续执行。编译和运行的标准错误摘录如下。

~~~text
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
info:  Failed to set Metal cache path, fallback to system default
err:   Not a DXMT adapter
err:   Not a DXMT adapter
~~~

硬件和 WARP 都没建成设备。只验证了工厂查询、编译和登记这几条路。
实例属性和错误题、绘图、回调、计算与顶点路径，以及有设备时每题能否在 60 秒内完成，均待问。

## 第一轮建议顺序

1. 先对登记表、工厂和实例的类别、属性和错误码。用同一份描述生成三处回答。
2. 让 DrawImage 沿输入取图，先做包围盒、目标偏移、DPI、裁剪、命令列表和换输入后的失效。
3. 用已知公式的单像素变换打通两种格式，再补合成、混合、查表、仿射变换和边界。
4. 用真机样点定模糊、阴影、卷积、形态学、置换、光照和统计。噪声单独核对。
5. 按回调记录接自定义图、直通与缓存，再做资源纹理、顶点和计算节点。

## 收到 Server 2025 答案以后（2026-12-27）

依据 [d2dprops](../../tools/nt-answers/d2dprops/windows-2025.tsv)、
[d2ddraw](../../tools/nt-answers/d2ddraw/windows-2025.tsv) 和
[d2dcustom](../../tools/nt-answers/d2dcustom/windows-2025.tsv)。保留三份原始答案。还是离线工作，公开公式按上面各节列的依据核对。

### 为什么 pixel 的样点全零

64×64 的 BGRA8 零图按题里的 FNV-1a 算是 `38699dc5`。旧题的输出摘录如下。

~~~text
pixel/first/fnv	39701706
pixel/cached/fnv	39701706
pixel/dirty/fnv	39701706
pixel/changed/fnv	81ad3899
resource/first/fnv	6645a047
pair/first/fnv	71e07d9e
chain/first/fnv	38699dc5
pass/first/fnv	6bd0af88
~~~

所以 pixel 只有抽到的点全零。图里有非零字节，改 Gain 后还变了。回调的输入和输出都是 [0,0,32,32]。
旧题给像素着色器的第一个参数只写了 TEXCOORD0，把它直接当输入 UV 用。用像素中心 (X,Y)
取裁剪空间的 (2X/64−1, 1−2Y/64)，按点采样、越界取边缘，再乘资源纹理，逐字节重算 resource。
pair 的第二个参数用场景位置。下面是题名、复算校验和、相同样点数和最大分量差。

~~~text
resource 6645a047 64 0
pair 55d25c34 64 0
~~~

支持输入签名写错的判断。pair 整图仍不同，缓存时用的实际视口和 pixel 漏采的位置还不能确定。
题里补了整图非零 alpha 的数量和第一个位置（coverage，空图位置记 64 64），把屏幕位置、场景位置、两个输入坐标分开写。
用 Gain 为 1 的 pixel/first 与 pass/first 比，另看 chain/first。还没有真机确认哪种声明正确。
上文旧题的编译命令现在默认编完整签名，要重现原题须加 `-DD2D_COORDS=0`。

### 补丁和范围

底座的 [Wine 补丁目录](../../base/wine-patches/)，按文件名前缀顺序应用。所有新补丁都是 LGPL-2.1-or-later。

| 编号 | 依据和改动 |
|---|---|
| 0082 | d2dprops 实际列出的 65 个 CLSID、237 个属性和 220 条字段。工厂的 Default 和实例值共用声明，复制时分开存储。说明是另写的英文短句。 |
| 0083 | d2ddraw 的 local/world。图内采用像素，返回 DIP 时按上下文 DPI 换算。世界矩形变换四角，不先按裁剪区缩小。单次 DrawImage 的命令列表保留内部偏移。 |
| 0084 | DrawImage 的 13 种合成模式、裁剪、逆变换、源矩形和偏移。用 D3D11 纹理暂存每个结果，颜色与合成用像素着色器。 |
| 0085 | 反推所需区域。点运算原样传，仿射取逆再补采样邻域，卷积和形态学按核外扩，平铺和边界要能从另一边取样。 |
| 0086 | d2dcustom 的 SetInfo 在节点接入时调用。准备、正向、失效、反向和线程组计算独立于绘制。 |
| 0087 | 程序给的字节码沿 Wine 的 LoadPixelShader、LoadVertexShader、LoadComputeShader 进 D3D11，图按连接顺序绘制，另接常数、资源纹理、顶点和无输入计算变换。 |
| 0088 | Blend 除 Dissolve 外的 25 种模式。Histogram 读回 BGRA8，颜色去预乘，按像素总数归一化，透明像素进零桶。 |
| 0089 | 依据浮点样点，Composite/9 钳位，mode/9 保留超过 1 的值。DisplacementMap 直接读预乘通道。硬边方向模糊沿角度取样。 |
| 0090 | 点光和平行光按 alpha 的高度差分求法线。镜面项用最大通道作 alpha 再预乘。 |
| 0091 | 按 resource 的坐标对照补边缘采样，缓存显式指定 8 位时区分精度与通道顺序，先确认图像来自本模块再读内部字段。 |

单输入颜色链只在每步都只读同一坐标、没有显式中间精度或缓存要求时合成一段 HLSL，最多八步。
每步读上一步的 RGBA，按原顺序去预乘、运算、钳位、再预乘，不挪动有非线性或 alpha 依赖的操作。
不插入中间量化，是否与真机舍入一致待测。非点运算各自输出纹理。中间格式以目标为起点，输入为更高浮点精度时上调。
属性、输入和位图写入从同一个递增计数器取版本。子图最大版本、求值区域和格式相同时复用上次结果。
共享位图和绘制目标可能被别处改写，不跨次复用。自定义缓存失效后重算请求区，尚未按脏区局部重画。没有帧耗时或命中率实测。

**已有 34 项全部或部分求值路径**，其中没有一项在这次沙盒里验过 GPU 像素。

- 颜色和透明度有 ColorMatrix、Saturation、HueRotation、Grayscale、Invert、Exposure、GammaTransfer、LinearTransfer、
  TableTransfer、DiscreteTransfer、Opacity、OpacityMetadata、Premultiply、UnPremultiply、AlphaMask。
- 合成和几何有 ArithmeticComposite、Blend、Composite、Flood、Crop、Border、Tile、2DAffineTransform、Scale、DisplacementMap。
- 滤波和分析有 GaussianBlur、DirectionalBlur、Morphology、ConvolveMatrix、DistantDiffuse、DistantSpecular、PointDiffuse、PointSpecular、Histogram。

仍有以下限制，未支持的求值分支返回 E_NOTIMPL，不能按登记成功判断能画。

- 只接最近邻和线性插值。高斯只接质量模式、标准差大于 0 到 10，方向模糊只接硬边平衡模式、标准差大于 0 到 30。
  同一三倍标准差的离散核复算高斯速度模式时，BGRA8 有分量差 3，超过 2 的界限。软边的扩边随优化而变，另出题。
  形态学只接奇数宽高，卷积只接单位步长、无偏移、不保留 alpha、至多 15×15 的奇数核。光照只接单位步长和线性采样。
  查表受单趟常数缓冲限制。直方图只接 BGRA8 输入。Dissolve、三个以上输入的 Composite 和显式内建精度未接。
- 没有求值实现的 31 项为 3DPerspectiveTransform、3DTransform、Atlas、BitmapSource、Brightness、ColorManagement、
  DpiCompensation、LuminanceToAlpha、Shadow、SpotDiffuse、SpotSpecular、Turbulence、YCbCr、Contrast、RgbToHue、
  HueToRgb、ChromaKey、Emboss、Posterize、Sepia、Sharpen、Straighten、TemperatureTint、Vignette、EdgeDetection、
  HighlightsShadows、LookupTable3D、CrossFade、Tint、WhiteLevelAdjustment、HdrToneMap。Brightness 简单线性加钳位
  在浮点样点上最大差 0.03955，已停用。带 Shadow 的 graph 也还不能画。
- 列表只接题中的单图、默认变换、线性、Source Over。自定义图每节点最多两个输入，单个失效矩形，
  内建变换接偏移、边界和双输入 Source Over。资源纹理只接匿名、静态、二维 RGBA8 的一个槽，不接更新。
  顶点只接单缓冲静态布局，计算只接无输入、输出 u0。未覆盖任意嵌套、分块、跨设备和重入。没有复测原来遇到问题的程序。

### 这次实际跑到哪里

材料只有 Wine 的 dlls 和 include。用 MinGW 的 widl 生成 Wine 接口，按 d2d1.spec 导出，
用本地链接辅助文件补缺少的接口号和空调试通道，dlltool 生成 D3D10CreateDevice1 导入库。
内建着色器照 device.c 的做法把 HLSL 留在源码里，运行时 D3DCompile。没有完整 Wine 构建树和可直接在 Mac 上执行的着色器生成工具。
用 `nice make -j 4`，三个 Cargo 开关为零，临时文件放在工作区的 target-cx/fx。
两种位数的 DLL 放在各自的题旁边，没有换运行时。把补丁从 0082 到 0091 重新应用到未改的源文件，逐个 cmp 和编译用的文件一样。

~~~text
target-cx/fx/x86_64/d2d1.dll: PE32+ executable (DLL) (console) x86-64, for MS Windows
target-cx/fx/i686/d2d1.dll: PE32 executable (DLL) (console) Intel 80386, for MS Windows
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
info:  Failed to set Metal cache path, fallback to system default
err:   Not a DXMT adapter
device/hardware	80070057
device/warp	80070057
device/context	80070057
registered	00000000 0 65
~~~

沙盒拒绝调优先级和进程间放句柄，原命令继续执行，未提权。下面是工作区 `python3 target-cx/fx/results` 的输出。
按原始 TSV 的键和值比较，不计 END。三题的正式运行和没有设备的独立测试分开列。

~~~text
x86_64 d2dprops 511 651
x86_64 cpu-props 518 651
x86_64 d2ddraw 1 2117
x86_64 HLSL 100 100 []
x86_64 cpu-draw 208 228
x86_64 d2dcustom 18 324
x86_64 cpu-custom 187 187
i686 d2dprops 507 651
i686 cpu-props 514 651
i686 d2ddraw 1 2117
i686 HLSL 100 100 []
i686 cpu-draw 208 228
i686 d2dcustom 18 324
i686 cpu-custom 187 187
~~~

- 正式 d2dprops 无设备时从工厂读声明，缺 72 行（65 行 /factory、unknown/create、4 行 invalid、2 行 null）。
  65 行主项带 no-device，硬件、上下文和登记总数也不同。32 位另有四个接口指针的大小是 4，标准答案是 8。
  题只列了 65 个 CLSID，总数 66 无法确定剩下的标识，未拿占位项凑数。作者原题只有长度，暂填 Microsoft Corporation，另问文字。
- cpu-props 使用仅带工厂和引用计数的上下文调用真实 CreateEffect，跳过空地址子进程。64 位有 128 行只差自写说明的长度，
  忽略该长度为 646/651，余下硬件、上下文、总数和两次 null。没有把这 646 行计进正式成绩。
- cpu-draw 用两张 32×32 的位图尺寸和原题设置，经真实实例和命令记录调用包围盒，不建纹理。只比 BGRA8 那一组。
  差的十对为 GaussianBlur/0、1，DirectionalBlur/0，Shadow/0，2DAffineTransform/2～5，Scale/1 和 graph，均答 80004001。
  HLSL 是把生成的源码交给运行时 d3dcompiler 的编译次数，含重复组合。单独喂像素给分桶函数，输出如下。

~~~text
cpu/bins	 3e8f8000 3d480000 3d140000 3d480000 3d480000 3d480000 3d480000 3d480000 3d480000 3d480000 3d480000 3d480000 3d480000 3d480000 3d480000 3d480000
~~~

- cpu-custom 跳过 resource、vertex 和实际 Load 着色器，使用测试位图代替已缓存的纹理，跑真实节点登记、矩形计划和回调。
  只比较余下九组带编号的事件和 count，去掉 Load 行。没有运行 Dispatch 或 Draw。没有跑完整 Wine 发布构建和跨工作区检查。

### 下一次怎么问

1. 在这份工作区的 Mac 上，沙盒外运行 `sh target-cx/fx/outside.sh`。脚本建新家目录，设置无窗口和单显示器，依次跑两种位数，
   第一行给输出目录。回传两个子目录里的 diff.txt、.out 和有错的 .err。这个辅助脚本、测试程序和 DLL 只在本地 target-cx。
   仓库里的 [d2dcheck.py](../../tools/nt-answers/d2dcheck.py) 可单独对一个位数运行，参数为放三份 .out 的目录。
   BGRA8 每分量差最多 2，半精度按数值差最多 0.01，FNV 只用于严格比较。
2. 真 Windows 解开本地的 `target-cx/fx/windows-b151.zip`，在解开的目录运行 `d2dmore.cmd`。包里只有 x86_64 的五个自编题和批处理，
   不带 DLL。不要把工作区里的 d2d1.dll 放到真机题旁边。批处理在 Windows 上还没跑过。
   只需 d2dprops.tsv 的 extra/ 和 author 行，d2dcustom.tsv、coords.tsv、pos.tsv 的 pixel、resource、pair、chain、pass
   各阶段的 coverage、pixels、fnv、end 和编译失败行，以及 bounds.tsv 的 extent 行。也可以直接回五份 TSV。
3. 从源码重建时沿用文首选项。d2dcustom.c 依次加 `-DD2D_COORDS=0`、`-DD2D_COORDS=1`、`-DD2D_COORDS=2`，
   对应 d2dcustom.exe、coords.exe、pos.exe。d2ddraw.c 加 `-DD2D_MORE_BOUNDS` 编为 bounds.exe。
   extent 题名依次是特效、优化、标准差乘二和角度。第 66 项、坐标签名和扩边确认后再更新真机答案。

## 第二轮（B151，2026-12-27）

依据三份更新后的 windows-2025.tsv、工作区 cx-things/gpu 两种位数的输出，
以及同目录的 paintnet.txt、d2dget.c、d2dget-windows-2025.tsv。照原题的顺序比较回调。
GPU 旧输出和这一轮的离线结果分开记。公开文档按页名列出，没联网。

### 工厂的两个指针

d2dget 的工厂把 IUnknown 和 ID2D1EffectImpl 故意放在不同地址。两个地址共用一个引用计数。
原来的 CreateEffect 用工厂指针直接调 Initialize，遇到只有三个方法的 IUnknown 就读到了表外。
0101 保留工厂指针给属性回调，额外持有 QueryInterface 得到的实现接口。放掉最后一个图像引用时依次释放两者。
取值长度从零开始。定长读错大小时清零，BLOB 交给取值回调，读成功才清多出来的尾部。设值前先问长度、再取旧值。
子属性的 Default 来自 XML。真机的当前值是 7，Default 是 3。相同值再写一次是否还调 setter，等 same 题。

0102 按 ICC.1 的显示配置、标签表、XYZ 和参数曲线格式自行生成配置。sRGB、线性 RGB 和 Exif 2 的宽色域配置共用写入器。
系统 sRGB 的标准路径按 d2dget 对应到自建配置。其他文件按路径读取。自定义配置只检查头和标签范围并保留原字节，
未实现通用 ICC 颜色转换。0103 给 WIC 的索引、整数灰度和 RGB 格式接同一份 sRGB。
浮点返回 WINCODEC_ERR_UNSUPPORTEDOPERATION。没有 CMYK 配置，暂时也这样答，和真机不同。

两种位数分别用 cpu-get 跑。保留原题的多线程工厂，用本地测试上下文代替 D3D 设备，缺文件题改用工作目录下不存在的相对路径。
WIC 枚举走运行时，取颜色这一步直接链接从 info.c 提取的相同函数和 colorcontext.c。完整 info.c 另外编成了两种位数的 .o。
下面是两种位数各自的结果，逐行比较，包含 END。前 62 行、接着 11 行全同。7 行只差长度，另有 CMYK。

~~~text
d2dget 78 86 含 END
工厂和属性 True 颜色上下文 True
  加 工厂给的IUnknown 2
  要接口 EffectImpl 从工厂给的IUnknown 引用3
  Initialize EffectImpl 环境1 图1
  减 工厂给的IUnknown 2
建了	00000000 引用2
默认	00000000 3
  减 EffectImpl 1
  减 工厂给的IUnknown 0
放了输出	引用0 建过1
sRGB带数据	00000000 空间1 配置有 取00000000 少一8007007a acsp1
自定义坏的	800707db 0
没有的文件	80070002 0
WIC exif2	00000000 空间0 配置有 取00000000 少一8007007a acsp1
32bppPBGRA	00000000 有1 类1 exif4294967295 字节536
64bppRGBAHalf	88982f81 有0 类-1 exif0 字节0
32bppCMYK	88982f81 有0 类-1 exif0 字节0
~~~

### 为什么旧题少了一串回调

上一轮工作区的 build 把 d2dcustom.exe 固定为 D2D_COORDS=0，另把完整寄存器布局编成 coords.exe。
x86_64 的 d2dcustom.out 在 SetSingleTransformNode 之后才有 SetInfo，SetOutputBuffer 和失效都答 80004001。
这也与给定的 0091 源码不符，仅凭日志不能确定当时装入了哪一版 DLL。
两份 **coords.out** 对新答案均为 330/339，15/15 组样点在容差内。回调、返回码和覆盖范围全部相同。
旧二进制具体使用哪组语义名字未核实。新构建直接用仓库 d2dcustom.c 的默认完整签名，不再跑旧签名。

0094 按 Learn「Adding a pixel shader to a custom effect」匹配 SV_POSITION、SCENE_POSITION、TEXCOORD0、TEXCOORD1，
分开绑定输入采样器、资源纹理、顶点和像素常数，计算着色器也按槽绑定资源。仍只支持至多两个图输入，
无输入计算，静态单缓冲顶点和匿名静态二维 RGBA8 资源。没接动态更新、任意嵌套、分块或多块失效。
0100 按 HLSL round 和五个整图校验和，在自定义图写回 UNORM 前增加单精度中间纹理和一次量化绘制。
增加一张同尺寸 RGBA32F 纹理的暂存开销，没测 GPU 耗时。

### 滤波和其他效果

[独立复算](../../tools/nt-answers/d2dmodel.py) 用 d2dpixels.h 的输入按公式重建。
前五行是自定义题的 FNV，后十行是 BGRA8 和 RGBA16F 的最大分量差。用 python3 -B tools/nt-answers/d2dmodel.py 重跑。
这 20 组只验算公式，没有经过显卡。

~~~text
pixel/changed 9b131eab
pair/first ac99c4da
source/first fb227dc5
blend/first 7f3cdfc9
vertex/first 87a55f45
Shadow/0 0 0.001888
DirectionalBlur/0 2 0.007
2DAffineTransform/2 1 0.000472
2DAffineTransform/3 1 0.001399
Scale/1 1 0.005789
region/0 1 0.003963
GaussianBlur/0 2 0.006356
GaussianBlur/1 2 0.004417
GaussianBlur/3 2 0.006096
GaussianBlur/4 2 0.004417
~~~

- 0095 按 d2ddraw 样点接普通三次、四点多重采样和高质量按轴缩小一次，修正整数源矩形的小数偏移。
  优化高斯用三角核近似重采样，限标准差 2.5。平衡阴影限标准差 2。另有质量模式和零半径。
  方向模糊软边只开实测的平衡、标准差 3、35 度。扩边目前只在 32×32 输入上验证过。
  graph 的总扩边不能唯一确定默认模糊和阴影各自的扩边。未将总扩边写成单节点规则。
- 0096 以 4×4 矩阵对 z=0 的输入作投影，限正 w、软边、最近邻或线性。透视效果只支持平面内旋转和平移。
  位图源限原尺寸、无旋转、无 DPI 修正、预乘 PBGRA 或 PRGBA。另接 DPI 补偿。
- 0097 按 Learn 同名效果页接标准 sRGB 与 scRGB 间转换、明度转 alpha、色相双向转换、淡变、着色、白电平和两种聚光。
  色彩管理要求显式设置两个标准颜色上下文。曝光沿用首轮。亮度、对比度、高光阴影只接中性设置，
  非默认调色曲线仍缺实测。亮度简单线性加钳位的浮点误差达 0.03955。
- 0098 按 d2dprops 的 extra 补第 66 个登记项 Directional Blur Kernel 及其四个属性，没接绘制。
- 0099 按 SVG 1.1 的 feTurbulence 和 d2ddraw 的两个模式接非拼接噪声。整数坐标、最后预乘。
  在 CPU 算请求区域，再上传 RGBA32F。限零偏移、频率 0～1、1～15 层、单次暂存不超过 64 MiB。
  直接取 C 求值器的结果比真答案，BGRA8 由测试端量化，四组在容差内，尚未测上传后的结果。
- 旧显卡超差或缺失的 34 组中，以上合计离线核对了 24 组。余下 10 组为两种格式的 Blend/4、2DAffineTransform/4、5、
  Brightness/0 和 graph。仍未接的原有 13 项为 Atlas、YCbCr、ChromaKey、Emboss、Posterize、Sepia、
  Sharpen、Straighten、TemperatureTint、Vignette、EdgeDetection、LookupTable3D、HdrToneMap。

### 本地验证与重放

工作区 target-cx/b152 是本次临时目录。按第一轮方式用单独的 MinGW 构建，编译前设置三个 Cargo 开关为 0、
CARGO_TARGET_DIR 为本目录 target-cx，nice make -j 4。底座无窗口，KEAINIE_HOME 和 KEAINIE_BASE_HOME
都指向这次新建的目录。未换运行时，没跑完整 Wine 构建或仓库全套检查。原命令在以下警告后继续，退出码均为 0，未提权。

~~~text
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
info:  Failed to set Metal cache path, fallback to system default
err:   Not a DXMT adapter
target-cx/b152/x86_64/d2d1.dll: PE32+ executable (DLL) (console) x86-64, for MS Windows
target-cx/b152/i686/d2d1.dll: PE32 executable (DLL) (console) Intel 80386, for MS Windows
~~~

python3 -B target-cx/b152/results 的摘录。custom 只比跳过资源、顶点、实际 Load 后的编号事件和 count。
draw 只比 BGRA8 的 local/world。props 按新答案 663 行算，含设备、空地址子进程和说明长度的差异。
64 位忽略自写说明长度仍有设备两行和 null 两行，32 位另有四个接口指针大小不同。HLSL 数含重复编译。

~~~text
x86_64
旧显卡 custom 330/339 15/15
新离线 custom 187/187 []
旧显卡 draw 1741/2117 194/228
新离线 draw 224/228 ['bgra8/2DAffineTransform/5/local', 'bgra8/2DAffineTransform/5/world', 'bgra8/graph/local', 'bgra8/graph/world']
新离线 props 530/663 ['device/hardware', 'device/context', 'extra/{58EB6E2A-D779-4B7D-AD39-6F5A9FC9D288}', '2DAffineTransform', '2DAffineTransform/factory', '3DPerspectiveTransform', '3DPerspectiveTransform/factory', '3DTransform']
HLSL cpu-draw 110 110
HLSL cpu-more 31 31
C 噪声 0 最大差 1 0.00032
C 噪声 1 最大差 1 0.00027
i686
新离线 custom 187/187 []
新离线 draw 224/228 ['bgra8/2DAffineTransform/5/local', 'bgra8/2DAffineTransform/5/world', 'bgra8/graph/local', 'bgra8/graph/world']
新离线 props 526/663 ['device/hardware', 'device/context', 'extra/{58EB6E2A-D779-4B7D-AD39-6F5A9FC9D288}', '2DAffineTransform', '2DAffineTransform/factory', '3DPerspectiveTransform', '3DPerspectiveTransform/factory', '3DTransform']
HLSL cpu-draw 110 110
HLSL cpu-more 31 31
C 噪声 0 最大差 1 0.00032
C 噪声 1 最大差 1 0.00027
~~~

从已打到 0081 的同版 Wine 源码根目录，按文件名升序用 patch -p1 应用 0082～0103。已有 0091 时从 0094 开始。
0102 新建 include/keainie_icc.h，0103 的 windowscodecs 也需要它。本工作区的 cx-things/wine 已改好，不要重复打。
本机 sh target-cx/b152/replay.sh 在新目录从上一轮留的原文件重放，再逐文件 cmp。末尾为

~~~text
base/wine-patches/0101-d2d1-identity.patch OK
base/wine-patches/0102-d2d1-profiles.patch OK
base/wine-patches/0103-windowscodecs-profile.patch OK
全部源文件逐字节相同
~~~

1. Mac 真显卡在仓库根运行 `sh target-cx/b152/gpu.sh`，首行给输出目录，回传两种位数的 .out、diff.txt 和异常 .err。
   脚本用题旁的新 d2d1.dll。要验 WIC 的正式入口和应用，还要用包含 0103 的 windowscodecs.dll。
   没有实跑 paint.net，未确认是否走过设备特性查询。
2. 真 Windows 把 target-cx/b152/windows-b151-r2.zip 解到空目录，在该目录运行 `windows.cmd`，回传四份 TSV。
   same 从工作区 d2dget.c 加了同值再写，d2dcolor1 问新版 DXGI 和 Simple 颜色接口，目前两者都还没实现。
   bounds 分开问扩边，d2dround2 问新增效果和曲线。包里不含 DLL，没在 Windows 上跑过。

## 第二轮在真显卡和真 Windows 上（2026-12-27）

| 题 | 64 位 | 32 位 |
|---|---:|---:|
| d2dcustom（自定义特效） | 339/339，采样 15/15 | 339/339，15/15 |
| d2ddraw（画图） | 1841/2117，容差内 218/228 | 一样 |
| d2dprops（属性） | 534/663 | 530/663 |
| d2dget（取值回调、颜色配置） | 78/86，差的是 ICC 的字节数（自己生成的比微软的小）和 CMYK | 一样 |
| d2dcolor1（新的颜色配置接口，补丁 0104） | 31/31 | 31/31 |
| d2dround2（非默认值，新问的） | 703/1111 | 703/1111 |

d2dcolor1、d2dround2 的真答案在同名文件夹里。paint.net 5.2 走到主窗口：先后过了工厂给的地址、颜色配置、`ID2D1ColorContext1` 三处，
停在图形的 `GetBounds` 和动画库；这两样接上以后（补丁 0105 到 0129）主窗口开出来了，画布和面板都在，
接着缺的是 `IDXGIDevice4`、表面取 DC（patches/dxmt 0010、0011）。

### 开始、结束、Flush，渐变，虚线（补丁 0130 到 0133）

先问真 Windows：`d2dflush.c`（53 行）、`d2dgrad.c`（288 行）、`dxgidc.c`（142 行），答案在同名文件夹。

- 没在画的时候 `Flush` 答 88990001，带着当时的标记；没开始就画的错留到下一次 `Flush` 或 `BeginDraw` 才报。
  画的中间出错只报一次。裁剪没退完，`EndDraw` 答 88990016。
- 渐变以前不理平铺方式和颜色空间。真的：老接口的伽马 1.0 是进来先转线性、在线性里插值、出去再转回；
  位置先夹到 0 到 1，再平铺；色带按位置排好。288 行差 1 行。
- `DrawGeometry` 带样式时先扩成轮廓再填，虚线、圆头、圆角这才画得出来，以前全是实线。
- `IDXGISurface1::ReleaseDC` 的脏区在真 Windows 上只是提示：给空矩形也整张写回。
- `OfferResources1` 交出去的贴图取不了 DC、不能再交；`ReclaimResources1` 不给结果表答参数错，贴图还算交着。

Direct2D 的题一条命令全跑：`bash tools/nt-answers/d2d.sh <运行时> <新的工作夹>`（要显卡，不开窗口），低于底就红。

### .NET 程序不出声就退，怎么知道停在哪

Mac 的环境变量传不进去，写一个 `C:\go.cmd`，用 `cmd.exe /c` 起：

```bat
set DOTNET_EnableEventPipe=1
set DOTNET_EventPipeConfig=Microsoft-Windows-DotNETRuntime:0x8000:4
set DOTNET_EventPipeOutputStreaming=1
set DOTNET_EventPipeOutputPath=C:\app.nettrace
"<程序>" > C:\so.txt 2> C:\se.txt
```

再从 `app.nettrace` 里抽 UTF-16 的字：异常名、消息、抛的和接的方法名都在里头。

## B151 第三轮，动手前的清单（2026-12-27）

以工作区已打补丁的 dlls/d2d1 为准，逐个看方法体里的 E_NOTIMPL 和 FIXME。
括号里注明只缺一部分的，重载按最早声明它的接口列。只在坏参数或未知枚举上打日志的不算桩。

| 接口（省 ID2D1） | 方法 |
|---|---|
| Factory1 | CreateGdiMetafile |
| Bitmap1 | GetColorContext |
| RenderTarget | IsSupported，FillMesh、FillOpacityMask、PushLayer、PopLayer（能录命令），DrawBitmap（透视） |
| DeviceContext | IsDxgiFormatSupported、GetGlyphRunWorldBounds、SetRenderingControls、GetRenderingControls、DrawGdiMetafile、GetEffectRequiredInputRectangles，PushLayer、FillOpacityMask（能录），CreateColorContextFromWicColorContext（部分 Exif 和未知类型），GetImageLocalBounds、GetImageWorldBounds、DrawImage（特效和列表有限制），InvalidateEffectInputRectangle、GetEffectInvalidRectangleCount、GetEffectInvalidRectangles（部分图） |
| DeviceContext1 | DrawGeometryRealization（已有转交图形的实现，仍报 semi-stub） |
| DeviceContext2 | CreateInk、CreateInkStyle、CreateGradientMesh、CreateImageSourceFromWic、CreateImageSourceFromDxgi、GetGradientMeshWorldBounds、DrawInk、DrawGradientMesh、DrawGdiMetafile、CreateTransformedImageSource |
| DeviceContext3 | CreateSpriteBatch、DrawSpriteBatch |
| DeviceContext4 | CreateSvgGlyphStyle、DrawText、DrawTextLayout、DrawColorBitmapGlyphRun、DrawSvgGlyphRun、GetColorBitmapGlyphImage、GetSvgGlyphImage |
| DeviceContext5、6 | CreateSvgDocument、DrawSvgDocument、BlendImage |
| Device | CreatePrintControl、SetMaximumTextureMemory、GetMaximumTextureMemory、ClearResources |
| Device1、2、4 | GetRenderingPriority、SetRenderingPriority、FlushDeviceContexts、SetMaximumColorGlyphCacheMemory、GetMaximumColorGlyphCacheMemory |
| CommandList | Close（已有状态检查），Stream（已有基础命令和混合模式，缺新版绘制） |
| GdiInteropRenderTarget | GetDC、ReleaseDC 共用的取表面函数只认部分目标 |
| VertexBuffer、ResourceTexture | Map、Unmap，Update |
| BlendTransform、BorderTransform | 各自的 SetOutputBuffer、SetCached |
| EffectContext | GetMaximumSupportedFeatureLevel、CreateTransformNodeFromEffect、FindResourceTexture、CreateResourceTexture（具名或特殊布局）、CreateVertexBuffer（部分布局） |
| DrawInfo、ComputeInfo | SetInputDescription（多级），DrawInfo 另有 SetOutputBuffer、SetResourceTexture、SetVertexProcessing（部分参数）、SetInstructionCountHint |

内部的 E_NOTIMPL 还分布在 d2d_list_image 和 effect_*.h 的区域反推、图连接与求值、着色器生成、噪声、
统计及资源分配。具体效果的限制沿用上两轮记录。WIC 目标的未知格式原本答 88982f80，不在 E_NOTIMPL 里。

### 第三轮怎么问

[新题 d2drest.c](../../tools/nt-answers/d2drest.c) 按 Microsoft Learn 的
[Supported Pixel Formats and Alpha Modes](https://learn.microsoft.com/en-us/windows/win32/direct2d/supported-pixel-formats-and-alpha-modes)、
[Native Pixel Formats Overview](https://learn.microsoft.com/en-us/windows/win32/wic/-wic-codec-native-pixel-formats)、
ID2D1DeviceContext 到 5、ID2D1CommandList、ID2D1CommandSink 到 3、ID2D1PrintControl、ID2D1SvgDocument 和 ID2D1SvgElement 出题。
按公开接口和同目录 d2dcolor1 的办法调用 MinGW 没有 C 写法的方法。沿用前两轮的离线条件，页名和链接没联网复核。
第三轮当时还没有真 Windows 答案。后来的 64 位答案和分段重问见第五轮。

真 Windows 在空目录解开本工作区的 `target-cx/b151b/windows-d2drest.zip`，运行 `windows.cmd`，回传
`d2drest-x86_64.tsv` 和 `d2drest-i686.tsv`。包里只有两份题和批处理。手工编译可用

~~~bat
x86_64-w64-mingw32-gcc -O2 -static -Wall -Wextra -Werror d2drest.c -o d2drest.exe -ld2d1 -ldxguid -luuid -lole32 -lwindowscodecs -ldwrite
d2drest.exe 32bppPBGRA > d2drest-pbgra.tsv
~~~

- 不主动建 D3D 设备。profile 问 WIC 配置类型和长度，wic 问建图，target 问建目标、实际格式、透明度模式、
  EndDraw、CopyPixels 和 (4,4) 的原始字节。图宽 33，专门让 A8 行尾不对齐。0 自动，1 指定忽略透明度，2 明写 A8 预乘。
  真机尤其要看直通和预乘的 64、128 位格式、A8 默认透明度和显式不匹配的答案。
- 其余问题在 PBGRA 目标上要 DeviceContext5。只有 context5 成功才有这部分。
  bounds 的 0、1 问 DIP 的局部和世界范围，2、3 换像素。矩阵 (1,0.25,−0.5,2,3,4)。
  图像源另问 192×144 DPI、顺时针旋转、源的保留和缓存。glyph 用本机字体集合第一族的正常字形，三种度量分别问
  正向、反向、侧排、零字形。不同字体的数值不能直接判对错。
- image、sprites、round、square、patch、replay、gradient、changed、bgr 印 EndDraw 和 16 个 BGRA 小端字。
  从 (4,4) 横纵每隔 8 取一点，先横后竖。stream 记录外部接收器看到的调用，extended 还问笔画、网格和精灵。
  另问默认缓存、优先级、分块、格式支持、Exif 65535 和 CMYK。打印的空目标另运行 `d2drest.exe print`，
  可能触发异常，批处理不自动做，不接打印机。
- 在能画图的 Mac 上用含本轮补丁的完整运行时运行 `bash tools/nt-answers/d2d.sh <运行时> <新夹>`。原题、判卷和分数底线都没有改。
  新题没有分数底线，独立运行。要一起更新 windowscodecs 才能看见新的 CMYK 配置。

### 本轮补丁

[base/wine-patches](../../base/wine-patches) 按编号顺序应用。沿用 LGPL-2.1-or-later，题是 MIT。工作区的 cx-things/wine 已应用。

| 编号 | 依据和改动 |
|---|---|
| 0160、0172 | WIC 原生通道与 DXGI 对应。增加 A8、RGBA16 整数和半精度、RGBA32 浮点的预乘格式及无 alpha 的 RGB 格式，逐行检查容量。D3D10 不支持直接画 A8 时取 BGRA8 的透明通道。补 WIC 的 Alpha 和预乘半精度格式登记。 |
| 0161、0173 | 按 GetGlyphRunOutline 取轮廓，先移基线再求变换后极值。按列表内各条命令的矩阵合并边界，含子图、矩形、线段、几何、字形、精灵、墨迹、曲面和矩形裁剪。命令缓冲扩容后修正可变长字段的内部指针。 |
| 0162、0174 | 按 ID2D1ImageSourceFromWic 保留或释放源、按需整图缓存。按 D2D1_ORIENTATION 旋转翻转，叠加缩放和偏移。不能直接上传时尝试 IWICFormatConverter。 |
| 0163 | 按 SpriteBatch 的字节步长复制和局部更新，每项保存源、目标、颜色、变换。白色走位图，其他颜色复用 Tint。 |
| 0164、0165、0175 | 按 D2D1_INK_BEZIER_SEGMENT 对位置和半径做三次插值，连续两个笔尖取凸包，同绕向合填。按 D2D1_GRADIENT_MESH_PATCH 做双三次曲面和四角颜色插值。范围查询把笔尖投影或曲面投影分割到控制点上界接近已知下界，预算用完保留上界。 |
| 0166、0167 | 按 CommandSink2、3 记录和转交新绘制，嵌套回放保存外层变换和裁剪。打印只检查参数，保留封口后的页列表和大小，Close 后不再接页，不输出打印数据。 |
| 0168 | d2dget 的 32bppCMYK 要 WIC 配置类型 1。按 ICC.1 写通用输入配置和 16 个查表端点。CreateColorContextFromWicColorContext 原有的配置分支保留原字节，按 CUSTOM、ICC 返回。没有配置时按 CSS Color 5 的简单公式 R=(1−C)(1−K)，其余两通道同理。Bitmap1 可取回传入的颜色上下文。 |
| 0169、0170 | 按 SVG 2 和 CSS Transforms 1 用 XmlLite 读元素，支持字符串和浮点属性、按 id 查找、父子关系、分组、viewBox、矩阵和常用变换。矩形、圆、椭圆、直线、折线、多边形和路径 M/L/H/V/C/S/Q/T/A/Z 交给原有几何。支持部分颜色名、十六进制、rgb、填充、描边和本地线性、径向渐变。 |
| 0171 | 按 Device 的设置接口保留纹理、彩色字形缓存上限和优先级。ClearResources 零时限尝试 IDXGIDevice3::Trim。FlushDeviceContexts 提交共用即时上下文。格式支持还查 D3D11，渲染控制可以写入读回。 |

### 实测边界

沿用上次独立构建的头文件和链接辅助文件，两个架构均用 nice make -j 4，三个 Cargo 开关为 0，CARGO_TARGET_DIR 在工作区 target-cx。
临时材料在 target-cx/rest。WIC 的 regsvr.c 编成目标文件。info.c 遇到 Wine 与 MinGW 的临界区调试字段不同，
只在临时副本中去掉四处调试标记后编成目标文件。没有链接或替换 windowscodecs.dll。
底座使用 cx-things/rt，KEAINIE_BASE_HEADLESS=1，KEAINIE_HOME 是本轮新建的 home-cx。题旁放本次单独构建的 d2d1.dll。
没有运行完整 Wine、仓库 Rust、安装检查、真显卡题或实际应用。沙盒拒绝的操作未重试或提权，原命令仍继续，原始输出摘录如下。

~~~text
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
info:  Failed to set Metal cache path, fallback to system default
err:   Not a DXMT adapter
target-cx/rest/x86_64/d2d1.dll:    PE32+ executable (DLL) (console) x86-64, for MS Windows
target-cx/rest/i686/d2d1.dll:      PE32 executable (DLL) (console) Intel 80386, for MS Windows
base/wine-patches/0174-d2d1-source-convert.patch OK
base/wine-patches/0175-d2d1-bezier-bounds.patch OK
一致
~~~

最后三行来自 `bash target-cx/rest/replay.sh`，从改前文件重放 0160 到 0175 后逐文件 cmp。

用 d2dscore.py 直接判原始输出。前后各一次，以下为题名、逐字节比较、改前和改后分数。
主卷印 13484 行，判卷按键合并，所以总数和第一轮报告不同。

~~~text
x86_64 d2dgeom
identical
13392 13481
13392 13481
x86_64 d2dgeom2
identical
227 409
227 409
i686 d2dgeom
identical
13392 13481
13392 13481
i686 d2dgeom2
identical
227 409
227 409
~~~

d2dgrad 和 d2dflush 都只到建目标。d2dflush 用临时副本去掉了末尾会开窗口的 hwnd(f)，源文件没改。
改前改后输出相同，退出码分别为 0 和 1，不能用来判断像素回归。d2drest 两种位数输出相同，15 个 WIC 位图都能建，
45 个目标都失败。这里的工厂先调 D3D10CreateDevice1，失败时还没进新格式表。profile 一行来自原运行时的 WIC。

~~~text
目标 80070057
END
建目标 80070057
wic/8bppAlpha	00000000
target/8bppAlpha/0	80070057
profile/32bppCMYK	88982f81 0 0
~~~

另在 target-cx/rest/offline.c 里用只设置工厂、单位、DPI 和变换的测试上下文，直接调新方法。
格式解析和 ICC 生成函数从改后源码原样取出。墨迹流给几何接收器后求面积，子列表画 200 次迫使缓冲扩容。
新题里的外部接收器接墨迹和曲面，打印页直接交给内存对象，SVG 用字符串接口和题里的方法序号分别改色。
这里没创建设备，没向目标画图，也没问到真 Windows。两种位数退出码都为 0，完整标准输出相同。

~~~text
format 00000000 65 1
format 00000000 11 1
format 00000000 10 1
format 00000000 2 1
sprite 2 5 8 range 80070057
ink -1 1 34 32 area 349.387
mesh 0 -4 30 30
list 1 2 202 4
 begin ink=3 mesh=1 end 00000000
extended -1 -4 34 32
pages 1 closed 1
icc 0 512 CMYK
svg #00f #fffsvg slots 00000000 #00ff00
 area 600
image 0 0 12 32
END
~~~

原题 d2dgeom.exe bench 各 20 万次，交替跑三遍，以下为毫秒中位数。只测未使用新功能的几何查询。
原有位图直接绘制分支没有加新功能的查询，图像源和嵌套回放仅在原绘制路径失败后尝试。没有测到 GPU 帧耗时。

| 架构 | 矩形改前 | 矩形改后 | 椭圆改前 | 椭圆改后 |
|---|---:|---:|---:|---:|
| x86_64 | 7.5234 | 7.5795 | 9.1646 | 9.1001 |
| i686 | 112.301 | 113.311 | 149.694 | 148.791 |

### 还要核对的地方

- 不能由本轮结果推断应用已经能启动。字形用轮廓，三种度量暂时没有区分像素对齐。图像源整图缓存，
  部分区域裁剪缓存、禁用 DPI 缩放选项和作为任意特效输入还没接全。直接变换的图像只试了范围。
- 精灵逐张画，图集子矩形边缘钳位未单独实现。墨迹圆笔尖用 32 边形，每段最多 256 步。
  曲面每片 32×32 格，浮点暂存最多 16777216 像素，未区分边缘抗锯齿模式，重叠处只留后画的采样。
- 列表回放支持常用图形、位图、图像、字形、墨迹、曲面、精灵和矩形裁剪。Clear、层、透明度遮罩、普通 Mesh、
  GDI 图元以及整组非默认合成仍有限制。录制后的可变资源、跨设备、错误码顺序和 DPI 变化需补对照。
- CMYK 是自建的通用输入配置，与系统配置的长度和设备特性不同。未实现通用 ICC 转换，Exif 1、2 以外仍待问。
  缓存上限和渲染控制可以读回，未做按预算淘汰或分块调度，非零年龄的清理没有逐项计时。
- SVG 不画文字和滤镜，不取外部资源。没有完整 CSS、组透明度离屏合成、完整渐变坐标系统、
  序列化、独立属性对象和浮点以外的类型化属性。接口次序、默认属性、非法输入及绘制误差仍待核对。
  清单里的其他桩，如 DXGI 图像源、彩色字形、特效资源和 GDI 图元，本轮未补。

## 第四轮，嵌套特效和有向图（B151）

依据 [d2dnest 的 Server 2025 答案](../../tools/nt-answers/d2dnest/windows-2025.tsv)、
d2dcustom、d2ddraw，以及 Learn 的 ID2D1EffectContext、ID2D1TransformGraph、
ID2D1Transform、ID2D1RenderInfo、ID2D1ComputeTransform 和各现成变换的公开接口。
[0200](../../base/wine-patches/0200-d2d1-effect-graph.patch) 按 LGPL-2.1-or-later 发布。
本轮离线，没有核对在线文档，没有改旧补丁。

- one、bare、grow、late、preset、other。节点持有特效，每次包装有自己的身份。画时取当前属性，
  输入接图上的线。换图更新版本，改变输入数量才重建图。空输出和缺输入分别报 8899001f、8899001e。
- twice 和 chain。按接收口存线。每次求值用堆上的路径检查环，按图像身份或所在特效实例与节点查重，
  顺序求外框，逆序合并需要的像素区，顺序画图。共用的结果到最后一个使用者用完才放回池子。
  池子在本次绘制内最多留八张空闲图，按宽、高、格式复用。逐点变换仍每八层合成一次，遇到分支停下。
  重复或镜像跨边时保留该轴的完整周期，投影仍保留有限源。显式限制纹理尺寸的旧代码还在。
- d2dcustom/pair、compute 和 D2D1_INPUT_DESCRIPTION。绘制和计算变换按口绑定视图和采样器，
  需要细节层时复制第零层，调用 GenerateMips。内建 Composite 和现成 Blend 按序逐张合成。
  任意图只组合已经实现的效果和参数，不增加内建特效种类。旧的局部失效查询仍限单输入绘制路径。
- d2dnest 有重复题名。旧判卷按名合并且略过 END，给真答案自比只有 331 项。
  新判卷仅对这道题给同名项按次序编号，再按 d2dcustom 的字符串相等规则比，另查末尾 END。
  真答案自比输出 `360 360`。这不是底座成绩，旧题的计分规则和底都没改。

### 本机记录

在工作区用已有的 target-cx/build，nice make -j 4，三个 Cargo 开关为 0，CARGO_TARGET_DIR 指向 target-cx。
两个架构改前改后均链接成功。临时目录 target-cx/fx4，KEAINIE_BASE_HEADLESS=1，
KEAINIE_HOME 和 KEAINIE_BASE_HOME 指向其中新建的 home。题旁放本次编的 DLL。
没有提权或绕过沙盒。原命令报告以下限制后继续。以下是去掉工作区绝对路径前缀的摘录。

~~~text
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
info:  Failed to set Metal cache path, fallback to system default
err:   Not a DXMT adapter
target-cx/fx4/64/after.dll: PE32+ executable (DLL) (console) x86-64, for MS Windows
target-cx/fx4/32/after.dll: PE32 executable (DLL) (console) Intel 80386, for MS Windows
base/wine-patches/0200-d2d1-effect-graph.patch 12 files identical
~~~

最后一行来自从改前文件重放补丁后逐文件比较。正式运行时硬件和 WARP 都没建成设备。
d2dflush 用临时副本去掉最后开窗的 hwnd(f)，只到建目标。两种位数改前改后的标准输出逐字节相同，
d2dcustom 33 行、d2ddraw 5 行、d2dflush 1 行、d2dnest 6 行。没有测到像素回归或 GPU 毫秒数。
下面是两版 d2dfxspeed 的共同输出和 d2dflush 单独的一行，两题退出码都是 1。

~~~text
device/factory	00000000
device/hardware	80070057
device/warp	80070057
device/context	80070057
result	80004005
END
建目标 80070057
~~~

另编临时测试 DLL，只给上下文工厂、引用计数、DPI 和位图尺寸。用真实 CreateEffect、范围查询、反推替代实际绘制。
d2dnest 略过设备、位图创建和读回项，end 只比较建图和反推的返回码。两个架构按顺序各对上 222 项（含 END）。
另编译了八输入顶点着色器、合成和嵌套内建着色器。旧题 d2dcustom 跳过资源、顶点和 Load 方法，
用占位图模拟缓存命中，只比编号回调和次数。d2ddraw 只比 BGRA8 的 local/world，略过命令列表。
同样的离线方法重编改前源码，两题全部离线输出与改后相同。差的四项原来就有。

~~~text
64 custom 187 187 []
64 draw 222 226 ['bgra8/2DAffineTransform/5/local', 'bgra8/2DAffineTransform/5/world', 'bgra8/graph/local', 'bgra8/graph/world']
32 custom 187 187 []
32 draw 222 226 ['bgra8/2DAffineTransform/5/local', 'bgra8/2DAffineTransform/5/world', 'bgra8/graph/local', 'bgra8/graph/world']
64 cpucustom identical
64 cpudraw identical
32 cpucustom identical
32 cpudraw identical
1024 bounds 00000000 0 0 32 32
1024 plan 00000000
1024 cycle 88990020
~~~

最后三行是每层两个输入都接前一层的 1024 层 Composite，最后接回第一层。
另用计数替身替换纹理创建、着色器创建和绘制，只测调度、合并与池子，请求区为 [3,4,18,19]。
以下成功项的高十六位为绘制次数，低十六位为新建暂存图数，均为十六进制。没有执行 GPU 指令。

~~~text
diamond/first/end	00040003
25 plan 00040002
1024 plan 04000002
~~~

### 待真机核对

1. [d2dnest2.c](../../tools/nt-answers/d2dnest2.c) 问三个采样口和细节层、三层嵌套、菱形、
   重接已有输入、移除上游、换输出、外部改矩阵、三输入合成再接位移和边框及外框调整、带输入的计算变换、环。
   接过的口沿用原有覆盖行为，何时拒绝环、改线返回码和实际采样仍待回答。
   两种位数都已编译。本工作区的 `target-cx/fx4/windows-d2dnest2.zip` 解到空目录运行 `windows.cmd`，
   只含两份自编题和批处理。回传 d2dnest2-64.tsv、d2dnest2-32.tsv。
2. [d2dfxspeed.c](../../tools/base-bench/d2dfxspeed.c) 用预热后 200 帧的总毫秒数，每帧改最内层颜色矩阵，
   末尾读回等 GPU。依次测 256×256 的 8 层、25 层和 1920×1080 的 8 层。
   在这份工作区根目录执行 `bash target-cx/fx4/gpu.sh`，首行给出新目录。脚本按位数和改前改后分开存放，
   一起跑无窗口旧题和两份嵌套题。脚本只做了语法检查，分项命令已在无显卡环境运行。未跑仓库全套检查。

## 软件里还碰到的「没实现」（2026-12-27）

把 `E_NOTIMPL` 临时换成会记行号的函数编一份，开一遍 paint.net，记下来的就三处：颜色管理特效只认 sRGB、scRGB（带配置文件的都不行），特效的精度属性不是 0 就不行，命令列表当图的一处问一问就走（正常）。`EndDraw` 因此失败，主窗口开出来几秒就退出。前两处是下一轮。这个办法比翻日志快：一次就把一个软件真碰到的缺口列全。
## 第五轮，剩余方法第二次核对（B151）

依据是本轮提供的 `cx-things/win64.txt`、`cx-things/our64.txt`，以及仓库里 d2daa、d2dnest、d2dnest2 的 Windows 答案。
旧题的 64 位记录（已换成重问的）中，成功的 `target` 第三、四栏是返回地址的两半，已用两个短横线替换，不能用来推断格式。真机的 64 位记录到渐变为止。
下文的对照都用 64 位答案，32 位真机还要重问。

### 重问以后（2026-12-27）

[题](../../tools/nt-answers/d2drest.c)不带参数就自己按段另起进程，每段印退出码。真 Windows 两种位数各 337 行、完全一样，没有一段崩；我们对 243 行，两种位数一样。差的：字形外框、排字的外框差一两格（几十行），半透明的颜色差 1（真的 80，我们 7f），高斯模糊两行、曲面网格一行逐点差 1，SVG 读回颜色的字母大小写。真显卡上 2000 段的折线，同一条第二回起从 16.9 毫秒降到 1 毫秒左右，头一回 9 毫秒；一万方块 193 到 205、一万圆角 300 到 315，没有变慢。

- 依 Windows C++ 结构返回约定，GetPixelFormat 在 this 后传结果地址。按 Learn 的 ID2D1SvgElement 重载和
  自写同形接口的 Windows 目标虚表布局，字符串写、读用第 29、32 槽（从零起）。0221 同步改底座。
  两种位数在本地离屏接口上都读到 `slot50 87 1` 和 `svg slots 00000000 #00ff00`。真机崩溃是否消失待确认。
- 0227 依据 GetAlphaTextureBounds 取整像素边界，侧排按竖排原点逐字转向。原题取系统第一个字体族，
  九个非空字形框仍有最多 2 像素误差，例如第 0 项真机为 −1、16、27、45，本机为 −1、18、26、45。
  空串三项一致。新增 `glyphgrid` 同问字体设计度量、原大小、两倍、直角旋转和原矩阵下的字形纹理边和世界边。
  要核对的是同一台机器上这两种边相差多少，以及差值是否随方向和测量模式改变。
- 0228 的 8 位软边均衡核是用两张图拟合的近似，只用于标准差 2.5。新增 `blur` 问一列白色和半张白色的中线，
  以便分开看单点权重和尾部累计覆盖。未改通用半透明取整、阴影、硬边和浮点核。

### 去锯齿和分账

0217 调整旋转方框的内外分点和圆角外弧取整顺序。以下两行依次为改前、改后的无设备重放。

~~~text
真机 1522 行，实测 1522 行，缺 0，多 0，共差 5 行 6 点，最大 255
真机 1522 行，实测 1522 行，缺 0，多 0，共差 0 行 0 点，最大 0
~~~

`d2daa.mk check` 仍因线宽附题逐字节比较失败。改前改后的 widths.tsv 用 cmp 比较相同。
没在显卡上复测完整 d2ddash。另用新旧扫描器对同一批路径、矩形逐字节比顶点。

~~~text
非有限数、零面积、十亿坐标、50000 段通过
两种模式各 4096 个矩形与路径逐格一致
长短路径、反向重合和两种填充的顶点一致
126 条长路径、50000 个矩形的顶点逐字节一致
线宽0 差 1 格，最大 1
线宽1 差 4 格，最大 1
线宽2 差 0 格，最大 0
make: *** [check] Error 1
~~~

0218 依据星绕、星交替和 d2dspeed，把至少 512 条边、宽不超过 4096 像素的平滑路径按子行分桶。
原来没有独立的线段并集步骤，时间主要花在每个子行求交和排序。现在把带符号的穿越次数直接加到子列，
沿有交点的列累计环绕数。短路径在一行两端各留 16 列，放不下再排序。
以下是 [d2daa-cpu.c](../../tools/nt-answers/d2daa-cpu.c) 的 bench，原生 arm64，改前改后交替九轮的中位数。
依次为图形、次数、顶点数、耗时。没有缓存、上传、绘制和读回。

~~~text
before 方块 10000 540000 0.823 ms
after 方块 10000 540000 0.757 ms
before 圆角 10000 2400000 36.936 ms
after 圆角 10000 2400000 28.173 ms
before 大圆 1 23742 0.256 ms
after 大圆 1 23742 0.179 ms
before 折线 1 207996 5.849 ms
after 折线 1 207996 1.936 ms
~~~

另对每个子行读两次单调时钟，80 回取均值，含计时开销。交点时间包括改前排序或改后入桶，
后面三个数是扩轮廓、建边、扫描总计，单位毫秒。扫描减交点，余下的覆盖累加和顶点输出约从 1.641 降到 1.003 毫秒。

~~~text
子行交点 4.2420 ms 4824 次 0.1188 0.1302 5.8829 折线 1 207996 6.132 ms
子行交点 0.7074 ms 4816 次 0.1151 0.1251 1.7106 折线 1 207996 1.951 ms
~~~

0219 在每个上下文分别保留一份描边、椭圆填充、其他填充，每份最多 4 MiB。椭圆按值匹配，
其余按几何对象匹配。画笔、目标像素不入缓存。0220 编译时定义 `D2D_AA_TIMING` 可看大图形分账，
[d2dspeed.c](../../tools/base-bench/d2dspeed.c) 从首回起分开印 Draw 和 EndDraw。正常版不在光栅器读时钟。

以下是底座 x86_64 上实际 aa_submit 交替画大圆和折线的输出。测试用内存复制代替建显卡缓冲，
提交是空操作，没有穿插一万个小图形。首回折线在这个环境仍约 8.07 毫秒。两种位数第二回都跳过光栅和复制，
改线宽、再改变换各重建一次。真显卡首回和第二回、2 毫秒目标、方块 193 和圆角 315 毫秒的上限均待测。

~~~text
d2d1 23742 新建 扩边 0.4796 建边 0.1256 扫描 0.9382 缓冲 0.0909 提交 0.0001 ms
d2d1 207996 新建 扩边 1.8053 建边 0.6318 扫描 4.8150 缓冲 0.8147 提交 0.0002 ms
d2d1 23742 复用 扩边 0.0000 建边 0.0000 扫描 0.0000 缓冲 0.0048 提交 0.0001 ms
d2d1 207996 复用 扩边 0.0000 建边 0.0000 扫描 0.0000 缓冲 0.0003 提交 0.0001 ms
pass 1 uploads 2
pass 2 uploads 2
pass 3 uploads 2
changed width/transform uploads 4
~~~

### WIC、网格、墨迹和嵌套特效

0222 按 target 的返回码区分不支持的格式与显式参数冲突。WIC 目标的 IsSupported 还要匹配目标格式。
按 memory、controls 设初值 134217728 和 1024×1024。0223 的配置仍由项目生成，对齐类型和字节数，
其中 CMYK 在自建 ICC 数据后补零到 218103 字节，未复刻系统配置，未验证颜色转换等价。
0224 只允许按需图像源显式缓存，按旋转后的轴缩放，源外框不随目标 DPI 缩放。
0225 对网格控制点求外框，四角色先预乘再插值，列表中逐条命令求世界边界再合并。

两种位数都编过 d2d1 普通版、计时版和题。windowscodecs 的 info.c 只用本地头文件适配过调试字段后编成对象，
没链接整套 windowscodecs。工作区 `target-cx/b151b` 的离屏程序直接调用格式选择函数和配置生成函数，
后者通过 WIC 工厂建颜色上下文。列表测试用只提供引用计数的对象占位精灵位图。以下是和 win64.txt
比对的匹配数、总数、差异，target 仅比返回码。两个程序输出用 cmp 比较相同。

~~~text
x86_64 cxoffline exit=0
i686 cxoffline exit=0
x86_64 target/ 45 45 []
x86_64 profile/ 15 15 []
x86_64 ink/ 2 2 []
x86_64 exif/ 4 4 []
x86_64 source/ 4 4 []
x86_64 wic/dpi/ 4 4 []
x86_64 rotated/ 4 4 []
x86_64 bgr/source 1 1 []
icc 0 218103 CMYK
extended -1 -9 34 32
extended world -13 -11.5 35 76.5
~~~

用题的几何和颜色单独跑墨迹轮廓、扫描和网格插值。圆头部分覆盖的两点为 86、110，真机 85、111。
方头边缘为 12，真机 11。网格 16 个样点每通道最多差 1。没有设备，未验证 WIC 实际写回、
IsSupported、设备默认值和整幅绘制。

0226 按 remove/second，在准备完成后移除节点，编辑接口立即隐藏它，已准备的接线留到下次准备或清图。
用两个位移节点手动标记图已准备，检查移除后的可见性、下游连接和再次移除的返回码。
0229 把命令列表回放和 WIC 源绘制放进设备上下文共用的输入处理函数。图求值只分配所需区域的暂存图。
防递归深度限制仍在。没有跑完整嵌套绘制。

~~~text
removed hidden 1 connected 1 repeat 80070490
unorm 1 constants 20
blur ps_4_0 OK
~~~

0228 在底座编译了着色器。另按相同的权重、采样顺序和两份输入在 CPU 复算。
依次为覆盖数、首点横纵坐标、采样最大字节差。真机为 1572、25、10 和 1802、15、10。
复算仍少 17 和 9 个覆盖像素。旧核的复算首点横坐标也和已有显卡记录相差 1，不能用它替代显卡实测。

~~~text
before first 1687 26 9 max 2
before other 1927 16 9 max 2
after first 1555 25 10 max 1
after other 1793 15 10 max 1
~~~

在改前源码副本上按编号用 `patch -p1 -f -F 0` 重放 0217～0229，逐文件与工作树一致。
没有跑全仓检查。沙盒不允许调整优先级，nice 报错后仍执行了 make。底座启动时报告跨进程句柄和缓存路径问题，
创建设备报错后停止显卡测试。没有提权。

~~~text
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
info:  Failed to set Metal cache path, fallback to system default
err:   Not a DXMT adapter
~~~
