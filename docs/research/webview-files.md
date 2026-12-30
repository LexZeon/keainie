# WebView2 下载和 PDF 遇到临时文件被替换（B175，2026-12-27）

> 这里记录的是原分支的实测。本次合入和复测见第 1 批夜报。

[ADR 0366](../adr/0366-webview2-decisions.md) 规定整份写完才交付，下载不能覆盖，PrintToPdf 可以替换旧稿。
微软的 [SetFileInformationByHandle](https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-setfileinformationbyhandle)
可在同一句柄上改名、标记关闭时删除。[存盘题](../../tools/nt-answers/two-files/save.c)和
[真机答卷](../../tools/nt-answers/two-files/save.windows-2025.txt)有两种用法及共享限制。
下面的并发换名发生在 Mac 一侧，只用来检查底座会不会动错文件。

## 旧版能把别人的内容当成下载结果

复查 1b2444ed。DLL 用 CREATE_NEW 独占创建临时稿，写完关句柄，再用 MoveFileExW 改名。
取消、交付失败和关闭控件时按旧名 DeleteFileW。Mac 编辑器用新文件覆盖这个临时名，不必经过 Windows 的共享检查。
此时关掉的是自己写的稿子，再去按名字搬走或删除的却是别人刚存的文件。

在 [Windows 探针](../../base/tests/webview.c)的 BytesReceivedChanged 里暂停，
[Mac 判卷](../../base/tests/webview.py)读到四字节 `test` 后，把另一份四字节 `mine` 原子换到临时名上，再通知探针继续。
一份让它完成，另一份在回调里取消。旧版 64 位替身输出如下，第一份还报了成功。

    switched 临时名 None 目标 b'mine'
    cancelled 临时名 None 目标 None
    outcomes[i] = 2, expected 1 at more:579 phase=8 nav=9 loading=9 ready=9 completed=9 history=7 dom=7 titles=12 last=[local] sources=4 requests=2 refs=17

## 修法和复测

[写文件](../../base/dlls/webview/files.h)时多要 DELETE 权限，开好就丢掉临时路径。
收到成功的结束消息才用 FileRenameInfo 改名，只有 PDF 设 ReplaceIfExists。
[清理](../../base/dlls/webview2loader.c)统一用 FileDispositionInfo 标记关时删，标记失败宁可留稿。
沿用底座按句柄[核对文件身份](rename-parent.md)的做法。

PDF 替身把数据和结束分成两条消息。只派第一条，等 Mac 把临时稿换掉，再分别派结束消息或关闭控件。
新旧 PDF 用不同内容检验。另验正常下载、空下载、同名拒绝、普通取消、目录不存在和目标是文件夹。
两种位数都要核对回调、目录中剩下的每个临时文件和目标内容。改后两边都输出了以下四行。

    switched 临时名 b'mine' 目标 None
    cancelled 临时名 b'mine' 目标 None
    old.pdf 临时名 b'mine' 目标 b'orig'
    close.pdf 临时名 b'mine' 目标 None

在有 rt 的仓库根运行。脚本在 target-cx 另建系统目录和测试 C 盘，用完清理。

    mkdir -p target-cx
    KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1 python3 -I base/tests/webview.py --fixture-only

只验证 DLL 收到字节以后的处理。未用真实网页下载或生成 PDF，未验跨进程、盘满、断电、外接卷。
若 Mac 在底座最后一次核对源文件和改名之间再次换名，仍有[已知空当](rename-parent.md)。目标目录和 PDF 覆盖位置仍按宿主给的路径选。
