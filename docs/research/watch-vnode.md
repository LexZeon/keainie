# 目录名通知说得晚（B141①，2026-12-28）

> 这是旧提交 `70fc2c63` 的记录。本次合入、复测和保留项见第三批。

[真 Windows 答卷](../../tools/nt-answers/window/windows-2025.tsv) 的 Window/watch_create、watch_delete、watch_rename 对应新增 1、删除 2、成对改名 4 和 5。
watch_case_names 只改大小写时还有开头的 2。watch_folder_files_only、watch_write_names_only、watch_inside 和 watch_room_1 限定了筛选、范围和缓冲不足的行为。
微软 [ReadDirectoryChangesW](https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-readdirectorychangesw) 和
[FILE_NOTIFY_INFORMATION](https://learn.microsoft.com/windows/win32/api/winnt/ns-winnt-file_notify_information) 规定按相对名和动作交付。

## 何时另查一遍

[B141](../../BACKLOG.md#b141) 记过系统繁忙时文件事件迟到 2～36 秒。[上次](notify-cost.md)量的是收到以后整理一批要多久。
这次用 Apple 公开的 dispatch/source.h 里的 DISPATCH_VNODE_WRITE 提醒底座目录动过。
原来就用 O_EVTONLY 开着这一层。再挂一个源，沿用那一个描述符和串行队列，取消回调走完才放掉对原目录的引用。
只在目录有变时安排检查。已有的收尾队列每隔 500 毫秒查一次，离写入提示还没满 250 毫秒就等下一次。
正常先收到文件名事件就取消这次检查。没有另开常驻线程。

- 只接单层、筛选位只有文件名或目录名或两者兼有的请求。起始名单要齐，放记号和被盯的目录要在同一个 APFS 卷，沿用原有按号判断的条件。还在等起始记号、换流、跟随搬家或等另一半改名时，仍等原流。
- 用 openat(2) 从原目录描述符开一个独立游标，按 fdopendir(3)、readdir_r(3) 只列名字、文件号和类型。名单超过 1024 项、读错、目录两次 fstat 的修改或状态变更时间不一致、有临时搁置名、遇到内部记号目录都放弃这次补报。上限是为免共用队列被大目录占住，和 Windows 给的缓冲大小分开。
- 单独增加或少掉一个名字，或仅有一进一出、同号同类型且没有其他同号名字时，按原有筛选和改名规则报。沿用同一张名字表、已报删除的记录和原来的缓冲上限。列目录和向程序交付时都没拿监看锁。
- 补报一次改名后，这个监看先等原流按同一文件号配成一对，再继续复查。否则第二次改名会挤掉去重用的中间名。等的时候原流继续照常交付。如果始终配不成对，后续只听原流，直到报告丢失或重开监看。
- 同名换号、同时多处变动等不能从名单定序的，交还原流。两次名单只能看见净变化，连续改名、中途出现又消失、先删再用硬链接放回等可能看不出全程。短时间内另一件先到也会取消这次检查。没有解决系统漏报或启动时连记号都没来的问题。

## 隔离实测

late_names_arrive_once 在临时目录真建「一」、改名为「二」、删除。vnode 提示和定时收拾都走 macOS。只把 FSEvents 的三批名字换成各等 1500 毫秒再送，先取提前报的，再取送完以后还报的。计时包括写盘、等待和测试线程的轮询。这里的时间不能当作真实系统积压或软件刷新的实测。

| 运行 | 新增（毫秒） | 改名（毫秒） | 删除（毫秒） | 先取到 | 原流来了再取 |
|---|---:|---:|---:|---|---|
| aarch64 改前 | 1522 | 1528 | 1532 | 每步均为空 | 各一步 |
| aarch64 改后第一轮 | 731 | 712 | 712 | 各一步 | 每步均为空 |
| aarch64 改后复测 | 741 | 720 | 681 | 各一步 | 每步均为空 |
| aarch64 补连续改名前 | 667 | 713 | 766 | 各一步 | 每步均为空 |
| x86_64 补连续改名前 | 739 | 767 | 742 | 各一步 | 每步均为空 |
| aarch64 补连续改名后 | 751 | 726 | 699 | 各一步 | 每步均为空 |
| x86_64 补连续改名后 | 718 | 776 | 751 | 各一步 | 每步均为空 |

改前列的是停止等候、准备送原流的时间，改后列的是已读到动作的时间。只在原生架构做了前后对照。下面依次是改前和收尾的原生输出。

~~~text
第 0 步 1522 毫秒 [] 流到 ["1:一"]
第 1 步 1528 毫秒 [] 流到 ["4:一", "5:二"]
第 2 步 1532 毫秒 [] 流到 ["2:二"]
第 0 步 751 毫秒 ["1:一"] 流到 []
第 1 步 726 毫秒 ["4:一", "5:二"] 流到 []
第 2 步 699 毫秒 ["2:二"] 流到 []
~~~

rechecking_uses_the_open_directory 另把目录搬走、原地重建。在旧位置写 wrong，在原目录写 x。没有提示时不报，临时名在场时不报，拿走临时名再查只报 x，完成端口和 IO_STATUS_BLOCK 的长度都是 14 字节。

### 同一个文件连改两次

按 Window/watch_rename 和 watch_between，已报 a → b，接着改为 c，原流到齐后只应再读到 b → c。续验时，第二次复查把 b 从名单里抹掉，迟到的两对又全报了一遍。aarch64 改前的 two_renames_before_the_stream_arrives 答：

~~~text
  left: ["4:b", "5:c", "4:a", "5:b", "4:b", "5:c"]
 right: ["4:b", "5:c"]
~~~

保留文件号后，把 a、b、c 每批送 1、2、3 件分别回放。三个切法都只收到第二对，另一文件先改名不能解除等待，配上以后再改为 d 又能先报。这里第一次复查看到了 b，若 a → b → c 全发生在一次复查前，两份名单只看得到 a → c，中间名和后续去重仍待核对。

aarch64 和 x86_64 的 NT 通知各过 35 项，包括改名两头分批晚到、大小写、替换、多项变化、筛选和小缓冲。宿主各过上述两项和原来的子目录硬链接题。以下是 aarch64 的输出。

~~~text
test notify::tests::two_renames_before_the_stream_arrives ... ok
test result: ok. 35 passed; 0 failed; 0 ignored; 0 measured; 1000 filtered out; finished in 1.52s
test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 787 filtered out; finished in 4.70s
~~~

## 沙盒外复测

[前轮](notify-cost.md)在沙盒里 Watch::start 起不来。这轮没开真 FSEvents，没量整机忙、应用刷新和大量目录的开销。
在能收 FSEvents 的 Mac 上把工作树放在本地 APFS 卷，仓库根运行。每组宿主题最多 55 秒。第二组的 a_late_stream_confirms_the_vnode_rename 扣住真流，
放手前应收到 4:a、5:b，放手后应恢复复查、只收到 1:c。若出现「跳过 vnode 改名复测」，这题提前返回，不能算验过。第三组复查原有 600 目录合流。
再在系统繁忙时核对连续改名和中间名，尤其是两次列名之间改过不止一次的情况。

~~~bash
set -eu
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/vnode.XXXXXXXX")
trap 'rm -r "${work:?}"' EXIT
export TMPDIR="$work/tmp" KEAINIE_HOME="$work/home"
unset KEAINIE_BASE_HOME
mkdir "$TMPDIR" "$KEAINIE_HOME"
cd base
for cpu in aarch64 x86_64; do
    cargo test --offline -j 3 -p base-nt --target "$cpu-apple-darwin" --lib notify::tests -- --test-threads=1
    cargo test --offline -j 3 -p base-host --target "$cpu-apple-darwin" --lib --no-run --message-format=json > "$work/bin.json"
    python3 - "$work/bin.json" <<'PY'
import json, subprocess, sys
with open(sys.argv[1]) as data:
    exe, = [row["executable"] for row in map(json.loads, data)
            if row.get("executable") and row["target"]["name"] == "base_host"]
for group in [
    ["late_names_arrive_once", "rechecking_uses_the_open_directory", "a_hard_link_in_a_subfolder_has_a_new_name"],
    ["a_late_stream_confirms_the_vnode_rename", "a_rename_told_in_two_halves_is_still_one", "a_real_folder_tells_what_changed"],
    ["hundreds_of_folders_share_streams"],
]:
    subprocess.run([exe, "--test-threads=1", "--nocapture", *group], check=True, timeout=55)
PY
done
~~~
