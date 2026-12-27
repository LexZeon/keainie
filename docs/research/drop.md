# 从访达把文件拖到 Windows 窗口，2026-12-27

[ADR 0327](../adr/0327-file-drop.md) 记了依据、线程和盘符的决定。这里只跑无窗口。没有收到真 Windows 的新答案。
先用已有的 [droptarget.c](../../tools/nt-answers/droptarget.c) 在本目录的运行时上查登记，64 位答了下面几行，和[真答案](../../tools/nt-answers/droptarget/windows-2025.tsv)相同。

```text
Drop/OLE	00000000
Drop/窗口	1
Drop/登记	00000000
Drop/撤销登记	00000000
Drop/代理	00000000 00000320-0000-0000-c000-000000000046
Drop/封送	00000000
END
```

## 怎么送

借来的 LGPL Wine 的 ole32/ole2.c 在窗口上放 OleDropTargetInterface 和 WineMarshalledDropTarget。
底座查后一个。按同一份 Wine 的 user32/user_main.c、user32/clipboard.c 和 win32u/clipboard.c，
核对了本目录里这个开源构建的 user32 回调表和参数。20 交 format_entry，21 取消，22 交 HWND、屏幕点和允许的效果，
23 松手，24 单投 WM_DROPFILES。22、23 回来要看四字节的效果。32 位程序也用同一份 64 位回调参数，从 wow64 进去。
消息块用原来剪贴板的 to_drop，另填点和 fNC。没有自己造 COM 对象，也没动运行时文件。

[台子题](../../tools/nt-answers/drop-stage.c)和[断言](../../tools/nt-answers/drop-stage.py)。
每次另开一个环境，除 C 盘只给探针所在的 W 盘。两个坐标都是 Windows 屏幕坐标。路径有空格时用双引号。
64 位的窗口树和程序输出如下，32 位的窗口号另算，程序输出相同。

```text
> tree
window 10022 100 80 600 300 1 [DropStage] Drop
  window 10024 120 110 150 120 1 [DropStage] WM
  window 10026 300 110 160 120 1 [DropStage] Both
    window 10028 310 120 120 80 1 [DropStage] Inner
  window 1002a 480 110 150 120 1 [DropStage] OLE
.
ready
wm legacy=1 30 43 client=1 files=2 [Y:\一 1.txt] open=1 [Y:\second.txt] open=1
enter 505 140 keys=1 effect=7->1 files=1 [Y:\一 1.txt] open=1
over 505 140 keys=1 effect=7->1
over 510 150 keys=1 effect=7->4
over 560 150 keys=1 effect=7->0
leave
enter 333 165 keys=1 effect=7->1 files=2 [Y:\一 1.txt] open=1 [X:\third.txt] open=0
over 333 165 keys=1 effect=7->1
drop 333 165 keys=1 effect=1->1 files=2 [Y:\一 1.txt] open=1 [X:\third.txt] open=1
leave

drop-stage OK stock
```

- 先 drag 到 (150,153) 再 dragleave，然后试投两个文件，其中一个直接在模拟用户主目录下。这时脚本查盘符，还是只有 w:。
  正常投两个文件，WM 那扇窗口的客户区从 (120,110) 起，DragQueryPoint 答 (30,43)。open 是 CreateFileW 能不能按 GENERIC_READ 打开。
- 按住左 Ctrl 进只有 OLE 的窗口，挪两下，效果从复制换到链接、拒收，再离开。松开 Ctrl，在 Inner 直接 drop。Inner 收文件消息，
  Both 两种都收，问到 Both 的 OLE。第三个文件在另一个目录里，第一次问还没有 X 盘，Drop 已经能打开。
  (660,260) 只有外层窗口，两种都没登记，没收到消息。按次序取出台子每个 drag、drop 的答，两种位数都是
```text
effect 1
effect 0
effect 1
effect 1
effect 4
effect 0
effect 1
effect 0
```

## 旧运行时和补丁分开测

这份 cx-things/rt 是旧版。上面的 `--stock` 断言连两个旧行为也检查，按 Ctrl 仍然只有 MK_LBUTTON，
成功以后还有一次 leave。旧版遇到 OLE 拒收也可能退回 WM_DROPFILES，投消息时会把已经换好的客户区点再当屏幕点找一次。
这几个问题都在 user32 里面。新补丁只给底座用，scripts/build-wine.sh 的 KEAINIE_BASE 分支会带上。
缺整棵 Wine 源码和构建目录，没有编整套，也没用改过的 DLL 跑台子。下次构建后去掉 `--stock` 跑同一题，
要求 Ctrl 那四行是 9、Drop 是 0、最后没有 leave。

`patch --dry-run -p2` 在 cx-things/wine 下答 `patching file 'user32/clipboard.c'`，退出 0。
另外在 target-cx 临时把打补丁后的 clipboard.c 从 next_format 到文件末尾单独编进探针，
补了格式头、临界区、数据对象静态变量，关了 Wine 调试打印。在无窗口底座登记探针窗口，keybd_event 按住 Ctrl，
直接调这几段函数，离开，松开 Ctrl，再进、放、投消息。用的假文件名，没建这个文件。两种位数退出 0，输出相同。
MinGW 在原有的 format_iterator_create 报一次 `assignment discards 'const' qualifier from pointer target type`。

```text
enter 333 165 keys=9 effect=7->1 files=1 [C:\one.txt] open=0
over 333 165 keys=9 effect=7->1
leave
enter 333 165 keys=1 effect=7->1 files=1 [C:\one.txt] open=0
over 333 165 keys=1 effect=7->1
drop 333 165 keys=0 effect=1->1 files=1 [C:\one.txt] open=0
wm legacy=1 30 43 client=1 files=1 [C:\one.txt] open=0
```

## 两次反例

加链接和拒收两步之前，各改一处，重编 x86_64 宿主，跑 64 位台子，脚本两次都在 `assert got == expected` 退出 1。
第一次把减客户区左边改成加。第二次遇到父窗口 OLE 时先返回已经找到的文件消息窗口。
下边各取错的一行。分别还原，两种位数最后都是 `drop-stage OK stock`。

```text
wm legacy=1 270 43 client=1 files=2 [Y:\一 1.txt] open=1 [Y:\second.txt] open=1
wm legacy=0 23 45 client=1 files=2 [Y:\一 1.txt] open=1 [X:\third.txt] open=1
```

## 留给真 Windows 和真窗口

请用真 Windows 跑 [drop.c](../../tools/nt-answers/drop.c) 的两个位数，不用鼠标。下面是底座自己的输出，
两份 diff 没有差别。请核对 w 行给 0 格、1 格、恰好少结尾和越界的返回长度、首格、末格、下一格，
point 的返回和负坐标，样式差值以及重复登记、重复撤销的 HRESULT。没问 DoDragDrop。

```text
HDROP/init	00000000 1
HDROP/style0	00000000 00000010
HDROP/style1	00000000 00000010
HDROP/style2	00000000 00000000
HDROP/point17	1 17 -23
HDROP/count	2 2
HDROP/length0	10 10
HDROP/w0_0	0 10 eeee eeee eeee
HDROP/w0_1	1 0 0000 0000 eeee
HDROP/w0_2	4 3 0043 0000 eeee
HDROP/w0_3	10 9 0043 0000 eeee
HDROP/w0_4	11 10 0043 0000 eeee
HDROP/w0_5	40 10 0043 eeee eeee
HDROP/length1	10 10
HDROP/w1_0	0 10 eeee eeee eeee
HDROP/w1_1	1 0 0000 0000 eeee
HDROP/w1_2	4 3 0044 0000 eeee
HDROP/w1_3	10 9 0044 0000 eeee
HDROP/w1_4	11 10 0044 0000 eeee
HDROP/w1_5	40 10 0044 eeee eeee
HDROP/length2	0 0
HDROP/w2_0	0 0 eeee eeee eeee
HDROP/w2_1	1 0 eeee eeee eeee
HDROP/w2_2	4 0 eeee eeee eeee
HDROP/w2_3	0 0 eeee eeee eeee
HDROP/w2_4	1 0 eeee eeee eeee
HDROP/w2_5	40 0 eeee eeee eeee
HDROP/a	10 3 00
HDROP/point18	0 18 -23
HDROP/register0	00000000
HDROP/register1	80040101
HDROP/revoke0	00000000
HDROP/revoke1	80040100
END
```

真窗口请从访达拖中文、空格和多个文件，先越过不接收的空白处，再进接收区。看允许和禁止光标、Ctrl 和 Option、
拖走和松手、子窗口有 Metal 视图时的命中、负坐标副屏、标题栏和客户区交界。用只给程序目录的空环境，
松手会把文件所在目录长期作为读写盘共享。不要用私密目录。这里只测了台子，没有开真窗口。

先问沿途 OLE、首次连问 Enter 和 Over、等两秒、悬停不映射，都是本次要求或实现选择，没当成真 Windows 答案。
还没验证程序在回调里换线程、撤登记、拖到另一个进程、程序长时间不取消息，以及新文件在 Enter 要求能打开的应用。
目标已经进入 Drop 后若很久才回来，Mac 可能已经答了不收。没有做 FILEGROUPDESCRIPTOR、虚拟文件或向外拖。

## 在这个克隆重跑

从仓库根目录，准备好脚本要用的本地运行时。下面只跑旧运行时。

```bash
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=4
export CARGO_TARGET_DIR="$PWD/target-cx"
D="$CARGO_TARGET_DIR"
mkdir -p "$D/tmp"
export TMPDIR="$D/tmp" KEAINIE_HOME="$(mktemp -d "$D/home.XXXXXX")"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/cx-things/rt"
N="$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll"
B="$D/x86_64-apple-darwin/debug/keainie-base"
(cd base && nice cargo build --offline -j 4 --target x86_64-apple-darwin -p base-host --lib --bin keainie-base)
for a in x86_64 i686; do
    for t in drop drop-stage; do
        nice "$a-w64-mingw32-gcc" -O1 -Wall -static "tools/nt-answers/$t.c" -o "$D/$t-$a.exe" -lole32 -luuid -lshell32
    done
    nice "$B" --ntdll-start "$N" "$D/drop-$a.exe"
    nice python3 tools/nt-answers/drop-stage.py "$B" "$N" "$D/drop-stage-$a.exe" --stock
done
```

## 检查结果和没过的题

只在这个克隆用 cx-things，编译设置同上。两个工作区的 `nice cargo fmt --all --check` 都过。
`nice cargo clippy --offline -j 4 --all-targets -- -D warnings` 在 App 工作区跑一次，
在 base 加 `--target x86_64-apple-darwin`、`--target aarch64-apple-darwin` 各一次。
前两行是对临时副本实际打补丁后和试编的源码用 cmp 比、两次 fmt 都成功才打的。
后三行按 x86_64、aarch64、App 排。

```text
0070 OK
fmt OK
    Finished `dev` profile [unoptimized] target(s) in 7.77s
    Finished `dev` profile [unoptimized] target(s) in 6.21s
    Finished `dev` profile [unoptimized] target(s) in 5.08s
```

`nice cargo test --offline -j 4 --all --no-fail-fast` 的 App 工作区第一次共 434 过、12 失败、3 忽略。
其中 handoff_docs 说索引少了七篇旧文。加这次的报告时也补了那七个链接，单跑 handoff_docs 过了。
还剩光盘挂载、下载测试的本地监听、用户缓存目录共 11 题。没有重跑被拦的操作。

```text
test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
    /usr/sbin/diskutil 退出码 1：Unable to run because unable to use the DiskManagement framework.
Mac 上总有用户缓存文件夹
called `Result::unwrap()` on an `Err` value: Os { code: 1, kind: PermissionDenied, message: "Operation not permitted" }
```

底座同一命令加目标，按 `--lib`、`--bins`、`--doc` 和若干个 `--test` 分批跑，清掉这次编的部分测试程序以控制磁盘。
新增的四题两架构都过。下面先是 x86_64 三个库的结果，再是 aarch64。
aarch64 排除了 x86_64 那 79 个失败名字，实际过滤掉 65 题，没有再跑要求开窗口的 mac_window。
两架构的 bins、doc 都退出 0。没另开 ignored，也没有跑会找目录外运行时的整套 scripts/check.sh。

```text
test calls::file_drop::tests::client_or_screen ... ok
test calls::file_drop::paths::tests::names_have_to_survive_win32 ... ok
test calls::file_drop::tests::modifiers_are_local_to_the_drag ... ok
test cocoa::file_drop::tests::only_an_offered_operation ... ok
test result: FAILED. 509 passed; 79 failed; 5 ignored; 0 measured; 0 filtered out; finished in 21.99s
test result: ok. 948 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 6.49s
test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
test result: ok. 460 passed; 0 failed; 4 ignored; 0 measured; 65 filtered out; finished in 56.80s
test result: ok. 948 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 5.10s
test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
```

x86_64 的 host 库有网卡 3、网络 27、进程间通信 14、文件监视 31、剪贴板 2、系统信息和计时各 1 失败。
其中有明确的权限错误，也有取不到 kern.boottime、notifyd、AppKit、监视流或数值不符。不能断言每一题都是沙盒造成。
集成测试里 x86_64 的 windows 47 题全过，mac_window 在无窗口模式建不了窗口。两个架构网卡测试都失败。
台子路径很长时跨进程通道还报过 SUN_LEN，单进程拖放无需传句柄。nice 降优先级被拒后工具自行继续运行，没提权。
还有一次写脚本时误把 /dev/null 作为 sed -i 的目标，超出了工作目录。那条命令丢弃错误并忽略退出码，没有核实结果，没有再试。
原始输出摘录如下。

```text
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：path must be shorter than SUN_LEN
test result: ok. 47 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 26.42s
assertion `left == right` failed: 建不了 Cocoa 窗口
thread 'the_network_device_answers_and_waits' (116800958) panicked at crates/host/tests/adapters.rs:71:5:
assertion `left == right` failed
  left: Status(3221225626)
 right: Status(259)
---- times::tests::another_process_is_measured_in_the_same_units stdout ----

thread 'times::tests::another_process_is_measured_in_the_same_units' (116795922) panicked at crates/host/src/times.rs:468:9:
12864394 和 536017250
```

<details>
<summary>原始失败名单（不含修好后已过的索引题）</summary>

```text
test disc::tests::mounts_a_real_image ... FAILED
test download::tests::a_dependency_removed_during_the_download_is_brought_back ... FAILED
test download::tests::a_storm_of_installs_and_kills_leaves_only_whole_things_and_halves ... FAILED
test download::tests::different_things_download_together_and_nobody_holds_the_install_lock ... FAILED
test download::tests::halves_are_continued_and_bad_ones_are_thrown_away ... FAILED
test download::tests::nobody_writes_on_after_we_are_killed ... FAILED
test download::tests::the_same_thing_is_downloaded_once ... FAILED
test download::tests::what_stays_in_the_cache ... FAILED
test download::tests::what_the_user_told_curl_stays_out_of_the_package ... FAILED
test download::tests::who_waits_goes_on_from_the_half_the_dead_one_left ... FAILED
test shader_cache::tests::the_default_place_is_the_users_cache_folder ... FAILED
test adapters::tests::our_own_sockets_are_listed_once ... FAILED
test adapters::tests::waiting_can_be_called_off ... FAILED
test adapters::tests::only_a_table_that_changed_is_told ... FAILED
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
test peer::tests::a_process_with_a_full_queue_is_still_running ... FAILED
test peer::tests::a_program_that_is_still_starting_is_not_missed ... FAILED
test peer::tests::a_process_handed_over_keeps_its_exit_code ... FAILED
test peer::tests::a_thread_asked_about_while_leaving_tells_the_exit_code ... FAILED
test peer::tests::every_watcher_hears_the_exit_code ... FAILED
test peer::tests::joining_already_says_whether_to_end_together ... FAILED
test peer::tests::only_sockets_with_someone_behind_them_are_running ... FAILED
test peer::tests::nobody_is_ended_while_someone_stays ... FAILED
test peer::tests::opening_and_closing_a_process_leaves_nothing_behind ... FAILED
test peer::tests::lines_to_processes_go_when_they_do ... FAILED
test peer::tests::the_waiting_one_hears_only_after_the_client_has_its_end ... FAILED
test peer::tests::telling_a_stopped_process_does_not_wait_for_it ... FAILED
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
test watch::tests::closing_sends_every_request_to_the_port ... FAILED
test watch::tests::changing_streams_tells_each_thing_once ... FAILED
test watch::tests::hundreds_of_folders_share_streams ... FAILED
test watch::tests::late_news_after_a_move_is_not_a_removal ... FAILED
test watch::tests::late_news_from_before_a_move_is_told ... FAILED
test watch::tests::moves_are_told_at_once_and_in_pairs ... FAILED
test watch::tests::news_that_comes_after_the_mark_is_told ... FAILED
test watch::tests::old_streams_do_not_pile_up ... FAILED
test watch::tests::what_happens_during_the_move_is_found ... FAILED
test watch::tests::what_only_the_new_stream_heard_is_told ... FAILED
test watch::tests::what_was_done_before_is_not_told ... FAILED
test times::tests::another_process_is_measured_in_the_same_units ... FAILED
test the_network_device_answers_and_waits ... FAILED
error: test failed, to rerun pass `-p base-host --test mac_window`
```

</details>
