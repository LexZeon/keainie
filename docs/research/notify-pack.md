# 目录变动通知直接打包（B141㉑）

2026-12-28。Windows Server 2025 [Window/watch_between、watch_pending、watch_room_0～2](../../tools/nt-answers/window/windows-2025.tsv)
用[这份题](../../tools/nt-answers/w_watch.h)量到，两次请求之间攒的三条一起给，第一条的下一项偏移是 28。
单条七个 UTF-16 单元的名字，写出 26 字节，下一项偏移是 0。缓冲区太小时答 0000010C，写出 0 字节，再问要等下一次变动。
字段照微软 FILE_NOTIFY_INFORMATION，筛选、溢出照 ReadDirectoryChangesW。

[上回](notify-write.md)省掉原件写入时重新登记名字的步骤。这次只改[把通知交给程序](../../base/crates/nt/src/notify.rs)的部分。
原来每条都要存一份名字，再把动作和名字逐条抄到输出里。现在收到时就写好小端的三个 DWORD 和 UTF-16 名字。
下一条真来了才补齐到四字节。交出去时把末条的 NextEntryOffset 清零，直接移交缓冲区。
初次请求的容量仍是上限，按实际变动扩容，超限或留不到地方时丢掉整批，请程序重扫。
是否放得下仍照原版算上末尾对齐，只差末尾一两个字节时的结果等[真机补题](questions-for-windows.md#self-d-088b141)。

## 两种架构各测两批

基线 b19304121。两版使用同一份 [notify_cost](../../base/crates/nt/examples/notify_cost.rs)，发布版，单线程。
每轮每档用 32 份名单，每份 1024 件。从递交事件开始，到取出整批通知为止。建名单和逐批核对状态、偏移、动作、名字、补零都在计时外。
写入是每个文件写一次，续写是 128 个文件各写八次。改名一对算一件，交错先给旧名再倒序给新名，分批把两头分开给。
各预热一次，第一批奇数轮先旧、偶数轮先新，第二批反过来。下表是第一批十对的中位数，单位为每件纳秒，末列为新版更快的对数。

| 每批件数 | 操作 | x86_64 前 → 后 | 变化 | aarch64 前 → 后 | 变化 | 更快（x86_64、aarch64） |
|---:|---|---:|---:|---:|---:|---:|
| 1 | 新建 | 521.85 → 456.85 | -12.46% | 415.90 → 377.45 | -9.25% | 10、10 |
| 1 | 写入 | 255.70 → 195.90 | -23.39% | 193.25 → 165.80 | -14.20% | 10、10 |
| 1 | 续写 | 224.60 → 165.10 | -26.49% | 164.75 → 133.20 | -19.15% | 10、10 |
| 1 | 删除 | 282.05 → 227.65 | -19.29% | 190.75 → 153.45 | -19.55% | 10、10 |
| 1 | 改名 | 1864.55 → 1832.30 | -1.73% | 1113.35 → 1093.10 | -1.82% | 7、9 |
| 1 | 分批 | 2948.45 → 2906.75 | -1.41% | 1675.30 → 1655.95 | -1.16% | 6、9 |
| 128 | 新建 | 437.05 → 405.70 | -7.17% | 353.95 → 337.00 | -4.79% | 10、10 |
| 128 | 写入 | 215.90 → 186.85 | -13.46% | 175.00 → 160.75 | -8.14% | 10、10 |
| 128 | 续写 | 175.15 → 145.55 | -16.90% | 137.20 → 121.70 | -11.30% | 10、10 |
| 128 | 删除 | 236.20 → 209.50 | -11.30% | 156.40 → 142.60 | -8.82% | 9、10 |
| 128 | 改名 | 1513.75 → 1461.50 | -3.45% | 913.65 → 873.75 | -4.37% | 9、10 |
| 128 | 交错 | 1508.60 → 1451.65 | -3.78% | 921.15 → 884.00 | -4.03% | 10、10 |
| 128 | 分批 | 2262.85 → 2171.35 | -4.04% | 1401.15 → 1370.95 | -2.16% | 9、9 |

第二批单条写入，x86_64 263.15 → 201.90 纳秒（少 23.28%），aarch64 194.95 → 167.80 纳秒（少 13.93%）。
两批的单条写入各架构都是 20 对全部更快。分批改名的改善小，aarch64 第二批单对改名分开报只快 0.64%，十对有四对没变快。
下面是第一批单条写入的原数。

| 架构和版本 | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| x86_64 前 | 255.5 | 263.3 | 256.0 | 253.9 | 255.8 | 245.1 | 256.7 | 255.5 | 255.6 | 261.0 |
| x86_64 后 | 202.0 | 201.1 | 201.9 | 195.0 | 187.8 | 190.0 | 197.1 | 195.8 | 195.9 | 195.9 |
| aarch64 前 | 193.4 | 193.2 | 197.7 | 194.6 | 193.3 | 192.0 | 189.5 | 192.4 | 193.8 | 192.4 |
| aarch64 后 | 162.9 | 168.0 | 168.6 | 163.2 | 166.1 | 166.9 | 166.2 | 165.1 | 165.5 | 165.0 |

## 暂存和交出的容量

临时程序分别给两个版本的 Watcher::push 送入动作 3，名字从 `项目-文件-0001.txt` 起，容量上限 65536 字节。
旧版暂存按 changes.capacity() 乘每格大小（32 字节），再加各个名字的 capacity() 乘 2。新版只数 changes.capacity()。
交出一栏单独读 take(65536) 返回的 bytes.capacity()。两种架构数字相同。单位为字节，不含分配器和名单，未量进程峰值。

| 条数 | 暂存容量前 → 后 | 交出容量前 → 后 | 实交长度 |
|---:|---:|---:|---:|
| 1 | 156 → 40 | 40 → 40 | 40 |
| 65 | 5916 → 5120 | 2600 → 5120 | 2600 |
| 128 | 7680 → 5120 | 5120 → 5120 | 5120 |
| 129 | 11804 → 10240 | 5160 → 10240 | 5160 |
| 1024 | 61440 → 40960 | 40960 → 40960 | 40960 |
| 1638 | 111400 → 65536 | 65520 → 65536 | 65520 |
| 1639 | 65536 → 0 | 0 → 0 | 0 |

旧版生成结果时两份同时在。新版两栏是同一块，刚扩容时交出的容量可能更大，如 129 条时多留 5080 字节。
[宿主](../../base/crates/host/src/watch.rs)放锁后按长度交给请求，交完即放掉。第 1639 条溢出，旧版暂存的是清空后还在的数组，新版整块放掉。

新增回放 records_between_requests 比三条原始字节、短一字节和重扫后的下一次。packed_records_use_one_bounded_buffer
用 65 条带代理对的名字跨过扩容点，查上限、交出指针、末尾长度和第 66 条溢出。另在临时程序里用两版原函数逐批比对。
每种架构用八种批长（1、2、3、5、9、17、33、65），从 0～129 个单元的名字轮流起步，每条长度加 43 再对 130 取余，五种动作轮换。
有效容量和取回容量各选八档（0、16、对齐总长减二、减一、原长、加一、65536、usize::MAX）。
每组依次正常送、半途报漏、重送、只送一条，后两批取回不限长。含空名和孤立代理项，只核对旧版行为。两架构都输出 `266240 批，准备状态、返回值和字节一致`。

## 沙盒外复测

在有 rt、两套 MinGW 和 timeout、能收到 FSEvents 的 Mac 验收副本根跑。先核对两种架构的通知和真实目录，
再逐行比对 [watched.c](../../tools/nt-answers/two-files/watched.c) 两种位数与同一份 27 行答卷。
本轮没有量系统投递积压、跨进程和实际软件刷新时间。

~~~bash
set -euo pipefail
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
unset KEAINIE_BASE_HOME KEAINIE_BASE_TEST_LOCAL_VOLUME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/notify-pack.XXXXXXXX")
trap 'rm -r -- "${work:?}"' EXIT
export TMPDIR="$work/tmp" KEAINIE_HOME="$work/home"
mkdir "$TMPDIR" "$KEAINIE_HOME" "$work/bin"
(
    cd base
    for arch in x86_64 aarch64; do
        args=(--offline --locked -j 3 --target "$arch-apple-darwin")
        cargo run "${args[@]}" --release -p base-nt --example notify_cost
        WATCH_SEEDS=16000 cargo test "${args[@]}" -p base-nt --lib notify:: -- --test-threads=1
        cargo test "${args[@]}" -p base-host --lib -- --test-threads=1 \
            watch::tests::a_real_folder_tells_what_changed \
            watch::tests::a_rename_told_in_two_halves_is_still_one \
            watch::tests::a_file_deleted_and_written_again_is_told_every_time
    done
    cargo build -j 3 --offline --locked --target x86_64-apple-darwin -p base-host
)
bin=$CARGO_TARGET_DIR/x86_64-apple-darwin/debug
out=$(find "$bin/build" -name winemac.so -exec ls -t {} + | sed -n '1p')
test -n "$out"
cp "$bin/keainie-base" "$bin/libbase_host.dylib" "${out%/*}"/*.so "$work/bin/"
ntdll=$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll
for bits in x86_64 i686; do
    (
        export KEAINIE_HOME="$work/$bits"
        mkdir "$KEAINIE_HOME"
        "$bits-w64-mingw32-gcc" -O1 -static tools/nt-answers/two-files/watched.c -o "$work/$bits.exe"
        cd "$KEAINIE_HOME"
        timeout --foreground -k 3 55 "$work/bin/keainie-base" --ntdll-start "$ntdll" "$work/$bits.exe" \
            </dev/null | tr -d '\r' > "$work/$bits.txt"
    )
    diff -u tools/nt-answers/two-files/watched.windows-2025.txt "$work/$bits.txt"
    echo "$bits 逐行一致"
done
~~~
