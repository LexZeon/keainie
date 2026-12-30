# 文件面板答复排队时换了原件（B171，2026-12-28）

> 这里记录的是原分支的实测。本次合入和复测见第 1 批夜报。

[ADR 0350](../adr/0350-file-panels.md) 按 Apple NSSavePanel、NSOpenPanel 和微软 OPENFILENAMEW、OnFileOk 分工。面板在主线程上结束，Windows 线程还在派消息，取结果时才选盘符。选普通文件会共享整个所在目录，选目录只共享它本身。下面核对的是底座把哪一件交给程序，Windows 对话框的返回规则没改。

## 复查

原先排队时只存路径。换了文件，按盘符来回查名还是原路径。另存时只要父目录还在，空名变成有人用、已同意覆盖的文件换成另一份或消失，都能拿到保存名。选目录时同名换夹也会交付。把原文件硬链接到新目录，连文件号都没变，程序却能从新盘看到没选过的其他文件。

- 按 Apple stat(2)、fstatat(2)、link(2)，[面板完成通知](../../base/crates/host/src/cocoa/panels.rs)和替身都在交给通道前记设备号和文件号。[与拖入共用](../../base/crates/host/src/calls/file_drop/paths.rs)的记录分三种。普通文件记自己和父目录，目录记自己，空名记父目录。只查元数据，不预建文件。
- [取答复](../../base/crates/host/src/calls/panels.rs)时先比整批和盘符计划，新共享轮到建盘还要核对目录。保存只给父目录建盘，另核对末段。按程序拿到的名字顺查后再比整批。有变化就沿用取消分支。原地改字仍认作同一文件。重新选择会重新登记。

## 无窗口复现

在 5c064e6c 加本树已有改动上先写断言。aarch64 改前节选如下。

```text
---- calls::panels::tests::save_while_answer_waits stdout ----
  left: (true, true, true, true)
 right: (false, false, false, true)
---- calls::panels::tests::open_while_answer_waits stdout ----
  left: (true, true, true, true)
 right: (true, false, false, false)
test result: FAILED. 11 passed; 2 failed; 2 ignored; 0 measured; 801 filtered out; finished in 0.04s
```

第一组依次是新名被占、确认覆盖后移走、换成同长文件、重新选择。第二组是原地改字、多选末件被换、选中的目录被换、另存的父目录被换。true 表示交出路径，题目没有让程序真的覆盖文件。

另跑 panel_sequence。原有一个断链 Y 盘，单选后把同一文件硬链接到同名新目录。改前多建了 X 盘，交付和盘符数实得 `left: (true, 2)`，期望 `right: (false, 1)`。改后通过，再把这道题扩成两个盘外目录，第二件遇到上述变化，第一件也不能建盘。另测盘外保存名被占和直接调用 Rust 完成通知后排队期间占名。

## 改后和复测

宿主按 aarch64、x86_64 排。两边略过的 panel_sequence 和 first_hour_drop_cost 分别另跑，均通过。新题在宿主上模拟换名顺序。原分支两种位数的 54 题（004，未入本批）复测原有行为，实际调用配套 DLL，面板选择用替身，未在程序里制造换名。

```text
test calls::panels::tests::open_while_answer_waits ... ok
test calls::panels::tests::save_while_answer_waits ... ok
test cocoa::panels::queued_panel_answer ... ok
test result: ok. 33 passed; 0 failed; 2 ignored; 0 measured; 782 filtered out; finished in 0.11s
test result: ok. 34 passed; 0 failed; 2 ignored; 0 measured; 889 filtered out; finished in 0.16s
test calls::panels::tests::panel_sequence ... ok
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
x86_64 文件面板 54 项通过
i686 文件面板 54 项通过
```

在带 rt 的仓库根执行。沙盒外再跑，核对跨进程放句柄的提示消失。自动题仍限同进程。

```bash
set -eu
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_NET_OFFLINE=true KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/panel048.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home"
mkdir "$KEAINIE_HOME"
for arch in aarch64 x86_64; do
    bin=$(cd base && cargo test --locked -j 3 -p base-host --target "$arch-apple-darwin" --lib --no-run --message-format=json |
        python3 -c 'import json,sys; print(next(j["executable"] for j in map(json.loads,sys.stdin) if j.get("executable")))')
    "$bin" calls::panels:: cocoa::panels:: calls::file_drop:: --test-threads=1
    make -j 3 -f base/tests/panels.mk sequence BIN="$bin"
    "$bin" --ignored first_hour_drop_cost --test-threads=1
done

```

## 还没验到的

- 这次从 Rust 收到完成通知并取到文件号算起。面板里点替换到此之前、核对目录到建链接之间、最后核对到程序实际打开之间仍可能换名。盘符按 ADR 0350 保留，建到一半出错不会撤已建的盘。文件号复用可能认错，原地改内容不会触发取消。
- 未开真面板，未验云盘、跨进程和外接卷。主线程每件多查一次文件，普通文件和空名还查父目录，大批量和慢盘耗时未量。桌面另按 [ADR 0350 末节](../adr/0350-file-panels.md)手验，使用自制文档，核对重选、取消、短缓冲、焦点、云文件下载前后。微软接口的未决题仍见原提交 3f792b0d 的 docs/research/questions-for-windows.md 第 004 题。
