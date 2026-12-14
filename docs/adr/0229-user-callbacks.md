# ADR 0229：用户态回调

- 状态：已采用（定型轮 ⑤，接 ADR 0225「决定」2）
- 日期：2026-12-14
- 靠的是：Wine 11.0（CrossOver 26.3.0 源码包）的 `dlls/ntdll/signal_x86_64.c`（`KiUserCallbackDispatcher`）、`dlls/ntdll/unix/signal_x86_64.c`
  （`struct callback_stack_layout`、`KeUserModeCallback`、`NtCallbackReturn`）、`dlls/ntdll/ntdll.spec`、`dlls/user32/winproc.c` 和 `hook.c`
  （user32 怎么带结果回去）。LGPL，只当对接线索：回调是 Wine 的 ntdll.dll 和 win32u 之间自己定的接口，借来的 dll 照它读写。
  Codex 的线索表 T-257（建窗口先开 16 号、再开 4 号回调，回调里会再进系统调用，里层先回来）。
  顺带改的 3 道题：真 Windows 2022、2025（运行 49264820116），两版一样，本机 Wine k7 也一样。

## 背景
借来的 user32 建窗口、显示窗口、发消息时，win32u 那一侧要回到程序这一侧调窗口过程（ADR 0225 决定 2）：
回答系统调用的时候，从 ntdll.dll 的 `KiUserCallbackDispatcher` 开始执行一段程序的代码，等程序用 `NtCallbackReturn` 带回状态和数据，再接着回答。
底座以前没有这条路，建窗口（NtUserCreateWindowEx）做不了。

## 决定
1. **摆法照 Wine 的 ntdll**（进 `base_host::wine` 的对接表，`callback_head`）：在程序的栈上摆 0x58 字节的头，16 字节对齐：
   前 4 格留给被调的函数存参数，0x20 参数在哪、0x28 多长、0x2c 第几号，0x30 起是机器帧（填回到系统调用入口里的地方、入口返回以后的栈顶，
   ntdll.dll 回溯时照它跳过回调这一层），参数紧接在头后面。栈指针指着头，跳到 `KiUserCallbackDispatcher`；
   它照 PEB 的 KernelCallbackTable 调第几号，做完用 `NtCallbackReturn(数据, 长度, 状态)` 回去。
2. **头摆在哪**：Wine 摆在系统调用入口的栈顶下面，因为它的系统调用在另一份栈上处理。底座回答系统调用时，进来的几层 Rust 还在程序的栈上，
   所以摆在「程序那一侧现在用到的地方」下面（换到 Mac 那一侧时记下的栈指针），机器帧照样写入口那里。放不下（到底了）答 STATUS_STACK_OVERFLOW；
   比 StackLimit 低的照栈往下长的规矩一页一页长出来，和交异常时一样（ADR 0175）。
3. **开回调**（`base_host::callback::user_callback`，x86_64 的 `Thread::call_back`）：在 Mac 这一侧记下开回调的这一层（存好寄存器、栈指针，
   和新开的线程结束时跳回去用的是同一段汇编，ADR 0194），换成 Windows 的 gs，跳过去。回调里程序再进系统调用，Mac 这一侧从开回调的这一层下面接着用，
   回调可以套着开。
4. **带结果回去**（`NtCallbackReturn`，系统调用 5 号，3 个参数照 `ntdll.spec`）：数据当场抄下来（多半在回调自己的栈上），
   和 `NtContinue` 一样只记下（ADR 0167）；这次系统调用在 Mac 那一侧回答完、什么也没拿着以后，再跳回最里面那一层开回调的地方，
   两边的栈都换回开回调以前的。不在回调里调，答 STATUS_NO_CALLBACK_ACTIVE（[MS-ERREF]），照常回去。
5. **开回调的人不能拿着锁**：回调里程序会再进系统调用，拿着锁就会自己等自己。写进 `user_callback` 的说明，以后接窗口调用时照着做。
6. 不在回答系统调用、没接 ntdll.dll 的回调入口（不是走 ntdll.dll 启动的）、arm64 上：开不了，答 STATUS_NOT_IMPLEMENTED。
   每次系统调用多一次线程局部变量的换进换出（记下这次调用的参数在哪），别的路不变。

## 顺带改的 3 道题（Codex T-256）
ADR 0227 的类题里，`GetClassInfoExW` 后面打的 `same_atom` 有 3 处拿 0 比，恒假：查不到的两道（`class_info_missing`、`class_info_after_drop`）
不该有这一栏；`class_global_info_null_instance` 该拿全局类注册时的原子比。改成按 `GetClassInfoExW` 完整的返回值判成败、成功时才比原子，
再问真 Windows：查得到的全局类答的就是注册时的原子（`same_atom=1`），另外两道去掉这一栏。以前的结论没有靠这一栏的。

## 结果
- 新测试 `tests/user_callbacks.rs` 6 道先编译不过，做完全过：用一段自己写的「分派」代替 `KiUserCallbackDispatcher`，
  核对头里的号、长度、参数、机器帧（回到入口里、入口返回以后的栈顶），套着开 3 层（里层先回来、每层的结果回到开它的那一层），
  连开 2000 次栈不往下挪，不在回调里回去答 STATUS_NO_CALLBACK_ACTIVE，没接入口、不在系统调用里开不了。
- 底座上跑 window.exe 不变：窗口题 194 / 212，类的 38 道对 37 道（差系统的 Button），停在建窗口。
- 整卷、管道见下面 STATUS 那一行。

## 没做的
- 建窗口（NtUserCreateWindowEx）、照 T-257 开 16、4 号回调：下一轮起做，参数怎么摆另立对接表（Codex T-259 在整理线索）。
- 回调里出了异常：ntdll.dll 的 `KiUserCallbackDispatcher` 有自己的处理（Wine 的 `user_callback_handler`），底座交异常照旧，没专门测。
- ~~回调里结束线程~~：做了，开回调的各层照常回来再结束（[ADR 0232](0232-ending-a-thread-inside-a-callback.md)）。
