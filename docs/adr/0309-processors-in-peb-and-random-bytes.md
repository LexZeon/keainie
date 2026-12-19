# 0309 Python 在底座上拿不到随机数：PEB 里填处理器个数，第 23 类照 Wine 的约定给随机数

- 状态：已采纳
- 日期：2026-12-18
- 相关：[0308](0308-sumatrapdf-and-python-measured.md)（量出底座上的 Python 一开就退）、[0185](0185-session-directory-and-symbolic-links.md)（PEB 的会话号）

## 背景

ADR 0308 量出 Python 3.14.11 在底座上一开就退：`Fatal Python error: _Py_HashRandomization_Init: failed to get random numbers`。
`python314.dll` 用 `BCryptGenRandom`；借来的 Wine 的 `bcrypt.dll` 经 `advapi32.SystemFunction036` 转到 `cryptbase.dll`，它只引入
`NtQuerySystemInformation`。

## 查到的

- 临时让底座把不认得的类打出来（没提交）：Python 启动时问了第 0x17 类（23，`SystemInterruptInformation`）两次，**给的长度是 0**。
- 看 Wine 的源码当接口线索（`dlls/cryptbase/cryptbase_main.c`、`dlls/ntdll/unix/system.c`）：cryptbase 要
  「24 字节 × PEB 里的处理器个数」那么多，Wine 的 ntdll 对第 23 类填的是随机数（`getrandom`），不是计数器；给少了答 `C0000004`。
- 长度是 0，是因为底座造 PEB 时只填了映像基址、启动参数、会话号，**处理器个数是 0**。

## 问真 Windows（`q_info.h` 的 `q_system_interrupt`，6 道）

PEB 里处理器个数的位置文档「PEB structure」没写，照 Wine 的 `include/winternl.h`（64 位 0xb8、32 位 0x64）当线索，问真 Windows：

- `Peb/processors match=1`：那里就是处理器个数（和 `GetSystemInfo` 的一样）。
- 第 23 类：给的正好是处理器个数 × 24，成功、写满、后面不动；少 1 或给 0 答 `C0000004`、写实际多大、什么都不写；
  **多给 8 也成功**，只写要的那么多；不要实际多大也行。两台（2022、2025）各两遍一样。
- 第一版题用了 `GetSystemInfo`，单题（不连 kernel32）编不过；改用两边都有的 `system_facts`、`process_facts` 再答一遍。
- 第二版整轮检查时 `questions` 测试崩了：单题在底座的测试宿主里跑，宿主给的 PEB 地址是记账用的，不是真内存，读 PEB+0xb8 就出错。
  PEB 那道挪到 `probe.c` 的 `q_peb_processors`，只在整卷问（和启动时的内存那几道一样）；第 23 类那几道留在 `q_info.h`，单题也问。
- `compare.awk` 只认几种开头的题号，`Peb/` 原来不算分；加进去，单算一项（按调用多一项）。

## 决定

- `fill_peb` 多一个处理器个数，填在 0xb8（`PEB_PROCESSORS`），值和 `NtQuerySystemInformation` 第 0 类答的一样（`calls::machine`）。
- `info::system_interrupt_information`：每个处理器 24 字节，**内容照 Wine 的约定是随机数**（Mac 公开的 `arc4random_buf`），
  长度、状态照真 Windows；给大了按要的那么多答。真 Windows 填的是各处理器的计数器，拿它当计数器的程序少见；
  借来的 Wine 的 dll 取随机数离不开它。这是照 Wine 的接口、和真 Windows 不一样的地方，写在代码说明里。
- 测试先写：`peb_says_how_many_processors`、`interrupt_information_is_one_block_per_processor_and_all_random`，先编不过，实现后过；
  故意不填处理器个数、把每份改成 16 字节，两个测试都抓到。

## 结果

- 整卷新对 6 道（底座答得和真 Windows 一字不差），按调用多一项 `Peb/`。
- Python 在底座上跑起来了：打一行对；同一个脚本（循环、JSON、sha256、写读中文名的文件）结果对，0.51 秒（默认运行时 0.55、0.69 秒），
  整个跑完 0.82 秒。底座 Python 1 → **3 档**，底座还剩 96.9% → **95.4%**。
- 启动时还打一句 `Failed to find real location of …python.exe`（Python 找程序真实位置时有个调用底座答得不对），不影响跑，以后查。
- 代码页：底座上 Python 也是 cp1252，和默认运行时一样。

## 后来

提交以后 main 上的真 Windows 答题报「和标准答案比」不过：旧答案一道没变、新题缺 0 道，是次序不对。PEB 那道挪到整卷前面问
（`q_start_memory` 后面），存的标准答案里还在第 23 类那几道旁边；那一步先按原样逐行比。按答出来的次序挪回去（64 位第 595 行、32 位第 593 行）。
以后存新题的答案，照答题日志里 diff 给的行号放，不按自己以为的位置放。
