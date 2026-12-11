# 32 位程序的栈对齐（B51，2026-12-11 实测）

本机：M2 Max，macOS 27.2.1。运行时：Keainie Wine k4（默认）。

## 问题
Keainie Wine 的 32 位部分用 SSE 做浮点（ADR 0023，`i386_CFLAGS=-msse2 -mfpmath=sse`）。Windows 32 位的调用约定只保证栈 4 字节对齐，
MSVC 编的老游戏调用系统 DLL 时，栈可能偏 0、4、8、12 字节。如果 Wine 的哪个函数默认栈是 16 字节对齐、用 movaps 这类
要求对齐的 SSE 指令访问栈上的变量，在真 x86 上就会出错崩溃。我们的探针都是 mingw 编的（栈 16 字节对齐），平时测不出来（顾问指出）。

## 结论：没有问题，不用改构建参数

1. **编译参数本来就对**：Wine 的 configure 给 32 位 PE 部分加了 `-mpreferred-stack-boundary=2`（构建目录的 Makefile 里的
   `i386_EXTRACFLAGS`）。GCC 因此假设进来的栈只有 4 字节对齐，函数需要 16 字节对齐时自己在开头对齐（`and $0xfffffff0,%esp`）。
   加 `-mstackrealign` 没有用处，不加。
2. **静态扫描**（`tools/wine-checks/stack-align-scan.py`）：构建目录里 702 个 32 位 DLL 和 EXE，找「用要求对齐的 SSE 指令访问栈、
   开头却没对齐栈」的函数：**0 个**。脚本是有效的：同一个用了向量运算的函数，按 `-mpreferred-stack-boundary=4` 编译会被抓出来
   （`movaps %xmm0,0x4(%esp)`、`addps 0x4(%esp),%xmm0`），按 Wine 的参数编译不会。
3. **实际调用**（`tools/stack-probe`，已加进 `scripts/smoke.sh`）：探针按 `-mpreferred-stack-boundary=2` 编译，用一段汇编把栈摆成
   四种偏移，再调用 msvcrt、ucrtbase、msvcr100（sin、pow、atan2、exp、floor、qsort 带回调、sprintf、atof、memcpy）、
   d3dx9_43（矩阵乘、求逆、透视、旋转、向量变换和归一化、四元数插值），加上参数 `d3d9` 时还调用 IDirect3DDevice9 的方法
   （SetTransform、SetRenderState、Clear、BeginScene、SetFVF、DrawPrimitiveUP、EndScene、Present）。四种偏移下全部结果正确，不崩。
4. **Rosetta 2 不会因为没对齐的 SSE 访问出错**：直接试了地址除以 16 余 4、余 8 的 movaps 读写、movdqa 读写和带内存操作数的
   addps，都照常完成，没有异常。真 x86 上这些都会出错。所以在 Apple 芯片上，即使哪个函数漏了对齐，也不会因此崩溃。
   这也解释了为什么对照程序（按 16 字节对齐编译、故意在没对齐的栈上调用）在四种偏移下都没崩。

## 以后要注意
- 以后不靠 Rosetta 的路线（原生 ARM64 的 Wine 加别的 x86 转译器，B18）要重新测：别的转译器可能会模拟对齐错误。
  到时候 `stack-probe` 和扫描脚本直接能用。
- 新版本的 Keainie Wine 如果改了 32 位的编译参数，重跑扫描脚本。
