# ADR 0199：底座答得出内存用量和时钟调整（查进程第 3 类、查系统第 2 类和第 28 类）

- 状态：已采用
- 日期：2026-12-13

## 背景
- 整卷里 `NtQuerySystemInformation/basic_layout` 一直没对上：底座的答案是 `physical_pages=0,10,14,24,34 tick=0,10,14,24,34`。
  这道题拿 `GlobalMemoryStatusEx`、`GetSystemTimeAdjustment` 看到的数去找格子，这两个函数在底座上失败了，数是 0，就到处都对得上。
- Wine 的 kernelbase（读 LGPL 源码，只看内部接口）：
  - `GlobalMemoryStatusEx` 问三样：系统第 0 类、**系统第 2 类**（性能信息）、**进程第 3 类**（内存计数），一样失败就整个失败；
  - `GetSystemTimeAdjustment` 问**系统第 28 类**（时钟调整）。
- 底座这三类都答 C0000003。程序查可用内存、自己的内存用量（很多游戏启动时查）也就都失败。

## 第三十七批题（`q_info.h`，进程 8 道、系统 10 道；题共 1382 道）
数和机器有关，只问长度、写没写、几个数的关系。跑了三轮：
- 第一轮问出时钟调整的「调整量和间隔一样不一样」「关没关」看机器：GitHub 的机器在同步时间，调整量和间隔不一样、没关。
  这两项改成只问「关没关是不是 0 或 1」。
- 第二轮问出性能信息给少了也答成功；补了 `performance_lengths`，看最少要多少。
- 第三轮再问 0x137，把边界钉死。

两台机器（Server 2022、2025）64 位、32 位的答案：

| 题 | 答案 |
|---|---|
| 进程第 3 类 | 64 位只认 0x58、0x60 两种长度（32 位 0x2c、0x30）。实际多大写给的长度；别的长度答 C0000004，**不写**实际多大。只有查询（受限的也行）权限就能查，只有结束权限答 C0000022 |
| 系统第 2 类 | 整个结构 2022 是 0x158、2025 是 0x178。给 0 答 C0000004、写整个多大；给少了但不少于 0x138 答成功、只写给的那么多、实际多大写给的长度；0x137 及以下答 C0000004；给多了只写整个结构 |
| 系统第 28 类 | 长度要正好是 12，不对答 C0000004、写 12。间隔和第 0 类第 4 个字节一样，最后 3 个字节不写 |

## 决定
- **进程第 3 类**：格子的次序照文档「PROCESS_MEMORY_COUNTERS structure」去掉开头的 cb（和 Wine 的 `VM_COUNTERS` 一样），
  长的那种照文档「PROCESS_MEMORY_COUNTERS_EX」再加 PrivateUsage。
  - 虚拟大小：底座记的、程序占下的地址（新加 `Space::reserved`）；峰值在每次查时记最大的。
  - 工作集和它的峰值：Mac 的 `task_info`（MACH_TASK_BASIC_INFO 的 resident_size、resident_size_max）。
  - 缺页次数：`getrusage`。
  - 提交的私有内存（PagefileUsage、PrivateUsage）：Mac 不单独记，用工作集；内存池填 0。
- **系统第 2 类**：照 2025 的大小（0x178），最少 0x138。
  - 格子的位置照 Wine 的 `include/winternl.h`：0x2c 可用页数、0x30 已提交、0x34 提交上限、0x38 提交的峰值；别的填 0。
  - 可用的：`host_statistics64` 的空着的、不活跃的、预读的页。
  - 已提交：物理内存减去可用的，加上交换文件用掉的（`sysctl` 的 vm.swapusage）；上限：物理内存加交换文件。
  - **Rosetta 里的坑**：`vm_page_size` 说一页 4 KB，`host_statistics64` 数的却是内核的页（16 KB）。要用 `host_page_size`，
    不然可用内存少算成四分之一。单元测试在两个架构上都核对「各种页加起来差不多是整个物理内存」。
- **系统第 28 类**：调整量和间隔都是 15.625 毫秒（和第 0 类的一样），关了（TRUE）。
  文档「GetSystemTimeAdjustment」：TRUE 是系统自己管时间。Mac 自己同步时间，程序调不了。
- 取数字只用苹果公开的接口（mach 的头文件、man 页），放在 `base-host` 的新模块 `usage.rs`；格子怎么摆放在 `base_nt::info`，有单元测试。

## 结果
- 整卷：
  - 只换底座 1316 / 1364 → 1335 / 1382，再加 Wine 补丁 1322 / 1364 → 1341 / 1382；
  - 按调用 36 / 42 → 37 / 42（`NtQuerySystemInformation` 全对）。
  - 新的 18 道 64 位全对，`basic_layout` 也对上了。
- 变异测试 5 处都抓到了：Rosetta 里用 4 KB 算页、关没关写 4 个字节、工作集和峰值对调、截断时跨边的格子写满、缺页次数写 8 个字节。
- 单题：`info` 那几组照样全对。

## 后果
- `GlobalMemoryStatusEx`、`GetSystemTimeAdjustment`、`GetProcessMemoryInfo` 这类在底座上能用了。
- 提交的私有内存还是拿工作集顶的。要准得等底座自己记提交了多少（`NtAllocateVirtualMemory` 的 MEM_COMMIT）。
- 32 位程序的长度（0x2c、0x30）已经问到了，底座还不跑 32 位程序，没做。

## 后来（2026-12-13）
- Codex 审这个提交（桥上 T-207）找到：「还能用的」把预读页算了两次。SDK 的 `mach/vm_statistics.h` 注释写明 speculative 已经算在
  free_count 里（`vm_stat` 也这样分）。改成 free + inactive，单元测试 `speculative_pages_are_already_free`（100 页空着、其中 25 页预读、
  50 页不活跃、16 KB 页 → 600 个 4 KB 页，原来答 700），总页数的自检也去掉重复的预读页。
  这台机器当时有 2721 页预读，原来多报约 42 MB；整卷的题只问「已用不超过上限」，分数不变。
- 顾问和 Codex 都提醒的「取不到物理内存时」（已用比上限大、减成负的）在 ADR 0200 的提交里改了：算术不回绕，上限至少 1。
