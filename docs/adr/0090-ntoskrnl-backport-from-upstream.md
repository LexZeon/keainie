# 0090：B87 第一步，从上游 Wine 移植 23 个内核接口（补丁 0007）

- 状态：已采纳（自主决定；B87 第一步）
- 日期：2026-12-11
- 关联：ADR 0085（边界第三条：先用上游）、0087（分步做法）、0089（本机重编）

## 查到的
- Keainie 用的 CrossOver 26.3.0 基于 Wine 11.0。上游 Wine 现在是 12.0-rc2。
- HoYoKProtect.sys 导入的函数里，CrossOver 只有桩的 29 个中，有 9 个上游已经实现：IoThreadToProcess、PsGetProcessPeb、
  PsGetProcessImageFileName、PsGetThreadProcess、KeCapturePersistentThreadState（如实返回失败的桩）、MmGetVirtualForPhysical、
  MmGetPhysicalMemoryRanges、PsReferencePrimaryToken、PsDereferencePrimaryToken。
- 这些属于上游 2026 年 7～11 月的一组内核接口提交（作者 Etaash Mathamsetty、Nello De Gregoris、Michel Weinachter、
  Alistair Leslie-Hughes、Piotr Caban、Alex Henrie），面向所有驱动，不针对哪个程序。
- 驱动导入、Wine 却完全没有的 7 个函数（ADR 0087），上游现在也没有。

## 决定
1. 把这组提交里 23 个 ntoskrnl 的实现和桩原样移植成补丁 0007（只有行号偏移），补丁开头逐条写明上游提交号、作者、日期和标题，许可 LGPL。
   测试部分不带：Keainie 的构建关掉了测试。
2. 不带上游的 MmGetVirtualForPhysical 半桩：它把物理地址当成虚拟地址直接返回，不是真实的结果，碰到 ADR 0085 的第一条边界。
3. 那 7 个上游也没有的函数，先不写。Wine 遇到驱动导入了却没有实现的函数，加载时照样放行，调用时才报「未实现」。
   所以它们不会挡住驱动加载，按顾问的办法，等第二步看到驱动真的调用了，再照公开文档实现。
4. 随 k6 发布（B72），和补丁 0003 的新版一起。

## 验证（本机，`scripts/wine-dev.sh`，k5 加新编的 ntoskrnl）
- 23 个函数都导出成实现；64 位、32 位都编译通过，没有警告。补丁能直接打到原版 CrossOver 源码上。新加的头文件声明不和别的模块冲突（全源码搜过）。
- 在 ntoskrnl 里临时加一行启动日志，确认两个驱动宿主进程（winedevice.exe）都加载了新编的版本（验证完已删掉）。
- 冒烟：换上新的 ntoskrnl 后，手柄（winebus 跑在驱动宿主里）照常被认出来，XInput 槽 0 有，日志里没有新的错误。
- 上游自带的驱动测试（tests/driver.c）这次没跑：构建关掉了测试，单独搭要另起一项（BACKLOG B89）。上游的 CI 跑过这些测试。

## 第二步怎么观察（顾问同日答复）
顾问同意在测试环境里用 `sc` 单独加载 HoYoKProtect.sys 来观察它调了哪些接口，条件：
1. 理由：这是在 Wine 自己这边看驱动调了哪些接口，属于黑盒；用户手里是正版。比起反复点 Start Game，单独加载不连游戏服务器、不碰用户账号，账号风险更小。
2. 用单独的测试环境，不用用户的 Steam 环境。驱动文件在原位用或者复制一份到测试环境；不改驱动文件、不打补丁。
3. 函数表的桩照 ADR 0087：记下序号，返回失败；不返回成功，不伪造结果。
4. 驱动文件和它的任何片段都不进仓库，日志不上传；ADR 和提交里只写接口名、调用次数和顺序，不写驱动内部的细节。
5. 这只是开发时的迭代手段。最后能不能用，以正常流程为准：用户点 Start Game。
顾问会告诉用户；用户反对就以用户的意思为准，停用这个办法。

## 补充（2026-12-12，ADR 0114）
上游的驱动测试跑过了：驱动部分 1035 项里失败 2 项，都是 PsReferencePrimaryToken。漏了上游在 wineserver 里的前置提交 44ae0543，补成补丁 0010，随 k7 发布。
