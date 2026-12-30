# 改名时父目录换位（B141⑳）

2026-12-27。按 [ADR 0375](../adr/0375-rename-parent.md) 列的 Windows 两份单段名字答案复查。
已有 [swap 64 位](../../tools/nt-answers/swap/windows-2025.tsv)和 [32 位](../../tools/nt-answers/swap32/windows-2025.tsv)的原题，
同进程线程组和跨进程组的 rename、rename_across、hard_link 错误数均为 0。新增题待问真机。

## 为什么会写错

- 源在 x，旁边的 y 也有自己的 tmp 和 doc。只给新名字 doc，底座从源找出父目录，原先只把路径带到动手那一步。
  找完把 x 和 y 对换，源能跟着文件改到 y，目标却还是 x/doc。即便只交换一次，程序也会收到成功，邻居的 doc 已被盖掉。
- 整路径开 x/tmp，目标用第三个目录的句柄。目标已经固定，源仍可能在核对后的一瞬间随路径掉到 y/tmp。
  先开父目录，再从目录里核对原来那一项，操作时仍用这个目录。只给单段的沿用现有目录句柄查找，包括大小写和盘符范围检查。

## 怎么测

`base/crates/host/src/files/within.rs` 的三个 swapped 测试。编译用 3 路，测试用 1 路。第一组把目录换位安排在找完目标、还没动手之间。
第二组用 Mac 的 RENAME_SWAP，在一个工作线程里成对对换，每批 32 个源，四批。两个测试目录都有同名文件，内容不同。
整路径源每次检查目标和邻居，所以一次改错可能记两处。复测也查失败时源仍在、目标没多出文件。

| 场景 | 改前 aarch64 | 改后 |
|---|---|---|
| 单段改名、建硬链接 | 两项均返回成功，x/doc 为稿子，y/doc 为原文，和预期相反 | 已有、没有 doc 都测。邻居不变，硬链接核对设备号和 inode |
| 整路径开源、目标按句柄 | 128 次答成功，8 处不符 | 两架构各 10 轮，每轮原输出「整路径源 128 次，成功 128，核对不符 0」 |

两个架构各跑一次文件单测，另单跑三项九轮。文件组限定在 files 的 tests、names、moves、within，
跳过另跑系统程序、目录外路径、设备、工作区交接、废纸篓和计时用例。系统调用入口另跑 file_identity、symlinks，挂盘项按原标记忽略。
首轮小题原输出如下。工作树中途还原过，恢复后重跑 Rust 检查，不把还原期间的 0 项当通过。

```text
linkroot.c	139	139
linkroot.c	139	139
rename.c	95	95
rename.c	95	95
two-files/corners.c	8	8
two-files/save.c	45	45
```

## 沙盒外

小题日志有「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。
自动审批拒绝了新增 `names-thread` 的运行和清理命令，返回 `Rejected("approval request failed")`，未给原因，未重试。
在带 rt 和 night-tools 的仓库根运行下面一段。原卷看两份 22 行。新增的 names 同时测线程和进程，
看每项尝试数、错误数、对换是否超过 20 回。开不到完整路径的次数不算改名尝试。与[真机题](questions-for-windows.md#self-d-001b141)对照。

```sh
(
set -e
mkdir -p target-cx
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx" CARGO_BUILD_JOBS=3
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_HOME
work=$(mktemp -d "$PWD/target-cx/verify.XXXXXX")
export KEAINIE_HOME="$work" TMPDIR="$work"
bash night-tools/small.sh swap.c
base="$PWD/target-cx/bin/keainie-base"
for arch in x86_64 i686; do
  exe="$work/swap-$arch.exe"
  "$arch-w64-mingw32-gcc" -O1 -static tools/nt-answers/swap.c -lntdll -o "$exe"
  mkdir "$work/$arch"
  (cd "$work/$arch" && export KEAINIE_HOME="$PWD" && "$base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$exe" 5 names && "$base" --stop 1)
done
case "$work" in "$PWD"/target-cx/verify.??????) rm -rf "$work" ;; esac
)
```

只清理本轮新家。原卷脚本打印的细账目录看完另删。没有验过外接盘、网络卷和别的程序直接替换末段文件的情形。
