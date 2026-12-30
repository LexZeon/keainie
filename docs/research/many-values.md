# 一把注册表键里有许多值（B137⑤，2026-12-28）

[真 Windows 的 NtEnumerateValueKey/order](../../tools/nt-answers/windows/windows-2025.tsv) 列出 `v,abc,B`。
[regshare.c 的答案](../../tools/nt-answers/regshare/windows-2025.tsv)里，改数据后仍是 `Model,after`（spell_other），
删掉再写则是 `after,model`（spell_again）。所以值仍按写入次序放，换个大小写来写也只换类型和数据。
[ADR 0318 第 4、7 条](../adr/0318-one-registry-as-a-ledger.md)还要求重开后能照原样读回，迟填的字体表不能盖掉程序的改动。

[上次读值](value-answer.md)主要量首项。登记几百个字体、从种子里展开一把键或照着流水账写入时，
原来每个名字都要从头找，添第 512 个值要和前 511 个比。[现在](../../base/crates/nt/src/registry/values.rs)从第 32 个值起，
按大写名字分桶，桶里只记原表下标。命中后再比名字，长名每 64 个 UTF-16 单元算一段。仍按原来的规则逐单元换大写。
这只影响内存里的查找。列举、写种子和[写改动树](../../base/crates/nt/src/registry/tree.rs)都沿用原表，盘上没有索引。

- 增长时桶数按二的幂翻倍。删除时要挪动后面的值，修正下标仍要扫一遍。剩下不足桶数四分之一时缩表，不足 16 项撤掉索引。
- 第 32 项建、少于 16 项撤是为了避免在边界上反复建表。没有逐个试出最优门槛。
- x86_64 上改前改后 Key 都是 360 字节。512 项新建的索引占 8264 字节（两组各 512 个下标，外加 72 字节的结构体），旧版没有这笔开销。只量结构和数组容量，不含分配器开销和进程内存峰值。

## 实测

[计时题](../../base/crates/nt/examples/many_values.rs)用 x86_64 release，单线程。改前 3133ffdb 加同一份题，改后另编一份。
先旧后新、先新后旧轮换，共 12 对。填表先预热一批。每项取 12 次每轮平均耗时的中位数，单位纳秒。

| 值数 | 刷新整把 | 查首项 | 换大写轮查 | 查缺名 | 写相同值 | 删掉再写 |
|---:|---:|---:|---:|---:|---:|---:|
| 1 | 56.93→59.71 | 47.28→47.47 | 58.23→57.41 | 27.95→27.84 | 43.22→43.98 | 1282.07→1249.03 |
| 16 | 1693.20→1706.22 | 46.11→45.26 | 205.65→204.45 | 280.74→278.36 | 217.50→198.16 | 1643.39→1552.98 |
| 64 | 18415.03→12382.49 | 45.59→47.72 | 624.95→145.31 | 1062.86→77.78 | 713.85→128.50 | 2753.90→1682.94 |
| 512 | 943502.56→83174.50 | 45.78→47.48 | 4463.02→147.54 | 8219.58→58.98 | 5366.15→130.06 | 13731.11→3802.25 |
| 4096 | 55383395.50→673666.50 | 45.77→47.73 | 34336.06→313.40 | 67137.07→80.46 | 41617.84→158.37 | 91735.19→25719.00 |

- 在内存里的字体键填合成数据，名字为 `Setting00000` 起的连续编号，值都是 4 字节。整把刷新用 refresh_fonts，备好输入后开始计时，含丢弃旧值。每轮刷 4096 除以值数次。
- 首项同名查 10 万次。轮查、缺名和重复写各做 100000、62500、15625、1953、1024 次。轮查和重复写每次下标加 73 再取余，缺名固定查 `SETTING99999`。删掉再写做 256 对。
- 512 项轮查每轮平均值的范围是 4312～4547 → 139～158 纳秒。4096 项改后波动较大，229～422 纳秒。首项在有索引时慢约 2 纳秒。只量这一组同长度、同前缀的名字，缺名落在哪个桶也会影响时间。
- 只量已打开键的内存操作，未计宿主写回、进程间对账、读取系统字体或真实软件启动。24 次计时进程失败 0 次。

## 核对

- [三个行为测试](../../base/crates/nt/src/registry.rs)改前先在 aarch64 跑过。改后再查重名、次序、删掉重写、空名、孤立代理项、长名、整批换表、从种子加载、压成树再展开。非 ASCII 和孤立代理项只核对保留旧行为。
- [另测桶内重名比较和缩表](../../base/crates/nt/src/registry/values.rs)。用 129 个名字找出落在同一桶的五个，分别删中间、最早和最后的值。再加到 512 个，每删一项都逐个核对位置，直到 15 个。第一版用连续码点造名字，1040 和 1072 是同一西里尔字母的大小写，查第 72 项得到第 40 项。改用十进制序号保证各项名字不同。
- 底座格式和两架构全目标 clippy（-D warnings）通过。跳过会起 400 个线程的 one_of_many_goes_on_with_what_was_left 和单量空待办的 cost_of_an_empty_day。表里各组均为 `0 failed`。

| 架构 | 注册表、种子、名字等 | 宿主账本、键调用、登记等 | 另带 rt 验登记 | 监看 |
|---|---:|---:|---:|---:|
| x86_64 | 75 | 70 | 3 | 8 |
| aarch64 | 75 | 67 | 2 | 8 |

以下小题用同一份空白测试家。64 位程序写 512 个值，退出后 32 位程序改第 200 号、删第 100 号再用小写重写，最后 64 位重开。
每次逐个用大写查数据，逐个列举对原名和次序，核对第 513 项不存在。实际输出如下。

```text
64 write 512/512
32 change 512/512
64 check 512/512
```

再跑 [q_registry](../../tools/nt-answers/probe.c)，与 [64 位卷](../../tools/nt-answers/windows/windows-2025.tsv)、
[32 位卷](../../tools/nt-answers/windows32/windows-2025.tsv)逐行比，读值和列举值各 21/21，整组 67/67、66/67。
32 位 NtQueryKey/class_7 真机 `bytes=000400009999`，底座 `bytes=000000009999`，和[上回](value-answer.md)相同。
32 位编译时未调用的 q_vmx2.h、q_token2.h 有宽度警告。
沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。未测并发跨进程共享。
自动审批拒绝清理本轮测试家和临时目录，残留见夜报。

## 沙盒外复测

在有 rt、night-tools 和两套 MinGW 的仓库根执行。计时题打出一轮的值数、项目、次数和平均纳秒。
旧版在 3133ffdb 放同一份计时题，两个版本分别保留编好的程序，按上面的次序运行。
最后一题 regshare.c 要跨进程，两种位数各应对上 48 行。小题脚本另留细账，看完清掉。

```sh
(
set -eu
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=3
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/many-values.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home" KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$KEAINIE_HOME" "$KEAINIE_BASE_TRASH_TEST"
(
set -eu
export KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_NTDLL="$PWD/rt/lib/wine/x86_64-windows/ntdll.dll"
cd base
cargo fmt --all --check
for arch in x86_64 aarch64; do
  t="$arch-apple-darwin"
  cargo clippy --offline --locked -j 3 --all-targets --target "$t" -- -D warnings
done
for arch in x86_64 aarch64; do
  t="$arch-apple-darwin"
  cargo test --offline --locked -j 3 --target "$t" -p base-nt --lib -- registry:: registrar:: seed:: names::tests:: reboot:: --test-threads=1 --show-output
  cargo test --offline --locked -j 3 --target "$t" -p base-host --lib -- hive::tests:: calls::keys::tests:: runtime_registry:: reboot:: --test-threads=1 --skip one_of_many_goes_on_with_what_was_left
  cargo test --offline --locked -j 3 --target "$t" -p base-host --lib -- runtime_registry:: --ignored --test-threads=1
  cargo test --offline --locked -j 3 --target "$t" -p base-host --test key_watches -- --test-threads=1
  du -sh "$CARGO_TARGET_DIR"
done

cargo run --locked --offline -j 3 --release --target x86_64-apple-darwin -p base-nt --example many_values
)
(
set -eu
export KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
base="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug/keainie-base"
ntdll="$PWD/rt/lib/wine/x86_64-windows/ntdll.dll"
(cd base && cargo build --offline --locked -j 3 --target x86_64-apple-darwin -p base-host)
cd "$TMPDIR"
cat > many.c <<'C'
// regshare.c 的 order_again、spell_other、spell_again。只在空白测试家中跑。
#include <windows.h>
#include <stdio.h>
#include <string.h>
int main(int argc, char **argv) {
    HKEY key;
    DWORD disp, i, v, size, len, kind;
    wchar_t name[32], got[32];
    if (argc != 2) return 1;
    if (RegCreateKeyExW(HKEY_CURRENT_USER, L"Software\\ManyValues", 0, NULL, 0, KEY_ALL_ACCESS, NULL, &key, &disp)) return 2;
    if (!strcmp(argv[1], "write")) {
        if (disp != REG_CREATED_NEW_KEY) return 3;
        for (i=0;i<512;i++) {
            swprintf(name, 32, L"Item%03lu", i);
            if (RegSetValueExW(key, name, 0, REG_DWORD, (BYTE*)&i, sizeof(i))) return 4;
        }
    } else if (disp != REG_OPENED_EXISTING_KEY) return 5;
    if (!strcmp(argv[1], "change")) {
        v=999;
        if (RegSetValueExW(key,L"ITEM200",0,REG_DWORD,(BYTE*)&v,sizeof(v))) return 6;
        if (RegDeleteValueW(key,L"ITEM100")) return 7;
        v=100;
        if (RegSetValueExW(key,L"item100",0,REG_DWORD,(BYTE*)&v,sizeof(v))) return 8;
    }
    int changed=strcmp(argv[1],"write")!=0;
    for (i=0;i<512;i++) {
        DWORD n=(!changed || i<100)? i : (i==511? 100:i+1);
        DWORD expected=(changed && n==200)?999:n;
        swprintf(name,32,L"ITEM%03lu",n);
        size=sizeof(v);
        if (RegQueryValueExW(key,name,NULL,&kind,(BYTE*)&v,&size) || kind!=REG_DWORD || size!=4 || v!=expected) return 9;
        swprintf(name,32,(changed && n==100)? L"item%03lu":L"Item%03lu",n);
        len=32;
        if (RegEnumValueW(key,i,got,&len,NULL,NULL,NULL,NULL) || wcscmp(got,name)) return 10;
    }
    len=32;
    if (RegEnumValueW(key,512,got,&len,NULL,NULL,NULL,NULL)!=ERROR_NO_MORE_ITEMS) return 11;
    if (RegCloseKey(key)) return 12;
    printf("%u %s 512/512\n",(unsigned)(sizeof(void*)*8),argv[1]);
    return 0;
}
C
for arch in x86_64 i686; do
    "$arch-w64-mingw32-gcc" -O2 -Wall -Werror many.c -o "many-$arch.exe"
done
for step in write change check; do
    arch=x86_64
    if [ "$step" = change ]; then arch=i686; fi
    "$base" --ntdll-start "$ntdll" "$PWD/many-$arch.exe" "$step"
done
)
sed -n '/^root=\$PWD$/,/^done$/p' docs/research/value-answer.md | bash -eu
bash night-tools/small.sh regshare.c
)
```
