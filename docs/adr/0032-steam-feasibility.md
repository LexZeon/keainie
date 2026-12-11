# 0032 M3 先从 Steam 开始，不等顾问；登录窗口全黑列为下一项

- 日期：2026-12-11
- 状态：已采纳（自主决定）

## 背景
M3（启动器 / Steam）一直标着「等顾问对推迟的意见」，顾问整个会话没有回复。用户授权自主决定优先级。
能跑 Steam 是「能跑所有 Windows 游戏」最常见的入口。

## 决定
- 不再等，先做可行性（B30，docs/research/steam.md）：从 Valve 官方地址下载安装器，只做到登录界面，登录由用户本人做。
- 结果：安装 2 秒、自更新 30 秒都正常；Steam 界面（CEF）的登录窗口全黑。列为 B31，接着查。
- 以后做 `keainie steam install` 时，SteamSetup.exe 不钉 sha256（Valve 的地址内容会变，Steam 还会自己更新），改为核对 Authenticode 签名者是 Valve。
  这是「钉死版本和 sha256」规则的例外，到实现时再写进 LEGAL.md / AGENTS.md。

## 后果
- 新的待办：B31 Steam 黑窗口；B32 `keainie run` 把 Steam 的重启退出码 42 当失败；B33 Windows 用户名是 crossover；B34 Retina 下窗口只有一半大。
