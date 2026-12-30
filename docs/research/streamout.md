# DXMT 的流输出（B163，2026-12-27）

依据微软 [D3D11.3 功能规格](https://microsoft.github.io/DirectX-Specs/d3d/archive/D3D11_3_FunctionalSpec.htm)
§8.9～15、§13.5、§14、§20.4.9～10 和 Learn 的
[创建流输出着色器](https://learn.microsoft.com/en-us/windows/win32/api/d3d11/nf-d3d11-id3d11device-creategeometryshaderwithstreamoutput)、
[声明项](https://learn.microsoft.com/en-us/windows/win32/api/d3d11/ns-d3d11-d3d11_so_declaration_entry)、
[查询](https://learn.microsoft.com/en-us/windows/win32/api/d3d11/ne-d3d11-d3d11_query)。

[0016](../../patches/dxmt/0016-d3d11-stream-output.patch) 是给立即上下文的试验补丁。
已拿到 [Windows 2025 的 91 行答案](../../tools/nt-answers/streamout/windows-2025.txt)。写 0016 时只验了 CPU 重放和部分编译。2026-12-30 在真显卡上两种位数 91 行全对。

## 0017 复查

[0017](../../patches/dxmt/0017-d3d11-stream-output-predicate.patch) 依据 12 组建查询结果。
0016 的 CreatePredicate 全部转交 CreateQuery，导致以下 24 行答成功。现在只拒绝实测的流零、一溢出谓词。
无后缀谓词仍看所有流，双流第 47～50 行是流零 3/3、流一 4/6、溢出 1。
流二、三和直接用 CreateQuery 建分流谓词各答什么，还要问真 Windows。

在构建目录运行 `python3 -I <仓库>/patches/dxmt/tests/streamout.py <打好补丁的 DXMT 目录>`。
[替身](../../patches/dxmt/tests/streamout.cpp)按题目人工提供着色器记录、槽布局、资源和设备，用实际的绑定、DrawAuto、
写回、CreatePredicate、SOQuery 和光栅开关代码。逐行比查询及缓冲的每个字节，含缺槽、短槽、空洞、续写、重置、
拆带、实例、两种 DrawAuto 和光栅开关下的槽零。第 89、91 行分别应为 00000000、ff0000ff，只核了关、开选择，没生成像素。

```text
第 1 行实收「分槽续写 建查询3 00000000」，预期「分槽续写 建查询3 80070057」
CPU 重放 65/89，差异行 [1, 2, 9, 10, 17, 18, 24, 25, 31, 32, 38, 39, 45, 46, 53, 54, 60, 61, 67, 68, 74, 75, 81, 82]，89、91 的像素未测
CPU 重放 89/89，差异行 []，89、91 的像素未测
几何带、重起、0～64 字节边界通过
```

§14.3、§14.5。建布局时已拒绝非空槽的零步长。直接给写回段零步长，逻辑缓冲末尾的哨兵会变，
现在写回也拒绝。偏移 1、4、5、0xfffffffe 配 4 字节容量，另测 IA 步长为零。两份 CPU 测试用 ASan、UBSan。
在给定副本补 0009、0010、0011（略过已改的 dxgi_interfaces.h），按序应用 0016、0017 后，
两种位数 MinGW G++ 的 device、context_imm 语法检查通过。0017 未动普通绘制路径，未计时。

## 0022：算得出落点的直接写（2026-12-30）

0016 每笔都等 GPU 空下来，下面写着「没有测帧率」。它进了 12-29 编的正式包，真窗口一量才看见代价：Muck（Unity 2019.4）主菜单每帧五笔流输出，
全是点列表、不带索引、只有顶点着色器，一帧停五回。同一台机器、负载 17～25，三边轮着四回：

| | 每秒帧数 | 占几个核 |
|---|---|---|
| 12-27 的底座，流输出还没做全 | 142.3、143.0、142.9、142.9 | 1.8～2.0 |
| 带 0016 的 | 97.9、87.7、97.9、100.0 | 0.8 |
| 带 0022 的（本机编，负载 8） | 143.9 | 0.92 |
| 默认运行时 | 137.7、133.9、137.6、136.0 | 1.2～1.3 |

是哪一份：只把 `d3d11.dll` 换回旧的 135 帧，只换 `dxgi.dll` 还是 82。先猜过线程优先级，把底座的线程整体抬高 16，帧率 102 对 103，不是它。

[0022](../../patches/dxmt/0022-d3d11-stream-output-direct.patch) 让这一类由顶点着色器直接写目标。§14.4：第 k 个顶点落在起点加 k 个步长，
装不下的图元连同后面的都不写，所以写几个、填到哪里、查询的数开画前就知道。写登记在 DXMT 原有的冒险跟踪上。
[`sodirect.c`](../../tools/nt-answers/sodirect.c) 172 行、`streamout.c` 91 行（硬件设备）两种位数全对，慢路和直写各自都对。
故意不登记写，四十回来回改写的那三组 15 行全错；上限多放一个，9 行错。

还要等 GPU 的：带索引的、成带的、带几何着色器的、凑不齐一个图元又有几个实例的、起点不是 4 的倍数的。DX10 时代拿几何着色器做粒子的会碰到（B282）。

## 原来一笔画走到哪

- `d3d11_device.cpp` 只在 DXBC、有声明、禁止光栅化时尝试建布局，不分顶点着色器（VS）和几何着色器（GS）。
  布局的内部接口交回空 GS。布局失败又退到普通 GS，丢掉声明。因而看到日志还不能断定调用方传了哪种字节码。
- `d3d11_input_layout.cpp` 只收流 0、槽 0，还拿分量数减起始分量，导致从 y 取一个分量会被忽略。
  `ShaderVariantVertexStreamOutput` 在 VS 末尾调用 `PopulateOutputStreamOutput`，
  用顶点号减起点、乘步长、加声明内的偏移，在槽零直写。跳过空洞，但没有容量、实例、拆带和已填字节计数。
- 普通 GS 能直通的会并进 VS。其余走 `d3d11_pipeline_gs.cpp` 和 `dxbc_converter_gs.cpp`，
  Metal 对象着色器跑 VS，把一组顶点、实例号、有效图元掩码等交给网格着色器跑 GS。
  `emit` 和 `cut` 只组装光栅化要用的网格。多流指令还断言流号为零。
  `UpdateSOTargets` 选到几何管线时，`encodeStreamOutputBuffers<Geometry>` 只报
  `unimplemented stream output from geometry pipeline`。这条日志本身不取消绘制。没有颜色、深度附件和 UAV 时，
  另一个更早的检查就会拒绝开始渲染。DrawAuto 只置兼容性标志，两种 SO 查询都没创建。

## 0016 怎么写

1. §14.1～3 允许每条流分到多个槽，每个槽只接一条流。按字节码的阶段保留 GS 或只用 VS 的签名。
   按流找语义和寄存器掩码，`StartComponent` 从语义的首分量开始，`ComponentCount` 是个数。
   空名字只推进该槽偏移，允许大于四个分量。每槽的声明窗口最多 512 字节，步长最多 2048 字节。
   布局、光栅化的流和 GS 都参与相应的缓存键。D3D10 复用原来的转接接口。
2. §13.5、§14.7 要求多个流只出点，光栅化独立选择一路或关闭。带声明的真 GS 即使可直通也跑网格着色器。
   VS 或网格着色器直接绑定第 5 个编号的暂存缓冲。每次 GS 调用按绘制实例、输入图元和 GS 实例留出
   `maxvertexcount` 格，每个 emit 写流号、是否另起一条带和选中的原始 32 位分量。cut 不占格。
   VS 路径按实例和顶点号留格，索引绘制另读索引按 IA 次序回放。无需用不同 GPU 线程抢到计数器的先后决定顶点次序。
3. §8.10～15、§14.5～6 先拆带再判断容量。三角形带按首顶点和绕序展开为
   `012 / 132 / 234`，起带重新算奇偶。一个流的所有槽都放得下整个图元的完整步长才写。没绑的声明槽算满，
   没声明的槽不参与。写满继续数需要的图元，其他流照写。原缓冲的空洞和步长尾部保持原样。
4. §14.4、§8.9 把已填字节数放在缓冲上。新建为零，显式偏移即使和上次相同也重置，-1 跨解绑保留。
   DrawAuto 用 IA 槽零的已填字节数减去当前偏移，再除以当前步长，不够就不画。
   §20.4.9～10 的 Begin 和 End 各看一次累计值。无后缀统计取流零，无后缀溢出谓词看任一流。
   支持取查询结果，未实现用 SetPredication 控制后续绘制。

**代价和边界。** 立即上下文每笔流输出等 GPU 完成，由 CPU 在共享内存里组装和写回。
间接参数、VS 索引需要另外读回。单块暂存设了 256 MiB 上限，超过时报错跳过，稀疏索引和大 GS 声明尤其容易碰到。
延迟上下文的录制重放、曲面细分后的流输出未接。沿用原来 GS 输入装配，带重启索引跨线程组的绕序仍需单测。
普通绘制只读 GS 内部接口上的布局指针，不新增分配或查表，原管线描述里的布局接口查询也去掉了。
这是代码路径核对，没有测帧率、每笔耗时或分配次数。不能据此判断游戏已经恢复显示。

## 问真 Windows

[streamout.c](../../tools/nt-answers/streamout.c) 用 D3DCompile 现场编自己的 HLSL，要求功能级别 11_0。
两次分别运行，不自动换设备。默认 WARP，参数 `hw` 走硬件。两种位数都能用相同的参数。

```bat
streamout-x86_64.exe > warp64.txt
streamout-x86_64.exe hw > hw64.txt
streamout-i686.exe > warp32.txt
streamout-i686.exe hw > hw32.txt
```

读每行「答 」后面的用例名。缓冲从第零字节开始按内存顺序打印十六进制，初值为 cd。
查询 0、1 是无后缀的统计、溢出谓词，2、3 看流零，4、5 看流一。下表是原题，实测见页首。

| 题 | 核对什么 |
|---|---|
| 分槽续写、短槽、缺槽、大空洞 | 不同步长、非零起点、空洞和末尾填充是否保留 cd，短槽是否让同流另一槽同时停止，缺槽如何计数 |
| 同址重置、实例 | 同一缓冲再次传零有没有从头覆盖，两个实例的顶点是否连续 |
| 顶点带、几何带、差一个顶点 | 第二个三角形的确切字节次序，RestartStrip 后从哪开始，44 字节能否只写前三个完整三角形 |
| 双流 | 流一先满，流零能否继续，普通统计和普通谓词各跟哪一路 |
| 只设偏移自动、写后自动 | 只设到 20 字节与从 4 字节写入四个点，解绑后 IA 从 8 字节开始，两种 DrawAuto 是否都画三个点 |
| 光栅关、光栅开 | 同时绑着像素着色器和 1×1 离屏目标，只改 RasterizedStream，比较槽零字节和目标像素 |

## 0016 当时的本机核对

目录里有 0001～0013，没有 0014。给定源码里 0011 的 DXGI 继承关系已改，但 D3D11 实现缺两个方法。
初次语法检查原文节选如下。

```text
src/d3d11/d3d11_device.cpp:1336:63: error: invalid new-expression of abstract class type 'dxmt::MTLD3D11DXGIDevice'
```

只在 `target-cx/base` 的源码副本补了 0009、0010、0011（跳过已改的 `src/dxgi/dxgi_interfaces.h`）。
0016 单独用 `git apply --check -p1` 检查两份源码，再重放到补齐的副本，用 `diff -qr` 比编译副本。
编译用 nice 和 make -j 4，nice 自己报完警告后继续。小题用两套 MinGW GCC 的
`-std=c11 -Wall -Wextra -Werror -ld3d11 -ld3dcompiler`，库放在源文件后面。实际输出节选如下。

```text
nice: setpriority: Operation not permitted
target-cx/streamout-i686.exe:   PE32 executable (console) Intel 80386, for MS Windows
target-cx/streamout-x86_64.exe: PE32+ executable (console) x86-64, for MS Windows
给定源码检查通过
补齐后检查通过
重放与编译副本逐文件相同
```

MinGW G++ 两种位数用 C++20、`-fsyntax-only` 查了 D3D11 的 device、shader、pipeline_cache、pipeline_gs、
input_layout、pipeline、context_imm、context_def、buffer、query 和 DXMT 的 context、buffer。
32 位两个上下文又加 `-fno-exceptions`。Clang 用 Objective-C 模式查了 WineMetal 的 unix 文件，有三个弃用警告。
补丁内 `src/d3d11/stream_output_test.cpp` 用 Clang++ 加 `-fsanitize=address,undefined` 编运行，
只给写回段喂人工记录，不经过 D3D11、着色器或 GPU。

```text
检查退出 0
3 warnings generated.
几何带、重起、0～64 字节边界通过
顶点带、索引断带、续写通过
空洞、步长、短槽、空槽、独立溢出通过
重放测试和 32 位无异常语法检查退出 0
```

AirConv 的几何转换文件在第一个 LLVM 头停下，没有下载依赖。未验证其余转换文件、HLSL 编译、完整链接、两种位数间的参数传递和显卡输出。

```text
In file included from src/airconv/dxbc_converter_gs.cpp:1:
src/airconv/air_signature.hpp:23:10: fatal error: 'llvm/IR/DataLayout.h' file not found
```
