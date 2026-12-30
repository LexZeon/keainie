# 系统配置的两种注册表路径（B137⑤，2026-12-28）

## 问的是什么

[wowmark.c](../../tools/nt-answers/wowmark.c) 在 Windows Server 2025 上打开机器的 SYSTEM，
用 CurrentControlSet 往下找，在拿到的句柄下创建 KeainieProbe，再用 NtQueryKey 第 3 类查全名。
[64 位](../../tools/nt-answers/wowmark/windows-2025.tsv)和[32 位](../../tools/nt-answers/wowmark32/windows-2025.tsv)
原卷都有下面两行。微软 KEY_INFORMATION_CLASS 的 KeyNameInformation 给的是从根起的键名。

```text
Mark/system_low_none	0 \REGISTRY\MACHINE\SYSTEM\ControlSet001
Mark/made_system_low_next	0 how=1 \REGISTRY\MACHINE\SYSTEM\ControlSet001\KeainieProbe
```

[查键计时](key-open.md)时发现，底座给出的名字仍是 CurrentControlSet。按真机给的编号路径打开，
连种子里已有的 Services 和时区设置都找不到。安装程序如果在那边另建一套，按原名读就读不到它写的值。

## 兼容旧环境

[ADR 0318](../adr/0318-one-registry-as-a-ledger.md) 的账本按完整路径记改动，压短后的树按段和种子合在一起。
因此保留原名存盘。程序打开、创建时，查不到 ControlSet001 才在机器 SYSTEM 下找 CurrentControlSet。
两种写法得到同一个键对象，共用值、子键和通知。第 3 类答编号名，名字长度按 UTF-16 字节数重算。
时区、重启待办和转交键仍取原路径。

旧账里可能已有同名的独立编号键。回放按账上的名字找，避免把建、写、删套到另一把上。
两把都在时各答自己的路径，保留各自的数据。没改种子、账格式和 WOW64 标记。
只覆盖原卷这一个编号。[只读补题](questions-for-windows.md#self-d-053b137)留给真 Windows 问短名、枚举和打开链接本身，
这些没有改。没有实现切换控制集。

## 实测

初编 x86_64 dev 21.30 秒。改前 aarch64 的四项新测试中，旧账两把各有值的通过，另三项失败。

```text
Error: Status(3221225524)
  left: [84, 0, 0, 0]
 right: [76, 0, 0, 0]
test result: FAILED. 1 passed; 3 failed; 0 ignored; 0 measured; 1037 filtered out; finished in 0.03s
```

前者是 C0000034，后两行是第 3 类的长度。修后加了一题，防别处同名、相似前缀和子键一起换名。
两棵树读写同一本内存账，检查按编号建子键、按原名读、改名、压短重开，以及旧账有两把、重复回放删除记录。

底座格式和双架构全目标 clippy -D warnings 通过。各组测试都为 0 failed。

| 架构 | base-nt 相关 | base-host 相关 | 手动指定 rt | key_watches |
|---|---:|---:|---:|---:|
| x86_64 | 92 | 74 | 3 | 8 |
| aarch64 | 92 | 71 | 2 | 8 |

未跑 400 线程的 one_of_many_goes_on_with_what_was_left 和手动计时。
接入脚本收走前十时清掉了改前的细账。改前按题名检查过差异，改后两轮 wowmark 的输出逐字节一致。

| 原卷 | 64 位改前 → 改后 | 32 位改前 → 改后 |
|---|---:|---:|
| wowmark | 303 → 326 / 362 | 270 → 293 / 362 |
| wowreg | 226 → 226 / 232 | 300 → 300 / 304 |
| reglink | 只复测 46 / 46 | 只复测 46 / 46 |

wowmark 各补上 23 行，剩 tags 29、62 行，there 各 7 行。只提高这两份下限。
controlset.c 两种位数用 -Wall -Wextra -Werror 编过，在底座各 9 行相同，节选如下。

```text
enum=259 current=1 numbered=0
open CurrentControlSet 0 0 basic=00000000/CurrentControlSet name=00000000/\REGISTRY\MACHINE\SYSTEM\ControlSet001 link=2/0/0
open ControlSet001 0 0 basic=00000000/CurrentControlSet name=00000000/\REGISTRY\MACHINE\SYSTEM\ControlSet001 link=2/0/0
```

底座枚举仍只见原名，短名也是原名。没有真 Windows 补题答案，未抬这几项下限。
日志有「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。没跑真实跨进程、实际安装器或用户环境。

## 沙盒外复测

在有 rt、night-tools 和两套 MinGW 的仓库根运行。看每份小题得分和下限，最后的 regshare 需要跨进程。
小题脚本会另留细账，只清掉本次打印的目录。真 Windows 单独按[题单](questions-for-windows.md#self-d-053b137)复测。

```sh
(
set -eu
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=3 CARGO_NET_OFFLINE=true
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1
export KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_NTDLL="$PWD/rt/lib/wine/x86_64-windows/ntdll.dll"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/check-053.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home" KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$KEAINIE_HOME" "$KEAINIE_BASE_TRASH_TEST"
(
set -e
cd base
cargo fmt --all --check
for arch in x86_64 aarch64; do
  t=$arch-apple-darwin
  cargo clippy --offline --locked -j 3 --all-targets --target "$t" -- -D warnings
  du -sh "$CARGO_TARGET_DIR"
done
for arch in x86_64 aarch64; do
  t=$arch-apple-darwin
  cargo test --offline --locked -j 3 --target "$t" -p base-nt --lib -- registry:: system_keys:: registrar:: seed:: names::tests:: reboot:: --test-threads=1
  cargo test --offline --locked -j 3 --target "$t" -p base-host --lib -- hive::tests:: calls::keys::tests:: runtime_registry:: reboot:: --test-threads=1 --skip one_of_many_goes_on_with_what_was_left
  cargo test --offline --locked -j 3 --target "$t" -p base-host --lib -- runtime_registry:: --ignored --test-threads=1
  cargo test --offline --locked -j 3 --target "$t" -p base-host --test key_watches -- --test-threads=1
  du -sh "$CARGO_TARGET_DIR"
done
)
for probe in wowmark.c wowreg.c reglink.c; do
  bash night-tools/small.sh "$probe"
done
for arch in x86_64 i686; do
  "$arch-w64-mingw32-gcc" -std=c11 -O1 -static -Wall -Wextra -Werror tools/nt-answers/controlset.c -ladvapi32 -o "target-cx/controlset-$arch.exe"
done
for arch in x86_64 i686; do
  home=$(mktemp -d "$CARGO_TARGET_DIR/controlset-$arch.XXXXXX")
  exe="$CARGO_TARGET_DIR/controlset-$arch.exe"
  base="$CARGO_TARGET_DIR/bin/keainie-base"
  (cd "$home" && export KEAINIE_HOME="$home" && "$base" --ntdll-start "$KEAINIE_BASE_NTDLL" "$exe" && "$base" --stop 1) > "$CARGO_TARGET_DIR/controlset-$arch.txt"
  cat "$CARGO_TARGET_DIR/controlset-$arch.txt"
  rm -rf "${home:?}"
done
bash night-tools/small.sh regshare.c
)
```
