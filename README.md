# Keainie（可爱捏）

在 Apple 芯片的 Mac 上运行 Windows 游戏和软件的开源兼容层管理器。需要 macOS 15 或更新。

- **不装微软的 Windows，没有版权冲突**：基于 Wine（LGPL，净室实现的 Windows 接口），图形直接翻译到 Mac 的 Metal。
  不需要 Windows 许可证。
- **每个游戏一个独立环境**：互不影响，按游戏单独调性能参数；新环境的存档、文稿留在环境里，不写进 Mac 的文稿。
- **用满硬件**：图形走 Metal、msync 同步、Retina 原生分辨率、性能核优先，每项优化都附实测数字。
- **给 Claude 用**：每个命令都有 `--json`；`keainie mcp` 是本机的 MCP 服务端，Claude 可以直接自检、装运行时、建环境、启动程序。

Keainie 只是管理器：Wine、图形翻译层等组件都由它从各自的官方渠道下载到你自己的机器上，仓库里不打包任何第三方二进制。
为了用上 DXMT 和 msync，Keainie 还从 CodeWeavers 公开的 CrossOver LGPL 源码自建 Wine（补丁和构建脚本都在仓库里）。
详见 [docs/LEGAL.md](docs/LEGAL.md)。

> 「Windows」「DirectX」是微软的商标，本项目只用它们描述用途，与微软无关。

## 安装

在「终端」里粘贴这一行，回车：

```bash
curl -fsSL https://raw.githubusercontent.com/LexZeon/keainie/main/scripts/install.sh | sh
```

装好后「应用程序」里有 Keainie，在访达里双击 .exe 就用它运行。脚本会检查 Mac 是不是 Apple 芯片、macOS 15 起，
然后下载预先构建好的 Keainie.app（约 2 MB，按脚本里钉死的 sha256 核对），再装默认的 Wine 运行时。
不用装 Xcode 和 Rust，不用管理员密码。以后更新再运行一次同一行。
脚本做了什么见 [scripts/install.sh](scripts/install.sh) 和 [ADR 0076](docs/adr/0076-one-line-install-and-icon.md)、[0106](docs/adr/0106-install-downloads-prebuilt-app.md)。

发布页上的 Keainie.app 没有苹果开发者签名，只有本机自签：用上面这一行装能直接打开；从浏览器下载再解开的，系统会拦下不让打开。
想自己从源码构建，在源码目录里运行 `scripts/install.sh`，或者 `curl … | KEAINIE_FROM_SOURCE=1 sh`（要 Xcode 命令行工具和 Rust）。

## 全屏和清晰度

- 想全屏：在游戏的视频设置里把显示模式选「全屏窗口化」（也叫无边框窗口、Fullscreen Windowed）。会铺满整个屏幕，
  盖住菜单栏和 Dock，分辨率最高。用 ⌘Tab 切回别的程序。
- 「全屏」（独占全屏）也能用，但有些游戏会把屏幕临时切成低分辨率，画面变糊，退出游戏后恢复。
  万一游戏卡住、屏幕一直是低分辨率：按 ⌥⌘Esc 强制退出游戏；还不行就到「系统设置 → 显示器」把分辨率改回来。
- 别用「窗口」模式配和屏幕一样大的分辨率：标题栏会把窗口往下挤，底部被切掉，按钮点不到。
- 清晰度和界面大小：在「应用程序/Keainie」里按住 Option 双击游戏的启动器，先改「清晰度」（清楚／流畅）再启动。
  实测和原因见 [ADR 0080](docs/adr/0080-fullscreen-findings.md)、[ADR 0077](docs/adr/0077-launcher-settings-before-launch.md)。

## 手柄

- 插上手柄（USB 或蓝牙）就能用，键盘鼠标照常能用，两个可以混着用。
- PlayStation 手柄（DualShock 4、DualSense）默认映射成 Xbox 手柄（XInput）：支持手柄的游戏大多只认这种。
  游戏自己支持 DualSense（自适应扳机、PS 按键图标）时，可以改成原样交给游戏：
  `keainie env set <环境> --gamepad raw`，改回来是 `--gamepad xinput`。下次启动程序时生效（[ADR 0086](docs/adr/0086-gamepad-mode.md)）。

## 关掉程序以后

- 关掉游戏后，「活动监视器」里还会看到 wineserver、services.exe、winedevice.exe 这几个进程，约 30 秒后自己退出。
  它们留着是为了这 30 秒里再打开同一个环境里的程序时不用等 Wine 重新开机：实测从约 1 秒变成约 0.1 秒。
  留着时占约 100 MB 内存、2% 左右的 CPU。改设置、换运行时时 Keainie 会先停掉空着的它们。
- 不想留：`keainie env set <环境> --linger 0`（[ADR 0210](docs/adr/0210-keep-the-session-30-seconds.md)）。

## 帮助和参与

- 用着有问题、有建议：[开一个 issue](https://github.com/LexZeon/keainie/issues)，写清楚是哪个程序。
  先生成诊断报告：打开「应用程序」里的 Keainie 点「生成诊断报告…」（程序没能正常结束时，那个窗口底部也有这个按钮），
  或者在终端运行 `keainie diagnose`，把生成的诊断文件拖进 issue：里面有 Mac 型号、系统版本、设置和最近的日志，
  用户名、电脑名、邮箱、Steam 账号已经抹掉了，发之前自己再看一遍。
- 有 M3 以后的芯片：Keainie 现在只在 M2 Max 上实测过，请帮忙跑一下硬件测试（见下面的[帮忙测别的芯片](#帮忙测别的芯片)），
  一起适配新芯片（[docs/m3-plus.md](docs/m3-plus.md) 是给 M3 以后芯片的开发手册）。
- 想一起开发：[AGENTS.md](AGENTS.md) 是开发说明（给 Claude 这类 agent 看，也适合人看），每个技术决定都记在 [docs/adr](docs/adr/README.md)。

## 进度

早期开发中。现在已经能装好 Wine、建隔离环境、运行 64 位和 32 位的 Windows 程序（有窗口）。
D3D11 通过 DXMT 走 Metal 已经在本机跑通：默认安装的就是 Keainie 自建的 Wine（预编译版），装好 DXMT 组件即可。

真实程序（都只在一台 M2 Max 上测过，每一次实测的机器、运行时、日期见[兼容性表](docs/compat.md)）：

- Windows 版 Steam：能登录、装游戏，从 Mac 上的启动器开游戏。
- Counter-Strike 2：进到了主菜单；还没有一局完整玩下来的记录，联网对战带反作弊，不测。
- 绝区零：画面出来了，约 6 秒后反作弊驱动加载失败、闪退，**现在玩不了**（不做绕过）。

| 功能 | 状态 |
|---|---|
| `keainie doctor [--json]`：本机自检，说明缺什么、该谁去补 | 可用，本机实测 |
| 环境配置、运行时发现（含 Mach-O 架构识别） | 可用，有单元测试 |
| `keainie runtime install`：下载钉死版本的 Wine，核对 sha256 | 可用，本机实测：默认的 Keainie Wine 连同依赖的 Gcenx 构建（社区维护的上游 Wine），从零 22 秒装完 |
| `keainie env create` / `run`：建隔离环境、运行程序 | 可用，本机实测：64 位、32 位命令行程序和记事本窗口 |
| .NET（Mono）、网页控件（Gecko） | 能用：运行时自带 Wine 要求的版本，64 位和 32 位都实测通过（docs/research/mono-gecko.md） |
| CPU 指令集：向程序声明 AVX/AVX2（`env set --avx on/off`） | 可用。新环境默认不声明：Rosetta 下 AVX 代码慢得多（.NET 浮点慢 44%，x264 编码慢 38%，[数据](docs/research/rosetta-avx.md)）；要求 AVX 的程序改成 on |
| 音视频解码：`keainie component install gstreamer`（GStreamer 官方 macOS 包，解开不安装、不要密码） | 可用：默认的 Keainie Wine（k3 起）和 Gcenx 构建的运行时上，MP4（H.264/AAC）、WMV 在 64/32 位都能解码，装好组件后自动生效（[数据](docs/research/gstreamer-media.md)） |
| 自建 Wine（`scripts/build-wine.sh`，CrossOver 26.3.0 源码 + 补丁）：带 msync 和 DXMT 需要的接口 | 可用：CI 构建并发布预编译版（[wine-cx26.3.0-k9](https://github.com/LexZeon/keainie/releases/tag/wine-cx26.3.0-k9)，75 MB，附 CrossOver 源码），是默认运行时；有 Windows 任务栏、可以按环境设 Windows 用户名、简单的 D3D12 程序能跑；带 winegstreamer（视频解码）；Steam 等 Chromium 做界面的程序窗口正常；32 位部分用 SSE 做浮点，老游戏常用的 d3dx9 矩阵运算快几百倍（[数据](docs/research/x87-rosetta.md)） |
| 底座（`base/`，自己从零写的运行时，试验）：`keainie runtime install keainie-base-0.1.0`，或在 Keainie.app 的说明窗口「新装的程序用」里选 | 可以选，不是默认：[keainie-base-0.1.0](https://github.com/LexZeon/keainie/releases/tag/keainie-base-0.1.0)，70 MB，附对应源码；没有 Wine 的服务进程；扫过的二十五款常用软件里 22 款做得完最平常的一件事（[名单](docs/research/targets.md)）。已有的环境不会换过来；.NET 程序和网页控件要的附件用到时另外下 |
| `keainie component install dxmt`、图形后端 `dxmt` / `auto` | 本机实测：D3D11 特性级别 11_0，64 位和 32 位都通过（[数据](docs/research/graphics-m2.md)） |
| 真实引擎测试（bgfx，BSD-2，`tools/bgfx-bench`） | 本机实测：D3D11 走 DXMT，64/32 位都通过，每秒约 260 万次绘制；老的 32 位程序如果用 x87 浮点，在 Rosetta 下会慢很多；查出 DXMT 一个让窗口吞吐量减半的 bug，默认装的 Keainie 版 DXMT（[dxmt-v0.81-k1](https://github.com/LexZeon/keainie/releases/tag/dxmt-v0.81-k1)，官方源码加补丁，CI 构建）实测 56 → 98 fps（[数据](docs/research/bgfx-d3d11.md)） |
| D3D9 | 走 Wine 自己的 wined3d（OpenGL）：本机探针 64/32 位都通过，约 3000 fps（[数据](docs/research/graphics-m2.md)） |
| Retina 和 DPI | 新环境按主屏定：Retina 屏上按实际像素画、DPI 192，窗口和字和 Mac 上一样大；普通显示器上关 Retina，不白白多画像素；`env set --retina`、`--dpi` 可以改（[数据](docs/research/dpi.md)） |
| 程序自己重启（比如 Steam 更新后） | `keainie run` 认出同名的新进程接手，等它结束，不误报失败 |
| 命令行参数里的 Mac 路径 | `keainie run <环境> 7z.exe -- x ~/Downloads/a.7z` 这样传 Mac 路径就行：启动前换成环境里的 Windows 路径（所在的文件夹没有盘符就配一个，和程序所在的文件夹一样；主目录本身和 Keainie 的数据目录不配，照原样传）。以前 7-Zip 这类程序会把 `/` 换成 `\` 当成当前盘上的路径，找不到 |
| Steam（Windows 版） | 能装能更新：官方安装包静默安装 2 秒，首次自动更新约 30 秒。登录窗口在 Keainie Wine k4 起（现在默认 k9）正常显示（k3 及以前整个是黑的：Chromium 跨进程往窗口上画）；**登录和买游戏要用户本人**；用户本人登录后主窗口（商店）正常显示，装游戏和玩游戏还没测（[数据](docs/research/steam.md)） |
| Chromium 做界面的程序（CEF、Electron） | 同样的黑窗口问题；Keainie Wine k4 起（现在默认 k9），由 Steam 等程序启动的会自动加 `--in-process-gpu`（k6 起看 exe 旁边的特征文件认，不用登记；k4、k5 按名单）；直接用 Keainie 打开的也照同样的特征加（ADR 0138，测试过，还没在真程序上实测） |
| Windows 任务栏和开始菜单（`env set --shell on`） | 本机实测：在 Mac 桌面上显示，不影响程序看到的屏幕和分辨率（[数据](docs/research/shell.md)）；要 Keainie Wine k5 起（现在的默认），k5 从零安装后实测任务栏正常 |
| `keainie open <exe>`：给一个 exe 就能运行（双击 exe 的第一步） | 可用，本机实测：程序在哪个环境里就用哪个，新程序新建一个环境（名字取产品名），按导入表选图形后端，第一次用时自动装运行时和 DXMT；认得出 Inno、NSIS、WiX、InstallShield 安装包；带 EasyAntiCheat、BattlEye 的游戏、DLL、16 位程序会说明为什么不打开（[ADR 0047](docs/adr/0047-keainie-open.md)）。也能打开 .msi、.msp、.bat、.cmd、VBScript 脚本 .vbs、.chm 和环境里的快捷方式 .lnk；驱动、商店应用包、屏幕保护程序、Wine 运行不了的脚本和 ClickOnce 说明为什么不行（[ADR 0053](docs/adr/0053-open-other-file-types.md)）。光盘映像 .iso：挂载后运行光盘的安装程序，Wine 里是光驱盘，多张盘的游戏可以在访达里换盘（[ADR 0057](docs/adr/0057-open-iso.md)）。压缩包 .zip .7z .rar：解压到旁边的文件夹再运行里面的程序，中文 Windows 上做的 zip 文件名不乱码（[ADR 0059](docs/adr/0059-open-archives.md)）。注册表文件 .reg：先列出会改什么（开机自动运行这类改动单独提醒），确认后导入到对应的环境（[ADR 0061](docs/adr/0061-open-reg.md)）。`keainie open <文件> --with <程序>` 用指定的 Windows 程序打开 Mac 上的文件（文件所在的文件夹映射成盘符，不能是整个用户主目录，[ADR 0107](docs/adr/0107-open-file-with-program.md)）；直接打开 Keainie.app 时窗口里有同样的「用 Windows 程序打开文件…」（[ADR 0109](docs/adr/0109-app-open-with.md)）。双击见下一行 |
| 启动器：`keainie launcher create <环境> <程序>` | 本机实测：把环境里的程序做成 `~/Applications/Keainie/<名字>.app`，图标从程序里取，在启动台、聚焦搜索、Dock 里点一下就运行；启动失败时弹窗说明原因。比如给 Windows 版 Steam 建一个「Steam（Windows）」（[ADR 0055](docs/adr/0055-mac-launchers.md)）。按住 Option 双击启动器，先改清晰度、界面缩放、图形、Windows 任务栏再启动（[ADR 0077](docs/adr/0077-launcher-settings-before-launch.md)） |
| Steam 游戏的启动器：`keainie steam sync <环境>` | 本机用假 Steam 实测：Windows 版 Steam 里装好的游戏各有一个 `~/Applications/Keainie/<游戏名>.app`（图标取游戏的），点了由 Windows 版 Steam 启动（正版验证、成就、云存档照常）；在 Keainie 里运行 Steam 时自动建，卸载的移到废纸篓（更新中的、外接硬盘没接上的不算卸载），你删掉的不自动建回来。下载和更新还是在 Windows 版 Steam 里做；只能玩你账户里有的游戏；带 EasyAntiCheat、BattlEye 的不建；VAC 这类认不出来的照常建，并提醒联网对战有风险（[ADR 0069](docs/adr/0069-steam-game-launchers.md)、[0070](docs/adr/0070-steam-sync-safety.md)） |
| 双击 exe：Keainie.app（`scripts/build-app.sh --install`，要 Xcode） | 本机实测：装好后在访达里双击 exe 就用 `keainie open` 运行，进度窗口在程序启动后收起、出错时弹出来；从网上下载的程序第一次打开前先确认（Wine 不是安全沙盒）；打不开的说明原因。各种文件双击时怎么处理见下面「试用」里的表；.reg 先弹框列出会改什么、点「导入」才导入（[ADR 0051](docs/adr/0051-keainie-app.md)、[0053](docs/adr/0053-open-other-file-types.md)、[0066](docs/adr/0066-more-windows-file-types.md)）。一句话安装下载 CI 预先构建好的包（只有本机自签，没有苹果开发者签名，[ADR 0105](docs/adr/0105-prebuilt-app-package.md)），也能从源码装（见下面「试用」）。Gcenx 构建不再留成 `.app` 包，免得系统拿它打开 exe（[ADR 0052](docs/adr/0052-runtime-not-an-app.md)） |
| `keainie mcp`（本机 stdio） | 可用：12 个工具（不能删环境），官方 MCP inspector 实测通过；怎么接到 Claude 见 AGENTS.md |
| D3D12 | 初步，两条路：Wine 自带的 vkd3d → MoltenVK（`--graphics wined3d`，功能级别只到 11_0）；自己写的 D3D12 → Metal（`--graphics keainie-d3d12`，试验，到 12_0，[ADR 0315](docs/adr/0315-own-d3d12-in-the-launcher.md)），影之刃零第一关能玩，最低画质，边跑边快速转视角边打 53～60 帧（屏幕上限 60；还没和敌人真打），别的游戏还没试（[调研](docs/research/d3d12.md)） |
| 原生界面、局域网 MCP | 未开始，见 [路线图](docs/ROADMAP.md) |

## 做不到的事（如实说明）

- **带内核级反作弊的网游不支持**，本项目也不会去绕过反作弊。
- **DirectX 12** 游戏：我们自己写的那条路还在试验，只在一款游戏上玩过，不承诺别的能跑。
- **依赖 Rosetta 2**：x64 游戏靠它转译。苹果说 macOS 27 之后会收紧 Rosetta（[Apple 公告](https://developer.apple.com/news/?id=w5ngl9k2)），
  长期替代路线在研究中。
- **不是安全沙盒**：Windows 程序和你本人一样能读写 Mac 上的文件。新环境不再把整个 Mac 磁盘映射成 `Z:` 盘，只映射要运行的程序所在的文件夹（[ADR 0075](docs/adr/0075-no-whole-disk-z-drive.md)），
  程序不会顺手看到整个磁盘；但 Wine 有不经过盘符的路径写法，有意读写的程序挡不住。以前建的环境 `Z:` 还是整个磁盘。
  新环境的文稿、下载等文件夹虽然不再链到 Mac 上的同名文件夹，也只是不让存档乱放，不是防护。只运行你信任的程序。
- 不是所有 Windows 软件都能在兼容层里运行。需要真正 Windows 的软件，以后可以用可选的虚拟机（需要你自己的 Windows 许可证）。

## 试用（开发者）

需要 Rust 工具链。

```bash
git clone https://github.com/LexZeon/keainie.git ~/keainie
cd ~/keainie && cargo install --path crates/keainie --locked
keainie doctor
```

想在访达里双击 exe 就运行，再装 Keainie.app（要 Xcode 命令行工具，约 1 分钟；装进「应用程序」，exe 的默认打开程序变成 Keainie）。
上面「安装」那一行做的就是这些：

```bash
cd ~/keainie && scripts/build-app.sh --install
```

装好以后各种 Windows 文件在访达里双击是这样的（[ADR 0066](docs/adr/0066-more-windows-file-types.md)）：

| 文件 | 双击时 | Keainie 怎么做 |
|---|---|---|
| .exe .msi .msp .bat .cmd .vbs .lnk | 用 Keainie | 运行程序；.msi .msp 用 msiexec 安装、打补丁；.vbs 用 Wine 的 wscript 运行；.lnk 只认环境里的快捷方式。从网上下载的第一次打开前先问你。安装包装好后，新装的程序能认出唯一一个时，自动在「应用程序/Keainie」里建好它的启动器（[ADR 0103](docs/adr/0103-installer-launcher-from-app.md)） |
| .reg | 用 Keainie | 先列出会改注册表的哪些地方，你点「导入」才导入到环境里 |
| .rar .chm | 没装别的程序时用 Keainie；装了解压软件、CHM 阅读器就用它们，Keainie 在右键「打开方式」里 | .rar 解压到旁边的文件夹再运行里面的程序；.chm 用 Wine 打开帮助文档 |
| .zip .7z .iso | 系统自己处理（解压、挂载）；要用 Keainie 就右键「打开方式」 | 解压后运行里面的程序；挂载光盘、运行光盘上的安装程序。光盘带 SafeDisc 这类要装驱动的防拷贝时，先提示游戏可能启动不了（[ADR 0074](docs/adr/0074-disc-copy-protection-hint.md)） |
| .vbe .jse .wsf .hta .pif .scr .msu .appref-ms .application .appx .msix | 没装别的程序时用 Keainie | 不运行，说明为什么：加密脚本和 .wsf 是 Wine 的 wscript 不认的格式，.hta 要的 mshta 在 Wine 里是空壳，.pif 是 DOS 程序的设置，.scr 是屏幕保护程序（常被病毒冒充，确定可靠可以用命令行运行），.msu 是 Windows 更新包，.appref-ms .application 是 ClickOnce，.appx .msix 是商店应用包 |
| .js | 不归 Keainie（Mac 上它是 JavaScript 源码） | 确定是 Windows 脚本的话：`keainie run <环境> wscript <文件的 Windows 路径>` |
| .dll .sys .inf .cab .img .cpl | 不归 Keainie | `keainie open` 会说明为什么不能单独打开（程序库、驱动、组件……） |

Keainie.app 现在只能这样从源码装：它是本机自签的，没有苹果开发者证书的签名和公证。把这样的 App 发给别人，对方从网上下载后
Gatekeeper 会拦下来；macOS 15 起右键「打开」也绕不过去，要去「系统设置 → 隐私与安全性」点「仍要打开」。所以在决定要不要加入
Apple Developer Program 之前，不发预编译的 Keainie.app。

给 agent 的部署说明见 [AGENTS.md](AGENTS.md)，架构见 [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)。

### 帮忙测别的芯片

Keainie 现在只在 M2 Max 上实测过。有 M3 以后的 Mac（或者别的 M1、M2）的话，跑一下测试脚本，把报告贴进
[「硬件测试报告」issue](https://github.com/LexZeon/keainie/issues/new?template=hardware-report.yml)，
不同芯片的结果就能放在一起比（步骤在 issue 模板里；要 mingw-w64，大约 15 分钟）：

```bash
scripts/bench.sh target/release/keainie   # 报告写在 bench-report.md，用户名、电脑名、家目录路径已经换掉
```

## 许可证

MIT。
