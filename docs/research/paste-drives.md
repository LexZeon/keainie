# 复制后换盘符再粘贴（B162）

> 以下是 70fc2c63 的原测记录。合入现树后的结果见第一批复测。

2026-12-28。微软 [DROPFILES](https://learn.microsoft.com/windows/win32/api/shlobj_core/ns-shlobj_core-dropfiles) 交的是文件路径。
[真 Windows 2025](../../tools/nt-answers/drives/windows-2025.tsv) 加盘、撤盘和撤盘后打开盘内文件的答案如下。

~~~text
Drives/added_type	3 bare=3 mask=1
Drives/removed_type	1 bare=1 mask=0
Drives/win_removed_inside	open=0 err=3 attributes=none err=3
~~~

[Window/clip_again、clip_child_text](../../tools/nt-answers/window/windows-2025.tsv) 分别答 `set=1` 和 `again=0`。
自己放的句柄留着，从别处拿来的句柄只在一次打开期间沿用。访达给的路径怎么换盘符按 [ADR 0340](../adr/0340-daily-names.md)
和 [0372](../adr/0372-first-hour-four.md)。[上次换盘复查](drive-changes.md)查了拖放和面板，粘贴走另一条路。

## 两次拿到旧名字的地方

1. [换成 Windows 路径](../../base/crates/host/src/calls/clipboard/paste.rs)。临时 C 盘放「一」，S 盘放「二」。
   换过一次名字后，撤掉 S，再把 S 指向也有「二」的另一个目录，最后把原目录挂到 T。每一步都用同一份访达路径换算。
   两个目录里「二」的内容分别是 `picked` 和 `other`。底座反查盘符和按名查属性都能命中上一秒的表，两次查到同一份旧文件也会放行。
2. [再打开剪贴板](../../base/crates/nt/src/clipboard.rs)。系统剪贴板的 changeCount 没变，程序关上再开，原来只放掉了句柄。
   已经换出的文件表还在，直接答 Ready，根本不再走第一步。只改第一处，旧表仍可在重新打开后交给程序。

aarch64 改前的第一组结果依次是撤盘仍交、换盘仍交、改答 T、盘符目录项数。第二组用上一次的内容号登记句柄，旧号仍能用。

~~~text
left: (true, true, false, 2)
right: (false, false, true, 2)
assertion failed: !c.keep_handle(CF_HDROP, serial, 10)
~~~

## 修复和边界

- 取访达文件表时整批先刷新一次盘符，再按原来的顺查逐项比。撤盘、同名换盘两步都整批拒绝，转挂以后给 `C:\一`、`T:\二`，顺序不变。粘贴不建盘。
- 从关闭到打开时，只让访达换来的 CF_HDROP 重新取数据。内部内容号换掉，剪贴板序号不动。仍开着又打开，继续用同一份。
  其他底座进程给的原始 DROPFILES、本程序放的句柄和文字缓存照旧。打开时只改记账，等索取时才在剪贴板锁外查盘。
- 初修后在关闭和重开之间补一次旧句柄登记，再取新内容，断言 `e.handle == 0` 失败。现在也把这个迟到的句柄交还给 user32 释放，重开后才到的旧数据和句柄不收。
- 刷新仍按 dosdevices 目录修改时间判断。时间戳没变、查完才换盘、同一次打开内已交出列表后再改名，都可能漏掉。没有给路径加锁，也没有验证同名换入时文件的身份。

## 实测

两架构宿主各过 21 项，NT 各过 23 项。另把撤盘、同名换盘、转挂三步连跑，x86_64、aarch64 各 10/10。独立命名板题只在 aarch64 编过。
手动计时另跑。未优化构建，每组 1000 次，取九组单次纳秒的中位数。
直接换算用内存盘符表。重开一项用临时 dosdevices 和 C 盘，预热一次后循环打开、取两项文件、关闭。
路径已在内存，未计 AppKit 读板、程序建句柄或打开文件。原版只取缓存，改后每次重开第一次取文件都查盘。没有量实际应用耗时。

| 架构 | 直接换算，改前 → 改后 | 重开取两项，改前 → 改后 |
|---|---:|---:|
| aarch64 | 61189 → 64869 | 124 → 68889 |
| x86_64 | 未量 → 72984 | 未量 → 76817 |

## 沙盒外复测

在 Mac 仓库根跑。前两条测试用临时目录和内存剪贴板规则，末条用独立命名板核对实际格式来回转换和延迟兑现，不读用户的剪贴板。
命名板题本身不换盘。另在测试机用访达复制两个共享目录里的文件，接收程序取过并关上剪贴板后，不再复制，
按上面顺序撤掉第二个盘、换成同名目录、把原目录另挂。每步重开取文件，前两步都不应取得列表，最后一步应能读回原件。

~~~bash
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/paste-drives.XXXXXX")
trap 'rm -r -- "${work:?}"' EXIT
export KEAINIE_HOME="$work/managed" TMPDIR="$work" KEAINIE_BASE_PASTEBOARD="paste-drives-${work##*/}"
mkdir "$KEAINIE_HOME"
cd base
for arch in aarch64 x86_64; do
    cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-host -p base-nt --lib pasted_files_ -- --test-threads=1
    cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-host --lib paste_cost -- --ignored --nocapture --test-threads=1
done
cargo test --offline --locked -j 3 --target aarch64-apple-darwin -p base-host --features named-board --test named_board
~~~
