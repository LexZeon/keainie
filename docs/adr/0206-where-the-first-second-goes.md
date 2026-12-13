# ADR 0206：Wine 第一次打开的 1 秒花在哪（B112 的 Wine 那一半）

- 状态：已采用（量完；选了第 1 条，下一个主线轮做）
- 日期：2026-12-13
- 靠的是：第一性 1（让用户第一次打开早点到）、第一性 3（先量）

## 背景
- B112：启动更快。Keainie 自己那一半做完了（ADR 0155、0159，arm64 上 `keainie run` 只多约 7 毫秒），Wine 那一半等 Rosetta。
- ADR 0204 改好量法以后：Wine 第一次打开（wineserver 没在跑）约 1023 毫秒，wineserver 在跑时约 80 毫秒。
- 这一轮本来是主线的中文候选窗口，屏幕锁着（`ioreg` 有 `CGSSessionScreenIsLocked`），送不了按键，照攻坚手册改做不用屏幕的这一项。

## 量了什么（2026-12-13，k7、测试环境 `k7probe`，`bench.exe start` 进 main 就退出，输出写文件）
- `keainie run` 和直接 `wine`（Keainie 默认的 `WINEMSYNC=1`、`WINEDEBUG=-all,err+all`）交替 7 轮（`tools/base-bench/startup.py`）：

  | | `keainie run` | 直接 `wine` |
  |---|---|---|
  | wineserver 在跑 | 78 毫秒（77～137） | 81（74～90） |
  | wineserver 没在跑 | 1033（1025～1084） | 1023（1005～1068） |

  **Keainie 自己在真 Wine 上也几乎不多花**（差在两边的范围里；**后来**：等法改对以后是多约 9～14 毫秒，见下面「后来：量法」）。剩下的 1 秒都是 Wine 的。
- 冷启动一次，`WINEDEBUG=+timestamp,+loaddll,+process`（毫秒，从第一行算）：

  | 时刻 | 谁 | 做什么 |
  |---|---|---|
  | 0 | 程序的加载 | 发现这个前缀的 wineserver 是新起的，先起 `wineboot.exe --init`，等它 |
  | 28～73 | wineboot | 起 `services.exe`，等它说「起好了」 |
  | 104～719 | services | 一个接一个起开机自动启动的服务：winedevice（驱动）、plugplay（设备）、svchost、又一个 winedevice，每个都等它起来 |
  | 864 | wineboot | 做完，通知程序 |
  | **873** | 程序 | **这时才装上 `bench.exe`** |
  | 895 | 程序 | 退出 |

  对着 Wine 的源码看顺序（只当线索，ADR 0201）：`dlls/ntdll/unix/env.c` 的 `run_wineboot` 起 wineboot 等事件；
  `programs/wineboot/wineboot.c` 的 `start_services_process` 等 services 的 `SVCCTL_STARTED_EVENT`；
  `programs/services/services.c` 先 `scmdatabase_autostart_services` 把自动启动的服务挨个起完，才 `SetEvent(started_event)`。
- 热着的时候这几个后台进程占的内存（RSS）：wineserver 19 MB、services 12、plugplay 18、svchost 11、两个 winedevice 14、23，**合计约 97 MB**。
- Wine 默认最后一个程序退出后 wineserver 再留 3 秒左右（ADR 0204 等管道多出来的约 3.5 秒就是它）：3 秒内再打开是热的。

## 路子（还没定，按风险从小到大）
1. **退出后多留一会儿**：Keainie 起程序前，这个前缀没有 wineserver 时先起 `wineserver -p <秒>`，退出后多留几十秒；这段时间里再打开是 80 毫秒。
   代价：这段时间多占约 97 MB、活动监视器里看得到 Wine 的进程；要换运行时、改环境的操作得先停掉它（Keainie 已经有 `wineserver -k` 的地方要都对上）。
   这是改默认，先问顾问，用户在意的话做成设置。
2. **有更早的信号时先热起来**：比如 Keainie 的窗口打开、用户选中一个环境。现在双击 exe、点启动图标就是最早的信号，没有更早的，先不做。
3. **改 Wine，让程序不等所有服务**：services 先说「起好了」再起服务，或者服务并着起。风险：程序可能在管盘符的驱动（winedevice 里的 mountmgr）、
   管设备的 plugplay 起来以前就问，答案会不一样。要先有公开文档或真 Windows 的实测说「程序不等这些」，再写补丁、出题；进 k8 前要量。
   Wine 的 services 认 `DelayedAutoStart`（文档「SERVICE_DELAYED_AUTO_START_INFO」，开机后过一阵再起），但这几个都不能晚 2 分钟才起。

## 后来：量法（ADR 0207）
- 上表是 Python 3.9 限时等退出量的，每次多 15～35 毫秒、把两边的差盖住了。改成线程里阻塞等（`tools/base-bench/timing.py`）重量 7 轮：wineserver 在跑时 `keainie run` 68 毫秒（68～104）、直接 `wine` 59（59～62）；没在跑时 1026（1018～1034）、1012（1007～1014）。
- 所以 `keainie run` 在真 Wine 上多约 9～14 毫秒（ADR 0159 在 arm64 上约 7）；1 秒里约 870 毫秒等服务那张时间表是 Wine 自己的时间戳，不受影响。

## 后来：选第 1 条，留 30 秒（2026-12-13 15:15，顾问的意见，我定）
- 顾问的理由：游戏本身加载几十秒，第一次打开的 1 秒不是大头；常碰到的是「启动器关掉马上开游戏」「崩了马上重开」「安装程序一个接一个」，30 秒都盖得住。
  Wine 自己默认也留几秒，只是留得久一点；不常驻（用户没要「一直有个后台程序」）。
- 下一个主线轮做，条件：
  1. 留着的时候，这个环境换运行时、改设置、被删掉，或者用户退出 Keainie.app，都先 `wineserver -k`，补测试；
  2. 量留着那 30 秒的空闲开销：wineserver 和几个服务的 CPU 占用、每秒唤醒次数（`top -l`、`ps`，不用 sudo），内存约 97 MB 一起记；
  3. 给开关（环境变量或设置），0 是照旧不留；README 写清楚活动监视器里会看到它待一会儿。
- 第 3 条（改 Wine 让程序不等所有服务）先不动。

## 后果
- B112 的状态改成「量完，Wine 那一半的路子待定」，第 1 条路先问顾问。
- 屏幕不锁时，主线照旧回到中文候选窗口（B95，custom 模式两次组字、按键到上屏的时间）。
