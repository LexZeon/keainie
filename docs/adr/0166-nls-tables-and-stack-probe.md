# 0166：底座照 Wine 的 unix 侧给 NLS 表；Wine 清新线程的栈以前先一页页往下碰

- 状态：已采用（x86_64 上经钉死的 k6 运行时验证，2026-12-13）
- 日期：2026-12-13
- 关联：ADR 0143（线程的栈）、ADR 0162（第 ② 关走 ntdll.dll 自己的启动流程）、ADR 0164、ADR 0165

## 背景
ADR 0165 以后，用带补丁的 ntdll.dll 跑 hello.exe，会崩在 kernelbase.dll 的 `init_locale` 里。它要语言、代码页、排序、
规范化的表（NLS 表）：
- `RtlGetLocaleFileMappingAddress` 要用 `NtInitializeNlsFiles`；
- 排序表、规范化表要用 `NtGetNlsSectionPtr`；
- ntdll.dll 自己的 `locale_init` 也要用它拿大小写表和 ANSI、OEM 代码页表，再填进 PEB。

这两个调用底座都还没做，所以拿到的地址是乱的。

这两个调用没有公开文档，是 Wine 的 ntdll.dll 和它的 unix 侧之间的接口，和 ADR 0162 里 unix 侧要做的事一类。
照 Wine 的 `dlls/ntdll/unix/env.c` 做（LGPL，只为接口）。

## 决定一：两个 NLS 调用
- **`NtGetNlsSectionPtr(种类, 编号, 不用的, &地址, &大小)`**：种类和编号对到运行时 `share/wine/nls` 里的一个文件，
  整个只读地映射进来，地址和视图的大小（取到页）写回去。每问一次映射一次，和 Wine 一样。
  - 9 排序 → `sortdefault.nls`；编号不是 0，答 C00000EF。
  - 10 大小写 → `l_intl.nls`；编号不是 0，答 C0000001。
  - 11 代码页 → `c_<编号，至少 3 位>.nls`。
  - 12 规范化 → 编号 1、2、5、6（文档「NORM_FORM enumeration」）对 `normnfc/normnfd/normnfkc/normnfkd.nls`，13 对 `normidna.nls`；
    别的答 C0000034。
  - 不认的种类答 C00000EF；没有文件答 C0000034。地址、大小放不了，答 C0000005，什么都不映射。
  - 不成的时候什么都不写。
- **`NtInitializeNlsFiles(&地址, &LCID, 不用的)`**：`locale.nls` 整个只读地映射进来。LCID 映射成不成都写，和 Wine 一样。
  LCID 先给 en-US（0x0409，文档「Language Identifier Constants and Strings」）；跟着 Mac 的语言走，要等有了注册表再做。
- **文件夹**：从 ntdll.dll 往上三层的 `share/wine/nls`，和运行时里的摆法一样（`base_host::nls::folder_next_to`）。
  找不到就说一句，接着跑。

Wine 还给每张表建一个叫 `\NLS\NlsSection…` 的长期 section，几个进程共用。底座现在一个 Mac 进程只有一个 Windows 进程，
就没做，每次直接从文件映射。

## 结果一
kernelbase 的 `init_locale` 走过去了，ucrtbase.dll 也映射进来了。接着又崩在 ntdll.dll 的 `signal_start_thread` 里，
往栈下面写的时候出错。

## 决定二：Wine 清新线程的栈以前，先一页页往下碰（Wine 补丁草稿）
`signal_start_thread` 从 `LdrInitializeThunk` 出来、切到程序入口以前，把当前这页下面 15 页（60 KB）清零。
`rep stos` 是从最低的地址往上写的，第一下就越过了保护页。

真 Windows 的栈是按需提交的：最上面提交一点，下面一页是保护页，碰到保护页就往下长一页
（文档「Thread Stack Size」，真 Windows 的答案 `NtQueryVirtualMemory/start_stack_*`，ADR 0143）。
hello.exe 的文件头写的提交大小是 4 KB。在这样的栈上越过保护页去写，真 Windows 也会出错。
Wine 不出错，是因为它的 unix 侧把整个栈都提交了。

底座照真 Windows，不改。改 Wine 这边：清零以前，先从上往下把这 15 页各碰一下，栈就一页页长出来。在 Wine 上这些页本来
就提交了，多碰一遍没有影响。

和 ADR 0164 的 `FILE_EXECUTE` 改动放在一起，存成补丁草稿 `base/wine-patches/0001-ntdll-what-the-base-needs.patch`
（能干净地打到 CrossOver 26.3.0 的源码上）。`patches/wine/` 现在有中文候选窗口那组没提交的改动，等那组提交了再挪过去；
在那以前 `scripts/build-wine.sh` 不用它，用户的运行时不变。

## 结果二
用开发目录里带这两处改动的 ntdll.dll 跑 hello.exe：栈清零过去了，接着 ntdll.dll 调用 `NtContinue`，从初始的上下文
切到 `RtlUserThreadStart` 再进程序入口。底座还没做 `NtContinue`，ntdll.dll 落到断点指令上，SIGTRAP 退出。

## 测试
- `host/tests/nls.rs`：
  - 临时文件夹里放几份写满自己名字的假表，每种表都映射对了：内容一样，是映射的、只读的，大小取到页；同一张表问两次给两个视图；
  - 错的种类和编号答的和 Wine 一样，编号只看低 32 位；地址、大小放不了答 C0000005，什么都不写；
  - `NtInitializeNlsFiles` 给 `locale.nls` 和 0x0409，不写大小；
  - 没设文件夹的时候答找不到；
  - 钉死的运行时里真的表也找得到。
- 变异检查：把大小写表编号不对时的答案换掉，测试失败。
- 第 ② 关的测试多查一条：没说找不到 NLS 表的文件夹。

## 下一步
做 `NtContinue`：参数是一份 CONTEXT（文档「CONTEXT structure」）和要不要处理 APC。把里面的寄存器恢复了，从它的 Rip 接着跑。
先写测试：在 Windows 代码里填一份 CONTEXT 调过去，看到的寄存器对不对。再跑 hello.exe 看它能不能打出那一行。

## 没选的
- **底座给 `--ntdll-start` 的栈一开始多提交 60 KB**：和真 Windows 不一样，以后每条新线程也得这样，而且程序查得到。
- **底座碰到越过保护页的写就补提交**：真 Windows 会出错，底座照做就不像了。
- **NLS 表做进底座**：表跟着 Wine 的版本变，自己抄一份会和 ntdll.dll、kernelbase.dll 对不上。
