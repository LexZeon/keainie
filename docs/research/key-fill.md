# 打开注册表键后判断是否补值（B137⑤，2026-12-28）

据 Server 2025 的 [NtOpenKey/other_case](../../tools/nt-answers/windows/windows-2025.tsv) 和
[Reg/rename、rename_old、rename_new](../../tools/nt-answers/regshare/windows-2025.tsv)，按现名查找，忽略大小写。
键盘布局和字体的来源见 [ADR 0338](../adr/0338-mac-keyboard-layouts.md)、[ADR 0348](../adr/0348-dwrite-catalog.md)。
字体换名单沿用底座和 dwrite 的约定。这次只改键名的比较。

[选视图](key-view.md)、[逐段开键](key-open.md)之后，[宿主](../../base/crates/host/src/calls.rs)每次成功打开或创建键，
都要看它是不是键盘布局的 Preload、系统字体、字体换名单或时区那把键。普通 COM 登记也走这几步。
原先四次都复制键名，另外把 Preload 和换名单的整段路径转成 UTF-16 才能排除。
现在[借用键名](../../base/crates/nt/src/registry.rs)比末段，只有长度对上才逐单元比大写。
参照的四个末段都是 ASCII。键上的原名仍按 names::key_unit 处理非 ASCII 单元。
放开名字锁以后才核对完整路径。没有缓存判断结果，没改填值时机、路径规则或登记内容。

## 两层计时

同一台 Mac，x86_64 release 经 Rosetta，单线程。旧版 d47859cc9 加相同的计时题。每批八对，奇数对先旧，偶数对先新，
每版各起一个进程。每组预热 256 次，接着量 50000 次，表内是每次平均耗时的批内中位数，单位纳秒。两批分开列。

[内存里的题](../../base/crates/nt/examples/key_fill.rs)按宿主顺序做四项判断，认出字体键就跳过换名单。每组先核对四个答案。
后两行加上在已展开的树上开键和放掉引用。相对路径从 Software 找 cLASSES，完整路径从根走到一个 CLSID 的 InprocServer32。

| 测什么 | 第一批旧 → 新 | 第二批旧 → 新 |
|---|---:|---:|
| 普通键，只判断 | 412.385 → 88.445 | 413.920 → 88.415 |
| 其他位置的 Fonts | 863.485 → 519.540 | 838.185 → 498.965 |
| 键盘布局 | 821.025 → 527.455 | 800.180 → 511.895 |
| 系统字体 | 732.010 → 571.745 | 709.940 → 541.235 |
| 字体换名单 | 833.260 → 697.935 | 814.805 → 688.110 |
| 时区 | 1046.355 → 608.240 | 1024.840 → 593.305 |
| 相对开键、判断 | 451.520 → 140.605 | 451.590 → 141.575 |
| 完整开键、判断 | 697.765 → 362.075 | 695.210 → 362.700 |

[宿主入口题](../../base/crates/host/examples/key_close.rs)预先建好分派表，用相同的两条普通路径，
按 KEY_READ 开键，检查 NtOpenKey 和 NtClose 两次返回。包括摆参数、读程序内存、查树、判断是否补值、放入和关闭句柄。

| 开关一次 | 第一批旧 → 新 | 第二批旧 → 新 | 两批耗时减少 |
|---|---:|---:|---:|
| 从父句柄找 Classes | 737.575 → 438.735 | 751.760 → 443.875 | 40.52%、40.96% |
| 从根找 InprocServer32 | 996.500 → 669.020 | 1010.910 → 669.815 | 32.86%、33.74% |

两道题的每一行都是 16 对里新版快 16 次。宿主第一对的原输出，左边旧版，右边新版。

~~~text
relative 50000 745.41      relative 50000 446.36
absolute 50000 1014.50     absolute 50000 669.65
~~~

两道题都用很小的热树，只有一个 CLSID。宿主入口题用测试进程和真实的句柄表，没有过 PE 入口或 ntdll，
没有计入生成种子、跨进程追账或实际填字体、布局、时区的时间。没有量软件启动或多线程争锁。

## 核对

新增两题在旧版 aarch64 上先通过。第一题拿着同一个引用，先改父键名，再改键名，复查键盘布局和字体换名单。
第二题把末尾换成小写 s、长 s、ß、落单的高代理单元和 0xffff，对照原来的 same_name，还检查同名异路径。
这些是和原实现的对照，不据此给真 Windows 的 Unicode 行为下结论。

两种架构的 NT 相关测试各过 129 项。宿主 aarch64 过 113 项、x86_64 过 115 项，包括续装路径和用替身核对用户设置。
key_views 各过 1 项、key_watches 各过 13 项。另指定本目录 rt，两种架构各补过 2 项登记测试，
都答 `Count { files: 409, scripts: 545, failed: 0, folders: [] }`，种子 2444622 字节。
x86_64 还补过 conwin_setup，三次都是 2444622 字节。没跑 400 线程的账本题和其他手动计时题。

## 复测

在有 rt、night-tools、timeout 和两套 MinGW 的验收副本根运行。要复现旧版时间，在 d47859cc9 放入两份示例，用同样的 release 命令编。
最后一组 PE 题留给沙盒外，逐题核对两种位数的下限，任一项没过就停。检查后再清小题脚本打印的细账目录。
这组题能查登记、链接和父键视图，不能回答软件启动快了多少。

~~~bash
(
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_NTDLL="$PWD/rt/lib/wine/x86_64-windows/ntdll.dll"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/key-fill.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work/tmp"
mkdir "$KEAINIE_HOME" "$TMPDIR"
(
cd base
for target in aarch64-apple-darwin x86_64-apple-darwin; do
  cargo test --offline --locked -j 3 --target "$target" -p base-nt --lib -- --test-threads=1 registry:: registrar:: system_keys:: seed:: names::tests:: security::
  cargo test --offline --locked -j 3 --target "$target" -p base-host --lib -- --test-threads=1 calls::keys::tests:: runtime_registry:: hive::tests:: reboot::tests:: peer::key_tests:: proxy::tests:: --skip one_of_many_goes_on_with_what_was_left
  cargo test --offline --locked -j 3 --target "$target" -p base-host --lib -- --ignored --test-threads=1 --nocapture runtime_registry::tests::the_runtime_registers_its_classes runtime_registry::tests::a_replaced_dll_brings_its_new_classes
  cargo test --offline --locked -j 3 --target "$target" -p base-host --test key_views --test key_watches -- --test-threads=1
done
KEAINIE_BASE_RT="$PWD/../rt" cargo test --offline --locked -j 3 --target x86_64-apple-darwin -p base-host --lib -- --ignored --test-threads=1 --nocapture runtime_registry::tests::conwin_setup
cargo run --offline --locked -j 3 --release --target x86_64-apple-darwin -p base-nt --example key_fill
cargo run --offline --locked -j 3 --release --target x86_64-apple-darwin -p base-host --example key_close
)
for probe in regshare.c reglink.c wowreg.c wowmark.c dupkey.c; do
  bash night-tools/small.sh "$probe" > "$work/score"
  cat "$work/score"
  awk -v q="$probe" '$1==q {n++; if ($2 ~ /^[0-9]+$/ && $2+0 >= $3+0) ok++} END {exit !(n==2 && ok==2)}' "$work/score"
done
)
~~~
