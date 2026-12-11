# 0077：启动器两种启动：双击直接启动，按住 Option 双击先看启动设置

- 状态：已采纳
- 日期：2026-12-11
- 关联：B78（用户重点，参考用户给安卓模拟器的思路：「一个快速启动，和一个查看设置再启动的启动器页面，可以设置比如清晰度」）、
  ADR 0055（Mac 启动器）、ADR 0033、0036（Retina 和 DPI）、ADR 0037（Windows 外壳）

## 决定
1. 双击启动器还是快速启动，和以前一样。按住 Option（⌥）双击：启动器把自己交给 Keainie.app
   （`/usr/bin/open -b io.github.lexzeon.keainie <启动器.app>`），Keainie.app 打开「启动设置」窗口，用户点「启动」后再照常打开启动器。
2. 检查 Option 用 `keainie launcher option-held`（新命令，Option 按着就退出码 0）：读 CoreGraphics 的
   `CGEventSourceFlagsState`，不需要「输入监控」权限，每次约 30 毫秒（release 版实测 0.03～0.04 秒），快速启动基本感觉不到。
   没用 `osascript` 读修饰键：每次启动多花几百毫秒。旧版 keainie 没有这个命令、没装 Keainie.app 时，照常快速启动。
3. 启动设置窗口里的项都是 Keainie 已经支持的环境设置，改了的项交给 `keainie env set`：
   - 清晰度：清楚（Retina，原生分辨率）／流畅（一半分辨率，更省性能）——`--retina on|off`；
   - 界面缩放：100%～300%——`--dpi`（96 的倍数）；
   - 图形：自动／DXMT／wined3d——`--graphics`；用户另外设过的后端也列出来，不悄悄改掉；
   - Windows 任务栏和开始菜单——`--shell on|off`，运行时不支持（k5 以前）时灰掉并说明。
4. 这些都是整个环境的设置：窗口里写清楚「这个环境里的其他程序（比如同一个 Steam 里的别的游戏）也会跟着变」、
   「已经开着的程序要关掉重新打开才生效」。游戏自己的分辨率、全屏仍在游戏里改（B80 在查全屏）。
5. 已经建好的启动器脚本是旧的：新命令 `keainie launcher update` 重写每个 Keainie 建的启动器的脚本（换成现在这个 keainie 的位置、
   带上新功能），Info.plist、图标、名字不动，别的 App 不碰。安装脚本装完会跑一次。用户的「Steam（Windows）」已经更新，
   脚本里的 keainie 也从 `~/Applications` 换成了 `/Applications`。
6. 说明窗口加一行：启动器双击直接启动，按住 Option 双击先改设置。

## 没做（以后）
- 显示帧率（Metal 性能 HUD）：要先实测 Wine、DXMT 的窗口里能不能显示，以及要不要按启动器单独设（环境变量只在这次启动生效）。
- 全屏：等 B80 的结论。
- Keainie.app 里的「启动器页面」（列出所有启动器，每个有「启动」「设置」两个按钮）：Option 双击先用起来，再看要不要。

## 实测
- 单元测试：新建的启动器脚本里有 Option 检查和交给 Keainie.app 的那一行；`update` 只重写我们的启动器脚本、换上新的 keainie 位置，
  Info.plist 不变，别人的 App 不动。`option-held` 在没人按键时退出码 1。
- 本机：`launcher update` 更新了「Steam（Windows）」，脚本 `sh -n` 通过。
- 界面（用户退出 CS2 后，给测试环境 fsprobe 建了一个临时启动器，按 Option 双击时脚本做的那一步 `open -b` 交给 Keainie.app）：
  窗口显示正常，读出了环境现在的设置；点「取消」什么都不改，Keainie 自己退出；把清晰度换成「流畅」点「启动」，
  环境变成 Retina 关、DPI 96，启动器照常启动了程序，程序看到的显示模式是 1280×720（原来 2560×1440）。
- 实测后改了两处：换清晰度时，界面缩放如果还是原来的默认值（清楚 200%、流畅 100%）就跟着换，不然换成「流畅」以后界面会大一倍；
  运行时不支持 Windows 任务栏时那行字太长被截断，改短。说明文字加了怎么全屏（ADR 0080）。
