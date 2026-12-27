# 伪控制台第三轮（B152）

依据 [第二轮](conpty2.md) 和仓库里的 Windows Server 2025 答案。这轮用无窗口底座实测了同名 DLL 的选择、带子进程的伪控制台和切屏重画。还没验图形终端的窗口。AF_UNIX 在绑定时被沙盒拒绝，不能断言 10057 已解决。

## 请再问真 Windows

在可写目录运行以下三份，保留完整输出、系统版本、位数和系统语言。每份都不带参数。编法以 64 位为例，32 位把工具前缀换成 i686。

```sh
nice x86_64-w64-mingw32-gcc -O2 -static afunix.c -o afunix.exe -lws2_32
nice x86_64-w64-mingw32-gcc -O2 -static sysmessage.c -o sysmessage.exe
nice x86_64-w64-mingw32-gcc -O2 -static -municode ptyvt2.c -o ptyvt2.exe
```

- [afunix.c](../../tools/nt-answers/afunix.c) 保留原题。另问对面还在时带地址接、先关再带地址接、先关再不带地址接。接到以后问读到几个字节、对端的地址长度和地址族、有没有路径、进程号是否还在。接失败就没有后面那三问。
- [sysmessage.c](../../tools/nt-answers/sysmessage.c) 问 0～20000 的系统消息。请给英语系统的一份，便于比较长度。没印正文。
- [ptyvt2.c](../../tools/nt-answers/ptyvt2.c) 问切屏前后颜色、隐藏、反色、下划线、表情和组合字符，另问带零宽连接符的表情。管道按十六进制给，能看出切回时重画用了哪些转义。输入问普通鼠标、拖动、空移、滚轮、关闭鼠标输入、括号粘贴和原样模式。每批尾巴是 z，防止没有鼠标事件时错位。请核对标记是否还在、正文里的方向键序列有没有变成按键、鼠标坐标与各标志。输入批次和切屏输出会受调度影响。

## 一、同名的 conpty.dll

依据 [portable-pty 的调用](https://github.com/wezterm/wezterm/blob/main/pty/src/win/pseudocon.rs)、[node-pty 的调用](https://github.com/microsoft/node-pty/blob/main/src/win/conpty.cc)和[接口声明](https://github.com/microsoft/node-pty/blob/main/src/win/conpty.h)。前者按文件名取三个不带前缀的入口，后者可以按完整路径取带 Conpty 前缀的入口。这个名字是微软可再分发的系统组件，创建、改大小和关闭与系统里那份是同一套接口。底座有自己的控制台服务端，不能把 HPCON 再交给另一套没有公开说明的驱动协议。

依据 [DLL 搜索顺序](https://learn.microsoft.com/windows/win32/dlls/dynamic-link-library-search-order) 和借来的 Wine ntdll/loader.c。find_dll_file 对裸名先找已载入模块、KnownDlls，再按搜索目录开文件。给完整路径会直接走 open_dll_file。Wine 的 unix/loadorder.c 在底座的这条路上不起作用。只加 KnownDlls 会漏掉全名。

底座在两条路共用的 NtOpenFile 识别 open_dll_file 要的读和执行权限、同步非目录选项。只按末段文件名、不分大小写，转向只读挂载的 system32 或 syswow64。普通读写仍是原文件。这个策略是底座为互操作作的选择，传相同权限和选项自行调用 NtOpenFile 也会命中。没有按程序名或所在目录分支。

[conpty.c](../../base/dlls/conpty.c) 和 [conpty.def](../../base/dlls/conpty.def) 是 MIT。沿用 dlls/build.sh 的两种位数和内置标记，pack.sh 检查两份。只比给定 DLL 的导出表，用 objdump -p 提取名字和序号。

```text
target-cx/dll/i386-windows/conpty.dll 14 ordinals and names True
target-cx/dll/x86_64-windows/conpty.dll 14 ordinals and names True
```

六个核心名字直接转发给 kernel32。依据 [ReleasePseudoConsole](https://learn.microsoft.com/windows/console/releasepseudoconsole)，补丁 0069 让创建者交出 Reference，保留改大小和关闭所需的句柄。只有最后一份连接消失，底座才排完输出离开。给定的旧 kernel32 没有 Release，桥接入口在旧版答 E_NOTIMPL。Clear 的两个名字、AsUser、Pack、Reparent、ShowHide 也只答 E_NOTIMPL。ClosePseudoConsoleTimeout 调普通关闭，未实现单独时限。没有补继承光标等额外标志。

给定 Wine 只有几个源码子目录。0069 用 patch --dry-run -F0 -p2 核过，没重编 Wine，没验 Release 的执行结果。

```text
patching file 'kernel32/kernel32.spec'
patching file 'kernelbase/kernelbase.spec'
patching file 'kernelbase/console.c'
```

用 conpty.c 的临时变体，在程序旁放内容为 broken 的同名文件，分别 LoadLibraryW 打开 CoNpTy.DlL 和 C:\conpty.dll。比较两套 GetProcAddress 和 kernel32 的三个地址，创建传 7，改大小走带前缀的入口。两种位数各 19 行都和原题真机答案一致。下面是节选。

```text
forwarded=6
CreatePseudoConsole	00000000
ResizePseudoConsole	00000000
关闭后等待和退出码	0 0000002a
改后	100x32 窗口100x32
Ctrl-C	0
关闭事件	2
读断的错误	109
END
```

## 二、AF_UNIX 的 accept

依据微软 [AF_UNIX comes to Windows](https://devblogs.microsoft.com/commandline/af_unix-comes-to-windows/) 和 [accept](https://learn.microsoft.com/windows/win32/api/winsock2/nf-winsock2-accept)。借来的 ws2_32/socket.c 在同时给了地址和长度时还要 getpeername，失败就关掉新套接字。底座原先已在 accept 时取地址，但 Address::from_mac 只解 IPv4、IPv6。即使对面没关，未绑定路径的本地客户也会丢掉地址，后续查询就答 10057。先关是否另有影响还要实测。

现在把无名本地对端和没连上分开，沿用接到时的 peer 缓存。只交 AF_UNIX 那两个字节，确切长度等真答案。已有的用户、环境和进程身份检查保留。还原不了已绑路径的客户名时也只给地址族，绝不交出 Mac 私有短名。身份取不到仍会失败。

题的两种位数都编了。64 位这一次完整标准输出如下。第一次绑定失败后，题自己继续问清理和长路径，未另跑绑定。原来的 17 行只有 8 行到达，程序退出 0 不能当通过。没验监听、互传、先关再接或跨进程。

```text
socket	1 0
未连接查进程	0 10045 字节0 本进程0
路径不存在时连接	0 10061
bind	0 10013
关闭后文件在	0
关闭后连接	0 10061
已有普通文件	0 10048
路径太长	0 10013
END
底座：绑定本地套接字：Operation not permitted (os error 1)
```

## 三、系统消息

依据 [FormatMessageW](https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-formatmessagew)，用 FROM_SYSTEM、IGNORE_INSERTS、ALLOCATE_BUFFER 和语言 0。每行从左边的编号起，正数是返回的 UTF-16 单元数，零表示调用没有返回文字，星号后是重复次数。每行最多 64 段，最坏 313 行加 END。两种位数各 13 行，逐字相同。解开每一段核对起号和总数，下面是底座返回零的全部号段。包括 Windows 可能也没定义的号码，不能全算缺陷。

```text
ids 20001 present 757 missing 19244 10057 0
35 37 40-49 73-79 81 90-99 115-116 163 165-166 168-169 171-172 175-179 181 184-185 204 211
213 217-229 235-239 241-253 256-258 260-265 268-274 279-281 283-287 289-297 302-316 318-486
488-533 537-993 1000 1023-1050 1084-1099 1133-1139 1143-1149 1174 1182-1199 1255-1299 1339
1399 1462-1499 1504-1600 1642-1699 1729 1731 1738 1776 1833-1897 1930-2220 2222-2249
2251-10003 10005-10008 10010-10012 10015-10021 10023 10025-10048 10050-10053 10055-10060
10062-11000 11005-20000
```

10057 在 10055～10060 内。借来的 kernelbase/locale.c 的 get_message 在 FROM_SYSTEM 下调 RtlFindMessage，查的是 kernelbase 自己的 RT_MESSAGETABLE。Makefile.in 用 winerror.mc，其中 10054 的下一项就是 10061。真机有而底座没有的号，建议先查这张表。这轮没补文字，没从 Windows 复制消息。

## 四、重画和输入

依据微软 [Console Virtual Terminal Sequences](https://learn.microsoft.com/windows/console/console-virtual-terminal-sequences) 和 [ptyvt 的真机答案](../../tools/nt-answers/ptyvt/windows-2025.tsv)。读 CHAR_INFO 仍给最近的十六色，表情的两格仍答 fffd、fffd，组合重音自己占一格。重画另记原码点、前景和背景的 RGB 或索引。移动、插删、改大小和存取光标一起带走相应的属性。只改字不丢原色，只写属性时清掉被替换的扩展色。反色和下划线原有的 4000、8000 两位照用，隐藏和取消隐藏按 ECMA-48 的 SGR 8、28 保存。还没有按整个字形簇计算宽度，零宽连接符和多重组合的格子规则留给真机。

依据 [XTerm Control Sequences](https://invisible-island.net/xterm/ctlseqs/ctlseqs.html) 的 Mouse Tracking 和 Bracketed Paste Mode、微软 [SetConsoleMode](https://learn.microsoft.com/windows/console/setconsolemode) 和 [MOUSE_EVENT_RECORD](https://learn.microsoft.com/windows/console/mouse-event-record-str)。1000 收按放，1002 加拖动，1003 加空移，1006 用十进制坐标。旧编码三个字节在解 UTF-8 之前收齐。ENABLE_MOUSE_INPUT 关时不排鼠标事件。只接前三键和竖向滚轮。2004 开时，普通模式只拿括号内文字，正文里的转义不当快捷键，原样模式保留括号。微软的转义表没列全这些扩展。终端一侧按上述协议实现，真 Windows 送给程序的精确记录、修饰键、旧格式多键松开和 SGR 8 读回属性还要对答案。

ptyvt2 两种位数在本机的管道和记录相同。下面把管道十六进制还原成 UTF-8，取 OTHER 后到下次清行前的部分，ESC 写作 `\x1b`。第一行是动格子前，第二行是改后。底座原来已经保留了 e 和重音。

```text
'\x1b[0m\x1b[2J\x1b[1;1H\x1b[0;30mA\x1b[0;30;105mB\x1b[0;105mC\x1b[0mDHV\x1b[0;4;7mU\x1b[0;4mL\x1b[0mN\x1b[0m�\x1b[0méZ\x1b[0m\x1b[1;15H\x1b[?25h'
'\x1b[0m\x1b[2J\x1b[1;1H\x1b[0;30;38;2;12;34;56mA\x1b[0;30;105;38;2;12;34;56;48;5;201mB\x1b[0;105;48;5;201mC\x1b[0mD\x1b[0;8mH\x1b[0mV\x1b[0;4;7mU\x1b[0;4mL\x1b[0mN😀éZ\x1b[0m\x1b[1;15H\x1b[?25h'
```

下面是本机事件节选。鼠标四项依次是坐标、按钮、修饰位、事件标志。

```text
普通按放	4 鼠4,3/1/0/0 鼠4,3/0/0/0 1/5a/7a/0 0/5a/7a/0
按着移动	5 鼠4,3/1/0/0 鼠5,3/1/0/1 鼠5,3/0/0/0 1/5a/7a/0 0/5a/7a/0
空移滚轮	5 鼠6,7/0/0/1 鼠6,7/780000/0/4 鼠6,7/ff880000/0/4 1/5a/7a/0 0/5a/7a/0
关鼠标输入	2 1/5a/7a/0 0/5a/7a/0
括号粘贴	7 1/0/61/0 1/0/1b/0 1/0/5b/0 1/0/41/0 1/0/62/0 1/5a/7a/0 0/5a/7a/0
```

## 回归和限制

在工作目录的 target-cx 下离线构建，nice、四个作业，关闭增量和 dev、test 调试信息。给定运行时的文件用硬链接另排目录，另加自编的两个 conpty.dll。用新编 x86_64 调试版底座、给定的三个 .so 和 ntdll.dll，带 --ntdll-start、KEAINIE_BASE_HEADLESS=1、独立 KEAINIE_HOME 和 KEAINIE_BASE_HOME、单显示器、en-US。最初没带 --ntdll-start 的临时题报「还没做：有线程局部变量（TLS）的程序」。

conpty、ptyscreen、ptyvt、conptystd 对仓库里各自的 windows-2025.tsv。去掉换行差异，比较所有行，最后另查 END。以下依次是本机行数、真机行数、相同行数、有没有 END。dyn 是上面的 DLL 变体，另去掉它自己的 forwarded 行。conptystd 两种位数都只有同一处不同，和第二轮一样，保留这行。

```text
dyn x86_64 19 19 same 19 True
conpty x86_64 19 19 same 19 True
ptyscreen x86_64 58 58 same 58 True
ptyvt x86_64 107 107 same 107 True
conptystd x86_64 24 24 same 23 True
-PtyStd/console/quiet/inherit	没写
+PtyStd/console/quiet/inherit	CCC 81x26 437 437 1
dyn i686 19 19 same 19 True
conpty i686 19 19 same 19 True
ptyscreen i686 58 58 same 58 True
ptyvt i686 107 107 same 107 True
conptystd i686 24 24 same 23 True
-PtyStd/console/quiet/inherit	没写
+PtyStd/console/quiet/inherit	CCC 81x26 437 437 1
```

根工作区和 base 都跑了 fmt --all --check 和 clippy --all-targets --locked --offline -j 4 -- -D warnings。base 另分别显式指定 aarch64-apple-darwin、x86_64-apple-darwin。下面是检查脚本记的退出码。

```text
rootfmt.log=0
rootcl.log=0
basefmt.log=0
basecl.log=0
armcl.log=0
xcl.log=0
```

base 下跑 cargo test --all --lib --no-fail-fast --target x86_64-apple-darwin。依次为 base-host、base-nt、base-pe。

```text
test result: FAILED. 509 passed; 79 failed; 5 ignored; 0 measured; 0 filtered out; finished in 18.88s
test result: ok. 949 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 8.53s
test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
```

本机架构另外跑了 base-nt、base-pe 的单测和集成测试（共 975 项通过，3 项忽略），base-host 的库测试排除上述失败涉及的网络、进程通信、通知和系统查询等组。没有跑会直接建 Mac 窗口的集成测试，也没跑全仓 CI。最后小改无名地址的解析、粘贴和鼠标判断后重跑了格式、Clippy、两种位数的终端题和 x86_64 定向单测。以下第一行是本机架构筛过的 base-host，后两行是最终定向测试。

```text
test result: ok. 450 passed; 0 failed; 4 ignored; 0 measured; 72 filtered out; finished in 49.62s
test result: ok. 21 passed; 0 failed; 0 ignored; 0 measured; 572 filtered out; finished in 2.01s
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 948 filtered out; finished in 0.00s
```

沙盒拒绝调优先级，nice 仍启动了后面的命令。跨进程放句柄被拒，32 位还见到第二轮已有的 NtFsControlFile 提示。没有提权。下列是原输出节选。

```text
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
底座还没做这个系统调用的这种用法：NtFsControlFile（0x39）
called `Result::unwrap()` on an `Err` value: Status(3221225506)
called `Result::unwrap()` on an `Err` value: Os { code: 1, kind: PermissionDenied, message: "Operation not permitted" }
```

x86_64 库测试的 79 项失败中，net 27 项答 C0000022，peer 和 adapters 里有权限错误和等不到就绪的断言。watch 31 项、kern.boottime、剪贴板和进程时间等失败不能全部归因于沙盒。时间题实录为 `13183832 和 549327370`，原因未定。以下逐项列出。

```text
test adapters::tests::only_a_table_that_changed_is_told ... FAILED
test adapters::tests::our_own_sockets_are_listed_once ... FAILED
test adapters::tests::waiting_can_be_called_off ... FAILED
test calls::system::tests::the_mac_answers_make_sense ... FAILED
test cocoa::pasteboard::tests::other_programs_hear_what_is_said ... FAILED
test cocoa::pasteboard::tests::what_is_written_is_read_back ... FAILED
test net::tests::a_connection_the_other_side_has_taken_is_usable_at_once ... FAILED
test net::tests::a_datagram_receive_without_room_waits_for_one ... FAILED
test net::tests::a_datagram_socket_that_stopped_receiving_says_so ... FAILED
test net::tests::a_poll_over_before_it_joined_leaves_nothing_behind ... FAILED
test net::tests::a_poll_waits_for_the_first_thing_and_times_out ... FAILED
test net::tests::a_port_that_opens_late_is_reached ... FAILED
test net::tests::a_reset_is_remembered_unless_the_end_was_read ... FAILED
test net::tests::a_waiting_receive_ends_when_data_comes_and_an_early_one_at_once ... FAILED
test net::tests::accepting_someone_already_gone_still_tells_who_it_was ... FAILED
test net::tests::an_event_is_told_once_until_the_program_reads ... FAILED
test net::tests::big_sends_are_taken_whole ... FAILED
test net::tests::cancelling_takes_only_the_one_asked_for ... FAILED
test net::tests::closing_ends_what_was_waiting ... FAILED
test net::tests::closing_sends_the_rest ... FAILED
test net::tests::datagrams_can_be_empty_and_go_to_someone_else_than_the_peer ... FAILED
test net::tests::every_failed_connect_is_told ... FAILED
test net::tests::nobody_listening_is_told_and_can_be_tried_again ... FAILED
test net::tests::options_can_be_set_after_the_end ... FAILED
test net::tests::options_know_their_kind_of_socket ... FAILED
test net::tests::receiving_all_is_for_blocking_streams ... FAILED
test net::tests::sending_to_nobody_succeeds_and_receiving_tells ... FAILED
test net::tests::the_end_is_seen_while_data_is_left ... FAILED
test net::tests::the_peer_is_known_after_the_end ... FAILED
test net::tests::waiting_for_the_first_data_is_cancelled_on_the_listener ... FAILED
test net::tests::waiting_for_urgent_data_does_not_hold_up_the_rest ... FAILED
test net::tests::what_a_child_gets_survives_packing ... FAILED
test net::tests::what_is_left_behind_goes_away ... FAILED
test peer::tests::a_maker_that_dies_never_leaves_only_one_side_connected ... FAILED
test peer::tests::a_pipe_disconnected_there_is_not_offered_here ... FAILED
test peer::tests::a_process_handed_over_keeps_its_exit_code ... FAILED
test peer::tests::a_process_with_a_full_queue_is_still_running ... FAILED
test peer::tests::a_program_that_is_still_starting_is_not_missed ... FAILED
test peer::tests::a_thread_asked_about_while_leaving_tells_the_exit_code ... FAILED
test peer::tests::every_watcher_hears_the_exit_code ... FAILED
test peer::tests::joining_already_says_whether_to_end_together ... FAILED
test peer::tests::lines_to_processes_go_when_they_do ... FAILED
test peer::tests::nobody_is_ended_while_someone_stays ... FAILED
test peer::tests::only_sockets_with_someone_behind_them_are_running ... FAILED
test peer::tests::opening_and_closing_a_process_leaves_nothing_behind ... FAILED
test peer::tests::telling_a_stopped_process_does_not_wait_for_it ... FAILED
test peer::tests::the_waiting_one_hears_only_after_the_client_has_its_end ... FAILED
test times::tests::another_process_is_measured_in_the_same_units ... FAILED
test watch::tests::a_change_of_case_is_a_rename ... FAILED
test watch::tests::a_file_deleted_and_written_again_is_told_every_time ... FAILED
test watch::tests::a_file_set_aside_and_deleted_is_just_gone ... FAILED
test watch::tests::a_flush_tells_what_was_written ... FAILED
test watch::tests::a_folder_on_the_move_is_not_gone ... FAILED
test watch::tests::a_late_old_stream_is_heard_out ... FAILED
test watch::tests::a_mark_no_longer_needed_is_forgotten ... FAILED
test watch::tests::a_mark_numbered_too_late_hides_nothing ... FAILED
test watch::tests::a_moved_folder_is_still_watched ... FAILED
test watch::tests::a_new_stream_that_is_deaf_at_first_misses_nothing ... FAILED
test watch::tests::a_pending_watch_counts_as_a_request ... FAILED
test watch::tests::a_real_folder_tells_what_changed ... FAILED
test watch::tests::a_real_folder_tells_which_time_was_set ... FAILED
test watch::tests::a_rename_in_steps_is_still_one ... FAILED
test watch::tests::a_rename_told_in_halves_around_a_move_is_still_one ... FAILED
test watch::tests::a_rename_told_in_two_halves_is_still_one ... FAILED
test watch::tests::a_stream_that_stays_silent_is_a_loss ... FAILED
test watch::tests::a_young_file_deleted_right_away_is_told ... FAILED
test watch::tests::age_does_not_tell_what_is_new ... FAILED
test watch::tests::an_old_stream_that_never_ends_is_a_loss ... FAILED
test watch::tests::changing_streams_tells_each_thing_once ... FAILED
test watch::tests::closing_sends_every_request_to_the_port ... FAILED
test watch::tests::hundreds_of_folders_share_streams ... FAILED
test watch::tests::late_news_after_a_move_is_not_a_removal ... FAILED
test watch::tests::late_news_from_before_a_move_is_told ... FAILED
test watch::tests::moves_are_told_at_once_and_in_pairs ... FAILED
test watch::tests::news_that_comes_after_the_mark_is_told ... FAILED
test watch::tests::old_streams_do_not_pile_up ... FAILED
test watch::tests::what_happens_during_the_move_is_found ... FAILED
test watch::tests::what_only_the_new_stream_heard_is_told ... FAILED
test watch::tests::what_was_done_before_is_not_told ... FAILED
```
