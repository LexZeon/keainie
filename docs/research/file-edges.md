# 文件操作边角（B200，2026-12-27）

依据 [fclasses.c](../../tools/nt-answers/fclasses.c) 和 Windows Server 2025 的[原生答案](../../tools/nt-answers/fclasses.windows-2025.txt)、[32 位答案](../../tools/nt-answers/small32/fclasses.windows-2025.txt)。每行是一类在一组长度上的返回值和 Information；整卷 517 行，还包括卷、登记项和原子。目录类对上了长度和状态，并不能证明每个字段都摆对了。

## 对照结果

| 题组 | 行数 | 64 位改前 → 改后 | 32 位改前 → 改后 |
|---|---:|---:|---:|
| 查询普通文件 | 83 | 18 → 66 | 54 → 66 |
| 查询管道 | 41 | 12 → 39 | 29 → 39 |
| 坏句柄 | 83 | 19 → 83 | 55 → 83 |
| 列目录，短缓冲 | 83 | 75 → 83 | 75 → 83 |
| 列目录，长缓冲 | 83 | 76 → 83 | 76 → 83 |
| 设置文件信息 | 83 | 8 → 71 | 59 → 71 |
| 全卷 | 517 | 235 → 452 | 378 → 455 |

先改原生调用时，32 位跌到 347。对照两卷的 bad_handle，WOW64 对不能查的类先答 C0000002，原生答 C0000003；第 47 类的最短长度也不同。分开处理后按题号逐行比，原来对的两边各丢 0 行。目录 29、32 和 33 的拒绝要分清有没有改 Information，50、78～81 补了文件号和名字。第 9 类答案含机器上的临时目录长度，没为对分数改路径。

改名、删除、链接和存盘题另跑。rename 两种位数各 95，deleting 各 16，linkroot 各 139，two-files 的 corners、random、save 分别 8、319、45。以上分数在最后加入带冒号路径保护之前取得。两种位数的 fclasses 下限按实测更新，待沙盒外在最终树复跑。

## 文件保护

- [CreateFileW](https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-createfilew) 的 CREATE_ALWAYS 加 FILE_ATTRIBUTE_NORMAL。先用入口测试复现隐藏文件内容被清空，再改成对打开的文件描述符查隐藏和系统位，拒绝时从链接过去的目标、旁边的文件也不变。传 0 或其他属性的组合另问。
- fclasses 的 set_10、11、65、72 给足结构但名字长度为 0。原来答 C000003B，现在答 C000000D，状态块、名字、硬链接数、内容都不动。
- 默认流和带冒号的 Mac 文件见 [ADR 0367](../adr/0367-file-streams.md)。先复现同名文件被清空和默认流读错文件号。只实现枚举普通文件默认流和只读打开大写 `::$DATA`。命名流和流写入未实现。
- [长路径](https://learn.microsoft.com/windows/win32/fileio/maximum-file-path-limitation)、q_share.h 和 q_fileinfo.h。在 NT 入口用两段各 150 个字符的目录名，读句柄只共享读，另一次覆盖返回 C0000043，关句柄后仅改大小写，原文和相邻文件都在。没验到超过 Mac 单次路径上限的情形。

## 沙盒外复验

改前 watched 只对 5/27。日志有「Mac 不让盯这个文件夹（子号 31）」和「别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。通知状态机单测能跑，未改事件来源或降低下限。自动审批拒绝最后的合跑命令，新题只编译，未在底座或 Windows 跑。

在带 rt 和 night-tools 的工作目录，从根运行。每次看完删除脚本打印的本轮细账目录。

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
mkdir -p target-cx
export KEAINIE_HOME="$(mktemp -d "$PWD/target-cx/files.XXXXXX")"
export TMPDIR="$KEAINIE_HOME"
bash night-tools/small.sh fclasses.c rename.c deleting.c linkroot.c two-files/corners.c two-files/random.c two-files/save.c
bash night-tools/small.sh two-files/watched.c
```

[真机题和编译命令](questions-for-windows.md#filesb200)另列。上述小题编好底座后，可以在同一终端对照跑两份新题。结束时只清理本轮临时目录，停不下来时先保留。

```sh
export KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_HOME
base="$PWD/target-cx/bin/keainie-base"
for a in x86_64 i686; do
  exe="$PWD/target-cx/filesedges-$a.exe"
  home=$(mktemp -d "$KEAINIE_HOME/test.XXXXXX") || exit 1
  (cd "$home" && export KEAINIE_HOME="$home" && "$base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$exe" && "$base" --stop 1) > "target-cx/filesedges-$a.txt" || exit 1
done
case "$KEAINIE_HOME" in "$PWD"/target-cx/files.??????) rm -rf "$KEAINIE_HOME" ;; esac
unset KEAINIE_HOME TMPDIR
```

## 本轮清理

小题脚本收掉了各自的家。另行清理本轮临时目录时，自动审批返回 `Rejected("approval request failed")`，没有具体原因，停在这一步。遗留 `target-cx/files-home`（29 MB，只有共享表）、`target-cx/before-files`、`target-cx/small.cSdNuc`、`target-cx/small.TO7jMe`（细账共约 5 MB）和 `target-cx/tmp`。这些都不进仓库。
