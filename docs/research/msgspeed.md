# 同线程消息和隐藏窗口（B184）

依据是微软的 PeekMessageW、SendMessageW、PostMessageW、GetMessageW、SetTimer、CreateWindowExW、DestroyWindow、SetWindowPos、GetWindowRect 和 GetClientRect 文档，
以及 [Window 真机答案](../../tools/nt-answers/window/windows-2025.tsv) 的 create、destroy_tree、destroy_detail、timer_other_thread 和 thr_reply_move_edits。
沿用 [B138](windows.md) 的隐藏 STATIC 和计时方法，另用 DefWindowProcW 的无边框顶层窗口测消息。全程不开 Mac 窗口，只模拟一块屏幕。

## 先找最贵的三处

从 159a3e54 编 release，64 位程序预热一遍再量 30 批。每批平均用时取中位，单位纳秒。
另编 window-count，msgsplit 每段 300 次，两头睡过一次取样，按差值算每次系统调用的自身时间（ADR 0297）。
建关的分段用连建 300 扇再逐个关。单列回调往返，扣掉回调里又问底座的时间。
计数有开销，不能从左栏减右栏。锁和分配按代码路径列出，没有给单把锁估时间。

| 操作 | 首轮 ns | 计数版分段 ns | 旧版查表、锁和分配 |
|---|---:|---|---|
| PeekMessageW 空转 | 111.1 | Peek 117.5 | 空队列取线程号、锁队列表查一次，记下看过 |
| SendMessageW 同线程 | 251.5 | CallHwnd 60.9，MessageCall 2 × 86.5 | 查窗口过程和线程，写参数块，user32 直接调 |
| PostMessageW + GetMessageW | 518.6 | Post 235.1，Get 383.8 | 投递查两次窗口表，读光标、锁队列，取时先看事件、焦点，写成功才删 |
| CreateWindowExW | 5244.7 | Create 2579.7，回调 5 × 608.2，查类 375.7 | 分配窗口槽，打包两次 CREATESTRUCT，每条发出前分两次锁表查线程和过程 |
| DestroyWindow | 2810.7 | Destroy 1649.0，回调 3 × 536.1 | 逐次核对存活，销毁、非客户区销毁各查一遍孩子，每遍先验父再锁表排序 |
| SetWindowPos | 2713.2 | Set 4034.9，回调 3 × 415.3，Mac 准备 96.2 | 两次查句柄和线程，单窗也再查线程、分配分组和组内列表 |
| GetWindowRect | 97.3 | CallHwndParam 94.2 | 锁表读矩形，按比例写回 |
| GetClientRect | 97.7 | CallHwndParam 91.7 | 同上，左上角归零 |
| SetTimer 重设 | 165.4 | Set 169.3 | 两次查窗口表，取时间、光标，锁队列表替换同号计时器，通知等待者 |

## 改了什么

1. 建窗及其发出的消息。原来先查线程，再查一次过程、A/W 和 DPI。现在同线程一次取齐，查完放锁才回调。
   不跨消息保存过程，钩子和窗口过程改过的内容下一条就生效。替别的线程执行时仍先登记单步回信，再取窗口过程。
2. 关窗。按 Window/destroy_tree，WM_DESTROY 和 WM_NCDESTROY 各自重看孩子。
   本地的每趟只锁一次，仍按 Z 序排。父窗口先没了或有别的进程的孩子时仍走合并路径。
   只问句柄在不在的直接查槽和代数，省去为可写访问检查可见性变化。
3. 挪窗。单扇、确认是本线程就直接进原来的摆位流程，省掉按线程分组的两次分配和一次查询。
   SWP_NOACTIVATE 且没有先前准备的窗口时，不用为判断后面有没有激活消息再问活动窗口和样式。
   批量、异步和其他线程的分支保留。

三条路共用的取线程号改成就地读，不再复制、释放一次 Arc。投递、设置和撤销计时器、摆位等同时要句柄和线程的地方只查一次表。
窗口表仍核对低 32 位里的代数。消息队列仍先处理事件、写 MSG 成功才取走，计时器仍通知等待者重新算到点时间。

第一版同场 30 对里，64 位 SetWindowPos 2763.8 → 2579.7，Post + Get 521.5 → 505.4，
但 Peek 110.5 → 112.3，32 位 Send 576.4 → 595.8。第二版把空转和需要处理消息的路径分开，
让编译器能把过滤条件和空队列判断放到调用处。小于等于 32 位上限的 lParam 不用再查进程位数就知道不是临时结构地址。
取完整句柄的内部入口，原来在表中找到就给低 32 位，找不到也给低 32 位，省掉这次查表。IsWindow 仍验句柄。
建窗时两条创建消息共用同一份打包数据，给程序的是副本，第一条改过 CREATESTRUCT 的字段才重打包。

第二版 64 位创建 5293.8 → 5170.1，但 Peek 111.6 → 115.5，两个矩形也慢了 3%～6%。
最后撤掉过滤条件和空队列判断的内联标记。队列表只有一项、容量不超过八时直接比线程号，省一次散列；
大表仍按号查，免得遍历大量空位。只有一条也不一定是自己的，别人的不能记为来取过。
查窗口槽号、组合句柄允许跨库内联。问完窗口属于哪个进程，确实属于别的进程才进准备转交参数的函数。
属于哪个进程的判断照旧。没有单独量每一处改动的贡献。

## 最后同场对照

[windows.py](../../tools/base-bench/windows.py) 的 msgspeed 模式。每种位数同一份 [windows.c](../../tools/base-bench/windows.c)
程序，旧、新各预热一批，再各跑 30 批，每批另开进程，奇数轮新在前，偶数轮旧在前。两份底座都是 x86_64 release，
32 位程序经 WoW64。不开计数。每批建关、挪窗各 4000 次，其余各十万次。建关用隐藏 32 × 32 STATIC 弹窗，
中间读一次钟。另用 400 × 300 隐藏窗口，两个坐标一起在 0 和 10 间切换，不改大小、次序或激活状态。
Peek 用 PM_REMOVE，Send 发 WM_NULL，Post 发 WM_APP，逐条核对取回的窗口、消息号和序号。
SetTimer 重设窗口上同一个 60 秒计时器，初设和撤销在计时外。没有测派发、等到期或搬动画面。

单位纳秒，耗时变化按各列中位数计算。末列数的是 30 对里新版用时更短的对数。两边各列独立取中位，建关之和不一定等于一对。
旧版随机器负载也会变，比较只用同场结果。

| 项目 | 64 位旧 → 新 | 耗时变化 | 快几对 | 32 位旧 → 新 | 耗时变化 | 快几对 |
|---|---:|---:|---:|---:|---:|---:|
| PeekMessageW_empty | 108.3 → 80.5 | -25.6% | 30 | 176.7 → 150.1 | -15.0% | 30 |
| SendMessageW_null | 242.8 → 229.2 | -5.6% | 28 | 548.4 → 534.6 | -2.5% | 27 |
| PostMessageW+GetMessageW | 501.6 → 478.6 | -4.6% | 29 | 646.4 → 629.5 | -2.6% | 25 |
| SetWindowPos | 2598.6 → 2440.1 | -6.1% | 30 | 7132.7 → 6988.4 | -2.0% | 29 |
| GetWindowRect | 93.3 → 92.1 | -1.3% | 28 | 163.6 → 161.8 | -1.1% | 23 |
| GetClientRect | 93.9 → 92.6 | -1.4% | 27 | 159.8 → 157.9 | -1.2% | 23 |
| SetTimer | 158.6 → 143.2 | -9.7% | 30 | 238.0 → 218.9 | -8.0% | 29 |
| popup.create | 5098.0 → 4890.4 | -4.1% | 29 | 14054.0 → 13806.6 | -1.8% | 26 |
| popup.destroy | 2695.4 → 2636.5 | -2.2% | 29 | 7812.2 → 7794.1 | -0.2% | 18 |
| popup.pair | 7791.1 → 7515.1 | -3.5% | 29 | 21862.0 → 21602.3 | -1.2% | 23 |

空转和同线程挪窗的下降最一致。32 位单独销毁只差 18.1 纳秒，30 对中有 12 对没有变快，看不出稳定收益。
这里不能推算可见窗口的合成时间，也没量多线程争锁和跨进程消息。

## 回归

base 的 cargo fmt --all --check 和 x86_64、aarch64 的 cargo clippy --all-targets 禁警告均通过。
两种架构各过 169 个 NT 单测、33 个宿主单测。覆盖窗口、类、消息队列、线程、发信、钩子、跨表转交、回调和 Wine 接口。
x86_64 的 user_callbacks、window_calls、windows 分别过 11、5、57 项。far_child_cost、placement_cost 是忽略的手动计时。
新增或扩展的检查覆盖线程切换、仅有别人的空队列、槽号复用、销毁时孩子的次序和 WM_NCCREATE 改过参数。
跨表用的是同进程测试替身。

小题按 [small.txt](../../tools/nt-answers/small.txt) 的编译参数逐份运行，每份单独临时家。
按 small.sh 的规则去掉回车再计分，winproc 和 captionmore 连次序逐字比，其他用 C 排序后 comm -12 比。
29 份共对 13582 行，各自都达到下限。下表每格是对上的行数 / 下限。空位没有对应的 32 位条目。

| 小题 | 64 位 | 32 位 |
|---|---:|---:|
| focusgone.c | 11 / 11 | 11 / 11 |
| again.c | 51 / 51 | 51 / 51 |
| manywin.c | 15 / 15 | 15 / 15 |
| nesting.c | 20 / 20 | 20 / 20 |
| activating.c | 185 / 185 | 185 / 185 |
| movepaint.c | 506 / 506 | — |
| repaint.c | 432 / 432 | — |
| mixpaint.c | 150 / 150 | — |
| nestend.c | 11 / 11 | 11 / 11 |
| ansiproc.c | 310 / 310 | 298 / 298 |
| procways.c | 5578 / 5570 | 4842 / 4834 |
| procinner.c | 376 / 376 | 368 / 368 |
| msgall.c | 5 / 5 | 5 / 5 |
| broadcast.c | 4 / 4 | 4 / 4 |
| winproc.c | 44 / 44 | 44 / 44 |
| captionmore.c | 15 / 15 | 15 / 15 |

同一批 exe 又在原树 release 各跑一遍。新旧 29 份都退出 0，去掉回车后逐字相同，包括 procways 多于下限的各 8 行。
沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。跨进程题留沙盒外复核。

## 复测

在仓库根目录，先把旧、新两个源树的 release 版本分别放在 target-cx/msgold 和 target-cx/msgthird。
各自在 base 下用下方环境编 `cargo build --release -j 3 --target x86_64-apple-darwin -p base-host`，
同 night-tools/small.sh，取对应 release 下的 keainie-base、libbase_host.dylib 和这次构建的 winemac.so 同目录所有 .so。
以下两边共用 rt，临时家只供这一轮使用。每个小程序一次只跑一批。重跑给结果目录换名。

```bash
set -e
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_HOME KEAINIE_BASE_COUNT
t=$PWD/target-cx
dll="$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll"
home=$(mktemp -d "$t/msg.XXXXXX")
trap 'rm -rf "$home"' EXIT
export KEAINIE_HOME="$home" TMPDIR="$home"
for arch in x86_64 i686; do
    "$arch-w64-mingw32-gcc" -O2 -static tools/base-bench/windows.c -o "$t/$arch.exe" -luser32 -lgdi32
    python3 -I tools/base-bench/windows.py msgspeed "$t/msgold/keainie-base" "$dll" \
        "$t/msgthird/keainie-base" "$dll" "$t/$arch.exe" "$t/pairs-$arch"
done
```

要拆分段，在旧版编译命令后加 `--features window-count`，另放到 target-cx/msgcount。
在上面同一段脚本退出前加下面两行。计数文件必须是新文件，没取齐各段或两次取样间混入其他调用会报错。

```bash
KEAINIE_BASE_COUNT="$home/old.count" "$t/msgcount/keainie-base" --ntdll-start "$dll" "$t/x86_64.exe" msgsplit
python3 -I tools/base-bench/windows.py msgsplit "$home/old.count"
```
