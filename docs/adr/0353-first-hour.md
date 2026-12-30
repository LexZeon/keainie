# 0353 头一小时，拖进来的文件、原生窗口和安装图标

- 日期：2026-12-27
- 状态：试做。依第一性 1、2，先处理[第三遍普查](../research/daily.md#第三遍第一次用的头一小时)里会丢稿、拿错文件或做不完的事。
- 适用范围：底座和管理器。没有改借来的 Wine 模块，0500～0509 留空。没有新界面文字。

## 拖进来的稿子

微软 [SetFileTime](https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-setfiletime) 允许程序自己设末次写入时间。
Apple stat(2) 分开给修改时间和文件状态改变时间。以前按文件号、长度和修改时间认领临时稿，等长改写再恢复时间，会把新稿一起收走。

1. [交出临时文件](../../base/crates/host/src/calls/file_drop/content.rs)时用同一次查询记本地记录和强退凭据。
   [真机 dragreal](../../tools/nt-answers/dragreal/windows-2025.tsv) 的 Enter 已能取文件表，后来拒收也一样。Mac 文件承诺兑现后，在第一次回调前只登记接到的文件，放下时不重记。纯图片仍在松手写好后登记。[误删复现和验收](../research/drop-enter.md)。
   Apple link(2)、stat(2)。正常退出和强退后的[清理](../../base/crates/host/src/files/remains.rs)共用八项记录，另比设备号、创建时间和状态改变时间。只收本用户、只有一个名字的普通文件，多名或改过权限的宁可留下。[两条路径对照](../research/drop-cleanup.md)。
   旧六项凭据没有状态改变时间的秒和纳秒，核不准就留稿。逐件收完后，按 Apple fstat(2)、unlinkat(2) 再核对一直开着的原目录，只收原来的空目录。
   没有逐字节比较，时间分辨率不足、检查后又写入或换名仍有风险。留下的在环境的临时目录里。
2. 微软 [DROPFILES](https://learn.microsoft.com/windows/win32/api/shlobj_core/ns-shlobj_core-dropfiles)、
   [IDropTarget::DragEnter](https://learn.microsoft.com/windows/win32/api/oleidl/nf-oleidl-idroptarget-dragenter)、
   真机 [NtQueryAttributesFile/other_case_sensitive](../../tools/nt-answers/windows32/windows-2025.tsv)。
   反查盘符得到的字串不能证明程序会打开哪一份。已有盘在交悬停文件表前，所有盘在放下时，按程序的路径规则再找一次。
   [路径](../../base/crates/host/src/calls/file_drop/paths.rs)被同名挂载遮住、失效或不能对应原路径，整批不交。
   仍到松手时才给新盘。面板没有悬停，沿用 [0350](0350-file-panels.md) 的最终检查，另存为仍可给尚不存在的文件名。
   这一步核对路径，不能锁住用户之后移走或换掉的文件。

## 拉大窗口

Apple [NSWindow.didResizeNotification](https://developer.apple.com/documentation/appkit/nswindow/didresizenotification)、
[contentRect(forFrameRect:)](https://developer.apple.com/documentation/appkit/nswindow/contentrect(forframerect:))。
微软 [SetWindowPos](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-setwindowpos)、
[WM_SIZE](https://learn.microsoft.com/windows/win32/winmsg/wm-size)，真机 [Window/resize 和 resize_detail](../../tools/nt-answers/window/windows-2025.tsv)。

沿用 [0339](0339-per-monitor-dpi.md) 的消息队列。移动或改变尺寸都交完整内容区，连续同窗只留最后一份，不跨别的消息合并。
[窗口线程](../../base/crates/host/src/calls/dpi.rs)按自己的倍数换算原点和大小，补回外框。只有能调大小的普通窗口采用尺寸变化。
不换前台和叠放顺序，放开窗口表后走原来的尺寸限制、客户区计算和窗口消息。原生已经摆到的同一矩形不重复设置样式和位置，
程序改了矩形仍照程序的摆。没有模拟整段鼠标拖边循环，也没把进入 Mac 全屏当成 Windows 最大化。

## 装完找程序

- 微软 [MS-SHLLINK](https://learn.microsoft.com/openspecs/windows_protocols/ms-shllink/) 2.1.1、2.5.4，
  [KNOWNFOLDERID](https://learn.microsoft.com/windows/win32/shell/knownfolderid)，真机
  [CreateProcess/env_default_user](../../tools/nt-answers/windows32/windows-2025.tsv)。
  [读快捷方式](../../crates/keainie-core/src/lnk.rs)只在没有 IDList、LinkInfo、相对路径和 MSI 描述符时补环境块目标。
  先读固定区内以零结尾的 UTF-16，无宽串时只收纯 ASCII。坏块、重复目标不拼凑。
  底座建图标、直接打开环境内快捷方式都按底座自己的 USERPROFILE、APPDATA、LOCALAPPDATA、PUBLIC 等已知前缀展开，参数不动。
  用户目录与 nt/start::default_environment 对齐，目前固定。多种路径同时出现的优先级待 [firsthour.c](../../tools/nt-answers/firsthour.c) 回答。
- 微软 [Uninstall Registry Key](https://learn.microsoft.com/windows/win32/msi/uninstall-registry-key)，真机
  [Reg/spell_other](../../tools/nt-answers/regshare/windows-2025.tsv)。登记值保留首次写入的大小写。
  [扫描导出的卸载命令](../../crates/keainie/src/shortcuts.rs)时，只对完整值名忽略 ASCII 大小写。程序和参数都相同才过滤。
  不执行登记的命令，不改 App 里按环境卸载的范围。

## 后来（2026-12-29）交付时认小稿正文

按第 1 条和 Apple mmap(2)、pread(2)，共享映射改一个字节，清理时八项和写入事件有时都看不出来。
[定点回放](../research/drop-mapped.md)中两路各丢了 24 份。现在对本地 1～65536 字节的普通稿，
交付时取 64 位校验值，内存和 pending-1 共用。八项之前加 `d1:`、16 位十六进制和一个空格，正文不写入凭据。
正常退出和重开先核校验值，移开后再比正文。旧八项小稿和取不到校验值的小稿都保留。
空稿、大稿仍按原八项处理。校验值碰撞、最终核对后再写或换件仍可能丢稿。

## 后来（2026-12-29）核对到 1 MiB

按第 1 条和 Apple pread(2)，[跨过 64 KiB 后的定点回放](../research/mapped-blocks.md)里，正常和凭据清理各错 9 组。
本地可读普通稿从 1 字节到 1 MiB 都核正文。仍用 d1，每 65536 字节向同一个校验器写一次，末块只写实际字节。
小稿的凭据不变。清理时先对交付校验值，移开前后逐块比原文。只有旧八项的 65537～1048576 字节稿也留下。
超过上限仍按八项处理。上限是限制本地读量的取舍，无法排除校验碰撞和最后核对后才写入。
