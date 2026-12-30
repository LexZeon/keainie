# 打开名的续表也用完了，存盘时还能看见写入者吗（B141⑮）

2026-12-28 至 29，起点 `9010dfa1b`。据 [Server 2025 存盘原卷](../../tools/nt-answers/two-files/save.windows-2025.txt)，
`SV/writing_7_MoveFileEx` 答 `5 wrote=1 doc=later new=new`。同一文件两个名字，打开的是被盖的那个才挡住覆盖。
[第 72 类](../../tools/nt-answers/windows/windows-2025.tsv)的 link2_ex_open_target_replace 也拒绝覆盖。
[上次](writer-move.md)验证了一个桶挤满时能向下借。这次查整张表都满、写入者退出、腾出最后一格前后再开的情况。

## 复现

在同一台 Apple 芯片 Mac、工作树所在卷、无头调试版中串行测。没有测其他程序的负载。
[两份独占测试](../../base/crates/host/src/files/tests/open_writer.rs)各用一个新的临时家。用不同文件号逐项登记，填满 960 个普通位置和 65536 个共用位置，
没开六万多个描述符。真正的 doc 写有 old。另一份打开同一张表，只查它能不能看到占用。
[回收题](../../base/crates/host/src/shared/opens.rs)另开两份，把其中一份关掉模拟进程退出，不转交句柄。

最初的 aarch64 结果如下。三项各自 `0 passed; 1 failed`。

~~~text
full_names_writer                 left: (None, false, [])
                                 right: (Some(Status(3221225626)), false, [111, 108, 100])
full_names_link                   left: (None, false)
                                 right: (Some(Status(3221225626)), true)
reclaim_extra_before_slot_reuse   left: None
                                 right: Some(15104)
~~~

第一项覆盖打开没有报错，另一份看不到打开名，内容已经清空。第二项给原链接留了一格，替代文件记不下，链接却已被换走。
第三项旧槽的锁已经释放，另一槽仍拿不到空位。这里直接查了占名和打开后的内容，没有在沙盒里实跑两个 Windows 进程同时存盘。

## 修正和验证

按 [ADR 0398](../adr/0398-open-room.md)，续表满先接手退出者的待删记录，收回位置。仍满拒绝打开，沿用 C000009A。
这个码表示底座自己的资源限制。真机答案只决定哪些打开需要保护。表仍是第 11 版，32690176 字节。

| 场景 | x86_64、aarch64 各自的结果 |
| --- | --- |
| 整表占满 | 覆盖报资源不足，原稿仍是 old。没有本地打开或共享方式残留 |
| 腾出一格 | 同名开两次，关一个仍可见。另一硬链接名不能再占一格，最后关了才可从另一名重试清空 |
| 本地撤回 | [另一名连续失败 8 次](../../base/crates/host/src/files/names.rs)，只剩原名字、原 fd，监看数没变，随后可另开 |
| 清空符号链接本身 | 剩一格保留原链接和目标，无临时文件。剩两格能换成普通文件，占名被另一份看到，关后消失 |
| 持有者退出 | 活着时拒绝借用，退出后取到唯一空位。待删名交接一次，旧槽换人后仍看得见新登记和其他在用项 |

修后每架构宿主 `74 passed; 0 failed; 4 ignored`。五项另用独占家逐个跑，均过，包括打开名两项、512 条待删名、
[文件共享方式](record-room.md)的普通覆盖和链接覆盖。第四项忽略的是计时，只在 aarch64 另跑。
旧的满表删除题现在先正常打开、再由测试撤去登记，继续覆盖旧版只记在本地的情况。
NT 的 file、share 各架构合计 21 过。symlinks 各 `60 passed; 0 failed; 2 ignored; 0 measured; 1 filtered out`。
0x33 部分用途仍提示没做。跳过跨进程、建映像和网络卷。根和底座 fmt、两个架构全目标 Clippy 禁警告均过。未跑全仓。

## 计时

aarch64 的 measure_many_opens 每轮先登记，再由另一份查缺 2000 次，关到只剩第一个，再查缺 2000 次。
先旧后新，各七轮的中位数，单位纳秒。普通路径略慢。只量共用表，不含本地登记、满表回收和应用读写，没交替测，不能确定差别来自哪一步。

| 开着几个名字 | 每项登记 | 每次查缺 | 剩一个时查缺 |
| ---: | ---: | ---: | ---: |
| 960 | 279 → 295 | 27852 → 29273 | 10309 → 10590 |
| 10240 | 722 → 739 | 32597 → 33710 | 10244 → 10326 |

~~~text
旧   960 登记 1220 312 270 269 279 278 290
         查缺 35416 27920 27834 27852 27681 27743 27919
         剩一 10252 10309 10496 10236 10377 10476 10260
新   960 登记 455 328 293 287 295 313 285
         查缺 29452 29396 30930 29163 29273 28959 29015
         剩一 10776 10566 10694 10470 10659 10336 10590
旧 10240 登记 755 722 745 744 700 722 720
         查缺 32625 32147 32333 32303 32597 32806 32672
         剩一 10244 10431 10329 10371 10212 10225 10158
新 10240 登记 745 742 710 719 749 725 739
         查缺 33809 33481 33710 33674 33803 33996 33702
         剩一 10298 10290 10400 10326 10368 10752 10312
~~~

## 沙盒外复测

在有 rt、两套 MinGW 和 timeout 的独立工作树根执行。以下含另一进程设删除和 [save.c](../../tools/nt-answers/two-files/save.c)
原卷、先开 1200 件时的四行。1200 件会用到续表，远没填满。满表只用 Rust 题验证。
真进程持有整表时退出、旧版同跑、文件号不固定的卷和共享表本身打不开仍需另外核对。新建目录或文件后登记失败可能留下空项。

~~~bash
set -euo pipefail
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_TEST_NAMES_AT
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1
export KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_RT="$PWD/rt"
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/open096.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home" KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$KEAINIE_HOME" "$KEAINIE_BASE_TRASH_TEST" "$work/bin"
(
    cd base
    for arch in aarch64 x86_64; do
        target="$arch-apple-darwin"
        cargo test --locked --offline -j 3 --target "$target" -p base-host --lib -- \
            shared::opens:: files::names:: files::tests::a_late_writer files::tests::full_delete_table:: --test-threads=1
        for q in full_names_writer full_names_link retry_after_freeing_one_of_512_names link_record_exhaustion overwrite_record_exhaustion; do
            fresh=$(mktemp -d "$work/test.XXXXXX")
            KEAINIE_HOME="$fresh" cargo test --locked --offline -j 3 --target "$target" -p base-host --lib -- "$q" --ignored --test-threads=1
            rm -r "${fresh:?}"
        done
        cargo test --locked --offline -j 3 --target "$target" -p base-host --test symlinks -- --test-threads=1
    done
    cargo build --locked --offline -j 3 --target x86_64-apple-darwin -p base-host --lib --bin keainie-base
)
bin="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
out=$(find "$bin/build" -name winemac.so -exec ls -t {} + | sed -n '1p')
test -n "$out"
cp "$bin/keainie-base" "$bin/libbase_host.dylib" "${out%/*}"/*.so "$work/bin/"
src=tools/nt-answers/two-files
ntdll="$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll"
tr -d '\r' < "$src/save.windows-2025.txt" > "$work/original"
head -n 4 "$work/original" > "$work/many"
for arch in x86_64 i686; do
    export KEAINIE_HOME="$work/home-$arch"
    drive="$KEAINIE_HOME/base/drive_c"
    mkdir -p "$drive" "$KEAINIE_HOME/base/dosdevices"
    ln -s ../drive_c "$KEAINIE_HOME/base/dosdevices/c:"
    "$arch-w64-mingw32-gcc" -std=c11 -O1 -static -municode -Wall -Wextra -Werror "$src/save.c" -o "$drive/save.exe"
    for mode in original many; do
        set --
        if [ "$mode" = many ]; then set -- --many; fi
        (cd "$drive" && timeout --foreground 55 "$work/bin/keainie-base" --ntdll-start "$ntdll" "$drive/save.exe" "$@") > "$work/raw"
        tr -d '\r' < "$work/raw" > "$work/got"
        diff -u "$work/$mode" "$work/got"
    done
    rm -r "${KEAINIE_HOME:?}"
done
~~~
