# 0181：底座让线程睡一会儿（NtDelayExecution，程序里的 Sleep）：单题 30 / 36 → 31 / 37，整卷对上 1026 → 1039 道

- 状态：已采用（x86_64 上经钉死的 k6 ntdll.dll 的入口全对，2026-12-13）
- 日期：2026-12-13
- 关联：ADR 0179（等一个东西触发，超时的算法）、ADR 0180（上一次整卷的状况）

## 背景
程序调 kernel32 的 `Sleep`、`SleepEx`，最后都到 `NtDelayExecution`。
整卷经底座跑的时候已经碰到它，底座答「还没做」。

依据的公开文档：
- 「KeDelayExecutionThread function (wdm.h)」：
  - 参数：能不能被叫醒、睡多久。睡多久以 100 纳秒为单位，负数是从现在起多久，正数是到哪个时刻；
  - 回答：睡够了答 STATUS_SUCCESS，被叫醒答 STATUS_ALERTED、STATUS_USER_APC。
  - `NtDelayExecution` 是它的后两个参数，Wine 的 ntdll 也是这样。
- 「SleepEx function (synchapi.h)」：睡 0 是让出这一次的时间片，没有别的线程要跑就马上回来。
- [MS-ERREF] 2.3.1「NTSTATUS Values」：
  - 0x40000024：STATUS_NO_YIELD_PERFORMED，没让出去；
  - 0x80000002：STATUS_DATATYPE_MISALIGNMENT，没对齐，是警告不是错误码。

## 题（第二十九批，运行 49120340704）
新建两边共用的 `tools/nt-answers/q_delay.h`，13 道。题共 1226 道（32 位 1224 道）。
- 每道都用 `NtQuerySystemTime` 量睡了多久，只看大概：不到要睡的一半、或者超过 2 秒算不对。
- 只问很快就回来的。会一直睡的（NULL、最长的一段）不问：真 Windows 要是一直睡，出题程序就回不来了。

64 位和 32 位、Server 2022 和 2025 答得一字不差：
- 睡 0：40000024。能被叫醒的、BOOLEAN 给 2 的也一样。
- 很短的一段（100 纳秒）、1 毫秒、10 毫秒、早就过了的时刻、10 毫秒以后的时刻：都是 0，睡的长短都对。
- 放睡多久的地方：
  - 地址不是 4 的倍数：80000002，能不能读都不看。地址 1 也是它，不是 C0000005；
  - 是 4 的倍数、不是 8 的倍数：照样睡；
  - 读不了（最高处那一页）：C0000005。

  `NtWaitForSingleObject` 放超时的地方是 1 时答 C0000005（第二十七批），两个调用查的不一样。

## 决定
1. `base_nt::wait::delay` 按上面的先后答：
   1. 先查地址是不是 4 的倍数；
   2. 再读；
   3. 0 是「让一下」（`Delay::Yield`），别的算出睡多久（`Delay::Sleep`）。算法和等的超时共用 `left`，早就过了的时刻睡 0。
2. 底座这一层（`calls.rs`）：
   - 让一下：Mac 上 `yield_now`，答 40000024。底座只有一条 Windows 线程，没有别的要跑；
   - 睡：Mac 上睡那么久，答 0。
3. 能不能被叫醒不看：底座没有谁能来叫醒它。有了别的线程、APC 以后再改。

## 验证
- x86_64 上经钉死的 k6 ntdll.dll 的入口，单题每一组都打「全对」，新加的 `NtDelayExecution` 也是，**单题 30 / 36 → 31 / 37**。
- arm64 预览 16 个测试都过。
- `scripts/check-base.sh`：236 通过、0 失败、28 忽略。
- 故意改坏 8 处都抓住：
  - 不查对齐；
  - 按 8 对齐；
  - 先读再查对齐；
  - 0 也当睡；
  - 不睡；
  - 读不了当 0；
  - 睡 0 答成功；
  - Mac 这边不睡。

## 后果
- **整卷**：答到第 1097 道，**对上的从 1026 道到 1039 道**。新加的 13 道全对，原来对不上的 58 道没变。
  一路上「还没做」的调用里不再有 `NtDelayExecution`。
- 整卷还是停在建子进程（`NtCreateUserProcess`）。

## 还没做
- 一直睡（NULL、最长的一段）：要有别的线程或者 APC 能叫醒才有意义。
- 能被叫醒的真的被叫醒（STATUS_ALERTED、STATUS_USER_APC）。
