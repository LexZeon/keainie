# 本线程消息回调链

依据为[window](../../../tools/nt-answers/window/windows-2025.tsv)、[CallNextHookEx](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-callnexthookex)。

## 程序怎样问，应该看到什么

Window/hook_chain 后装 b 先到，再 a，再窗口过程。hook_chain_stop 只有 b 和窗口过程。hook_getmessage 只看和取走各有一次通知。hook_getmessage_change 收 404 改为 405，窗口收到 405。

hook_errors 的坏类别 1426、空过程 1427、再次卸载及空柄 1404。hook_getmessage_send 直接发送没有取消息通知。

## 验收

现有测试包括 [window.c](../../../tools/nt-answers/window.c)、文件内 246、266、287 行。

新增的 [dispatch.c](../../../tools/nt-answers/clean/dispatch.c) 仅在本线程投递，观察只看时改动能否影响下一取，取走时再改，最后确认队列状态。
