# 别的程序还在用映像时保留原文件（B141⑦）

[Server 2025 的删除卷](../../tools/nt-answers/deleting.windows-2025.txt)第 10～13 行，原文件句柄已关时，
普通数据映射还在可以删除、原名重建。SEC_IMAGE 只有映射句柄或另有视图都答 5，查名成功，原名新建答 80。
[上轮](image-delete.md)已在本进程记住原文件号。[微软 DeleteFileW](https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-deletefilew)
说明其他打开和文件映射会影响删除。[ADR 0244](../adr/0244-shared-table-between-base-processes.md)把文件映射占用按同一环境共享。
本轮把现有映像检查用到同一环境的其他持有者。真机原卷只在一个进程里提问，另一个进程持有时的对照另见[补题](questions-for-windows.md#self-d-100b141⑦)。

## 复现

在 2e628e693 上先给[文件记录](../../base/crates/host/src/shared.rs)的映像留出种类 9，未接登记、删除。
[两道题](../../base/crates/host/src/files/tests/image_use.rs)用一个进程对同一张表的两份打开。
按 fcntl(2) 的 OFD 锁，两份打开能分别占槽。第一题从 MacSource 留两份映像占用，放掉数据映射和文件，
在另一份表上查。第二题在另一份表登记，走实际的设删除入口。两架构旧版都得到以下结果，第三题只计时。

~~~text
assertion failed: other.others_have(id, Image)
  left: Ok(())
 right: Err(Status(3221225761))
test result: FAILED. 1 passed; 2 failed
~~~

## 登记和撤销

- 仍用第 11 版表。文件记录本来就按设备号、文件号、种类区分。按原文件登记，不能登记摆好映像的临时文件。
  共享方式只查种类 2～7。普通映射仍用 1，独立于映像。没有改变截短检查和数据映射的 POSIX 删除。
- [建 section](../../base/crates/nt/src/section.rs)验完映像和大小，再让 [MacSource](../../base/crates/host/src/pages.rs) 登记。
  首次登记要在共享表占一位，最后一份放掉才撤。一个文件在几个进程有映像时共用一项，各占自己的位。
  视图持有 section，映像缓存不持有这份登记。退出者靠原有槽锁回收，无需查进程名单。
- 据 [ADR 0397](../adr/0397-record-room.md)，临时的数据映射能登记、映像登记不下，建映射返回 STATUS_INSUFFICIENT_RESOURCES。
  不留本地计数。满表题让出一格给数据映射，两次登记映像失败后再让出一格，重试成功。关掉数据映射仍不能删，撤掉映像后记录消失。
- [设删除](../../base/crates/host/src/files.rs)沿用原来对映像的 STATUS_CANNOT_DELETE 和删除标志处理。失败核对原文和待删位。
  没有从 Win32 错误号推导新的 NT 标志组合。关时删除、改名覆盖、SEC_IMAGE_NO_EXECUTE、标志 3 和 7 的差别仍等[第 51 题](questions-for-windows.md#映像删除)。
- 占用登记和设删除没有合成一次原子操作，刚好同时进行仍有空当。没有测文件号复用、外接盘、实际升级或强退。
  共享表打不开时仍只有本进程保护。不同环境互不可见。旧版不会登记或检查种类 9，换版时同环境旧进程要先退出。

## 本机核对

两架构分别跑底座宿主文件删除、映射、共享表等 37 项，另在两个空家分别跑 image_record_exhaustion 和 section_record_exhaustion。
NT 的 file、image、section、space、share 各架构合计 72 项。集成测试各过 file_identity 9、images 1、symlinks 60。
跳过挂盘、网络卷、跨进程删除和无关的手动计时。images 用自建的小 DLL，覆盖只剩视图、缓存仍在、映像无效等。
双映射题另验另一持有者仍在、槽锁失效、同名换文件和删除后重试。没有实际运行父子程序。

~~~text
test files::tests::image_use::other_image_blocks_deletion ... ok
test files::tests::image_use::published_until_last_image ... ok
test files::tests::image_use::image_record_exhaustion ... ok
test result: ok. 37 passed; 0 failed; 7 ignored
test result: ok. 72 passed; 0 failed
~~~

调试版同机改前、改后各 9 组，每组 512 次，取组内每对平均耗时的中位数，单位纳秒。
一对为取得和释放一次映像占用，原数据映射一直开着。首次含共享表登记和撤销，重复时已有另一份映像。
没有量启动软件的总时间。首份每对增加约 2～3 微秒。

| 架构 | 首份改前 | 首份改后 | 重复改前 | 重复改后 |
| --- | ---: | ---: | ---: | ---: |
| x86_64 | 460 | 3544 | 279 | 292 |
| aarch64 | 328 | 2628 | 172 | 170 |

## 两种位数的程序

2026-12-29。x86_64 初编 13.24 秒。根和底座格式、底座 x86_64 和 aarch64 全目标 Clippy 禁警告通过。
SMALL_JOBS=1、SMALL_STRICT=1，night-tools/small.sh 的六份输出如下。两份 deleting 去掉回车再用 cmp 对原卷，逐字相同。
posix 不带参数，只测临时盘。

~~~text
deleting.c	18	18
deleting.c	18	18
rename.c	95	95
rename.c	95	95
two-files/corners.c	8	8
two-files/posix.c	51	51
~~~

[held-image.c](../../tools/nt-answers/two-files/held-image.c) 两份以 -Werror 编译，无参数在底座各退出 0，去掉回车输出相同。
最后只留视图一项是底座观测，仍待 Windows 回答。

~~~text
Hold/section del=5 held=0 after=0 retry=0
Hold/both del=5 held=0 after=0 retry=0
Hold/view del=5 held=0 after=0 retry=0
Hold/data del=0 held=2 after=2 retry=2
END
~~~

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。
没有跑 --pair、--peer。真实更新和卸载、强退、并发建映射和删文件另验。真 Windows 命令见[题单](questions-for-windows.md#self-d-100b141⑦)。

## 沙盒外复测

在有 rt、两套 MinGW 和 timeout 的独立验收树根执行。两种位数各跑同进程、父删子映射、子运行副本。
核对 --pair 每行的 ready、live、done 和 --peer 的 live、done 都为 1，再将错误号与相应真机结果对照。

~~~bash
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=3
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
export KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/held.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home"
mkdir "$KEAINIE_HOME" "$work/bin"
(
    cd base
    cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host
    for arch in x86_64 aarch64; do
        cargo test -j 3 --target "$arch-apple-darwin" -p base-host --lib -- files::tests::image_use --test-threads=1
        KEAINIE_HOME="$(mktemp -d "$work/full.XXXXXX")" cargo test -j 3 --target "$arch-apple-darwin" -p base-host --lib -- image_record_exhaustion --ignored
    done
)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
driver=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$driver"
cp -c "$b/keainie-base" "$b/libbase_host.dylib" "${driver%/*}"/*.so "$work/bin/"
base="$work/bin/keainie-base"
SMALL_COUNT=1 SMALL_STRICT=1 SMALL_JOBS=1 bash tools/nt-answers/small.sh "$base" "$KEAINIE_BASE_RT" "$work/small" deleting.c rename.c two-files/posix.c two-files/corners.c
for arch in x86_64 i686; do
    cc="$arch-w64-mingw32-gcc"
    "$cc" -std=c11 -O1 -Wall -Wextra -Werror -static -municode tools/nt-answers/two-files/held-image.c -o "$work/$arch.exe"
    "$cc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/two-files/image-delete.c -lntdll -o "$work/$arch-peer.exe"
    (
        home=$(mktemp -d "$work/run.XXXXXX")
        export KEAINIE_HOME="$home"
        cd "$home"
        dll="$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll"
        echo "$arch"
        "$base" --ntdll-start "$dll" "$work/$arch.exe" </dev/null
        "$base" --ntdll-start "$dll" "$work/$arch.exe" --pair </dev/null
        "$base" --ntdll-start "$dll" "$work/$arch-peer.exe" --peer </dev/null
    )
done
~~~

## 本轮收尾

自动审批拒绝了清理本轮测试家、去掉本轮重复编译产物和放回旧缓存的合并命令，原话 Rejected("approval request failed")，没有给具体原因。未重试。
本轮的 target-cx/home-d100、target-cx/tmp-d100（含两个运行家和四个满表测试家）、target-cx/small.D2n23W 还在。
原来的 appux-tmp、d094、tmp-d063 和 x86_64-apple-darwin/release 暂存在同一工作树的 target/d100-cache 下，最后一份名为 x86-release。
四份都在，未删除。当前 target-cx 为 1657936 KiB。后续清完测试家再放回，注意 2 GiB 上限，不能覆盖新生成的同名目录。
