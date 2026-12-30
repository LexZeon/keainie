# 32 位窗口消息携带的结构

依据为[winproc](../../../tools/nt-answers/winproc/windows-2025.tsv)、[winproc/windows-2025-32.tsv](../../../tools/nt-answers/winproc/windows-2025-32.tsv)、[SendMessageW](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-sendmessagew)。

## 程序怎样问，应该看到什么

逐条对 WinProc/in 和 out。父窗位置 (1,2)、大小 100×80，0081 收到标题、参数 1，回 1。0083 矩形 (1,2,101,82) 回 0。0001 内建子窗，子窗参数 2、位置 (4,5)、父窗正确。

子窗 0083 得 (5,7,45,27)，区别父坐标与屏幕坐标。两种位数前述结果相同。SendMessage 的结果由消息定义，0 也可能成功。未给出损坏指针的错误约定。

## 验收

[winproc.c](../../../tools/nt-answers/winproc.c) 按调用层次验顺序，H/user_callbacks.rs 验嵌套及结果。

新增的 [messages.c](../../../tools/nt-answers/clean/messages.c) 同线程传 WM_MEASUREITEM，逐位数查回写宽高、相邻哨兵和返回值。
