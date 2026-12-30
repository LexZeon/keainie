# 查最长子键名和类名（B137⑤，2026-12-28）

据 [ADR 0200](../adr/0200-registry-listing.md) 和 [q_regenum.h](../../tools/nt-answers/q_regenum.h)，
Windows Server 2022、2025 的 [64 位](../../tools/nt-answers/windows/windows-2025.tsv)和 [32 位](../../tools/nt-answers/windows32/windows-2025.tsv)
答卷里，A、b、c 三个子键中只有 A 带类名 Kc。NtQueryKey 的第 2 类答 `subkeys=3 max_name=2 max_class=4`，
第 4 类答 `subkeys=3 max_name=2`。从上一级用 NtEnumerateKey 列第 2 类也要给这两个最大字节数。

[上次查键](key-info.md)省了逐把复制子键名，[值表](value-max.md)也能记住最大长度。
父键下有几千个登记项时，每次 RegQueryInfoKeyW 仍要扫两遍子键表，第二遍还要到每个子键里取类名长度。

## 重新量的时机

[父键](../../base/crates/nt/src/registry.rs)在原有的锁下分别记两个最大长度。名字换成大写时 UTF-16 单元数不变，类名建好以后不变。
加子键取较大者。移走最长的非空项，即使有并列，也把对应的数标为待查。下次问到这一项才重新量。
第 4 类不问类名，不能顺手把待查的类名清掉。改名按移走再加入处理，写账失败时还没有动表。
从种子展开和[叠加改动树](../../base/crates/nt/src/registry/tree.rs)用同一对增删入口。[账本](../adr/0318-one-registry-as-a-ledger.md)和种子格式不变。

一项用一字节记单元数，255 表示待查。达到 255 个单元的那一项每次都从表里量，按实际长度乘二回答。
两架构新旧版本都输出 `Key 360 字节`，没有新增堆分配。没量进程峰值。
删除时从头按指针找自己，找到就从有序表移走这一项，原来用 retain 走完整张表。下表的增删一栏包含这处变化。

## 单线程计时

在 db8cdecff 放入相同的[计时题](../../base/crates/nt/examples/key_info.rs)，和改后各编两种架构的 release。
每架构 12 对，奇数轮先旧，偶数轮先新。48 次各输出 19 行，失败 0 次。每轮总耗时除以次数后取 12 轮中位数。单位纳秒，旧 → 新。

| 架构 | 常驻子键 | 第 2 类 | 第 4 类 | 短名增删 | 长名增删 | 新增每把 |
|---|---:|---:|---:|---:|---:|---:|
| x86_64 | 0 | 42.97 → 43.69 | 50.80 → 50.69 | 1508.40 → 1521.20 | 2157.03 → 2156.19 | — |
| x86_64 | 8 | 47.74 → 43.38 | 50.64 → 50.39 | 1539.67 → 1526.16 | 2260.74 → 2245.66 | 2260.44 → 2317.75 |
| x86_64 | 256 | 181.57 → 43.42 | 111.03 → 50.56 | 2349.49 → 1977.47 | 3045.03 → 2839.25 | 2502.77 → 2479.51 |
| x86_64 | 4096 | 4433.76 → 43.61 | 1035.42 → 50.80 | 19186.87 → 7418.94 | 19698.24 → 13186.72 | 2231.77 → 2225.70 |
| aarch64 | 0 | 25.40 → 25.20 | 27.63 → 27.31 | 903.08 → 925.09 | 1208.60 → 1233.94 | — |
| aarch64 | 8 | 28.27 → 23.66 | 28.02 → 26.13 | 895.77 → 904.13 | 1255.57 → 1252.63 | 1190.13 → 1059.88 |
| aarch64 | 256 | 134.41 → 23.39 | 63.05 → 25.71 | 1442.03 → 1152.20 | 1817.10 → 1644.43 | 1160.37 → 1169.02 |
| aarch64 | 4096 | 3550.14 → 24.27 | 693.07 → 25.36 | 12920.47 → 4598.49 | 13312.32 → 8833.70 | 1382.26 → 1362.20 |

- 常驻项是 38 个字符的编号，类名为空，没有值。每类先查 32 次，再按表中四档分别查 100000、50000、20000、4096 次，含分配和释放答案。
- 两种增删各 1024 次，每次建一把、查父键第 2 类、删掉、再查第 2 类。短名用 Z，无类名。长名用 50 个 Z，类名 Kind，删后两项都得重算。
- 新增每把只量从上档加到本档的建键，事先备好名字，分别加 8、248、3840 把。8 把的计时很短，波动较大。
- 256 和 4096 项时两种查询、两种增删每对都是新版快。空键上 aarch64 短名增删慢 2.44%，长名慢 2.10%，两项均有 10 对变慢。
  只量同一进程已展开的内存树，没量盘上记账、多线程争锁或真实程序启动。

## 对答

- 原实现 aarch64 先过四道 key_sizes_。两道原题测改名、删除、种子叠加。新增并列最长、改名冲突和 254、255、257、300 单元边界，长串只对照旧实现。
  [另测追账](../../base/crates/nt/src/registry/ledger.rs)，先查过再从另一棵树改名、删除、同名重建，每步对照原句柄、写入方和压短后重开的树。
- [宿主入口](../../base/crates/host/tests/key_watches.rs)用两个句柄先查第 4 类，再从上一级列第 2 类。给 43 字节答需要 44，原缓冲不变。给 48 字节核对长度和末尾哨兵。
- 两架构 NT 各过 132 项，宿主 aarch64 过 78、x86_64 过 79。各另过视图 1、监看 14、运行时 DLL 登记 2。略过 400 线程、另起进程清理、系统字体和手动题。
  两架构 NT 各印五次「底座：几个进程共用的 SymbolicLink 有名字，里头的东西读不到」。宿主只读目录题按预期报 `Permission denied (os error 13)`。
- 64 位 PE 跑 probe.c 中的 q_registry，去回车后与 Server 2025 逐行相同，67/67。32 位编过，未调用的 q_vmx2.h 和 q_token2.h 有宽度警告。
  沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，到此停下，未跑 32 位或跨进程。

~~~text
NtEnumerateKey/full	00000000 need=30 class_offset=2c class_len=4 subkeys=1 max_name=8 max_class=0 values=1 max_value_name=2 max_data=4
NtQueryKey/full	00000000 need=2c recent=1 class_offset=ffffffff class_len=0 subkeys=3 max_name=2 max_class=4 values=3 max_value_name=6 max_data=4 after=99
NtQueryKey/cached	00000000 need=28 recent=1 title=0 subkeys=3 max_name=2 values=3 max_value_name=6 max_data=4 name_len=1c tail=0 after=99
~~~

## 沙盒外复跑

在有 rt、night-tools、两套 MinGW 和 timeout 的新验收副本根运行。计时输出一轮，列为常驻数、类别、次数、平均纳秒。
核对两种位数的 q_registry，32 位若仍有[第 7 类的旧差异](key-info.md)，显示差异后只放行这一行。
最后用 regshare.c 验父子进程的登记和通知，两种位数各应 48/48。这题不量跨进程查询耗时。脚本另留小题细账，见末行路径。

~~~bash
(
set -euo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1
export KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1
export KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_NTDLL="$PWD/rt/lib/wine/x86_64-windows/ntdll.dll"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/child-max.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work/tmp" KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$KEAINIE_HOME" "$TMPDIR" "$KEAINIE_BASE_TRASH_TEST"
(
cd base
for a in aarch64 x86_64; do
  t="$a-apple-darwin"
  cargo test --locked --offline -j 3 --target "$t" -p base-nt --lib -- key_sizes_ listing_answers_like_windows --test-threads=1
  cargo test --locked --offline -j 3 --target "$t" -p base-host --test key_watches -- child_sizes_across_handles
  cargo run --locked --offline -j 3 --target "$t" --release -p base-nt --example key_info -- --changes
done
cargo build --locked --offline -j 3 --target x86_64-apple-darwin -p base-host
)
src="$PWD/tools/nt-answers"
export KEAINIE_BASE_LANG=en-US
awk '{print} /^    if \(missing\) return 2;$/ {print "    q_registry(); return 0; }"; exit}' "$src/probe.c" > "$TMPDIR/key.c"
grep -q 'q_registry(); return 0;' "$TMPDIR/key.c"
for arch in x86_64 i686; do
  "$arch-w64-mingw32-gcc" -O2 -I"$src" "$TMPDIR/key.c" -o "$TMPDIR/key-$arch.exe"
done
for arch in x86_64 i686; do
  dir=windows
  if [ "$arch" = i686 ]; then dir=windows32; fi
  (
    cd "$KEAINIE_HOME"
    "$CARGO_TARGET_DIR/x86_64-apple-darwin/debug/keainie-base" --ntdll-start "$KEAINIE_BASE_NTDLL" "$TMPDIR/key-$arch.exe" > "$TMPDIR/$arch.raw" 2> "$TMPDIR/$arch.err"
  )
  head -4 "$TMPDIR/$arch.err"
  tr -d '\r' < "$TMPDIR/$arch.raw" > "$TMPDIR/$arch.got"
  sed -n '/^NtOpenKey\/missing/,/^NtSetValueKey\/deleted_key/p' "$src/$dir/windows-2025.tsv" > "$TMPDIR/$arch.want"
  test "$(wc -l < "$TMPDIR/$arch.want")" -eq 67
  if ! diff -u "$TMPDIR/$arch.want" "$TMPDIR/$arch.got"; then
    test "$arch" = i686
    sed '/^NtQueryKey\/class_7[[:space:]]/s/bytes=000400009999$/bytes=000000009999/' "$TMPDIR/$arch.want" | diff -u - "$TMPDIR/$arch.got"
  fi
  grep -E '^Nt(QueryKey/(cached|full)|EnumerateKey/full)[[:space:]]' "$TMPDIR/$arch.got"
done
bash night-tools/small.sh regshare.c | tee "$work/scores"
awk '$1=="regshare.c" {n++; if ($2==48 && $3==48) ok++} END {exit !(n==2 && ok==2)}' "$work/scores"
)
~~~
