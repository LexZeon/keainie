# 文件映射和共享方式记不下时保留原件（B200）

据 [q_eof.h](../../tools/nt-answers/q_eof.h)、[q_share.h](../../tools/nt-answers/q_share.h) 和
[64 位](../../tools/nt-answers/windows/windows-2025.tsv)、[32 位](../../tools/nt-answers/windows32/windows-2025.tsv) 的 Server 2025 答卷，
映射还在就不能截短，只许读的打开也能挡住清空原文件。两种位数的底座本次都答出以下三行。

~~~text
NtSetInformationFile/eof_section_no_view_shrink	C0000243 io=A5A5A5A5 info=a5a5 eof=2000 alloc_covers=1 at=10
NtSetInformationFile/alloc_mapped_shrink	C0000243 io=A5A5A5A5 info=a5a5 eof=2000 alloc_covers=1 at=10
NtCreateFile/share_read_then_overwrite	C0000043 text=0123456789abcdef
~~~

## 复现

[上次](map-write.md)让扩容和写入按文件号排队。即使排好队，另一进程在共享表上查不到映射仍能截掉文件尾。
这里用一张表的多次打开模拟不同的进程。每个散列起点挑一个文件号，按正式入口填满 16384 项。
没有开一万多个文件，也没有访问已被截掉的页。以下是 aarch64 调试版的修前断言。

~~~text
section_record_exhaustion    left: (None, false)
overwrite_record_exhaustion  left: (None, [])
no_partial_reader            left: (true, [true, true, false])
reclaim_without_waiting_for_slot_reuse   assertion failed: c.record_add(extra, Kind::Section)
~~~

第一行表示没有错误，另一份打开看不到这次映射。第二行覆盖打开成功，原来 8 字节的 original 变成空文件。
第三行是要读、只许别人读，剩两个空位时漏掉了禁止删除。第四行是持有者退出后其他人仍不能添新项。
改成登记失败就报错以后，又测出替换链接还有一次迟到的拒绝，`assertion failed: path.is_symlink()`。
原链接能登记，改名后新文件才发现没位置。现在固定文件号的盘改名前就给新文件登记。

## 改完的结果

[ADR 0397](../adr/0397-record-room.md) 说明复用、回收和失败时的次序。表满答 C000009A 是底座资源不足的处理，沿用微软 NTSTATUS Values 和[待删表满](full-delete.md)的办法。
[三项实文件回归](../../base/crates/host/src/files/tests/section_size.rs)各用一个空家，另有[三项共享表回归](../../base/crates/host/src/shared/record_room.rs)。

| 条件 | 两种架构的结果 |
| --- | --- |
| 满表建映射 | 不交出映射，本地无残余计数。腾出一项后两个硬链接各建一份，关掉一份仍挡截短，最后关了才能截到 0 |
| 独占写需要四项 | 只剩 0、1、2、3 项时每次都保留 original，没有留下写占用。腾出第四项才清空 |
| 清空链接本身 | 剩一项时原链接在，旁边没有临时文件。剩两项时换成普通文件，目标原文仍在 |
| 读者需要三项 | 剩两项时三位全无。腾出一项重试后挡住写，关了才放行 |
| 已有读，另一边在写 | 加写和删时少一项，只撤这次新加的写。原读和另一边的写都还在 |
| 原持有者离开 | 活着的另一份还持有其中一项，保留它。第三份能加一项，不等下一次进程重占槽 |

根和底座格式及双架构 Clippy 禁警告通过。每架构宿主普通单测 57 项、单独填满表 3 项、NT 22 项、images 1 项、symlinks 58 项通过。
symlinks 仍有 0x33 用法未实现提示。计时以外未跑单独填满待删表、跨进程、挂盘和改名压测。没有跑全仓。
原卷在临时副本中删去 q_share.h 的 xproc_one 一行，跑 only Share、only Eof，按题名选 45、31 行排序后 diff。
i686、x86_64 各 76 行一致。旧探针编译有警告。沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。

同机 aarch64 调试版 share_lookup_cost 各跑一轮，单位为每次纳秒。新开和拒绝各两万次，再开各二十万次。
只量共享表，不含文件读写。各项有增加，单轮无法分清调度影响，未测真实负载和满表时的等待时间。

| 操作 | 改前 | 改后 |
| --- | ---: | ---: |
| 新开再关，1 位 | 1834.79 | 2002.10 |
| 新开再关，3 位 | 4689.39 | 4873.25 |
| 再开，1 位 | 95.88 | 99.51 |
| 再开，3 位 | 205.24 | 216.81 |
| 拒绝 | 2472.54 | 2503.77 |
| 两边都有读者，再开 | 205.29 | 212.78 |

## 沙盒外复测

独立工作树根下备好 rt、两套 MinGW 和 timeout。下面保留 Share 的子进程题，另跑 Shm，合计每种位数应有 86 行。
满表仍用同表多开。实际进程在满表期间退出、旧进程混用、文件号不固定的盘、表锁失败和盘满要另验。

~~~bash
set -euo pipefail
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1 KEAINIE_BASE_RT="$PWD/rt"
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/records095.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home" KEAINIE_BASE_TRASH_TEST="$work/trash"
export KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1
mkdir "$KEAINIE_HOME" "$KEAINIE_BASE_TRASH_TEST" "$work/bin"
(
    cd base
    for arch in aarch64 x86_64; do
        target="$arch-apple-darwin"
        cargo test --offline -j 3 --target "$target" -p base-host --lib -- shared::record_room:: shared::tests::share_ files::tests::section_size:: --test-threads=1
        for q in section overwrite link; do
            fresh=$(mktemp -d "$work/test.XXXXXX")
            KEAINIE_HOME="$fresh" cargo test --offline -j 3 --target "$target" -p base-host --lib -- "${q}_record_exhaustion" --ignored --test-threads=1
            rm -r "${fresh:?}"
        done
    done
    cargo build --offline -j 3 --target x86_64-apple-darwin -p base-host --lib --bin keainie-base
)
bin="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
out=$(find "$bin/build" -name winemac.so -exec ls -t {} + | sed -n '1p')
test -n "$out"
cp "$bin/keainie-base" "$bin/libbase_host.dylib" "${out%/*}"/*.so "$work/bin/"
ntdll="$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll"
for bits in i686 x86_64; do
    ref=windows
    if [ "$bits" = i686 ]; then ref=windows32; fi
    export KEAINIE_HOME="$work/home-$bits"
    drive="$KEAINIE_HOME/base/drive_c"
    mkdir -p "$drive" "$KEAINIE_HOME/base/dosdevices"
    "$bits-w64-mingw32-gcc" -O2 -Wall -Wextra -Wno-cast-function-type tools/nt-answers/probe.c -o "$drive/probe.exe"
    (
        cd "$drive"
        for group in Eof Share Shm; do
            timeout --foreground 45 "$work/bin/keainie-base" --ntdll-start "$ntdll" "$drive/probe.exe" only "$group" </dev/null | tr -d '\r' > "$work/$group"
            grep -qx $'END\tok' "$work/$group"
        done
    )
    pattern='^(Nt(CreateFile|OpenFile|QueryAttributesFile|SetInformationFile)/(share_|while_share_none|eof_|alloc_)|Nt.*/shm_|NtCreateFile/other_process_share_read)'
    grep -E "$pattern" "tools/nt-answers/$ref/windows-2025.tsv" | LC_ALL=C sort > "$work/ref"
    grep -hE "$pattern" "$work/Eof" "$work/Share" "$work/Shm" | LC_ALL=C sort > "$work/got"
    diff -u "$work/ref" "$work/got"
    test "$(wc -l < "$work/got")" -eq 86
    rm -r "${KEAINIE_HOME:?}"
done
~~~
