# 0079：启动程序时输出机器可读的事件行，不再匹配中文提示

- 状态：已采纳
- 日期：2026-12-11
- 关联：B63（顾问审查 B50b）、ADR 0038（MCP 包装命令行）、ADR 0051（Keainie.app）、ADR 0078（`--`）

## 背景
Keainie.app 和 MCP 都在 keainie 的输出里找中文「已启动（」来判断程序已经起来了（进度窗口收起、MCP 返回 running）。
给人看的提示一改措辞，或者以后翻译成别的语言，这两处就会悄悄失灵。

## 决定
1. `keainie run` 和 `keainie open` 加 `--events`：程序启动后，在给人看的那行之后再输出一行
   `{"event":"launched","pid":…,"graphics":"…","log":"…"}`。一行一个 JSON 对象，`event` 是事件名，其他字段以后可以加。
   输出后马上 flush，接在管道上的 Keainie.app 和 MCP 不用等程序结束。
2. `--events` 和 `--json` 一样是 keainie 自己的参数，要放在 `--` 以前（ADR 0078）。只有 run、open 认它，别的命令带了报错。
3. Keainie.app 用 `open --events` 启动。能解析成 JSON、带 `event` 的行不显示在进度窗口里；`launched` 收起进度窗口。
   MCP 的 run、open 工具也带 `--events`，只认单独一行、`event` 为 `launched` 的 JSON 对象。
   程序自己的输出写在程序的日志里，不在这里，所以程序打印同样的文字也冒充不了。
4. 不带 `--events` 时输出和以前一样。

## 实测
- 单元测试：`--events` 的解析（`--` 以后的交给程序）、事件行是单行 JSON；MCP 只认整行的 launched 事件，
  中文提示、夹在句子里的、别的事件都不算；MCP 生成的命令带 `--events`。
- 本机测试环境：`keainie run --events fsprobe cmd.exe -- /c echo hi` 输出事件行；真的 `keainie mcp` 调 run 工具，
  返回 `exit_code 0`，参数 `--json` 也交到了程序手里。
- Keainie.app：用它打开测试环境里的程序，程序启动、进度窗口收起、程序结束后 Keainie 自己退出（窗口收起得快，没截到图）。
