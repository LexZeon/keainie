# 有窗口不回话时，谁在等谁（B181）

[ADR 0355](../adr/0355-hangs.md) 记依据和取舍。[小题](../../tools/nt-answers/hangs.c) 让左窗的线程停十四秒，右窗十秒后问。
先看 [IsHungAppWindow](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-ishungappwindow) 和
[SendMessageTimeoutW](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-sendmessagetimeoutw)。
等输入的线程可以长时间没有消息。一直只看一类输入的，判整扇窗失去响应和判发信要不要等用的还不是同一条规则。
真机记录见 [window/windows-2025.tsv](../../tools/nt-answers/window/windows-2025.tsv) 中的 thr_hung、thr_timeout、xowner。

## 等待表

沿发送、代办、条件变量、通道、套接字、线程回收和补丁里的等待入口查。下表省去 `base/crates/host/src/` 和扩展名，nt 指 `base/crates/nt/src/`。
共用同一个入口的列在一起。范围为本树底座的生产代码，含自写的 DLL 和补丁。外部运行时未改的代码、系统框架内部、测试用的延迟和普通争锁不计。
纯等事件、外部 I/O 和工作线程的寿命也单列，便于复查。另见[空闲时的唤醒表](idle.md)。
∞ 表示没有固定期限。数字是**每次交接**的预算，不保证一次广播、整棵窗口树或已经进入的程序代码在此时间内结束。

### 窗口、输入和绘制

| 入口及调用人 | 最久 | 到时或对面退出时怎么办，为什么 |
|---|---|---|
| calls/send 的 send_message、send_as → deliver，应用的 SendMessage | ∞ | 微软 [SendMessageW](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-sendmessagew) 要求同步。ReplyMessage 可早答，销窗、退线程按 Lost 收尾。等时接来信，同线程直接调用 |
| 同入口 SendMessageTimeout | 给定毫秒，0 为 ∞，广播逐窗算 | 到期放弃，错误 1460。ABORTIFHUNG 发前查五秒，命中不改错误。进程启动未满三十秒且没显示过顶层窗时宽待。BLOCK 不接来信，平时接完来信重计，NOTIMEOUTIFNOTHUNG 仍有响应则续等，故可无总上限。见 thr_timeout_zero、thr_timeout_while_busy、thr_hung_soon_abort |
| PostMessage、SendNotifyMessage、SendMessageCallback、异步显示和定位 | 跨线程不等过程 | 无目标或排不进队就失败，回调另投。跨进程仍要确认投递。低级键盘钩子另给 1 秒，逾期移除 |
| calls/send 的 send、send_to_procedure → ask，禁用、焦点、激活、捕获、命中、光标、输入法、父子、尺寸和样式、重画、菜单控件及 WM_CHANGECBCHAIN | 已静默五秒不等，其他 5 秒 | 原先 ∞。system_reply 到点撤回未开始的通知，返回无回答。按 EnableWindow 仍对存在的窗口改禁用位。已开始且借原始地址的例外见下行 |
| ask 借给窗口过程的缓冲区，如滚动条数据、DPI 矩形 | 进入后 ∞ | 微软 [PostMessageW](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-postmessagew) 说明指针生存期。未进过程可撤，进去后等归还或退出，防止过早释放。已复制进信的没有这个限制 |
| calls/send 的 by_owner，程序自己调的 Show、Place、Style、Shape、Parent、Parented | ∞ | 微软 [ShowWindowAsync](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-showwindowasync)、[SetWindowPos](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-setwindowpos) 的 SWP_ASYNCWINDOWPOS 才不等。撤掉的话窗口一直不显示、不挪，程序还当做好了。窗口消失沿用 foretold |
| 同一入口，底座自己带出来的提到最前、TakeFocus | 同上 0 或 5 秒 | 原先 ∞。超时返回 0，尚未执行就撤。已执行的不回滚 |
| calls 的 destroy、send_destroy、send_nc_destroy → by_owner | 每次 0 或 5 秒 | 原先递归同步等。现在保留两步销毁和所属弹窗的收尾，创建线程醒来复核关系再做，线程退出走清场。父先返回时子句柄可能暂存，确切时序待真机答 |
| calls/abroad 的 family_message，WM_PARENTNOTIFY、WM_MOUSEACTIVATE、WM_KILLFOCUS、WM_SETFOCUS | 5 秒，加传输余量 1 秒 | 原先跨进程 SendMessage 无限等。现用 ABORTIFHUNG，失败无回答。参数复制到 Parcel，不留下栈地址 |
| calls/abroad 的 Way::Wait，GetUpdateRect、SetWindowLong/Ptr、SetWindowPos、MoveWindow、SetParent、ShowWindow、EnableWindow、SetWindowPlacement、RedrawWindow，另有区域和取回焦点 | 每趟 6 秒 | 原先 ∞。wait_abroad 对排队、代办和专线读写用同一截止时刻。断线或超时丢专线，按调用失败返回。对方已开始的工作可能做完 |
| 同入口应用的跨进程消息及 calls/idle | 有期限的加 1 秒，普通 SendMessage、超时参数 0 的发送、NOTIMEOUTIFNOTHUNG、WaitForInputIdle(INFINITE) 为 ∞ | 服从上面的发送规则和 [WaitForInputIdle](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-waitforinputidle)。等空闲的 0 是当场查，超时 258，失败 WAIT_FAILED。无消息队列或代办开不成也带截止时间 |
| calls/family、abroad 的 BRANCH，跨进程父子移动、销毁、鼠标、挂接、更新和重画 | 100 毫秒 | 占线、收发共用，超时放掉连接，失败按原路径返回，双方仍核对父子是否存在。有关联才每 20 毫秒复看。见 ADR 0352 |
| peer 的 Line::ask、ask_mac、Quick，Way::Ask 的窗口信息、查找、投递、注册消息及其他短问答 | 20 秒 | 原来分次读且写和抢线可能无界。现抢线、发送和收首答共用，异常断线，下次重连。枚举多个进程逐个算 |
| peer 的 view、picture、Capture::read，共享画面 | 窗口传输 100 毫秒 | 超时丢连接和失去确认的共享页，不读半幅，不复用对面还可能用的页 |
| front、peer 的 Slip::tell，前台交接、按键和 run_soon | 交接 500 毫秒，run_soon 由调用人给 | 取锁、读旧答、发、收共用。已有欠答不等新答，欠满 200 不再送。前台交接失败继续，写不完或半包超时断线 |
| cocoa、mac_input、main_thread::later，红点、表单和键鼠 | 0 | Mac 主线程投递就返回。等待、取消都保留程序。结束只认仍是原窗口同一次失去响应的确认。DisableProcessWindowsGhosting 禁用这一选择，改投 SC_CLOSE |
| main_thread::on_main、hand_off | ∞ | ADR 0237。Windows 线程等 AppKit 做完有返回值、可能借用栈的操作。主线程等工作时服务事件，不能让栈先退。异步任务不等 |
| calls/clipboard、cocoa/pasteboard | 轮次 1 秒，清空通知 5 秒，WM_RENDERFORMAT 30 秒，Mac 要求 3 秒内接手、30 秒内完，主线程给 31 秒 | 超时放弃该次取数或通知。兑现时主线程每 2 毫秒处理交回来的工作。另有 20 毫秒让写者收尾。真实粘贴仍有延迟风险 |
| calls/file_drop 的 ask、send_drag、drag_here | 2 秒，已进入 IDropTarget 的后台串行工作 ∞ | 超时 Mac 拒绝拖入。后台等已开始的回调结束才可复用同一目标。回调内程序卡死会挡住后续拖入。主线程等时也服务交回来的工作 |
| cocoa/outgoing、calls/file_drop/outgoing | 文件承诺写入等完 ∞，拖完无新请求 15 秒 | NSFilePromiseProvider 的写者在后台等最后一块或通道关闭，不能把半份文件报成功。闲置到期报失败，持续解包无总期限 |
| calls/panels、cocoa/panels | 发起 5 秒，用户选择 ∞ | 轮询 try_recv，超时未接手或取消退回，不能替用户选文件 |
| opengl 的 RETURNED、cocoa/surfaces 的 stop 和帧线程 | ∞ | 当前上下文、表面或帧归还再用，关闭唤醒后 join，提前回收会用到失效资源。驱动内挂起仍可能拖住此路 |
| d3d12/unix/gpu.mm、pe 下 d3d12、dxgi、common | 队列和围栏可 ∞，提交后默认 20 秒再给 10 秒，限帧 100 毫秒或 ∞，排空最多 2000 次 Sleep(1) | GPU 看守处理设备失效；工作队列空和等应用交围栏值按 D3D12 队列依赖，不能凭超时宣告完成。详见 [空闲表](idle.md) |

### 会话、进程和线程

| 入口及调用人 | 最久 | 到时或对面退出时怎么办，为什么 |
|---|---|---|
| calls 的 keeps_window、parting、finishing | 失去响应 5 秒，存盘选择可 ∞ | ADR 0324。投 SC_CLOSE，复看窗口和队列，仍有窗口或没答复时不擅自认作同意。等用户存盘的窗口可继续处理输入 |
| calls 的 session_round、handle_end、end_session | 查询静默 5 秒，结束阶段可见 30 秒、隐藏 5 秒 | ADR 0279。按阶段报告没响应、拒绝或继续。退出宽限到期走已有收尾，不能给所有窗口预先答应 |
| leaving 和 calls 的 leave、wait_out、finish_up | 开门 5 秒，查看进度每 50 毫秒，等决定可 ∞ | ADR 0320。对方断开撤议；卡住报给叫停者，按明确选择处理。等待最后保存及用户决定不能一律强退 |
| peer 的 ask_about、ask_together、Running::wait、cli | 单查读 2 秒，批量发完共给 2 秒读，剩余至少 1 毫秒；退出按参数或 ∞ | 没答按未知，等退出到指定时刻则失败。批量使用 running 的独立连接，写未另设期限，读按系统调用，分包可超预算。只用于管理和退出，仍有停顿风险 |
| peer 的 connect、answer_all、ask_to_watch、watch、作业及进程状态 | connect 本身没有另设期限；客户端通常每次读写 20 秒，报到后监听 ∞ | 套接字失败按进程离开或未接通处理。服务线程等下一条请求、观察线程等真实退出或断线，进程活着不应凭静默判死。接收端回写无统一总期限 |
| peer 的 TAKE/PUT/WITHIN、PIPE_OPEN 及其 TAKEN 确认 | 短问答首答见上，后续客户端逐次读写，服务端等交接确认 ∞ | DuplicateHandle 和管道端点交接必须保留引用直到对方接手或断线。不能用窗口五秒替代所有权交接。失联未断线可留服务线程和资源，未改此协议 |
| peer 的 ask_pipe、ask_line、console_line、local_connected、frame_line | 普通每次 20 秒，本地套接字确认 200 毫秒，画面通道 2 秒 | 管道未找到、控制台未连接、本地套接字退回普通 accept、画面通道失败。PIPE_WAIT 另按客户端请求 |
| child 的 begin、接 START、发 READY/FAIL、看守退出 | 父读 READY 每次 60 秒；首包写、子读 START、继承交接及退出观察无统一期限 | 失败清理创建中的子进程。ADR 0211 要交齐启动资料和句柄才可运行。退出观察按真实寿命；启动写卡住仍可能影响调用人 |
| thread 的 teb.recv、nt/thread、threads、suspend | 等新线程交 TEB ∞；接手重试 2 秒，停下确认 2 秒，挂起确认 100 毫秒；退出观察可 ∞ | TEB 在执行程序之前交，断线报 NO_MEMORY。不能让调用者拿到未初始化线程。超时走各自失败路径，已挂起等待恢复、观察退出按真实线程状态，失联复查另有 5 秒 |
| services、runtime_registry、shells、reboot/restart | 就绪 60 秒，登记 20 秒，外壳锁 2 秒，外壳和重启子进程收尾可 ∞ | 到期按服务、登记、争用失败处理。等最后一个服务用户另给 2 秒。进程退出和用户是否重新启动由实际结果决定 |
| calls/stage、stage/lead 和 Cocoa 脚本 | 按脚本；有序交接可 ∞，3 秒报迟到 | 只用于自动操作，必须等前一步实际完成或退出，不能把迟到当作点击成功。本文测试另给外层截止时间 |

### 程序明确要求等待及后台事件

| 入口及调用人 | 最久 | 到时或对面退出时怎么办，为什么 |
|---|---|---|
| nt/wait、alert、idle、timer，calls 的单多对象、完成端口、keyed、keys、apc、延迟 | 传入期限或 ∞ | 按 WaitForSingleObject、WaitForMultipleObjects 等约定，超时、对象就绪、放弃、可警醒中断分别返回，不截短应用的 INFINITE |
| nt/queue、calls 的 GetMessage、MsgWait、菜单、track、拖动、滚动 | MsgWait 按参数，取消息和跟踪可 ∞ | 等输入、退出或取消，执行到期定时器。PeekMessage 不睡。有人在等完整输入算有响应 |
| shared/named、shared/events、hive、watch、proxy | 共享代数和变动通知 ∞，有共享互斥体 100 毫秒复查 | 等对象、注册表和目录变化；原主人死去按放弃处理。后台等变动或通道关闭，不用窗口超时伪造变更 |
| nt/pipe、pipes/end、pipes/sleep、engine、net、parked、adapters、文件区间锁和普通 fd | 同步就绪可 ∞，其余按请求；WaitNamedPipe 默认 50 毫秒，重查片 500 毫秒 | 撤销、断线、对端退出或超时唤醒。同步请求按 ReadFile、套接字和管道语义，不能凭窗口不取消息报 EOF |
| conpty、conpty/service、tty、window | 交接 500 毫秒或 3、5、6 秒；普通输入、服务工作和退出 join 可 ∞ | 通信过期报错；读到输入、挂断或关闭后回收。控制台可以一直没有键盘输入 |
| dlls/httpapi.c、shell/powershell.c | 下个请求期限或 ∞，等子进程 ∞ | 等请求、完成通知和实际退出码，不能提前给调用方成功 |
| wine-patches 0019、0034、0061、0230、0342、0516 | MSI 工作者就绪和退出可 ∞，控件、字体、输入法、主题的同步消息按 SendMessage | 工作者退出才释放其状态。程序明确发出的消息沿用第一表，异步关闭不等窗口过程 |
| wine-patches 0080、0271、0295、0323、0406、0407、0413 | 启动互斥和退出按参数或 ∞，调度队列就绪、合成完成、音频流事件可 ∞，代理请求 5 秒 | 等启动和关停顺序、实际完成或设备事件；代理超时走失败。没有在窗口路径替这些工作返回成功 |

以上标 ∞ 的项目中，应用指定的等待、借用还没归还的资源、正在执行的回调和单纯等待下一件工作不能统一截断。
服务端交接、进程启动、真实拖放和绘制各有上面列出的风险。表内是源码检查，实测仅限下节，不能由台子推出实际 AppKit 永不转彩虹圈。

## 实测

同一份题，计时用 GetTickCount，单位毫秒。左窗在 Sleep，测量点距醒来还有约四秒。0 只表示未跨过一个时钟刻度。
改前的 x86_64 用当时的 rt。改后两种位数 user32 都重打了 0517。禁用与直接销毁分开跑，免得前一项先把睡眠耗光。

| 本机底座 | --off 的 EnableWindow | --destroy 直接 DestroyWindow | 销毁刚返回 / 左窗醒来时 IsWindow(child) |
|---|---:|---:|---|
| 改前 x86_64 | 3859 | 3875 | 0 / 0 |
| 改后 x86_64 | 0 | 0 | 1 / 0 |
| 改后 i686 | 0 | 0 | 1 / 0 |

改后两种位数 `--off` 原始输出一致。`destroy=3` 是题里两条消息分别置位，不能据此推出各只到过一次。

```text
off error=beef
hung slow=1 live=0
abort=0 out=0 error=beef ms=0
enable ms=0 disabled=1
destroy=1 ms=0 child=1
awake child=0 destroy=3 cancel=0
END
```

改前 `off error=78`，醒来 `cancel=1`。改后 WM_CANCELMODE 过期不再递送。
时序和错误码的 Windows 对照见[待答题](questions-for-windows.md#hangsb181)。本表只描述底座。
Rust 侧 `hung_child_does_not_hold_parent` 改前会堵在第一条销毁消息，`hung_procedure_partial_notice` 改前超时后仍留着读了一半的连接。
两项都已从失败转为通过。另测合成时间下的五秒边界、等待输入、恢复后再卡、禁用替身，以及本地套接字写满、半个包头、已过期限。

无窗口台子用 `--interactive` 把停顿拉到二十四秒。十秒时关左窗、点右窗、按住右窗标题栏拖动。
复测曾在第二次 windows 还没执行时读到第一次的位置，改成等这次的完整回执。最后一轮两次都在 awake 之前报 click 1 和新位置。

```text
x86_64 window 30020 400 90 310 210 1 [KeainieHangsProbe] Click or drag -> window 30020 445 120 310 210 1 [KeainieHangsProbe] Click received
i686 window 30020 400 90 310 210 1 [KeainieHangsProbe] Click or drag -> window 30020 445 120 310 210 1 [KeainieHangsProbe] Click received
```

x86_64 没有表单可显示，保留左窗。i686 加 `--off`，醒后打印 slow close。两次都到 END。
这只测了输入和关闭分流，没有测到 AppKit 的按钮和结束动作。

## 复测

在有 rt 和 night-tools 的工作目录根运行。每次仅一份题。下列准备命令照 night-tools/small.sh 取同一份宿主和 .so。

```bash
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
mkdir -p target-cx/bin
export TMPDIR="$PWD/target-cx"
bash night-tools/dll.sh user32
(cd base && cargo build -j 3 --target x86_64-apple-darwin -p base-host)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
out=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
for f in "$b/keainie-base" "$b/libbase_host.dylib" "${out%/*}"/*.so; do cp -c "$f" target-cx/bin/; done
for arch in x86_64 i686; do
  "$arch-w64-mingw32-gcc" -std=c11 -Wall -Wextra -Werror -O1 -static tools/nt-answers/hangs.c -o "target-cx/hangs-$arch.exe" -luser32
done
python3 -I base/tests/hangs.py target-cx/bin/keainie-base rt
```

以下函数在同一个终端里定义。前两行调用可在沙盒里复量，带 `--far` 的两行只留给沙盒外。
每次独立建家，题退出后只清这一个临时目录。

```bash
check_hangs_case() (
  set -eu
  root=$PWD
  arch=$1
  shift
  home_dir=$(mktemp -d "$root/target-cx/hangs-check.XXXXXX")
  trap 'cd "$root" && rm -rf "${home_dir:?}"' EXIT
  export KEAINIE_HOME="$home_dir" TMPDIR="$home_dir" KEAINIE_BASE_RT="$root/rt" KEAINIE_BASE_ONE_DISPLAY=1
  unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_STAGE
  export KEAINIE_BASE_HEADLESS=1
  cd "$home_dir"
  "$root/target-cx/bin/keainie-base" --ntdll-start "$root/rt/lib/wine/x86_64-windows/ntdll.dll" "$root/target-cx/hangs-$arch.exe" "$@"
)
check_hangs_case x86_64 --off
check_hangs_case x86_64 --destroy
check_hangs_case x86_64 --far
check_hangs_case x86_64 --far --destroy
```

换成 i686 再做。沙盒拒绝进程间句柄服务，没在里面试跨进程。核对 `hung`、`enable`、`destroy` 的时间，子进程恢复后能否收完销毁、双方能否退出。
真 Mac 桌面只供人手验。由验收者在隔离桌面将函数里的 `export KEAINIE_BASE_HEADLESS=1` 换成 `unset KEAINIE_BASE_HEADLESS` 再定义，
运行 `check_hangs_case x86_64 --interactive`。等第十秒报 hung 后点左窗红点，表单打开时点右窗、拖动，看能否改标题、跟手、无彩虹圈。
先选等待，确认恢复没有补投关闭。重开这份测试程序单验结束，再加 `--off` 确认没有表单，醒来收到普通关闭。两种位数都验。
