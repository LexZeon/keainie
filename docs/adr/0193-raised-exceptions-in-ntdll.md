# 0193：程序自己抛的异常照真 Windows 带标志 0x80、叫「继续」处理函数：改的是借来的 ntdll.dll，不是底座

- 状态：已采用（Wine 那边的改动是草稿，和 `base/wine-patches/0001` 一起等着挪进 `patches/wine/`）
- 日期：2026-12-13
- 关联：ADR 0164、0166（`base/wine-patches/0001`）、ADR 0146（异常那组题）、ADR 0192

## 背景
异常那组剩下的 3 道错题，都是程序自己抛的异常：
- `exception/raise`、`raise_other_flag`：真 Windows 64 位交给处理函数的标志是 0x80，底座这边是 0；
- `handler_order`：真 Windows 答 BAC，底座这边答 BA。也就是有处理函数说「接着执行」以后，「继续」那一类处理函数
  （`AddVectoredContinueHandler`）没被叫到。

手册原先以为要在底座里加：`RtlRaiseException` 调 `NtRaiseException` 进底座，底座再交回去。
读了借来的 Wine ntdll.dll（LGPL，只看内部怎么走）才知道不是这样：
- Wine 的 `RtlRaiseException` 在程序这一侧直接调 `dispatch_exception`，只在有调试器时才进 `NtRaiseException`；
- `dispatch_exception` 也从不叫「继续」的处理函数，那张表只有加和删。

所以这几道底座碰不到，要改的是 ntdll.dll。默认的 Keainie Wine 也有同样的问题。

## 先问真 Windows（第三十三批，3 道）
文档「EXCEPTION_RECORD」只写了 EXCEPTION_NONCONTINUABLE 一种标志，0x80 是实测的。加在哪、留不留程序给的标志，先出题问：
- `exception/rtl_raise`：直接叫 `RtlRaiseException`（文档「RtlRaiseException function」），标志给 0。
  - 64 位答 80：是它加的，不是 `RaiseException`；
  - 32 位答 0。
- `exception/rtl_raise_other_flag`：给 0x10。
  - 64 位答 90：程序给的标志原样留着、再加 0x80；
  - 32 位答 10。
  - `RaiseException` 只留 EXCEPTION_NONCONTINUABLE，所以 `raise_other_flag` 是 80。
- `exception/continue_handler_stops`：两个「继续」处理函数，排在前面的说接着执行，答 AC：后面那个不再问，和处理异常的那张表一样。

两台服务器、64 位和 32 位都问了（运行 49145402745），旧题的答案一道都没变，题共 1328 道。

## 决定
`base/wine-patches/0002-ntdll-raised-exceptions-like-windows.patch`，打在 `0001` 后面：
1. x86_64 的 `RtlRaiseException` 在记录的标志上或上 0x80（EXCEPTION_SOFTWARE_ORIGINATE）。i386 不动。
2. `dispatch_exception` 里，处理异常的那张表有人说接着执行以后，先照同样的走法问「继续」那张表，再接着执行。
   - 32 位答的也是 BAC、AC，所以这一处两种都改。
   - SEH 处理函数说接着执行以后叫不叫，没题，不改。

查过 Wine 自己的代码：除了测试，没有地方拿标志做等值比较，多一个 0x80 不会改别的路。
Wine 自己的测试对这个标志写的是「0 或 0x80 都行」，对「继续」处理函数只测了加和删。

## 数字
- 整卷经底座：对上 1208 / 1325 → **1214 / 1328**。
  - 新的 3 道用旧 ntdll 全答错，用新 ntdll 全对；
  - 异常那组 32 道里对上 15 → 21 道；
  - 按调用算还是 27 / 41（异常那组还有别的错题）。
- 用新 ntdll 跑底座的 `run_exe` 测试，9 个全过。
- 补丁对原版 CrossOver 26.3.0 源码能打上，在开发目录里也能退回去。
- ntdll.dll 本机重编 4 秒（`scripts/wine-dev.sh build <开发目录> ntdll`）。

整卷用的 ntdll.dll 现在是：Keainie 的 Wine，加 `base/wine-patches/0001`（两处），再加 `0002`（两处）。
这次多对上的 6 道是改 Wine 的 ntdll 改出来的，不是底座答出来的。所以照顾问的建议，记分牌「整卷里对的题」从这一条起分两栏：
- 「只换底座」：ntdll.dll 只带 `0001`，1208 / 1328；
- 「再加改答案的 Wine 补丁」：1214 / 1328。

`0001` 是 Wine 的 ntdll 在底座上跑起来必需的，在 Wine 本身上什么都不改，所以算底座的账。

## 还没做
- 默认运行时还没带这两处：要等中文候选窗口那组（`patches/wine/` 里没提交的改动）提交以后，`0001`、`0002` 一起挪进 `patches/wine/`，下一版运行时才有。
- 异常那组还对不上：
  - `SetThreadStackGuarantee` 设了以后再问（`stack_guarantee_after_set`）；
  - 要开子进程的 2 道。
