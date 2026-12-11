# 0055 启动器：把环境里的程序做成 Mac 应用

- 日期：2026-12-11
- 状态：已采纳（自主决定；B50d，用户的需求「Mac 上的 Steam 能直接下载 Windows 的 Steam 游戏……显示由我们运行」的第一步）

## 背景
装进环境的程序（Windows 版 Steam、游戏）现在只能用 `keainie run` 或者在访达里找到 exe 双击。用户想要的是像 Mac 应用一样：
在启动台、聚焦搜索里搜得到，能放在 Dock 上，点一下就运行。B50e（Steam 每装一个游戏自动建一个）也要用到同样的东西。

## 决定
1. **`keainie launcher create <环境> <程序> [--name <名字>]`**：在 `~/Applications/Keainie/<名字>.app` 建一个启动器。
   名字默认取程序的产品名，没有就用文件名；不能有 `/` `:`，不能以 `.` 开头。还有 `launcher list`、`launcher delete`（移到废纸篓）。
   同名的 App 不是 Keainie 建的（Info.plist 里没有 `KeainieEnv`）就不覆盖、不删。
2. **App 里只有 Info.plist、图标和一个很短的 shell 脚本**，不放二进制，所以不用签名：
   - 脚本在后台运行 `keainie run <环境> <程序>` 就退出（`set -m` 让后台作业单独一个进程组，脚本退出后程序不受影响）。
     程序的窗口和 Dock 图标由 Wine 显示；`LSUIElement` 让启动器自己不在 Dock 里占位置。每点一次运行一次，程序自己处理只开一个实例。
   - 失败时（环境删了、keainie 找不到）用 osascript 弹窗，写上错误原因和日志位置。参数用 `on run argv` 传进去，不拼进 AppleScript。
   - keainie 的位置：先用建启动器时那个 keainie 的绝对路径，找不到再找 `~/Applications/Keainie.app` 和 `/Applications/Keainie.app` 里带的。
   - `KEAINIE_HOME` 写死成建启动器时的值。
3. **图标从程序里取**（`pe::icon`）：按资源目录找第一个图标组（和资源管理器显示的一样），取面积最大、位数最高的一张，包成 .ico；
   再用系统自带的 `sips` 转成 256×256 的 PNG，再转成 icns。取不到就用默认图标。图标只在用户自己的机器上生成，不分发。
4. 建好后 `lsregister -f`，启动台和聚焦搜索马上能找到。

## 实测（M2 Max，macOS 27.2.1）
- 测试环境里 Wine 的记事本：图标是 256×256 的记事本图标；`open` 启动器（等于在启动台里点）后记事本窗口出来，最初的脚本已经退出、记事本照常运行。
- 环境删掉后再点：弹窗「没能启动」，内容是「没有环境 …」和日志位置。
- `launcher delete`：移到废纸篓；同名的非 Keainie App 不覆盖、不删（单元测试）。
- 给用户的 steam 环境建了「Steam（Windows）」：图标是 Steam 的图标，聚焦搜索搜得到。只建了启动器，没有打开（没有启动 Steam）。
- 单元测试：图标组里挑最大的一张、截断和改坏文件不 panic；启动器的建、读、更新、拒绝覆盖。

## 后果
- B50e（Steam 每装好一个游戏，自动建一个启动 `steam://rungameid/<appid>` 的启动器）可以直接用这个做。
- 以后可以在 MCP 里加 launcher 工具；Keainie.app 里也可以在程序装好后问一句「要不要放进启动台」。
