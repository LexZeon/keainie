# 0354 窗口还原、拖动和滚动条的消息次序

- 日期 2026-12-27
- 状态 试做

## 依据

真 Windows 2025 [原卷](../../tools/nt-answers/window/windows-2025.tsv)里，`zn_closewindow` 和 `zn_showmin` 的活动窗口、焦点和标志相同，`zn_min` 换了活动窗口。
`state_max_4` 从最大化回平常，`state_maxmin_4` 从最小化回最大化。微软「ShowWindow」「WINDOWPLACEMENT」区分命令和下次还原目标。
`zn_min`、`zn_under_min`、`zn_owner_min`、`zn_create_min` 还能分清两条 WINDOWPOS 消息里报的是谁。
`zn_grip`、`zn_own_caption` 各有开、关整窗拖动的两份记录。`ba_ctl_drag` 里 0137 是父窗口收到的 WM_CTLCOLORSCROLLBAR，h5、h4、h8 分别是跟踪、落点和结束。
`msgbox_ync`、`msgbox_retry`、`msgbox_enter` 的默认编号分别是 7、5、2。单独一个确定按钮的 `msgbox_ok`、`msgbox_ok1`、`msgbox_long`，按钮编号是 2，默认编号和点按钮或关闭窗口的结果都是 1。

## 决定

- 补丁 0515 在 user32 把 CloseWindow 交给 SW_SHOWMINIMIZED，原来的 SW_MINIMIZE 继续让出前台。
- 补丁 0516 在消息框选默认按钮时发 DM_SETDEFID，让默认编号和按钮外框一起变。MB_OK 在排好按钮后才改控件编号，结束时把关闭结果还给 IDOK。只动 MessageBox 的处理。
- 最大化本身由样式表示。另记从最大化最小化过，SW_RESTORE 和 SW_SHOWNOACTIVATE 从最小化回来时才据此选择。设置位置时保留当前最小化、最大化的实际位置。被程序限制大小的最大化窗口要核对四条边才算盖满。
- 最小化沉底前向第一扇窗口报告原上邻。创建时就最小化的直接报目标。还原到普通窗口时，原窗口还活动或没有活动窗口的先报原位。只在问程序时换这个字段，程序改了次序仍按它的答复摆。
- 微软「SystemParametersInfoW」的整窗拖动开关只记在当前进程。Mac 桌面沿用跟手的默认值，无窗口桌面沿用原卷 zm_metrics 的关闭值。两种都逐步问矩形，开着才逐步摆，松开再摆一次。开关不改 AppKit 的原生标题栏或系统偏好。
- 滚动条控件只换按下样子时用上次的槽色。拖动先报位置再问颜色，结束前还要画落点。只存颜色，销毁就丢掉。回调不持滚动条表的锁。

## 边界

关闭整窗拖动时还没有虚框。贴靠、最大化拖回、改写矩形后下一拍的基准和对话框的特殊次序见[待答题](../research/questions-for-windows.md)。
[对答记录](../research/hands.md)保留仍不一致的行数。没据一个显示器的高度固定贴靠规则。
