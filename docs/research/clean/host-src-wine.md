# 窗口创建、回调、库存对象和时间

依据为[window](../../../tools/nt-answers/window/windows-2025.tsv)、[winproc](../../../tools/nt-answers/winproc/windows-2025.tsv)、[nesting](../../../tools/nt-answers/nesting/windows-2025.tsv)、[windows](../../../tools/nt-answers/windows/windows-2025.tsv)、[SendMessageW](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-sendmessagew)。

## 程序怎样问，应该看到什么

WinProc/in 的父窗先 0081、0083、0001，创建期间子窗的 0081 带参数 2。Window/hook_send 在窗口过程前后各通知一次，返回 77。stock_0 为白刷、类型 2，stock_9 不存在。NtGetTickCount/near 为 1。

Window/class_info_missing 失败 1411。Nesting/size 最深 31、62 帧。mixed 同深度 63 帧，不能按帧数推深度。回调返回现场、私有编号及版本匹配没有 Windows 常量判据。

[窗口卷](../../../tools/nt-answers/window/windows-2025.tsv)中 class_first 成功，class_again 与 class_other_case 都失败 1410。class_info、class_info_case、class_info_atom 都能找到原类。class_bad_size 和 class_bad_extra 失败 87。把类名大小写、按原子查询和注册冲突分开验。

回调只比较输入内容、嵌套次序和返回后结果，见[窗口消息](host-src-calls-narrow.md)、[消息回调](nt-src-hook.md)。库存对象见[类型与删除](host-tests-gdi.md)，时钟误差见[时间](host-src-clock.md)。

## 验收

H/windows.rs、H/user_callbacks.rs、H/gdi.rs、H/shared_time.rs。窗口与时间分开复验。

新增的 [messages.c](../../../tools/nt-answers/clean/messages.c) 验结构回写与回调返回，[dispatch.c](../../../tools/nt-answers/clean/dispatch.c) 验库存笔刷和消息，[core.c](../../../tools/nt-answers/clean/core.c) 验等待前后时间。
