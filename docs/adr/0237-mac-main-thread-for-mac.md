# ADR 0237：Mac 的主线程留给 Mac 的框架

- 状态：已采用（底座轮，接 ADR 0234 第 1 条、ADR 0236）
- 日期：2026-12-14
- 靠的是：苹果公开文档和头文件：`CFRunLoop.h`（CFRunLoopSource 版本 0、`kCFRunLoopCommonModes`、CFRunLoopStop / WakeUp 哪条线程都能叫）、
  `pthread/qos.h`（`qos_class_self`、`pthread_set_qos_class_self_np`）、`pthread_main_np`；
  Wine 11.0（CrossOver 26.3.0 源码包，LGPL，只当线索）：`dlls/ntdll/unix/loader.c` 2404–2463 行的 `apple_main_thread`、`apple_create_wine_thread`
  （主线程挂一个源转 CFRunLoop，Windows 那边另开一条线程）。

## 背景

ADR 0234 定了「乙」：Mac 的主线程只做 Mac 的事，Windows 的主线程另开一条。理由在那里：照「甲」每次 PeekMessage 多付 5.5 微秒；
别的 Windows 线程要建窗口时，主线程可能正卡在 Windows 的等待里。三角形走到要 Mac 视图这一步（ADR 0236），下一步要在主线程上建 NSWindow，
所以先把线程摆好。以前 `run_in_ntdll` 在 Mac 的主线程上直接跳进 ntdll.dll。

## 决定

1. **Windows 的主线程另开一条 Mac 线程**（`main_thread::hand_off`，`run_in_ntdll` 用它）：
   - 线程的数据块、`base_nt` 的线程对象、进入、等父进程放行（ADR 0211）都挪到那条线程上做，和 NtCreateThreadEx 开的线程一样；
   - Mac 栈 8 MB，和 Mac 主线程原来的一样（回答系统调用、unix 库的函数在这上面跑；Windows 代码用 exe 文件头说的栈）；
   - **QoS 照主线程的给**：实测 Mac 主线程是 user-interactive，新开的线程是 default（x86_64、arm64 一样）。不给的话，游戏的主线程挪出来就降了一档；
   - 没能开始（`work` 返回错）时结果带回主线程，和以前一样报错退出；那条线程 panic 也带回来。正常结束时整个 Mac 进程 `_exit`，不回来。
   - 第 ① 关的近路（`run`，不带 `--ntdll-start`）不改：那条路不开窗口。
2. **主线程等着做交给它的事**（`main_thread::on_main`）：排进队，主线程做完带回结果（panic 也带回来）。
   - **头一回有事做时才装 CoreFoundation、转它的 run loop。** 一开始就装试过：空程序启动从 55.7 毫秒变成 58.6 毫秒（交替各跑 16 次的中位），
     单装 CoreFoundation 要 1.5 毫秒（Rosetta，`dlopen`）。所以先在条件变量上等，有事了再 `dlopen` 它，以后经挂在 run loop 上的一个源做。
     和 ADR 0234「AppKit 第一次要窗口时才起」一个道理，不开窗口的程序不付。
   - 源挂在 `kCFRunLoopCommonModes`：AppKit 以后自己开的嵌套 run loop（拖窗口、模态框）里也照做。不用 GCD 的主队列：ADR 0234 记着的疑问，
     主队列的块里开嵌套的 run loop，主队列后面的块会卡住。GCD 的主队列照样有人清（run loop 在清），Mac 的框架往主队列上放的块有人做。
   - 装不上 CoreFoundation 就一直用条件变量，交过来的照样做。
   - 已经在主线程上、或者主线程没在等活（测试里、近路上），在原地做。

## 测试和数字

- 新测试 `tests/main_thread.rs`（自己当 main，`harness = false`：libtest 不在主线程上跑测试）：
  - 不在主线程上叫：在原地跑，交给主线程的也在原地做；
  - 在主线程上叫：另开线程跑；还没交事以前没装 CoreFoundation，交了以后装了；交过去的在主线程上做、照次序做（100 件）、别的线程交的也做；
    交过去的 panic 带回交的那一边、主线程接着做事；GCD 主队列上的块 5 秒内有人做；QoS 和主线程一样；线程的结果带回主线程；之后在原地做。
  - 先失败后过，三次：只放架子时（「还在主线程上」）；一开始就装 CoreFoundation 时（「还没要主线程做事就装了」）；QoS 没照给时（0x15 对 0x21）。
- 交给主线程来回一次（测试里量 5000 次）：x86_64 中位 9.5–9.8 微秒、p99 14–16 微秒；arm64 中位 10.0–10.7 微秒、p99 17–20 微秒。
  ADR 0234 用 GCD 量的是 x86_64 9.3–9.5、arm64 5.5–5.8。现在没有常走的路用它（建窗口这些不是每帧都有）；arm64 慢的那一截以后要用多了再看。
- 改之前、改之后的 keainie-base（release，x86_64，Rosetta）交替跑：
  - 空程序（`int main(void){return 0;}`）启动：中位 55.5 对 55.2 毫秒（24 次）；
  - bench.exe 的 7 种系统调用（20 轮中位，纳秒）：NtQuerySystemTime 64.9 → 68.5、NtQueryPerformanceCounter 79.0 → 77.3、
    NtDelayExecution(0) 247.6 → 250.3、NtWaitForSingleObject（有信号）79.7 → 74.6、NtSetEvent 70.2 → 65.8、NtQueryValueKey 522.4 → 518.9、
    NtDuplicateObject + NtClose 128.9 → 131.6；7 种加起来 1192.7 → 1187.0。
  - 单个调用差几纳秒、有快有慢，是栈放在哪的事：临时把那条线程的 Mac 栈挪 2 KB 再量，NtQuerySystemTime 变成 +1.8、NtSetEvent 变成 +0.1、
    NtQueryValueKey 变成 +21，方向和大小都跟着变。不算变慢。
- 窗口题输出和改之前一字不差（205 / 234）；三角形停在同一处（「Failed to create metal view」）。
- 底座测试、clippy、整卷、管道见提交说明。

## 后果

- 下一轮底座：真窗口。ShowWindow 时经 `on_main` 在主线程上建 NSWindow 和客户区视图（头一回要起 AppKit），导出 `macdrv_functions` 那四项，
  三角形拿到 CAMetalLayer。
- 别的 Windows 线程（NtCreateThreadEx 开的）还是 default 的 QoS，和以前一样。要不要照 Windows 的线程优先级（SetThreadPriority）给 QoS，
  是另一件事：先问真 Windows 默认优先级是几、游戏常改成几，再定怎么对。
- 主线程装了 CoreFoundation 以后，进程结束时 run loop 还在转，`_exit` 一起收掉，和别的线程一样。
