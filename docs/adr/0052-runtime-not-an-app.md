# 0052 官方运行时不再留成 .app 包

- 日期：2026-12-11
- 状态：已采纳（自主决定；B70，顾问审查 B50b 时建议从源头解决）

## 背景
官方 Wine 构建（Gcenx wine-stable-11.0_1，Keainie Wine 的依赖）解压出来是一个 Mac 应用包 `Wine Stable.app`，
Info.plist 里声明能打开 exe。系统把它登记成了 exe 的打开程序：装 Keainie.app 之前，在访达里双击 exe 会用它和 `~/.wine` 运行，
完全绕过 Keainie 的环境；装了 Keainie.app 以后它也还在「打开方式」列表里。只取消登记（`lsregister -u`）不够：
系统以后可能再次发现这个包，又登记回去。

## 决定
1. **装运行时时把入口路径上的 `X.app` 改名成 `X`**（`Wine Stable.app` → `Wine Stable`），manifest 里的入口跟着改。
   没有 `.app` 后缀，系统就不把它当应用。Wine 按自己所在的位置找库，改名不影响运行；包里其他文件都留着，不挑着复制。
2. **已经装过的机器**：`keainie runtime install <id>` 对已装好的运行时会顺便处理：先 `lsregister -u` 取消登记，再改名，再改 manifest，
   不重新下载。运行时里有程序在跑时不改（Wine 起子进程要用原来的路径），报错请用户等程序结束再运行一次；
   作为别的运行时的依赖被顺带检查时，改不了也不影响安装。`doctor` 新增 `runtime-bundle` 一项，查到就提示这条命令。
3. **不加 `.metadata_never_index`**：顾问建议在 `~/.keainie` 根目录放一个，让 Spotlight 不索引环境里的 Windows 文件。实测（macOS 27.2.1）：
   - 普通文件夹里放 `.metadata_never_index`，里面的文件照样被索引（只对整个卷的根目录有用）；
   - 文件夹名带 `.noindex` 后缀的不索引；
   - 默认的 `~/.keainie` 是隐藏目录，Spotlight 本来就不进去（`mdfind -onlyin ~/.keainie` 查不到任何文件）。
   所以默认情况下不用做什么；用户把 `KEAINIE_HOME` 设到不隐藏的目录时会被索引，以后有需要再考虑 `.noindex`。

## 实测（M2 Max，macOS 27.2.1）
- 改之前：exe 的「打开方式」里有 `Keainie.app` 和 `~/.keainie/runtimes/wine-stable-11.0_1/Wine Stable.app`；`doctor` 报 `runtime-bundle`。
- `keainie runtime install wine-stable-11.0_1`：返回 already-installed，目录变成 `Wine Stable`，manifest 入口改好；
  「打开方式」里只剩 Keainie；`doctor` 不再报。
- 用改名后的运行时新建环境、运行 `cmd /c echo`：正常。用户的 gstoff 环境（用这个运行时）不受影响，按 id 找运行时。
- 新装的路径由单元测试覆盖，CI 的冒烟测试会从头装一遍。

## 后果
- 双击 exe 不会再绕过 Keainie。顾问的另一条建议（`keainie open` 输出机器可读的事件，Keainie.app 不靠匹配中文输出判断程序已启动）
  和 B63 一起做。
