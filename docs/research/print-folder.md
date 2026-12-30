# B174 打印和拖出文件时，原位置换了文件夹

> 这里记录的是原分支的实测。本次合入和复测见第 1 批夜报。

2026-12-28，复查 5f013922、b25b9cb6 之后的[隐藏稿清单](b174.md#落盘清单)。
目标清单里的编辑器、阅读器和办公软件都可能把打印结果存成文件。这轮测的是底座交付文件的公共路径，没有开这些软件。

## 选定位置到交付之间

微软 DOC_INFO_1 的 pOutputFile 和 EndDocPrinter 把给文件名、结束作业分成两步。
[ADR 0334](../adr/0334-base-print.md) 要求取消不提交，指定文件写不成也不改投队列。
Apple NSFilePromiseProviderDelegate 给[拖出虚拟文件](drop.md#从-windows-拖出)的委托指定目的 URL。
两边都先写同目录的隐藏稿，完整写完、同步以后才改名。移走目录时拒绝交付是底座的保护措施，没给 Windows 增添错误码约定。

Apple openat(2)、fstat(2)、renameatx_np(2)、unlinkat(2) 可以在已打开的目录里操作。
原来记了旧文件和解开链接后的路径。选中空位置时没有旧文件可核，换个同名的空目录仍能交付。
写到一半挪走目录，按旧路径清理又找不到半份稿。和[一般改名](rename-parent.md)不同，打印从选址到写第一字节之间也要记得目录。

[Output](../../base/crates/host/src/files/output.rs) 现在从选址起多留一个目录描述符，交付、失败、取消或关掉未完作业时放开。
第一次可以通过桌面链接选址。对解开的真位置，在选址、建稿前和交付时核对设备号与文件号。
建稿权限仍为 0600，创建、打开旧稿、核对目录项、改名、收稿只相对原目录。新文件沿用 RENAME_EXCL，覆盖沿用共享、待删和旧文件状态检查。
写文件回调不拿作业表或文件表的锁。没改凭据格式。

## 复现

在临时目录里指定换名时机，不靠延时。初版两项直接测交付和拖出，改前 x86_64 输出节选如下。

```text
test print::tests::print_folder_moved_during_promise ... FAILED
test print::tests::print_folder_replaced_before_end ... FAILED
  left: (1, 1)
 right: (1, 0)
  left: Some([112, 114, 105, 118, 97, 116, 101])
 right: None
test result: FAILED. 0 passed; 2 failed; 0 ignored; 0 measured; 886 filtered out; finished in 0.01s
```

打印的字节是 private，落到了新目录。拖出时两边各有一份，新目录是同名的 other，搬走的目录里留了 partial。
[最终测试](../../base/crates/host/src/print.rs)把第一项扩到虚拟选址、开始、写、结束、关句柄，再补覆盖旧稿。

| 插入的操作 | 核对 |
|---|---|
| 开始打印后移走目录，原处新建空目录 | 结束失败，两个目录都空 |
| 写稿后移走目录，原处改成指向原目录的链接 | 失败，旧文件仍是 old，没有临时稿 |
| 拖出写到一半移走目录，新目录放同名隐藏文件 | 写完和中断各一次。都报失败，原目录空，新目录只剩 other，临时稿没给组和其他人权限 |

## 两种架构和两种位数

底座的 x86_64 和 aarch64 全目标 Clippy 禁警告通过。打印、拖出、nolinks 及两项凭据测试各过 28，忽略的内存测试另跑也通过。
以下为 x86_64 节选。

```text
test print::tests::print_folder_linked_during_replace ... ok
test print::tests::print_folder_moved_during_promise ... ok
test print::tests::print_folder_replaced_before_end ... ok
test result: ok. 28 passed; 0 failed; 1 ignored; 0 measured; 860 filtered out; finished in 0.23s
test print::tests::review_pdf_memory ... ok
```

用初编和改后的底座分别串行跑 [print.c](../../tools/nt-answers/print.c)，虚拟打印机、英语、每份独立新家。
按 [small.txt](../../tools/nt-answers/small.txt) 的库和参数，用同一对探针跑完。表内是对上真 Windows 的行数。
14 份均达到原底，去回车后改前改后逐字相同。数了 PDF 文件，没比 PDF 字节或画面。每次查隐藏稿都是零份。

| 参数 | 64 位前后 | 32 位前后 | 每次生成 PDF |
|---|---:|---:|---:|
| 无 | 268 → 268 | 266 → 266 | 2 |
| --reuse | 508 → 508 | 506 → 506 | 2 |
| --fresh | 453 → 453 | 452 → 452 | 55 |
| --trace | 461 → 461 | 514 → 514 | 55 |
| --abort-only | 382 → 382 | 380 → 380 | 2 |
| --idle-only | 380 → 380 | 378 → 378 | 3 |
| --rle-first | 387 → 387 | 385 → 385 | 2 |

## 未覆盖

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。未测跨进程共享、真面板、访达、外接卷和网络卷。
目录句柄只从底座拿到位置并打开目录起算。最后核对与改名、删除之间，原目录内仍可能换掉单个名字。
这时若挪走整个目录，操作仍落在原目录，调用方拿到的路径可能过时。挪走目录再强退，下一次启动仍只有按原路径登记的凭据，可能留下半份稿。

## 沙盒外复测

有配套 rt 的仓库根执行。仍只列虚拟打印机。两种位数各跑七份，每份一个新家，逐行对照真卷，重复行最多取两边的较小次数。
若把这段存为脚本，须用 bash。另由人在测试机按[访达手测](drop.md#沙盒外手测)的按键 4 拖出两个虚拟文件，核对取消、同名冲突、两份内容和残留。

```bash
(set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_LANG=en-US
export KEAINIE_BASE_RT="$PWD/rt" TZ=UTC LC_ALL=C
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
w=$(mktemp -d "$CARGO_TARGET_DIR/out.XXXXXX")
trap 'rm -rf "${w:?}"' EXIT
export KEAINIE_HOME="$w/home" TMPDIR="$w"
mkdir "$KEAINIE_HOME"
(cd base && cargo test --offline -j 3 -p base-host --lib --target x86_64-apple-darwin print_folder_ -- --test-threads=1 &&
 cargo build --offline -j 3 --target x86_64-apple-darwin)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
mac=$(find "$b/build" -name winemac.so -print | head -1)
test -n "$mac"
cp "$b/keainie-base" "$b/libbase_host.dylib" "${mac%/*}"/*.so "$w/"
for arch in x86_64 i686; do
    "$arch-w64-mingw32-gcc" -O1 -static -o "$w/$arch.exe" tools/nt-answers/print.c -lwinspool -lgdi32 -lmsimg32 -lcomdlg32 -lole32
done
while IFS=$'\t' read -r src answer floor libs arg; do
    test "$src" = print.c || continue
    case "$libs" in -m32*) a=i686 ;; *) a=x86_64 ;; esac
    h=$(mktemp -d "$w/h.XXXXXX")
    (cd "$h" && KEAINIE_HOME="$h" timeout --foreground 45 "$w/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$w/$a.exe" ${arg:+"$arg"} </dev/null >"$w/raw")
    tr -d '\r' <"$w/raw" | sort >"$w/got"
    sort "tools/nt-answers/$answer" >"$w/ref"
    score=$(comm -12 "$w/got" "$w/ref" | grep -c .)
    echo "$a $arg $score $floor"
    test "$score" -ge "$floor"
    test -z "$(find "$h" -name '.keainie-print-*' -print)"
    rm -rf "${h:?}"
done <tools/nt-answers/small.txt)
```
