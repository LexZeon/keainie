# 文件扩容前查可用空间（B200，2026-12-28）

[改文件尾](../../tools/nt-answers/q_eof.h)把一个 16 字节文件的末尾设到调用者可用空间再加 1 GiB。
[Server 2022](../../tools/nt-answers/windows/windows-2022.tsv)、[2025](../../tools/nt-answers/windows/windows-2025.tsv) 和
[32 位 2022](../../tools/nt-answers/windows32/windows-2022.tsv)、[2025](../../tools/nt-answers/windows32/windows-2025.tsv)
的文件尾、分配量 31 行和[查容量](../../tools/nt-answers/q_capacity.h) 17 行逐行相同。下行数字按十六进制。

~~~text
NtSetInformationFile/eof_beyond_free_space	C000007F io=A5A5A5A5 info=a5a5 eof=10 alloc_covers=1 at=10
~~~

[ADR 0243](../adr/0243-file-end-and-allocation.md) 定了第 20 类的参数、权限、映射检查和返回办法。
[ADR 0244](../adr/0244-shared-table-between-base-processes.md) 补到上面这条答案。旧实现只看 ftruncate 的结果。
APFS 可以留下空洞，更新器或数据库可能在扩容时得到成功，到写数据时才发现空间不足。

## 改动

- [宿主](../../base/crates/host/src/files.rs)用原文件描述符查 fstat 和 fstatfs，沿用 [ADR 0250](../adr/0250-volume-capacity.md) 的每簇字节数和调用者可用簇数。卷的总余量可能比调用者能用的多。
- 只在变长时查卷。新旧文件尾各按簇向上取整后相减，新增簇数大于可用簇数就返回 STATUS_DISK_FULL。先除后减，不把剩余簇数乘成字节。原句柄仍可重试。
- 按逻辑长度计算这次新增的簇。不会给已有空洞补分配，也不为后续写入预留空间。连续分次扩容或别的进程同时写仍可能在写入时遇到盘满。第 19 类、写数据、建映射时的增长没改。

## 复测

[入口题](../../base/crates/host/src/calls.rs)用 16 字节原文，另开一个句柄核对内容。只在测试构建中给本线程下一次查卷设上限，实际余量不改。
原文件占一簇，调用者只剩一簇，要求两簇再多一字节。aarch64 旧实现输出如下。

~~~text
  left: (Status(0), [0, 0])
 right: (Status(3221225599), [2779096485, 42405])
~~~

修后检验失败时原文、文件尾、位置、状态块都没动。再试刚好够的两簇，补出的字节为零。
有映射对象时能加长，不能截短。释放后试等长、缩短、簇内加长、清空和从空文件扩容。负值和 1 PiB 先拒绝。
临界条件依据分配单位和既有逻辑推导，真机原题只直接覆盖了明显超量。未模拟实际盘满、配额、并发占盘或分配方式不同的外接盘。

依次列 aarch64 宿主和 NT、x86_64 宿主和 NT 的输出。入口题另跑五轮，两架构共 10/10。宿主选文件测试，排除读取系统字体的 a_link_moved_into_fonts_stays_fenced。
NT 选文件、映射、共享、锁和目录。两组略过手工计时和须独占临时家的满表题。前两次单测漏设限卷开关，宿主默认查询了 / 和 /System/Volumes/Data 的卷属性。
上述成组测试均设置 KEAINIE_BASE_TEST_LOCAL_VOLUME=1。原有 the_real_place_of_a_path 还解析了 /tmp 的链接目标。

~~~text
test result: ok. 127 passed; 0 failed; 3 ignored; 0 measured; 956 filtered out; finished in 12.46s
test result: ok. 58 passed; 0 failed; 3 ignored; 0 measured; 1097 filtered out; finished in 0.39s
test result: ok. 127 passed; 0 failed; 3 ignored; 0 measured; 1067 filtered out; finished in 12.98s
test result: ok. 58 passed; 0 failed; 3 ignored; 0 measured; 1097 filtered out; finished in 0.61s
~~~

## 沙盒外复测

在有完整 rt、两套 MinGW 的独立 Mac 验收副本根目录跑。工作卷用 APFS，可用空间加 1 GiB 须在底座的 16 TiB 文件上限以内。
用正常卷探测运行容量测试，再用两种位数的 PE 各对照 48 行。题目请求修改文件尾，不向盘上写满数据。不要在快满的日常工作盘上制造盘满。

~~~bash
(
set -euo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_TEST_LOCAL_VOLUME KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/eof016.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export TMPDIR="$work/tmp" KEAINIE_HOME="$work/home"
mkdir "$TMPDIR" "$KEAINIE_HOME" "$work/bin"
(
cd base
for arch in aarch64 x86_64; do
    cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-host --lib -- eof_beyond_free_space --test-threads=1
    cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-host --test capacity -- --test-threads=1
done
cargo build --offline --locked -j 3 --target x86_64-apple-darwin -p base-host
)
bin=$CARGO_TARGET_DIR/x86_64-apple-darwin/debug
out=$(find "$bin/build" -name winemac.so -exec ls -t {} + | sed -n '1p')
test -n "$out"
cp "$bin/keainie-base" "$bin/libbase_host.dylib" "${out%/*}"/*.so "$work/bin/"
ntdll=$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll
for bits in i686 x86_64; do
    export KEAINIE_HOME="$work/$bits"
    drive=$KEAINIE_HOME/base/drive_c
    mkdir -p "$drive" "$KEAINIE_HOME/base/dosdevices"
    CC=$bits-w64-mingw32-gcc bash tools/nt-answers/answers.sh build "$drive/probe.exe"
    ref=windows
    if [ "$bits" = i686 ]; then ref=windows32; fi
    grep -E '^NtSetInformationFile/(eof_|alloc_)|^NtQueryVolumeInformationFile/cap' "tools/nt-answers/$ref/windows-2025.tsv" > "$work/ref"
    (
        cd "$drive"
        for group in Eof Capacity; do
            "$work/bin/keainie-base" --ntdll-start "$ntdll" "$drive/probe.exe" only "$group" </dev/null | tr -d '\r' > "$work/$group"
            grep -qx $'END\tok' "$work/$group"
        done
    )
    grep -h '^Nt' "$work/Eof" "$work/Capacity" > "$work/got"
    diff -u "$work/ref" "$work/got"
    echo "$bits 48 行相同"
    rm -rf "${work:?}/$bits"
done
)
~~~
