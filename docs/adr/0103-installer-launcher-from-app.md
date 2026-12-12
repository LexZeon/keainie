# 0103：在访达里双击安装包，装好后自动建 Mac 启动器（B60）

- 状态：已采纳（自主决定）
- 日期：2026-12-11
- 关联：BACKLOG B60、ADR 0055（Mac 启动器）、ADR 0079（--events）、post_install.rs（Codex 做的 `open --create-launcher`）

## 背景
`keainie open <安装包> --create-launcher` 早就能在安装成功后，为 Program Files 里唯一新增的窗口程序建 Mac 启动器
（新增了多个、或者是带反作弊提醒的程序就不建，交给 `keainie launcher create`）。可是大多数人是在访达里双击安装包的，
走的是 Keainie.app，它从来不加这个开关：装完以后启动台里什么都没有，用户得自己去环境的 C 盘里找程序。

## 决定
1. `keainie open` 的计划（`--dry-run --json`，MCP 的 open 也是它）多一个 `installer` 字段：.msi，或者程序文件认得出是安装程序
   （不算卸载程序）。判断和 post_install 用的是同一个 `Plan::is_installer`。
2. Keainie.app 预览计划后，是安装包才给 `keainie open` 加 `--create-launcher`；普通程序不加，免得输出窗口里多一句「未识别为安装包」。
3. 建好启动器时，`--events` 下多输出一行 `{"event":"launcher_created","app":"<App 的位置>"}`。Keainie.app 认到这一行
   （位置得是绝对路径）就弹一个提示：「装好了：某某」，写清楚启动器在哪、启动台和聚焦搜索里也有、按住 Option 双击可以先改设置，
   按钮「在访达里显示」。没建成（多个程序、装失败、用户取消安装）不弹，和以前一样。

## 实测
- Rust：`created_lines` 的测试（文字一行、事件一行，路径带中文和引号也是合法 JSON）、`plan_says_whether_it_installs`
  （.msi 是、.exe 和 .bat 不是，JSON 里有 `installer: true`）；实现前编译失败（缺函数、缺字段），实现后全部 278 个测试通过。
- Swift：job-output 测试加了 launcher_created 事件（带位置的认，没位置、相对位置的不认也不显示），实现前编译失败，实现后通过；
  整个 App 编译通过、没有警告。
- 本机用测试目录对一个 .msi 跑 `open --dry-run --json`：`installer` 是 true。
- 还没用真实安装包从访达里走一遍、看提示的样子：要先重装 Keainie.app，用户的 Steam 正开着它，等空闲时做。
