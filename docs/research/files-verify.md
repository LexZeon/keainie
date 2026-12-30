# 一万个小文件，逐件读回和映射（B173）

2026-12-28，基线 5612e7708。依据 [Server 2025 原卷](../../tools/nt-answers/windows/windows-2025.tsv) 的 NtWriteFile/five、NtReadFile/three、NtReadFile/short_at_end，微软 ReadFile、MapViewOfFile 和 Apple read(2)、mmap(2)。
写多少要能读回多少。真机在剩两个字节时要五个，答 `info=2 position=8 buf=gh####`，只改了头两个字节。

[建写关](create-small.md)和[开读关](share-close.md)只看成功和长度。同一长度的文件内容相同，读到另一个文件也看不出来。
[替换后读回](replace-check.md)查的是 ReplaceFile 的新稿，原件早已换走。临时把原基准缩成 64 件、四线程，在每遍读前把 w0/f00000.bin 的末字节改成 be。
Mac 原生和底座 NT 的 `4 read` 都答 END、退出 0。这里改坏的是测试数据，没有复现底座写错文件。

## 核对哪些字节

[共用流程](../../tools/base-bench/files-work.h)另加 `verify`，沿用原来的分目录、建写关和重新开读关五遍，最后每件再只读映射一次。每个阶段等所有线程结束再往下走。
每四字节里，高 16 位是线程号乘每线程件数加本线程内编号，低 16 位是文件内字节偏移。每线程从 1 到 8 KiB 轮换，编号从 0 到 9999。
每次读和映射前把缓冲区逐字节填成预期值的反码。普通读多要一个字节，核对实际长度。两种读法都逐字节比，末尾紧接的 a5 也要没动。
核对组不输出计时，清完自己建的目录才报件数。原来的计时组不做这些比对，准备文件和计算大小改用共用函数。没有改底座。

在 Mac 原生临时副本上每次只改一处，正常 64 件有 END，下面十次都退出 1、没有 END，工作目录都清空了。

| 改动 | 第一个报错位置（从 0 起） |
|---|---|
| 末字节写 be | 1023 |
| 第 0 件读成同长的第 8 件、读成第 1 线程的第 0 件 | 两次都是 2 |
| 文件少一个字节、多一个字节 | 两次都在读的长度检查停下 |
| 留一个字节没交付、越过末尾多改一字节、只改第五遍 | 422、1024、123 |
| 映射后改掉末字节、把第一个 4 KiB 重复一遍 | 1023、4097 |

~~~text
read files-wbtf5q/w0/f00000.bin 偏移 1023 应为 00，读到 be
map files-Oqe4R4/w0/f00007.bin 偏移 4097 应为 10，读到 00
~~~

## 原数和范围

C 用 -O2、-Wall、-Wextra、-Werror。Mac 原生用 clang，直接 NT 用 clang -arch x86_64 加 FILES_NT，按 [files-link.py](../../tools/base-bench/files-link.py) 链接这次编的调试版 base-host，经 Calls::by_number。
两边各跑三次，分开指定线程数，每次新建一万件。两边均逐行对上以下输出，六次都退出 0。

~~~text
1	verify	10000
END
4	verify	10000
END
8	verify	10000
END
~~~

另跑四线程原来的 read、query、small。逐行核对线程、项目、队列深度、无缓冲标记和件数，再查 END。
Mac 分别为 7、9、15 项，直接 NT 分别为 7、8、13 项（没有 FindFirstFileEx 和 ReplaceFile）。未跑大文件或比较耗时。
Windows 版两种位数都编过，配本目录 rt，64 位四线程答 `4\tverify\t10000\r\nEND\r\n`、退出 0。
另报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，在此停下。32 位和 64 位另两档未跑。
只测本机同卷、同进程分目录。没有验证多个进程同时替换、同一文件的竞争、断电后落盘、外接盘和真 Windows 上运行本组。

## 沙盒外复测

在有 rt、两套 MinGW、Python 3 和 timeout 的 Mac 验收副本根运行。每种位数各用一个空家。核对两行输出和退出码，还要看标准错误里有没有上面的提示。

~~~bash
set -euo pipefail
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
unset KEAINIE_BASE_BATCH KEAINIE_BASE_HOME
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/verify.XXXXXXXX")
trap 'rm -r -- "${work:?}"' EXIT
export TMPDIR="$work/tmp" KEAINIE_HOME="$work/home"
mkdir "$TMPDIR" "$KEAINIE_HOME" "$work/bin"
cargo build --manifest-path base/Cargo.toml --offline --locked -j 3 -p base-host --target x86_64-apple-darwin \
    --message-format=json-render-diagnostics > "$work/build"
out=$(python3 -I -c 'import json, sys
p, = (m["out_dir"] for m in map(json.loads, sys.stdin)
      if m["reason"] == "build-script-executed" and "#base-host@" in m["package_id"])
print(p)' < "$work/build")
bin="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
cp "$bin/keainie-base" "$bin/libbase_host.dylib" "$out"/*.so "$work/bin/"
ntdll="$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll"
for bits in x86_64 i686; do
    export KEAINIE_HOME="$work/$bits"
    export KEAINIE_BASE_HOME="$KEAINIE_HOME/base"
    disk="$KEAINIE_BASE_HOME/drive_c"
    mkdir -p "$disk" "$KEAINIE_BASE_HOME/dosdevices"
    ln -s ../drive_c "$KEAINIE_BASE_HOME/dosdevices/c:"
    "$bits-w64-mingw32-gcc" -static -O2 -Wall -Wextra -Werror tools/base-bench/files.c -lntdll -o "$disk/files.exe"
    for n in 1 4 8; do
        echo "$bits $n"
        (cd "$disk" && HOME="$KEAINIE_HOME" timeout 50 "$work/bin/keainie-base" --ntdll-start "$ntdll" files.exe "$n" verify </dev/null) |
            tr -d '\r' | tee "$work/answer"
        printf '%s\tverify\t10000\nEND\n' "$n" | diff - "$work/answer"
    done
    rm -r -- "${KEAINIE_HOME:?}"
done
~~~
