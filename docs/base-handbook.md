# 底座攻坚手册

每轮开头读这一页，结尾更新它。决定和理由在 [ADR 0119](adr/0119-own-base.md)。

## 现在在哪
- **第 ① 关还没开始写代码。** 2026-12-12 建立这份手册。
- 分数：Nt 调用 0 / 261，标准答案 0 / 0（还没有题），Wine 测试没接上。记分牌由脚本生成以后，这一行改成指向它。
- **下一步**：统计真实程序用了哪些 Nt 调用、各多少次（B108），决定先写哪些；然后建 `base/`，写第 ① 关。

## 目标
从零写出自己的 Windows 底座，把闲着的性能放出来。用户的原则：「短链原则不在短，在创造性的留出与释放性能。」
收益看减少多少等待和往返，不看少几层。

## 造桥的原则
1. 先数人流，先写走得最多的。
2. 能不过桥就不过：只关本进程的事在进程里解决，真要跨进程的才找协调者。
3. 要过就成批过，能不等就不等。
4. 每种请求自带次数和耗时计数，默认关。
5. 通用：不认游戏名，不认芯片型号；每个 Windows 行为都有公开文档或真 Windows 的实测当依据，写在代码旁边。

## 知识地图
依据分四种：文档（微软公开文档）、实测（真 Windows 上的结果）、参考 Wine（读了源码，只用于 Wine 的内部接口）、还不知道。

| 问题 | 现在知道的 | 依据 |
|---|---|---|
| unix 侧启动时要从 ntdll.dll 取什么 | 12 个导出：`LdrInitializeThunk`、`RtlUserThreadStart`、`KiUserExceptionDispatcher`、`KiUserApcDispatcher`、`KiUserCallbackDispatcher`、`KiRaiseUserExceptionDispatcher`、`DbgUiRemoteBreakin`、`LdrSystemDllInitBlock`、`__wine_ctrl_routine`、`__wine_syscall_dispatcher`、`__wine_unix_call_dispatcher`、`__wine_unixlib_handle` | 参考 Wine：`unix/loader.c` 的 `load_ntdll_functions` |
| Windows 代码怎么找到 TEB（每个线程的数据块） | 从 `gs:0x30` 取。macOS 自己也用 gs 存线程数据，Wine 把 TEB 的三项直接写进对应位置：`0x30`（自己的地址）、`0x58`（TLS 指针）、`0x60`（PEB） | 参考 Wine：`unix/signal_x86_64.c` |
| 这样写有什么代价 | `0x60` 那一格系统的 `localtime` 会用，Wine 把 `localtime` 换成了自己的。`0x30`、`0x58` 有没有别人用、苹果有没有公开说过，还没查 | 参考 Wine：`unix/loader.c` 的注释 |
| 系统调用从 Windows 这边怎么进来 | ntdll.dll 里每个 Nt 函数把编号放进 eax，跳到 `__wine_syscall_dispatcher` 指向的地址；参数在 r10、rdx、r8、r9 和栈上。编号的高位选表（0 是 ntdll，1 是 win32u），低 12 位是表里的序号。k6 的 ntdll 在返回后依赖 `gs:0x30` 仍然指着 TEB | 参考 Wine：`unix/signal_x86_64.c` |
| 过一次桥有多贵（k6） | 程序调用自己的函数 2 纳秒，调用系统 DLL 里的小函数 2～3 纳秒，一次最便宜的系统调用（等一个已经好了的事件）约 86 纳秒，两个线程用事件叫醒对方一个来回约 4.6 微秒 | 实测：[mach9-compare.md](research/mach9-compare.md)、`tools/sync-bench` |
| 第一条 Windows 指令之前要备好什么 | 第一个 TEB 和 PEB、共享数据页、进程参数（命令行、环境变量、标准输入输出）、主程序和 ntdll.dll 的映像、线程栈、API 集合表 | 参考 Wine：`start_main_thread` |

## 困难地图
每碰到一个难点记三样：卡在哪（能复现的步骤或数据）、它排除了哪条路、下一步试什么。

| 难点 | 卡在哪 | 排除了什么 | 下一步 |
|---|---|---|---|
| （还没有） | | | |

## 每轮规矩
- 留下一个能跑的提交。一条路 3 次不通就换，记进困难地图。连续 5 轮分数没动，叫顾问一起复盘。
- 分数只许升不许降。
- 过关、没过关、换路时，告诉顾问（3 行以内）和用户（白话：过没过、数字、下一步）。
