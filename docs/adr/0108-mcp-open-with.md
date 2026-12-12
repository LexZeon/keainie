# 0108：MCP 的 open 工具加 `with` 参数（B61c 的一半）

- 状态：已采纳（自主决定）
- 日期：2026-12-11
- 关联：ADR 0107（`keainie open <文件> --with <程序>`）、ADR 0062（.reg 要先预览再确认）

## 决定
1. MCP 的 `open` 工具加可选参数 `with`：用这个 Windows 程序（.exe、环境里的 .lnk）打开 `path` 指的文件，
   照样先 `open <path> --no-launch --json --with <程序>` 准备好环境，再 `open --events <path> --with <程序>` 在后台启动。
2. `with` 和 `path` 一样要是 Mac 上的完整路径、不能带 `..`；空的报错。
3. 带 `with` 时 `path` 是要打开的文件，不是要运行的东西：用记事本打开 .reg 只是打开，不走注册表导入的预览。
   所以 `confirm`、`env`、`sha256`（只给导入 .reg 用）不能和 `with` 一起用，错误里写明。
4. 参数说明里写清楚：文件所在的文件夹会映射成环境的盘符、一直留着，环境里的程序都能读写它，先告诉用户。
5. 剩下的一半（Keainie.app 里「用 Windows 程序打开…」）留在 B61c。

## 实测
- 新测试 `open_with_hands_a_file_to_a_program`（实现前失败）：两次调用的参数正确（中文、空格原样）；
  `.reg` 加 `with` 是启动不是预览；相对路径、`..`、空字符串、和 `confirm` 或 `env` 一起用都报错，而且什么都不运行。
- 改了假 Runner：只有不带 `--with` 时 `.reg` 才返回注册表预览，和真的命令行一致（带 `--with` 时计划是程序的）。
- 命令行这条路 ADR 0107 已经在真机上跑过（attrib 收到 `Y:\a b & c.txt`）。fmt、clippy、280 个测试、deny 通过。
