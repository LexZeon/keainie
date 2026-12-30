# 搬走仍在写的文件（B141⑮）

据 [Server 2025 的 save 答卷](../../tools/nt-answers/two-files/save.windows-2025.txt)，
`writing_7_MoveFileEx` 共享读写删时仍答 `5 wrote=1 doc=later new=new`。
同一文件的两个名字分别见 `that_open_name_covered` 和 `other_open_name_covered`。
[第 72 类硬链接覆盖](../../tools/nt-answers/windows/windows-2025.tsv)的 `link2_ex_open_target_replace` 答 C0000022。
本轮据这几条核对已实现的行为。组合次序另问真机，没改运行时代码、表格式或答卷。

## 把三道题接起来

[第 11 版的查找范围](open-bin.md)已经用造出的文件号验过跨桶和归还，也用真文件验过单名续写。
原来的搬名题只在普通项里做，另两题分别建文件、登记和试覆盖。
这次在[原位置](../../base/crates/host/src/files.rs)保留三个测试名，沿用旧报告的过滤命令。
[共用步骤](../../base/crates/host/src/files/tests/open_writer.rs)检查登记成功、改名和硬链接覆盖均失败、旧稿仍在、从原句柄写入、关闭后从原改名句柄重试。
重试后核对文件号、链接数和内容，源名消失。只在测试中让[填桶函数](../../base/crates/host/src/shared/opens.rs)返回已占的位置。

按 [ADR 0244](../adr/0244-shared-table-between-base-processes.md)，同一进程独立打开两次共享表。占位用不同文件号，读写用本卷真文件。

1. 另一槽先用完 960 个普通项，再填满目标桶的 256 项。为 doc 登记一个写句柄，给它加名 other，再经 doc 登记第二个写句柄。断言两项都在桶外。
2. 归还原桶全部占位。经 other 打开并检查这项确实回到原桶。把 doc 改名到另一目录，核对两份写句柄的凭据都跟过去，other 的凭据没跟。
3. 原路径放 next。两份写句柄轮流留到最后，分别试覆盖和续写。写完关掉后 other 仍开着，此时覆盖要成功。other 只剩一个名字，按路径和从搬动前的读句柄都能读到 later。新位置读到 new，原位置仍是 next。普通项也跑两种次序。

## 对照与复测

2026-12-28，起点 `e30e16836`。x86_64 基线编过，aarch64 原三题全过。只在跨桶题里，写句柄仍开着时人为提前撤掉最后一笔登记。
此时还有另一名在表里。aarch64 在第一次改名覆盖处报错，说明只看文件号或只看写入成功都会漏掉问题。对应片段如下，对照改动已经撤掉。

~~~text
assertion `left == right` failed: 硬链接 false
  left: Ok(())
 right: Err(Status(3221225506))
test result: FAILED. 2 passed; 1 failed; 0 ignored
~~~

原三题在 aarch64 上先跑了原版和初稿。这两回没设 `KEAINIE_BASE_TEST_LOCAL_VOLUME`，底座按默认路径打开 / 和 /System/Volumes/Data 查询卷能力。
之后都设为 1，按临时文件的描述符查询。单跑 512 条待删记录时第一次沿用了现有的家，前置检查报「只在新的临时家跑」，按[原题要求](full-delete.md)改用独立新家。

x86_64 首轮扩大到 182 项时，[旧题](share-close.md) `deleting_is_set_while_the_name_keeps_changing` 第 0x57a 回失败。
马上单跑三次，第一次输出如下，后两次和原组重跑都过。它在外面反复改名时设置和取消删除，每次 3000 对。
没有改这条路径，也没有降低检查次数。原因仍待查。

~~~text
轮次、设删除、取消删除：[(4a9, Err(Status(c0000034)), Ok(())), (516, Err(Status(c0000034)), Ok(())), (572, Err(Status(c0000034)), Ok(()))]
~~~

定稿两种架构各跑三题十轮，每轮两条测试线程，合计 60/60。另单线程跑宿主文件名、关闭、共享表、文件操作等 182 项，改名 50 项，NT 文件和共享 20 项。
另验独占家满表，两边各过一项。以下分别为 x86_64 和 aarch64 的宿主主组输出。五项忽略中四项为手动计时，一项为独占家。
没有跑全仓。略过另起进程清理、系统字体、外部路径、套接字及部分盘符和争用题。

~~~text
test result: ok. 182 passed; 0 failed; 5 ignored; 0 measured; 1065 filtered out; finished in 17.15s
test result: ok. 182 passed; 0 failed; 5 ignored; 0 measured; 954 filtered out; finished in 15.00s
~~~

## 沙盒外

[save.c](../../tools/nt-answers/two-files/save.c) 新加 `--moved`。与 `--many` 共用 1200 件和清理，子进程负责搬名和两次覆盖。
写入检查长度，等子进程检查退出，读回时保留错误号。新组有两行，early、named 分别留下建硬链接前后开的写句柄。
两种位数都只编过。实跑要看 [Windows 补问](questions-for-windows.md#self-c-023b141)，特别是 bak 仍开着时的 retry。
1200 件能进续表，不保证挤满同一桶。填满指定桶和归还由 Rust 题控制。没验强退、其他卷、混用旧版或整张续表也满。

在配套 rt、两套 MinGW 和 timeout 齐备的 Mac 验收副本根运行。先比原卷、再比大量打开时的四行，最后打印新题并比两种位数。
新题两边一致只能说明两种位数答得一样。

~~~bash
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1
export KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/writer.XXXXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work/tmp" KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$KEAINIE_HOME" "$TMPDIR" "$KEAINIE_BASE_TRASH_TEST"
(
    cd base
    for arch in x86_64 aarch64; do
        cargo test --locked --offline -j 3 --target "$arch-apple-darwin" -p base-host --lib -- \
            files::tests::a_late_writer files::tests::a_file_open_in_another files::tests::a_move_takes \
            shared::opens:: files::tests::deleting_is_set_while --test-threads=1
    done
    cargo build --locked --offline -j 3 --target x86_64-apple-darwin -p base-host
)
base="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug/keainie-base"
ntdll="$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll"
src=tools/nt-answers/two-files
tr -d '\r' < "$src/save.windows-2025.txt" > "$work/original"
head -4 "$work/original" > "$work/many"
for arch in x86_64 i686; do
    export KEAINIE_BASE_HOME="$work/$arch"
    dest="$KEAINIE_BASE_HOME/drive_c"
    mkdir -p "$dest" "$KEAINIE_BASE_HOME/dosdevices"
    ln -s ../drive_c "$KEAINIE_BASE_HOME/dosdevices/c:"
    "$arch-w64-mingw32-gcc" -std=c11 -O1 -static -municode -Wall -Wextra -Werror "$src/save.c" -o "$dest/save.exe"
    for mode in original many moved; do
        set --
        if [ "$mode" != original ]; then set -- "--$mode"; fi
        (cd "$dest" && timeout 55 "$base" --ntdll-start "$ntdll" save.exe "$@") > "$work/raw" ||
            { cat "$work/raw"; exit 1; }
        tr -d '\r' < "$work/raw" > "$work/$arch-$mode"
        if [ "$mode" = moved ]; then
            cat "$work/$arch-$mode"
            grep '^SV/moved_early' "$work/$arch-$mode" >/dev/null
            grep '^SV/moved_named' "$work/$arch-$mode" >/dev/null
        else
            diff -u "$work/$mode" "$work/$arch-$mode"
        fi
    done
done
diff -u "$work/x86_64-moved" "$work/i686-moved"
~~~
