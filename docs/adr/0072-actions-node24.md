# 0072 GitHub action 升到 Node 24 的大版本

- 日期：2026-12-11
- 状态：已采纳（自主决定；BACKLOG B73，顾问审查 50c2263 的建议）

## 背景
ADR 0071 把四个 action 钉在了 `@v4` 当时指向的提交上，它们的 action.yml 都写 `using: node20`。
我们自己的 CI 每次都有这条警告：「Node.js 20 is deprecated. The following actions target Node.js 20 but are being forced
to run on Node.js 24: actions/cache@v4, actions/checkout@v4」（a01e1a4 的 ci 和 smoke 作业注解）。
也就是说现在能过，靠的是在 Node 24 上运行声明 Node 20 的代码。顾问另外提到 GitHub 2026-09-23 的公告（运行器上已经没有 Node 20、
临时退回的开关也取消了）；那篇公告没有去读，上面这条 CI 警告已经够做决定。

## 核实
各个大版本最新标签的 action.yml（GitHub API 读的）：
- checkout：v5 起 node24（v5.1.0、v6.1.0、v7.0.1）。
- cache：v5 起 node24（v5.1.0、v6.1.0）。
- upload-artifact：v5.0.0 还是 node20，v6 起 node24（v6.0.0、v7.0.2）。
- download-artifact：v5、v6 还是 node20，v7 起 node24（v7.0.0、v8.0.2）。

各大版本 .0.0 的变更说明里和我们有关的：
- checkout v6：凭据存到单独的文件。我们全部 `persist-credentials: false`，不受影响。
  v7：不再允许 `pull_request_target`、`workflow_run` 检出 fork 的 PR（我们没用这两种触发）；改成 ESM。
- cache v5：只是 node24；v6：ESM。
- upload-artifact v6：node24；v7：可以不压缩直接上传单个文件（新参数 `archive`，默认还是压缩）、ESM。
- download-artifact v5：按 ID 下载单个产物时目录不再多一层（我们按名字下载，不受影响）；v7：node24；
  v8：哈希对不上默认报错（更安全）、不压缩的产物不解压、ESM。

## 决定
升到各自最新的版本，继续钉提交哈希：

| action | 版本 | 提交 |
|---|---|---|
| actions/checkout | v7.0.1 | 3d3c42e5aac5ba805825da76410c181273ba90b1 |
| actions/cache | v6.1.0 | 55cc8345863c7cc4c66a329aec7e433d2d1c52a9 |
| actions/upload-artifact | v7.0.2 | cf430e030ddbb5b0abf93d22962f4752f3646cd9 |
| actions/download-artifact | v8.0.2 | 9000827ccba6bdab643e8b6fd33ac0654aef8333 |

每个提交都用 `git ls-remote https://github.com/actions/<名字>.git refs/tags/<版本>`（取 `^{}` 后的提交）和
`gh api repos/actions/<名字>/commits/<版本>` 两边核对，一致；这个提交上的 action.yml 写 `using: node24`。
以后升级照这个办法核对，再改这张表。

## 验证
- actionlint 通过，workflow 里没有 v4 了。
- ci、smoke 推送后由 CI 验证（checkout、cache）；看 Node 20 的警告是否消失。
- Wine、DXMT 的构建作业（checkout、cache、upload-artifact 带源码包）手动运行一次 dxmt.yml 验证；
  发布作业（download-artifact v8）等下一次打标签发布（B72）时验证。

## 没做的
- Dependabot（只管 github-actions、每月一组、不自动合并）：在公开仓库里定期自动开 PR，是常设的自动化配置，等用户本人同意（NEEDS_YOU 4）。
