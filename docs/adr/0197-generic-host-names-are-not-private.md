# ADR 0197：只由苹果通用名字组成的主机名不当隐私抹

- 状态：已采用
- 日期：2026-12-13

## 背景
- 2026-12-13 Mac 非正常重启以后，`hostname -s` 从带人名的那个变成了 `Mac`；电脑名、本地主机名没变。
- `keainie diagnose` 和 `scripts/bench.sh` 把用户名、全名、电脑名、主机名都当隐私抹掉（不分大小写）。主机名是 `Mac` 时：
  - `bench.sh --self-test` 失败：样例里的 `mac:` 也被抹了，`scripts/check.sh` 卡在第 4 步，什么都提交不了；
  - 诊断报告里每个单独的「Mac」都会变成 `<电脑名>`，报告看不懂了，而 `Mac` 这个词认不出是谁。

## 决定
- 主机名、电脑名只由苹果的通用名字组成的，不当隐私：
  - 至少一个带 mac 的型号词（`mac`、`imac`、`macbook`）；
  - 其余只能是型号词（`air`、`pro`、`mini`、`studio`）或者编号；
  - 例子：`Mac`、`MacBook-Pro-2`、`Mac mini (3)`（重名时系统会加编号）。
- 带着人名的照样抹，比如 `Alices-MacBook-Pro`、`Bob's Mac`。用户名、全名不走这条，照旧抹。
- Rust（`diagnose.rs` 的 `generic_host`）和 `bench.sh`（同名的 shell 函数）用同一条规则，各有测试。

## 结果
- `bench.sh --self-test` 在这台主机名是 `Mac` 的机器上过了。
- 诊断的测试 28 个全过，新加的一个：通用名字不抹、带人名的照抹。
