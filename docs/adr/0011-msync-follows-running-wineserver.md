# 0011 msync 跟随正在运行的 wineserver（Wine 补丁 0002）

- 日期：2026-12-11
- 状态：已采纳（自主决定）

## 背景
CrossOver 的 msync 要求进程和 wineserver 的 `WINEMSYNC` 一致。不一致时进程在启动阶段直接 `exit(1)`：
想用 msync 但服务端没开，报 `Failed bootstrap_look_up`；没开但服务端开了，报 `Server is running with WINEMSYNC`。
Keainie 默认 `WINEDEBUG=-all`，这两条都看不到，用户只能看到「程序退出码 1」和一个空日志。
实际触发方式：用户在终端里对同一个环境跑过 `wine` 命令（没带 `WINEMSYNC`），留下的 wineserver 还没退出，接着用 Keainie 启动游戏。

## 考虑过的做法
1. Keainie 启动前检查有没有 wineserver 在跑、它开没开 msync：要读别的进程的环境变量或者调 Mach 接口，复杂而且有竞态。
2. 启动失败后看日志重试：默认日志是空的，还得改 `WINEDEBUG`；重试也会让程序启动两次。
3. **在 Wine 里修**：服务端运行起来以后同步方式就改不了，所以让进程跟随服务端。`msync_init()` 在进程做任何同步调用之前执行，
   在这里切换是安全的。用 `get_inproc_alert_fd` 判断服务端开没开 msync，原代码在另一个方向上也是这么判断的。

选 3。

## 决定
新增 `patches/wine/0002-ntdll-follow-wineserver-msync-mode.patch`（LGPL-2.1-or-later）：
- 进程想用 msync、服务端没开：这个进程改用服务端同步，stderr 打印一行说明。
- 进程没开、服务端开了：这个进程也开 msync，打印一行说明。
- 两边一致时，代码路径和原来一样。

## 结果（本机实测）
`tools/wine-checks/msync-mismatch.sh`（服务端用 `wineserver -p` 常驻，四种组合各跑一次 `cmd /c echo`）：

| 服务端 / 进程 | 改动前 | 改动后 |
|---|---|---|
| 不开 / 不开 | 0 | 0 |
| 不开 / 开 | **1** | 0，打印「this process uses server synchronization」 |
| 开 / 不开 | **1** | 0，打印「enabling msync for this process too」 |
| 开 / 开 | 0 | 0 |

原来的场景（先跑一个不带 msync 的 `wine reg query`，紧接着 `keainie run`）：改动前 4 次全部失败，改动后 4 次全部成功。

性能（正常路径，两边都开 msync），D3D11 探针离屏 fps，新旧 ntdll.so 交替各跑 3 次：
旧 11404 / 11008 / 11362（平均 11258），新 11584 / 11349 / 11445（平均 11459），没有变慢。

## 后果
- 自建 Keainie Wine 需要重新构建才带上这个补丁；本机已经增量重编（8 秒）。CI 和以后的预编译版本会自动带上。
- 这一轮的离屏 fps（新旧都在 11000～11600）比上一轮的基准（约 11800）低几个百分点，旧版也一样低，说明不同时段之间有波动。
  比较性能时要在同一时段里交替跑新旧版本（见 ADR 0010）。
