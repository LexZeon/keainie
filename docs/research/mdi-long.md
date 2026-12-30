# 多文档窗口客户区的第一个 LONG（B139⑫）

微软《SetWindowLongW》《SetWindowLongPtrW》说明，写窗口多出来的字节时返回旧值。旧值是 0 时，
要先清错误码，调用后才能分清成功和失败。自带控件哪些字节让程序用，按 [ctlbytes.c](../../tools/nt-answers/ctlbytes.c)
在 Windows Server 2025 的 [64 位](../../tools/nt-answers/ctlbytes/windows-2025.tsv)和
[32 位](../../tools/nt-answers/ctlbytes32/windows-2025.tsv)答卷看。

题里 MDIClient 类的 cbWndExtra 都是 16。先读位置 0，再把读到的值写回去，按调用前后分别清过的错误码记结果。
读到的值和写回时的返回值都是 0。下面只列位置 0，其他位置原题只读，没有试写。

| 调用 | 64 位程序 | 32 位程序 |
| --- | --- | --- |
| SetWindowWord | 成功 | 成功 |
| SetWindowLongW | 成功 | 1413 |
| SetWindowLongPtrW | 1413 | 1413 |

32 位程序的 LONG_PTR 和 LONG 都是四个字节。底座在 64 位宿主上也运行 32 位程序，
所以[窗口表](../../base/crates/nt/src/window.rs)在检查位置 0 的四字节写入时，用 [wow::is_on](../../base/crates/nt/src/wow.rs) 看当前进程。
只放开 MDI 客户区这一处。起点和长度仍先过 [long::field](../../base/crates/nt/src/long.rs) 检查，
[宿主](../../base/crates/host/src/calls.rs)仍把控件内部信息单独存在 mdi_client，程序写的是 extra。

## 先测后改

新增单测给底座的 extra 填 16 个 0x55，给 mdi_client 另放一个标记。改前写四字节拿不到旧值。

~~~text
test window::tests::mdi_client_long_is_separate_from_the_controls_info ... FAILED
  left: None
 right: Some(1431655765)
~~~

改后拿到 0x55555555。再读八字节，只有低四字节变了。单测还核对其余十二字节和控件标记没变，写八字节仍被拒。
这里的非零标记只检查底座内存隔离，真机原题写回的是原值。

## 单屏无头实测

起点 820b16322。用 x86_64 发布版，先跑 64 位再跑 32 位，改前后用同一份 C 题和本轮新建的测试家。
为省下铺开 .NET 工具的空间，在 target-cx 里用本线 rt 的 ntdll 副本和指向同一份 rt 的链接搭了临时运行时，
带两种位数的 DLL、字体、NLS、ICU、winmd 和 wine.inf，不带 Mono、Gecko。逐行比整卷，保留空格和顺序。

~~~text
i686 lines 93 correct 87 -> 87 MDI 5
x86_64 lines 93 correct 86 -> 87 MDI 5
~~~

64 位只改了 MDIClient_long 的第一格，从 `0:rokw1413` 到 `0:rokwok`。32 位的 93 行改前后逐字相同。
两种位数各五条 MDI 全对，最后一行都是 `font 0 text 5 count 5 gone 1`。各剩 ComboList、ComboLBox 的 ptr、long、word 六行。
这两种列表何时能读写仍不清楚，没动。只提高 [small.txt](../../tools/nt-answers/small.txt) 的 64 位下限，两个 known 去掉旧说明。

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。
只验了同进程，未验跨进程、实屏和实际软件。

## 在完整运行时复测

在有两套 MinGW、timeout、rt 和空 target-cx 的 Mac 测试树根运行。按位数依次跑，逐字比对五条 MDI 记录。
整卷仍有六条组合框的已知差异。下面只把 MDI 组当成必须逐字相同的部分。

~~~bash
set -euo pipefail
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_STAGE
mkdir -p "$CARGO_TARGET_DIR"
d=$(mktemp -d "$CARGO_TARGET_DIR/mdi.XXXXXX")
export TMPDIR="$d" KEAINIE_HOME="$d/home"
mkdir "$KEAINIE_HOME" "$d/bin"
trap 'rm -rf -- "${d:?}"' EXIT
(cd base && cargo build --offline --locked -j 3 --release --target x86_64-apple-darwin -p base-host --lib --bin keainie-base)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/release"
out=$(find "$b/build" -name winemac.so -print | head -1)
test -n "$out"
cp "$b/keainie-base" "$b/libbase_host.dylib" "${out%/*}"/*.so "$d/bin/"
for a in x86_64 i686; do
    test "$a" = x86_64 && want=ctlbytes || want=ctlbytes32
    "$a-w64-mingw32-gcc" -O1 -static tools/nt-answers/ctlbytes.c -o "$d/$a.exe" -lgdi32 -luser32
    (cd "$KEAINIE_HOME" && HOME="$d" timeout --foreground 35 "$d/bin/keainie-base" --ntdll-start \
        "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$d/$a.exe") | tr -d '\r' > "$d/$a.txt"
    grep '^CtlBytes/MDIClient_' "tools/nt-answers/$want/windows-2025.tsv" > "$d/want"
    grep '^CtlBytes/MDIClient_' "$d/$a.txt" | diff -u "$d/want" -
    echo "$a MDI 五行对上"
done
~~~
