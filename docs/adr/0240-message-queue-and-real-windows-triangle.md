# ADR 0240：消息队列的投递那一半，三角形对上真 Windows

- 状态：已采用（底座轮，接 ADR 0239、ADR 0233）
- 日期：2026-12-14
- 靠的是：第一性 2（唯一的标准是真 Windows 的回答）、第一性 3（量过才算）。
  文档「PostMessageW」「PeekMessageW」「GetMessageW」「PostQuitMessage」「GetQueueStatus」「MSG」「D3D_DRIVER_TYPE」；
  真 Windows（GitHub 的 Windows Server 2022、2025）答的窗口题、三角形题。Wine 11.0 的 `dlls/user32/message.c`、`include/ntuser.h`
  只用来看 user32 把这几个函数交给 win32u 的哪个调用（PeekMessageW 直接是 NtUserPeekMessage，参数一样），只当对接线索。

## 背景

- ADR 0239 以后三角形在底座上画对了，但对的是 Wine k7 + DXMT。顾问提醒（第一性 2）：标准该是真 Windows；
  GitHub 的 Windows 机器没有显卡，D3D11 有 WARP（D3D 自带的软件光栅化）。
- 三角形的停留模式和窗口题都要取消息，底座还没有消息队列：PostMessage、PeekMessage、GetMessage 都答「还没做」。
- Codex 照公开文档出了消息队列的八题（T-269）：同步发来的和投递的谁先、PM_NOREMOVE、消息号范围、WM_PAINT / WM_TIMER 排最后、WM_QUIT。

## 决定

1. **三角形题加 `--warp`**：D3D11CreateDeviceAndSwapChain 用 D3D_DRIVER_TYPE_WARP。读的两个像素本来就不在三角形的边上
   （中心在三角形正中、角上是清屏色），各家光栅化在边上的差别碰不到，不用改读哪里。
   `answers.yml` 加一步（探路，不算分）：用仓库里编好的着色器 + WARP（`triangle`，存进 `tools/nt-answers/triangle/windows-*.tsv`）、
   运行时用系统的 d3dcompiler_47 编 + WARP（`triangle_compile`）、编好的着色器 + HARDWARE（`triangle_hardware`）。
   `triangle.sh` 改成和真 Windows 的答案比，`wine-k7.tsv` 留着对照。
2. **消息队列八题进窗口题**（`tools/nt-answers/w_queue.h`，window.c 在销毁那几问以后调）。每题在自己的线程、自己的队列上跑，
   只打固定题名和 0/1。和 Codex 的题稿只差一处：END 不再看这组题答没答对（答错了也走到 END，END 只说程序走完了），
   不然底座答错新题会连带一道以前对的题变错。
3. **底座的消息队列，先做投递的那一半**（`base_nt::queue`，host 的 5 个调用）：
   - NtUserPostMessage：放进建这个窗口的线程的队列；窗口给 0 投给自己这条线程；窗口不在答 FALSE、错误码 1400。
   - NtUserPeekMessage：照窗口（0 全要、-1 只要线程消息、别的取这个窗口及[各级子窗口](../research/child-filter.md)，B133⑥ 补）和消息号范围（两头都是 0 是全要）取先来的那条，
     范围外的留着；PM_REMOVE 取走、PM_NOREMOVE 留着；高 16 位给了种类又不含投递的不取。写不进程序给的 MSG 的不取走。
   - NtUserGetMessage：同上，没有就等（有人投递时叫醒）；WM_QUIT 答 0，别的答 1，窗口不在答 -1。
   - NtUserPostQuitMessage：只记一笔退出码，投递的都取完了才给 WM_QUIT，不管给的消息号范围（文档「GetMessageW」）。
   - NtUserGetQueueStatus：只认得 QS_POSTMESSAGE；高 16 位现在有的、低 16 位上次问过以后新来的。
   - MSG 的 time 是投递那一刻的 GetTickCount，pt（鼠标位置）还没有、填 0。
   别的线程同步发来的消息（SendMessage 跨线程）、WM_PAINT、WM_TIMER、输入、HWND_BROADCAST 还没做，接在同一个队列上。
4. **bench 量 PeekMessage**：`tools/base-bench/bench.c` 加「PeekMessageW_empty」（空队列、PM_REMOVE，游戏每帧都调）。
   user32 到量的时候才装，冷启动那一项不变。顺带修了 bench 在 Wine 上整套跑不完：ADR 0208 加的「编号不存在的调用」
   在 Wine 上进去回不来（程序崩在回来以后），Wine 那一栏从那以后一直没有数；`run.py` 跑 Wine 时设 `KEAINIE_BENCH_NO_UNKNOWN`，跳过这一项。

## 测了什么

- 真 Windows 两版（GitHub 运行 49323232618）：
  - 三角形：三种跑法的 12 行（运行时编的那种是 13 行，多一行编译）**和 Wine k7、和底座一字不差**：每步 0、中心 `FF3300FF`、
    角上 `000066FF`。没有显卡的机器上 HARDWARE 也开得了（大概是 Windows 自带的基本显示驱动，没查）。我们用 Wine 编的 DXBC 真 Windows 也收。
  - 消息队列九行（八题加一行收尾）两版一样，全是 1；Wine k7 也全是 1。
  - 2025 上「开窗口两遍不一样」：两遍只差 `pump` 那两行（200 毫秒里 WM_GETICON、031f、注册的那条消息谁先），
    以前就是这样，存着的答案不动，只加了九行新的。
- 底座：
  - 三角形 **12 / 12**（`triangle.sh`，和真 Windows 比）；停留 3 秒的模式（一直画、一直 PeekMessage）3.39 秒正常结束。
  - 窗口题 205 / 234 → **208 / 241**：`peek_keep`、`range_peek`、`range_get` 对了；两道同步发送（还没有跨线程 SendMessage）、
    `priority_*`（还没有 SetTimer、ValidateRect）不对，`priority_peek` 收尾失败以后后面的 `priority_get`、`queue_quit` 不跑。
  - `base_nt::queue` 的单测 7 道：PM_NOREMOVE 留着、范围外的留着、三种窗口过滤、WM_QUIT 排最后且不管范围、负的退出码、
    GetQueueStatus 的两半、MSG 的摆法。
- 性能（`tools/base-bench/run.py` 交替 7 轮的中位数，纳秒）：

  | 调用 | 底座 | Wine k7 | Wine ÷ 底座 |
  |---|---|---|---|
  | **PeekMessageW_empty（新）** | **73** | **299** | **4.1** |
  | NtQuerySystemTime | 62 | 49 | 0.78 |
  | NtQueryPerformanceCounter | 73 | 64 | 0.87 |
  | NtWaitForSingleObject（已有信号） | 70 | 91 | 1.30 |
  | NtSetEvent | 67 | 55 | 0.82 |
  | NtQueryValueKey | 510 | 9693 | 19 |
  | NtDuplicateObject + NtClose | 130 | 15084 | 116 |

  改之前、改之后的底座交替 12 轮：别的 9 种在 ±2 纳秒里（同一台机器、同一时刻），PeekMessage 34 → 73
  （改之前是「还没做」，什么都不查就答没有）。
- 空程序启动（`empty.exe`，四种交替 28 轮的中位数）：改之前 55.5 毫秒、改之后 56.7；拿掉 5 个登记、代码还在 56.4，代码也拿掉 55.4。
  慢的那 1 毫秒跟着代码在不在走（二进制多 21 KB），不跟着启动时多做的事走（启动时新加的只有两个空的格子和 5 个名字），
  和 ADR 0238 一样是代码摆在哪的事，照实记下、不退回。启动时间对代码摆放这么敏感，记进困难地图，和固定开销那一条一起查。

## 还没解决的（记进困难地图）

- 进出底座一次的固定开销（「编号不存在的调用」）ADR 0208 量的是 27 纳秒，现在 45；同一时刻改之前的底座也是 45，不是这一轮的事。
  Wine 同期 52 → 49。下一步：拿 ADR 0208 以后每一轮的底座交替量，看是哪一轮涨的。
- 同步发送跨线程、WM_PAINT / WM_TIMER 排队、SetTimer、ValidateRect：下一组底座做，做完窗口题的消息队列九行该全对。
- Mac 窗口自己的事件（关窗、挪动、改大小、键盘鼠标）还没取：程序一直画的时候 macOS 可能显示转圈。等 Codex T-271 的线索表。

## 后来

- 2026-12-14 [ADR 0273](0273-foreground-focus-timers.md)：队列里有了计时器（到点取的时候才生成 WM_TIMER，PM_NOREMOVE 看到的变成投递的）和系统给的事（别的线程换了前台，这条线程取消息时先激活、失去激活）；PostThreadMessage、MsgWaitForMultipleObjectsEx 做了。
