# 0003 用补丁 WINEDLLPATH_PREPEND 按环境启用 DXMT

- 日期：2026-12-11
- 状态：已采纳（自主决定）

## 背景
DXMT 发布包的 DLL 按 Wine builtin 方式构建，同名的 d3d11/dxgi 只能二选一。这版 Wine 先搜自己的目录，再搜 `WINEDLLPATH`，
所以环境变量换不掉内置 DLL。备选方案：直接覆盖运行时里的 DLL（所有环境一起变，没法按游戏选后端）；
改 DLL 的 builtin 标记再当 native 加载（改第三方二进制，风险大）。

## 决定
给 ntdll 加一个很小的补丁（`patches/wine/0001`，LGPL-2.1-or-later）：新环境变量 `WINEDLLPATH_PREPEND`，列出的目录排在 Wine 自带目录前面。
环境选 DXMT 时设置它，再把 `winemetal.dll` 放进环境的 system32/syswow64。

## 后果
每个环境可以独立选图形后端，运行时本身不变。补丁要随 CrossOver 版本维护；以后可以考虑提交上游。
