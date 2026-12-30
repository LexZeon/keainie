# 批量回收中途失败（B164，2026-12-28）

微软 [SHFILEOPSTRUCTW](https://learn.microsoft.com/windows/win32/api/shellapi/ns-shellapi-shfileopstructw) 的 pFrom 可以给多个路径，末尾再加一个零。
[IFileOperation::DeleteItems](https://learn.microsoft.com/windows/win32/api/shobjidl_core/nf-shobjidl_core-ifileoperation-deleteitems) 把一批项目排进队列，
[PerformOperations](https://learn.microsoft.com/windows/win32/api/shobjidl_core/nf-shobjidl_core-ifileoperation-performoperations) 返回后还要查中止位。
[ADR 0344](../adr/0344-base-trash.md) 第三条另有一条保护规则。回收失败又不能问时，停在这一项，前面已回收的留在废纸篓，不能静默直删。

## 这次补了什么

旧题的 `batch=1` 是把一个文件装进数组。即使第二项失败后继续删第三项，原来的题也能全过。
[探针](../../base/tests/trash.c)现在一次交三个文件，按 z、a、m 的顺序，故意和文件名排序不同。

| 调用 | 回收要求 | 第一批结束后 |
|---|---|---|
| SHFileOperationW | FOF_NO_UI 加 FOF_ALLOWUNDO | 第四项留在原处 |
| 连续三个 DeleteItem | 保留默认标志 | 在同一个对象上另交第四项 |
| 一次 DeleteItems | FOF_NO_UI 加 FOFX_ADDUNDORECORD | 在同一个对象上另交第四项 |

照微软 [CreateFileW](https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-createfilew) 的 FILE_SHARE_DELETE，
每个入口分别只共享读打开第一、第二、第三项，再跑一组全不占用的对照。COM 排完队先查三项都在。
第一批刚结束、占用还没解除时，核对失败项和后面的都在，前面的都已移走。解除占用再执行第二批，旧请求若被重放，就会移走原应留下的文件。
[判卷](../../base/tests/trash.py)最后核对两个目录的完整名单、文件号和内容。假废纸篓只做同卷改名，能用文件号查是否还是原件。

## 实测

用本工作树的 x86_64 调试底座和 rt 的两份 shell32。改前原套件两个位数各一次 PASS。改后每种位数 12 批，每批备 4 项。
三种入口第一批各回收 0、1、2、3 项，共 18 项。另有 8 次 COM 复用，每次应只回收新交的一项，合计 26 项，留下 22 项。
两种位数都得到以下结果，摘第二项失败的一组和合计。

```text
batch array stop=1
IFileOperation hr=800704c7 aborted=1
IFileOperation hr=00000000 aborted=0
batch kept=22 recycled=26
```

[真机补题](questions-for-windows.md#self-d-022b164)另问一次两项的通知顺序。底座两种位数各答如下，原处两个空文件，假废纸篓空。

```text
PreDeleteItem item=1 flags=00000080
PostDeleteItem item=1 hr=800704c7 result=0
FinishOperations hr=800704c7
PerformOperations hr=800704c7 GetAnyOperationsAborted hr=00000000 aborted=1
exists first=1 second=1
```

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。只测同进程。
没有改运行时，没有拿这几行推定真 Windows 的返回值。访达放回、真实弹窗、外接盘、网络卷和并发换名仍未验。

## 复测

在有 rt 的仓库根目录用 bash 运行。脚本每组自建再清掉测试家、假废纸篓和系统目录，不改 rt。最后还会跑原来的单项、菜单和千次回收。

```sh
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
mkdir -p "$CARGO_TARGET_DIR"
h=$(mktemp -d "$CARGO_TARGET_DIR/d022.XXXXXX")
trap 'rm -rf "$h"' EXIT
mkdir "$h/bin"
export KEAINIE_HOME="$h" TMPDIR="$h" KEAINIE_BASE_TRASH_TEST="$h/bin"
export KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_PRINT_TEST=1
(cd base && cargo build -j 3 --target x86_64-apple-darwin -p base-host)
make -j 3 -f base/tests/trash.mk NTDLL="$PWD/rt/lib/wine/x86_64-windows/ntdll.dll" SHELL32="$PWD/rt/lib/wine" test
```
