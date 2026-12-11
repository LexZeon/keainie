# 0054 批处理直接交给 Wine 运行，不自己拼 cmd /c

- 日期：2026-12-11
- 状态：已采纳（顾问审查 6a2a85c 指出的错误；修订 ADR 0053 里 .bat .cmd 的运行方式）

## 背景
ADR 0053 用 `cmd` 加参数 `/c`、`Z:\…\run.bat` 运行批处理。cmd 不带 `/s` 时有自己的引号规则：路径里有 `& ( ) ^ @` 这些字符时，
它会去掉最外层的引号；路径里没有空格时 Wine 本来就不加引号。两种情况下 `&` 都会被当成命令分隔符、`^` 被当成转义符。
本机复现（k5）：`a & b (1)\run.bat` 被拆成两条命令，都报「Can't recognize」；`x^y.bat` 变成找 `xy.bat`。

## 决定
批处理和 exe 一样，把 Mac 路径直接交给 Wine 运行。Wine 的 CreateProcess 发现不是 PE、扩展名是 .bat .cmd 时，
会改成运行 `%COMSPEC% /s/c "<原命令行>"`（看了 CrossOver 26.3.0 源码 `dlls/kernelbase/process.c` 的 `create_cmd_process`），
原命令行里的程序路径带引号，`/s` 让 cmd 只去掉最外层那对引号，路径原样保留。
.msi .chm 走 msiexec、hh，这两个程序自己解析参数，不受影响，不改。

同一次审查的另一点：.com 归在 exe 一类，但 DOS 的 .com 没有 MZ 头，`pe::inspect` 只会说「不是能识别的 Windows 程序」。
现在 .com 文件开头不是 MZ 时直接说明这是 DOS 程序、可以用 DOSBox 这类模拟器，和 exe 里 DOS 程序的说法一致。

## 实测（M2 Max，k5）
| 批处理 | 以前（cmd /c 路径） | 现在 |
|---|---|---|
| `a & b (1)/run.bat` | 拆成两条命令，没运行 | 运行，`%CD%` 是 `C:\special\a & b (1)`，标记文件写在旁边 |
| `100%/x.bat` | 碰巧能运行（没有叫 `/x.bat` 的变量） | 运行，当前目录对 |
| `x^y.bat` | 找 `xy.bat`，没运行 | 运行，`%~nx0` 是 `x^y.bat` |
测试脚本里的 echo 都加了引号：不加引号的 `echo %CD%` 在路径带 `&` 时，在真 Windows 上也会出错，那是脚本自己的问题。
4 字节的 DOS `.com`：`open --dry-run` 说明是 DOS 程序。
