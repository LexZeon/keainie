# 子目录里头一条消息就是删除或改名（B141⑥）

[真 Windows Server 2025](../../tools/nt-answers/window/windows-2025.tsv) 的
[目录通知题](../../tools/nt-answers/w_watch.h)先建好文件，再递归听目录里的名字。
旧文件删掉只说没了，同名重建再删则两件都说。同层改名报一对，移到上层报一删一增。
筛选和缓冲仍按微软公开的 ReadDirectoryChangesW、FILE_NOTIFY_INFORMATION 文档。

~~~text
Window/watch_delete_tree	ok=1 [young] 2:sub\young.txt [made] 1:sub\young.txt 2:sub\young.txt
Window/watch_rename	ok=1 4:a.txt 5:b.txt
Window/watch_move_tree	ok=1 2:inner\c.txt 1:c.txt
~~~

## 怎样认出原件

为免把开始监看以前的事也报给程序，宿主放一个起始记号。它的编号偶尔比后来发生的事还大。
[写后删除](watch-seen-delete.md)和[见过原件后改名](watch-mark-rename.md)能按以前见过的文件号找回消息。
子目录起初没列过，旧文件的第一条消息就说它已经走了时，没有可比的旧号。实盘回放中，
移到上层有时只报新增，目录树里就可能留下一个点不开的旧名。

- [打开已有文件](../../base/crates/host/src/files.rs)成功、句柄还没交出去时，若要 DELETE 或关时删，
  就有机会看到原件。只看单名普通文件，不查新建、截短或一般读写。没有递归监看就返回。
- [宿主](../../base/crates/host/src/watch.rs)只查同卷上刚登记的递归监看，沿用旧标志可能拖到的 20 秒。
  用公开的 fcntl(F_GETPATH) 取句柄现名。再按路径核对卷、文件号和根目录身份，遇到换根、换流或说不准的名字就不记。
  不递归列目录，不另留文件句柄。
- [通知名单](../../base/crates/nt/src/notify.rs)只收听文件名的监看，要求有同卷 APFS 递增文件号记号，
  号不大于记号，状态变更时间早于起始时刻。只补没有记录的名字，已有写入、刚建、刚走或还在等消息的名字都保留原来的判断。
  每份监看最多补 1024 个原件，共用五万名上限。打开本身不送消息。等原流送来，再按原来两端的名字、文件号和现状决定是否交付。

## 实盘回放

从 6b5a10a7e 开始。[宿主题](../../base/crates/host/src/watch/tests/mark.rs)在临时目录真建文件，
走底座带 DELETE 打开、关时删、单段改名和整路径改名。手动登记监看，以原件号为起始上界，替换事件流。
记号编号 10。删除编号取 8、9、10、11，记号先到或后到。改名两头的编号取 8/9、9/11、10/12、11/10、11/12，
同批或分批，记号放在各批前、中、后。要求不能先读出半对，最后没有悬而未决的名字。
修前 aarch64 首例节录如下。最后一项是程序取到的通知。

~~~text
"" 8 组，错 6 组，首例 Some((0, 8, 9, false, [], []))
"sub/doc" 25 组，错 20 组，首例 Some((0, 8, 9, false, [], []))
"doc" 25 组，错 15 组，首例 Some((0, 8, 9, false, [], ["1:doc"]))
~~~

删除修前复用了改名题的第二个编号，定稿改填 0，单条删除只用第一个编号。
另用同一路径、两把不同目录的句柄模拟换根，只允许当前根补报。
[NT 回放](../../base/crates/nt/src/notify/tests/mark.rs)另查时间边界、同名错号、重复消息、硬链接、
旧写入、新建后删除、短缓冲、筛选、起始期限和补看上限。

定稿 aarch64、x86_64 都是以下结果。58 组为刻意控制编号的回放，不能用来推算真实漏报率。
旧的 96 组先写后改名也都通过。两个架构各过 101 项 NT 单测（含通知 80 项、文件和共享 21 项）、
46 项宿主单测和 1 项单独计时。宿主一轮略过 7 项，其中本题计时另跑，另有 3 项旧计时和 3 项真流题未跑。

~~~text
"" 8 组，错 0 组，首例 None
"sub/doc" 25 组，错 0 组，首例 None
"doc" 25 组，错 0 组，首例 None
test watch::tests::mark::only_the_current_root_sees_the_open ... ok
test watch::tests::mark::subfolder_rename_across_mark ... 实盘改名 96 组，错 0 组
~~~

## 打开的代价

单线程调试构建，KEAINIE_BASE_TEST_LOCAL_VOLUME=1。临时目录里同一文件，每组 256 次查名、
带 DELETE 和读属性打开、关闭，不删。各取七组每次平均纳秒数的中位。先无监看，再刚登记一份递归监看，
计时含测试用盘符和路径的准备，定稿和改名题共用打开入口。没有同时跑其他编译或压测，未控制整机负载。

| 架构和轮次 | 无监看 | 递归监看 |
| --- | ---: | ---: |
| aarch64 修前 | 44559 | 46981 |
| aarch64 定稿 | 45450 | 54220 |
| x86_64 定稿 | 58148 | 57635 |

aarch64 在起始期重复打开同一文件多了约 7.2 微秒。已记过的名字省去再查盘上的文件和根目录，仍要取句柄路径、找监看和比名字。
没量首次打开许多不同文件、很多监看同时起步的开销。x86_64 无修前值，定稿两列的波动有重叠。

没见到带删除权限的打开、早已持有句柄、不同进程、多个硬链接、状态时间太新、文件被连续换掉、
新名先到且分批、超过期限或上限都可能仍漏。目录和文件的核对并不原子，仍有同时换名的空当。
尚未复测原来的 46500 对、真实编辑器或跨进程。可再让编辑器打开已有项目，立即在子目录改名、删文件，检查项目树和磁盘是否一致。

## 沙盒外复验

在有 rt、night-tools、两套 MinGW-w64 和 timeout 的独立 APFS 树根跑。真流题刚起监看就改名或关时删，
再建 next，核对有没有多报。最后一题核客体的 27 行旧底。核完按提示清理本轮细账。

~~~bash
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1 SMALL_JOBS=1 SMALL_STRICT=1
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/watch-open.XXXXXXXX")
trap 'rm -r -- "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work/tmp"
mkdir "$KEAINIE_HOME" "$TMPDIR"
(
    cd base
    for arch in aarch64 x86_64; do
        args=(--offline --locked -j 3 --target "$arch-apple-darwin" --lib)
        cargo test "${args[@]}" -p base-nt -- --test-threads=1 notify::
        cargo test "${args[@]}" -p base-host -- --test-threads=1 --nocapture watch::tests::mark::
        timeout 55 cargo test "${args[@]}" -p base-host -- --test-threads=1 --ignored --nocapture watch::tests::mark::
    done
)
bash night-tools/small.sh two-files/watched.c
~~~
