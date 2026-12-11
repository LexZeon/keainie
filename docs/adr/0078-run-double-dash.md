# 0078：`keainie run` 用 `--` 隔开程序的参数

- 状态：已采纳
- 日期：2026-12-11
- 关联：B64（顾问 4）、ADR 0038（MCP 包装命令行）、ADR 0055（Mac 启动器）、ADR 0069（Steam 游戏的启动器）

## 背景
keainie 的命令行把所有位置上的 `--json` 都当成自己的参数。`keainie run <环境> <程序> --json` 里的 `--json`
本来是给程序的，却被 keainie 吞掉，程序收不到。MCP 的 `run` 工具因此只能拒绝带 `--json` 的参数（ADR 0038）。

## 决定
1. 第一个 `--` 以前是 keainie 自己的参数（`--json` 放在哪儿都行，和以前一样）。`--` 以后的参数原样交给程序，
   `--json`、第二个 `--` 也一样。程序要收到一个字面的 `--`，就写 `-- --`。
2. 只有 `run` 认 `--`，别的命令带 `--` 时报错说明，不悄悄忽略。
3. 不带 `--` 的旧写法照常能用：`keainie run <环境> <程序> -windowed` 和以前一样。唯一变化是以前会交给程序的
   第一个 `--`，现在当成分隔符。
4. Keainie 自己生成的命令都在程序参数前加 `--`：MCP 的 `run` 工具（不再拒绝 `--json`），以及启动器脚本，
   包括 Steam 游戏的 `steam.exe -- steam://rungameid/<appid>`。已有的启动器用 `keainie launcher update` 换新脚本，
   旧脚本不带 `--`，照常能用。

## 实测
- 单元测试：参数拆分（有没有 `--`、`--` 前后的 `--json`、第二个 `--`）；MCP 生成 `run … -- -windowed`；
  启动器和 Steam 同步生成的脚本带 `--`。
- 本机：测试环境里 `keainie run fsprobe cmd.exe -- /c echo got --json -- end`，日志里程序输出 `got --json -- end`；
  `keainie env list -- x` 报错说明。
