# 按路径打开注册表键（B137⑤，2026-12-28）

## 依据

真 Windows 的 [NtOpenKey/other_case、missing](../../tools/nt-answers/windows/windows-2025.tsv) 区分命中和缺名，不分名字大小写。
[wowmark 的 native_twice_root、native_end_twice_whole](../../tools/nt-answers/wowmark/windows-2025.tsv) 表明路径中间和结尾多余的反斜杠可以跳过。
[reglink 的 through、make_through](../../tools/nt-answers/reglink/windows-2025.tsv) 要穿过链接继续查找和新建。
[ADR 0262](../adr/0262-registry-seed-from-runtime-scripts.md) 的子键表已经按大写名字排好。

[原来查键统计](key-info.md)和[读值](value-answer.md)都从拿到键以后开始量。这次量前一步。
[查找](../../base/crates/nt/src/registry.rs)原来先复制根名来比，再收集全部路径段，每段都要新分配一份大写名。
现在只在比根名时借用它，放开锁后沿原路径逐段取，遇到链接才把剩下的路径接在目标后面。
打开和回放流水账共用子键二分查找。最多 64 个 UTF-16 单元的大写名放在栈上，超过就分配，长度不截断。
ASCII 直接转大写，其余仍用 names::key_unit。没加缓存，没改建键、列举顺序、32 位视图或存盘格式。
找不到最后一段时仍要复制它，供建键用。

## 单次打开耗时

[计时题](../../base/crates/nt/examples/key_open.rs)用 x86_64 release，在同一台 Mac 上单线程跑。
旧版 b7930fcb 加同一份计时题，新版只改 registry.rs。每轮各起一个新旧进程，奇数轮先旧，偶数轮先新。
每组先核对返回的键或错误码，预热 128 次，计时 100000 次，含释放。12 对中每组新版都更快，24 个进程退出码全为 0。
下表为各轮平均耗时的中位数，单位纳秒。

| 路径 | 旧版 | 新版 | 减少 |
|---|---:|---:|---:|
| 相对打开 Classes，换大小写 | 161.830 | 59.530 | 63.2% |
| 相对打开，末段没有 | 165.955 | 57.840 | 65.1% |
| 相对打开，中文、ß 和希腊字母 | 168.420 | 118.965 | 29.4% |
| 相对打开，128 个小写 a | 1334.585 | 283.340 | 78.8% |
| 完整路径，4096 个 CLSID 中的一把再往下开 InprocServer32 | 1396.820 | 517.570 | 62.9% |
| 同长完整路径，在 Classes 那层缺名 | 467.990 | 115.330 | 75.4% |

只量重复打开已经展开的树。完整路径新版各轮 516.03～526.39 纳秒。没量从磁盘展开、Windows 调用、跨进程对账、真实软件启动或进程峰值。

## 核对

两项新增测试先在旧实现通过。短名区两侧取 1、38、63、64、65、255 个 UTF-16 单元，末尾分别放小写字母、ß、希腊字母、中文、单独的代理单元和 0xffff，
按原名和建表时的大写名都要找到同一把键。另一项从链接继续走多段，核对中间缺键、末段新建、反复分隔和只打开链接本身。
这些组合用来对照旧实现，不作为新的真机结论。

base 格式、aarch64 和 x86_64 全目标 clippy -D warnings 通过。两边各过 63 项底座测试、8 项监看入口测试。
宿主常规用例分别过 22、23 项。另给仓库内 rt，分别补过 2、3 项默认忽略的用例，含注册脚本生成种子后打开 InprocServer32 和替换 DLL 后重读。

本轮将小题脚本临时副本里的题目改为逐份跑，减少同时存在的测试家，计分未改。下表按 64 位、32 位分别和仓库真机答案对比，均达到 small.txt 下限。

| 题 | 64 位 | 32 位 |
|---|---:|---:|
| reglink.c | 46/46 | 46/46 |
| wowreg.c | 226/232 | 300/304 |
| wowmark.c | 303/362 | 270/362 |

reglink 两份逐行一致。wowmark 每份的 16 行 Mark/native_ 中，状态码全部相同，五行路径末段底座答 CurrentControlSet，真机答 ControlSet001。
[系统键](../../base/crates/nt/src/system_keys.rs)直接建在 CurrentControlSet 下，这次没动。未逐行比对旧版底座的完整输出。
日志报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，未测跨进程。

## 复测

有 rt 和 night-tools 的仓库根执行。计时输出为组名、次数、每次纳秒数。要对比旧版，可将同一份计时题放到 b7930fcb 的相同位置，
分别构建并保留两个版本的 key_open，再按上面的顺序交替运行。regshare 要留到允许跨进程的机器上，两种位数应各得 48。
看完可清掉脚本打印的细账目录。

```sh
(
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/key-open.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 TMPDIR="$work" KEAINIE_HOME="$work/home"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir "$KEAINIE_HOME"
export KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_NTDLL="$PWD/rt/lib/wine/x86_64-windows/ntdll.dll"
(cd base && cargo run --offline -j 3 --release --target x86_64-apple-darwin -p base-nt --example key_open)
for arch in aarch64 x86_64; do
    (cd base && cargo test --offline -j 3 --target "$arch-apple-darwin" -p base-nt --lib -- registry:: registrar:: seed:: names::tests:: --test-threads=1)
    (cd base && cargo test --offline -j 3 --target "$arch-apple-darwin" -p base-host --lib -- calls::keys::tests:: runtime_registry:: --test-threads=1)
    (cd base && cargo test --offline -j 3 --target "$arch-apple-darwin" -p base-host --lib -- runtime_registry:: --ignored --test-threads=1)
    (cd base && cargo test --offline -j 3 --target "$arch-apple-darwin" -p base-host --test key_watches -- --test-threads=1)
done
for q in reglink.c wowreg.c wowmark.c regshare.c; do bash night-tools/small.sh "$q"; done
)
```
