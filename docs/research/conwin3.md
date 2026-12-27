# 控制台第三轮（B153 和终端）

依据 [真机追加卷](../../tools/nt-answers/conwin/windows-2025-more.tsv)、[原卷](../../tools/nt-answers/conwin/windows-2025.tsv)、微软《Console Handles》《SetConsoleMode》《Console Virtual Terminal Sequences》《ReadConsoleInput》《WINDOW_BUFFER_SIZE_RECORD》《HandlerRoutine》、POSIX termios 和 macOS 的 openpty、tty、poll。前两轮见 [conwin](conwin.md)、[conwin2](conwin2.md)，窗口怎么开的见 [0330](../adr/0330-console-window.md)。

## 谁的窗口，谁结束进程

追加卷「继承时同伴问」「首再接」「首进程退出后」分别答首、伴、伴。登记通知通道时交进程号和接入线程号，拿回窗口号。GetWindowThreadProcessId 先确认窗口仍在，再问服务还连着的第一位。刚离开问旧窗口仍答上次查到的身份。这个缓存只记一扇，没查过就离开的情况还要问。收发消息照旧找真正的窗口线程。大缓冲区的最大值是 128×43，按最大化客户区算列时不减竖条。

GetConsoleProcessList 和归属查询都先清理断开的连接。原卷只问了程序数，追加卷没有逐项顺序，暂保留原来从最新接入往前列的顺序。单元测试检查首程序退出、同伴留下、首程序再接回时的排列。还得用下面的 --list 核对，不能把关窗口的通知次序当成列表次序。

追加卷最后三行是默认关闭 c000013a、返回真 c000013a、主动退出零 0。原来借来的默认处理也主动退零，在底座按线程改码会误改。现在 [补丁 0213](../../base/wine-patches/0213-console-default-close.patch) 让默认的关闭处理返回，由底座等到处理线程结束或五秒到期再按窗口种类收尾。主动 ExitProcess 的码原样交出。**须同步重编两种位数的 kernelbase**，旧 DLL 配新底座的默认关闭会退零。对给定的 cx-things/wine 做 git apply --check 返回 0，Git 另报该目录 .gitattributes 第一行的属性不允许。没编 Wine，没验三种关闭的整条路径。

## 终端

文档《Console Handles》把标准句柄和控制台自身分开。两端都是终端、没有接日志或隐藏控制台，才在第一次控制台操作时用 [tty.rs](../../base/crates/host/src/conpty/service/tty.rs)。每只标准句柄先看自己的类型。文件和管道走原来的字节路径。CONIN$、CONOUT$、标准终端和借来的 kernelbase 发到 ConsoleHandle 的标题、码页请求共用进程内的 Screen。进程间没有同步这份格子。普通程序准备标准句柄的路径不建屏、不查第二遍终端、不起服务线程。启动时间差还没验到。

- 输出模式初始为 3。开启位 4 后才解释 VT，按格子记光标、颜色和清屏。光标大小照百分比记，发给终端用 XTerm DECSCUSR 的方块或下划线近似。标题用 OSC 0，不转发标题中的控制字符。终端起点沿用原来的左上角，没向终端询问已有光标位置。字节输入输出默认 UTF-8。
- 大小取 TIOCGWINSZ，问不到用 80×25。改模式、查询和读输入时复查，阻塞读每 40 毫秒再看一次。按 ENABLE_WINDOW_INPUT 生成记录，沿用伪控制台队尾连续大小变化只留最后一条的做法。两次检查间短暂的变化可能看不到。英文短行能整段装下时只借一次行，格子内容、末列和回车换行沿用同一套规则。
- 输入复用伪控制台的转义、UTF-8 分包、行编辑和按键队列。读者等 poll 时放开屏幕锁。第一次从终端取键（包括窥看）才另起同一个底座的 --tty-guard，单独的进程组，保留输出处理。读前进入原始模式，读完等还原确认。收到处理过的 Ctrl+C 时先还原、放锁，再通知处理线程。SIGTSTP 先记标志，读者还原后挂起自身，继续时重入。客户崩溃时靠通道断开还原。不能拦截外部直接发来的 SIGSTOP，也不能保证保管进程被同时强杀时还原。
- Darwin 重新启用 ICANON 后第一次查到的 c_lflag 多了 PENDIN（536872395 和 1483）。在假终端上单独试过，一次零超时的可读查询就恢复到 1483，无需丢弃排队的输入。

## 请真 Windows 回答

[conkeys.c](../../tools/nt-answers/conkeys.c) 按三种重定向分别问。请用临时 cmd，程序会清输入、清屏、挪光标、改标题和模式，答案走标准错误。工作目录里不要有同名输出。下面写一份，换成 i686 再做一份，文件名也换开。两个位数的 exe 都在本克隆 target-cx 下。单独的 [ReadKey 题](../../tools/nt-answers/conkeys-readkey.ps1) 在提示 ReadKey 后按一次上箭头，若已返回异常就不用按。

```bat
conkeys-x86_64.exe 2>keys64.txt
conkeys-x86_64.exe >out64.bin 2>out64.txt
conkeys-x86_64.exe <nul >both64.bin 2>both64.txt
powershell -NoProfile -File conkeys-readkey.ps1 2>net.txt
powershell -NoProfile -File conkeys-readkey.ps1 >net-out.bin 2>net-out.txt
powershell -NoProfile -File conkeys-readkey.ps1 <nul >net-both.bin 2>net-both.txt
```

想核对重定向后标题和光标各答什么、模式开关前后 ESC 算几格、清屏完光标在哪、输入句柄失效时 _getch 和 Console.ReadKey 是否仍从控制台读。再在临时控制台运行 `conkeys-x86_64.exe keys 2>resize.txt`，按一下上箭头，改一次宽度，按小写 z，核对前两条键记录和后面一条大小记录。窗口焦点记录可能插队，请保留原输出。

[conwin.c](../../tools/nt-answers/conwin.c) 的 `conwin-x86_64.exe --list >list64.txt` 和 `conwin-i686.exe --list >list32.txt` 另问进程列表。和[第一轮](conwin.md)一样会临时修改当前用户的控制台委派并还原，两次分开跑，中途不要强退、并行运行或改委派。没有改已有真机答案。

## 本机实测和复跑

x86_64-apple-darwin，改前和改后都编了发布版。工作目录里原有的 target-cx 已有约 3.1 GB，没有清掉别人的东西。新家目录约 190 MB，前后两套可执行文件各约 10 MB。nice 调优先级被拒，命令自行继续，没提权。改前从空 C 盘第一次启动 conkeys-x86_64.exe empty，退出码 0，原输出节选如下。

```text
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
"$T/before/keainie-base" --ntdll-start "$nt" "$T/conkeys-x86_64.exe" empty  0.99s user 0.76s system 41% cpu 4.194 total
```

在放句柄这步停下。4.194 秒包含建盘，不能当作成功的冷启动基线。没有再走装载器，改后冷启动、真实 dir /s、窗口跨进程归属和关闭、cmd 和小程序的逐键输入、Ctrl+C、挂起恢复、强退和文件管道逐字节对照都没验到。没跑仓库全套检查。

假终端测试用了 openpty，量初始 100×30 和改后 97×31，逐字节对了标题、光标移动、可见性、形状、VT 关开两种清屏输出，分两包送上箭头，再送 z，读回五条记录。还原题先让保管端正常交还，再断开通道。临时把 protect 里的 saved.restore()? 换成 let _ = saved 后，原输出如下。测试完成后已经恢复代码。

```text
test conpty::service::tty::tests::restore_on_release_and_disconnect ... FAILED
assertion `left == right` failed: 终端模式没有还原
  left: 65
 right: 1483
```

base 格式检查、base-host 全目标 Clippy 通过。以下依次为恢复后 base-nt 的 console、file、dos，base-host 的 conpty 调试和发布测试，以及单独用发布版运行 --guard-only 的摘录。最后一项开真正的保管进程，在假终端逐键读到 z，比较还原前后的 termios。断线模拟客户消失，不涉及向进程发信号。

```text
test result: ok. 30 passed; 0 failed; 0 ignored; 0 measured; 931 filtered out; finished in 0.00s
test conpty::service::tty::tests::restore_on_release_and_disconnect ... ok
test conpty::service::tty::tests::terminal_keys_and_screen ... ok
test result: ok. 37 passed; 0 failed; 0 ignored; 0 measured; 615 filtered out; finished in 4.21s
test conpty::service::tty::tests::ten_thousand_lines ... 一万行 改前 18.679334ms 改后 17.477042ms
test result: ok. 37 passed; 0 failed; 0 ignored; 0 measured; 615 filtered out; finished in 2.71s
release 终端模式已还原
disconnect 终端模式已还原
```

ten_thousand_lines 交替跑 11 对，取中位数。改前在同一个测试程序里照旧的 WRITE_CONSOLE 把 UTF-16 转 UTF-8 后直接写，改后交给 Terminal::control 填格再写。每次一行英文目录条目，收端数换行、比较两份完整字节，计时含收完，不含 Windows 系统调用、客户内存拷贝和目录遍历。第一次发布测试的中位数为 19.137958 和 17.593667 毫秒。不能由这两组数断定完整 dir /s 达标。

本克隆根目录已有 target-cx/before 和 after，都是对应版本的可执行文件、动态库和给定运行时的三个 .so。下面前两条测试命令不启动 Windows 程序。最后一条只在允许跨进程放句柄的环境跑，[脚本](../../tools/nt-answers/conkeys-pty.py) 会为改前、改后各建一个新 C 盘测首次启动，再用共用盘交替跑 11 对空程序和 dir /s /b，核对一万个文件名的后缀计数。临时目录会打印出来。

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1
export KEAINIE_HOME="$(mktemp -d "$PWD/ck-XXXXXX")" TMPDIR="$PWD/target-cx/tmp"
export KEAINIE_BASE_HOME="$KEAINIE_HOME/base"
nt="$PWD/cx-things/rt/lib/wine/x86_64-windows/ntdll.dll"
(cd base && nice cargo test --offline --locked -j 4 --release --target x86_64-apple-darwin -p base-host --lib conpty:: -- --include-ignored --test-threads=1 --nocapture)
python3 tools/nt-answers/conkeys-pty.py target-cx/after/keainie-base "$nt" target-cx/conkeys-x86_64.exe --guard-only
python3 tools/nt-answers/conkeys-pty.py target-cx/after/keainie-base "$nt" target-cx/conkeys-x86_64.exe --before target-cx/before/keainie-base
```

## 真 Windows 和真机的结果（2026-12-27）

- `conkeys.c` 问了两种位数，118 行一样。问的时候临时关掉控制台委派，不然答的是 Windows Terminal。我们对 116：`both/32` 标准输入是 nul 时 `ReadConsoleInputW` 真答错误 1，我们 6；`plain/25` 清屏后窗口挪到最后一行有字的下面，我们原地擦。后一件单独出了 `vtwin.c`（131 行真答案），差 118 行：转义序列的坐标按整个九千行的缓冲算，应当按看得见的一屏。下一轮做。
- `conwin.c --list` 27 行两边一样。先差三行：等到首进程结束的人马上问，名单上还有它。现在进程先从名单上走掉，再交退出码（`conpty::window::leave`），连跑八遍一样。
- 沙盒外的假终端整套跑通（`conkeys-pty.py`）：逐键、改大小、挂起恢复、Ctrl+C、强退、cmd、管道和文件逐字节一样；空程序 38.7 → 38.6 毫秒，`dir /s /b` 一万行 1009 → 1011 毫秒。
- 沙盒里没照出来的一处：占位的控制台句柄 -4 在借来的 kernelbase 里是「外壳没有窗口」，标题、代码页、进程列表答错误 12。现在给一个真的句柄。进程列表答自己和开它的那个（终端里的壳），只答一个的话，看人数来决定要不要停下等按键的程序会停住。
