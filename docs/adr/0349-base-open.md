# 0349 底座先用环境里的文件关联，定位文件交给访达

- 日期：2026-12-27
- 状态：试做（B168）

## 依据和普查

微软 [ShellExecuteExW](https://learn.microsoft.com/windows/win32/api/shellapi/nf-shellapi-shellexecuteexw)、
[SHELLEXECUTEINFOW](https://learn.microsoft.com/windows/win32/api/shellapi/ns-shellapi-shellexecuteinfow)
区分动词、对象和类。执行成功也可能没有新进程。[SHOpenFolderAndSelectItems](https://learn.microsoft.com/windows/win32/api/shlobj_core/nf-shlobj_core-shopenfolderandselectitems)
的零项指选中给出的对象，多项给父目录和子项。[OPENASINFO](https://learn.microsoft.com/windows/win32/api/shlobj_core/ns-shlobj_core-openasinfo)
用 OAIF_EXEC 表示选完要打开。Mac 对应的是苹果公开的 [NSWorkspace](https://developer.apple.com/documentation/appkit/nsworkspace)、
[NSURL](https://developer.apple.com/documentation/foundation/nsurl) 和 NSAlert。下面的分工是底座的决定。

从[日常第 7～9 条](../research/daily.md)和借来的 Wine 源码查到下表。旧行为按源码写，实测另列。

| 入口 | 改前走到哪，用户看到什么 | 本轮 |
|---|---|---|
| ShellExecute 和 ShellExecuteEx，A、W | shell32/shlexec.c 的 SHELL_execute 先问菜单、类和 SHELL_FindExecutable。普通文档按环境登记执行，缺关联再试 CrossOverFallback，仍找不到报 31。目录可能另开资源管理器。0079 只接网页 | 0420。普通打开先找 Windows 命令，没找到才问 Mac。目录的默认、open、explore 交访达 |
| cmd 的 start | cmd/builtins.c 起 start.exe。programs/start/start.c 对二进制用 CreateProcessW，对文档用 ShellExecuteExW。/wait 原来可能等空句柄 | 0424。沿用上行，只有拿到进程句柄才等 |
| explorer /select,文件 | programs/explorer/explorer.c 解析了 selection，建窗却只浏览 root，看不到选中 | 0422。启动参数指定定位就选中，直接给普通目录就打开。窗口内双击目录仍由 shell32/ebrowser.c 的 OnDefaultCommand 调 BrowseToIDList |
| SHOpenFolderAndSelectItems | shell32/shlfolder.c 找 ShellWindows，找不到尝试起资源管理器，再发 WM_COPYDATA。依赖 COM 和窗口，失败看不到定位 | 0421。普通磁盘项先还原完整路径，再整批交访达。非零标志仍走旧分支 |
| AssocQueryString | shlwapi/assoc.c 转 IQueryAssociations，shell32/assoc.c 读登记项。只答 Windows 命令或查询错误 | 保持查询语义，不造 Mac 程序路径。0420 也查直接登记在扩展名下的命令 |
| OpenAs_RunDLLA/W | shell32/shlexec.c 只记日志 | 0423。单个路径交给下行，不执行附加命令 |
| SHOpenWithDialog | shell32/dialogs.c 答 E_NOTIMPL，没有选择框 | 0423。OAIF_EXEC 只选这一次，列出 Mac 能打开这份文档的程序。没有实现写默认项、指定类或协议 |

## 决定

1. 环境已登记的命令即使启动失败也不再换程序。显式指定类、传参数、打印、提权不走文档回退。网址仍按 0079。
   原版 mshtml.inf 给 GIF、JPEG 和 PNG 预装了依赖 DDE 的打开命令。空环境测 PNG 得到
   `execute ok=0 inst=30 process=1`。0420 去掉这几条初始命令和配套 DDE 登记，保留图像类型、解码登记。
   不按程序名识别，不清理已有环境的旧键。要一起更新底座、两种位数的 shell32、mshtml、explorer 和 start，并重新生成运行时的初始登记。
2. 照 0079、[0344](0344-base-trash.md)，[进程内消息](../../base/crates/host/src/calls/workspace.rs) 0x4b4f504e
   只接自己的内存。32、64 位都传字数、答复、64 位地址、动作、保留零。每条 UTF-16 路径带末尾零。一次至多 128 项，只准同目录的选中多选。
   复用拖入的 Win32 名字检查。接下打开请求时 hInstApp 为 33，hProcess 为空。选中只显示，可以定位程序文件，不会运行。
3. [文件检查](../../base/crates/host/src/files/workspace.rs)按 ADR 0320 从盘符根起逐段找。不要整台 Mac 的根、挂入的系统库、
   网络卷、云端占位、设备、隐藏项、包、别名或任一层符号链接。依据为苹果 open(2) 的 O_NOFOLLOW_ANY、
   fstatfs(2) 的 MNT_LOCAL、stat(2)、Finder Info 和 NSURL 资源键。打开和选择打开方式另限无执行位、只有一个硬链接的普通文件。
   按后缀和文件头同时放行 PDF、DOCX/XLSX/PPTX、ZIP、常见位图及音视频，具体以 document 函数为准。文件头只筛类型，不保证文档安全。
   脚本、安装包、磁盘映像、终端配置和所有 .webloc 都不交给 Mac 打开。HTTP(S) 请直接传网址。
4. 放下锁后才到[主线程](../../base/crates/host/src/cocoa/workspace.rs)。[系统调用前](../../base/crates/host/src/cocoa/workspace.m)
   按打开着的文件复核设备号、inode 和变更时间，选完程序再核一次。用 fileReferenceURL 交原件，不复制、不动隔离属性。
   打开目录用 selectFile:inFileViewerRootedAtPath: 的空文件参数，定位走 activateFileViewerSelectingURLs:。
   选程序用 URLsForApplicationsToOpenURL: 和 openURLs:withApplicationAtURL:configuration:completionHandler:。
   系统异步接单不保证阅读器最后打开成功。核对和系统使用文件之间仍有并发修改窗口。
5. 主机环境变量 KEAINIE_BASE_OPEN_TEST 只要存在就不进真实接口。值 1 只向标准错误记动作和路径，cancel 模拟取消选择，其他值拒绝。
   KEAINIE_BASE_HEADLESS 或单元测试未给替身就拒绝。Objective-C 入口另查一次。类和常量按 cocoa 的动态装载办法取。

## 复测

仓库根目录，先在工作目录内编好底座和上述四个 Wine 模块。给 [open.mk](../../base/tests/open.mk) 传 BUILD 指向 Wine 构建目录，
RT 指向含 lib/wine 的本地运行时。默认和这次的目录一致。每轮用新 KEAINIE_HOME、C 盘、共享盘和临时系统目录。

~~~sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target-cx" TMPDIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_HOME="$(mktemp -d "$TMPDIR/open.XXXXXX")"
nice make -j 4 -f base/tests/open.mk check test
~~~

[探针](../../base/tests/open.c)的第一题是没有登记的 PDF，改前 `execute ok=0 inst=31 process=0`。
[替身](../../base/tests/open.py)逐项比动作和路径，文档只造文件头。登记程序也是探针自己，收到原路径才返回 42。
另用 [open-check.m](../../base/tests/open-check.m) 只测调用前复核，不调用 NSWorkspace。实测摘录如下。

~~~text
复核：原件通过，执行位、符号链接、同名替换拒绝
open64.exe
execute ok=1 inst=33 process=0
select one=00000000 two=00000000
assoc=00000000
handler=42
deny=23 failures=0
probe.exe [] 动作 14
start.exe ['/wait', 'C:\\cases\\a.png'] 动作 1
explorer.exe ['/select,S:\\中文 空格.docx'] 动作 1
隔离标记未变
open32.exe
select one=00000000 two=00000000
assoc=00000000
handler=42
deny=23 failures=0
probe.exe ['cancel'] 动作 0
probe.exe ['empty'] 动作 0
probe.exe ['headless'] 动作 0
隔离标记未变
PASS
~~~

五份补丁在已有 0393 的源码副本上按编号重打，七个文件逐字节比过。otool -L 查 libbase_host.dylib，只列 libobjc、libiconv、libSystem。
沙盒不准改优先级，nice 仍执行了命令。没有提权。跨进程传句柄未验，日志原文如下。

~~~text
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：path must be shorter than SUN_LEN
~~~

## 等答案和手验

- 真 Windows 先参照 [hkcr.c](../../tools/nt-answers/hkcr.c) 和 [Server 2025 的答案](../../tools/nt-answers/hkcr32/windows-2025.tsv)。
  新扩展名分别只登记类型、不登记、登记缺失的程序，记 AssocQueryString 的 COMMAND、EXECUTABLE 和 ShellExecuteEx 的返回值、
  hInstApp、hProcess、GetLastError。再问 SHOpenWithDialog 取消、仅登记、强制登记和 OpenAs_RunDLL 含引号与参数时的结果。
  SHOpenFolderAndSelectItems 试 OFASI_EDIT、OFASI_OPENDESKTOP、混入不存在的子项，记 HRESULT、选中和重命名状态。
- Mac 真机另用新环境手验。用完整文档试未登记和已登记两种打开，试从资源管理器双击目录、从程序打开目录、定位含空格的中文文件和多选。
  临时换一次打开程序再取消一次，核对默认项不变。用带隔离属性的样本看系统提示。实际访达、选择框、默认阅读器、网络卷和云端占位文件均待验。
