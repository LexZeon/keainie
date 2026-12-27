# 着色器反射（B158）

[d3drefl.c](../../tools/nt-answers/d3drefl.c) 在 Windows Server 2025 上现编 44 个着色器。
[真答案](../../tools/nt-answers/d3drefl/windows-2025.tsv.gz) 解开与本次的 `cx-things/win.txt` 逐字节相同。
663 行扣去 44 行编译结果和 44 行字节码，回放要答 575 行，含末尾的 `END`。
[0244](../../base/wine-patches/0244-d3dcompiler-reflection.patch) 读统计、功能和签名，
[0245](../../base/wine-patches/0245-d3dcompiler-rdef.patch) 读 RDEF。都改 Wine 共用的 `dlls/d3dcompiler_43/reflection.c`，按编号依次打。

## 最低功能级别

按真答案的 `level` 和 `needs` 行，先看有没有 `Aon9`，再看需要的功能和程序的着色器模型。
格号从零算，每格是一个小端 32 位数。下面是这卷能分出的全部情形。

| 字节码里的依据 | GetMinFeatureLevel | 份数 |
|---|---|---:|
| Aon9 第 3 格是段内字节偏移，指到的版本低 16 位是 0200 | 9_1 | 4 |
| 同一位置是 0201 | 9_3 | 1 |
| 没有 Aon9，SHDR 或 SHEX 版本低 16 位是 40，含计算着色器 | 10_0 | 16 |
| 版本为 41 | 10_1 | 5 |
| 版本为 50，未要求 64 个 UAV | 11_0 | 17 |
| 版本为 50，要求 64 个 UAV（SFI0 的 0x08 位） | 11_1 | 1 |

9_1 和 9_3 的外层版本都是 4.0，Aon9 第 1 格也都写着 2.0。真正区分它们的是**内嵌程序**的版本。
双精度加 11.1 双精度扩展（0x21）仍答 11_0，最低精度（0x10）既能出现在 11_0 也能出现在 9_1。
提前测深度（0x02）仍答 11_0。像素着色器写 u1、u3 不升，计算着色器写到 u11 的那份声明了 64 UAV 才升。
44 份 RDEF 编译标志都是 0x100，不能靠它区分级别。只测过表中组合，未据此推断所有 11.1 可选功能。

## 从哪里取值

- Wine 所带 vkd3d 的 `libs/vkd3d-shader/tpf.c` 中 `tpf_write_stat` 与真答案对照。
  STAT 的 20、22、23 格对应 MOVC、位运算和输入图元。曲面细分控制着色器的图元也照报 10。
  28 是逐样本着色，`sample` 和 `SV_SampleIndex` 两题为 1，`centroid` 为 0。29 是几何着色器实例数。
  34、35、36 是屏障、原子操作、存贴图。Wine 认 28、29、37 格，短版没有的格保留零。
  这卷即使有移位和 countbits，位运算数仍为零。第 22 格的位置另有 vkd3d 的 `VKD3D_STAT_BITWISE` 作依据。
- vkd3d 的 `vkd3d_shader_private.h` 中 `DXBC_SFI0_REQUIRES_*`、`vsir_global_flags` 与真答案对照。
  合并 SFI0 的 64 位掩码和 SHDR/SHEX 里的全局声明。声明操作码 0x6a，标志从位 11 起。
  提前测深度的那份没有 SFI0，声明的 0x04 对应需要的 0x02。读完所有段后才答最低级别。
- vkd3d 的 `dxbc.c` 和两份低精度题中，ISG1、OSG1 每项八格。比原来的六格在前面多流号，在末尾多最低精度。
  min16float 和 min10float 分别读出 1、2。PSG1 也按 vkd3d 的同一布局读，这卷没有它的正例。
- vkd3d 的 `libs/vkd3d-utils/reflection.c` 给出 RDEF 的基本表结构。真答案中 RD11 扩展的末格（段内偏移 56）
  在接口数组题为 2，其余为零。接口指针缓冲区的变量按起始槽和数组下标取槽，普通变量返回 UINT 的 -1。
  接口类型记录第 4 格指向子类型，两个实现类的第 6、7 格给出接口数和接口表偏移。
  题中两张表的第一项和子类型都指到 0xcc。结构成员的第三格是成员自身偏移，不能写回共用的类型。
  另用 Wine 的 `test_reflection_constant_buffer_blob` 查两个同类型成员，两种位数都答
  `offsets=0,4 same=00000000 byname=1 slots=1`。

## 实测

用随题底座、独立的 KEAINIE_HOME、无窗口模式和新编的两种位数 d3dcompiler_47.dll。
按原顺序逐行比较，去掉本地输出的回车。另取 small.txt 新登记的两行单跑 small.sh，解压的文件名作为参数交给题。
以下是比较输出和小题输出。

```text
cx-things/our.txt 相同 464 差 111 按序完全相同 False
target-cx/b158-small/d3drefl.txt 相同 575 差 0 按序完全相同 True
target-cx/b158-small/d3drefl-32.txt 相同 575 差 0 按序完全相同 True
小题 2 份，一样 1150 行，没有退步
d3drefl.c	575	575
d3drefl.c	575	575
```

[d3dfuzz.c](../../tools/nt-answers/d3dfuzz.c) 和 d3drefl.c 编法相同，参数是解压的真答案。
先确认自己重算的 44 份校验码都和原件一样，原件都能反射。每一字节前截断一次，每一字节异或 0xff 一次。
截断时能容纳总长就重写总长，能容纳完整校验码就重算。改到校验码本身时还把未修复的一份送进去，确认拒绝。
再逐段逐字节截短，同步改段数、段长、总长和校验码。另造三处子类型指向自身的环。
每次输入分别紧贴前、后 PAGE_NOACCESS 页，成功还读名字、成员、接口和初值末字节，再释放。
两种位数各自的最后一行相同，未触发保护页。此法检查输入两端，不能证明任意堆内访问都安全。

```text
原样=44 截断=30608 改坏=30608 段内截断=26404 自环=3 调用=176742 反射成功=51866
```

解析时先验段表、记录数、字符串终止符、初值范围和指令长度。RDEF 只留一份副本。
防止坏数据耗尽栈和内存，类型递归上限 64 层，记录总数上限为段字节数除以四，遇环拒绝。
这两条是本地保护措施，没有测 Windows 的相应上限。

另编过 64 位 d3d10、d3dcompiler_43、d3dcompiler_46 的 reflection.o，未跑这些版本的行为测试。
补丁在原文件上逐份通过 git apply 检查和应用，用 patch 正向、逆序撤回后分别和实测源码、原件一致。
只跑了本题和脚本语法、ShellCheck 警告级检查，没跑全库检查。编译命令保留 nice，沙盒拒绝了调优先级，
命令本身继续完成。底座另报跨进程放句柄不可用，未尝试解除限制。原文如下。

```text
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
底座：别的进程往这个进程放不了句柄：path must be shorter than SUN_LEN
```

## 还要问真 Windows 的题

把 [d3dparts.c](../../tools/nt-answers/d3dparts.c) 和 [dxbc-test.h](../../tools/nt-answers/dxbc-test.h) 放在一起。
在真 Windows 上无参数运行。要逐份比较原卷的段，也可在第二次运行时传解压后的 d3drefl 答案。

```sh
gcc -O2 -static d3dparts.c -o d3dparts.exe -ld3dcompiler_47 -ldxguid -luuid
d3dparts.exe > parts.tsv
```

- D3DGetBlobPart 各项是裸数据还是 DXBC，D3DStripShader 各标志及组合会留下哪些段？比较同一程序加调试、再加 PRIV 前后。
- STAT 第 22 格改为 17 并重盖校验，真机的 bit 跟着变吗？简单的 level_9_3 程序内嵌版本是什么？顶点着色器写 UAV 时要什么级别？
- 第二个接口变量和越界下标各答哪个槽？有真正基类时，类型记录哪一格变了，IsOfType 和 ImplementsInterface 各怎么答？
  现卷只覆盖没有基类的情况，GetBaseClass 仍返回空。没有按猜测解释第 5 格。

本地两种位数带文件名跑各 1184 行，无参数各 221 行，分别逐字节一致。
本地编译器无参数时两题答 `iface/compile 80004005`、`base/compile 80004005`，debug 也没有生成调试段。
这些本地输出没有当成真答案。d3dparts 尚未登记分数，也没改两个拆段函数。

## 第二轮，拆段（0280 到 0284）

[d3dparts 真答案](../../tools/nt-answers/d3dparts/windows-2025.tsv) 在这个克隆里有 **282 行**，末行是
`vsuav/refl`，没有题目自己打印的 `END`。照 small.sh，去回车，整行取交集，每行最多计真答案里那么多次。
用带 0244、0245 的随题源码先编了一次，再换成本轮的两种位数 `wined3d.dll` 和 `d3dcompiler_47.dll`。
只换后一份不会换掉编译器，Wine 的 `compiler.c` 把 D3DCompile2 交给 wined3d 导出的
`vkd3d_D3DCompile2VKD3D`。两种位数的分数已记入 [small.txt](../../tools/nt-answers/small.txt)。

```text
baseline 相同 109 差 173 另有 112
parts64 相同 219 差 63 另有 3
Counter({'iface': 32, 'base': 31})
parts32 相同 219 差 63 另有 3
Counter({'iface': 32, 'base': 31})
64 反射 575 575 True
64 基类和接口 9 True
64 其余按序 219 219 True
32 反射 575 575 True
32 基类和接口 9 True
32 其余按序 219 219 True
```

多的三行是 `END` 和两行编译失败。另接 D3DCompile 的错误输出，两题都在第一句停了。
所以拿不到 IFCE、程序和统计段。没有拿真答案里的字节充当编译结果。
上面的 575 是旧卷回放，9 是下文另拼的两份，只把无参数现编的 219 行算进拆段成绩。
另用 64 位现编旧卷，44 份中编成 33 份，这 33 份反射都成功。

```text
iface 80004005 <anonymous>:1:11: E5030: Unknown modifier "I".
<anonymous>:1:1: E5030: Unknown modifier "interface".
<anonymous>:1:13: E5000: syntax error, unexpected '{'

base 80004005 <anonymous>:1:11: E5030: Unknown modifier "I".
<anonymous>:1:1: E5030: Unknown modifier "interface".
<anonymous>:1:13: E5000: syntax error, unexpected '{'
```

### 容器和程序

- [0280](../../base/wine-patches/0280-dxbc-bounds.patch) 沿用 vkd3d 的 `dxbc.c` 和 `checksum.c`。
  版本、总长、段数、偏移表和各段写完，从字节 20 起算 `VKD3D_MD5_DXBC`，填在字节 4 到 19。
  编译、取签名、剥段和换私有数据都交给同一个序列化器。先按 64 位算总长，超过 32 位放不下就报错。
  解析先核对总长、段表、段头和段数据总量，再逐段检查。两处签名读取器都按实际的六、七、八格验长度。
  这些拒绝坏数据的条件是本地保护措施。校验对的含义是重算值一致，不能由段长相同推出整段字节或缓存键与真机相同。
- [0283](../../base/wine-patches/0283-dxbc-hlsl.patch)、[0284](../../base/wine-patches/0284-dxbc-tpf.patch)
  照 `plain`、`min`、`gs` 和旧卷 `cs40`、`min10` 写段。通常先 RDEF、输入、输出，再程序、可选的 SFI0、STAT。
  5.0、计算和最低精度写 SHEX，其余普通 4.x 写 SHDR。域着色器在输入后写面片，外壳着色器在输出后写面片。
  重复的面片语义名共用字符串。RDEF 的创建者保留实际的 Wine 和 vkd3d 版本，绑定表和缓冲区表共用缓冲区名。
- 旧卷 `minprec` 的签名和寄存器扩展字都写最低精度。现在能保留标量和向量浮点输入输出的精度，
  只在能确定的整寄存器上写扩展字，未补齐局部量和矩阵的最低精度运算。照 `minprec`、`ds50`，
  在程序末尾省掉整向量搬运，连续乘加只在允许重排、旧积不再用时合并。照 `cs64uav` 把类型化存储的立即数写成四分量。
  `vsuav/refl` 的功能位是 4，级别仍是 11_0。`stat22/refl` 确认改第 22 格后位运算数跟着变成 17。
- `const91` 和 `low/legacy` 给出 Aon9 的空绑定表、内层程序和版本。对直接输出四分量常量的
  `ps_4_0_level_9_1`、`ps_4_0_level_9_3`，用实际常量生成 def、两条 mov 和结束指令，
  内层版本分别为 ffff0200、ffff0201。顺序是 Aon9、SHDR、STAT、RDEF、ISGN、OSGN。
  需要纹理、输入或其它指令的 9.x 程序还没有通用的低版本后端。

下面是同一份题重编前后的实测输出，先旧后新。程序长度按字节，未测绘制时间。

```text
plain/src	 680 ISGN=36 OSGN=44 RDEF=248 SHDR=112 STAT=148
min/src	 548 ISGN=36 OSGN=44 RDEF=96 SHDR=132 STAT=148
ds/src	 828 ISGN=36 OSGN=44 PCSG=172 RDEF=96 SHDR=228 STAT=148
vsuav/src	 556 ISGN=36 OSGN=44 RDEF=132 SHDR=104 STAT=148
plain/src	 656 RDEF=248 ISGN=36 OSGN=44 SHEX=88 STAT=148
min/src	 14400 RDEF=100 ISG1=44 OSG1=52 SHEX=108 SFI0=8 STAT=148 SPDB=13824
ds/src	 744 RDEF=100 ISGN=36 PCSG=140 OSGN=44 SHEX=172 STAT=148
vsuav/src	 608 RDEF=136 ISGN=36 OSGN=44 SHEX=132 SFI0=8 STAT=148
```

### 取、剥和换

[0281](../../base/wine-patches/0281-d3dcompiler-parts.patch) 照 `d3dparts` 的 0 到 12。合法编号缺段都答
`80004005`。0、1、3 分别取输入、输出、面片签名，2 要前两种，4 要三种都在。
`ds/get4` 按输入、输出、面片重新装成 DXBC，和原段序不同。老名及 ISG1、OSG1、PSG1、OSG5 都认。
5 仍取 SDBG，不能用 SPDB 顶上。6、9、10 分别取 Aon9、SPDB、PRIV 的裸数据。
7、8 沿用 Wine 的 XNAP、XNAS。11、12 本卷只有缺段，带根签名和调试名的取法待真机。

按 `private/strip`，1 去 RDEF、STAT，2 去调试段，8 去 PRIV，组合按位叠加，保留段不换序。
`iface/strip1` 留 IFCE。4 和 16 在本卷不删任何段。
按 [D3DCOMPILER_STRIP_FLAGS](https://learn.microsoft.com/en-us/windows/win32/api/d3dcompiler/ne-d3dcompiler-d3dcompiler_strip_flags)
和 vkd3d 的 `TAG_RTS0`，16 也处理 RTS0。4 所指的测试专用段没有正例，未猜段名。

原题的 PRIV 是手工拼的，没有问过 Set。按 [D3DSetBlobPart](https://learn.microsoft.com/en-us/windows/win32/api/d3dcompiler/nf-d3dcompiler-d3dsetblobpart)
先实现编号 10 和零标志。没有就追加，有就替换，留下其它段。46、47 都导出。
下列是 [more.c](../../tools/nt-answers/d3dparts/more.c) 在底座上的输出节选，两种位数一致。二次写入故意用奇数字节。

```text
set10/0/8/0	00000000 676 RDEF=248 ISGN=36 OSGN=44 SHEX=88 STAT=148 PRIV=8 get=00000000 same=1
set10/0/3/1	00000000 671 RDEF=248 ISGN=36 OSGN=44 SHEX=88 STAT=148 PRIV=3 get=00000000 same=1
set10/0/0/1	8876086c
set10/1/3/0	8876086c
```

### 编译标志和调试库

`debug` 和 `min` 在 STAT 后有 SPDB，`plain` 没有。按 [D3DCOMPILE 常量](https://learn.microsoft.com/en-us/windows/win32/direct3dhlsl/d3dcompile-constants)
和旧卷默认的 0x100，RDEF 记下请求的标志及 NO_PRESHADER。DEBUG 决定是否写 SPDB。
跳过优化、O0、IEEE 严格都关闭本轮的末尾合并，IEEE 严格也不声明允许重排。
普通严格和 O1 到 O3 不单独增删段。这些只管写段和本轮新增的合并，原编译器的其它优化和严格语法检查没有补全。

照 [MSF](https://llvm.org/docs/PDB/MsfFile.html)、[PDB](https://llvm.org/docs/PDB/index.html) 和 Wine 的
`include/wine/mscvpdb.h`、`tools/winedump/pdb.c` 写最小的空符号库。保留实测的 13824 字节，
512 字节一页，9 页在用，其余在两份位图上都标为空闲。目录只列旧目录、信息、TPI、DBI、IPI，
标识取程序段摘要。没有源码、行号或符号，不能单步调试。用同一份 Wine 编的 winedump
以 `dump -j PDB,TPI,IPI,DBI` 读完，以下是节选，未实测微软调试器。

```text
Header (DS)
	signature:        Microsoft C/C++ MSF 7.00
	block_size:       00000200
	free_list_block:  00000001
	num_blocks:       0000001b
	toc_size:         00000028
	unknown2:         00000000
	toc_block:        00000003
		num_streams:    5
```

### 基类

[0282](../../base/wine-patches/0282-d3dcompiler-base.patch) 照 `base/rdef`，B 在 0x248，第 5 格是
0x1d8，指向 A，和成员 `$super` 的类型偏移相同。沿用原来的类型表和拒环检查。
`GetBaseClass` 有基类时交出那个类型，没有时返回空。`IsOfType` 对自身和基类都答 S_OK。
`base/bb` 的直接接口数为零。用 [fixtures.c](../../tools/nt-answers/d3dparts/fixtures.c)
把两份真 RDEF 各自装进现编的普通容器，修段表和校验码，交给 d3dparts 回放。9 行都对，其中三行如下。

```text
iface/i	at=0 size=2 slots=0,1,4294967295 if=0 self=00000000
iface/u	at=2 size=1 slots=2,4294967295,4294967295 if=0 self=00000000
base/bb	at=16 size=20 slots=4294967295,4294967295,4294967295 if=0 self=00000000 base=00000000
```

### 谁读程序段

- Wine 的 `dlls/wined3d/shader_sm4.c` 里，`wined3d_shader_extract_from_dxbc` 逐段交给
  `shader_dxbc_process_section`，最高模型至少 4 时，SHDR、SHEX 共用同一分支。
  内带 vkd3d 的 `libs/vkd3d-shader/dxbc.c` 也认两个名字。用自己现编的同一个像素程序改段名、重算校验，
  走 D3DDisassemble 验过 vkd3d 读取，没有测 wined3d 画图。
- [自研 D3D12](../../base/d3d12/dxil/dxil.cpp) 的 `translate_old` 按段名找程序和签名，
  SHEX、SHDR 都交给 OldReader。把 7 个现编程序、改为 SHDR 的 plain、加 PRIV 的 debug
  分别交给 `kdxil::translate`，9 份都返回真。只验翻译入口，未建 Metal 管线。
- [打包脚本](../../base/pack.sh) 装的是 DXMT 的 d3d11、dxgi、winemetal。随题的
  `dxmt-SOURCE.txt` 标 v0.81-k4，`dxmt-THIRD-PARTY.txt` 列了 DXBCParser。
  目录里没有 DXMT 的读取器源码。`more.exe dxmt` 在 D3D11CreateDevice 就失败，
  没到 CreatePixelShader，**DXMT 是否收 SHEX 待有 Metal 的机器验证**。同一题接着测了 vkd3d。

```text
err:   Not a DXMT adapter
device	80070057
SHEX	 D3DDisassemble=00000000
SHDR	 D3DDisassemble=00000000
失败=1
debug.dxbc translate=1
ds.dxbc translate=1
gs.dxbc translate=1
low.dxbc translate=1
min.dxbc translate=1
old.dxbc translate=1
plain.dxbc translate=1
private.dxbc translate=1
vsuav.dxbc translate=1
```

### 坏容器和复现

在独立的 KEAINIE_HOME 里用无窗口底座，64 位、32 位各跑一遍。fixtures.c 按 d3dparts.c 的命令编，
给它本卷真答案文件名，输出 11 份。和解开的旧卷合在一起，共 55 份。d3dfuzz.c 对这份合卷逐字节截断、
翻转、段内截短，在保护页两边读反射，再让子类型、基类分别指回自己。两种位数末行相同。

```text
原样=55 截断=79872 改坏=79872 段内截断=74560 自环=18 调用=470514 反射成功=229736
```

[asan.py](../../tools/nt-answers/d3dparts/asan.py) 从打完补丁的源码取出 vkd3d 的容器解析、序列化、校验、
两处签名解析和 Wine 的拆段、剥段、换段函数，替换日志和 COM 分配外壳，在宿主用 Clang 的 ASan、UBSan。
逐字节截断和异或 0xff，先直接喂，再修总长和校验后喂。每次都调 Get、Strip、Set，
轮换编号和掩码，另逐段截短。用 dxbc-test.h 独立重算生成容器的 16 字节。
消毒器退出码 0。这里没有给整个 PE 或反射代码插桩，反射另用上面的保护页测。

```sh
# 从仓库根目录运行。T 是本次独立工作目录，home/all.tsv 是上述合卷。
T=target-cx/b158parts
python3 tools/nt-answers/d3dparts/asan.py cx-things/wine > "$T/asan.c"
nice clang -O1 -fsanitize=address,undefined -fno-sanitize-recover=all -Itools/nt-answers "$T/asan.c" -o "$T/asan"
"$T/asan" "$T/home/all.tsv"
```

```text
原样=55 截断=79872 翻转=79872 段内截断=74560 输出校验=336789
git 正向 5 逐字节一致
patch 正向 5 逐字节一致
patch 逆向 5 逐字节一致
```

最后三行是补丁另测。用 git apply --check、git apply 和 patch -p1 分别打到开工时留的原件，
和实测源码逐文件比，再用 patch -R 倒序撤回，比原件。另编过两种位数的 46、64 位的 43 和 d3d10 的
reflection.o，没有跑这些版本。没跑全库检查。沙盒拒绝调优先级，nice 自己继续执行，底座另有跨进程句柄提示，
DXMT 报缓存路径失败，均未提权或改权限。

```text
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
info:  Failed to set Metal cache path, fallback to system default
```

### 待真机

在真 Windows 用下列命令补问。原题只有默认和 DEBUG，没有调用 Set。
要核对 0 到 12 各编号、非零 Flags、已有 PRIV 换成三字节或零字节的返回码和段长，
以及各优化档、跳过优化、严格和调试组合的段表和 RDEF 标志。还需要真正含测试专用段、
根签名和调试名的样本，核对 strip4、strip16、get11、get12 的正例。

```sh
cd tools/nt-answers
gcc -O2 -static d3dparts/more.c -o more.exe -ld3dcompiler_47 -ldxguid -luuid -ld3d11
more.exe > more.tsv
```
