# 看不见的控制台也有标准输入输出（B153）

依据微软《Process Creation Flags》《Console Handles》和 Server 2025 四份答案。
[stdgui](../../tools/nt-answers/stdgui/windows-2025.txt) 问「文件 开命令行程序，看不见的控制台」，答三只控制台。
明说标准句柄又继承时，文件仍是文件。混着给的那一行答「控制台 坏的 类型1」。
[stdinherit](../../tools/nt-answers/stdinherit/windows-2025.txt) 的「看不见的控制台」三只都答 1/1。
[conopen](../../tools/nt-answers/conopen/windows-2025.tsv) 的 no_window 能按名打开两端。
[coninherit](../../tools/nt-answers/coninherit/windows-2025.tsv) 的「无窗口」能查标准输出的模式和屏幕，能写字，没有窗口。

## 先分号，再装表

[ADR 0330](../adr/0330-console-window.md) 把标准句柄和窗口分开。父程序按 Standards::give 给号，缺省要接子程序自己控制台的填 ITS_CONSOLE。
[第四轮](conwin4.md) 后，按名开已有看不见的控制台。但子程序收标准句柄时只分两种，有窗口或伪控制台服务的去问服务，其余去复制 Mac 的 0、1、2。
这样同一个后台工具按名字能查模式，拿标准输入却可能拿到空设备。写标准输出也可能写到外层的管道或日志。

现在 [run.rs](../../base/crates/host/src/run.rs) 先看程序类型和父程序给的控制台标记。命令行程序用 CREATE_NO_WINDOW 时：

- 先放继承来的对象，给只传了号、没传来对象的标准句柄留空位。原来只在已有控制台服务时留位。测试用 4 号缺席、8 号是文件，旧代码补输入时用了 4 号。
- 只给 ITS_CONSOLE 补端点，沿用按名开的隐藏控制台。标准输入接输入端，标准输出、错误接输出端，按同步方式打开，能继承。明给的号码不动。不建窗口或服务线程。
- 沿用原有隐藏端的限制，写出的字由空设备接走，没有可供读回的完整格子，也没做跨进程共享隐藏屏幕。

## 后来：整套都在（B272，2026-12-30）

上面最后一条不再是这样。[conquiet](../../tools/nt-answers/conquiet.windows-2025.txt) 问清了真 Windows 的整套：120×9001 的屏幕，标题是程序的路径，
子孙接的是同一个，另开的、脱离的各是各的，按进程号能接上来，别的进程送键读得到，开它的那个走了、被结束了照样在。88 行两种位数都一样。

- 没人问就没有。开程序时只在 ConsoleHandle 里放一张条子（[quiet.rs](../../base/crates/host/src/conpty/quiet.rs)），三只标准句柄和照名字开的留弱引用，FreeConsole 一关全不认。
- 头一回问它才有屏幕，在自己的进程里答，不起线程：头一回问模式、标题 0.1 到 0.4 毫秒（以前 0.05 到 0.16），写一行 6 到 9 微秒（以前写进空设备 3 到 5）。空程序启动、连开二十个子进程和改前分不出差别。
- 要交给子孙、别的进程来接、有人等按键时，才起服务线程。别的进程走有窗口的那条路，HWND 是 0。
- 管着它的进程要走而别人还接着，分一个 Mac 进程出去接着管，最后一个客户断开就退。和[没送完的套接字](../../base/crates/host/src/net/leave.rs)是同一个办法。
  TerminateProcess 在底座上就是 SIGKILL，它自己来不及分，所以结束它的那个先问一声、等它分好再发（[conkill](../../tools/nt-answers/conkill.windows-2025.txt)，接着的人还在时多花三四毫秒，别的不变）。
  被 Mac 强杀的、崩掉的来不及分：接着它的不跟着走，只是控制台没了，再写答错。分出去的那个马上把程序的内存还掉，不然程序占过几 GB 就一直占着几 GB。
- 从 Mac 跑、没有终端的也是这一个，名单上多算开它的那个，免得按「是不是双击开的」停下等键的程序停住。标准输入输出转走而终端还在的（`foo.exe | less`），照名字开的仍是终端，标题、代码页各进程一份。
- 看不见的程序再开的子孙，以前照名字打开 CONOUT$ 会写到用户的终端里，现在写进看不见的那一个。

还差的：[conhiddenstd](../../tools/nt-answers/conhiddenstd.windows-2025.txt) 问到，父程序自己的标准输出按号码交给另开隐藏控制台的子程序，真 Windows 上接的是子程序自己的那个，另开的 CONOUT$ 才是父程序的；这里两种都是空设备。
GenerateConsoleCtrlEvent 哪种控制台都还没做。

## 同进程实测（2026-12-28）

[单测](../../base/crates/host/src/run/hidden.rs) 从子程序已经收到的三个号开始。修前两题分别见下，修后两题通过。另用 NtDeviceIoControlFile 查三端模式，输入端查屏幕失败，两个输出端都能查屏幕、写 UTF-16。
这一题在标准输入和输出都连接真实终端时跳过控制码，避免写进人的终端。本轮两端没有配成终端。

~~~text
left: Stream(Null)
right: Stream(Console(Input))
assertion failed: matches!(calls.handles.get(4), Err(Status::INVALID_HANDLE))
test result: FAILED. 0 passed; 2 failed
test result: ok. 2 passed; 0 failed
test run::hidden::hidden_control_requests_without_a_terminal ... ok
~~~

两架构的 NT 控制台和启动测试各 22 项通过。宿主 x86_64 过 54 项，忽略三项手动计时。aarch64 过 14 项，只有 x86_64 编入 run 和 conpty。
没有启动 Windows 程序。两种宽度的 -2 只是两种传参，并非运行了两种位数的程序。

[第四轮](conwin4.md) 的 coninherit 仍记 10/12。父程序复制给子程序按原号用的句柄和另开的 CONOUT$，交接时只知道端和屏号。
没有把它们一概接到隐藏控制台。显式指定父控制台句柄、另开可见控制台和孙进程还需核对。[补题](questions-for-windows.md#self-d-062b153换过标准输出子进程的旧号接哪一端) 两种位数均已编过，等真 Windows。

## 沙盒外复测

在有 rt、night-tools 和两套 MinGW 的仓库根执行。每题两种位数，依次比原底 103、7、168、10。另查 stdgui 的「看不见的控制台」各行和 coninherit 的「无窗口」，逐项对照上面的答案。脚本只报数，须核对有无运行失败。细账在每次打印的 target-cx/small.* 中。

```sh
(
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=3
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/hidden.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work" TMPDIR="$work" KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1
export KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$KEAINIE_BASE_TRASH_TEST"
(cd base && cargo test -j 3 --target x86_64-apple-darwin -p base-host --lib -- run::hidden:: --test-threads=1 </dev/null)
for q in conopen.c stdinherit.c stdgui.c coninherit.c; do
  bash night-tools/small.sh "$q"
done
)
```
