# 伪控制台第二轮和 AF_UNIX

**合进来以后在沙盒外又问了真 Windows、又跑了一遍（下文写着「待问」「没验证」的以这几行为准）：**

- 屏幕题 `ptyscreen.c` 58 行、转义和按键题 `ptyvt.c` 107 行，两种位数都和真 Windows 2025 一字不差。头一回只差三十多行：认不得的转义断在半截（`ESC[2 q`、`ESC(B`、`ESC[>4;2m` 剩下的字母给画到屏幕上），插行删行、上下滚、反向换行、存取光标、画线字、二五六色和真彩、换行回行首都照真答案补上；修饰键另有自己的按下松开；程序要原样按键（neovim、ssh、MSYS2）时给原样的字节；缓冲区跟着窗口走。
- AF_UNIX 父子互查互传（`afunixchild.c`）两种位数都通，和真 Windows 一样。
- 真软件：Alacritty 点名开 cmd.exe，提示符、打字、关窗口都对。
- 还没做：格子里只记十六色（重画以后真彩降成最近的一个）、鼠标、表情在重画后成了替换字。

依据 [conpty](../../tools/nt-answers/conpty/windows-2025.tsv)、[conptystd](../../tools/nt-answers/conptystd/windows-2025.tsv)、[afunix](../../tools/nt-answers/afunix/windows-2025.tsv) 三份 Windows Server 2025 答案。下面只把这三份叫真机结果。其余实测是本地底座的答案。用 rtq15 的 ntdll、kernelbase、ws2_32 和三个 .so，另编底座，独立 KEAINIE_HOME、无窗口、单显示器、en-US。没改运行时、补丁 0065 和 0066。

## 先审旧服务

依据 [Creating a Pseudoconsole session](https://learn.microsoft.com/windows/console/creating-a-pseudoconsole-session) 和 [ClosePseudoConsole](https://learn.microsoft.com/windows/console/closepseudoconsole)。旧服务在收到回答用的 fd 后同步等完整请求。发半个头就停住，整条屏幕线程都等。等输入的客户退出后，服务还留着它的 fd，下次有输入也可能交给已经走了的程序。旧版按包解码，拆成三次的一个汉字会变成三个替换字符。先跑新增测试的结果如下。

```text
test result: FAILED. 5 passed; 3 failed; 0 ignored; 0 measured; 563 filtered out; finished in 2.01s
```

`base/crates/host/src/conpty.rs`、`conpty/service.rs` 给单次收发设 500 毫秒超时，控制通知不阻塞，清退断开的读者和屏幕句柄。原来的管道已是非阻塞，接收和子进程接手 fd 时已有 CLOEXEC，没复现 exec 后还漏给别的进程。没有改普通管道。等读和通知各最多 256 个，记录最多 65536 条，屏幕最多 262144 格，另开的屏幕最多 16 个。输出积到 1 MiB 后新写入答资源不足，查询、关闭照收，堵住期间的重画合并。最后一次写进来的那包或重画会超过水位，最多再加一包转换后的文字或一幅屏幕。收发超时针对一次系统调用，没测客户故意持续以极低速分段发请求。

反复跑 conptystd 时曾出现下列错误。单次查询丢失时，程序有时把控制台判成 NUL，有时查不到尺寸。另用一个客户交替调用 GetConsoleMode、GetConsoleScreenBufferInfo 一万次，记录失败次数。

```text
答 PtyStd/none/said0/not	CNC 81x26 437 437 1
答 PtyStd/none/saidpipe/not	CCC 0x0 437 437 1
failed=264
```

两边记日志，服务端有时没读到私有连接的请求头，客户也收不到回复。只留住回复端仍重现。现由服务端接手文件描述符后先写一个确认字节，客户等到确认才关掉交出的那头。确认最多等 3 秒，读键没有这个限制。底层出现空读的原因还不确定。加了 repeated_handoff 测试，循环一千次。

优化版再跑三轮，每轮一万次。

```text
failed=0
failed=0
failed=0
```

## 一、标准句柄和代码页

依据 conptystd.c，只对明确指定 HPCON 的客户逐格处理。未指定标准句柄且继承时，没继承到的号码保留空位，否则孩子启动时碰巧拿它开别的文件，NUL 一组会读成 NNN。普通子进程仍走 stdgui.c 的规则。改动在 `base/crates/host/src/{calls,run,child,cli,conpty}.rs`、`base/crates/nt/src/handles.rs`。依据 [GetConsoleWindow](https://learn.microsoft.com/windows/console/getconsolewindow)，`calls/console.rs` 在客户进程的窗口表登记仅消息窗口。没建 Mac 窗口，也没做到多个进程看见同一个窗口。

依据 [Console Code Pages](https://learn.microsoft.com/windows/console/console-code-pages) 和 conpty.c，父进程从 PEB 的 OEM 表取编号交给服务端。复用 `nls.rs` 的表，输入和输出可分别切换。外面的管道一直用 UTF-8。输出留下不完整的 UTF-8 尾部或双字节头字节，输入按字节分次交还。输出模式 7 只在伪控制台生效。还要问真机，半个字时切页、混着调用宽字和字节读、一次只给一个字节的缓冲区分别怎样。

优化版连跑三轮。conpty 的 64 位和 32 位都和同一份答案比较。conptystd 只去掉真机没写的 console/quiet/inherit。去掉行首的「答 」和换行符，照原顺序比较所有字段。

```text
conpty 19 match True
conptystd 23 match True
conpty32 19 match True
conpty 19 match True
conptystd 23 match True
conpty32 19 match True
conpty 19 match True
conptystd 23 match True
conpty32 19 match True
```

下面摘出最后一轮的原始行。32 位另有一条警告，没查明哪个请求触发。

```text
答 标准0	控制台 0x1f7
答 标准1	控制台 0x7
答 标准2	控制台 0x7
答 代码页	437 437
答 改后	100x32 窗口100x32
答 关闭事件	2
答 PtyStd/none/said0/not	CCC 81x26 437 437 1
答 PtyStd/none/said0/inherit	CCC 81x26 437 437 1
答 PtyStd/none/saidpipe/not	CCC 81x26 437 437 1
答 PtyStd/none/saidpipe/inherit	CPC 81x26 437 437 1
答 PtyStd/pipe/quiet/not	PPP 81x26 437 437 1
答 PtyStd/pipe/quiet/inherit	XXX 81x26 437 437 1
答 PtyStd/nul/quiet/not	NNN 81x26 437 437 1
答 PtyStd/nul/quiet/inherit	XXX 81x26 437 437 1
答 PtyStd/console/quiet/not	CCC 81x26 437 437 1
底座还没做这个系统调用的这种用法：NtFsControlFile（0x39）
```

普通控制台用 stdgui.c 比 rtq15 和新底座。起初把接文件的旧版输出和接管道的新版输出比较，类型字段不同。统一接管道之后 185 行逐字节一致。下面 True 表示与旧底座相同，没拿这道题跟 Windows 比。

```text
stdgui 185 True
```

## 二、屏幕和输入

依据 [Console Functions](https://learn.microsoft.com/windows/console/console-functions)、[Console Screen Buffers](https://learn.microsoft.com/windows/console/console-screen-buffers) 和 [Console Virtual Terminal Sequences](https://learn.microsoft.com/windows/console/console-virtual-terminal-sequences)。`base/crates/nt/src/{console,dos,file,wait}.rs` 接控制码、屏幕设备和共用的可等输入事件。宿主 `conpty/service/grid.rs` 管字色、方块、填充、裁剪滚动、尺寸、窗口、光标和重画。`vt.rs` 跨包读 CSI 和 OSC，跟踪常用光标指令、16 色、擦除、滚动区、备用屏和标题，位置查询由服务端直接答。`keys.rs` 把外面的输入变成按键，处理方向键、功能键、修饰键和六项的 Win32 输入，行输入和原始记录从同一队列取。屏幕始终只由服务线程改。

[ptyscreen.c](../../tools/nt-answers/ptyscreen.c) 自己起子进程。请在真 Windows 的可写目录运行，保留整份输出。依据文档，预计写回 xy 和 20、21，光标大小 36、不可见，越界失败，备用屏的 Y 不覆盖主屏，位置回答 ESC[3;3R，空输入等待超时。有待真机确认的包括宽字两格的值和覆盖一半后的另一格、伪控制台能否独立改缓冲区和窗口、滚动后的颜色、Ctrl 和 Alt 是否另送修饰键记录、方向键的增强位、位置回复和改大小的记录顺序。按键分批取受调度影响。

[ptydrive.c](../../tools/nt-answers/ptydrive.c) 和两道程序共用的 [ptydrive.h](../../tools/nt-answers/ptydrive.h) 把终端输出送到标准输出，每隔半秒送一段十六进制输入，写 resize 改成 90×30。下面用 MinGW 编译，命令行参数分别是完整命令和各批输入。

```sh
nice x86_64-w64-mingw32-gcc -O2 -municode ptyscreen.c -o ptyscreen.exe
nice x86_64-w64-mingw32-gcc -O2 -municode ptydrive.c -o ptydrive.exe
ptydrive.exe "C:\vim.exe -Nu NONE -i NONE -n checked.txt" 6948656c6c6f 1b 3a77710d
ptydrive.exe "cmd.exe" 6563686f206f6b0d 1b5b410d 7479706520636865090d 657869740d
```

还没覆盖所有 VT 指令、真彩色、完整 Unicode 字形簇、非 BMP 格子、所有编辑键和重复计数。单独 Esc 和 Alt 的前缀等 40 毫秒区分。收到程序的 ESC[?9001h 会发给外面，六项输入记录在未启用时也能解。未验证所有键盘布局、客户退出后其他客户继续使用同一屏幕、重画在具体图形终端的显示。没有运行图形终端。

依据 [Console Input Buffer](https://learn.microsoft.com/windows/console/console-input-buffer)，即使客户只剩一条 Windows 线程，终端也能在进程外唤醒它。限时等待能通过，补测 INFINITE 才发现底座误判成没人能触发。wait.rs 在要睡下去时识别控制台输入，普通控制台本来就已触发。下面是同一临时客户前后两次的等待结果、GetLastError 和毫秒数。成功时错误值无意义。终端约半秒后送字母 a。

```text
wait=4294967295 error=1 elapsed=0
wait=0 error=0 elapsed=406
```

### 底座的屏幕考题实录

三轮输出逐字节相同。按键行前四项分别是等待结果、记录数、预览数和读出数。每个按键依次是按下标志、虚拟键、字符、修饰位，后三项用十六进制。

```text
答 控制台窗口	1 1 0
答 OEM	437 437 437
答 定位	1 0
答 字节	1 0
答 读原页	1 0
答 原页字节	1 82
答 输出页	1 0
答 输入页	1 0
答 读新页	1 0
答 新页字节	2 c3 a9
答 分段一	1 0
答 分段二	1 0
答 宽字窗口	0 0 79 24
答 宽字	1 0 80x25 4,1 00e9/0007 4e2d/0107 4e2d/0207 0020/0007 0020/0007 0020/0007
答 方块	1 0
答 读方块窗口	0 0 79 24
答 读方块	1 0 80x25 4,1 0041/000a 0042/000b 0020/0007 0043/000c 0044/000d 0020/0007
答 写字	1 0
答 写颜色	1 0
答 读字	1 0
答 读颜色	1 0
答 字色	0078 0079 20 21
答 填字	1 0
答 填颜色	1 0
答 填完窗口	0 0 79 24
答 填完	1 0 80x25 4,1 0021/002a 0079/0015 0020/0007 0043/000c 0044/000d 0020/0007
答 滚	1 0
答 滚完窗口	0 0 79 24
答 滚完	1 0 80x25 4,1 0041/000a 0041/000a 0020/0007 0021/002a 0079/0015 0020/0007
答 设光标	1 0
答 读光标	1 0
答 光标	36 0
答 越界	0 87
答 建屏	1 0
答 切屏	1 0
答 大小	1 0
答 窗口	1 0
答 另屏窗口	1 1 70 20
答 另屏	1 0 90x40 0,0 0020/0007 0020/0007 0020/0007 0020/0007 0020/0007 0020/0007
答 切回	1 0
答 原始	1 0
答 空队列等待	258
答 送键	1 0
答 自己送	0 1 1 1 1/5a/5a/10
答 转义	1 0
答 转义后窗口	0 0 79 24
答 转义后	1 0 80x25 2,2 0041/0004 0042/0004 0020/0004 0058/0004 0020/0007 0020/0007
答 问位置	0 6 6 6 1/0/1b/0 1/0/5b/0 1/0/33/0 1/0/3b/0 1/0/33/0 1/0/52/0
答 备用窗口	0 0 79 24
答 备用	1 0 80x25 2,1 0059/0007 0020/0007 0020/0007 0020/0007 0020/0007 0020/0007
答 标题	4 1
答 主屏窗口	0 0 79 24
答 主屏	1 0 80x25 2,2 0041/0004 0042/0004 0020/0004 0058/0004 0020/0007 0020/0007
答 一直等键	0
答 外面送	0 10 10 10 1/26/0/100 0/26/0/100 1/70/0/0 0/70/0/0 1/25/0/108 0/25/0/108 1/43/3/8 0/43/3/8 1/41/61/2 0/41/61/2
答 按键模式	0 1 1 1 1/41/61/0
答 改大小	0 1 1 1 事件4/90/30
答 子进程	0
END
```

### 真软件和堵管道

用工作目录 cx-things/gvim 里的控制台版 vim.exe。驱动送 iHello、Esc、:wq 和回车。下面是退出码、管道字节数和重新打开 checked.txt 读到的全部字节。再起 cmd.exe，只送一次 echo ok，下一次送上箭头和回车。送 type che 和 Tab 后，在同一行重新画出文件名。下列 cmd 输出用 ^[ 表示 ESC，^M 表示回车。

```text
vim.new 0 104597
typed b'Hello\r\n'
cmd.new 0 242
C:\>^[[?25l^[[3;5H^[[?25hecho ok^M
ok^M
^M
C:\>^[[?25l^[[6;5H^[[?25hecho ok^M
ok^M
^M
C:\>^[[?25l^[[9;5H^[[?25htype che^[[?25l^[[9;5Htype checked.txt^[[?25h^M
Hello^M
^M
C:\>^[[?25l^[[12;5H^[[?25hexit^M
```

另用临时驱动建 80×25 伪控制台，外面始终不读，客户按每次 64 KiB 写字，失败后接着查模式并退出。第 18 次写返回 1450，模式仍能查。父进程等到客户退出，关闭走满约 5 秒排空期限。这个试验验证了限流和关闭，没有量进程的峰值内存。

```text
writes=17 error=1450
mode=7
wait=0 close_ms=5000
```

## 三、本地套接字

依据 [AF_UNIX comes to Windows](https://devblogs.microsoft.com/commandline/af_unix-comes-to-windows/) 和 afunix.c。`base/crates/nt/src/socket.rs` 识别协议 0 的本地流和填满 108 字节的 UTF-8 名字，路径单独解，不扩大 IP 地址。`base/crates/host/src/calls/socket.rs` 按 Windows 当前目录和盘符找文件。`files.rs`、`files/nolinks.rs` 复用已有文件身份和描述符。`net.rs`、`net/{mac,local}.rs` 使用非阻塞流和原有收发、监听、接受逻辑。独占建可见文件，私有目录下的短名来自设备号和 inode，不把文件内容当地址。长目录时以环境的文件身份在用户临时目录另分目录。两端取本机凭据和 LOCAL_PEERPID，核对用户和环境进程表，再换算底座进程号。查进程写一个 DWORD，回答长度为零。

原版创建答 10047。第一次全题的 Mac 绑定被沙盒拒绝。该题自己还会问后续几行，未再启动含绑定的考题。下列为该次输出节选。

```text
答 socket	1 0
答 未连接查进程	0 10022 字节0 本进程0
答 路径不存在时连接	0 10061
答 bind	0 10013
答 关闭后文件在	1
答 已有普通文件	0 10048
答 路径太长	0 10013
底座：绑定本地套接字：Operation not permitted (os error 1)
```

失败时错误地留下了文件，现改为创建时带删除标记，成功才撤掉。未连接时改用 STATUS_NOT_SUPPORTED。只复测到绑定前，没再调本地地址绑定。以下三行和真机相同。

```text
答 socket	1 0
答 未连接查进程	0 10045 字节0 本进程0
答 路径不存在时连接	0 10061
```

成功绑定、失败清理、监听、连接、收发、关闭残留、跨用户和环境隔离都没验过。108 字节只通过了解析单测。新增 [afunixchild.c](../../tools/nt-answers/afunixchild.c) 已编译，未执行。请真机核对父子互查和互传是否答 1。还要问短地址、无效 UTF-8、空路径、其他协议和非阻塞连接的错误。未实现本地套接字的 getsockname、getpeername 路径回报和 ConnectEx 随连接发送。没有证据表明现有实现能跑通跨进程全题。

## 检查和实测条件

在 base 工作区用 nice，Cargo 离线、四个作业、关闭增量编译和 dev、test 的调试信息。下列为脚本记的退出码。两种架构的 Clippy 都用了 --all-targets -- -D warnings。base-nt 单测筛 wait、console、dos、socket、file、handles，base-host 筛 conpty、console、child::tests、nls::code_page_tests。伪控制台的宿主实现只在 x86_64 编译。没有跑全仓检查。

```text
fmt=0
x86_64-apple-darwin clippy=0
aarch64-apple-darwin clippy=0
```

下面按 x86_64、aarch64 各列三行，依次是 base-nt、base-host 和另跑的两个文件删除标记测试。

```text
test result: ok. 46 passed; 0 failed; 0 ignored; 0 measured; 896 filtered out; finished in 0.04s
test result: ok. 30 passed; 0 failed; 0 ignored; 0 measured; 550 filtered out; finished in 2.00s
test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 578 filtered out; finished in 0.09s
test result: ok. 46 passed; 0 failed; 0 ignored; 0 measured; 896 filtered out; finished in 0.06s
test result: ok. 13 passed; 0 failed; 0 ignored; 0 measured; 503 filtered out; finished in 0.01s
test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 514 filtered out; finished in 0.01s
```

调度优先级和外部进程放句柄在沙盒里受限，命令本身继续执行。没有提权或改用别的途径。下列是原警告。

```text
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
```

三次分别故意把初始模式改回 3、让光标定位错一行、让上箭头报成右箭头。每次复原后才做下一次。下面是三次失败行。

```text
test conpty::service::tests::split_output ... FAILED
test conpty::service::tests::vt_split_and_restore ... FAILED
test conpty::service::tests::keys_and_resize ... FAILED
```

## 普通系统调用和普通控制台

依据 [base-bench](../../tools/base-bench/bench.c)，前六项用命令行点名。最后一项用临时小程序打开普通 CONOUT$，用 QueryPerformanceCounter 包住连续 400000 次 GetConsoleMode，检查每次都成功，模式为 3。新旧底座使用同一个 rtq15 的 ntdll、同一个测试目录。每组各跑八轮，每轮交换先后。列依次是项目、rtq15 中位数、新编底座中位数、变化，时间单位为纳秒。五组在不同时间跑，负载有变动，各看同一组里的新旧差值。没测伪控制台的吞吐量。

第一组发现普通模式查询慢了 15.79%。

```text
unknown_number	63.65	59.50	-6.52%
NtSetEvent	88.75	86.15	-2.93%
NtWaitForSingleObject_signaled	92.20	92.00	-0.22%
NtReadFile_4	1059.05	1065.65	+0.62%
NtWriteFile_4	2461.35	2387.30	-3.01%
NtOpenFile_NtClose	25426.85	25529.30	+0.40%
GetConsoleMode	139.95	162.05	+15.79%
```

第二组在 calls/console.rs 直接用栈上的四个字节回答普通模式查询，省去一次堆分配。

```text
unknown_number	55.90	55.10	-1.43%
NtSetEvent	79.15	74.70	-5.62%
NtWaitForSingleObject_signaled	82.80	81.10	-2.05%
NtReadFile_4	941.35	931.55	-1.04%
NtWriteFile_4	1956.30	1946.75	-0.49%
NtOpenFile_NtClose	20363.50	20325.10	-0.19%
GetConsoleMode	132.15	99.45	-24.74%
```

第三组包含伪控制台的描述符交接确认。

```text
unknown_number	54.85	54.75	-0.18%
NtSetEvent	79.50	76.45	-3.84%
NtWaitForSingleObject_signaled	81.05	81.95	+1.11%
NtReadFile_4	916.25	914.25	-0.22%
NtWriteFile_4	1853.85	1851.40	-0.13%
NtOpenFile_NtClose	19706.15	19454.55	-1.28%
GetConsoleMode	131.40	99.05	-24.62%
```

第三组已触发事件的等待多 0.9 纳秒，另做十六轮只测这项。

```text
NtWaitForSingleObject_signaled	81.50	83.10	+1.96%
```

第四组补了单线程无限等键，把睡前判定放在单独函数里。

```text
unknown_number	56.40	56.50	+0.18%
NtSetEvent	81.75	81.35	-0.49%
NtWaitForSingleObject_signaled	81.65	90.65	+11.02%
NtReadFile_4	947.30	962.80	+1.64%
NtWriteFile_4	1922.55	1909.70	-0.67%
NtOpenFile_NtClose	19921.55	20353.35	+2.17%
GetConsoleMode	134.60	102.65	-23.74%
```

第五组是最终优化版。上组已触发等待慢了 11.02%。按 q_wait.h 和 ADR 0194，calls.rs 对不用先查 APC、没有超时的单对象等待先尝试取一次。已经取到就不再拿等待名单的锁，没取到才记变化代数、复查和登记。真正要睡的会多查一次，没量这部分的额外时间。

```text
unknown_number	58.05	58.35	+0.52%
NtSetEvent	86.70	81.60	-5.88%
NtWaitForSingleObject_signaled	86.00	77.00	-10.47%
NtReadFile_4	1098.35	1055.05	-3.94%
NtWriteFile_4	2788.50	2462.25	-11.70%
NtOpenFile_NtClose	26730.85	28614.00	+7.04%
GetConsoleMode	141.30	107.90	-23.64%
```

临时客户依次等已触发的自动重置事件、零超时再等、等另一条线程触发、等线程结束、等无效句柄。改动前后输出相同。

```text
0 258 0 0 4294967295
0 258 0 0 4294967295
```

第五组里打开再关闭慢了 7.04%，未知调用号多 0.30 纳秒。另做十六轮只测这两项。打开再关闭的差值换了方向，旧版单轮在 24.4 到 60.2 微秒之间，新版在 25.1 到 54.3 微秒之间。未知调用号复测多 0.20 纳秒。不能从这些数保证所有普通系统调用都没有变慢。

```text
unknown_number	57.05	57.25	+0.35%
NtOpenFile_NtClose	29684.80	27584.75	-7.07%
```
