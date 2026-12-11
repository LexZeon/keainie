# 0041 换运行时不能换用户目录：CrossOver 系和官方 Wine 之间不让换

- 日期：2026-12-11
- 状态：已采纳（自主决定）

## 背景
Windows 用户目录 `C:\users\<名字>` 跟着 `GetUserNameW` 走，各运行时给的名字不一样：
- CrossOver 系（Keainie Wine k1～k3、CrossOver）固定是 crossover（Hack 12735）；
- 带补丁 0005 的 Keainie Wine（k5 起）按环境设（新环境是 user，ADR 0039）；
- 官方 Wine 用 Mac 的用户名（ntdll 取 `$USER`，没有就取 `getpwuid`）。

名字一变，wineboot 就另建一个用户目录，`USERPROFILE`、`APPDATA` 都指过去，原来的存档、设置、游戏平台的登录状态都找不到
（B45 实测：k3 环境换到 wine-stable 后多了 `C:\users\lexzeon`）。以前 `env set --runtime` 不管这个。

## 决定
- `env set --runtime` 换之前比较两个名字：环境现在的用户目录（`system.reg` 里 wineboot 写的 `ProfileImagePath`，
  按 wineserver 的转义规则解开，中文名也对）和换过去以后会用的名字（运行时带补丁 0005 且环境设了用户名，就是那个名字；
  CrossOver 系是 crossover；否则是 `$USER`）。不一样就拒绝，什么都不改。大小写不算（Windows 路径不分大小写）。
- 运行时是不是 CrossOver 系，按 advapi32.dll 里有没有 `CX_REPORT_REAL_USERNAME` 判断（`features.crossover_user`）。
- 读不到现在的名字（还没初始化）、算不出以后的名字时不拦。
- `doctor` 的 `runtime-current` 把这种环境单独列出来：不能换，要用新运行时就新建环境；不再建议它们换。
- 不做自动搬目录、改注册表：程序在注册表、配置文件里存的绝对路径改不全，搬了反而更难查。

## 后果
- 实测：k3 环境换到 wine-stable、wine-stable 环境换到 k3 都被拒绝（退出码 1，配置不变，用户目录没多出来）；
  k3 环境换到 k2 照常。
- 本机的 gstoff（官方 Wine）以后只能留在官方 Wine 上，doctor 照实说。
- 以前用 `--username` 建的 k5 环境换到 k1～k3 本来就被 ADR 0039 的检查拒绝，这里的检查也会拒绝，两个都留着（报错说得更具体）。
