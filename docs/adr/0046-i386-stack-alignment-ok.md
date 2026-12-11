# 0046 32 位部分不加 -mstackrealign：栈对齐已经实测没问题

- 日期：2026-12-11
- 状态：已采纳（自主决定，顾问风险 3a）

## 背景
ADR 0023 让 Keainie Wine 的 32 位部分用 SSE 做浮点。顾问指出：MSVC 编的老游戏调用 Wine 的 DLL 时栈只保证 4 字节对齐，
如果有函数默认 16 字节对齐并用 movaps 访问栈，会崩；我们的探针是 mingw 编的，测不出来。建议出问题就加 `-mstackrealign`。

## 决定
- 不加 `-mstackrealign`：Wine 的构建本来就带 `-mpreferred-stack-boundary=2`，GCC 会在需要时自己对齐栈；
  702 个 32 位文件扫描没有一个漏对齐的；故意歪着栈调用 msvcrt、ucrtbase、msvcr100、d3dx9 和 D3D9 设备的方法全部正常；
  而且 Rosetta 2 对没对齐的 SSE 访问不报错（docs/research/stack-alignment.md）。
- 留下两个工具，换编译参数或换转译器（B18）时重测：`tools/stack-probe`（加进 smoke.sh 的必过项和图形探针）、
  `tools/wine-checks/stack-align-scan.py`。

## 后果
- 构建不变，没有性能损失（`-mstackrealign` 会让每个函数都多几条指令）。
- 冒烟测试多两项，各约 1～2 秒。
