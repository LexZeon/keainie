# 伪控制台第四轮和系统消息（B152）

依据[第三轮](conpty3.md)留下的三道题和 Windows Server 2025 的回答。两种位数的 ptyvt2 各对上 15 行，全对；afunix 29 行，全对（沙盒外跑的）。系统消息多了 822 条。AF_UNIX 做了提前接收和身份核对，沙盒里没跑通路径绑定。没有测真窗口。

## 请再问真 Windows

- 用 [ptyvt2.c](../../tools/nt-answers/ptyvt2.c) 和同目录的 ptydrive.h 重新编译，不带参数运行。请给「开鼠标」「关鼠标」「原样开鼠标」三行。依次问连设两次相同模式、关闭、带原样输入再开，各有几条 `ESC[?1003;1006h` 和 `ESC[?1003;1006l`。题里用 M0、M1、M2 分段，若答「没有分界」，请附系统版本和位数。旧的十六进制管道行已删，下面这三行只是底座的输出。

```text
开鼠标	开1 关0
关鼠标	开0 关1
原样开鼠标	开1 关0
```

- 523、525、1940、2253 在真机有字，手边的头文件没有核实到这些号的含义。请给对应的公开符号名或用自己的话说含义，不要抄系统原文。
- 若要继续核对颜色，请问 256 个索引各自写成前景色后，ReadConsoleOutputW 的属性低四位是什么。当前两道题还不足以推定整张表。

## 鼠标、粘贴和属性

依据 [ptyvt](../../tools/nt-answers/ptyvt/windows-2025.tsv)、[ptyvt2](../../tools/nt-answers/ptyvt2/windows-2025.tsv) 和微软《SetConsoleMode》。原题的管道末尾按顺序有 1003;1006 开、关，2004 开，1003;1006 再开，1000;1006 开、关，2004 关。现在开鼠标且没开快速编辑时向终端要全移动和 SGR。程序写的跟踪模式另记，进入原样输入才送，重复设同一模式不重发。程序接管后照发它的开关。初版在接管前后多关开了一次，计数题第三行答过「开2 关1」，改后两种位数都如上。

依据「普通按放」「空移滚轮」「关鼠标输入」。CSI M 自己结束，后面三字节按普通输入解。SGR 报告到达就排队，滚轮一格的高字为 0080 或 ff80。括号粘贴不再切换解析方式，普通模式的两个未知 CSI 被吞掉，里面的上箭头仍是键。原样模式只把转义序列拆成虚拟键为零的按下，普通字仍有松开。单独 Esc、大写字母的 Shift 和代理对沿用 ptyvt 的记录。以下摘自 32 位结果。

```text
空移滚轮	5 鼠6,7/0/0/1 鼠6,7/800000/0/4 鼠6,7/ff800000/0/4 1/5a/7a/0 0/5a/7a/0
关鼠标输入	4 鼠9,10/2/0/0 鼠9,10/0/0/0 1/5a/7a/0 0/5a/7a/0
括号粘贴	8 1/41/61/0 0/41/61/0 1/26/0/100 0/26/0/100 1/42/62/0 0/42/62/0 1/5a/7a/0 0/5a/7a/0
原样粘贴	21 1/0/1b/0 1/0/5b/0 1/0/32/0 1/0/30/0 1/0/30/0 1/0/7e/0 1/0/61/0 0/41/61/0 1/0/1b/0 1/0/5b/0 1/0/41/0 1/0/62/0 0/42/62/0 1/0/1b/0 1/0/5b/0 1/0/32/0 1/0/30/0 1/0/31/0 1/0/7e/0 1/0/7a/0 0/5a/7a/0
```

依据微软《Console Virtual Terminal Sequences》的扩展色、Campbell 配色和两题的读回值。只在 Campbell 里比 RGB 距离会把纯红、纯蓝选成暗色。这里同时与旧表和 Campbell 比，取距离最近的属性号。这是近似，尚未验证其他颜色。ptyvt 的 4:3 不加 8000，反色粗体仍是 400f。ptyvt2 的 U、L 重画有下划线，读回只有 4007、0007。SGR 4、24 改重画信息，直接写入的 CHAR_INFO 属性位仍留给程序。

```text
切回	1 光标14,0 色7 0041/0000 0042/00d0 0043/00d7 0044/0007 0048/0007 0056/0007 0055/4007 004c/0007 004e/0007 fffd/0107 fffd/0207 0065/0007 0301/0007 005a/0007
连字	1 光标10,0 色7 0051/000b fffd/0107 fffd/0207 200d/0007 fffd/0107 fffd/0207 0061/0007 0301/0007 0308/0007 005a/0007 0020/0007 0020/0007 0020/0007 0020/0007
```

## AF_UNIX

依据 [afunix 的真机记录](../../tools/nt-answers/afunix/windows-2025.tsv) 和 Mac 的 unix(4)、accept(2)。客户先关，Windows 仍能接，读到零，问名得 110 字节，进程号没有变。Mac 断开后即便能查用户，也不能只凭同一用户认定是同一环境。

现在 connect 返回前通知监听者，把能接的连接先接进队列，连同无名地址和进程号保存。同进程按占位文件的设备号和 inode 找监听端，跨进程沿用底座的进程通信，只发这两个数。通知不提供身份。两端照旧核对 getpeereid、LOCAL_PEERPID 和本环境的进程表。程序流里没有插入认证字节。发通知前放掉客户的锁，查完监听表再拿监听端的锁。

提前接收每个监听端最多排 128 条。跨进程通知的收发超时各 200 毫秒。队满、通知不通或服务端没及时处理时，仍可能要到程序 accept 才能取身份。那时若已取不到就拒绝。这个限制保留了不同环境间的隔离。

单测用同进程的一对本地流，排队、关客户、取队首，核对身份、无名地址、读到零。它没有覆盖命名监听、跨进程通知及异用户拒绝。实际 afunix 两种位数均在 bind 答 10013，后面只有清理和长路径等题。与上轮沙盒拒绝绑定的结果一致，本次没有得到 bind 的 Mac 错误明细，没换路径重试。两份标准输出相同。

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
```

## 系统消息

依据微软《FormatMessageW》《System Error Codes》《Network Management Error Codes》《Windows Sockets Error Codes》和 [sysmessage 真机回答](../../tools/nt-answers/sysmessage/windows-2025.tsv)。原答案每个号的长度转成 0 或 1 再合并连续相同的值，解开核过全部 20001 位。题也这样印。只在真机有字、原底座没有、能查到含义的号上写英文短句。编号对照 Wine 和 mingw-w64 的 winerror.h，网络管理号另对 lmerr.h。FACILITY 常量不是消息号。没有取 Windows 消息正文。

[0075 补丁](../../base/wine-patches/0075-kernelbase-system-messages.patch)改的是借来那份 kernelbase 的 winerror.mc。给定目录没有完整 Wine 构建树。本次在两份副本用 `patch -F0 -p1` 应用补丁。MinGW windmc 直接编全表在原有 HRESULT 段的 Facility=Null 报语法错。于是只编直至 11033 的普通号部分，两次分别用 i686、x86_64 的 windmc -U。按 PE 格式把新编的消息合入给定 Wine DLL 的英语 0409 消息表，原有条目和高号保留。另写只读节，更新 RT_MESSAGETABLE 数据入口和映像大小，重读核对每项。原表的 762 项含五个高号，0～20000 内原有 757 项。没有重编 Wine 的 C 代码，也没验其他语言或 Wine 自己的 wmc。两份 DLL 在本工作目录 `target-cx/4/rt/lib/wine/{i386,x86_64}-windows/kernelbase.dll`，没有放进仓库。

```text
original 762 compiled 1579 added 822
original 762 compiled 1579 added 822
```

用新 DLL 分别跑 [sysmessage.c](../../tools/nt-answers/sysmessage.c)。每种位数的首行依次给出真机、原底座、本次的消息总数，接着是新增数和意外增删的号。分段行依次给出起号、末号、真机数、原底座数、本次数、新增数、尚缺的号。新增集合逐号等于补丁的编号集合。两段套接字号全部相符。范围外没有补齐，全表还差 2915 条。

```text
x86_64 4494 757 1579 added 822 unexpected []
0 1000 691 199 689 490 [523, 525]
1001 2300 801 545 799 254 [1940, 2253]
10035 10112 52 3 52 49 []
11001 11033 33 4 33 29 []
i686 4494 757 1579 added 822 unexpected []
0 1000 691 199 689 490 [523, 525]
1001 2300 801 545 799 254 [1940, 2253]
10035 10112 52 3 52 49 []
11001 11033 33 4 33 29 []
```

另用临时题在 FormatMessageW 返回零时立即取 GetLastError。以下是编号、返回长度和失败时的错误码，成功的第三列记零。两种位数输出相同。18422 个空号都答 317。

```text
523 0 317
525 0 317
1940 0 317
2253 0 317
10057 36 0
10072 0 317
11033 39 0
empty 18422 other-than-317 0
END
```

## 无窗口回归

在工作目录用 nice、四个作业、离线锁定依赖，关闭增量和 dev、test 调试信息，CARGO_TARGET_DIR 为 target-cx。题用两套 mingw-w64-gcc -O2 -static 现编，五份控制台题带 -municode，afunix 带 -lws2_32。x86_64 调试版底座带 --ntdll-start，给定的运行时用硬链接另排，两个 kernelbase.dll 单独生成。KEAINIE_BASE_HEADLESS=1，KEAINIE_HOME、KEAINIE_BASE_HOME 和 TMPDIR 都在新建的 target-cx/4 下，单显示器、en-US。

下面依次是本机行数、真机行数、同位置相同行数和是否有 END。ptyvt2 那时跳过三条待问，后来问到了，全对。afunix 提前跳过一段，后面的行错位，不能用退出码判通过。conptystd 仍是原来那一行不同。

```text
conpty x86_64 19 19 same 19 True
conptystd x86_64 24 24 same 23 True
-PtyStd/console/quiet/inherit	没写
+PtyStd/console/quiet/inherit	CCC 81x26 437 437 1
ptyscreen x86_64 58 58 same 58 True
ptyvt x86_64 107 107 same 107 True
ptyvt2 x86_64 12 12 same 12 True
afunix x86_64 8 29 same 3 True
conpty i686 19 19 same 19 True
conptystd i686 24 24 same 23 True
-PtyStd/console/quiet/inherit	没写
+PtyStd/console/quiet/inherit	CCC 81x26 437 437 1
ptyscreen i686 58 58 same 58 True
ptyvt i686 107 107 same 107 True
ptyvt2 i686 12 12 same 12 True
afunix i686 8 29 same 3 True
```

故意把向上滚轮改回 120，同时让 SGR 4 再次写入 8000。两条单测分别抓到。恢复后重跑同一组，含排队的本地连接。

```text
test conpty::service::tests::mouse_reports ... FAILED
test conpty::service::tests::vt_attributes ... FAILED
test result: FAILED. 21 passed; 2 failed; 0 ignored; 0 measured; 577 filtered out; finished in 2.01s
test net::tests::queued_local_peer_survives_close ... ok
test result: ok. 23 passed; 0 failed; 0 ignored; 0 measured; 577 filtered out; finished in 2.04s
```

根工作区、base 的 fmt --all --check 和 clippy --all-targets --locked --offline -j 4 -- -D warnings，base 另指定 aarch64-apple-darwin、x86_64-apple-darwin。下面是退出码。

```text
fmt-root=0
cl-root=0
fmt=0
cl=0
cl-arm=0
cl-x=0
```

base 下 `cargo test --all --lib --no-fail-fast --locked --offline -j 4 --target x86_64-apple-darwin`，依次为 base-host、base-nt、base-pe。

```text
test result: FAILED. 516 passed; 79 failed; 5 ignored; 0 measured; 0 filtered out; finished in 18.66s
test result: ok. 949 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 7.16s
test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
```

本机架构另跑 base-nt、base-pe 单测和集成测试，975 过、3 忽略。base-host 只跑库测试，跳过上面失败涉及的 net、watch、peer、剪贴板、adapters、系统查询和跨进程时间组。未跑建窗口的集成测试和全仓 CI。

```text
test result: ok. 454 passed; 0 failed; 4 ignored; 0 measured; 73 filtered out; finished in 17.24s
```

沙盒不许调优先级，nice 仍启动了命令。底座还报了跨进程传句柄被拒和 32 位的 NtFsControlFile。没提权。以下是日志节选。

```text
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
底座还没做这个系统调用的这种用法：NtFsControlFile（0x39）
called `Result::unwrap()` on an `Err` value: Os { code: 1, kind: PermissionDenied, message: "Operation not permitted" }
called `Result::unwrap()` on an `Err` value: Status(3221225506)
13293664 和 553903050
```

失败名和第三轮逐个核对相同。网络 27 项报访问被拒，进程通信、适配器有权限错误和等待失败。文件通知 31 项、kern.boottime、剪贴板、跨进程时间等不能全部归因于沙盒。以下为本次 x86_64 失败列表。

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

## 收尾核对

补丁的 11033 借用了上下文里的结束点号，只按新增行数完整块会漏计这一项。核对打完补丁的两份 mc，每份普通号 1579 条，新增编号互不重复。七份题和临时的错误码题，两种位数分别比较完整输出，换行统一后逐字相同。

```text
i386 1579 822
x86_64 1579 822
822 unique messages, 79 failures unchanged, 8 pairs identical with END
```

本地 git add 被沙盒拒绝，停在这一步。没有暂存、提交或推送。

```text
fatal: Unable to create '/private/tmp/claude-501/s/818295191470/scratchpad/ag/cx/a/.git/index.lock': Operation not permitted
```
