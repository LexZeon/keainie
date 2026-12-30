# 写入和映射扩容碰在一起（B200）

据 [Server 2025](../../tools/nt-answers/windows/windows-2025.tsv) 和 [32 位原卷](../../tools/nt-answers/windows32/windows-2025.tsv)，
NtCreateSection/file_grows 能把 5 字节的文件扩到 9，file_smaller 建较小的映射时文件仍有 9 字节。
NtWriteFile/past_end_fills_zero、end_of_file、append_only 记录了写过文件尾和两种追加的内容。
[上次](section-length.md)协调了映射和改尾，普通写能插进扩容最后一次查长度和实际改尾之间。

## 两个名字，一份文件

[宿主回归](../../base/crates/host/src/files/tests/section_size.rs)经两个硬链接打开同一文件。
一边按映射的办法拿着长度锁，读到 5，准备改到 9。另一边开始写 16 字节，等它写完或等过 30 毫秒才落下那次改尾。
修前 aarch64 实测三题均只剩 9 字节。修后先扩到 9，再追加到 25，另两题从位置 20 写到 36，读回内容和指针都对。
另起一条写线程与真正的 grow 同时做，96 回，追加先完成的可到 21，后完成的可到 25。每回按最后 16 字节核对原文。

[新题](../../tools/nt-answers/mapwrite.c)在 Windows 程序里同时跑 WriteFile 和 CreateFileMappingW。每种写法 64 回。
下表是长度不合或尾部读回不符的次数。旧版是工作目录原有的 target-cx/bin，未核定它的提交。新版从本轮源码编。
前面的三条宿主回归用改代码前后的源码各测了一次。两组数字都只说明本机这次的调度。

| 写法 | 32 位旧 | 32 位新 | 64 位旧 | 64 位新 |
| --- | ---: | ---: | ---: | ---: |
| 当前位置 20 | 24 | 0 | 31 | 0 |
| 指定偏移 20 | 27 | 0 | 28 | 0 |
| 指定文件尾 | 10 | 0 | 14 | 0 |
| 只有追加权 | 13 | 0 | 11 | 0 |
| 合计 | 74 | 0 | 84 | 0 |

新版 32 位两种追加分别 43、39 回写到 21，21、25 回写到 25。64 位输出如下。
两种位数遇锁的结果和旧版相同。真机并发次序和锁的组合还要[补问](questions-for-windows.md#self-d-094b200)，没有把这些数写进标准答案。

~~~text
MapWrite/0	fixed=64 before=0 after=0 bad=0
MapWrite/1	fixed=64 before=0 after=0 bad=0
MapWrite/2	fixed=0 before=38 after=26 bad=0
MapWrite/3	fixed=0 before=40 after=24 bad=0
MapLock/0	error=33 bytes=0 end=9 retry=0 bytes=1 end=10
MapLock/1	error=33 bytes=0 end=9 retry=0 bytes=1 end=10
~~~

## 开销和复测

[ADR 0396](../adr/0396-map-write.md)沿用共享表的槽和原子字，改尾保留原来的字节锁。
在同机 aarch64 调试版跑 writing_cost，三版顺次跑，每种写法七轮，每轮 2000 次，表中是每次纳秒的中位数。
当前位置和追加连续向后写，定点写反复覆盖同一段。计时前清空文件，未计打开、关闭和落盘等待。
最终版较改前每次多 413～803 纳秒。未量真实应用和多进程同时写同一个桶的等待。

| 字节 | 写法 | 改前 | 每写取放 OFD 锁 | 共享字 |
| ---: | --- | ---: | ---: | ---: |
| 64 | 当前位置 | 3661 | 4986 | 4074 |
| 64 | 定点 | 2777 | 4300 | 3198 |
| 64 | 追加 | 4462 | 6148 | 5068 |
| 4096 | 当前位置 | 6025 | 7455 | 6715 |
| 4096 | 定点 | 2893 | 4207 | 3329 |
| 4096 | 追加 | 6956 | 8446 | 7759 |

- 根、底座格式和底座两架构 Clippy 禁警告过。每种架构宿主 24、NT 25 过，含写错恢复标志、区间锁、无槽和有槽的同表两次打开、重占槽和帮手标记。
- 临时给 probe.c 的 Eof 入口加 q_section_file 和 q_write。两种位数各比 121 行，建文件映射 15、改尾及分配量 31、写入 75。
  各 110 行相同。余下 11 行都是 NtWriteFile/console 开头，无头重定向下首行是 `C0000008 info=0 text=`。原有 bin 的同卷输出逐行一样。
  新题双编禁警告通过，原 probe.c 和它包含的题目有编译警告。沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。

## 沙盒外复测

在备好 rt、两套 MinGW 和 timeout 的独立 Mac 工作树根跑。下列命令另跑 Shm 对照真父子映射可见性。
并发题仍是同进程两线程，真跨进程同时扩容和追加、外接盘和旧版进程混用要另验。

~~~bash
set -euo pipefail
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1 KEAINIE_BASE_RT="$PWD/rt"
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/write094.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export TMPDIR="$work/tmp" KEAINIE_HOME="$work/home"
mkdir "$TMPDIR" "$KEAINIE_HOME" "$work/bin"
(
    cd base
    cargo test -j 3 --locked --target aarch64-apple-darwin -p base-host --lib writing_cost -- --ignored --nocapture
    cargo build -j 3 --locked --target x86_64-apple-darwin -p base-host --lib --bin keainie-base
)
bin="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
out=$(find "$bin/build" -name winemac.so -exec ls -t {} + | sed -n '1p')
test -n "$out"
cp "$bin/keainie-base" "$bin/libbase_host.dylib" "${out%/*}"/*.so "$work/bin/"
sed 's/if (!wcscmp(only, L"Eof")) q_eof();/if (!wcscmp(only, L"Eof")) { q_section_file(); q_write(); DeleteFileW(test_file()); q_eof(); }/' tools/nt-answers/probe.c > "$work/probe.c"
ntdll="$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll"
drive="$KEAINIE_HOME/base/drive_c"
mkdir -p "$drive" "$KEAINIE_HOME/base/dosdevices"
for bits in i686 x86_64; do
    ref=windows
    if [ "$bits" = i686 ]; then ref=windows32; fi
    "$bits-w64-mingw32-gcc" -O1 -std=c11 -static -Wall -Wextra -Werror tools/nt-answers/mapwrite.c -o "$drive/mapwrite-$bits.exe"
    "$bits-w64-mingw32-gcc" -O2 -Wall -Wextra -Wno-cast-function-type -Itools/nt-answers "$work/probe.c" -o "$drive/probe-$bits.exe"
    (
        cd "$drive"
        timeout --foreground 45 "$work/bin/keainie-base" --ntdll-start "$ntdll" "$drive/mapwrite-$bits.exe" </dev/null | tr -d '\r' | tee "$work/result"
        for group in Eof Shm; do
            timeout --foreground 45 "$work/bin/keainie-base" --ntdll-start "$ntdll" "$drive/probe-$bits.exe" only "$group" </dev/null | tr -d '\r' > "$work/$group"
            grep -qx $'END\tok' "$work/$group"
        done
    )
    test "$(grep -c '^MapWrite/.*bad=0$' "$work/result")" -eq 4
    test "$(grep -c '^MapLock/' "$work/result")" -eq 2
    pattern='^(NtWriteFile/|NtCreateSection/file_|NtSetInformationFile/(eof_|alloc_)|Nt.*/shm_)'
    grep -E "$pattern" "tools/nt-answers/$ref/windows-2025.tsv" | LC_ALL=C sort > "$work/ref"
    grep -hE "$pattern" "$work/Eof" "$work/Shm" | LC_ALL=C sort > "$work/got"
    diff -u "$work/ref" "$work/got" || echo "$bits 另查控制台差别"
    grep -v '^NtWriteFile/console' "$work/ref" > "$work/want-file"
    grep -v '^NtWriteFile/console' "$work/got" > "$work/got-file"
    diff -u "$work/want-file" "$work/got-file"
    test "$(wc -l < "$work/got-file")" -eq 119
done
~~~
