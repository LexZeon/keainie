# 试过的路

在 Apple 芯片上跑 Windows 程序，我们试过什么、结果怎样。没成的和成的一样留着，数字、做法、测试程序都公开，
后来的人（和 AI）不用重走一遍。用户的话：「无论怎么做我们都在做贡献，替别人试错，保持公开成果」。

机器都是 M2 Max，除非记录里另外写明。数字只说明那台机器、那个版本，别的芯片请自己重跑（`scripts/bench.sh`）。

**离终点还剩多少**：[targets.md](targets.md)（目标清单，ADR 0304；第一次量在 ADR 0305：默认运行时还剩 94.6%、底座 99.2%）。

## 在做的

[系统合成器第一步（B160）](composition.md)　消息队列在两种位数的底座上跑过。DirectComposition 和 Windows.UI.Composition 的题等真机回答，文末是 Metal 视图怎么复用的草稿。

## 没成的、先不用的

| 试了什么 | 结果 | 记录 |
|---|---|---|
| 用 Mesa 的 KosmicKrisp 换掉 MoltenVK | 能跑，但 D3D12 慢 31%～67%，功能级别还是 11_0。等 Mesa 27.0 重测 | [kosmickrisp.md](kosmickrisp.md)、[ADR 0111](../adr/0111-kosmickrisp-not-yet.md) |
| 调 MoltenVK 的设置给 D3D12 提速 | 只有关参数缓冲快约 6%，但描述符上限缩到 128，真实游戏会出问题，没用 | [d3d12.md](d3d12.md)、[ADR 0112](../adr/0112-moltenvk-settings-unchanged.md) |
| D3D12 走 Wine 自带的 vkd3d | 简单程序能跑；功能级别只到 11_0，绘制吞吐是 D3D11 的 1/4～1/5。接着试 DXMT 的 D3D12（B97） | [d3d12.md](d3d12.md)、[ADR 0042](../adr/0042-d3d12-via-vkd3d-moltenvk.md) |
| 默认告诉程序「支持 AVX」 | Rosetta 下更慢：.NET 标量浮点慢 44%，x264 编码也慢。默认改成不声明，要的程序自己开 | [rosetta-avx.md](rosetta-avx.md)、[ADR 0026](../adr/0026-avx-off-by-default.md) |
| 整块 Windows 桌面放进一个 Mac 窗口 | Mac 驱动没实现，要跨进程画进同一个窗口，估计改 1300～2800 行，暂缓 | [shell.md](shell.md)、[ADR 0097](../adr/0097-b80b-whole-desktop-deferred.md) |
| 用 QEMU 虚拟机当主线 | 虚拟机里仍然要微软的 Windows 许可证，改成可选项 | [qemu-hvf-m2.md](qemu-hvf-m2.md)、[ADR 0001](../adr/0001-compat-layer-main-line.md) |

## 成了的

| 试了什么 | 结果 | 记录 |
|---|---|---|
| 底座在拼包时登记两批 DLL，带上程序集名单 | 新 C 盘命令行 2054 → 468 毫秒，窗口 1947 → 408 毫秒。无头模式，含退出 | [firstopen.md](firstopen.md) |
| Rosetta 偶尔把整个程序中止（B159） | 根找到、修好：别的线程正收信号时去问它的寄存器就会中止，改成停下马上放开。小程序几秒必现，paint.net 连开二十五回没再出 | [rosettasignal.md](rosettasignal.md) |
| 底座的 Windows 加密接口（B143） | 原题两种位数都从 58/86 到 86/86。新题待真机，DESX 等还缺 | [crypt.md](crypt.md) |
| XmlLite 读损坏的 XML（B157） | 两种位数各 3253 行都对上了，截断、坏编码、非法引用都能结束 | [xmllite.md](xmllite.md) |
| 着色器反射（D3DReflect）缺哪些 | 575 行真答案两种位数全对；最低功能级别由目标、标志、用到的功能决定，规律写在里面；坏字节码喂过十七万次 | [d3drefl.md](d3drefl.md) |
| 环境重启时换文件、接着安装 | 两种位数的登记、断点续做、改盘符和取消。安装验收 92 项全过 | [reboot.md](reboot.md) |
| D3D10/11 走 DXMT 直接到 Metal | 现在的默认图形后端 | [graphics-m2.md](graphics-m2.md)、[bgfx-d3d11.md](bgfx-d3d11.md) |
| 窗口出图只有 120 fps | 起先误以为是 macOS 对所有窗口的限制；其实只限不在前台的窗口，玩的时候不受影响，不用改 | [graphics-m2.md](graphics-m2.md)、[ADR 0118](../adr/0118-present-cap-only-in-background.md) |
| 窗口里帧率减半 | 查到是 DXMT 把「帧延迟 0」原样当 0 用，补丁已修（55.6 → 99 fps） | [bgfx-d3d11.md](bgfx-d3d11.md)、[ADR 0018](../adr/0018-build-dxmt-in-ci.md) |
| Wine 的 32 位部分改用 SSE 做浮点 | 老游戏常用的 d3dx9 矩阵运算快几百倍 | [x87-rosetta.md](x87-rosetta.md)、[ADR 0023](../adr/0023-wine-i386-sse-math.md) |
| 担心上一项会让老游戏因为栈没对齐而崩溃 | 扫了 702 个 32 位模块，又实际调用过：没有问题 | [stack-alignment.md](stack-alignment.md) |
| Windows 版 Steam | 能装、能更新；登录窗口全黑的原因查清并修好 | [steam.md](steam.md)、[ADR 0035](../adr/0035-chromium-in-process-gpu.md) |
| Windows 任务栏和开始菜单 | 能直接显示在 Mac 桌面上，默认关 | [shell.md](shell.md)、[ADR 0037](../adr/0037-windows-shell-without-virtual-desktop.md) |
| Retina 屏上窗口只有一半大 | DPI 跟着 Retina 设成 192 就对了 | [dpi.md](dpi.md)、[ADR 0033](../adr/0033-retina-dpi.md) |
| 过场动画和视频 | GStreamer 官方包解开就能用，不用装进系统 | [gstreamer-media.md](gstreamer-media.md)、[ADR 0027](../adr/0027-gstreamer-component.md) |
| .NET（Mono）和网页控件（Gecko） | 社区构建里已经带了对的版本，直接复制 | [mono-gecko.md](mono-gecko.md)、[ADR 0015](../adr/0015-enable-mono-gecko.md) |

## 还没有结果的

| 在查什么 | 到哪一步 | 记录 |
|---|---|---|
| 图片编解码（WIC，B154） | 无参数 64 位 178 → 317，32 位 184 → 323（各 349 行）。6410 对转换能取像素，颜色细节和缺的组件待补 | [wic.md](wic.md) |
| Direct2D 颜色配置和特效精度（B151） | 0250、0251 接 ICC 曲线、三维表和五种中间格式。两种位数离线验证，像素和 1080p 耗时待真机 | [d2dcolor2.md](d2dcolor2.md) |
| Direct2D 内建和自定义特效（B151） | 登记 66 种，自定义特效 339 行一字不差，真显卡上画图 228 组对 218 组；31 种还没做 | [d2deffects.md](d2deffects.md) |
| Direct2D 图形边缘平滑（B155） | 无显卡逐点对 1517 / 1522 行，固定线宽虚线的格均值最大差从 66 降到 1；两种位数编过，显卡待测 | [d2daa.md](d2daa.md) |
| Direct2D 图形运算（B151） | 六类图形的查询、布尔和描边都接上了，13483 题和真 Windows 对上 13392；第二卷新问的 409 题对 227 | [第一轮](d2dgeom.md)、[第二轮](d2dgeom2.md) |
| Windows 动画库（uianimation） | 变量、过渡、故事板、计时器都接上了，paint.net 过得去；2536 行和真 Windows 对上 2535；第二卷 1569 行对 1389，差的是循环 | [uianimation.md](uianimation.md) |
| Direct2D 内建和自定义特效（B151） | 已收 Server 2025 答案，登记 65 项。两种位数编过，单测矩形和回调，像素待在沙盒外对照 | [d2deffects.md](d2deffects.md) |
| 从访达拖进文件 | 两种位数在台子上收到 OLE 和文件消息，拆文件清单的 33 行和真 Windows 一字不差；待看真窗口 | [drop.md](drop.md) |
| 在 Mac 上用 Windows 程序 | Command 无窗口台子通过。剪贴板格式双向转换通过，沙盒里拿不到命名板的 changeCount，待实机复测 | [macfeel.md](macfeel.md) |
| 常驻软件：全局热键、气泡、听别的程序的窗口事件 | 热键 6 行和真 Windows 一字不差，气泡 6／7，窗口事件 3／4；待看真窗口 | [resident.md](resident.md) |
| 自己的底座跑 32 位 Windows 程序 | 探路走通：Notepad++ 32 位版能打字存盘，NSIS 安装包走到许可页，真 Windows 的 32 位整卷 2422 / 2542。挡着「装得上」的是登记项不留、32 位那份不分开 | [wow64.md](wow64.md) |
| 底座上的终端（伪控制台） | 两种位数的 ptyscreen、ptyvt、ptyvt2 已有答案共 177 行相符，系统消息补了 822 条，AF_UNIX 先关后接待实测 | [conpty.md](conpty.md)、[conpty2.md](conpty2.md)、[conpty3.md](conpty3.md)、[conpty4.md](conpty4.md) |
| 底座的 Vulkan 和新 OpenGL | Mesa 的 KosmicKrisp 直接接上，两种位数画对；叠 Zink 有 OpenGL 3.3，ImHex、WezTerm、PPSSPP 开得了，还没打进运行时 | [vulkan.md](vulkan.md)、[ADR 0326](../adr/0326-vulkan-through-kosmickrisp.md) |
| 底座按上下文选 Mac 版 Mesa | 真显卡上两种位数 40 项全过，没指定核心版的都给 4.5 兼容；每画一笔比苹果快一倍，老 Direct3D 也走它 | [mesagl.md](mesagl.md)、[ADR 0329](../adr/0329-mesa-gl.md) |
| 没有终端时的控制台窗口（B153），头一轮 | 和控制台服务放在同一个进程，真 Windows 49 行，台子全过 | [conwin.md](conwin.md)、[ADR 0330](../adr/0330-console-window.md) |
| 控制台窗口第二轮 | 归属、9001 行、改大小折行、关窗口的退出码照真 Windows；滚一万行 4.5 秒变 0.02 秒 | [conwin2.md](conwin2.md) |
| 控制台第三轮 | 首进程离开后的归属、关闭码和 Mac 终端逐键读写，附假终端实测和真机题 | [conwin3.md](conwin3.md) |
| 控制台第四轮 | 转义里的坐标、边距、清屏按看得见的那一屏算，不按九千行缓冲；131 行真答案，一万行滚动 4.6 毫秒变 2.9 | [conwin4.md](conwin4.md) |
| 托盘图标放到 Mac 菜单栏 | 每个程序放自己的，点击照 Windows 的消息送回去；气泡和问图标位置还没有 | [tray.md](tray.md)、[ADR 0325](../adr/0325-tray-in-menu-bar.md) |
| powershell.exe 是空壳怎么办 | 自己写一个，把命令原样转给装着的 PowerShell 7；没装时说清楚 | [powershell.md](powershell.md) |
| 再扫一批没试过的软件，按根归类 | 二十四款头一遍 16 款开得了，挡着的多半是几类共同的缺口 | [sweep2.md](sweep2.md)、[sweep4.md](sweep4.md) |
| 短链：把游戏到硬件之间闲着的性能放出来 | 草案第二版：每层三句（闲在哪、谁挡住了、怎么放出来）用已有数字填了；性能地图、收益上限的假设和停止条件写好了，还没开始测 | [short-chain.md](short-chain.md)、[ADR 0117](../adr/0117-short-chain-long-line.md)、[ADR 0142](../adr/0142-short-chain-releases-idle-performance.md) |
| 新底座的第一个真游戏靶子 | 读了 7 个开源游戏的源码和发布页（图形接口、许可证、联网、声音手柄），推荐先 Crisp Game Lib 的 SDL3 版、再 DOOM Retro + Freedoom；没下载、没跑，等用户点头 | [real-game-targets.md](real-game-targets.md) |
| 中文输入 | 能打中文，按键不漏；很多程序的候选窗口会跑到屏幕左上角，原因查清，补丁还没写 | [ime.md](ime.md) |
| 整套对比 k6 和原生 ARM64 的 Mach9 | 测完了：图形平均 0.82 倍（64 位 0.57，32 位 1.19），x87 快 44 倍，冷启动快一倍多；k6 继续当默认，先查清 64 位慢在哪 | [mach9-compare.md](mach9-compare.md) |
| 程序过桥（系统调用、wineserver 请求）过在哪、多贵 | 启动要 34 种系统调用、上千次 wineserver 请求；跑起来以后前几种占 95%；bgfx 一帧里不到 1%，省这两种桥对帧率帮助很小（D3D 到 Metal 的桥没数） | [nt-traffic.md](nt-traffic.md) |
| 系统调用的行为，k6 和真 Windows 差在哪 | 第一批 117 道题，k6 对 101 道；有 4 道该拒绝的没拒绝 | [nt-answers.md](nt-answers.md) |
| Rosetta 停止支持以后怎么办 | 原生 ARM64 的 Wine 已经有人发布；签名授权要付费开发者账号，由用户决定 | [post-rosetta.md](post-rosetta.md)、[ADR 0014](../adr/0014-post-rosetta-strategy.md) |
| 真游戏一帧花在哪（记分牌的「性能」一栏） | 量法定了（xctrace 录 Metal System Trace，跟显示器同步）：乙每帧 CPU 约 3.5 ms、GPU 0.06 ms，底座的系统调用这一层占 2～3%；每帧 CPU 跟着落在能效核上的多少走，主分数换成每帧指令（三遍差 0.3%，ADR 0298）；按模块分账：游戏本身 35%、sdl2.dll 14%、DXMT 3%、底座 1.5%（ADR 0299）；按线程：游戏主线程 57%、DXMT 交帧线程 18%、系统线程池 19%（其中 IOKit 7%，ADR 0300）；IOKit 那块是 Metal 自己的派发队列交命令缓冲区，乙每帧 4 个编码器、7 次交给显卡（ADR 0301）；3 个渲染通道里 2 个是游戏的，少两次交给显卡省不到 1%（ADR 0303，没成） | [frame-cost.md](frame-cost.md)、[ADR 0297](../adr/0297-frame-cost-in-the-scoreboard.md) |
| macOS 上有哪些现成的 Wine 构建 | 调研记录 | [wine-macos-builds.md](wine-macos-builds.md) |

## 每一页怎么写

1. 没成的，第一句直接写「没成，原因是……」；成了的，第一句写结论。
2. 想验证什么（假设），什么情况下就停。动手前写好，测完不改门槛。
3. 怎么测：机器、系统和组件版本、测试程序、命令、当时的机器负载。
4. 原始数字，包括不好看的和作废的，作废要写原因。
5. 别人接着做该从哪里开始。

测试程序和脚本一起放进仓库（`tools/`、`scripts/`，短链的放 `experiments/short-chain/`），让别人能重跑。
游戏素材、录下的画面命令、个人信息和账号不进仓库。公开的范围就是这个仓库：去上游、论坛、社交平台发言，由用户本人决定、本人发。
