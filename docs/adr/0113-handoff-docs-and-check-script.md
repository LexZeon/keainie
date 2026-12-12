# 0113：接手用的 llms.txt、docs/ai-loop.md、PR 模板和一键检查 scripts/check.sh（不用 justfile）（B65）

- 状态：已采用（自主决定）
- 日期：2026-12-11
- 关联：B65（顾问 6）、ADR 0045（优先级）、0048（CLAUDE.md）、0104（Swift 测试进 CI）

## 背景
B65 要让别人（人或 agent）更容易接手：一份总目录、自主开发循环的写法、提交前一条命令跑完所有检查、PR 模板。
提交前的检查原来只写在 AGENTS.md 里，要自己一条条敲；CI 跑的脚本自测、shellcheck、actionlint 也容易漏。

## 决定
1. `scripts/check.sh`：依次跑 CI 里的检查（变量后紧跟中文的检查、bench.sh 和三个安装打包脚本的自测、fmt、clippy、test、
   deny、Swift 测试），再加 shellcheck（警告以上，zsh 脚本不查）和 actionlint；哪一步失败停在哪一步，没装的工具说怎么装并跳过。
   本机实测 12 步全部通过，约 15 秒（编译是热的）；临时加一个违反规则的脚本，停在第 1 步、退出码 1。
2. 不用 justfile：要多装一个 `just`，而这里只有一条命令要记，脚本就够了。
3. `llms.txt`（按 llmstxt.org 的格式：标题、一句话介绍、按节列链接）、`docs/ai-loop.md`（一轮怎么做、什么时候找用户、
   本机测试的规矩，不写会话编号这类个人信息）、`.github/pull_request_template.md`（改了什么、为什么、怎么验证、提交前清单）。
   AGENTS.md 的开发约定改成「提交前跑 scripts/check.sh」，并指向这两份文件。
4. 测试 `crates/keainie/tests/handoff_docs.rs`：llms.txt 的格式、llms.txt 和 ai-loop.md 里的相对链接都指向真实存在的文件
   （NEEDS_YOU.md 不进 git，只写名字不加链接）、PR 模板、AGENTS.md、ai-loop.md 都指向 scripts/check.sh、它能直接运行。
   先写测试、看它失败（3 项），再写文件。
5. 顺手修了 `scripts/build-wine.sh` 里原有的 shellcheck 警告 SC2337：`otool | grep -q` 在 pipefail 下，grep 提前退出会让
   otool 收到 SIGPIPE、整条管道算失败，改成 `grep -q … < <(otool …)`。

## 后果
- 提交前一条命令；CI 不变（它本来就跑这些）。
- 文档里的链接坏了，测试会失败。
