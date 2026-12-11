# Mono（.NET）和 Gecko（网页控件）（B4，2026-12-11 实测）

本机：M2 Max，macOS 27.2.1。运行时：官方 wine-stable-11.0_1；Keainie Wine（CrossOver 26.3.0 源码自建，本地构建）。

## Wine 要哪个版本、从哪里找

- 版本写在 Wine 源码里：`dlls/mscoree/mscoree_private.h` 的 `WINE_MONO_VERSION`（10.4.1），`dlls/appwiz.cpl/addons.c` 的
  `GECKO_VERSION`（2.47.4）。两个运行时要求的版本相同。编译后，安装包文件名以 UTF-16 字符串留在 `appwiz.cpl` 里
  （`wine-mono-10.4.1-x86.msi`、`wine-gecko-2.47.4-x86_64.msi`），Keainie 从这里读出要求的版本（features.rs）。
- Wine 先找已解包的目录：`<datadir>/mono/wine-mono-<版本>`、`<datadir>/gecko/wine-gecko-<版本>-<x86|x86_64>`；
  找不到才去找 MSI，再找不到就**弹窗问要不要下载**，没人点就一直卡着。
- **官方 macOS 构建（Gcenx）已经带了解包好的这两个目录**（`share/wine/mono` 89 MB、`share/wine/gecko` 207 MB），
  版本正好是 Wine 要求的。所以不需要另外从 WineHQ 下载 MSI（BACKLOG 原计划），也不用新的钉死版本。
- Keainie Wine 发布包不带它们（和依赖库一样不重新分发第三方组件，ADR 0012），安装时从钉死的官方构建复制（APFS 上是克隆，不占额外空间）。

## 实测

探针（tools/，MIT）：
- `tools/dotnet-probe`：C# 控制台程序，用 Mono 自带的 C# 编译器在 Wine 里编译（编译器本身也是 .NET 程序，5.5 秒）。
  做 LINQ、线程池、反射、文件读写。
- `tools/mshtml-probe`：C 程序，创建 HTML 文档对象，写入 HTML，读回正文和元素数。64 位和 32 位各一个。
  （先试过 VBScript 的 `CreateObject("htmlfile")`，但 Wine 的 cscript 出错时什么都不报、退出码还是 0，没法判定结果。）

| 情形 | .NET | 网页控件 64 位 | 网页控件 32 位 |
|---|---|---|---|
| 禁用（改动前） | 起不来 | `CoCreateInstance` 失败 0x80070005 | 同左 |
| 官方运行时，新环境 | RESULT ok | ok（3/3） | ok（3/3） |
| 官方运行时，旧环境不补做设置 | RESULT ok | 结果对，但**退出时崩溃**（读 0x198） | — |
| 官方运行时，旧环境补跑 `wineboot -u` 后 | RESULT ok | ok（3/3） | ok（3/3） |
| Keainie Wine，新环境 / 旧环境（dx）升级后 | RESULT ok | ok | ok |

所以旧环境要补跑一次 `wineboot -u`（环境设置第 2 版，约 5～10 秒，只做一次）。

## 新环境第一次用网页控件慢 40 秒（只在 Keainie Wine 上）

- 现象：Keainie Wine 新建环境后马上运行网页控件探针，要 41.5 秒（3/3 复现）；官方运行时 1.1 秒。之后每次都正常。
- 带时间戳的日志：桌面进程 `explorer.exe /desktop` 调 `start_rpcss`，等 40 秒后报 `Failed to start RpcSs service`，
  探针在等桌面就绪。关掉 msync 照样 41.5 秒，和 msync 无关。
- 建完环境等 10 秒再跑，只要 2.5 秒。初始化留下的后台进程（桌面、服务等）还要约 7 秒才退出，新程序在这段时间里启动就会撞上。
  正常运行完一个程序后马上再运行，没有这个问题。
- 两种收尾办法：主动结束会话（`wineboot --end-session --shutdown`）要 85 秒，不可取；等 wineserver 自然退出（`wineserver -w`）6.8 秒。
- 做法：`env create` 最后等 wineserver 退出。

| | 改动前 | 改动后 |
|---|---|---|
| `env create`（官方运行时，交替各 3 次） | 6.1～6.4 秒 | 只启用 Mono/Gecko：7.2 秒；加上等待：15.4～16.2 秒 |
| `env create`（Keainie Wine） | — | 14.1～14.3 秒 |
| Keainie Wine 新环境第一次用网页控件 | 41.5 秒 | 2.5 秒（3/3） |
| 旧环境第一次运行（补做设置） | — | 多 5～7 秒，只一次 |
| DXMT D3D11 离屏吞吐量（Keainie Wine，tz1） | 64 位 11803 / 32 位 11281（B15） | 11802 / 10913，RESULT ok |

根本原因（CrossOver 的服务管理在会话收尾时不接受启动服务？）还没查清，记在 BACKLOG B20。
