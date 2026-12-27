# 0328 后台热键和气泡归登记的进程，窗口事件在同一桌面排队

- 日期：2026-12-27
- 状态：已采纳
- 接 [0320](0320-one-home-per-environment.md)、[0325](0325-tray-in-menu-bar.md)，[实测和还要问的](../research/resident.md)

## 热键

[RegisterHotKey](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-registerhotkey)、
[WM_HOTKEY](https://learn.microsoft.com/windows/win32/inputdev/wm-hotkey)、真 Windows 的
[Window/hk_*](../../tools/nt-answers/window/windows-2025.tsv) 规定同一组键只能占一次，重复键能吃掉，
同一个窗口和号改键。Apple Carbon Event Manager 的 RegisterEventHotKey 能把这一组键送到登记进程。

1. 和文件锁同用一张表，另划字节，每个 vk 和四位修饰占一个 OFD 写锁。进程死了内核放锁。先试新键，失败答 1409，旧的留着。
   换键、卸、窗口或线程撤掉，放开进程内的锁再去主线程，撤完 Carbon 再放共用的锁。每次登记给个新号，晚到的旧消息失效。
2. 主线程按修订号收快照，按 mac_input 的键位反查，Option、Control、Shift 仍是 Alt、Ctrl、Shift。
   只有登记了 Win 组合时拿 Command 配它，而且**只在程序是前台时**：Win+C 登成全 Mac 的，别的 App 就复制不了了。
   没有 Ctrl、Alt 的平常字键（字母、回车、Esc、方向键）也只在前台给，不让一个 Windows 程序吃掉整台 Mac 的打字；
   功能键、媒体键、带 Ctrl 或 Alt 的在哪都灵。这一条和真 Windows 不一样，是有意的。Carbon 收按下和松开，按着再来算重复，MOD_NOREPEAT 不送重复。
   AppKit 同一按下不再交给普通输入。登不上的在 verbose 里报，前台照收到的 NSEvent 处理，系统吃掉的按键拿不到。
   不监听全键盘。台子和 Carbon 都带登记号交输入线程，和前台路径共用投递。

## 气泡

[NOTIFYICONDATAW](https://learn.microsoft.com/windows/win32/api/shellapi/ns-shellapi-notifyicondataw) 和
[Shell_NotifyIconW](https://learn.microsoft.com/windows/win32/api/shellapi/nf-shellapi-shell_notifyiconw) 规定清空、实时、图标和回调。
[UNUserNotificationCenter](https://developer.apple.com/documentation/usernotifications/unusernotificationcenter)
按应用授权，用请求标识撤回。授权和投递的 block 由 clang 编，回调只交编号，不持有 Windows 的指针。

1. 沿用 0325 的包，每次 NIF_INFO 给新号。改别的字段不动气泡。清空、换新、删图标、撤窗口都撤旧的，连等授权的也作废。
   无窗口或没从壳启动只记一句，不记正文。只在系统说还没决定时请求一次提示权限，拒绝了不再问。实时的不能等授权。
2. Mac 保留壳的图标。信息、警告、错误用标题前的符号区分。NIIF_USER 收第二幅位图，缺时用图标本身，转 PNG 作附件。
   不放声音。图标最终占多大、专注模式下是否立刻弹出由系统决定。
3. 成功提交还不能算已经显示。查询已送达列表，见到才报 SHOW，点击也能证明已经显示。Mac 没有横幅到时回调，
   以通知移出已送达列表近似 TIMEOUT，点击优先；留在通知中心没人理的，十秒后报一回超时就不再盯着，那条还在，往后点它照样报点击。无窗口台子用显式动作模拟两步。

## 窗口事件

[SetWinEventHook](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-setwineventhook)、
[WinEventProc](https://learn.microsoft.com/windows/win32/api/winuser/nc-winuser-wineventproc)、
[真 Windows Events](../../tools/nt-answers/events/windows-2025.tsv) 的 threads、left、unhook_inside、abroad 给了线程、过滤和先后。

1. peer 按连接分线程，逐件发不保证先后。共享表第 9 版在桌面后加一个订阅掩码、尾号和 32768 条各 32 字节的循环队列。
   每种事件一个 OFD 读锁，多个进程能一起听。没人听时只增加读一个共享字。最后一家异常退出，下一次报这一种事时清掉旧位。
2. 在表锁里按序写，放锁后用 os_sync_wake_by_address_all 叫醒收听进程。第一次听才起接收线程。
   记录来源、窗口所属进程和线程、事件、窗口、对象、孩子、原来的时间，绝不跨进程交过程地址。
   本进程发过的不再收，装以前的跳过。本地投递前先收完更早的事件。落后超过容量时只保留最近一圈，verbose 报告。
3. 消息按后装先投排进登记线程的队列，过滤仍由 Hook 判。取消息时再查是否卸了，调用前放锁。
   INCONTEXT 没模块答 0、1428，给了模块且其余参数有效照旧答句柄，本进程当场叫。跨进程不注入、不转成异步。
