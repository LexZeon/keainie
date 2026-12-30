# 面板多选时先查已有盘符（B171）

> 以下是 70fc2c63 的原测记录。合入现树后的结果见第一批复测。

2026-12-28。[ADR 0350](../adr/0350-file-panels.md) 约定选文件给所在目录，选文件夹只给它本身。新盘符同一环境中的程序都能读写，下次启动还在。
[真 Windows 64 位](../../tools/nt-answers/windows/windows-2025.tsv)和 [32 位](../../tools/nt-answers/windows32/windows-2025.tsv)的
`NtQueryAttributesFile/other_case_sensitive` 都能查到另一种大小写的文件。Windows 名字能查到东西，还得核对查到的正是用户点的那一份。

## 在哪里取消

[宿主](../../base/crates/host/src/run.rs)把运行时的系统库挂到 C 盘的 windows/system32 上。直接从 Mac 选中这个目录底下原有的文件，
Windows 程序按盘符打开却会到运行时里去。[原面板](../adr/0350-file-panels.md)发现遮挡后会取消，但此时同批的外部目录已经配上盘符。

先在 [panel_sequence](../../base/crates/host/src/calls/panels.rs) 里用同样的方式把只读目录挂到 C 盘的 docs 下。
两边都有 a.txt。测试家原有 Y: 断链。第一批先选外部文件，再选被遮住的文件。第二批先选被遮住的目录，再选外部目录。
两次都收到状态 2 和空结果。改前 aarch64 两条断言的输出如下。第一条按被遮住的文件、目录、挂载里的文件、目录排列，第二条数 dosdevices 的项。

~~~text
  left: [true, true, true, true]
 right: [false, false, true, true]
  left: 3
 right: 1
~~~

多出来的 X: 和 W: 分别指向第一批文件所在的目录和第二批选中的目录。调用方在取结果前主动取消的那一题原来就过。

## 合到一处

- [准备盘符](../../base/crates/host/src/calls/file_drop/paths.rs)去掉拖入和面板的分支。反查出已有盘符后，用程序会拿到的名字顺查。遇到同名挂载遮挡，整批在创建第一个链接之前就停。
- 打开和选目录复用拖入的提交检查。建盘后再看每个名字能否到达原件。面板仍要求实际路径与传入路径相同，长度上限也在建盘前查。
- 另存为只拿父目录准备盘符。检查最终文件时保留只读挂载、断链、必须存在和允许新建的区别。测试也查了只读挂载能打开、不能覆盖，新名字回传后目录里仍是空的。

改后两次拒收只剩原来的 Y: 断链。正例改选挂载里面的 a.txt 和外部的 a.txt，宿主按选择顺序回传 `X:\a.txt` 和 `C:\docs\a.txt`。下一次同目录多选复用 X:，选目录给 W:，另存给 V:。
[序列题](../../base/tests/panels.mk)退出时清掉自己的临时目录。下面依次是 aarch64、x86_64 的宿主相关单测、单跑的面板序列、nt 剪贴板。

~~~text
test result: ok. 35 passed; 0 failed; 0 ignored; 0 measured; 752 filtered out; finished in 2.71s
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 786 filtered out; finished in 0.01s
test result: ok. 22 passed; 0 failed; 0 ignored; 0 measured; 1008 filtered out; finished in 0.01s
test result: ok. 36 passed; 0 failed; 0 ignored; 0 measured; 874 filtered out; finished in 2.68s
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 909 filtered out; finished in 0.01s
test result: ok. 22 passed; 0 failed; 0 ignored; 0 measured; 1008 filtered out; finished in 0.01s
~~~

## 正常选文件花多久

aarch64 未优化版，`panel_selection_cost` 用已有的 C 盘。每轮七组，每组 500 次，表内为单次中位微秒。旧版为本轮改实现前加同一测试，四轮顺次跑。

| 选择 | 旧 | 新 | 新 | 旧 |
|---|---:|---:|---:|---:|
| 打开两个文件 | 198.076 | 137.063 | 133.434 | 185.905 |
| 另存到已有文件 | 95.183 | 96.325 | 94.694 | 91.820 |

已有盘的两个文件不再无条件把两边路径各自展开后比较。另存多查一次父目录，两轮都比相邻旧版稍慢。
只量宿主核对结果，不含开面板、读写文档或新建盘符。

## 两种位数复测

[原有 C 题](../../tools/nt-answers/filepanels.c)用 GetOpenFileNameW。把同一份外部文件分别配上 C 盘被 system32 挂载挡住的文件和同目录的普通文件。
32、64 位各答下面两行，第一回只留 c:，第二回 y: 指向外部文件的目录。这个正例没有跨目录，传统多选要交一个目录和多个文件名。

~~~text
ok=0 error=0 index=1 file=0 ext=0
ok=1 error=0 index=1 file=4 ext=0 zero=3 zero=9 zero=15 zero=16
~~~

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。只验了同进程。
沙盒外在有配套 rt、MinGW、Rust 的 Mac 仓库根重跑，核对两个成功提示和传句柄报错是否消失。

~~~bash
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
export KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1
unset KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/panel-check.XXXXXX")
trap 'rm -r -- "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/managed" KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$KEAINIE_HOME" "$work/trash" "$work/home" "$work/docs" "$work/bin"
(cd base && cargo build --offline --locked -j 3 --target x86_64-apple-darwin -p base-host)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
out=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$out"
cp -c "$b/keainie-base" "$b/libbase_host.dylib" "${out%/*}"/*.so "$work/bin/"
ntdll="$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll"
touch "$work/docs/a.txt" "$work/docs/b.txt"
for arch in x86_64 i686; do
    export KEAINIE_BASE_HOME="$KEAINIE_HOME/$arch"
    c="$KEAINIE_BASE_HOME/drive_c"
    links="$KEAINIE_BASE_HOME/dosdevices"
    mkdir -p "$c/windows/system32" "$links"
    ln -s ../drive_c "$links/c:"
    touch "$c/windows/system32/a.txt"
    "$arch-w64-mingw32-gcc" -O1 -Wall -Werror -static tools/nt-answers/filepanels.c -o "$c/pick.exe" -lcomdlg32 -lshell32 -lole32 -luuid
    for second in "$c/windows/system32/a.txt" "$work/docs/b.txt"; do
        KEAINIE_BASE_PANEL_TEST=$(printf '%s\t%s' "$work/docs/a.txt" "$second")
        export KEAINIE_BASE_PANEL_TEST
        (cd "$c" && HOME="$work/home" "$work/bin/keainie-base" --ntdll-start "$ntdll" pick.exe wopen 512) >"$work/answer"
        cat "$work/answer"
        if [ "$second" = "$work/docs/b.txt" ]; then
            grep -q '^ok=1 error=0 ' "$work/answer"
            test "$(readlink "$links/y:")" = "$work/docs"
        else
            grep -q '^ok=0 error=0 ' "$work/answer"
            test "$(ls -A "$links")" = c:
        fi
    done
    echo "$arch 混选取消不建盘，正常多选建 Y 盘"
done
~~~

## 还差什么

按 [ADR 0350 的桌面步骤](../adr/0350-file-panels.md#等真-windows另在-mac-桌面试)另验真实面板能否做出这种跨目录混选、取消后焦点和云端文件。
这次只防准备时就能查到的遮挡。检查后并发换名、创建第二个链接时失败，仍可能留下前面的盘符。
已有共享不撤。按 ADR 0350，程序在 OnFileOk 中否决或传来的缓冲区不足时，也保留已确认的映射。
