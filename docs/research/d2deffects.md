# Direct2D 特效的三份题（B151）

[上次扫软件](sweep4.md)遇到问特效类别答 80070490。这次先问 Windows，暂不改绘图实现。
题按 Microsoft Learn 的 [Built-in Effects](https://learn.microsoft.com/en-us/windows/win32/direct2d/built-in-effects)、
[Custom Effects](https://learn.microsoft.com/en-us/windows/win32/direct2d/custom-effects)、
[ID2D1Effect](https://learn.microsoft.com/en-us/windows/win32/api/d2d1_1/nn-d2d1_1-id2d1effect)、
[ID2D1Properties](https://learn.microsoft.com/en-us/windows/win32/api/d2d1_1/nn-d2d1_1-id2d1properties)、
[D2D1_PROPERTY](https://learn.microsoft.com/en-us/windows/win32/api/d2d1_1/ne-d2d1_1-d2d1_property)
和 MinGW 的公开接口写。离线按记忆列页名和算法，链接没联网核对。**还没有真 Windows 的答案。**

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

## 建议顺序

1. 先对登记表、工厂和实例的类别、属性和错误码。用同一份描述生成三处回答。
2. 让 DrawImage 沿输入取图，先做包围盒、目标偏移、DPI、裁剪、命令列表和换输入后的失效。
3. 用已知公式的单像素变换打通两种格式，再补合成、混合、查表、仿射变换和边界。
4. 用真机样点定模糊、阴影、卷积、形态学、置换、光照和统计。噪声单独核对。
5. 按回调记录接自定义图、直通与缓存，再做资源纹理、顶点和计算节点。
