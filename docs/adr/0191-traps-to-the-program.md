# 0191：除以零、断点、坏指令、特权指令，底座也交给程序；整卷第一次经底座跑完

- 状态：已采用
- 日期：2026-12-13
- 关联：ADR 0189（访问违例交给程序，这次走同一条路）、0175（保护页）、0130（记分牌两栏）、0187（标准答案机）

## 背景
整卷经底座停在异常那组的 `exception/divide_by_zero`：程序除以零，macOS 给 SIGFPE，底座没接这个信号，进程以 SIGFPE 结束。
后面的断点（int3）、坏指令（ud2）、特权指令（hlt）也一样，底座只接了 SIGSEGV、SIGBUS（ADR 0189）。

真 Windows 上这些都交给程序：调试用的断点、用 ud2 当「这里不该走到」的编译器、靠捕获除以零的老程序都要它。

## 先量
1. **Rosetta 给什么信号**：写了一个 x86_64 的 Mac 小程序（`tools/rosetta-traps/traps.c`），逐个执行这几种指令，记下信号、si_code、陷阱号、错误码、rip 在哪：

   | 指令 | 信号 | 陷阱号（Intel 手册卷 3 的向量号） | rip |
   |---|---|---|---|
   | `div` 除以 0 | SIGFPE（FPE_INTDIV） | 0 | 指着这一句 |
   | `idiv` 商放不下（−2³¹ ÷ −1） | SIGFPE（FPE_INTDIV），和上面一模一样 | 0 | 指着这一句 |
   | `int3` | SIGTRAP | 3 | **已经越过它**（多 1） |
   | `int $3`（CD 03） | SIGTRAP | 3 | 多 2 |
   | `ud2` | SIGILL | 6 | 指着这一句 |
   | `hlt`、`cli`、`sti`、`in`、`out`、`ins`、`rdmsr`、`wrmsr`、`invd`、`wbinvd`、`invlpg`、`lgdt` | SIGSEGV，错误码 0 | 13 | 指着这一句 |
   | 读写控制寄存器、调试寄存器，`clts` | **SIGILL**（真 CPU 上是 #GP） | 6 | 指着这一句 |
   | 读不规范的地址 | SIGSEGV，错误码 4 | 14 | 指着这一句 |

2. **真 Windows 怎么答**：标准答案里已经有 4 道：除以零 C0000094、断点 80000003、坏指令 C000001D、特权指令（hlt）C0000096。
   - 断点带 1 个参数 0，别的都不带参数；
   - 出错的地址和上下文里的指令指针都指着出错的那句，断点也是。
   Rosetta 报的和真 CPU 有两处不一样，所以新加了 3 道（第三十二批，运行 49143280585，两台、64 位和 32 位答得一样）：
   - `exception/divide_overflow`：商放不下，Windows 答 **C0000095**（整数溢出），不是除以零；
   - `exception/privileged_control_register`、`privileged_msr`：都是 **C0000096**。

## 决定
1. 底座在 x86_64 上再接 SIGFPE、SIGILL、SIGTRAP，和 SIGSEGV、SIGBUS 用同一个信号处理函数，交给程序走 ADR 0189 那条路（`deliver_exception`）：

   | 信号 | 条件 | 交给程序 |
   |---|---|---|
   | SIGFPE | si_code 是 FPE_INTDIV | C0000094，不带参数 |
   | SIGILL | 是特权指令 | C0000096，不带参数 |
   | SIGILL | 别的 | C000001D，不带参数 |
   | SIGTRAP | 陷阱号 3 | 80000003，1 个参数 0；rip 先退 1，指回 int3 |
   | SIGSEGV | 陷阱号 13、错误码 0、是特权指令 | C0000096，不带参数 |

   这张对应表和 Wine 的 `dlls/ntdll/unix/signal_x86_64.c` 一样（LGPL，只看了对应关系，没抄代码）。
   不同的一处：Rosetta 把读写控制寄存器报成坏指令，所以 SIGILL 也要看是不是特权指令（Wine 不看，会答 C000001D）。
2. **哪些算特权指令**（`base_nt::exception::privileged`）：照 Intel 手册卷 3「Privileged Instructions」，加上看 IOPL 的
   IN、OUT、INS、OUTS、CLI、STI（程序的 IOPL 是 0）。
   - 先跳过前缀，最多 14 个；
   - 0F 01 那一族要看 ModRM：xgetbv、rdtscp 这些不算。
   - 有单元测试：24 种算，11 种不算（含 15 个前缀还没有操作码的）。
3. 交不了的（不是程序的代码、栈上放不下）照旧交给先来的处理函数。没有先来的就恢复默认、照常崩溃，终端里说一句在哪条指令出的什么错。
   断点停下时 rip 已经越过 int3，返回后不会再停，所以自己再发一次 SIGTRAP，照默认结束。
4. 浮点异常（程序自己打开了 MXCSR 的异常位才有）、单步（陷阱号 1）这一轮不接：没有答案，照旧崩溃。

## 数字
- 新测试 `through_a_patched_ntdll_the_program_gets_its_traps`（`base/crates/host/tests/run_exe.rs`）：
  - 改之前：程序在第一句除以零就被 SIGFPE 结束，什么都没打出来；
  - 改之后：6 种全对（除以零、断点、ud2、hlt、读 cr0、rdmsr）。
  - 两个变异都抓住了：断点不退 1（地址差 1），SIGILL 不查特权（读 cr0 答成 C000001D）。
- 整卷经底座（用带改动的 ntdll.dll）：
  - **第一次一直跑到最后一行 `END ok`，退出码 0**：以前停在第 1214 行，现在答了 1230 行；
  - 对上 1199 → **1207 道**（共 1325 道）；
  - 异常那组（加上新的 3 道共 29 道）对上 14 道：新加的 3 道里，商放不下那道还答错（答成 C0000094，ADR 0192 修了）；
  - 按调用算还是 27 / 41。
- 照 ADR 0130，整卷跑完了，记分牌的「整卷」那一栏从 0 / 41 改成 **27 / 41**、**1207 / 1325**。
  - 前提照旧：要带了 `base/wine-patches` 两处改动的 ntdll.dll。
- 第 ② 关（ADR 0119）还**没过**：它要比两样，「Wine 自己的 ntdll、kernel32 测试」和「真 Windows 的标准答案」。
  - 标准答案这一半：同一份题（`probe-x86_64.exe`，1325 道）在 k7（现在默认的 Wine）上跑，答到第 161 行就崩了：
    `NtAllocateVirtualMemory/reserve_shared_page`（保留共享数据页那一块）之后 Wine 报栈溢出，退出码 1。
    对上 133 道，按调用算 1 / 41。底座 1207 道。k7 是在一道题上崩的，不是答不对，所以这个差距不能直接当「底座比 Wine 强」。
  - Wine 自己的测试那一半还没在底座上跑过。

## 还没做
- **商放不下**（C0000095）：Rosetta 给的信号、陷阱号和除以零一样，要分开只能解码那条 `div`/`idiv`，取出除数看是不是 0。
  - 除数在寄存器里：从信号现场直接取；
  - 在内存里：要算有效地址（ModRM、SIB、位移、相对 rip），再按底座读程序内存的办法读，读不到就当除以零。
  - 这是下一轮的第一件事。
- 异常组还对不上的：
  - `RaiseException` 交来的标志该是 0x80（2 道）；
  - 「接着处理」的那类处理函数没被叫到（`handler_order` 答 BA，该是 BAC）；
  - `SetThreadStackGuarantee`（1 道）；
  - 要开子进程的 3 道和栈溢出 8 道。
- 浮点异常、单步。

## 怎么复现
```
clang -arch x86_64 -O1 -o traps tools/rosetta-traps/traps.c && ./traps   # 看 Rosetta 给的信号
CARGO_TARGET_DIR=… KEAINIE_BASE_NTDLL=… KEAINIE_BASE_PATCHED_NTDLL=<带改动的 ntdll.dll> \
  cargo test -p base-host --target x86_64-apple-darwin --test run_exe -- --include-ignored traps
KEAINIE_BASE_VERBOSE=1 keainie-base --ntdll-start <带改动的 ntdll.dll> probe-x86_64.exe > 整卷.raw   # 再 tr -d '\r'、compare.awk
```
