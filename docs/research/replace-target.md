# 覆盖前目标变成只读（B141⑭）

2026-12-28。真 Windows Server 2025 的 [改名](../../tools/nt-answers/rename/windows-2025.tsv)和[硬链接](../../tools/nt-answers/windows/windows-2025.tsv)答卷里，
`Rename/readonly_1` 和 `NtSetInformationFile/link2_ex_readonly_target` 都答 C0000022，两个文件都保留。给了忽略只读标志的
`readonly_41`、`link2_ex_ignore_readonly` 都成功。32 位的[改名](../../tools/nt-answers/small32/rename.windows-2025.txt)和[硬链接](../../tools/nt-answers/windows32/windows-2025.tsv)也一样。
只读按 [ADR 0251](../adr/0251-file-attributes-and-times.md) 看写权限。标志和共享按 [ADR 0256](../adr/0256-link-flags-and-names.md)。
这些答卷说明目标已经只读时怎么办。下文在 Mac 侧固定换稿时机，没拿真 Windows 量并发先后。

## 怎么漏过的

临时稿叫 tmp，原稿叫 doc，另有一个硬链接名 bak。底座看过 doc 能覆盖，Mac 程序把只读的新稿改名放到 doc。
底座再查开着的旧文件，它还有 bak 这个名字，链接数没降到零。直接看链接数也看不出同一个文件刚变成了只读。
刚打开、还没问过内容就改名的那条路，以及建硬链接覆盖的那条路，原来连这一步也没有。

现在两种覆盖共用 `Target::replace`。苹果公开的 fstatat 能在开着的父目录里查末段本身，沿用底座的不跟链接规则。
设备号、inode 或只读状态变了，或者名字已经没了，就交回原来的循环重找，重新判断共享和替换标志，最多 16 轮。
建硬链接时先在旁边建的临时名，收回前要核对文件、确认另有名字。未改 Windows 接口，没加第二次搬移来撤销已经完成的改名。

## 固定时序

`files.rs` 的四个 rechecks 测试只让当前测试线程在第一次覆盖前改一次文件。改名前旧稿还开着，建硬链接时临时名已经建好。
下表按 tmp、doc、bak 排，空串表示名字没了。四题在 aarch64 改前 `0 passed; 4 failed`，原来都答成功。

| 存盘方式 | 中途发生什么 | 改前 | 改后，均答 C0000022 |
|---|---|---|---|
| 改名 | 原稿变只读 | `["", "ours", "old"]` | `["ours", "old", "old"]` |
| 改名 | 换只读新稿 | `["", "ours", "old"]` | `["ours", "newest", "old"]` |
| 硬链接 | 原稿变只读 | `["ours", "ours", "old"]` | `["ours", "old", "old"]` |
| 硬链接 | 换只读新稿 | `["ours", "ours", "old"]` | `["ours", "newest", "old"]` |

`moves.rs` 的 a_writable_replacement_needs_its_own_check 另测两份都是可写的。刚打开就改名、模拟文件号不固定的盘、建硬链接，三条路都把旧判断退回去。
按新文件重查后硬链接覆盖成功，核对源和目标是同一个文件，目录里只有这两个名字。上层确认允许覆盖的普通可写稿，仍会被后一次存盘替换。

## 多花了多少

aarch64，未优化的 Rust 测试程序，单线程，临时计时函数放在 files.rs 的 tests 里。改前带同样的测试插入点，计时中不换稿。
每次在同一临时目录写好 tmp、doc，用 opened 打开 tmp。从这时起计到 rename_to 返回，硬链接则计 Found::at 和 link，均指定替换。
每组 300 次，总耗时除以次数，单位微秒。两版各跑 10 组，每对换一次先后。20 次运行失败 0 次。只量这段操作，未量程序里的存盘时间。

| 项目 | 改前中位 | 改后中位 | 改前范围 | 改后范围 |
|---|---:|---:|---:|---:|
| 改名覆盖 | 162.91 | 172.16 | 151.75～192.35 | 151.62～190.48 |
| 硬链接覆盖 | 727.90 | 732.57 | 703.79～783.25 | 705.98～766.78 |

两边波动都比中位数的差大。检查和 renameatx_np 仍是两次调用，最后的空当还在。没复测 B141⑭ 原来的 1.8%，也没验外接盘和带备份的双端替换。

## 对账和沙盒外复测

base 的 x86_64 和 aarch64 各跑 files::tests、moves、names、within 中的 119 项，file_identity 3 项，symlinks 39 项，失败 0。
没跑要调系统程序、挂盘、工作区交接、设备路径、废纸篓、套接字、长时间争用和另起进程的项。手工计时按原标记忽略。共享表里的模拟进程不算跨进程实测。

小题输出依次是题、对上几行、仓库下限。没动下限。

```text
rename.c	95	95
rename.c	95	95
linkroot.c	139	139
linkroot.c	139	139
two-files/posix.c	50	50
```

改名两份 95 行全对，含只读和忽略只读。linkroot 两份各 140 行，差 `Linkroot/itself_dot_dot`，底座 c0000033，真机 00000000。
两份日志还报「底座还没做这个系统调用的这种用法：NtDeviceIoControlFile（0x7）」。posix 共 51 行，差 `PX/folder_open3`，
底座 `0 there=2 again=0 inside=0 removed=0`，真机 `32 there=0 again=183 inside=0 removed=0`。没在改前重跑这两题。
日志有「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。没跑跨进程卷。

沙盒外，在带 rt 和 night-tools 的工作目录根运行。复测原卷后补跨进程的 save、replace 和 race，分别看 45、139、8 行。
race 在自己的测试目录里起子进程、模拟存到一半中止。每次换一个临时家，脚本的细账在 target-cx/small.*，看完只清本次生成的。

```sh
(
set -e
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=3
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
unset KEAINIE_BASE_HOME
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/replace.XXXXXX")
export KEAINIE_HOME="$work" TMPDIR="$work"
for arch in x86_64 aarch64; do
  (cd base && cargo test --offline --locked -j 3 -p base-host --lib --target "$arch-apple-darwin" -- rechecks_ a_writable_replacement_needs_its_own_check link_flags_replace_open_and_read_only_targets --test-threads=1)
done
for q in rename.c linkroot.c two-files/posix.c two-files/save.c two-files/replace.c two-files/race.c; do
  bash night-tools/small.sh "$q"
done
case "$work" in "$CARGO_TARGET_DIR"/replace.??????) rm -rf "$work" ;; esac
)
```
