# 0029 新环境用不带参数的 wineboot 初始化，不再等会话结束

- 日期：2026-12-11
- 状态：已采纳（自主决定）；取代 `env create` 末尾等 wineserver 退出的做法

## 背景
新环境建好后马上运行程序，第一次用到 RPC 服务（网页控件、COM）要多等 40 秒。以前的绕法是 `env create`
最后等 wineserver 退出（多 7 秒）。查下来根本原因是 `wine wineboot --init` 在新环境上跑了两次 wineboot：
ntdll 自动初始化一次，命令行要的 `--init` 又一次，第二次又启动了一个 services.exe；两个服务管理器同时接请求，
服务的启动确认送错地方，等到超时（docs/research/mono-gecko.md）。

## 决定
- `env create` 运行不带参数的 `wineboot`：环境由 ntdll 自动初始化一次，只有一个服务管理器。
- 去掉末尾等 wineserver 退出那一步。
- 不改 Wine：这是调用方式的问题，Keainie Wine 和官方构建都适用。

## 后果
- `env create` 从 14～16 秒降到约 7 秒；建好后马上运行不会再撞上 40 秒。
- 建出来的环境和以前一样（文件数、注册表项数相同）。
- 以后要在已经初始化过的环境上再做初始化，也不要用 `wineboot --init`，用 `wineboot -u`（只更新，不启动第二个服务管理器）。
