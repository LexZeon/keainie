# 注册表读值和列举值（B137⑤，2026-12-28）

据 [ADR 0198](../adr/0198-registry-in-memory.md)、[ADR 0200](../adr/0200-registry-listing.md)、
[probe.c](../../tools/nt-answers/probe.c) 和 [q_regenum.h](../../tools/nt-answers/q_regenum.h)，
读值和按序列举值共用三种格式。第 0 类只带名字，第 2 类只带数据，第 1 类两样都带。
真 Windows 的 `NtQueryValueKey/full_name_of_3` 答 `need=24 data_offset=20`（十六进制）。
20 字节的头、6 字节的名字，补 6 个零才到第 32 字节。给的空间不够时还要用到原来的头长。

[读值和列举值](../../base/crates/nt/src/registry.rs)原来在键锁里先把名字抄成一份小端字节，再从空数组开始拼答案。
现在按类别一次留足空间，只在需要名字时直接写进答案。临时默认值也借用传来的名字。
例如只列数据时，4096 个 UTF-16 单元的名字省掉了 8192 字节的临时数组。普通完整答案的数组容量从 64 降到 60 字节。
容量是 Rust 的 Vec 报告的数，没量分配器实际占用或进程峰值。

`NtOpenKey/other_case` 和 regshare.c 的 spell_other 要求忽略大小写、保留原拼法。
原来每遇两个不同的单元，都要各建一个只有一项的数组。现在两边都是 ASCII 时直接比，其他情况共用
[names::key](../../base/crates/nt/src/names.rs) 原来的逐单元转换。比如 ſ 和 S 要走后一条。
不改变查找次序，没建值索引，也没动[查键统计](key-info.md)。

## 单次耗时

[计时题](../../base/crates/nt/examples/value_answer.rs)在同一台 Mac 上用 x86_64 release。
旧版是 eea35440 加计时题，新版只换上面两个源文件。各自编完立即另存程序，交替跑 12 对，奇数轮先旧，偶数轮先新。
24 个进程均退出 0。每项预热 128 次，表里是每轮平均纳秒数的中位数，括号里是最小和最大值。

| 项 | 每轮次数 | 改前（纳秒） | 改后（纳秒） |
|---|---:|---:|---:|
| basic，查名字 | 200000 | 161.06（158.13～172.86） | 65.70（64.52～66.99） |
| full，查名字和数据 | 200000 | 221.44（219.90～227.45） | 78.66（77.05～88.61） |
| partial，查数据 | 200000 | 112.96（111.67～114.09） | 49.27（47.13～56.84） |
| upper，大写查数据 | 100000 | 1007.75（1001.51～1016.24） | 70.56（68.32～95.47） |
| enum，列名字和数据 | 200000 | 213.74（205.65～220.43） | 71.30（70.18～88.83） |
| long，长名字只列数据 | 50000 | 436.26（431.63～440.00） | 45.36（42.84～47.15） |
| binary，查名字和 4096 字节数据 | 50000 | 353.86（346.43～361.07） | 160.35（153.12～168.54） |

普通名字为 WindowPlacement，数据 4 字节，upper 以 WINDOWPLACEMENT 查同一个值。
long 列第二个值，名字是 4096 个「一」。其余都读第一项。计入单线程找值、拼答案和释放。
未量在大键里逐个找、宿主写回、跨进程对账、首次展开或软件启动。

## 核对

- 三个入口、三种格式、五种名字，共 45 份答案逐字节比。包括空名字和空数据、中文、补充平面字符、奇数长度的数据、0/2/4/6 字节的空隙。另拿 128 个 ASCII 和 9 个其他单元两两配对，与整串转大写的结果比较。非 ASCII 和孤立代理项只核对保持原行为。
- base 的 registry、names、seed、registrar 两架构各 `61 passed; 0 failed`。名字测试打印了「底座：几个进程共用的 SymbolicLink 有名字，里头的东西读不到」。
- 在同一个临时家先跑 64 位、再跑 32 位的 `q_registry()`，和 [64 位卷](../../tools/nt-answers/windows/windows-2025.tsv)、[32 位卷](../../tools/nt-answers/windows32/windows-2025.tsv)逐行比。读值和列举值各卷均 21/21。整组 67/67、66/67，32 位仅 `NtQueryKey/class_7` 的 `bytes=000000009999` 和真机的 `bytes=000400009999` 不同，见 ADR 0200。未调用的 q_vmx2.h 和 q_token2.h 在编 32 位时有宽度警告。
- 两次日志都有「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。未测跨进程。

## 复测

从仓库根跑。计时输出依次为项目、次数、答案字节数、数组容量、纳秒。旧版在 eea35440 放同一份计时题。
下段还会在沙盒外跑 regshare.c，两种位数应各得 48。看完清掉 night-tools 打印的细账目录。

```sh
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
mkdir -p "$CARGO_TARGET_DIR"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
(
work=$(mktemp -d "$CARGO_TARGET_DIR/value-answer.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home"
mkdir "$KEAINIE_HOME"
(cd base && cargo run --locked -j 3 --release --target x86_64-apple-darwin -p base-nt --example value_answer &&
 cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host)
root=$PWD
export KEAINIE_BASE_RT="$root/rt" KEAINIE_BASE_LANG=en-US
src="$root/tools/nt-answers"
base="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug/keainie-base"
awk '{print} /^    if \(missing\) return 2;$/ {print "    q_registry(); return 0; }"; exit}' "$src/probe.c" > "$TMPDIR/read.c"
grep -q 'q_registry(); return 0;' "$TMPDIR/read.c"
cd "$TMPDIR"
for arch in x86_64 i686; do
    dir=windows
    if [ "$arch" = i686 ]; then dir=windows32; fi
    "$arch-w64-mingw32-gcc" -O2 -I"$src" read.c -o "$arch.exe"
    "$base" --ntdll-start "$root/rt/lib/wine/x86_64-windows/ntdll.dll" "$PWD/$arch.exe" > "$arch.raw" 2> "$arch.log" || { cat "$arch.log"; exit 1; }
    head -4 "$arch.log"
    tr -d '\r' < "$arch.raw" > "$arch.got"
    sed -n '/^NtOpenKey\/missing/,/^NtSetValueKey\/deleted_key/p' "$src/$dir/windows-2025.tsv" > "$arch.want"
    test "$(wc -l < "$arch.want")" -eq 67
    for set in got want; do
        grep -E '^Nt(Query|Enumerate)ValueKey/' "$arch.$set" > "$arch.$set.values"
    done
    diff -u "$arch.want.values" "$arch.got.values"
    wc -l "$arch.got.values" "$arch.got"
    if ! diff -u "$arch.want" "$arch.got"; then
        test "$arch" = i686
        sed '/^NtQueryKey\/class_7[[:space:]]/s/bytes=000400009999$/bytes=000000009999/' "$arch.want" | diff -u - "$arch.got"
    fi
    test "$(wc -l < "$arch.got.values")" -eq 21
done
)
work=$(mktemp -d "$CARGO_TARGET_DIR/value-share.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home"
mkdir "$KEAINIE_HOME"
bash night-tools/small.sh regshare.c > "$work/scores" || { cat "$work/scores"; exit 1; }
cat "$work/scores"
awk '$1 == "regshare.c" { n++; if ($2 == 48 && $3 == 48) ok++ } END { exit !(n == 2 && ok == 2) }' "$work/scores"
```
