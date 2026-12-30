# WebView2 保存时临时文件被替换（B175，2026-12-27）

> 以下是 70fc2c63 的原测记录。合入现树后的结果见第一批复测。

[ADR 0366](../adr/0366-webview2-decisions.md) 规定下载不覆盖已有文件，PDF 完整写完才替换，关控件收走临时文件。
微软公开的 [SetFileInformationByHandle](https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-setfileinformationbyhandle)
用 [FILE_RENAME_INFO](https://learn.microsoft.com/windows/win32/api/winbase/ns-winbase-file_rename_info) 改名，
用 [FILE_DISPOSITION_INFO](https://learn.microsoft.com/windows/win32/api/winbase/ns-winbase-file_disposition_info) 标记删除。
真机题 [watched.c](../../tools/nt-answers/two-files/watched.c) 的 [WD/save_over、WD/made_then_gone_by_handle](../../tools/nt-answers/two-files/watched.windows-2025.txt)
分别测过按句柄替换、删除。Mac 上另一个程序直接换文件的情形按本项目的保管原件要求验。

## 复查 1b2444ed

旧实现用 CREATE_NEW 建临时文件，写入时不允许其他 Windows 程序共享。Mac 程序仍可以把另一份文件搬到这个名字。
此时原句柄仍指着原来的文件。保存时先关句柄，再按临时名 MoveFileExW，就会交出换来的内容。
关闭或出错时按临时名 DeleteFileW，会删掉换来的文件。

现在创建时同时要 DELETE 权限，建好就丢掉临时路径。完成时先用
[FlushFileBuffers](https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-flushfilebuffers)
检查刷盘结果，再按句柄改名，只有 PDF 设替换位。失败、撤销和关闭都只给原句柄标删除，关闭后才通知结果。
标删除本身失败时可能残留临时文件，不再尝试按旧路径删。未改变 WebView2 接口、队列和 Mac 端。

## 定点复现

沿用 [webmore](webmore.md) 的替身。测试脚本在独立 C 盘放好内容为 `orig` 的旧 PDF，以及内容为 `next` 的另一份文件。
Windows 侧在第一块写完后暂停取完成消息，Mac 侧核对这四个字节，再把另一份文件原子替换到临时名。
一次让它完成，一次关控件。改前第一轮 64 位直接失败，未继续跑 32 位。

    fake pdf swapped success=1 failed=0
    swap.pdf 目标=b'next' 换入=None
    close.pdf 目标=b'orig' 换入=None
    保存或关闭动了其他文件

改后又给下载加同样的替换，目标原来不存在。另验下载新建、目标已有文件、收到进度再取消，PDF 新建、覆盖和目录不存在。
脚本还查临时文件只剩测试换进去的三份。64 位和 32 位各得到以下输出。

    fake download new collision cancel swap
    fake download bytes pdf overwrite failure
    fake pdf swapped success=0 failed=1
    close refs 0
    swap.bin 目标=None 换入=b'next'
    swap.pdf 目标=b'orig' 换入=b'next'
    close.pdf 目标=b'orig' 换入=b'next'

在 Mac 仓库根运行，需配套 rt、MinGW 和 Rust。脚本在 target-cx 新建测试家并自行清理。

~~~bash
set -e
mkdir -p target-cx
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=3 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1
KEAINIE_HOME=$(mktemp -d "$CARGO_TARGET_DIR/web-home.XXXXXX")
export KEAINIE_HOME
trap 'rmdir "$KEAINIE_HOME"' EXIT
export TMPDIR="$CARGO_TARGET_DIR" CLANG_MODULE_CACHE_PATH="$CARGO_TARGET_DIR/modules"
python3 -I base/tests/webview.py --fixture-only
node base/tests/webview-js.mjs
make -j 3 -C target-cx -f "$PWD/base/tests/webview.mk" root="$PWD" state
~~~

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。没有测试 Windows 进程间传句柄。
替身仅传四个字节，未验实际下载、有效 PDF、磁盘满或断电。没有测两个程序同时写最终目标（B141⑭），也没有测其他卷。
独立 SDK 核对仍需按 [webmore 的复测说明](webmore.md#复测) 准备文件。
