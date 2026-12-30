# 开文件途中换稿或改保护属性（B141⑧）

[Server 2025 的 64 位](../../tools/nt-answers/linkroot/windows-2025.tsv)和[32 位](../../tools/nt-answers/linkroot32/windows-2025.tsv)
都拒绝删除只读文件。经符号链接删那头也一样。下列为 64 位原卷节录。

~~~text
Linkroot/below_delete_read_only_link	c0000121 R="read only" LR=link
Linkroot/whole_delete_read_only	c0000121 R="read only" LR=link
~~~

[文件原卷](../../tools/nt-answers/windows/windows-2025.tsv)的 basic_readonly_write_data 答 C0000022，basic_via_delete_readonly 答错误 5。
微软 [CreateFileW](https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-createfilew) 另规定 CREATE_ALWAYS 加 FILE_ATTRIBUTE_NORMAL 不得覆盖隐藏或系统文件。
[原来的链接测试](overwrite-link.md)核对的是打开时已经有保护的链接。这次在打开中途改属性。固定次序是底座的保护措施，真机卷没有测并发先后。

## 什么时候会丢

[宿主](../../base/crates/host/src/files.rs)按名字找到文件以后，才打开它、登记名字、查共享，最后清空或记下关时删。
按 [ADR 0249](../adr/0249-dispose-on-close.md) 的办法，把文件改成只读会去掉 Mac 写权限。删名字看的却是父目录的权限。
手里已有可写描述符时，ftruncate 也仍能清空文件。等到把链接换成普通文件，还得在旁边建一份空稿。

- 按 Apple openat(2)、fstat(2)，要清空、关时删或写链接本身时，先比查名和打开时的设备号、文件号。不合就让原有循环重找。
  新稿能写且通过全部检查，重试仍能覆盖。可写稿不会因此永久保留。
- 登记和共享检查结束时再从原描述符取一次属性。普通覆盖还查隐藏和系统位，初查仍在共享检查前。
  链接换空文件的复核放在临时稿准备好以后。复核拒绝时按原来的文件号和空稿条件清理临时名，撤掉登记和共享。
- 不在交出句柄以后追查属性。最后一次核对到截短、改名或登记删除还有空当。没有解决文件号重用、句柄交给程序以后再改只读、外盘换号和真实并发存盘。
  新建时只读和关时删同时给也没改，见[补问](questions-for-windows.md#self-d-110b141⑧)。

## 定点复现和复测

从 9344f5abd 起。用[普通文件](../../base/crates/host/src/files/tests/protect_open.rs)和[符号链接](../../base/crates/host/src/files/tests/empty_link.rs)两组测试，
在本机临时目录真换名、设属性、开关文件。每组都含整路径和从已打开目录起步。修前 aarch64 实测如下。

~~~text
关时删 8 组，错 8 组
换稿后首次打开 4 组，错 4 组 [(false, false, Ok(true), Some("")), (false, true, Ok(true), None), (true, false, Ok(true), Some("")), (true, true, Ok(true), None)]
打开后设只读 4 组，错 4 组
临时稿建好后保护链接 6 组，错 6 组
~~~

第一组经硬链接设只读，正名全没了，另一名内容还在。第二组问第一次打开有无重查，空串是新稿已经被清空，None 是关句柄后名字也没了。
第三组修后加了隐藏、系统属性四种情况，另验拒绝后独占重新打开、读回保护位、解除再试。第四组逐一查原链接、那头内容、共享记录和剩余名字。
修后两架构各跑一次相关组，四项新增回归各再跑十轮。下面节录 x86_64 输出。没有把固定时机的比例当作日常出错率。

~~~text
临时稿建好后保护链接 6 组，错 0 组 []
关时删 8 组，错 0 组 []
换稿后首次打开 4 组，错 0 组 []
打开后设保护属性 8 组，错 0 组 []
test result: ok. 50 passed; 0 failed; 1 ignored
test result: ok. 21 passed; 0 failed; 0 ignored
~~~

忽略的是手动计时。aarch64 调试构建单独跑 opening_cost，每轮 500 次，共七轮，先旧后新。查找、普通覆盖空文件再关的每次中位数从 47910 到 52233 纳秒（+9.0%）。
查找、关时删再建回空文件从 160269 到 166200 纳秒（+3.7%）。两次都用本地卷检查，未量软件启动。保留这次复核以免清空受保护的稿件。

## 沙盒外复测

在有 rt、两套 MinGW-w64、timeout 和空 target-cx 的同卷 APFS 工作树根运行。先验两架构宿主和 NT，再验客体两种位数。
沙盒内只做了单测和编译。集成测试与客体启动要读树外的系统卷信息，留在这里。另请在两进程同时保存同一文件时核对各稿的内容、只读位和链接数。

~~~bash
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1 RUST_TEST_THREADS=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/protect.XXXXXXXX")
trap 'rm -r -- "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home"
mkdir "$KEAINIE_HOME" "$work/bin"
(
    cd base
    cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host
    for arch in aarch64 x86_64; do
        args=(--locked -j 3 --target "$arch-apple-darwin")
        cargo test "${args[@]}" -p base-host --lib -- --nocapture files::tests::protect_open files::tests::empty_link
        cargo test "${args[@]}" -p base-nt --lib -- file::tests:: share::tests::
        cargo test "${args[@]}" -p base-host --test symlinks -- read_only_belongs_to_the_link files_edges_normal_overwrite
    done
    cargo test --locked -j 3 --target aarch64-apple-darwin -p base-host --lib -- --ignored --nocapture protect_open::opening_cost
)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
driver=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$driver"
cp -c "$b/keainie-base" "$b/libbase_host.dylib" "${driver%/*}"/*.so "$work/bin/"
SMALL_COUNT=1 SMALL_STRICT=1 SMALL_JOBS=1 bash tools/nt-answers/small.sh "$work/bin/keainie-base" "$PWD/rt" "$work/small" linkroot.c deleting.c rename.c two-files/posix.c two-files/corners.c
~~~
