# B150　终端打开 powershell.exe 时怎么办

[sweep4 的复查](sweep4.md)里，终端一开就关，借来的 powershell.exe 没做事就退了 0。
按 [ADR 0322](../adr/0322-publish-the-base-runtime.md)，主包只放自己写的 [转发器](../../base/shell/powershell.c)（MIT）。
[打包](../../base/pack.sh)时直接覆盖两种位数的空壳。空壳没有能回退去用的功能，留着还可能让不同路径开到不同程序。
系统目录照旧有一份，[默认 PATH 的题](../../tools/nt-answers/q_env.h)里还有 WindowsPowerShell\v1.0，那里也放一份。
没有打包 Windows PowerShell 5.1，也没有把 PowerShell 7 放进主包。

## 命令怎么传

依据 [about_PowerShell_exe（5.1）](https://learn.microsoft.com/en-us/powershell/module/microsoft.powershell.core/about/about_powershell_exe?view=powershell-5.1) 和
[about_Pwsh（7.6）](https://learn.microsoft.com/en-us/powershell/module/microsoft.powershell.core/about/about_pwsh?view=powershell-7.6)，
只比较宿主参数。到了命令、脚本名或没认出的参数就停止检查，脚本后面的同名参数也照抄。表里三项没有文档支持的等价换法。

| 5.1 | 7.6 文档 | 找到了 pwsh.exe 时 |
| --- | --- | --- |
| `-PSConsoleFile 文件` | 没列这个参数。会话配置文件和旧控制台文件用途不同 | 说明不能载入，退 1 |
| `-EncodedArguments 字符串` | 没列这个参数。`-EncodedCommand` 给的是命令，换过去会把数据当代码 | 说明不能转换，退 1 |
| `-Version 版本号` | 同名开关打印版本就退出，不能选择旧引擎 | 有后续参数的 `-Version`、`-v` 报错退 1。单独给开关时交给 7，5.1 怎么答待问 |

两边共有的开关原样给，包括 `-Command`、`-File`、`-EncodedCommand`、`-ExecutionPolicy`、`-WindowStyle` 和帮助。
这不保证脚本在两个引擎下行为相同。没有自己实现 5.1 的参数缩写规则。

- 查找次序是本项目的决定。先看 `KEAINIE_PWSH` 指定的 Windows 可执行文件完整路径，再按 PATH 次序找 pwsh.exe，
  最后看 `%ProgramFiles%\PowerShell\7` 和 `%ProgramW6432%\PowerShell\7`（让 32 位程序也找得到 64 位附件）。
  只收有盘符的绝对路径，跳过空项和相对目录，避免误开当前目录里的同名程序。没实现 UNC 查找。
- 依据 [Parsing C command-line arguments](https://learn.microsoft.com/en-us/cpp/c-language/parsing-c-command-line-arguments) 的首项规则，
  从 GetCommandLineW 只去掉自己的名字。给新程序名加双引号，接上原来的空白和剩余全文。
  依据 [CreateProcessW](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-createprocessw)
  另传程序路径，不经 cmd 转义。用 STARTF_USESTDHANDLES 和继承，等进程对象有信号再取 DWORD 退出码。
- 依据 [SetConsoleCtrlHandler](https://learn.microsoft.com/en-us/windows/console/setconsolectrlhandler)，不另开控制台或进程组。
  转发器自己处理 Ctrl-C，子进程直接从同一个控制台收，避免用会传给后代的忽略开关。
- 依据 [GetConsoleMode](https://learn.microsoft.com/en-us/windows/console/getconsolemode) 看标准输入。没装、标准输入是控制台、只给交互用的选项时，
  先在标准错误写中文和英文各一行，再开 `%ComSpec%`，不把 PowerShell 参数拼给它。启动或等待失败退 1。
  有命令、标准输入重定向、要求非交互或看不准要做什么时，只报没装，**暂退 0，命令没有运行**。不能据这个 0 推断脚本成功。
  文案在 [powershell.rc](../../base/shell/powershell.rc)，控制台写宽字符，重定向写 UTF-8。

## 为什么没装时暂留 0

5.1 文档里命令失败用 1。这里按任务里的兼容例外保留旧值。
[安装记录](targets.md)里装过的 7-Zip、PuTTY 和 Ditto 的安装包这次没给，记录也说测完删了。
在 tools/milestones 的脚本和自制安装包源码中没找到直接调用 powershell 或 pwsh 的地方。没联网取第三方包。

照 [M10](../../tools/milestones/M10-install.sh) 在新家里用 [msi.c](../../tools/milestones/install/msi.c) 做包，payload.py 给 64 块。
先原样静默安装，再在临时副本把 RunReport 启动的 demo64.exe 换成只退 0 或 1 的小程序。
照 msi.c 的 CustomAction 表，1106 忽略返回值，1042 去掉了 64 这一位。每次成功后比装下的程序、卸掉再测。
以下为原输出摘录，install 是 Mac 一侧看到的退出码。

```text
48 个文件，9 个部件
orig install=0
demo64.exe cmp=0
1106-0 install=0
demo64.exe cmp=0
1106-1 install=0
demo64.exe cmp=0
1042-0 install=0
demo64.exe cmp=0
1042-1 install=67
1042-1 demo64.exe absent
```

同一动作检查返回值时从装得上变成装不上。这个对照量的是退出码的影响，没证明任何一个第三方包会调用 PowerShell。
还不能排除已有安装包把辅助步骤的失败当成整包失败。没有按调用程序名字分流。要改回 1，先在原来装得上的那批包里查子进程记录，再对照装、卸结果。

## 可选附件，待核对

按 ADR 0322，在 [addons.rs](../../crates/keainie-wine/src/addons.rs) 单列 MIT 的 PowerShell 7.6.11。
维护者已核对[官方发布页](https://github.com/PowerShell/PowerShell/releases/tag/v7.6.11)的
`PowerShell-7.6.11-win-x64.zip`的字节数和 SHA-256（见下文）。发布前还要核对包内许可证、第三方声明和根目录的 pwsh.exe。
预留地址是 `https://github.com/LexZeon/keainie/releases/download/wine-addons-1/PowerShell-7.6.11-win-x64.zip`。
附件尚未发布，代码里大小为 0，摘要空，点名也当没有这一项。

填好后只有库调用 `addons::add` 明说 `Some("powershell")` 才会装。没有新开 CLI 或界面入口。
默认补齐仍只管 Mono 和 Gecko。沿用下载校验、临时目录、改名和锁回只读的流程。官方 zip 按根目录直接放程序处理。
[底座](../../base/crates/host/src/bundled.rs)把 share/wine/powershell 下的版本目录只读挂到
`C:\Program Files\PowerShell\7`，环境里原有的目录优先。假 zip 安装和只读挂载分别做了单测。

照微软文档「Installing PowerShell on Windows」的 ADD_PATH 和「Application Registration」的 App Paths，
只在挂载成功时给系统 Path 和无登记项的起始 PATH 追加 `C:\Program Files\PowerShell\7\`，
并把 `App Paths\pwsh.exe` 的默认值设为这下面的 pwsh.exe。两种位数共用。
附件状态随 Gecko 一起算进种子的记号。已有环境的登记项优先，不改父进程传给子进程的环境。

## 离线复测

依据 [ConPTY 的题](conpty.md) 建私有伪控制台，假程序就绪才送 0x03。
[这道题](../../tools/nt-answers/powershell.c) 自己兼任假 pwsh.exe 和假 ComSpec。用三条独立管道核对输入和两个输出。
原文里有制表符、空参数、中文、转义的双引号、结尾反斜杠、命令里的 -Version 和尾空格。
另外真开底座带的 cmd.exe，给它一行 `exit 75`。脚本只用本地已有的运行时，开 headless，另建临时家。

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_BUILD_JOBS=4
rt="$PWD/cx-things/rt"
KEAINIE_BASE_LANG=zh-Hans tools/nt-answers/powershell.sh "$rt/bin/keainie-base" "$rt/lib/wine/x86_64-windows/ntdll.dll"
```

两种位数都编过。用 objdump -p 查自己编的两份，均为 `Subsystem 00000003 (Windows CUI)`，只引入 KERNEL32 和 C 运行库。
脚本退出 0，三组的 13 行答案相同。只摘第一组。

```text
i386 -> i386
答 原文和三条管道	74 OK
答 Ctrl-C	73 OK
答 旧版本	1 OK
答 控制台文件	1 OK
答 编码参数	1 OK
答 ProgramFiles	74 OK
答 PATH	74 OK
答 没装，管道	0 OK
答 没装，命令	0 OK
答 没装，文件	0 OK
答 没装，编码命令	0 OK
答 没装，交互	72 OK
答 没装，命令提示符	75 OK
END
```

另外两组为 `x86_64 -> x86_64` 和 `i386 -> x86_64`。最后一组用 WindowsPowerShell\v1.0 下的副本。
初版资源里的中文在伪控制台变成乱码，交互用例报 FAIL。改成 UTF-8 资源，点名取中文再转宽字符。
简体中文下另测命令重定向，标准错误里有一行「没有安装 PowerShell 7，未执行命令。」。

在临时副本把 `line[1 + len]` 的结束双引号换成空格，重新编。坏的和正常的接连跑同一份题，摘录如下。

```text
bad/x86_64-windows exit 1
答 原文和三条管道	33 FAIL
输出 [] 错误 []
答 Ctrl-C	33 FAIL
x86_64-windows exit 0
答 原文和三条管道	74 OK
答 Ctrl-C	73 OK
```

没跑完整 pack.sh，没开图形终端。这个克隆里的 tools/milestones/dotnet.sh 用的是 Mono，没找到 pwsh.exe 用例。
这轮没验真正的 PowerShell 7，也没在真 Windows 上跑。

## 检查和限制

Rust 命令用 nice、离线、锁定依赖，编译和测试给 -j 4。主仓库和 base 都跑了 `cargo fmt --all --check`。
主仓库给 `-p keainie-wine`，base 分别给 `--target aarch64-apple-darwin` 和 `--target x86_64-apple-darwin`。
Clippy 用 `--all-targets -- -D warnings`。两份构建脚本和题的脚本都跑了 shellcheck。

```text
fmt exit 0
clippy exit 0
base fmt exit 0
aarch64 clippy=0
x86_64 clippy=0
shellcheck=0
test addons::tests::powershell_is_opt_in_and_a_zip_has_no_outer_directory ... ok
test result: ok. 7 passed; 0 failed; 0 ignored; 0 measured; 168 filtered out; finished in 0.33s
aarch64 bundled=0
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 516 filtered out; finished in 0.01s
x86_64 bundled=0
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 568 filtered out; finished in 0.00s
```

**全量测试没过**。keainie-wine 的 9 项下载测试在 download.rs:510 绑定本地监听时被拒，另 1 项在 shader_cache.rs:619 没取到用户缓存目录。

```text
called `Result::unwrap()` on an `Err` value: Os { code: 1, kind: PermissionDenied, message: "Operation not permitted" }
Mac 上总有用户缓存文件夹
test result: FAILED. 162 passed; 10 failed; 3 ignored; 0 measured; 0 filtered out; finished in 1.67s
```

base 的 `cargo test --all --no-fail-fast` 两种目标都退 101。下面两行先 aarch64 后 x86_64，是 base-host 库测试，
最后一段是两边相同的失败目标。aarch64 这一次包含新增挂载测试的一处路径笔误，已改，随后单跑该测试两种目标都过，没重跑整套。
其他失败涉及网络、目录监视、系统信息、通知、窗口等，没逐个确定原因。base-nt 库测试两边都是 947 项过。

```text
test result: FAILED. 447 passed; 66 failed; 4 ignored; 0 measured; 0 filtered out; finished in 16.71s
test result: FAILED. 485 passed; 79 failed; 5 ignored; 0 measured; 0 filtered out; finished in 19.44s
assertion `left == right` failed: 建不了 Cocoa 窗口
error: 3 targets failed:
    `-p base-host --lib`
    `-p base-host --test adapters`
    `-p base-host --test mac_window`
```

底座和工具还有下面这些输出。nice 启动了命令，调优先级被拒。底座的跨进程句柄服务不能用，临时目录长时还会报路径太长。
这轮只核对了本题用到的继承和伪控制台。没提权，没换办法开监听。target-cx 开始时已有 1,762,964 KiB，
两套测试分开清理本轮生成的大文件。量到的目录总量一度有 3,032,832 KiB，按新增量算约 1.21 GiB，收尾时为 1,426,788 KiB。

```text
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
底座：别的进程往这个进程放不了句柄：path must be shorter than SUN_LEN
底座还没做这个系统调用的这种用法：NtFsControlFile（0x39）
```

## 交给真 Windows 的题

请在干净的 64 位和 32 位 cmd 里分别问，记下系统版本、进程位数、是否另装了 7、标准输出、标准错误和下一行的 `echo %ERRORLEVEL%`。以下没有预填答案。

1. `where powershell`、`where powershell.exe`、`where pwsh` 各列几行、次序和路径是什么？直接开系统目录和 WindowsPowerShell\v1.0 下面的 powershell.exe 哪些存在？
2. `powershell -v`、`powershell -Version` 不带值、`powershell -v 5.1 -NoProfile -Command "exit 23"` 各怎样？若进入提示符，记下以后用 exit 退出。
3. `powershell -NoProfile -Command "exit 23"`、`powershell -NoProfile -File - <nul`、`powershell -NoProfile -EncodedCommand AAAA` 各退多少？把长开关换成 -c、-f、-ec 再问一次。
4. 在伪控制台里跑 `powershell -NoProfile -Command "Start-Sleep 30"`，发一次 Ctrl-C。命令是否结束、宿主是否仍在、退出码多少？在装有 7 的机器上对 pwsh 重复。

## 真的 PowerShell 7 在底座上（2026-12-27）

官方的 7.6.11（长期支持版，win-x64 压缩包 109631526 字节，sha256
6be9b24d7675e053209e4c7a388f01524d95c8eb083523b45ee40523d91a463a，和发布页说的一致）放进运行时的 `share/wine/powershell/`，
经自己写的 `powershell.exe` 转过去：头一回 7.7 秒，往后 1.3 秒。退出码、表格、颜色、报错、对象运算都对。

十种命令行拿同一份题问了真 Windows Server 2025（7.4 起都带着 pwsh）：九种逐字一样，包括「前面是表格、后面紧跟 `exit 7`，表格印不出来」
这种脾气。不一样的是没有终端时的代码页：那边的机器是 65001，我们是 1252（没有控制台时 `GetConsoleCP` 答 0，见 BACKLOG B152 前后几条）。

## 只挂附件时怎么找到 pwsh（2026-12-27）

按上面的 ADD_PATH 和 App Paths，在本克隆的临时运行时树里挂一个只印 mock-pwsh 的 x64 小程序。
只用本地 cx-things 的运行时文件。第一次没连 x86_64-unix，底座提示版本串找不到，补上再测。
先读 PATH 和 HKLM 的默认值，把这个进程的 PATH 缩到只有系统目录，用 ShellExecuteExA 打开 pwsh、等进程。
另起 cmd.exe /c pwsh。两个入口都没写扩展名。两种位数的调用方输出相同，四次退出码都是 0。
这里没用真正的 PowerShell 包，没有下载或发布。标准错误里的沙盒提示同[拖放实测](drop.md)。

```text
mock-pwsh
PATH=C:\Windows\system32;C:\Windows;C:\Windows\System32\Wbem;C:\Windows\System32\WindowsPowerShell\v1.0\;C:\Windows\System32\OpenSSH\;C:\Program Files\PowerShell\7\
app=0 C:\Program Files\PowerShell\7\pwsh.exe
shell=1 wait=0
mock-pwsh
```

附件、挂载、登记项和起始环境的单测摘录：

```text
test addons::tests::powershell_is_opt_in_and_a_zip_has_no_outer_directory ... ok
test run::tests::powershell_at_start_and_after_an_installer_edits_path ... ok
test bundled::tests::what_the_runtime_carries_is_mounted_where_the_borrowed_dlls_look ... ok
test system_keys::tests::powershell_is_in_both_views_only_when_mounted ... ok
```
