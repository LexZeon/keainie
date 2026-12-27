# 0325 程序自己把托盘图标放到 Mac 菜单栏

- 日期：2026-12-27
- 状态：已采纳
- 相关：[0320](0320-one-home-per-environment.md)、[0324](0324-quit-closes-windows-first.md)、[第四轮第 4 节](../research/sweep4.md)、[实测](../research/tray.md)

## 依据

[Shell_NotifyIconW](https://learn.microsoft.com/en-us/windows/win32/api/shellapi/nf-shellapi-shell_notifyiconw)、
[NOTIFYICONDATAW](https://learn.microsoft.com/en-us/windows/win32/api/shellapi/ns-shellapi-notifyicondataw)
说了怎么登记、认图标、送通知。[真 Windows 2025](../../tools/nt-answers/tray/windows-2025.tsv)
找得到 Shell_TrayWnd。没加先改、重复加、重复删都答 FALSE，错误码 80004005，成功时这几题都是 0。

借来的 Wine shell32/systray.c 把 A 转成 W，找 Shell_TrayWnd，把窗口、号、文字和 GetIconInfo 取出的位图装进 WM_COPYDATA。
两种位数的包头都是 976 字节。调用 NtUserMessageCall 时，外面那层 COPYDATASTRUCT 也已经换宽。
Mac 上每个 Windows 进程都有自己的主线程，能自己建 [NSStatusItem](https://developer.apple.com/documentation/appkit/nsstatusitem)。

## 决定

1. 在发送方分派 NtUserMessageCall、准备转给别的进程之前接。按类名找时先找已经开的任务栏，记住找到的句柄。
   没开时在交互桌面答一扇隐藏的外壳窗口，和 Progman 共用线程，用窗口表留出的另一个号。
   只给按名查找和窗口查询用，不往枚举里多塞一扇窗口。开着任务栏的图标也由调用进程管。
   这样省去往返、跨进程回调和追查死进程，现有 shell32 就能用，不出 0069 补丁。任务栏重开也没丢过图标，无须叫程序重登。
2. 核对包长、主人和位图尺寸。NIF_GUID 给了就按 GUID 找，没给按窗口和 uID。只改标志指定的字段，状态还要过 dwStateMask。
   按版本 4 的 NIF_SHOWTIP 决定要不要显示普通提示。NIF_INFO 记一句，不记正文，不请 Mac 发通知。
   窗口撤了删它的图标，进程退出由系统收走菜单栏按钮。每次新加给个新号，删完又加，排着的旧点击不会落到新图标上。
3. 文档「GetBitmapBits」「ICONINFO」「DrawIconEx」：取颜色和透明度，没 alpha 时用 AND 掩码，单色图另有 XOR。
   颜色先乘透明度再缩放，透明边缘按相邻笔画的明暗衬一点白或黑。NSImage 用 36×36 像素、18×18 点。锁里取快照，
   放锁后交主线程。主线程只接更新的一份，保留没换的按钮。隐藏的撤掉按钮，留着登记。
4. [NSControl](https://developer.apple.com/documentation/appkit/nscontrol) 的 sendActionOn: 收左右键松开，
   NSEvent.clickCount 认第二下。把按钮下沿中点换成 Windows 屏幕坐标，交给原来的输入线程。台子走同一条路。
   一次动作投按下和松开，双击第二下用 WM_LBUTTONDBLCLK。3、4 在左、右松开后分别补 NIN_SELECT、WM_CONTEXTMENU。
   和借来的 explorer/systray.c 的消息次序相容，真机记录还没有点击行，需再核对。0、3 的 wParam 是整个号，lParam 是通知；
   4 的 wParam 低高字是 x、y，lParam 低高字是通知、号的低 16 位。
5. 文档「SetForegroundWindow」「TrackPopupMenu」：记下最后收到输入的程序、更新 GetCursorPos，菜单仍由程序自己弹。
   点在菜单外照原来的鼠标捕获收。点进别的 Mac 程序没有这一下，applicationDidResignActive 叫原菜单循环结束，
   由主人线程自己收，输入线程不调窗口过程。
6. 0320 的壳用 LSUIElement，单有菜单栏按钮用 Accessory，转 AppKit 事件循环。托盘菜单不触发程序坞图标。
   显示正式窗口才转 Regular，显示过再藏起来保留原来的程序坞图标。run.rs 从进程开始就 count_me_in，
   只有自己声明是系统后台进程的才 step_back，藏窗口不影响这把锁。0324 试关后或开始就只剩托盘，
   Cmd-Q 到此为止，不算一次拒绝。注销、停环境不改。

## 边界

只认本进程登记、本进程接通知的图标。不同进程给同一 GUID 登记、用别的进程的窗口收、任务栏重建广播、拖动和悬停通知没做。
只接 1、16、24、32 位图，宽高各限 1024。借来的发送方按整幅对齐，行宽没对齐的窄图可能少最后几行。
[Shell_NotifyIconGetRect](https://learn.microsoft.com/en-us/windows/win32/api/shellapi/nf-shellapi-shell_notifyicongetrect)
在借来的 shell32 里直接答 E_NOTIMPL，不经过这条路。依赖它定位、又不读通知坐标或 GetCursorPos 的程序仍可能弹错地方。
