# 0093：B87 第二步：驱动宿主里返回真实的内核模块列表（补丁 0008）；驱动过了版本检查，停在缺一项服务配置，单独加载观察到头

- 状态：已采纳（自主决定；B87 第二步；顾问复核了做法，提了五个条件）
- 日期：2026-12-11
- 关联：ADR 0085（边界）、0090（观察办法）、0092（第一次观察：查完模块列表后报版本检查失败）；上游 bug 50208

## 背景
ADR 0092 看到驱动在查内核模块列表（ZwQuerySystemInformation 的 SystemModuleInformation）之后自己报版本检查失败。
Wine 对这一类（和 SystemModuleInformationEx）一直返回固定的三个假模块：ntoskrnl.exe、hal.dll、mountmgr.sys，
基址编成 0x10000000 起、每个 0x200000，和真正加载的模块对不上，调用的驱动自己也不在列表里。上游 Wine、wine-staging、Proton 11 都还是这样。
上游 bug 50208（驱动需要正确的 ImageBaseAddress、ImageSize）没有修；MR 4832 改成写死 Windows 的数值，被维护者以「没有意义」关掉。没找到现成的真实列表实现。

## 顾问的五个条件（照做）
1. 只列真正加载的模块，用真实的基址、大小和路径：Wine 实际的 Windows 路径、真实的用户态地址，不编 0xFFFFF8… 这类内核地址。
2. 不把 Wine 自己的驱动过滤掉（那等于藏 Wine）。
3. 通用：放在 ntdll 或 ntoskrnl，对谁都一样。有多个 winedevice 进程时，报调用者所在进程实际加载的模块，写进 ADR。
   加一个不依赖反作弊的测试（探针驱动核对 ntoskrnl 基址）。
4. 先查上游（bugzilla、GitLab）。
5. 如果驱动接着检查 ntoskrnl 的签名、文件版本、微软代码，或者要求特定的 Windows 版本，就不往下做。Windows 版本只报用户在 winecfg 里设的。

## 决定
1. **补丁 0008**（`patches/wine/0008-ntoskrnl-real-kernel-module-list.patch`，LGPL）：ntoskrnl.exe 导出的 NtQuerySystemInformation、
   ZwQuerySystemInformation 对这两类自己回答，其他类照旧交给 ntdll。用户态程序调 ntdll 的不变。
   - 内容来自本进程的加载器列表（PEB 的 InLoadOrderModuleList，持加载器锁）：先 ntoskrnl.exe，再 HAL（加载了的话），
     然后是其他所有子系统为 native 的映像（驱动，包括 Wine 自己的驱动），按加载顺序。
   - 每项填真实的基址（MappedBase = ImageBase = DllBase）、SizeOfImage、完整 Windows 路径（例如 `C:\windows\system32\ntoskrnl.exe`）、
     加载序号；Ex 类再从映像头取校验和、时间戳、首选基址。缓冲区不够时返回 STATUS_INFO_LENGTH_MISMATCH 和所需长度。
   - **每个 winedevice 进程各报各的**：驱动看到的是它所在进程实际加载的内核模块。这和 Windows 不同（Windows 只有一个内核），
     但它是真的；把别的进程的模块拼进来，基址在本进程里不能读，反而是假信息。
   - 打在 0007 之后；在原始 CrossOver 26.3.0 源码上打 0007、0008，结果和开发树逐字节一致。
2. **探针驱动** `tools/kmodlist-probe/`（LGPL，开发工具，不随运行时发布）：像真驱动一样只导入 ntoskrnl.exe，
   对两类各查一次，核对 16 项：长度不够时先报长度、长度正确或有结束标记、第一项是 ntoskrnl 且基址就是 IoCreateDevice 所在映像、
   HAL 在第二项、每项大小和映像头的 SizeOfImage 一致、自己在列表里且和 DriverStart/DriverSize 对得上、除 ntoskrnl 和 HAL 外只有 native 映像。
3. **单独加载这条路到头了**（见下），不在这条路上再往下做。

## 测量（探针驱动，测试环境 b87probe，k5 运行时）
| | 16 项里失败 | 看到的列表 |
|---|---|---|
| 原来（ntdll 的假列表） | 8 | 三个编出来的模块，基址 0x10000000 起，大小对不上，探针自己不在里面 |
| 补丁 0008 | 0 | ntoskrnl.exe（真实基址、大小 0x158000、`C:\windows\system32\ntoskrnl.exe`），然后是探针自己 |


## 第三次观察（照 ADR 0090 的条件；只记接口名、次数、顺序）
- 模块列表这次是 ntoskrnl.exe、HAL.DLL、HoYoKProtect.sys、WDFLDR.SYS 四项。
- 驱动**没有再报版本检查失败**（0xC0000355 没有了），接着：RtlInitAnsiString、RtlAnsiStringToUnicodeString，
  MmIsAddressValid（ntoskrnl 的基址），IoAllocateMdl、MmProbeAndLockPages、MmUnlockPages、IoFreeMdl（同一块），PsGetVersion，
  然后 KeInitializeMutex 2 次，KeWaitForSingleObject、KeReleaseMutex 各 94 次，ExAllocatePoolWithTag、ExFreePoolWithTag 各 65 次（整次加载合计）。
- 再往后读自己服务键下的值：ZwQueryValueKey 8 次，全部返回 0xC0000034（值不存在）；写了几次状态值，WdfVersionUnbind，
  DriverEntry 返回 **0xC000014D（STATUS_REGISTRY_IO_FAILED）**。框架函数还是一次都没调。
- 它读了 ntoskrnl 映像开头的一块内存（MDL 锁页），读了什么黑盒看不到；读完以后没有因此失败。
  按条件 5，这里没有看到它要求特定 Windows 版本；如果以后看到它因为 ntoskrnl 映像或版本失败，就停。

## 判断
- 真实的模块列表让驱动过了它自己的版本检查。这一步是照原意实现，对所有查模块列表的驱动和工具都有用，原来写「准备整理后提交上游（bug 50208）」，
  2026-12-12 更正：Wine 不收 LLM 生成的代码（见 docs/reverse-engineering-policy.md 的「成果怎么交出去」），这个补丁不提交；
  要不要把发现报到 bug 50208，由用户本人决定，用自己的话写。
- 现在卡在一项**服务配置**：驱动要从自己的服务键里读几项值，正常流程里这些值应当是游戏的启动程序在创建服务时写进去的；
  我们用 sc 单独建的服务没有。**不编这些值**（编了就是伪造，也违反 ADR 0085 的边界）。所以单独加载观察到头了。
- 下一步只能走正常流程：在测试用的运行时里带上 0007、0008 和观察模块，由用户在游戏启动器里点「开始游戏」，让启动程序自己建服务、写配置。
  这要用户本人操作（登录和账号风险是用户的，开始前要再提醒封号风险）。准备好了再写进 NEEDS_YOU.md。
- 如果正常流程里驱动还是在没有新接口调用的情况下失败，就写 docs/stuck，对用户直说「做不到，绝区零现在玩不了」。

## 发布
补丁 0008 进下一次构建的运行时（k7，和 B62 一起）。它只改驱动宿主里的这两类查询，用户态程序不受影响。
