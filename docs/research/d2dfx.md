# Direct2D 内建特效第三轮（B192）

[上次显卡记录](d2deffects.md#第二轮在真显卡和真-windows-上2026-12-27)两种位数各 1841/2117 行完全一致，
[画图卷](../../tools/nt-answers/d2ddraw.c) 228 组采样中 218 组在容差内。按上次列出的十组和本轮改前代码核对，
下表每行都含 BGRA8 和 RGBA16F 各一组。原来的 [d2dcheck.py](../../tools/nt-answers/d2dcheck.py) 逐通道容差分别为 2 和 0.01。
不支持时没有像素行，也计为未过。下表没有用 CPU 推算更新显卡成绩。

| 题名 | 改前缺口 | 这轮可核对的结果 |
|---|---|---|
| graph | 默认阴影不支持标准差 3 的均衡核 | 0577，CPU 两格式最大差 2 和 0.00824。右下界仍少一格 |
| 2DAffineTransform/4 | 各向异性采样未接 | 0578，C 算范围与真机一致，像素待显卡 |
| Blend/4 | 溶解未接 | 0579，两格式的模型仍各差两点，不能算过 |
| Brightness/0 | 同时移动黑白点 | 0580 只接单移黑点。原卷这组仍不支持 |
| 2DAffineTransform/5 | 剪切矩阵的高质量三次缩小 | 直接用三次核最大差 47 和 0.185181，未接 |

## 公式、边界和复算

- [Shadow](https://learn.microsoft.com/en-us/windows/win32/direct2d/drop-shadow) 从输入透明度取阴影，
  颜色属性给的是未预乘的颜色。[Gaussian blur](https://learn.microsoft.com/en-us/windows/win32/direct2d/gaussian-blur)
  的标准差默认 3。[第二卷](../../tools/nt-answers/d2dround2.c) 的 GaussianBlur/1、Shadow/1 单独画都是 -11 到 43。
  0577 共用 0486 已有的近似权重，向上游多要最外两圈。graph 的饱和度不动透明度，模糊和阴影分两次算，中间按目标格式舍入。
  两次各扩 11 算到 54，真机是 55。仍要量奇数起点和宽度。
- [2D affine transform](https://learn.microsoft.com/en-us/windows/win32/direct2d/2d-affine-transform)
  和 [Scale](https://learn.microsoft.com/en-us/windows/win32/direct2d/high-quality-scale) 区分各向异性和高质量三次采样。
  0578 为输入生成多级纹理，用逆变换后的坐标导数选层和方向。需要整张有限输入，显存开销和大图待测。
  普通线性在 /4 最大差 19 和 0.074951。/5 先缩小再插值，但剪切时的预缩小方向和核宽还没有足够的答案。
- [Blend](https://learn.microsoft.com/en-us/windows/win32/direct2d/blend) 的 Dissolve 以坐标产生确定的均匀阈值。
  真机样点要么保留底图，要么用完全不透明的源色。0579 用整数乘法和异或移位，序列由本项目选定。
  256×256 网格上，源透明度从 0 到 1 每次加 0.25，取源次数见下。与真机的图案仍有差别，未按题目选择种子。
- [Brightness](https://learn.microsoft.com/en-us/windows/win32/direct2d/brightness) 的黑白点各有两个坐标。
  第二卷 /2 只把黑点横坐标 b 改成 0.125，预乘通道按 `(c - alpha*b)/(1-b)` 算，负值留到浮点输出。
  /1、/3 移动白点后，即使不截负值，直接连直线最大差仍有 7、0.028559 和 6、0.024367。没有推广这条直线。

从仓库根运行 `python3 -B tools/nt-answers/d2dmodel.py`。下列是 CPU 对 Server 2025 答案的复算节选。
Shadow/1 和 Brightness/2 属于第二卷。溶解的坐标从输入原点算，画到目标上要各加 16。

~~~text
Shadow/1 2 0.00592
bgra8 graph 2
rgba16f graph 0.00824
Brightness/2 0 0.000468
Blend/4 [0, 16401, 32775, 49247, 65536]
Blend/4 半浮点超差的输入坐标 [(20, 12), (20, 20)]
~~~

## 属性和无设备验证

按 [d2dprops 真机答案](../../tools/nt-answers/d2dprops/windows-2025.tsv) 核对。
`bash night-tools/dll.sh d2d1` 重放补丁并换进 rt。普通 64 位 d2ddraw 只建成工厂。
临时测试库在 target-cx 直接编入打过补丁的 effect.c，提供只做引用计数和 CreateEffect 的设备上下文，
用真正的工厂、属性实现、边界函数、着色器生成和 D3DCompile。没有提交测试库，也没有把替身放进 rt。
两种位数的着色器顺序为默认阴影、溶解、各向异性、单移黑点。结果节选如下。

~~~text
换进 rt：x86_64 d2d1.dll
换进 rt：i386 d2d1.dll
device/hardware	80070057
device/warp	80070057
device/context	80070057
bounds 00000000 -11 -11 43 43
graph 00000000 -22 -22 54 54
request 00000000 -10 -10 15 15
shader 0 00000000
shader 1 00000000
bounds 00000000 -1 -1 30 47
shader 2 00000000
shader 3 00000000
invalid/3/4	88990029 88990029
invalid/0/3	80070057 80070057
invalid/0/5	80070057 80070057
invalid/0/0	80070057 80070057
~~~

- 两种位数各实际答了 658 行，按全卷 663 行计得 529、525。没问设备三行和子进程两行。129 行涉及自行撰写的说明长度。
  241 条属性初值在 64 位全部相同，32 位有四个接口指针长度为 4，参照卷为 8。枚举字段 278 行均相同。
- 错误索引、短、长和零字节的读写已经对上。原卷没有数值越界的 HRESULT。
  [d2drange](../../tools/nt-answers/d2drange.c) 逐项新建实例，问上下限和读回。两位数离线输出 cmp 一致，66 个创建结果，2922 行加 END。
  当前高斯标准差写入负数会成功，尚未拿到真机对应答案。没有根据文档所列区间猜写入时的错误码。

## 复测

有显卡的 Mac 在仓库根运行 `bash night-tools/dll.sh d2d1 && bash tools/nt-answers/d2dfx.sh rt`。
脚本清理临时 C 盘，保留两种位数的原始输出、逐行差异和 .samples。已查 bash 语法和 shellcheck，未跑完整显卡流程。
用真机卷自比，判卷为 228/228、116/116。临时删一组再改一组能报缺行和首个超差点，得 226/228。
新题的 Windows 命令见[留给真 Windows](questions-for-windows.md#fxthreeb192)。真机答卷回来前不抬门槛。
