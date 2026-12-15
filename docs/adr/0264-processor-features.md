# 0264 共享数据页里的处理器特性：照 cpuid 填，和 CPU 无关的照真 Windows 实测

- 状态：已采纳
- 日期：2026-12-14
- 相关：[0231](0231-shared-data-time.md)（共享数据页里的时间）、[0263](0263-runtime-unix-libraries-and-batched-stand-in.md)（同一轮，声音驱动接上了）、
  [0257](0257-game-probe-and-user-folders.md)（小游戏题）

## 背景

ADR 0263 接上声音驱动以后，小游戏题建主声道、源声道、开播都答 0，可放声音的时候进程挂了：先是执行地址 0（调了空的函数指针），
异常回溯问到底座没做的 `unwind_builtin_dll`，再在栈上写出界。

XAudio2 里的 FAudio 照 `IsProcessorFeaturePresent(PF_XMMI64_INSTRUCTIONS_AVAILABLE)`（SSE2）挑格式转换、重采样、混音的函数；
x86_64 上编的时候没带「没有 SIMD 时」的那一套，问到没有 SSE2 时这几个函数指针就空着（接口线索：CrossOver 26.3.0 的
`libs/faudio/src/FAudio_platform_win32.c`、`FAudio_internal_simd.c`）。`IsProcessorFeaturePresent` 直接读共享数据页里
`ProcessorFeatures` 那 64 格，底座只填了系统调用那一格和时间，这 64 格全是 0：一个只打这 64 项的小程序在底座上一项都答「没有」。

不只是 FAudio：程序照这张表挑代码路径（SIMD、`cmpxchg16b`、`rdtscp`），运行库照 `PF_FASTFAIL_AVAILABLE` 决定出错时怎么结束。

## 决定

1. **出题**（`tools/nt-answers/q_processor.h`，整卷，新的一类 `Processor/`，全对才算 1 分）：文档「IsProcessorFeaturePresent」的 PF_ 各项。
   - 和 CPU 有关的 24 项不问值（真 Windows 的机器和 Mac 不一样），问「和 cpuid 说的一样不一样」：cpuid 各位的意思照 Intel SDM 第 2 卷、
     AMD APM 第 3 卷，AVX 这些还要系统开了寄存器状态（OSXSAVE、XGETBV 读 XCR0）；DAZ 照 FXSAVE 存下的 MXCSR_MASK（Intel SDM 第 1 卷 11.6.3）。
   - 和 CPU 无关的问值：0、1、4、5、9、12、15、16、23、63；ARM 的 28 项合成一题；64 以后合成一题。
   - 虚拟化的两项（20、21）和整张表只打出来，不比。
2. **真 Windows 2022、2025 的答案**（64 位、32 位四份都一样，只差一项）：
   - 和 cpuid 对得上的 23 项都对得上；**DAZ（11）答 0**，哪怕 CPU 有 DAZ。2022 不报 BMI2（60），2025 报：两版都存着，哪一版都算对。
   - PAE（9）、NX（12）、fail-fast（23）是 1；0、1、4、5、15、16、63、ARM 的、64 以后的都是 0。运行器上虚拟化那两项是「0 1」。
3. **底座照这个填**（`base_nt::processor::features`，纯逻辑，测试给假的 cpuid；`low::processor_features` 在建共享数据页时执行本进程的
   cpuid、xgetbv）：和 CPU 有关的照 cpuid 和 XCR0；DAZ 照实测答 0；PAE、NX 答 1；虚拟化两项答 0（底座不给程序虚拟化）。
   Mac 上的底座执行 cpuid 看到的是 Rosetta 给这个进程的 CPU，程序自己执行 cpuid 看到的也是它，两边对得上。
   位置是 `KUSER_SHARED_DATA` 的 0x274（`wine::SHARED_PROCESSOR_FEATURES`，照 Wine 的 `include/ddk/wdm.h`，只当对接线索）。
4. **fail-fast（23）先答 0**：真 Windows 是 1，可底座还不会把 `int 0x29` 照 fail-fast 处理（直接结束进程、退出码 C0000409，
   不交给异常处理）。答了 1，运行库出错时就走 `int 0x29`，在底座上会变成交给程序的访问违规，比现在更糟。答 0 时运行库照文档改用
   `TerminateProcess`。这一题先错着，下一步做。

## 结果

- 底座上那个小程序：0 项 → 13 项（2、3、6、8、9、10、12、13、14、32、36、37、38：Rosetta 给的是 SSE 到 SSE4.2、CX16、RDTSCP，没有 AVX）。
- 小游戏 46 → 47 / 47：放声音那一行答 `yes`，声音真的经 CoreAudio 放完了（音量 0，不出声）。
- 整卷多了 39 道 `Processor/` 的题，底座对 38 道，fail-fast 那道不对。
- hello.exe 每次（各 20 次、三遍、两种次序）：改前 42.5 / 42.3 / 42.5、42.5 / 42.6 / 42.4，改后 42.6 / 42.7 / 42.7、42.4 / 42.7 / 42.7 毫秒，没有变慢。
- 测试：`base_nt::processor` 四组（Rosetta 那种没有 AVX 的、AVX 要系统开了才算、最高页以外的不算、全开也是 0 的那些）；
  `tests/shared_time.rs` 读 0x7ffe0274 那 64 格，和本进程 cpuid 算的一样，SSE2 这些一定有。

## 还没做

- ~~`int 0x29`（fail-fast）~~：做了，第 23 格是 1（[ADR 0265](0265-fail-fast.md)）。
- `XState`（共享数据页里系统开了哪些扩展寄存器状态，0x3d8 起）：Rosetta 现在不给 AVX、XSAVE，用不到；以后有了，Wine 的 ntdll 存线程上下文要看它。
- 共享数据页里别的格（系统版本号、处理器个数这些）还是 0，借来的 kernelbase 多半走系统调用问，碰到再补。

## 后来

- 2026-12-14（[ADR 0265](0265-fail-fast.md) 那次真 Windows 运行）：BMI2（60）、MOVDIR64B（61）Windows 2022 不认识，CPU 有也不报；
  那次 2022 换到一台有 MOVDIR64B 的机器，「和 cpuid 一样不一样」从 1 变成 0。这两道改成只问「没报 CPU 没有的」。
  整卷里第一次有了 `info_` 说明行，跟着机器变，`answers.yml` 比答案时跳过。
