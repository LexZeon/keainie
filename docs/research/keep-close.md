# B141　文件交给另一方以后取消关时删除

> 这里记录的是原分支的实测。本次合入和复测见第 1 批夜报。

2026-12-28，起点 5c064e6c 加工作树已有改动。依据微软 CreateFileW、DuplicateHandle、Handle Inheritance、
FILE_DISPOSITION_INFORMATION_EX、NTSTATUS Values 和 [xgone 答卷](../../tools/nt-answers/chromium/xgone.windows-2025.txt)。
同一次打开交出去的副本共用文件对象。mine_first、theirs_first 和 back 都是最后一份关了才删。
[ADR 0249](../adr/0249-dispose-on-close.md) 的普通删除和第 64 类 ON_CLOSE 分开看，取消普通删除不撤掉打开时带的关时删除。

## 怎样重现

[旧测试](../../base/crates/host/src/shared/opens.rs) 已有每个进程的 960 个普通打开名、64 个预留名和 512 条可以收走的待删记录。
这次让 512 条每一条都还有人拿着。在自己的临时表上开两个映射。一边开、另一边查，逐一核对 512 条和查找计数。
第 513 条普通记录和取消记录都放不进去。两条线程同时关最后一项，只有一边能收尾。此时仍然不能占位。
取消才空出一格。此格先放交接号，重复取消，关掉后给别的文件，再执行旧的收尾，新记录仍在。

[文件实测](../../base/crates/host/src/files/lent.rs) 用真文件、复制的文件描述符和底座自己的交接手续。
为免挤掉别的单测的记录，只让本线程申请新待删记录时失败。改前运行输出节选如下。

```text
取消答 Ok(())，副本关掉后原件没了
交接被拒 false，已取消删除的原件没了
test result: FAILED. 0 passed; 2 failed; 0 ignored; 0 measured; 892 filtered out
```

另一题把先关一边写交接记录的时机放到取消之后。改前出现 `assertion failed: a.going_loan_kept(loan)`。
这里安排的是两边操作的先后次序，没有运行两个 Windows 进程。

## 处理办法

- [交接前已取消](../../base/crates/host/src/files/names/others.rs)的，先把取消记到交接号上。放不下就撤回交接，接收沿用原有的 ENOMEM，原件仍按取消处理。空出位置后可以重试。
- 交接后共用一个决定。取消要新占记录而写不进去时，按 NTSTATUS Values 返回 STATUS_INSUFFICIENT_RESOURCES（C000009A）。这是底座本地资源用尽，Windows 没有底座的 512 条上限。**取消失败时原来的删除仍生效**，要保留文件须在关掉最后一份之前重试成功。
- [共享表](../../base/crates/host/src/shared/opens.rs)按交接号找齐已有记录，直接标为保留。先关的人晚写了文件名也不会覆盖取消。退出和逐个关走同一个计数，最后一份按原有锁顺序先拿表锁，再拿待删段的锁，一次查完有谁拿着、是否取消、能否删。表格式和交接消息不变。

## 核对

两架构各跑 73 项宿主和 18 项 NT 单测。新增六项分别十遍，均为 `6 passed; 0 failed`。
覆盖上面三种失败、实际满表、同时关、退出时还有多份。包括副本重新要求删除、原件再转交、文件内容核对。
[旧卷 corners](../../tools/nt-answers/two-files/corners.windows-2025.txt) 两种位数去回车逐行比，各 8/8。
[新题](../../tools/nt-answers/two-files/keep-close.c) 默认组是同一进程内复制句柄，未经过跨进程交接。两种位数输出相同，节选如下。

```text
KC/0_0_0 00000000,00000000,00000000 left=2
KC/0_8_0 00000000,00000000,00000000 left=0
KC/8_9_0 00000000,00000000,00000000 left=2
KC/8_9_8 00000000,00000000,00000000 left=0
END
```

left=2 是文件找不到，0 是重新打开并读到了原来的三个字节。各次设置的返回值、重设顺序和继承组仍等[真 Windows](questions-for-windows.md#salvage-b-1-原-028b141)。
沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。没有测真实进程同时关、强退、不同版本混用、外接盘。
满表时没能留名，另一端又没来得及关就退出，仍可能留下文件。

## 沙盒外复测

在有 rt 和 night-tools 的仓库根运行。先比旧卷和两种位数的本地输出。继承组与同进程组逐行比较，有差异时保留输出对真机。
最后看 xgone 两种位数各 22、handed 9，特别看 LT/back 的 still、lost 和 failed。小题脚本会打印保留答卷的目录。

```sh
(set -eu
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_STAGE
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/keep-close.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home"
src="$PWD/tools/nt-answers/two-files"
ntdll="$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll"
for arch in x86_64 i686; do
    "$arch-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static "$src/keep-close.c" -o "$work/keep-close-$arch.exe" -lntdll
    "$arch-w64-mingw32-gcc" -O1 -static "$src/corners.c" -o "$work/corners-$arch.exe"
done
(cd base && cargo build --offline --locked -j 3 --target x86_64-apple-darwin -p base-host)
build="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
out=$(find "$build/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$out"
cp -c "$build/keainie-base" "$build/libbase_host.dylib" "${out%/*}"/*.so "$work/"
for arch in x86_64 i686; do
    for name in corners keep-close; do
        export KEAINIE_HOME="$work/home-$name-$arch"
        mkdir "$KEAINIE_HOME"
        (cd "$KEAINIE_HOME" && "$work/keainie-base" --ntdll-start "$ntdll" "$work/$name-$arch.exe" </dev/null) > "$work/raw"
        tr -d '\r' < "$work/raw" > "$work/$name-$arch.txt"
        if [ "$name" = corners ]; then
            diff -u "$src/corners.windows-2025.txt" "$work/$name-$arch.txt"
            echo "$arch corners 8/8"
        else
            cat "$work/$name-$arch.txt"
            test "$(grep -c '^KC/' "$work/$name-$arch.txt")" -eq 7
            test "$(tail -1 "$work/$name-$arch.txt")" = END
        fi
    done
done
cmp "$work/keep-close-x86_64.txt" "$work/keep-close-i686.txt"
echo '两种位数答卷相同'
for arch in x86_64 i686; do
    export KEAINIE_HOME="$work/inherit-$arch"
    mkdir "$KEAINIE_HOME"
    (cd "$KEAINIE_HOME" && "$work/keainie-base" --ntdll-start "$ntdll" "$work/keep-close-$arch.exe" --inherit </dev/null) > "$work/raw"
    tr -d '\r' < "$work/raw" > "$work/inherit-$arch.txt"
    diff -u "$work/keep-close-$arch.txt" "$work/inherit-$arch.txt"
done
export KEAINIE_HOME="$work/home"
bash night-tools/small.sh chromium/xgone.c two-files/handed.c
)
```
