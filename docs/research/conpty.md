# 伪控制台和本地套接字

下面保留第一轮的结果。[第二轮实测](conpty2.md) 已按 Windows Server 2025 答案更新标准句柄、模式和代码页，增加屏幕和按键。本地套接字已能创建，绑定被沙盒拒绝。

依据微软的 [Creating a Pseudoconsole session](https://learn.microsoft.com/en-us/windows/console/creating-a-pseudoconsole-session)，外面用两条同步管道，里面的程序用控制台。底座在这两头之间收发 UTF-8 和 VT。实测能从管道用命令解释器、跑 32 位程序。两个图形终端的窗口还没验通。AF_UNIX 做到了考题和 Wine 接口，底座仍答 10047。

## 怎么接

借来的 Wine 在 `dlls/kernelbase/console.c` 里打开 ConDrv 的 Server，另开相对它的 Reference，启动带 `--headless --server` 的进程。它的 `programs/conhost` 还要 Wine 服务器转发控制台请求、排队和回送结果。底座自己管进程和句柄，已经有一套控制台规则。再接那套服务器，要让两边认同一个句柄，还得另补改大小。

因此保留 Wine 的公开入口和创建手续。只有确实继承了 Server，参数的句柄号、信号管道和标准管道也对得上，才由底座子进程接管这份工作。普通命令行里写上同样的开关不会触发。父进程照旧能等待这个服务进程。一个会话只有一份尺寸、光标、颜色、模式、标题和输入队列，客户和孙进程拿同一条私有通道。每个请求另交一只回答用的描述符，等输入时其他线程还可以写。这里用本机的匿名套接字对，不向 Windows 程序开放本地地址。

- `base/crates/nt/src/{dos,console,file}.rs` 识别 Server、补 Wine 的控制码，把流设备的读写分开。普通磁盘文件不查伪控制台。
- `base/crates/host/src/{lib,cli,child,peer,files}.rs` 注册模块、传递启动参数和描述符、区分设备。只有 x86_64 宿主接伪控制台，能带 32 位和 64 位的客户。
- 同目录的 `calls.rs`、`calls/console.rs`、`run.rs` 处理 Reference、Connection 和标准句柄。显式指定伪控制台又没指定标准句柄时，给客户会话的三端。后代仍按原有规则处理重定向。控制事件在新线程进相应位数的 Wine ntdll 控制入口。
- `conpty.rs` 和 `conpty/service.rs` 负责连接、输入、输出和结束会话。依据 [SetConsoleMode](https://learn.microsoft.com/en-us/windows/console/setconsolemode) 和 [Console Virtual Terminal Sequences](https://learn.microsoft.com/en-us/windows/console/console-virtual-terminal-sequences)，处理行输入、回显、退格、Ctrl-C、光标、颜色、整屏清空和标题。依据 [ClosePseudoConsole](https://learn.microsoft.com/en-us/windows/console/closepseudoconsole) 和 [HandlerRoutine](https://learn.microsoft.com/en-us/windows/console/handlerroutine)，关闭时通知客户，留出处理和排空输出的时间，上限取 5 秒。
- 依据 [ResizePseudoConsole](https://learn.microsoft.com/en-us/windows/console/resizepseudoconsole)，`base/wine-patches/0065-kernelbase-resize-pseudoconsole.patch` 把 Wine 里直接返回 E_NOTIMPL 的入口接到信号管道。每帧两个小端正 SHORT 是本项目约定，别的实现能否共用待查。

## 交给真 Windows 的两道题

在可写目录运行，程序自己起子进程或建私有目录。记录 Windows 版本和输出。下面是按文档的预期，尚未在真 Windows 上运行。

1. [conpty.c](../../tools/nt-answers/conpty.c) 用两条管道和 PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE 起自己。子进程另记答案，父进程并行排空管道，去掉转义再找中英文。按步骤限时等待，另有看门线程防同步调用卡住。预计创建和改大小返回 S_OK，三个 GetConsoleMode 成功，80×25 改到 100×32，标题能读回，亮绿为 10。应看到 hello console 和「你好，终端」，读回 abc 和 CR LF，Ctrl-C 送事件 0，关闭送事件 2。处理函数主动退出 42，这个退出码不能推给无处理函数的程序。请核准默认模式、代码页、缓冲区和窗口是否同大、改大小何时可见、控制事件、读断错误和阶段。阶段 1 在关闭前，2 在调用中，3 在返回后。微软记载 Windows 11 24H2 起关闭调用立即返回，阶段还会受线程调度影响。
2. [afunix.c](../../tools/nt-answers/afunix.c) 依据 [AF_UNIX comes to Windows](https://devblogs.microsoft.com/commandline/af_unix-comes-to-windows/)，预期路径名的 SOCK_STREAM 能创建、绑定、监听、连接、接受和互传字节，关闭后文件仍在。两端在同一进程，查对端预计返回本进程号，还要另测跨进程。请核准未连接时查进程、路径不存在、已绑定未监听、重复绑定、关闭后再连、已有普通文件和 108 字节没有结尾零各自的结果及错误码。全程有 12 秒上限。

本机用 MinGW 编译，两个考题都无需参数。

```sh
nice x86_64-w64-mingw32-gcc -O2 -municode tools/nt-answers/conpty.c -o conpty.exe
nice i686-w64-mingw32-gcc -O2 -municode tools/nt-answers/conpty.c -o conpty32.exe
nice x86_64-w64-mingw32-gcc -O2 tools/nt-answers/afunix.c -o afunix.exe -lws2_32
```

## 实测

全程在工作目录，指定 headless、单显示器、en-US 和独立的 KEAINIE_HOME。宿主是 x86_64 release，和给定运行时的三个 .so 放在一起。以 rtq14 的 ntdll 启动，另在工作目录建一份测试用运行时，局部换入从给定 LGPL 源码构建的两种位数的 kernelbase 和 64 位 ws2_32。原运行时和借来的源码都没改。

原底座上考题创建失败。只换底座，仍用 rtq14 的 kernelbase，创建成功，改大小仍然失败。

```text
答 CreatePseudoConsole	80070003
END

答 CreatePseudoConsole	00000000
答 ResizePseudoConsole	80004001
答 改后	80x25 窗口80x25
```

换入补丁 0065 后，32 位和 64 位答案用 cmp 逐字相同。下面是底座的输出。

```text
答 CreatePseudoConsole	00000000
答 ResizePseudoConsole	00000000
答 关闭后等待和退出码	0 0000002a
答 标准0	控制台 0x1f7
答 标准1	控制台 0x3
答 标准2	控制台 0x3
答 代码页	65001 65001
答 起初	80x25 窗口80x25
答 标题	1 1
答 颜色	1 10
答 写字	1 22
答 就绪	1
答 读行	0061 0062 0063 000d 000a
答 改后	100x32 窗口100x32
答 Ctrl-C	0
答 关闭事件	2
答 英文	1
答 中文	1
答 读断阶段和错误	2 109
END
```

另用临时的管道驱动程序起 cmd.exe，依次送入三行命令。demo.exe 用 i686 MinGW 编译，GetConsoleMode 成功才用 WriteConsoleW 输出。下列实录只去掉 OSC、CSI 和回车，末两行是驱动程序看到的管道和进程结果。

```text
Microsoft Windows 10.0.19045

C:\>echo hello
hello

C:\>demo.exe
Hello from 32-bit console

C:\>echo done
done

C:\>

EOF 109
cmd wait=0 exit=00000000
```

```text
底座[49965]：32 位的 ntdll.dll 在 0x6d5d0000
底座：伪控制台收尾 Ok(())
```

## 还没跑通的地方

开发版以无窗口方式跑 Alacritty，指定工作目录为 C 盘根，命令为 cmd.exe。在看到伪控制台请求前退出。

```text
底座的 OpenGL：建不了 Legacy 的上下文：CGL 错误 10017
Error: Error { raw_code: Some(8341), raw_os_message: Some("OS Error 8341 (FormatMessageW() returned error 317) (os error 8341)"), kind: Misc }
```

同样方式跑 WezTerm，另加 start --always-new-process。先前日志里相对 Server 打开的名字带了前导反斜线，接上这种写法后能发起 cmd.exe。三个故障需要分开看，分别是 GUI 套接字的地址族、读面板时的绑定权限，以及 OpenGL 上下文。后面的访问异常没有定位到原因。

```text
23:38:03.170  WARN   wezterm_gui > Failed to bind to C:\users\Keainie\.local/share/wezterm\gui-sock-354584: OS Error 10047 (FormatMessageW() returned error 317) (os error 10047)
底座：354584 号进程开子进程：C:\Windows\system32\cmd.exe
23:38:03.338  ERROR  mux         > read_from_pane_pty: Unable to allocate a socketpair: socketpair: failed to bind a socket: Access denied. (os error 10013)
底座的 OpenGL：建不了 Legacy 的上下文：CGL 错误 10017
wine: Unhandled page fault on read access to 0000000000000000 at address 00007FF004702F31 (thread 80400), starting debugger...
底座：伪控制台收尾 Ok(())
```

舞台目录没有产出截图。没有证据表明两个终端已画出提示符，也没验证关窗口后所有后代都退出。沙盒中还出现以下两条，未提权或另找绑定办法。编译命令仍经 nice 启动，不能保证优先级调低。进程间按名传句柄服务不可用。

```text
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
```

目前覆盖同步管道和常用行编辑。还缺完整的屏幕缓冲区、重画、原始键盘事件、继承光标、完整字形宽度和代码页切换。字节接口暂用 UTF-8，不能据此判断真 Windows 的默认代码页。未充分验证短缓冲区分次读非 ASCII、多个并发读者、脱离后重连、其他实现的信号帧和输出持续堵塞时的关闭。

## AF_UNIX 的接法

Wine 的 WSASocketW 已把地址族交给 AFD，connect 也能往下传。bind 在进入底座前筛掉了这个地址族，WSAIoctl 也不认识查对端进程的命令。`base/wine-patches/0066-ws2_32-unix-getpeerpid.patch` 放行绑定，把 SIO_AF_UNIX_GETPEERPID 转给底座私有的 WINE_AFD_IOC(401)。换上这份 ws2_32 后实测如下，后续调用还走不到。

```text
答 socket	0 10047
END
```

1. `base/crates/nt/src/socket.rs` 的 Create::read 和 Address 只认 IPv4、IPv6，当前的 10047 止于创建。应增加地址族 1，只接 SOCK_STREAM、协议 0。按 afunix.h 解出 108 字节的路径区，核实地址长度、UTF-8 和结尾零，不默默截短。用真机结果定各类错误。
2. `base/crates/host/src/calls/socket.rs` 按 Windows 当前目录、盘符和访问权限解析路径。Mac 的本地地址区更短，环境前缀还要占空间。拟在环境内另分配短地址，在 Windows 路径独占创建带所有权标记的文件。只认本环境登记的端点，不能把文件里的任意内容当成本机路径。关闭后保留可见文件，区分过期标记和仍在监听的地址，按 DeleteFile 管文件寿命。
3. `net.rs` 和 `net/mac.rs` 将本地流与 TCP 区分，复用非阻塞等待、accept 和收发。查进程要从已连接的本机端点取得对端身份，核实环境再转为底座进程号。还需跨进程的正反向测试。没有实测绑定、监听和查进程。

## 检查和回归

在 base 下跑 cargo fmt --all --check，分别对 x86_64-apple-darwin、aarch64-apple-darwin 跑 cargo clippy --offline -j 4 --target 目标 --all-targets -- -D warnings 和定向单测。先是 x86_64 的 base-nt、base-host，再是 aarch64 的 base-nt。只在 x86_64 编进服务端。没有跑全仓测试。

```text
    Finished `dev` profile [unoptimized] target(s) in 6.94s
test result: ok. 29 passed; 0 failed; 0 ignored; 0 measured; 912 filtered out; finished in 0.01s
test conpty::service::tests::resize_keeps_cursor_inside ... ok
test conpty::service::tests::colour_and_erase ... ok
test conpty::service::tests::cursor_and_wide_text ... ok
test conpty::service::tests::split_input_and_backspace ... ok
test conpty::service::tests::malformed_bytes_and_short_parameters ... ok
test result: ok. 19 passed; 0 failed; 0 ignored; 0 measured; 549 filtered out; finished in 0.02s
    Finished `dev` profile [unoptimized] target(s) in 0.32s
test result: ok. 29 passed; 0 failed; 0 ignored; 0 measured; 912 filtered out; finished in 0.04s
```

故意把光标列的 x + 1 改为 x，再单独把清屏 2J 改成 1J，各测一次。已恢复。

```text
test conpty::service::tests::cursor_and_wide_text ... FAILED
test result: FAILED. 4 passed; 1 failed; 0 ignored; 0 measured; 563 filtered out; finished in 0.02s
test conpty::service::tests::colour_and_erase ... FAILED
test result: FAILED. 4 passed; 1 failed; 0 ignored; 0 measured; 563 filtered out; finished in 0.02s
```

普通控制台用终端里的 `tools/nt-answers/console.c`，标准句柄用 `stdinherit.c`。改前和最终版对同一份题分别跑，cmp 比较 29 行、7 行都相同。另测 FreeConsole 后 AllocConsole，原本就失败。中间版本因为也接了 Server，开始尝试启动普通窗口的服务进程，错误从 3 变 123。改为在缺少伪控制台管道时直接返回原有的 C000003A 后，旧 kernelbase 恢复文件系统重定向又把错误盖成 1。0061 保存创建失败时的错误码，配套使用后这道题也逐字相同。以下为节选。

```text
Console/file_type_input	2
Console/file_type_output	2
Console/mode_input_default	ok mode=0x1f7
Console/mode_output_default	ok mode=0x3
Console/mode_pipe	fail err=6
END	ok

自己 1/1 1/1 1/1
继承 1/1 1/1 1/1
继承又说了标准句柄 1/1 1/1 1/1
不继承 1/1 1/1 1/1
新控制台 1/1 1/1 1/1
新控制台又继承 1/1 1/1 1/1
看不见的控制台 1/1 1/1 1/1

Console/alloc	fail err=3
```

## 平常的系统调用

用 `tools/base-bench/bench.c`，同一份 rtq14 和环境，两个 x86_64 release 轮换先后顺序。数字是每次调用的纳秒中位数。初版五轮中写四字节从 1861.3 到 1882.6，打开再关从 19362.5 到 19652.1。随后移走普通文件分支的设备判断，把设备专用字段合并。九轮里 NtSetEvent 从 79.2 到 80.8，打开再关从 20221.0 到 20643.7。再平衡顺序，修正 AllocConsole 前后各跑十二轮。

| 调用 | 修正前基线 | 修正前新版 | 最终基线 | 最终新版 |
| --- | ---: | ---: | ---: | ---: |
| unknown_number | 53.15 | 52.35 | 52.90 | 52.10 |
| NtSetEvent | 79.10 | 79.55 | 78.80 | 74.60 |
| NtReadFile_4 | 942.35 | 931.00 | 918.35 | 899.80 |
| NtWriteFile_4 | 1904.90 | 1907.90 | 1878.75 | 1842.45 |
| NtOpenFile_NtClose | 19781.70 | 19763.10 | 19197.20 | 19057.25 |

最终十二轮没有一项中位数升高。各轮波动明显，不能从这组数字断定所有系统调用都不会变慢。只测了表中五项，未测终端吞吐量。
