# ADR 0208：一次便宜调用的时间花在哪；看时间不经 SystemTime

- 状态：已采用
- 日期：2026-12-13
- 靠的是：第一性 3（先量）；ADR 0203 的性能一栏（便宜的调用底座比 Wine 慢）；Codex T-212 的「请 Claude 定」第 3 条（分段对照）

## 背景
- ADR 0207 量准以后，`NtQuerySystemTime` 底座 72 纳秒、Wine 52；`NtSetEvent` 61 对 52。攻坚手册下一步的第 1 条：量清楚进出底座那一截的固定开销，能省就省。
- 我原来猜的是固定开销大：每次调用都要换栈、换 gs 里的三格、`catch_unwind`、经 `Box<dyn Fn>` 查表、读两个线程局部变量。

## 量了什么（2026-12-13，同一台 Mac，x86_64 在 Rosetta 里，和底座平常一样）
1. **进出一次、什么都不做**：`tools/base-bench/bench.c` 新加 `unknown_number`，照 ntdll 入口的样子（Wine 的 ntdll.dll 反汇编所见：
   `mov r10, rcx`；`mov eax, 编号`；0x7ffe0308 最低位是 1 就 `call *0x7ffe1000`）直接调，编号 0xfff 谁都没有。
   - 底座：**27 纳秒**（底座答 C0000002「没做」）。
   - Wine：程序崩了（读 0xc000001c）。Wine 的分派函数在编号越界时走的那条路，用这种方式进去回不来；这是量法的问题，不追。
     所以这一项只有底座的数，Wine 那边不能拿来比。
2. **底座里每一小段**：`base-host` 新加只在手动时跑的 `per_call_pieces`
   （`cargo test --release --target x86_64-apple-darwin -p base-host --lib per_call_pieces -- --ignored --nocapture`），每段 500 万次取平均：

   | 一小段 | 纳秒 |
   |---|---|
   | `SystemTime::now` | 25.7 |
   | `clock_gettime(CLOCK_REALTIME)` | 21.8 |
   | 改以前的看时间：`info::system_time(SystemTime::now())` | 39.4～43.4 |
   | **改以后的看时间：`now()`** | **26.7** |
   | `counter()`（`NtQueryPerformanceCounter` 读 `CLOCK_MONOTONIC_RAW`） | 29.6 |
   | 写 8 字节到程序内存（`ProgramMemory::write`） | 9.9～12.0 |
   | 两个线程局部变量（线程要不要退出、`NtContinue`） | 4.3 |

**结论**：73 纳秒里，进出底座的固定开销约 27，`NtQuerySystemTime` 自己约 46，其中看时间约 40。
看时间贵的不在读钟（`clock_gettime` 22），在把 `SystemTime` 换成 1601 年起的格数：`duration_since` 加一次 128 位除法（`as_nanos() / 100`）共约 17。
所以先省看时间，固定开销留着（27 纳秒拆开再量是下一步）。

## 决定
- `base-nt` 的 `info`：
  - 新加 `system_time_from_unix(秒, 纳秒)`：`clock_gettime` 那样的 1970 年起的秒和纳秒直接换成 1601 年起的 100 纳秒格数。
  - 换算用 `秒 × 10000000 + 纳秒 / 100`（u64，饱和），不用 `as_nanos() / 100`（u128）。一秒正好 10000000 格，和先算总纳秒再除一样；
    `system_time(SystemTime)` 也改用它。
  - 1970 年以前（或纳秒不在一秒以内）几乎碰不到，照 `SystemTime` 慢慢算。
- `base-host` 的 `now()`：直接 `clock_gettime(CLOCK_REALTIME)`，读不了才退回 `SystemTime`。用到的三处都经它：
  - `NtQuerySystemTime`；
  - 精确的系统时间（unix 调用 `SYSTEM_TIME_PRECISE`，`GetSystemTimePreciseAsFileTime` 走这里）；
  - 等和睡的「到哪个时刻」（ADR 0205）。
- 先写的测试（`system_time_without_128_bit_division`）：
  - 1970 年以后照定义（1601 年起的纳秒数除以 100、往下取整）算，包括整 100 纳秒前后、一秒的最后一纳秒、2096 年；
  - 秒和纳秒的算法和 `SystemTime` 的一样，包括 1970 年以前、1601 年以前（答 0）。

## 前后（`tools/base-bench/compare.py` 7 轮，15:30，两边都没有失败的）

| 调用（纳秒） | 改以前 | 改以后 | 以后 ÷ 以前 |
|---|---|---|---|
| **NtQuerySystemTime** | 73 | **55** | **0.75** |
| 进出一次（编号不存在） | 27 | 26 | 0.98 |
| NtQueryPerformanceCounter | 69 | 65 | 0.95 |
| QueryPerformanceCounter | 76 | 72 | 0.96 |
| 睡 0 | 237 | 241 | 1.01 |
| 等已经好了的事件 | 60 | 59 | 0.99 |
| NtSetEvent | 60 | 62 | 1.03 |
| 读注册表值 | 500 | 501 | 1.00 |
| 复制再关句柄 | 125 | 121 | 0.96 |
| 启动到退出（毫秒） | 53 | 52 | 0.99 |

- 没改到的都在 ±5% 里（ADR 0205：代码挪位置会动 4%～11%），没有变慢超过这个的。
- Wine 的 `NtQuerySystemTime` 是 52：底座 55，差 3 纳秒。

## 后来：性能什么时候值得做（2026-12-13 15:40，顾问的意见，我定）
- 便宜的调用底座已经和 Wine 打平或更快；B108 量过画图程序一帧里系统调用不到 1%，一帧几次 QPC，再省 8 纳秒在帧时间里看不出来（第一性 1）。
- 以后性能只在两种时候做：**某一层比 Wine 慢**，或者**占到帧时间 1% 以上**。下面「没做的」里 `counter()` 那条不单开一轮，
  顺手时最多花一刻钟比 `mach_absolute_time` 和 `clock_gettime_nsec_np(CLOCK_UPTIME_RAW)`，挑便宜的；进出的 27 纳秒先不拆。
- 底座轮回到「让真程序跑起来」，照整卷停的地方：开子进程（结束进程 15 道一直没答）、控制台句柄、文件那几类。

## 没做的、下一步
- **`counter()` 比系统时间的钟贵**：`CLOCK_MONOTONIC_RAW` 29.6 对 `CLOCK_REALTIME` 21.8。换一个同样单调、睡着也走的读法，要先查它在 Rosetta 里怎么读，再量。
- **进出的 27 纳秒**：换栈、gs 三格、`catch_unwind`、查表、两个线程局部变量，下一步拆开量（Codex T-217 审同一段代码）。
- **写程序内存是一个字节一个字节抄的**：8 字节约 10 纳秒，大的（`NtReadFile` 读进程序的缓冲区）会慢很多。
  改成一次抄 8 字节会改「写到一半碰到不能写的页时，前面写了多少」，要先看考卷有没有问到、问真 Windows，不在这一轮。
- 编号不存在时底座答 C0000002（没做）；真 Windows 多半答 C000001C（`STATUS_INVALID_SYSTEM_SERVICE`，文档里这个状态的说明），没问过，记进以后的题。
