# 小映射不能截掉大文件的尾部（B200）

据 [q_section.h](../../tools/nt-answers/q_section.h)、[q_eof.h](../../tools/nt-answers/q_eof.h) 和
[Server 2025 原卷](../../tools/nt-answers/windows/windows-2025.tsv)，文件只有 5 字节时建 9 字节的可写映射会把文件加长。
接着只映射 2 字节仍能在文件里读到 9 字节。改尾和改分配量要截短时，只有映射对象、已经没有视图也不行。
这次接着[查余量](eof-space.md)往下看映射期间的长度变化。

~~~text
NtCreateSection/file_grows	00000000 file=abcde....
NtCreateSection/file_smaller	00000000 seen=101 file=abcde....
NtSetInformationFile/eof_section_no_view_shrink	C0000243 io=A5A5A5A5 info=a5a5 eof=2000 alloc_covers=1 at=10
~~~

## 两次扩容的先后

[建映射](../../base/crates/nt/src/section.rs)先问大小，发现不够才让宿主加长。[原来的宿主](../../base/crates/host/src/pages.rs)直接调用 ftruncate。
另一把句柄在中间扩过容时，后到的小请求反而会截短文件。数据丢了，已有视图再碰被截掉的页还有崩溃风险。
[回归](../../base/crates/host/src/files/tests/section_size.rs)用两个硬链接打开同一文件，等两头都读过旧长度再按固定次序执行。
只查文件和尾字节，不访问已截掉的页。修前 aarch64 实测如下。

| 先做的事 | 后到的请求 | 修前字节 | 修后字节 |
| --- | --- | ---: | ---: |
| 建 65536 字节的映射，末尾写入 tail | 原先只见 5 字节，要扩到 16384 | 16384 | 65536，tail 在 |
| 按句柄把文件加长到 65536 | 原先只见 5 字节，要扩到 9 | 9 | 65536，随后可扩到 131072 |

[ADR 0377](../adr/0377-section-length.md) 规定登记映射和改变文件大小时怎样排队。
[第 19、20 类](../../base/crates/host/src/files.rs)原先查完占用到实际截短有空当。现在取到锁再看当前长度、占用和可用空间，直到操作完成。
申请分配量时如果文件已经更短，保留文件尾。映射扩容只补不足，不动文件指针。匿名共享内存不走文件锁。
没有让普通写入和追加也排队，没解决这两种写入与扩容同时发生、盘满、外部程序改尾、旧进程和共享表耗尽的问题。

## 复测和开销

- aarch64 修前 `test result: FAILED. 0 passed; 2 failed`。修后两个架构各过宿主 22、NT 71。宿主含 64 轮双线程登记对截短、
  同表两次打开查占用及锁的范围、最后释放后再截、分配量和余量。没测真实跨进程。
- 双位数各跑一次原卷 only Eof，31 行逐字对上。新题以 -Werror 双编，24 行两份相同。旧整卷编译有未调用题目的初始化等警告。
  原卷没有按名字覆盖的答案。[补题](questions-for-windows.md#self-d-093b200)只剩视图时按句柄截短答 1224，释放后成功；
  按另一个硬链接名 CREATE_ALWAYS 却能把文件清空。当时等真机；后来问到，真 Windows 拒绝，底座已照做（mapresize 24 行全对）。

~~~text
i686 文件尾和分配量 31 行相同，补题 24 行
x86_64 文件尾和分配量 31 行相同，补题 24 行
MapSize/3_0	held=65536 win=1224 nt=55555555 io=55555555 info=55555555 after=65536 retry=0 end=0
MapSize/3_4	held=65536 win=0 nt=55555555 io=55555555 info=55555555 after=0 retry=0 end=0
~~~

[计时题](../../base/crates/host/src/files/tests/section_size.rs)在同机 aarch64 调试构建上各跑七轮，每轮分别建放映射源 2000 次、在 4096 和 8192 字节间改尾 2000 次。
每次纳秒的中位数，建放从 2952 到 4036，改尾从 7778 到 9516。先测旧版再测新版，首轮修后为 4023、11094。
修前和首轮修后沿用了宿主的系统卷属性缓存，定稿单测设 KEAINIE_BASE_TEST_LOCAL_VOLUME=1。卷识别在打开测试文件时做，计时从打开后开始。
每次取放字节锁都要进内核。保留这笔开销，避免改尾时占住全局共享表锁。没量应用启动或高并发时的开销。

## 沙盒外复测

在有 rt、timeout 和两套 MinGW 的独立 APFS 工作树根跑。沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。
外验多跑 Shm 和 Xproc，核对双进程读写、子进程持有和释放映射时截短的结果。Xproc 只结束题目自己启动的子进程。
这些题不覆盖两个真实进程同时扩容的所有次序。真机另见[补题命令](questions-for-windows.md#self-d-093b200)。

~~~bash
set -euo pipefail
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_TEST_LOCAL_VOLUME=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/map093.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export TMPDIR="$work/tmp" KEAINIE_HOME="$work/home"
mkdir "$TMPDIR" "$KEAINIE_HOME" "$work/bin"
(cd base && cargo build --offline --locked -j 3 --target x86_64-apple-darwin -p base-host)
bin=$CARGO_TARGET_DIR/x86_64-apple-darwin/debug
out=$(find "$bin/build" -name winemac.so -exec ls -t {} + | sed -n '1p')
test -n "$out"
cp "$bin/keainie-base" "$bin/libbase_host.dylib" "${out%/*}"/*.so "$work/bin/"
ntdll=$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll
for bits in i686 x86_64; do
    export KEAINIE_HOME="$work/$bits"
    drive=$KEAINIE_HOME/base/drive_c
    mkdir -p "$drive" "$KEAINIE_HOME/base/dosdevices"
    "$bits-w64-mingw32-gcc" -O1 -std=c11 -static -Wall -Wextra -Werror tools/nt-answers/mapresize.c -lntdll -o "$drive/mapresize.exe"
    CC=$bits-w64-mingw32-gcc bash tools/nt-answers/answers.sh build "$drive/probe.exe"
    ref=windows
    if [ "$bits" = i686 ]; then ref=windows32; fi
    grep -E '^NtSetInformationFile/(eof_|alloc_)' "tools/nt-answers/$ref/windows-2025.tsv" > "$work/ref"
    (
        cd "$drive"
        timeout --foreground 45 "$work/bin/keainie-base" --ntdll-start "$ntdll" "$drive/probe.exe" only Eof </dev/null | tr -d '\r' > "$work/Eof"
        grep -qx $'END\tok' "$work/Eof"
        for group in Shm Xproc; do
            timeout --foreground 55 "$work/bin/keainie-base" --ntdll-start "$ntdll" "$drive/probe.exe" only "$group" </dev/null | tr -d '\r' > "$work/$group"
            grep -qx $'END\tok' "$work/$group"
        done
        timeout --foreground 45 "$work/bin/keainie-base" --ntdll-start "$ntdll" "$drive/mapresize.exe" overwrite </dev/null | tr -d '\r' > "$work/$bits.txt"
    )
    grep '^NtSetInformationFile/' "$work/Eof" > "$work/got"
    diff -u "$work/ref" "$work/got"
    test "$(wc -l < "$work/got")" -eq 31
    test "$(grep -c '^MapSize/' "$work/$bits.txt")" -eq 24
    grep -E '^Nt.*/(shm_|killed_child_section)' "tools/nt-answers/$ref/windows-2025.tsv" > "$work/cross-ref"
    grep -hE '^Nt.*/(shm_|killed_child_section)' "$work/Shm" "$work/Xproc" > "$work/cross"
    diff -u "$work/cross-ref" "$work/cross"
    echo "$bits 文件尾和分配量 31 行相同，补题 24 行"
    rm -rf "${work:?}/$bits"
done
diff -u "$work/i686.txt" "$work/x86_64.txt"
cat "$work/x86_64.txt"
~~~
