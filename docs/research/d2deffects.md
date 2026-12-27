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
