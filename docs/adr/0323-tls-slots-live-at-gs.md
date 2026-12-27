# 0323 线程本地存储的格子直接放在 gs 里，对着的 pthread 键先占住

- 日期：2026-12-26
- 状态：已采纳
- 相关：[0128](0128-swap-gs-slots-on-every-crossing.md)（进出 Windows 时换 gs 里的几格）

## 背景
`TlsAlloc`、`TlsSetValue` 的值放在线程数据块（TEB）里：头 64 格从 0x1480 起，后面 1024 格在 0x1780 指着的那一块。
在 Windows 上 gs 就指着 TEB，有的程序不叫 `TlsGetValue`，自己从 gs 读写：

- Mono 编出来的代码（开源的 mono/mini/mini-amd64.c，`mono_amd64_emit_tls_get`），用 Mono 的 Unity 游戏都靠它；
- Go 的运行时（runtime/sys_windows_amd64.s，`wintls`）自己往里写。

在 Mac 上 gs 指着系统自己的线程数据，底座只换八格（ADR 0128），这一片没有铺。Unity 的游戏读到 0，出错；处理错误的代码又读到 0，
一层套一层把栈用光，开门几秒就没了（退出码 134）。量过的两款（Muck、Helltaker）停在同一处。

## 决定
- **以 gs 里的为准，TEB 里留一份**：kernelbase 的 `TlsAlloc`、`TlsSetValue` 两处都写，`TlsGetValue` 从 gs 读（补丁 0060）。
  程序自己写进 gs 的，`TlsGetValue` 就读得到。
- **进出 Windows 时不换**：0x1480 到 0x1680、0x1780 在 Mac 上是 pthread 的 656 到 719 号和 752 号键，Mac 自己的库平时用不到这么后面。
  头一条线程进 Windows 以前把它们占住（公开的 `pthread_key_create`，55 微秒，只做一次），别人就拿不到；没有收尾函数，线程结束时系统不碰里面的值。
- **新线程一开始清零**，`TlsFree` 时每条在跑的线程里那一格也清零（`ThreadZeroTlsCell`）。

## 没选的
- 放进每次系统调用都换的那几格：多换 65 格，每次系统调用都要付。
- 像 CrossOver 那样把头 64 格先占满，让程序只拿到后面的：真 Windows 给的头几格小于 64，Go 的运行时就要这样的。

## 怎么知道对
`tools/nt-answers/gstls.c`：24 行，和真 Windows 2025 一字不差（改以前 12 行不同）。Muck、Helltaker 开到主菜单，画面、按钮、退出都对。
不经 gs、拿着 TEB 的指针直接改 `TlsSlots` 的，`TlsGetValue` 读不到；没见过这样的程序。
