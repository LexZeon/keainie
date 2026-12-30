# 清空符号链接时保留别人的新稿（B141⑭）

2026-12-29。[微软关于符号链接的说明](https://learn.microsoft.com/windows/win32/fileio/symbolic-link-effects-on-file-systems-functions)和
[底座的入口测试](../../base/crates/host/tests/symlinks.rs)区分打开链接本身和跟到另一端。
带 FILE_OPEN_REPARSE_POINT 清空或换新，原来指着的文件不动。Server 2025 的 [Swap 原卷](../../tools/nt-answers/swap/windows-2025.tsv)
里，按句柄开、建、跨目录改名，目录对换时错了零次。这份卷子没有问底座的临时名。下列竞争均为 Mac 端固定先后次序的复现。

## 为什么会丢

按 [ADR 0398](../adr/0398-open-room.md)，底座在链接旁边独占新建一个空文件。能先登记的盘先登记打开名和共享方式，再把空文件改成链接那个名字。
原来给整条路径时，每一步都沿原路走。核过临时名和链接后，整个文件夹搬走了，再往同一路径放两份同名文件，底座会把其中一份盖到另一份上。
即便文件夹没搬，别人从临时名写了内容，文件号不变。底座改名以后还要截短一次，别人刚刚写入的内容就没了。改名没做成，收尾也会把这份文件删掉。

- 按 Apple openat(2)、fstatat(2)、renameatx_np(2)，现在从打开链接到收尾用同一个父目录。已有目录句柄就沿用。打开的文件号不对就重新找。
- 临时名仍是新建的普通文件、只有一个名字、长度为零，目标仍是原链接，才能换上去。普通文件的覆盖仍用 ftruncate，换链接不再截第二次。
- 失败收尾先核对，移开再核对，不合就放回。移不开就保留。沿用 [移开旧稿的处理](aside-reuse.md)，不走盘满时就地删除那条路。

## 固定次序的实测

[七项测试](../../base/crates/host/src/files/tests/empty_link.rs)在同一线程插入文件操作。修前 aarch64 先跑，修后增加独占打开和重试，两架构都跑。
表里的「重找」指本次 open_existing 返回 Ok(None)。真正的调用者会再按名字查找，新一轮仍按程序要求的覆盖方式处理。

| 插入的操作 | 修前 | 修后 |
|---|---|---|
| 最后两项核对后搬走父目录，原位置同名两稿 | mine 被 other 盖掉 | 两稿都在，改的仍是搬走的目录，原句柄可再改名 |
| 同上，从一开始就给目录句柄 | 通过 | 通过 |
| 临时空文件被换成新文件 | 重找，保留 recover | 同左，重试能成功 |
| 临时文件原地写入 | 改名后截空 | 重找，保留 recover |
| 给临时文件加硬链接 | 两个名字成了同一文件 | 重找，保留别名 |
| 写临时文件再换掉目标 | 收尾删掉 recover | 保留 recover、原链接和新目标 |
| 改名后从新名字写入 | later 变空 | later 仍在 |

[收尾测试](../../base/crates/host/src/files/moves/aside_tests.rs)在临时名被移开后分别用旧描述符写入、换上另一份文件，两次都只剩一份 later。
以下依次是修前七项和修后 aarch64 的宿主组、NT 组、入口组。x86_64 各组通过数相同。两边另各单独通过四项满表测试。

~~~text
test result: FAILED. 2 passed; 5 failed; 0 ignored; 0 measured; 1208 filtered out; finished in 0.01s
test result: ok. 70 passed; 0 failed; 1 ignored; 0 measured; 1145 filtered out; finished in 0.46s
test result: ok. 21 passed; 0 failed; 0 ignored; 0 measured; 1174 filtered out; finished in 0.01s
test result: ok. 60 passed; 0 failed; 2 ignored; 0 measured; 1 filtered out; finished in 2.03s
~~~

宿主忽略的待删表一项已单跑。入口组略去跨进程删除，挂盘和网络盘两项按原标记忽略。部分未实现的查询和设置仍提示 0x33。
没在真 Windows 重跑。未量真实应用冲突频率。文件号不固定的盘仍等换名后登记。被写过的临时稿可能留在点开头的临时名上。
最后一次检查与改名、删除各是两次调用，仍挡不住这之间对单个名字的换件或写入。已有人打开但尚未写入，单看长度也看不出来。

## 沙盒外复测

在有 rt、两套 MinGW、timeout 和足够构建空间的独立 Mac 工作树根跑。入口组增加真父子删除，另对照两种位数的目录对换和链接卷。
对换卷测的是目录句柄，临时稿的时序仍由单测覆盖。小题三列为题、得、底。收尾失败时保留现场。

~~~bash
set -euo pipefail
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_TEST_NAMES_AT
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1
export KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1 SMALL_JOBS=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/empty097.XXXXXX")
export TMPDIR="$work" KEAINIE_HOME="$work/home" KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$KEAINIE_HOME" "$KEAINIE_BASE_TRASH_TEST" "$work/bin"
(
    cd base
    for arch in aarch64 x86_64; do
        target="$arch-apple-darwin"
        cargo test --offline --locked -j 3 --target "$target" -p base-host --lib -- \
            files::tests::empty_link:: files::moves:: files::nolinks:: files::tests::replace_retry:: \
            files::tests::a_late_writer files::tests::full_delete_table:: files::tests::link_flags_replace \
            files::tests::reading_an_existing_file files::tests::plain_drives_still_work \
            --skip what_a_dead_process_left_aside --test-threads=1
        for q in full_names_link link_record_exhaustion retry_after_freeing_one_of_512_names overwrite_record_exhaustion; do
            fresh=$(mktemp -d "$work/room.XXXXXX")
            KEAINIE_HOME="$fresh" cargo test --offline --locked -j 3 --target "$target" -p base-host --lib -- "$q" --ignored --test-threads=1
            rm -r "${fresh:?}"
        done
        cargo test --offline --locked -j 3 --target "$target" -p base-nt --lib -- file:: share:: --test-threads=1
        cargo test --offline --locked -j 3 --target "$target" -p base-host --test symlinks -- --test-threads=1
    done
    cargo build --offline --locked -j 3 --target x86_64-apple-darwin -p base-host --lib --bin keainie-base
)
bin="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
out=$(find "$bin/build" -name winemac.so -exec ls -t {} + | sed -n '1p')
test -n "$out"
cp "$bin/keainie-base" "$bin/libbase_host.dylib" "${out%/*}"/*.so "$work/bin/"
SMALL_COUNT=1 bash tools/nt-answers/small.sh "$work/bin/keainie-base" "$PWD/rt" "$work/answers" swap.c linkroot.c | tee "$work/count"
awk 'NF != 3 || $2 !~ /^[0-9]+$/ || $2 < $3 {bad=1} END {exit (bad || NR != 4)}' "$work/count"
rm -r "${work:?}"
~~~
