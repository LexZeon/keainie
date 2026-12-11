# 0087：B87 调查结果，补 Wine 内核接口分两步做，不用社区里「让它通过」的桩

- 状态：已采纳（自主决定；B87 第一步）
- 日期：2026-12-11
- 关联：ADR 0085（实测和边界）、docs/LEGAL.md、docs/reverse-engineering-policy.md、BACKLOG B72（k6 运行时）

## 用户决定
用户看过封号风险的说明后回复「按照通用原则做」（2026-12-11）：可以往下做，但只在 ADR 0085 的边界里做。

## 查到的事实（只读数据，没有反汇编、没有调试）
1. HoYoKProtect.sys 的 PE 导入表（`objdump -p` 读出来的函数名）：ntoskrnl.exe 179 个、HAL.DLL 1 个
   （KeStallExecutionProcessor）、WDFLDR.SYS 4 个（WdfVersionBind、WdfVersionBindClass、WdfVersionUnbind、WdfVersionUnbindClass）。
   它是 KMDF 驱动：启动时先向 WDFLDR 要框架的函数表。
2. 和 Keainie 现在用的 Wine 源码（CrossOver 26.3.0）对比：
   - Wine 完全没有的 7 个：ExEnterCriticalRegionAndAcquireResourceShared、ExEnterCriticalRegionAndAcquireResourceExclusive、
     ExReleaseResourceAndLeaveCriticalRegion、KeQueryPrcbAddress、IoUnregisterPlugPlayNotificationEx、
     KeAcquireQueuedSpinLock、KeReleaseQueuedSpinLock。
   - 只有 stub 的 29 个（导出了，但一调就打 FIXME 返回失败或不做事），例如 rundown protection 四个、
     PsGetProcessImageFileName、PsGetThreadProcess、PsIsThreadTerminating、MmGetPhysicalMemoryRanges、
     KeCapturePersistentThreadState、SeQueryInformationToken、HAL 的 KeStallExecutionProcessor。
   - Wine 没有 wdfldr.sys。缺一个导入的 DLL 时整个驱动映像加载失败，和游戏报的 1114（ERROR_DLL_INIT_FAILED）对得上；
     Proton 的 issue #9883 里 Proton Experimental 用户报的也是 WDFLDR.SYS 找不到、随后 1114。
3. 上游 Wine（wine-mirror master，2026-12-11）和 Valve 的 Proton Wine（experimental_11.0 2026-12-02、bleeding-edge 2026-12-11）：
   都没有 wdfldr.sys，上面 7 个函数也都没有。所以 Valve 官方的 Proton 现在也加载不了这个驱动。
4. 社区里的两份实现（都是 LGPL 2.1+，Wine 的写法）：
   - Etaash Mathamsetty 写的 wdfldr.sys 桩（2025，见于 wine-staging 的改版仓库）：WdfVersionBind、WdfVersionUnbind
     什么都不做，直接返回成功。用户报告（GE-Proton 11-12 带的就是这种）：驱动往下走了，但游戏还是退出。
   - DW-Proton 的 macOS 移植仓库里 bluechxin 写的版本（2026）：WdfVersionBind 交出一张全是空指针的函数表，
     只把第 201 项填成什么都不做的函数（注释写的是 WdfDriverMiniportUnload）。Linux 用户报告 DW-Proton 能玩绝区零。
5. 有人报告 DW-Proton 能玩，说明不只是米哈游给 Steam Deck 单独放行；但具体靠的是哪些改动，我们没法确认，DW-Proton 的仓库页打不开。

## 决定
1. 不用上面两份社区实现。前一份「直接返回成功」，后一份「空表只填驱动正好会调的那一项」，都是为了让这个驱动通过而写的，
   不是框架的实现；驱动一旦调到别的项就跳到空地址。这正是 ADR 0085 说的「伪造返回值、只为通过」，不做。
   它们的作者和许可记在这里，以后如果只借用其中的结构体定义（接口事实），照 LGPL 署名。
2. 分两步做，每一步都是通用的、能提交给上游 Wine 的实现，做完各出一个运行时（k6 起，B72），按正常流程重测一次，报错就停：
   - 第一步，ntoskrnl：补上面 7 个缺的函数，以及 29 个 stub 里在 learn.microsoft.com 有公开文档的那些
     （rundown protection、ExEnterCriticalRegion… 这类语义清楚的同步原语优先）。没有公开文档的（例如 KeQueryPrcbAddress、
     PsGetProcessImageFileName 如果查下来确实没有）只加「记日志、返回失败」的桩，不猜行为。这些对别的驱动（手柄、虚拟设备、
     其他反作弊）也有用，不是为 HoYoKProtect 做的。
   - 第二步，wdfldr.sys（顾问的建议）：WdfVersionBind 交出一张完整的函数表，每一项都是「记下自己的序号、返回失败」的桩，
     NTSTATUS 类的返回 STATUS_NOT_IMPLEMENTED，返回指针、句柄的返回空。跑一次就知道驱动按什么顺序调了哪些。
     这是在 Wine 这边记录调用，属于黑盒观察。然后只实现真正被调到的那些，每个都照 learn.microsoft.com 的公开文档写。
3. 第五条边界（顾问提出，补进 ADR 0085）：不读、不参考微软在 GitHub 上用 MIT 许可公开的 WDF 源码
   （Windows-Driver-Frameworks），也不参考从它衍生出来的代码（例如 ReactOS 的 WDF）。仓库里不放微软的文件，
   代码要能提交到上游 Wine，而 Wine 对「看过微软源码的人写的实现」一向很谨慎。以后真要用，先查清 Wine 上游的态度，再由用户决定。
   这次用 GitHub 代码搜索时结果列表里出现过这些仓库的文件路径，没有打开。
4. 还没解决的问题：KMDF 函数表每一项的序号对应哪个函数，learn.microsoft.com 的文档里没有列；mingw-w64 和 Wine 都没有 KMDF 头文件，
   而上面第 3 条排除了微软的源码。第二步先只记序号；序号怎么对上函数名，到时候再定一条 ADR（候选：只用公开文档能确认的、
   或者请顾问和用户决定）。
   顾问的答复（同日）：
   - 不能用：WDK 的 wdffuncenum.h；微软的 MIT WDF 源码；ReactOS 的 WDF（同一来源）；用微软公开的符号文件（PDB）去解析 Wdf01000.sys 的函数表（分析微软的二进制文件，也不做）。
   - 能用：记录桩同时记下每次调用的前几个参数和返回地址，对照 learn.microsoft.com 公开的函数签名认。例如 DriverEntry 里第一个调用的前两个参数
     正好是 DriverEntry 收到的 DriverObject、RegistryPath，基本就是 WdfDriverCreate。这是观察 Wine 这边收到的调用，属于黑盒推断。
   - 只给实际被调到的项起名，名字和依据写进注释和 ADR；没调到的不起名、不猜。靠参数认不出来的，停下写进 docs/stuck，
     由用户决定要不要去问 Wine 上游能接受什么来源（要用户本人用自己的话问）。
   - 第二步拿到调用清单后，先逐项评估「能不能照原意实现」（顾问复核），再决定往下做不做。反作弊常用的 ObRegisterCallbacks、
     PsSetCreateProcessNotifyRoutine 这类功能，驱动跑在用户态的 winedevice.exe 里，很多没法照原意实现；只能「返回成功、实际什么都不做」的，
     就碰到了第一条边界，停下，对用户直说「做不到，绝区零现在玩不了」。
5. 目标按通用原则定（用户 2026-12-11 又提醒「记得通用原则」）：要做的是「Wine 能加载 KMDF 驱动、内核接口按文档补全」这一类能力，
   受益的是所有带 KMDF 驱动的程序（手柄、虚拟设备、硬件工具等），绝区零只是测试用例。排期时通用的诊断、检测类改进（B85、B88）排在前面，
   第一步的 ntoskrnl 补丁和 B85 的补丁 0003 改动放进同一个 k6 运行时一起构建。
6. 封号风险照旧由用户担。驱动能加载以后，第一次登录前再提醒用户一次。

## 后果
- 工作量大、没有把握：第一步大约 1～2 轮加一次运行时构建，第二步要看驱动实际调用多少项。
  BACKLOG 的 B87 比值按 3 / 5 如实写。
- 就算驱动加载成功，后面还可能卡在 Wine 的用户态驱动模型做不到的事情上（例如读物理内存的 MmGetPhysicalMemoryRanges）。
  到那一步照样停下记录，不做骗过检查的改动。
