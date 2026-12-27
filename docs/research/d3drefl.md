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
