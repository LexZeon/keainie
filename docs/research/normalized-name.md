# 按句柄查卷内规范路径（B200，2026-12-28）

## 依据与范围

微软 [MS-FSCC] 的 FileNormalizedNameInformation、FileNameInformation，以及 [GetFinalPathNameByHandleW](https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-getfinalpathnamebyhandlew) 关于解析链接的说明。
真机 [fclasses.c](../../tools/nt-answers/fclasses.c) 的 [64 位](../../tools/nt-answers/fclasses.windows-2025.txt)和 [32 位](../../tools/nt-answers/small32/fclasses.windows-2025.txt)答卷给了 query_48、bad_handle_48。
[管道卷](../../tools/nt-answers/pipename/windows-2025.tsv)的 Pipe/normalized_name 给了返回值和前后未动的两块内存。

文件工具拿到句柄后可以向 NtQueryInformationFile 问第 48 类。原来底座只认最小长度，给够了就答 C0000002。
这次用[原有的名字记录](../adr/0254-hard-links-and-delete-per-name.md)找还对得上的对象，再按底座盘符和挂载点换成从反斜杠开始的路径。
跟随链接打开的就查目标。与第 9 类共用长度、句柄检查和 UTF-16 输出，交回答案前核对实际写入范围。
管道仍能查第 9 类，第 48 类答 C000000D，不写状态块和缓冲区。没有可确认的名字或卷内路径时保留未实现，不拿旧名、文件名末段或 Mac 路径代替。
没有改盘符、共享权限、NtQueryObject 或借来的 Win32 库。没有量应用启动速度。

## 对照

基线 x86_64 的 base-host 编译通过。aarch64 加测试后先跑三题，改前 `1 passed; 2 failed`，8 字节处得到 3221225474，应为 2147483653。
改后加入同名文件被换掉和命名管道两题。两架构的五题都过。等长测试专门建卷内路径 47 个 UTF-16 单元的文件，
4 字节长度加 94 字节名字，给 0～120 字节逐个检查状态、Information、长度字段、实际内容、尾部哨兵。另测坏句柄、目录、链接链、换大小写、中文和非基本平面字符、改挂盘符。

```text
改前和改后各一次，原脚本输出均为
fclasses.c	452	452
fclasses.c	455	455
```

两种位数各 517 行，逐行比只有 FL/query_48 改变。把这一行按长度展开，按返回值和 Information 同时相等计，两种位数都是 8/121 → 90/121。
bad_handle_48 两种位数均与真机相同。下表给的长度用十进制，斜线右边的写入长度用十六进制，等号表示原值没变。

| 给多少字节 | Windows Server 2025 | 改前 | 改后 |
|---|---|---|---|
| 7 | c0000004/= | c0000004/= | c0000004/= |
| 8、9 | 80000005/8 | c0000002/= | 80000005/8 |
| 89 | 80000005/58 | c0000002/= | 80000005/58 |
| 90 | 80000005/5a | c0000002/= | 00000000/5a |
| 97 | 80000005/60 | c0000002/= | 00000000/5a |
| 98～120 | 00000000/62 | c0000002/= | 00000000/5a |

原卷在 GetTempPathA 给的目录下建文件。底座这条路径的结果占 90 字节，真机第 48 类占 98，同一真机第 9 类占 92。
原题没打印名字，无法分出临时目录和短名展开各占多少。保留原答案和下限。等长测试只核对给定路径下的行为。
新增[补题](../../tools/nt-answers/normalized.c)用 MinGW 的 -Wall -Wextra -Werror 编过两种位数。运行并清理临时家的命令被自动审批拒绝，未重试。
没验真 Windows、真实软件、短名展开、最小权限及改硬链接名的差异，见[问题](questions-for-windows.md#self-d-017b200)。

底座格式、两架构全目标 clippy -D warnings 通过。每个架构 file::tests 17、file_identity 3、symlinks 43 项通过。另有一项挂盘忽略，两项跨进程及并发改名筛去。
原小题日志有「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。本轮只验进程内。

## 沙盒外复测

在带 rt、night-tools 的工作树根执行。原卷看得分和下限，再看补题每一行，按[真机步骤](questions-for-windows.md#self-d-017b200)分别比较。
脚本结束后看完清掉它本轮打印的 small 细账目录。补题收尾失败时保留临时家。

```sh
(
set -e
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/normalized.XXXXXX")
export TMPDIR="$work" KEAINIE_HOME="$work"
for arch in aarch64 x86_64; do
    (cd base && cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-host --test symlinks normalized_name -- --test-threads=1)
done
bash night-tools/small.sh fclasses.c
base="$CARGO_TARGET_DIR/bin/keainie-base"
for arch in x86_64 i686; do
    exe="$work/normalized-$arch.exe"
    "$arch-w64-mingw32-gcc" -std=c11 -O1 -static -Wall -Wextra -Werror tools/nt-answers/normalized.c -o "$exe"
    mkdir "$work/$arch"
    (cd "$work/$arch"
     export KEAINIE_HOME="$PWD"
     result=0
     "$base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$exe" || result=$?
     "$base" --stop 1
     exit "$result")
done
case "$work" in "$CARGO_TARGET_DIR"/normalized.??????) rm -rf "$work" ;; esac
)
```
