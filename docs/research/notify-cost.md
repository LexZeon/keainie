# 目录通知每件花多久（B141㉑）

> 这是旧提交 `70fc2c63` 的记录。本次合入、复测和保留项见第三批。

2026-12-27。按真 Windows Server 2025 的 [Window/watch_create、watch_write、watch_delete、watch_rename](../../tools/nt-answers/window/windows-2025.tsv)
和微软公开的 ReadDirectoryChangesW、FILE_NOTIFY_INFORMATION 核对。
[基准](../../base/crates/nt/examples/notify_cost.rs)从已有文件名和文件状态开始，量到写完给程序的通知。
**128 件一批，写入通知每件从 655.2 降到 535.2 纳秒。** 没量系统把事件送来的时间、查盘、跨进程或应用刷新。
[B141①](../../BACKLOG.md#b141) 里系统忙时晚几秒甚至几分钟的问题仍在。

## 省掉了什么

- [Watcher::saw](../../base/crates/nt/src/notify.rs) 原先每批先复制事件和 UTF-16 名字，再按文件号找哪次改名只来了一半。
  这批没有改名、之前也没有改名等下文时，直接读传进来的事件。只要有一头在等，仍把它和这批合起来看。
  没配成对的事共用原来的处理，一批结束才核对有哪些名字要再看。删了又写回时，不能只看第一件。
- 程序来拿时，按已累计的记录长度一次预留输出。仍按四字节对齐算够不够放，最后一条写出去不补尾零。
  只按实际记录分配。缓冲区不够时仍给 STATUS_NOTIFY_ENUM_DIR 和空结果。
- 新的两项单测把 [WD/delete_then_write_back](../../tools/nt-answers/two-files/watched.windows-2025.txt) 和分两批来的改名连起来，
  在两头之间写另一个文件，还核对单字文件名刚好装下、溢出和下一批恢复。原有随机测试逐串核对通知还原的名单和盘上名单。

## 同机交替七轮

基线 2b6b7f32 工作树，notify.rs 的改前实现与该提交相同。x86_64 release 经 Rosetta，单线程，无窗口。
机器仍在日常使用，没有控制后台负载。测量期间本任务没有同时编译或跑别的测试。
每版先各跑一次预热，再按旧新、新旧交替顺序跑七对。每个数字是 32 轮 × 1024 个文件的总用时除以 32768，单位纳秒。
每轮从新名单开始，写入、删除、改名先列好旧名字。每批取一次，改名一件含原名和新名。
准备输入、建初始名单和比对在计时外。每批都核对状态和完整字节，含次序、名字、偏移、填充，14 次运行均通过。

| 每批件数 | 动作 | 改前中位数 | 改后中位数 | 耗时下降 |
|---:|---|---:|---:|---:|
| 1 | 新建 | 924.6 | 580.1 | 37.3% |
| 1 | 写入 | 942.0 | 591.6 | 37.2% |
| 1 | 删除 | 695.7 | 326.8 | 53.0% |
| 1 | 改名 | 2985.8 | 2867.5 | 4.0% |
| 128 | 新建 | 595.1 | 477.7 | 19.7% |
| 128 | 写入 | 655.2 | 535.2 | 18.3% |
| 128 | 删除 | 408.7 | 263.7 | 35.5% |
| 128 | 改名 | 2397.2 | 2384.5 | 0.5% |

改名仍走配对流程。单件第四轮改后 4710.0 纳秒，慢于改前的 2985.8，原因未明。128 件改名两组范围重叠，不能据此说改名提速。
没有单独测算两处改动各自的贡献，也没有测整台机器的内存占用。

### 每轮原数

| 件数 | 动作 | 版本 | 1 | 2 | 3 | 4 | 5 | 6 | 7 |
|---:|---|---|---:|---:|---:|---:|---:|---:|---:|
| 1 | 新建 | 前 | 932.9 | 905.2 | 921.5 | 940.0 | 927.9 | 924.6 | 902.4 |
| 1 | 新建 | 后 | 585.3 | 575.7 | 582.1 | 575.5 | 580.1 | 574.4 | 582.9 |
| 1 | 写入 | 前 | 942.0 | 930.5 | 945.9 | 961.0 | 966.9 | 919.6 | 926.7 |
| 1 | 写入 | 后 | 602.8 | 592.2 | 591.6 | 585.5 | 593.8 | 579.8 | 586.9 |
| 1 | 删除 | 前 | 690.1 | 687.4 | 698.8 | 696.9 | 698.3 | 695.7 | 686.8 |
| 1 | 删除 | 后 | 331.8 | 328.8 | 325.3 | 325.8 | 326.8 | 328.8 | 325.9 |
| 1 | 改名 | 前 | 2986.3 | 2979.6 | 2988.7 | 2985.8 | 2979.8 | 2940.8 | 3009.1 |
| 1 | 改名 | 后 | 2891.6 | 2869.2 | 2837.9 | 4710.0 | 2867.5 | 2836.6 | 2820.7 |
| 128 | 新建 | 前 | 606.3 | 594.7 | 610.5 | 591.9 | 595.9 | 595.1 | 593.2 |
| 128 | 新建 | 后 | 482.9 | 481.0 | 477.7 | 470.3 | 471.6 | 463.5 | 478.6 |
| 128 | 写入 | 前 | 653.2 | 657.2 | 658.0 | 655.2 | 650.6 | 652.9 | 660.9 |
| 128 | 写入 | 后 | 535.2 | 530.6 | 537.5 | 541.6 | 533.6 | 524.6 | 535.5 |
| 128 | 删除 | 前 | 413.2 | 405.5 | 416.3 | 417.5 | 408.6 | 408.7 | 407.8 |
| 128 | 删除 | 后 | 263.9 | 258.0 | 262.0 | 263.7 | 267.4 | 264.1 | 260.4 |
| 128 | 改名 | 前 | 2400.7 | 2384.6 | 2397.2 | 2380.5 | 2424.8 | 2376.1 | 2447.9 |
| 128 | 改名 | 后 | 2415.1 | 2401.0 | 2376.5 | 2407.4 | 2384.5 | 2364.0 | 2369.6 |

## 宿主还要验什么

沙盒内 aarch64 的 30 项宿主测试都在 `Watch::start` 返回 None 时停下。29 次是监看测试目录的准备步骤，一次是关请求的测试。
日志只给出 `watch.rs:845:77` 和 `watch.rs:726:93`，没有底层错误码。没有跑到通知内容核对，不能确认失败原因。
未接着跑 600 个目录合流或另一架构的宿主测试。要在能启用 FSEvents 的 Mac 上复测启动、合流、改名跨批和时间筛选。
仍待用 Windows 程序 [watchtime.c](../../tools/nt-answers/firefox/watchtime.c) 核对整条路径。

在仓库根运行下面一段。先编好再计时，宿主按两个组各限 55 秒。若要复核改前，在另一份基线源码里放入相同基准，分别编好两个版本再交替运行。

~~~bash
set -eu
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/notify.XXXXXX")
trap 'rm -r "$work"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work/tmp"
mkdir "$KEAINIE_HOME" "$TMPDIR"
cd base
cargo run --offline -j 3 --release --target x86_64-apple-darwin -p base-nt --example notify_cost
for cpu in aarch64 x86_64; do
  cargo test --offline -j 3 --target "$cpu-apple-darwin" -p base-nt --lib notify::tests -- --test-threads=1
  cargo test --offline -j 3 --target "$cpu-apple-darwin" -p base-host --lib --no-run --message-format=json > "$work/test.json"
  python3 - "$work/test.json" <<'PY'
import json, subprocess, sys
with open(sys.argv[1]) as info:
    test, = [row['executable'] for row in map(json.loads, info)
             if row.get('executable') and row['target']['name'] == 'base_host']
many = 'watch::tests::hundreds_of_folders_share_streams'
for group in [['watch::tests::', '--skip', many], ['--exact', many]]:
    subprocess.run([test, '--test-threads=1', *group], check=True, timeout=55)
PY
done
~~~
