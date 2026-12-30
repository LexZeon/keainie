# 0350 打开、另存为和选文件夹用 Mac 的面板

- 日期：2026-12-27
- 状态：试做（B171）。只给底座，需一起更新底座和两种位数的 comdlg32、shell32。

## 依据和选择

微软 [OPENFILENAMEW](https://learn.microsoft.com/windows/win32/api/commdlg/ns-commdlg-openfilenamew)、
[CommDlgExtendedError](https://learn.microsoft.com/windows/win32/api/commdlg/nf-commdlg-commdlgextendederror)、
[FILEOPENDIALOGOPTIONS](https://learn.microsoft.com/windows/win32/api/shobjidl_core/ne-shobjidl_core-_fileopendialogoptions)、
[OnFileOk](https://learn.microsoft.com/windows/win32/api/shobjidl_core/nf-shobjidl_core-ifiledialogevents-onfileok)、
[BROWSEINFOW](https://learn.microsoft.com/windows/win32/api/shlobj_core/ns-shlobj_core-browseinfow)。
苹果 [NSOpenPanel](https://developer.apple.com/documentation/appkit/nsopenpanel)、
[NSSavePanel](https://developer.apple.com/documentation/appkit/nssavepanel)、
[NSOpenSavePanelDelegate](https://developer.apple.com/documentation/appkit/nsopensavepaneldelegate)。
下表是本项目的分工。

| 程序要什么 | 走哪条 | 为什么 |
|---|---|---|
| GetOpenFileNameA/W、IFileOpenDialog 选普通文件 | NSOpenPanel | 在 Mac 上挑现有文件，按名字和后缀切换过滤器，支持多选 |
| GetSaveFileNameA/W、IFileSaveDialog 需要确认覆盖 | NSSavePanel | 先让代理补默认后缀，只由系统问替换 |
| 保存不问覆盖 | NSOpenPanel 选目录，附属输入框填文件名 | 不借私有接口关闭系统的替换询问 |
| FOS_PICKFOLDERS、没有根和回调的 SHBrowseForFolderA/W | NSOpenPanel 只选目录 | 分别回传 Shell 项和绝对 PIDL |
| 钩子、模板、帮助、OFN_ENABLESIZING、定制过滤区、IFileDialogCustomize 添加的控件、预览或指定导航位置 | 原框 | 程序依赖 Windows 窗口、布局或通知 |
| 注册表、虚拟目录、无法还原的初始位置、指定浏览树根、复杂通配、非 Explorer 式多选、未列入允许集合的标志 | 原框 | Mac 文件网址不能表达命名空间、树约束或空格分隔的短名约定 |
| HKCU 下 `Software\Wine\Mac Driver` 的字符串 `MacFilePanels` 为 `n` 或 `N`，或无窗口且没有替身 | 原框 | 每次选择前读设置。无窗口不装面板，不查看初始目录 |

## 决定

1. 参照 [0349](0349-base-open.md)。0435 的进程内消息 `0x4b504e4c` 只取本进程内存。两个位数都用 40 字节头，六个 32 位数给操作、状态、选项、过滤器编号、输入字数和输出容量，两个 64 位地址给输入输出。
   [底座](../../base/crates/host/src/calls/panels.rs)只在调用时读写这些地址。输入是标题、初始目录、文件名、默认后缀、按钮文字，后接成对的名字和模式。每个串都带零。单向最多 1048576 个 UTF-16 单元，最多 256 组过滤器、1024 个选择项。盘符绝对文件名优先于初始目录。
2. [面板](../../base/crates/host/src/cocoa/panels.m)在主线程异步开始。只给排队限时五秒，不限挑选时间。进程一次一个面板。程序线程只禁用同一线程的主人，边等待边分批派发消息。主人销毁、发起线程结束或收到 WM_QUIT 时取消，退出消息放回。只恢复原来启用的主人和仍存在的焦点。不能中断已经进入程序的回调。面板打开时事件交 AppKit。C 盘菜单列盘根和存在的 users、Program Files，文字取自底座语言文件、程序参数和系统显示名。
3. 按 [0327](0327-file-drop.md)、[0332](0332-mac-places.md) 复用盘符。选文件给所在目录，选目录只给它本身。新文件只查父目录，不试写。新共享对同一环境可读写并保留。取消不建盘。已确认的选择须先有 Windows 路径才能问 OnFileOk，程序否决或缓冲不足时也保留映射。别名、符号链接、包、仍为 SF_DATALESS 的占位文件不收，请选原件或先下载。检查和实际使用之间仍有换名窗口。
4. 0436、0437 在返回前按 W 的 UTF-16 单元或 A 的代码页字节数计算偏移。Explorer 式多选给目录、各文件名和最后一个空串。短缓冲答 FNERR_BUFFERTOOSMALL，放得下 WORD 才写需要的长度。A 版不能无损转换时不回传替换过的路径。取消返回 FALSE，扩展错误为零。0438 先构造结果再问 OnFileOk，否决后释放本次结果重新选，取消答 HRESULT_FROM_WIN32(ERROR_CANCELLED)。未转发全部 Shell 导航和覆盖事件。0439 沿用 shell32 生成标识符。宿主路径超过 260 的单测不代表借来的 Shell、程序或 ANSI 代码页也能接受。

## 后来核对选择结果和取消

- 依据微软 [EnableWindow](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-enablewindow) 和 [SendMessageW](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-sendmessagew)，禁用主人会同步发消息。如果主人线程在等开面板的线程，两边都会等下去。0475 对别的线程的主人只查存亡，保留它的启用状态和焦点。
- 依据微软 [IFileDialog::Close](https://learn.microsoft.com/windows/win32/api/shobjidl_core/nf-shobjidl_core-ifiledialog-close)，0476 在派发消息、OnFileOk 里收到 Close 后停止选择，Show 返回给定的 HRESULT。按 ADR 0336，终止线程可以跳过调用方清理，底座在退出时撤掉该线程的面板请求。
- 依据 ADR 0320、真 Windows 的 `NtQueryAttributesFile/other_case_sensitive`，把每个回传名按底座盘符和挂载表再查一次。路径被挂载遮住、另存为落到只读挂载、或新名字会打开另一个已有文件时整批取消。
- 依据微软 [SHGetPathFromIDListW](https://learn.microsoft.com/windows/win32/api/shlobj_core/nf-shlobj_core-shgetpathfromidlistw)，缓冲区按 MAX_PATH 计。借来的 shell32 在 `shfldr_fs.c` 里用 `GetNextElementW` 只抄最后一段能放下的部分。0477 在生成标识符前检查每一项，达到 260 个 UTF-16 单元就拒绝，普通 OPENFILENAME 仍按调用方容量计算。

## 混选时先查已有盘符

按第 3 条和 [ADR 0327](0327-file-drop.md)，打开文件和选目录与拖入共用预检和交付前的核对。
已有盘符的名字先逐项顺查，一项被挂载遮住就整批取消，不给其他目录建盘。另存为先查父目录，最后单查文件是否存在和挂载是否只读。
两种顺序和仍可能留下盘符的情况见[混选实测](../research/panel-selection.md)。
后来按 ADR 0327 [复查准备后换盘符](../research/drive-changes.md)，打开、选目录和另存为都在写入前核对整批空位，按原盘符目录句柄建链接。

## 无窗口复测和实录

沿用 [0349 的构建变量](0349-base-open.md)，另把 TMPDIR 放在本目录下，使用新 KEAINIE_HOME。SRC 指打完 0435～0439、0475～0477 的 Wine 源码，BIN 指第一条命令打印的本机库测试程序。脚本自行新建测试主目录、管理目录、C 盘和外部样本。宿主环境变量 `KEAINIE_BASE_PANEL_TEST` 一行一次选择，制表符分开多个绝对路径，可在第一列给过滤器编号。行首加 `+` 表示同意覆盖，`cancel` 或用尽答取消。设了替身绝不调用 AppKit。

~~~sh
(cd base && nice cargo test --offline --locked -j 4 -p base-host --lib -- calls::panels:: texts::tests::translations calls::file_drop::paths::)
nice make -j 4 -f base/tests/panels.mk sequence BIN="$BIN"
nice make -j 4 -f base/tests/panels.mk pack probe SRC="$SRC"
~~~

第一题先用没有实现的选择函数跑，之后选测和单独的替身都过。五份补丁在提供的源码副本重打并逐字节核对。三个源文件用 Wine 头文件分别编成两种位数的对象，没有链接 DLL。C 题从补丁结果抽出实际函数，A 版替身只转 ASCII。宿主 Clippy（库和测试，警告当错误）、底座格式、两份语言文件和 x86_64 底座构建通过。没有完整运行时可联跑，没有运行全仓检查。沙盒拒绝 nice 调优先级，它自行继续运行，没有提权。输出节选如下。

~~~text
nice: setpriority: Operation not permitted
test calls::panels::tests::panel_paths ... FAILED
  left: None
 right: Some(["C:\\中文😀\\a.txt"])

test calls::panels::tests::no_panel_without_script ... ok
test calls::panels::tests::panel_paths ... ok
test calls::panels::tests::filter_initial_default_and_long_name ... ok
test result: ok. 5 passed; 0 failed; 1 ignored; 0 measured; 664 filtered out; finished in 0.01s
test calls::panels::tests::panel_sequence ... ok
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 669 filtered out; finished in 0.04s
五份补丁逐字节一致
替身：忙队列、主人销毁、焦点恢复、回退、OnFileOk 否决并退订通过
A/W：盘根、同目录三项、双零、跨盘拒绝、短缓冲 0x3003 长度 14、UTF-16 偏移通过
~~~

`otool -L` 查 libbase_host.dylib 的外部依赖，未直接链苹果框架。

~~~text
/usr/lib/libobjc.A.dylib (compatibility version 1.0.0, current version 228.0.0)
/usr/lib/libiconv.2.dylib (compatibility version 7.0.0, current version 7.0.0)
/usr/lib/libSystem.B.dylib (compatibility version 1.0.0, current version 1359.40.3)
~~~

## 等真 Windows，另在 Mac 桌面试

[题目](../../tools/nt-answers/filepanels.c)已编出 panels-x86_64.exe、panels-i686.exe，没运行。只用造的测试文件，题目不读写文件内容、不打印路径。在真 Windows 上分别把以下参数交给这两个程序，带回版本、代码页和输出。

- `wopen`、`aopen` 分别单选、多选、取消；再带第二个参数 `2`、刚好够和少一个单位。盘根、中文、表情、超过 260、代码页表示不了时，零、偏移、所需长度和扩展错误各是什么？超出 WORD 时怎样写回？
- `wsave`、`asave` 选 CSV 而默认扩展名为 txt，输入无后缀和已有后缀的名字。再试 `wsave 512 silent`。补后缀、确认覆盖和修改过滤器编号的次序怎样？
- `comopen`、`comsave`、`comfolder` 第一次 OnFileOk 拒绝，第二次同意或取消。回调中及 Show 返回后 GetResult 各答什么？覆盖通知在何时？`browse` 选目录再试取消。

Mac 上用带新补丁的隔离环境手动复做，另用 [macfeel3](../../tools/nt-answers/macfeel3.c) 的 F2、F3、F4 试有主人的窗口。看 C 盘入口、初始目录和文件名、外接盘、别名、链接、包和 iCloud 下载前后。选中时看 dosdevices 变化和系统替换提示次数。试键鼠、切窗口、关闭主人、恢复焦点和连续否决。最后在测试环境设 MacFilePanels 为 n，比对原框，另试带钩子和自加控件的程序。真实面板和这些桌面行为都待验。
