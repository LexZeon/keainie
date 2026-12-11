# 0039 Windows 用户名按环境设：新环境用 user，旧环境保持 crossover

- 日期：2026-12-11
- 状态：已采纳（自主决定）

## 背景
CrossOver 把每个环境的 Windows 用户名都写死成 crossover（Hack 12735）：advapi32 的 `GetUserNameA/W` 直接返回它，
shell32 展开 `%USERPROFILE%` 时也直接拼 `C:\users\crossover`。游戏和启动器会显示、上报这个名字，
它是另一家公司的产品名，不该出现在 Keainie 里。但已有环境的存档、设置都在 `C:\users\crossover` 下，
直接改名会让它们找不到（B33 重新估计，STATUS）。

## 决定
- Keainie Wine 加补丁 0005（patches/wine/，LGPL）：`GetUserNameA/W` 返回环境变量 `KEAINIE_USERNAME` 里的名字，
  名字不符合 Windows 账户名规则（1～20 个字符，没有控制字符和 `"/\[]:;|=,+*?<>@`，不以 `.` 结尾）或没设时还是 crossover；
  shell32 改成问 `GetUserNameW`，不再写死。wineboot 每个会话开始时按它写 `USERNAME`、`USERPROFILE`，所以都跟着变。
- 环境配置加 `username`（建环境时定，以后不改）。Keainie 给环境的每个 Wine 进程都设 `KEAINIE_USERNAME`。
  - 新环境：运行时支持（`features.user_name`，advapi32 里有这个变量名）时用 `user`，`env create --username` 可以换。
    不用 Mac 的账户名：常常是真名，游戏和遥测都会看到。
  - 旧环境、在不支持的运行时上建的环境：`username` 为空，还是 crossover，存档不动。
- 换运行时：环境的用户名不是 crossover、新运行时又不支持时拒绝，不然用户目录变成 `C:\users\crossover`，存档找不到。
- 补丁随 Keainie Wine k5 发布（和补丁 0004 一起）。

## 后果
- 实测（换了补丁版 advapi32、shell32 的运行时副本）：新环境 64 位和 32 位程序看到的 `GetUserNameW/A`、`USERNAME`
  都是 user；`USERPROFILE`、文稿、AppData（Roaming、Local）、桌面、注册表的 `ProfileImagePath` 都在 `C:\users\user`；
  磁盘上是 `drive_c/users/user`。`--username 小明` 也对。缓冲区太小时返回 `ERROR_INSUFFICIENT_BUFFER` 和需要的长度 5。
  不合法的名字（`a/b`、21 个字符、以点结尾、空）都回退成 crossover。k3 上建的旧环境换到新运行时后还是 crossover。
- 建环境的时间不变：补丁版 8.27、7.47 秒，k3 7.91、10.17 秒。
- 用户名建好以后不能改（要改得搬用户目录，先不做）。
