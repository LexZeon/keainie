# 合树后同一件待办有几种说法（B65）

[ADR 0007](../adr/0007-loop-process-files.md) 用待办交接，[ADR 0113](../adr/0113-handoff-docs-and-check-script.md) 把交接检查放进测试。
2026-12-28，起点 `038f0899`。第三批和第四批都合过重号，现树又有八组。
这次先在原表上跑[交接测试](../../crates/keainie/tests/handoff_docs.rs)，再逐号核对。只改文档和测试。

## 八组如何取舍

原表的未完成区有 104 行、95 个编号。按「编号、链接目标（含页内位置）」去重有 187 对。
合并后 95 行、95 个编号，原有的 187 对全在，新增 B153 的旧号题和 B201 的撤回记录。另 87 行逐字相同。

| 号 | 核对的记录 | 合并后还要注意 |
|---|---|---|
| B141 | [临时名重用](aside-reuse.md)和换流、删除交接各只在一行出现 | 两份都留。最后核对到改名之间仍有空当 |
| B142 | [首进程和子进程配置](configured.md)、合入范围 | 首进程已接，实际父子和程序坞还要验 |
| B153 | [隐藏端](hidden-stdio.md)、重新合入和[补问](questions-for-windows.md#conscreenb153) | 缺省句柄已接隐藏端。整屏读回、旧号改接另验，coninherit 仍记原 10/12 |
| B174 | [打印和拖出](print-folder.md)、[拖入稿清理](drop-cleanup.md) | 保留两项，强退待验 |
| B175 | [下载临时目录](web-download.md)和[交给 Windows 的临时稿](webview-files.md) | 两份稿子分开。交付替身通过，下载目录里的 data 被换掉仍待验 |
| B182 | 十开、[字体索引](../adr/0360-font-name-index.md)、登记脚本 | 三行取资料齐的。建树的堆申请峰值不能当十个进程的实占 |
| B183 | [时长](questions-for-windows.md#wtb183)和[工厂](questions-for-windows.md#xaml-补问) | 两组题都等真机 |
| B201 | [系统消息复查](sysmsg.md)、[0600](../../base/wine-patches/0600-kernelbase-sysmsg.patch) | 补丁新增 MessageId 1710 条。270 个 HRESULT 已撤，等真机核对 |

## 复现与范围

原表 aarch64 的输出节选如下。测试只列行号，不能用最后一行自动覆盖前面几行。

~~~text
BACKLOG.md 同一编号有多条记录，请核对各行再合并：{"B141": [51, 52], "B142": [53, 54], "B153": [62, 63], "B174": [88, 89], "B175": [91, 92], "B182": [97, 98, 99], "B183": [93, 96], "B201": [79, 80]}
test result: FAILED. 8 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
~~~

改后两架构交接测试各 9 过。在临时目录另编同一份测试，用两份空白 ADR、两份空白研究页和自造目录试了 11 例。
ADR 跳号、研究页多处引用、完成项合写各过。ADR 重号、倒序、错号、漏项、断链，研究漏项，待办跨区重号、断链各按预期报错。
比如完成项写「B9b、B9c」，表里又收了 B9c，报 `{"B9c": [2, 3]}`。

只认仓库现用的表格首列和顶层完成项。ADR 按[目录](../adr/README.md)的四位编号递增，允许留号。
相对链接只查文件，不查页内位置、外网、结论是否仍成立，也查不出整条待办被删。合树后在仓库根运行下段，不启动底座。

~~~bash
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
mkdir -p "$CARGO_TARGET_DIR"
KEAINIE_HOME=$(mktemp -d "$CARGO_TARGET_DIR/handoff.XXXXXX")
export KEAINIE_HOME
trap 'rmdir "$KEAINIE_HOME"' EXIT
for arch in x86_64 aarch64; do
    cargo test --offline -j 3 --target "$arch-apple-darwin" -p keainie --test handoff_docs --test compat_table
done
~~~
