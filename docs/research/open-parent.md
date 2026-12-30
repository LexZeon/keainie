# 打开到登记时换父目录（B141⑭）

Server 2025 的[原卷](../../tools/nt-answers/windows/windows-2025.tsv)中，link_then_rename 从 x 改到 z，结尾是 `mx=- my=X mz=X`。
dispose2_link_a 从 x 设删除，最后是 `mx=- my=X`。[Swap](../../tools/nt-answers/swap/windows-2025.tsv)从目录句柄开、建、删，线程和进程两组错的都是 0。
按 [ADR 0254](../adr/0254-hard-links-and-delete-per-name.md)，改名和删除跟打开的那一项走。两项内容相同、文件号相同，仍然要分清名字。
以下是 Mac 端保证这一点的办法。真机卷没问开着文件时还能否搬走整层目录，另有[顺序题](questions-for-windows.md#self-d-111b141⑭)。

## 两个能动错名字的时刻

2026-12-29，从 ac0727671 起。[宿主测试](../../base/crates/host/src/files/tests/open_parent.rs)在专用临时目录里真的开、建、加硬链接、搬目录。
在同一线程预排换位，不靠抢时间命中。先把 src 搬成 moved，再把 other 搬成 src。

1. [打开或新建](../../base/crates/host/src/files.rs) src/doc，拿到文件描述符，尚未记名。other/doc 是同一个文件的另一个硬链接。
   旧代码按原路径查，换进来的 src/doc 文件号对得上，于是按它登记。原句柄关时删，消失的是换进来的名字。
   原句柄改成 next，答成功，搬走的也是换进来的名字。下表两列各含普通盘符、禁止沿途跟链接的路径。
2. 登记已经结束，打开只要 DELETE 和 SYNCHRONIZE，立即关闭。按[原有快速删除](../../base/crates/host/src/files/moves.rs)的测试办法，
   仅在测试里把 50 微秒的期限延后 10 秒，让换位一定落在期限里。目录换名时里面的文件不一定收到改名通知。
   快速删除直接用旧路径，连不同文件号的新稿也会被删。只在登记时固定父目录还不够。

| 换位前 | aarch64 修前错组 | 定稿每架构错组 |
|---|---:|---:|
| 打开前已有两个名字 | 4/4 | 0/4 |
| 文件打开后才加第二个名字 | 4/4 | 0/4 |
| 文件刚建好才加第二个名字 | 4/4 | 0/4 |
| 已登记，立即关时删，换入独立稿或硬链接 | 第一版 2/4 | 0/4 |

第一版只改到登记。下面节录初测和第一版实测。三项布尔值依次是 src/doc、moved/doc、next 是否在，None 表示没读回新稿。

~~~text
Existing 4 组，错 4 组 [(true, true, false, Ok(()), [false, true, false]), (true, false, false, Ok(()), [false, true, true]), (false, true, false, Ok(()), [false, true, false]), (false, false, false, Ok(()), [false, true, true])]
登记后立即关 4 组，错 2 组 [(false, false, (None, true)), (true, false, (None, true))]
~~~

据 Apple openat(2)、getattrlistat(2)、unlinkat(2)，要改名或删除的普通文件，按整路径也先开父目录。开文件、在目录里认名共用它。
按链接自己开只解上层，跟过去开则取那头的目录。已有目录句柄的沿用。新建时也在同一层创建和登记。
快速删除把目录留到关闭，复制目录描述符失败时走核对名字的普通删除。整路径打开普通文件还要读写权限的，只在这次打开期间多用目录描述符。
没有改登记以后在同一目录内直接换掉最后一段、盘符边界、文件共享和跨进程交接的规则。

## 复测和代价

双架构各跑相关宿主和 NT 单测。额外验了已经打开另一名字的两把句柄分别改名、符号链接自己和那头、打开后再设删除，以及手动撤去目录副本。
新增 8 项各重跑 10 轮。忽略的三项计时分别单跑。x86_64 节录如下。

~~~text
留目录=false 关时删=true 4 组，错 0 组 []
留目录=true 关时删=false 4 组，错 0 组 []
留目录=true 关时删=true 4 组，错 0 组 []
整路径源 128 次，成功 128，核对不符 0
test result: ok. 89 passed; 0 failed; 3 ignored
test result: ok. 21 passed; 0 failed; 0 ignored
test result: ok. 8 passed; 0 failed; 1 ignored
~~~

本机 aarch64 调试版，先旧后新，设 KEAINIE_BASE_TEST_LOCAL_VOLUME=1。每轮平均到一次，取各轮中位数，单位纳秒。
头两项各 9 轮，每轮 300 次。后两项来自 [opening_cost](../../base/crates/host/src/files/tests/protect_open.rs)，各 7 轮，每轮 500 次。

| 操作 | 修前 | 修后 |
|---|---:|---:|
| 查找、带写和 DELETE 打开、关闭 | 43096 | 49788 |
| 带写和 DELETE 新建、关时删 | 221328 | 220681 |
| 普通覆盖空文件、关闭 | 51365 | 51235 |
| 只要 DELETE 打开、关时删、再建 | 158107 | 163206 |

第一项多花约 6.7 微秒（15.5%）。只要 DELETE 的快速删除多留一个目录描述符到关闭。没测整次存盘、软件启动和真实并发出错率。
未测真实跨进程、外盘和 Windows 新题。测试里的撤去副本没有造系统文件表耗尽。原目录里的最后一次核对和动手之间仍可能换稿。

## 沙盒外复测

要读树外系统卷缓存或系统字体的集成测试和客体留在沙盒外跑。在有 rt、两套 MinGW-w64、timeout 和空 target-cx 的独立 APFS 工作树根运行。
小题对照原卷，OpenParent 只记录结果。请另在两个进程中交错保存和移动目录，核对换入目录的独立新稿和同名硬链接是否保留。

~~~bash
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1 RUST_TEST_THREADS=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/open-parent.XXXXXXXX")
trap 'rm -r -- "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home" KEAINIE_BASE_RT="$PWD/rt"
mkdir "$KEAINIE_HOME" "$work/bin"
(
    cd base
    cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host
    for arch in aarch64 x86_64; do
        args=(--locked -j 3 --target "$arch-apple-darwin")
        cargo test "${args[@]}" -p base-host --lib -- --nocapture files::tests::open_parent files::tests::protect_open files::within:: files::moves::new_parent::
        cargo test "${args[@]}" -p base-nt --lib -- file::tests:: share::tests::
        cargo test "${args[@]}" -p base-host --test symlinks -- deleting_a_link renaming_and_linking hard_links_are_made
    done
    cargo test --locked -j 3 --target aarch64-apple-darwin -p base-host --lib -- --ignored --nocapture open_parent::cost protect_open::opening_cost
)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
driver=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$driver"
cp -c "$b/keainie-base" "$b/libbase_host.dylib" "${driver%/*}"/*.so "$work/bin/"
base="$work/bin/keainie-base"
for arch in x86_64 i686; do
    exe="$work/open-parent-$arch.exe"
    "$arch-w64-mingw32-gcc" -O1 -static -Wall -Wextra -Werror tools/nt-answers/two-files/open-parent.c -o "$exe"
    mkdir "$work/$arch"
    (cd "$work/$arch" && KEAINIE_HOME="$work/$arch" timeout --foreground -k 5 45 "$base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$exe")
done
SMALL_COUNT=1 SMALL_STRICT=1 SMALL_JOBS=1 bash tools/nt-answers/small.sh "$base" "$PWD/rt" "$work/small" linkroot.c deleting.c rename.c two-files/posix.c two-files/corners.c
~~~
