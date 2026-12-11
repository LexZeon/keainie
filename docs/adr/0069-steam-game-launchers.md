# 0069 Windows 版 Steam 装好的游戏，在 Mac 上各有一个启动器

- 日期：2026-12-11
- 状态：已采纳（自主决定；B50e）；什么时候算卸载、加锁由 [ADR 0070](0070-steam-sync-safety.md) 修订

## 背景
用户在 Windows 版 Steam 里装好游戏以后，想像 Mac 应用一样从启动台、聚焦搜索打开。B50d（ADR 0055）已经有启动器，
但还不能带参数，也要用户一个一个手动建。

## 决定
1. 新命令 `keainie steam sync <环境> [--dry-run] [--json]`：
   - 读环境里 Steam 的 `steamapps/libraryfolders.vdf` 和各个库的 `appmanifest_<appid>.acf`（Valve 的文本 KeyValues，
     新写的只读解析器 `keainie-core::vdf`）。`StateFlags` 有「已完整安装」（4）的才算；Steamworks Common Redistributables（228980）不算。
   - 每个游戏建 `~/Applications/Keainie/<游戏名>.app`，运行 `steam.exe steam://rungameid/<appid>`：
     游戏由 Windows 版 Steam 启动，正版验证、成就、云存档照常。名字里的「: 」写成「 - 」，/ 和 : 换成全角；
     被别的 App 占了就加「（Steam）」，还占着就不建。
   - 图标取游戏主程序的：安装目录往下 3 层里的 exe，跳过安装程序、运行库、崩溃报告这类，名字和游戏名一样的最优先，其次浅的、大的。
   - 带 EasyAntiCheat、BattlEye 这类反作弊的不建（看文件夹，和 `keainie open` 用同一份名单），说明原因。
   - 卸载了的游戏（manifest 没了，或者变成带反作弊），它的启动器移到废纸篓。只动 Keainie 建的、属于这个环境的。
2. 启动器能带参数（`launcher::Target`）：参数写进启动脚本（单引号转义）和 Info.plist（`KeainieArgs`、`KeainieSteamApp`），
   包 ID 的哈希把参数也算进去（不然所有 Steam 游戏是同一个包 ID）；不带参数时和以前一样，已有启动器的包 ID 不变。
   「显示简介」里写「由 Keainie 在环境 X 里通过 Windows 版 Steam 运行」。
3. 自动：`keainie run`（和 `keainie open`、启动器）运行的程序是 `steam.exe` 时，后台每 20 秒看一次各个库的 manifest
   （修改时间和大小）变没变，变了就同步，只打印有变化的；Steam 退出后再同步一次。
   用户删掉的启动器，自动同步不建回来（环境目录的 `steam-launchers.txt` 记着建过哪些）；手动 `steam sync` 会重建。
4. 说明写在命令输出和 README 里：启动器由 Windows 版 Steam 启动游戏（要先登录过）；下载和更新在 Windows 版 Steam 里做；
   只能玩自己账户里有的游戏；带反作弊的不支持。

## 测量和验证
- 单元测试：vdf 解析（manifest、多个库、不带引号、条件标记、坏输入、很深的嵌套）；假 Steam 目录：第二个库（D: 盘）里的游戏、
  没装完的和运行库不算、主程序猜得对、反作弊不建、dry run 不建、再同步是「已经有」、删掉后自动不重建手动重建、卸载移走、重名加后缀；
  启动器带参数的脚本、Info.plist 读回、包 ID 不同。单元测试里删除启动器不调用 `/usr/bin/trash`（第一次写的时候把测试的 App 放进了
  用户的废纸篓，已经清掉）。
- 本机：临时环境里放一个假 Steam（等 45 秒的小程序）和用 Wine 自带程序当游戏 exe，启动器放在临时 HOME 下：
  `steam sync` 建好启动器、图标取到了；运行假 Steam 期间加一个 manifest，16 秒后启动器自动出现；删掉以后再运行 Steam 不重建，
  手动 `steam sync` 重建。没有变化时同步一次 7 毫秒。
- 没在用户的 Steam 环境里试（里面还没装游戏，也不能替用户操作 Steam 账户）。

## 以后
- MCP 还没有 steam_sync 工具（agent 现在用命令行）。
- B50f（把这些启动器加进 Mac 版 Steam 的库）现在可以做了。
