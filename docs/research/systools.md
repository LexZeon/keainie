# 系统命令行工具（B240）

## 盘点

按微软 [Windows Commands](https://learn.microsoft.com/windows-server/administration/windows-commands/windows-commands) 和各行的命令页核对。
两种位数的 `rt/lib/wine/*-windows` 都有 19 个，缺 choice、clip、tar、curl、powercfg。
新增这五个，另写 where、robocopy、certutil、icacls、netsh 替换原程序。六个在原程序上补，八个沿用。原包列是动手前在 x86_64 直接跑程序的抽样，末列写本轮覆盖范围。
数字是 Mac 这边收到的进程状态，只看得见低八位。除命令页有明文的，不据此认定和真 Windows 的完整退出值一致。
查文件、凭输出做判断的命令，还验了输出内容或目标文件。只跑过帮助的另行注明。

| 命令和依据 | 原包 | 本轮 |
|---|---|---|
| [where](https://learn.microsoft.com/windows-server/administration/windows-commands/where) | cmd 得 0，/q cmd、/f cmd、/r 找已有文件都得 1 | 当前目录、PATH、PATHEXT、$变量:、目录:、通配符、/r /q /f /t。/q 命中 0、未命中 1，均无输出 |
| [findstr](https://learn.microsoft.com/windows-server/administration/windows-commands/findstr) | /n 没行号，/x Alpha 错中 Alpha test | 0780。/b /e /x /n /v /m /s /l /r /c: /g: /f: /d:、通配符、范围、词边界。两词命中同一行只列一次，命中 0、未中 1 |
| [robocopy](https://learn.microsoft.com/windows-server/administration/windows-commands/robocopy) | /e /r:0 /w:0 得 16，没复制 | 首次 1，重跑 0，目标多出文件 2，多出文件且复制 3，失败 8。/e 含空目录，/s 不含，/l 不落盘，支持掩码、/xf /xd、时间和大小筛选。/dcopy:DA 新目录的 H 位用 attrib /d 读回 |
| [xcopy](https://learn.microsoft.com/windows-server/administration/windows-commands/xcopy) | /e /i /y 复制成功 0，没匹配也得 0 | 0781。无匹配 1，成功 0。传出子目录复制错误，/l 不去掉目标只读位 |
| [tasklist](https://learn.microsoft.com/windows-server/administration/windows-commands/tasklist) | 有，按进程名筛自己得 0 | 沿用，/fi、/fo csv、/nh 有本进程 |
| [taskkill](https://learn.microsoft.com/windows-server/administration/windows-commands/taskkill) | /? 得 0，列 /f /im /pid | 沿用，只测帮助，未结束别的程序 |
| [systeminfo](https://learn.microsoft.com/windows-server/administration/windows-commands/systeminfo) | 默认有数据，/fo csv /nh 得 0 却空 | 0784。沿用已有 WMI 数据。LIST、TABLE、CSV，后两种支持 /nh。CSV 两行各 30 列，/nh 一行。两项虚拟内存值只含数字和 MB |
| [whoami](https://learn.microsoft.com/windows-server/administration/windows-commands/whoami) | 有，默认、/user /fo csv /nh 都得 0 | 沿用，查到环境用户和 SID |
| [schtasks](https://learn.microsoft.com/windows-server/administration/windows-commands/schtasks-query) | /query /fo csv /nh 得 0 却空 | 0785。按 [ADR 0368](../adr/0368-local-tasks.md) 查本地任务库。无触发器的禁用任务由 /create /xml 登记，/query 可读中文任务名的 CSV、LIST、TABLE 和指定 /tn 的 XML，删除后再查得 1 |
| [sc](https://learn.microsoft.com/windows-server/administration/windows-commands/sc-query) | 有，query 不存在的服务等 10 秒超时 | 原样留外验，124 是限时器的状态 |
| [reg](https://learn.microsoft.com/windows-server/administration/windows-commands/reg-query) | query /v 有值 0，缺键 1 | 沿用，临时 HKCU 键 add、query、delete 得 0，删后再查 1 |
| [icacls](https://learn.microsoft.com/windows-server/administration/windows-commands/icacls) | 查已知文件得 0 却空 | 显示允许和拒绝项，支持末段通配符、/t /c /q /verify /findsid 账号名或 *SID，查不到文件 1。只读，不支持 /grant 等写操作 |
| [attrib](https://learn.microsoft.com/windows-server/administration/windows-commands/attrib) | 查文件得 0，有 A | 沿用，+r、-r 后查询的 R 位跟着变 |
| [certutil](https://learn.microsoft.com/windows-server/administration/windows-commands/certutil) | -hashfile 和 -encode 得 0，无摘要、无文件 | 明确给 MD5、SHA1、SHA256、SHA384、SHA512。-encode、-decode、-f、-encodehex 12（可 -nocr 或 -nocrlf）、-decodehex 4 或 12，成功 0，失败非零 |
| [timeout](https://learn.microsoft.com/windows-server/administration/windows-commands/timeout) | 有，重定向下 /t 0 和 /t 0 /nobreak 都得 101 | 沿用。缺交互控制台对照，留真机对照 |
| [choice](https://learn.microsoft.com/windows-server/administration/windows-commands/choice) | 缺 | /c /n /cs /m /t /d，选项从 1 数，非法 255。测了零等待、大小写和重定向，按要求不响铃 |
| [clip](https://learn.microsoft.com/windows-server/administration/windows-commands/clip) | 缺 | 从文件或管道读，写 CF_UNICODETEXT。无头命名板同进程读回 UTF-8、UTF-16LE、GBK。跨进程没读到 |
| [tar](https://learn.microsoft.com/windows/tar/) | 缺 | ustar、部分 pax、gzip 和 ZIP。-cf、-czf、-caf、-tf、-xf、-C、-v、-f -，按文件头认压缩包。建包、列包、解包成功 0，已有的普通文件覆盖；坏档、越界拒绝 1，链接真建（[ADR 0401](../adr/0401-real-links.md)），建不成的跳过、其余照解、答 1 |
| [curl](https://learn.microsoft.com/windows/curl/) | 缺 | 单地址 file、HTTP(S) GET 和 HEAD。离线 -fsSL、-o、缺源 37、写失败 23、不支持协议 1。HTTP(S) 尚未联机验 |
| [powercfg](https://learn.microsoft.com/windows-hardware/design/device-experiences/powercfg-command-line-options) | 缺 | /a 按环境答 S1～S4，/aliases 列三种常用方案别名。/list、/getactivescheme 调到底座仍报未实现 1 |
| [netsh](https://learn.microsoft.com/windows-server/administration/windows-commands/netsh-interface) | /? 得 0 却空 | interface show interface、interface ipv4 或 ipv6 show interfaces 或 addresses。本地只读，查不到指定接口 1，不配置代理、防火墙或网卡 |
| [wmic](https://learn.microsoft.com/windows/win32/wmisdk/wmic) | os get Version 得 0，加 /value 得 255 | 0783。get /value 可列属性或全取，文件输出为带签名的 UTF-16。os get Version,Caption 与 path Win32_OperatingSystem get /value 对得上 |
| [ipconfig](https://learn.microsoft.com/windows-server/administration/windows-commands/ipconfig) | 默认有数据 0，/? 得 1 | 沿用，/all 有输出，不保留地址，不试续租、释放或刷新 |
| [fsutil](https://learn.microsoft.com/windows-server/administration/windows-commands/fsutil) | file createnew、volume diskfree、fsinfo drives 只答支持 hardlink，得 1 | 0782。加上这三项及 [fsinfo](https://learn.microsoft.com/windows-server/administration/windows-commands/fsutil-fsinfo) drivetype、volumeinfo。临时 C 盘答 Fixed Drive、NTFS。建 4097 字节全零文件得 0，再建得 1，原文件未截断 |

## 做法和边界

- [独立程序](../../base/shell/systools/) 都是 MIT，用 [build-systools.sh](../../base/shell/build-systools.sh) 编两个位数。
  [pack.sh](../../base/pack.sh) 在写种子前放进包里，更新文件清单和来源记录。按相同十个名字、缺项算零，原包 x64 共 184320 字节、x86 共 143360 字节，编后分别 218624、187904 字节。另建空目录再编，20 份 exe 与回归用的文件逐字节相同。其余六项改 Wine，补丁 0780～0785 是 LGPL-2.1-or-later。
- 控制台走 WriteConsoleW，独立程序重定向的文字按现有 PowerShell 转交程序用 UTF-8。诊断由 FormatMessageW 取系统译文。schtasks 查询和 systeminfo 重定向也用 UTF-8。
  命令参数、表头和脚本取值字段保持固定，没给应用或桌面壳加界面文字。findstr 匹配先认 UTF-8，再按 OEM 代码页，重定向时不加路径的行保留原字节，加路径的整行写 UTF-8，/m 只列文件名用 OEM 页。仍受原来的 8192 字节行缓冲限制，不支持 UTF-16 搜索。
- robocopy 只做本地非重叠目录间的普通复制，跳过同时间同大小的相同文件。/r 和 /w 只重试共享或锁冲突。目录只给新建的设置常用属性。没有做镜像删除、ACL、并发复制、目录时间还原和不匹配项的细分状态。不能处理的选项在复制前报错。where 和 robocopy 递归深度上限 256，不跟进目录重解析点。
- [BCryptHashData](https://learn.microsoft.com/windows/win32/api/bcrypt/nf-bcrypt-bcrypthashdata) 分块算摘要。
  编解码走 [CryptBinaryToStringA](https://learn.microsoft.com/windows/win32/api/wincrypt/nf-wincrypt-cryptbinarytostringa) 和 [CryptStringToBinaryA](https://learn.microsoft.com/windows/win32/api/wincrypt/nf-wincrypt-cryptstringtobinarya)，上限 64 MiB。证书首尾见 [Key Vault 示例](https://learn.microsoft.com/azure/key-vault/certificates/certificate-scenarios)。省略摘要算法、完整错误值留真机题，不读证书库。
- tar 格式照 [tar(5)](https://man.freebsd.org/cgi/man.cgi?query=tar&sektion=5)。读写 ustar，局部 pax 头支持 path、size 和 mtime（只还原到秒），UTF-8 路径限 256 字节。
  git archive 开头的全局头跳过，GNU 的长名字头认得。以前这两样、包里有一条链接、或者解过一遍再解，都是整包不解。
  包里的符号链接、硬链接照真 Windows 的 tar 建（`tools/nt-answers/tarlinks.c`，17 行对 16）。建不成的、要经过链接往里放的报名字后跳过，其余文件照解，末了答 1，脚本知道没解全。ZIP 里有链接的仍整包拒绝，建包遇到链接也拒绝。
  按 [RFC 1951](https://www.rfc-editor.org/rfc/rfc1951.html)、[RFC 1952](https://www.rfc-editor.org/rfc/rfc1952.html) 和 [PKWARE APPNOTE](https://pkware.cachefly.net/webdocs/casestudies/APPNOTE.TXT) 读写单成员 gzip 和单卷 ZIP（存放或 Deflate），不外调宿主。
  按 [tar(1)](https://man.freebsd.org/cgi/man.cgi?query=tar&sektion=1) 用 `-f -` 从标准输入读或写到标准输出。用文件重定向验了 curl 的输出交给 tar，真实管道待验。
  标准输入、gzip 的 tar 流各限 256 MiB，ZIP 的内容连同基本 tar 头和对齐也限 256 MiB。解压先用环境里的临时文件核长度、校验和、路径和类型，关句柄即删除。
  只解普通文件、目录和 tar 里的链接，拒绝越界、覆盖、加密、ZIP64、未知扩展和 7z。写入时遇到包内重名、磁盘错误等，不回滚之前已写的条目。
  用 Python tarfile、zipfile、gzip 和 zlib 双向对照内容。独立抽测 x64 用 13 个自建文件对照 gzip，另读 0～9 级和五种压缩策略生成的数据。
- curl 按 [选项](https://curl.se/docs/manpage.html) 和 [退出值](https://everything.curl.dev/cmdline/exitcode.html) 接 WinHTTP，只直连。没有外调 Mac 命令、自动认证、上传、跳过证书校验或读写系统代理。联机、跳转和证书错误仍须外验。
- [电源方案](https://learn.microsoft.com/windows/win32/power/power-setting-guids) 的别名和实际安装的方案分开。PowerGetActiveScheme 等仍是[空桩](stubs.md)。netsh、powercfg 和任务列表只做部分字段，列宽、语言和顺序还没有真机比对。计划任务没有计时服务，下一次运行时间留空。
- [剪贴板](../../base/crates/host/src/cocoa/pasteboard.rs) 在无头测试用每个家自己的命名板。正常有窗口时 Win32 剪贴板按底座原有规则与 Mac 同步。clip 最多读 32 MiB。无头独立进程写入答 0，另起读者取 CF_UNICODETEXT 没拿到数据，不能认定跨进程可用。

## 复验

在本工作目录从预置的 Wine 构建树重放六份补丁（patch -F 0），只用 make -j3 编六个程序的两种位数。用源码编的 x86_64 底座和原 rt 的库，直接启动新编的 exe。没覆盖原 rt，没重建整份发版归档。
[回归脚本](../../base/tests/systools.py) 分位数新建临时家并清理。每个命令单独启动。按拼包清单比对两种位数各 24 个的 PE 文件头，其中各 16 个为本轮构建。额外用[同进程题](../../base/tests/systools-clip.c)读回剪贴板。实际结果如下。

~~~text
x86_64 timeout /t 退出状态 101
x86_64 172 次启动通过
i386 timeout /t 退出状态 101
i386 172 次启动通过
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
~~~

timeout 的 101 只记录，不计入通过数。最后一行来自启动时的 stderr。原包 `sc query KeainieNoSuchSvc` 等满 10 秒，限时器返回 124。沙盒外在仓库根给脚本一份**已经合入本轮的底座包**，例如解开到 rt。
第一条只测离线。第二条额外开本地临时 HTTP 服务，测 302、404、HEAD、查询串。后三条分开验无头跨进程剪贴板、批处理和服务查询。

~~~sh
python3 -B base/tests/systools.py --rt rt
python3 -B base/tests/systools.py --rt rt --loop
python3 -B base/tests/systools.py --rt rt --cross
python3 -B base/tests/systools.py --rt rt --cmd
python3 -B base/tests/systools.py --rt rt --service
~~~

本工作目录也能在上面命令后加 `--host target-cx/systools/bin/keainie-base --tools target-cx/systools` 复用本轮产物。这种跑法下 `--cmd` 会把产物放到临时 C 盘并在脚本内添加搜索路径，完整包则直接检查默认 PATH。
`--service` 只记录一次查询的状态，完整退出值需用真机题对照。
[真 Windows 题](questions-for-windows.md#systoolsb240) 两种位数只编未跑。另待真实 cmd 管道、交互按键、服务管理器和受控 HTTPS 服务对照。
根和 base 的两架构 clippy 都用了 `--all-targets -- -D warnings`，相关单测选 base-nt 的 electric、adapters、console、start、clipboard、security，以及 base-host 的 PATH 和命名板隔离。
