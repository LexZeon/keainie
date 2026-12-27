# 从访达把文件拖到 Windows 窗口，2026-12-27

## 这轮 Mac 操作习惯的进度，2026-12-27

按任务顺序，先验剪贴板，再扩展拖放。[命名板测试和复测命令](macfeel.md#沙盒外复测)里的第一次读数就没拿到。
这轮只把剪贴板读文件清单改成复用原有的整批解析。含空格、百分号、中文的单文件、两文件和目录在已映射的测试盘上双向转换通过。
这几项没有投递 OLE，也没有发 WM_DROPFILES。下面保留前一轮的拖文件记录。

从别的程序拖图、文件承诺、文字、网址进来，给旧窗口落临时图片，以及向外接 NSDraggingSession、按需写虚拟文件，这轮都没动。

## 原有的文件拖入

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

**2026-12-27 问过了**：[drop.c](../../tools/nt-answers/drop.c) 两种位数各 33 行，和真 Windows Server 2025 一字不差
（[答案](../../tools/nt-answers/drop/windows-2025.tsv)）。没问的是 DoDragDrop 那半边：谁先收、一共叫几次、带什么键标志。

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

## 从 Windows 程序拖给另一个窗口（2026-12-27）

依据微软文档 [DoDragDrop](https://learn.microsoft.com/en-us/windows/win32/api/ole2/nf-ole2-dodragdrop)、
[QueryContinueDrag](https://learn.microsoft.com/en-us/windows/win32/api/oleidl/nf-oleidl-idropsource-querycontinuedrag)、
[IDropTarget](https://learn.microsoft.com/en-us/windows/win32/api/oleidl/nn-oleidl-idroptarget) 和
[WM_DROPFILES](https://learn.microsoft.com/en-us/windows/win32/shell/wm-dropfiles)，
[dragreal.c](../../tools/nt-answers/dragreal.c) 把同一组 16 道题各跑两回。thread 的源、目标各一条 STA 线程，
process 的目标在另一个进程。登记和撤销都在目标线程做。源的 IDataObject 只给 CF_HDROP，两个假文件名，不读磁盘。
共享内存只认窗口、收记录、等对方取完消息。问文件、取文件和决定效果都交给真正的 DoDragDrop 和程序实现的接口。
没有用访达入口，也没有改 0070 或替 OLE 补发文件消息。还没有真 Windows 对这道新题的答案。

### 两个断点

1. 同进程。64 位改前第一题如下。源在目标处收到鼠标消息，光标和 WindowFromPoint 都对，目标没收到 Enter。

```text
thread/ole hit=ole
Query drop keys=0 escape=0
Result hr=00040100 effect=0 feedback=0 over=no wm=no
```

照本目录 LGPL Wine 的 ole32/ole2.c，登记后有 WineMarshalledDropTarget 属性，取回时要从目标进程复制映射句柄，
最后解封送。在临时单题另查属性、复制和映射，用微软文档 CoMarshalInterThreadInterfaceInStream、
CoGetInterfaceAndReleaseStream 单试同一目标。先用原来的线程号，再只临时把起点从 0x80000 换成 0x1000。
第二段的头两次代理调用是额外的对照。单题只跑一项，所以配套脚本最后要求 32 项的断言失败。
这里摘出断点，完整题不做这些额外调用。

```text
marshal 00000000
thread/ole hit=ole
samepid=1 open=1 prop=1 copy=1 err=0
map=1 info=1 size=4096
unmarshal 80010108
msg 120 130 hit=ole keys=1
msg 120 130 hit=ole keys=1
msg 120 130 hit=ole keys=0
```

```text
marshal 00000000
thread/ole hit=ole
samepid=1 open=1 prop=1 copy=1 err=0
map=1 info=1 size=4096
unmarshal 00000000
proxy Leave 00000000
proxy Enter 00000000
```

80010108 是 RPC_E_DISCONNECTED。小号行、大号不行，根在借来的 combase：接口的标识（IPID）里只有 16 位放线程号，
存的时候截断，找的时候拿整个线程号去比（stubmanager.c、apartment.c）。底座的线程号从 0x80000 起，
**同一个程序里两个 STA 之间的 COM 调用因此一次都没成过**，不只是拖放。
补丁 0076 两头都按低 16 位比，低 16 位正好是 0 的记成 1（线程号都是 4 的倍数，撞不上），0 留给 MTA。
题 [stacall.c](../../tools/nt-answers/stacall.c)：STA 到 STA、STA 到 MTA、再开过两万条线程以后，改前三样都答 80010108，
改后两种位数和真 Windows 一字不差。试过另一条路（先发小号的线程号，用完再发大号），没收：
要动共享表和进程号的换法，软件开久了号用完又会断回去。

2. 跨进程。原来的 WindowFromPoint 只看这个进程的窗口。按微软文档 WindowFromPoint、Window Features，
以及真机 Window/enable_click_child 的结果，改成在同一桌面比顶层窗口的 Z 序，再往胜出的窗口里找。
本地仍检查形状和分层窗口像素，问 WM_NCHITTEST 时已放开锁。别的进程只看共享的矩形、样式和父子关系，
还看不到异形窗口的精确轮廓和逐像素透明。鼠标输入的归属没改。以下依次是改前、改后。

```text
process/ole hit=none
Query drop keys=0 escape=0
Result hr=00040100 effect=0 feedback=0 over=no wm=no
```

```text
process/ole hit=ole
Query drop keys=0 escape=0
Result hr=00040100 effect=0 feedback=0 over=no wm=no
```

跨进程现在命中窗口，仍没有目标回调，没完成跨进程交付。沙盒拒绝底座跨进程传句柄的通道。
没有提权、另开通道或代替 OLE 传数据，无法在这里验证通道可用时的属性读取、复制句柄和进程间解封送。
nice 降优先级也被拒，命令自行继续。两种位数都有以下标准错误。

```text
nice: setpriority: Operation not permitted
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
```

### 哪几行等真答案

下表行号按这次底座标准输出数，从 1 起。真机可能多行或少行，以题名为准。点和效果箭头左边是收到的值，右边是目标选择，
键和效果用十六进制。目标固定选复制或拒收，不能把它选的 1 当成系统默认。只收文件消息的窗口没有自写的目标，
看那几题的 feedback（末次 GiveFeedback）和 effect（DoDragDrop 返回的效果）。
Over 的 first=yes 指和 Enter 之间没有新一次 QueryContinueDrag。相同点、键、输入效果的连续 Over 只记第一次。
WM_DROPFILES 的 afterDrop 表示截至收消息时有没有进过 Drop，结合是否有 Drop 行区分在前和根本没调。
Leave 接口不带键、点和效果。

| thread 行 | process 行 | 等真 Windows 判定的事 |
|---|---|---|
| 1–6 | 84–86 | 第一次 Enter 后是否立即 Over，Query 答松手前后各调什么，Drop 还带不带左键、收到哪些允许的效果 |
| 7–21 | 87–95 | 只收消息、两样都有、子窗口收消息而父窗口登记 OLE，谁收到，点、fNC 和文件数，是否两处都收 |
| 22–27 | 96–98 | Enter 和 Over 都给 0 后，是否调 Leave、是否另发文件消息 |
| 28–39 | 99–104 | WS_EX_TRANSPARENT 和禁用的子窗口，分别命中谁、调谁 |
| 40–66 | 105–122 | Ctrl、Shift、Alt 各自的键标志、默认效果和反馈 |
| 67–83 | 123–131 | Enter 内撤销后还有哪些调用，ESC 时的 Leave，Drop 答 E_FAIL 后是否另投文件、最终返回码和效果 |

### 重跑和比较

在有交互桌面的 Windows 上用两种 MinGW 分别编，直接运行，不给参数。用 SetCursorPos、SendInput，
会动鼠标和按键，请用专门的答题桌面。源在目标处数过一轮查询再松手或发 ESC，等实际键状态再答。
另一条线程专管限时，主进程、子进程共用从主程序入口算起的 9300 毫秒截止点。到点给松键和报错最多 150 毫秒，
然后结束自己的进程。底座另编一份临时副本，在 Enter 开头加 Sleep(INFINITE)，从宿主启动量到退出，实测如下。
这次错误退出不当成答完。建环境和登记运行时发生在探针入口以前，冷启动要另算。

```text
timeout
END
exit=2 elapsed=9.499s
```

在本克隆沿用前文的编译变量、D、N、B、TMPDIR、无窗口设置和构建命令，用空的 KEAINIE_HOME。
[台子脚本](../../tools/nt-answers/dragreal.py)按探针的请求送 move、left down/up 和 key，
不调 drag、drop。第四个参数可给同位数 Windows 标准输出文件，脚本去掉行首的「答 」和换行差异后逐行比较。
这次用前一遍底座输出试了比较入口，没有把它存成真答案。

```bash
for a in x86_64 i686; do
    nice "$a-w64-mingw32-gcc" -O1 -Wall -static tools/nt-answers/dragreal.c -o "$D/dragreal-$a.exe" -lole32 -luuid -lshell32
    for pass in 1 2; do
        nice python3 tools/nt-answers/dragreal.py "$B" "$N" "$D/dragreal-$a.exe" > "$D/final-$a-$pass.log" || exit 1
    done
    cmp "$D/final-$a-1.log" "$D/final-$a-2.log" && echo "$a cmp OK"
done
cmp "$D/final-i686-1.log" "$D/final-x86_64-1.log" && echo "32/64 cmp OK"
```

四遍退出码都是 0，每遍 132 行。两边的 fmt、底座两种架构和 App 的 clippy 用前文的命令。
下面按 x86_64、aarch64、App 排，接着是 x86_64 底座 host、nt 和 App 附件的相关单测。

```text
x86_64 cmp OK
i686 cmp OK
32/64 cmp OK
fmt OK
    Finished `dev` profile [unoptimized] target(s) in 10.38s
    Finished `dev` profile [unoptimized] target(s) in 9.43s
    Finished `dev` profile [unoptimized] target(s) in 0.04s
test shared::tests::short_thread_ids_follow_their_slot ... ok
test result: ok. 8 passed; 0 failed; 0 ignored; 0 measured; 593 filtered out; finished in 0.01s
test process::tests::process_ids_are_nonzero_multiples_of_four ... ok
test window::tests::desktop_hit_compares_roots_then_descends_in_the_winner ... ok
test result: ok. 75 passed; 0 failed; 0 ignored; 0 measured; 877 filtered out; finished in 1.06s
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 174 filtered out; finished in 0.04s
```

底座在 base 下跑，App 在仓库根目录跑。

```bash
nice cargo test --offline -j 4 --target x86_64-apple-darwin --lib -p base-nt -p base-host -- powershell bundled:: system_keys:: file_drop:: start::tests::environment process_ids_are_nonzero thread_ids window::tests::
nice cargo test --offline -j 4 --lib -p keainie-wine powershell
```

磁盘记录：开工时已有 1820 MiB 的 target-cx。这轮新增不到 2 GiB，但编单测时整个目录一度超过 2 GiB。
下面是 `du -sm target-cx` 开始、编译中一次和清掉本轮临时环境后的数。

```text
1820	target-cx
2110	target-cx
1848	target-cx
```

<details>
<summary>底座标准输出全文，两种位数相同</summary>

```text
thread/ole hit=ole
Enter ole keys=1 pt=120,130 effect=7->1 files=2
Over first=yes ole keys=1 pt=120,130 effect=7->1
Query drop keys=0 escape=0
Drop ole keys=0 pt=120,130 effect=7->1 files=2
Result hr=00040100 effect=1 feedback=1 over=yes wm=no
thread/wm hit=wm
Query drop keys=0 escape=0
Result hr=00040100 effect=0 feedback=0 over=no wm=no
thread/both hit=both
Enter both keys=1 pt=256,130 effect=7->1 files=2
Over first=yes both keys=1 pt=256,130 effect=7->1
Query drop keys=0 escape=0
Drop both keys=0 pt=256,130 effect=7->1 files=2
Result hr=00040100 effect=1 feedback=1 over=yes wm=no
thread/parent hit=child
Enter parent keys=1 pt=324,130 effect=7->1 files=2
Over first=yes parent keys=1 pt=324,130 effect=7->1
Query drop keys=0 escape=0
Drop parent keys=0 pt=324,130 effect=7->1 files=2
Result hr=00040100 effect=1 feedback=1 over=yes wm=no
thread/refuse hit=refuse
Enter refuse keys=1 pt=392,130 effect=7->0 files=2
Over first=yes refuse keys=1 pt=392,130 effect=7->0
Query drop keys=0 escape=0
Leave refuse
Result hr=00040100 effect=0 feedback=0 over=yes wm=no
thread/transparent hit=child
Enter child keys=1 pt=460,130 effect=7->1 files=2
Over first=yes child keys=1 pt=460,130 effect=7->1
Query drop keys=0 escape=0
Drop child keys=0 pt=460,130 effect=7->1 files=2
Result hr=00040100 effect=1 feedback=1 over=yes wm=no
thread/disabled hit=disabled
Enter disabled keys=1 pt=528,130 effect=7->1 files=2
Over first=yes disabled keys=1 pt=528,130 effect=7->1
Query drop keys=0 escape=0
Drop disabled keys=0 pt=528,130 effect=7->1 files=2
Result hr=00040100 effect=1 feedback=1 over=yes wm=no
thread/ctrl hit=ole
Enter ole keys=9 pt=120,130 effect=7->1 files=2
Over first=yes ole keys=9 pt=120,130 effect=7->1
Query drop keys=8 escape=0
Drop ole keys=8 pt=120,130 effect=7->1 files=2
Result hr=00040100 effect=1 feedback=1 over=yes wm=no
thread/shift hit=ole
Enter ole keys=5 pt=120,130 effect=7->1 files=2
Over first=yes ole keys=5 pt=120,130 effect=7->1
Query drop keys=4 escape=0
Drop ole keys=4 pt=120,130 effect=7->1 files=2
Result hr=00040100 effect=1 feedback=1 over=yes wm=no
thread/alt hit=ole
Enter ole keys=21 pt=120,130 effect=7->1 files=2
Over first=yes ole keys=21 pt=120,130 effect=7->1
Query drop keys=20 escape=0
Drop ole keys=20 pt=120,130 effect=7->1 files=2
Result hr=00040100 effect=1 feedback=1 over=yes wm=no
thread/wm-ctrl hit=wm
Query drop keys=8 escape=0
Result hr=00040100 effect=0 feedback=0 over=no wm=no
thread/wm-shift hit=wm
Query drop keys=4 escape=0
Result hr=00040100 effect=0 feedback=0 over=no wm=no
thread/wm-alt hit=wm
Query drop keys=20 escape=0
Result hr=00040100 effect=0 feedback=0 over=no wm=no
thread/revoke hit=revoke
Enter revoke keys=1 pt=596,130 effect=7->1 files=2
Revoke 00000000
Query drop keys=0 escape=0
Result hr=80040100 effect=7 feedback=7 over=no wm=no
thread/escape hit=ole
Enter ole keys=1 pt=120,130 effect=7->1 files=2
Over first=yes ole keys=1 pt=120,130 effect=7->1
Query cancel keys=1 escape=1
Leave ole
Result hr=00040101 effect=0 feedback=1 over=yes wm=no
thread/fail hit=fail
Enter fail keys=1 pt=664,130 effect=7->1 files=2
Over first=yes fail keys=1 pt=664,130 effect=7->1
Query drop keys=0 escape=0
Drop E_FAIL fail keys=0 pt=664,130 effect=7->1 files=2
Result hr=80004005 effect=1 feedback=1 over=yes wm=no
process/ole hit=ole
Query drop keys=0 escape=0
Result hr=00040100 effect=0 feedback=0 over=no wm=no
process/wm hit=wm
Query drop keys=0 escape=0
Result hr=00040100 effect=0 feedback=0 over=no wm=no
process/both hit=both
Query drop keys=0 escape=0
Result hr=00040100 effect=0 feedback=0 over=no wm=no
process/parent hit=child
Query drop keys=0 escape=0
Result hr=00040100 effect=0 feedback=0 over=no wm=no
process/refuse hit=refuse
Query drop keys=0 escape=0
Result hr=00040100 effect=0 feedback=0 over=no wm=no
process/transparent hit=child
Query drop keys=0 escape=0
Result hr=00040100 effect=0 feedback=0 over=no wm=no
process/disabled hit=disabled
Query drop keys=0 escape=0
Result hr=00040100 effect=0 feedback=0 over=no wm=no
process/ctrl hit=ole
Query drop keys=8 escape=0
Result hr=00040100 effect=0 feedback=0 over=no wm=no
process/shift hit=ole
Query drop keys=4 escape=0
Result hr=00040100 effect=0 feedback=0 over=no wm=no
process/alt hit=ole
Query drop keys=20 escape=0
Result hr=00040100 effect=0 feedback=0 over=no wm=no
process/wm-ctrl hit=wm
Query drop keys=8 escape=0
Result hr=00040100 effect=0 feedback=0 over=no wm=no
process/wm-shift hit=wm
Query drop keys=4 escape=0
Result hr=00040100 effect=0 feedback=0 over=no wm=no
process/wm-alt hit=wm
Query drop keys=20 escape=0
Result hr=00040100 effect=0 feedback=0 over=no wm=no
process/revoke hit=revoke
Query drop keys=0 escape=0
Result hr=00040100 effect=0 feedback=0 over=no wm=no
process/escape hit=ole
Query cancel keys=1 escape=1
Result hr=00040101 effect=0 feedback=0 over=no wm=no
process/fail hit=fail
Query drop keys=0 escape=0
Result hr=00040100 effect=0 feedback=0 over=no wm=no
END
```

</details>

## 问过真 Windows 以后（2026-12-27）

[真答案](../../tools/nt-answers/dragreal/windows-2025.tsv)（Windows Server 2025，179 行）。真 Windows 的拖放循环只在来了鼠标键盘消息时才问源，
题里加了一条动鼠标的线程才问得出来。底座在沙盒外两种位数都跑得完，跨进程的 OLE 拖放也通了。当时的分歧只有下面一类，v5-107 已照答案补上（补丁 0077），现在 179 行两种位数全对：
- 目标窗口没登记 IDropTarget、只收 WM_DROPFILES（WS_EX_ACCEPTFILES）的：真 Windows 当成「复制」，松手时投 WM_DROPFILES，
  点是客户区坐标、fNC 为 0，DoDragDrop 答 DRAGDROP_S_DROP、效果 1。跨进程一样。补以前底座当成没有目标。
- 登记了、但答「不要」（效果 0）的，同时又收 WM_DROPFILES：先 DragLeave，再投 WM_DROPFILES，效果 1。
- IDropTarget::Drop 答 E_FAIL 的，同时又收 WM_DROPFILES：再投一次，DoDragDrop 照样答 DRAGDROP_S_DROP。
- 进去时目标自己撤了登记的：真 Windows 答 DRAGDROP_S_DROP、效果 0；底座答 80040100、效果 7。
