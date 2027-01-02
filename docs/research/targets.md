# 目标清单：离「在 Mac 上用 Windows」还剩多少（ADR 0304）

终点（用户 2026-12-18）：**任意 Windows 软件都能在 Mac 上跑**，游戏只是其中一类。这一页是数「还剩多少」的尺子：
挑一批有代表性的真软件，每个按同一套档打分，两条路（现在发给用户的默认运行时、自己写的底座）各记一列。

## 打分

每个软件每条路 0～5 档，上一档没到不算下一档：

| 档 | 软件 | 游戏 |
|---|---|---|
| 0 | 没试，或者装不上 | 同左 |
| 1 | 能装（安装包跑完，或者解压出来） | 能装（经 Steam 或安装包） |
| 2 | 能开：主窗口出来，不崩 | 能进主菜单 |
| 3 | 能用：核心操作做完（各项写在下表，比如存一个文件、打开一个网页） | 能玩：进到游戏里，键盘鼠标或手柄有反应，玩 1 分钟不崩 |
| 4 | 中文：中文显示对、能用输入法打中文（软件里有输入框的） | 中文显示对；有聊天框的能打中文 |
| 5 | 够快：启动和核心操作不比参照慢 20% 以上（参照写在下表） | 帧率不比参照低 20% 以上 |

**还剩多少 = 1 − 所有格子的档数之和 ÷（5 × 格子数）**，两条路分开算。参照：有 Mac 原生版的比原生版，没有的比同一台机器上的
CrossOver 或者公开的 Windows 实测数字（写明出处）。

## 规矩

- 只从官方或可信的来源下（软件官网、官方的 GitHub 发布页、Steam）。下载的东西不可信：每个放自己的文件夹，测完把程序、环境、缓存删干净。
- 不带反作弊的才测；带 VAC 的只测单机、不进联机服务器；带别的反作弊（BattlEye、EasyAntiCheat、厂商自己的）的不测，不绕。
- 要登录、点许可协议、系统授权弹窗、花钱的，停下来请用户本人做。
- 每次测完把档数、版本、日期、哪条路、卡在哪写进下表，卡住的进困难地图或 BACKLOG。

## 游戏（Steam 上不带反作弊的）

反作弊一栏先按记得的写，正式测之前每个再用公开资料核一遍，核过的写出处，没核的写「待查」。

| 游戏 | 引擎、图形（待查的写待查） | 反作弊 | 默认运行时 | 底座 |
|---|---|---|---|---|
| Terraria | XNA / FNA，D3D | 无（待查） | 0 | 0 |
| tModLoader | 同上，.NET | 无（待查） | 0 | 0 |
| Pummel Party | Unity | 无（待查） | 0 | 0 |
| Travellers Rest | Unity | 无（待查） | 0 | 0 |
| Draw & Guess | Unity | 无（待查） | 0 | 0 |
| Escape the Backrooms | Unreal | 待查 | 0 | 0 |
| Subnautica 2 | Unreal（抢先体验） | 待查 | 0 | 0 |
| Dark Hours: Prologue | Unreal | 待查 | 0 | 0 |
| Liar's Bar | Unity | 无（待查） | 0 | 0 |
| MECCHA CHAMELEON | 待查 | 待查 | 0 | 0 |
| Counter-Strike 2（只测单机） | Source 2，D3D11 | VAC（只管联机） | 0 | 0 |
| Dota 2（只测单机） | Source 2，D3D11 | VAC（只管联机） | 0 | 0 |
| DOOM Retro + Freedoom（开源，ADR 0294） | SDL2，D3D11 | 无 | 2（进得去，键盘鼠标没量） | 3（v5-13，里程碑 M4） |
| osu!lazer（开源，v5-20 加，里程碑 M6） | .NET 8 自带运行时，SDL3，D3D11 | 无（不登录、只玩单机） | 2（进得去） | **3**（v5-25：打完自己做的谱面 72 个全 GREAT、出声，M6 验收） |
| Muck（免费，v5-111 加，里程碑 M13） | Unity，D3D11 | 无 | 2（进得去，量过主菜单 138 帧） | **3**（在底座自己的 Steam 里下、从 Steam 里点开、联网进局，边走边快转边打边跳 114 帧；主菜单 144 帧） |
| 影之刃零 Phantom Blade Zero（v5-27 加，用户买的，3A 主力测试对象） | 虚幻 5.7，只有 D3D12（要 SM6） | 无；有 Denuvo 一类的加壳（只正常跑，不绕） | **3**（v5-90：图形后端选我们自己写的 `keainie-d3d12`，从 Steam 里点开始，进主菜单、走完序章、和第一个对手左殇真打，键盘鼠标都有反应，一局二十来分钟不崩；边跑边快速转视角、同时攻击、跳 57～59 帧，屏幕 60 赫兹、画质最低。中文界面还没切过去看，参照也还没有，所以不算 4、5 档） | 0 |

不测：PUBG（BattlEye）、VRChat（EasyAntiCheat）、绝区零（厂商自己的反作弊）；SteamVR 和 VR 软件（没有头显）。

## 日常软件

从官网或官方 GitHub 发布页下 Windows 版。「核心操作」是打到第 3 档要做完的事。

| 软件 | 类 | 核心操作 | 参照 | 默认运行时 | 底座 |
|---|---|---|---|---|---|
| 7-Zip | 安装包、工具 | 压缩一个文件夹、再解开，内容一样 | Mac 原生版（官方的 `7zz`，同版本） | 3 | 3 |
| Notepad++ | 编辑器（Win32） | 新建、打一段中文、存盘、再打开 | Windows 公开数字 | 2 | 3 |
| Everything（voidtools） | 工具 | 建好索引，搜到一个文件 | 同上 | 2 | 3 |
| Visual Studio Code | Electron | 打开一个文件夹、编辑、存盘 | Mac 原生版 | 2 | 3 |
| Firefox | 浏览器（自己的引擎） | 打开一个本地网页、填一个表单 | Mac 原生版 | 2 | 3 |
| Chromium（官方快照） | 浏览器（Chromium） | 同上 | Mac 原生版 | 0 | 3（Chrome for Testing：开网页、填表单、下载，M12） |
| LibreOffice | 办公 | 新建表格、算一个公式、存成 xlsx | Mac 原生版 | 3 | 3（写一页，存成 docx 和 PDF，M12） |
| SumatraPDF | 阅读器 | 打开一个 PDF、翻页、搜字 | Windows 公开数字 | 2 | 3 |
| GIMP | 图像 | 打开一张图、裁剪、导出 | Mac 原生版 | 3 | 3（新建、画一笔、存成 PNG，M12） |
| VLC | 媒体 | 放一段本地视频，有声音 | Mac 原生版 | 3 | 3 |
| Python（官方安装包） | 开发 | 装好，跑一个脚本 | Mac 原生版 | 3 | 4 |
| 开源的 32 位程序二十二个（下面「2026-12-24 夜里」） | 工具、编辑、网络、媒体、小游戏 | 各开一遍、做一两件它的本行 | 无 | 没量 | 3（十九个） |
| Blender（Steam） | 3D | 打开默认场景、渲染一帧 | Mac 原生版 | 0 | 0 |
| Wallpaper Engine（Steam） | 应用 | 能开、能预览一个壁纸（B99） | 无 | 0 | 0 |

以后按测出来的问题往里加：国内常用的（要登录的只测到能开）、带驱动或服务的、32 位老程序、.NET 程序。

## 现在

| 日期 | 默认运行时 | 底座 | 量了什么 |
|---|---|---|---|
| 2026-12-18（ADR 0304） | 还剩 100% | 还剩 100% | 定下清单，都没量 |
| 2026-12-18（ADR 0305） | 7 / 130，**还剩 94.6%** | 1 / 130，**还剩 99.2%** | 7-Zip、Notepad++、Everything |
| 2026-12-18（ADR 0307） | 7 / 130，还剩 94.6% | 2 / 130，**还剩 98.5%** | 底座上 7zFM 不崩了，主窗口出来 |
| 2026-12-18（ADR 0308） | 12 / 130，**还剩 90.8%** | 4 / 130，**还剩 96.9%** | SumatraPDF、Python |
| 2026-12-18（ADR 0309） | 12 / 130，还剩 90.8% | 6 / 130，**还剩 95.4%** | 底座上 Python 拿到随机数，脚本跑通 |
| 2026-12-19（手册轮次账 v5-2） | 12 / 130，还剩 90.8% | 8 / 130，**还剩 93.8%** | 底座上 7-Zip 命令行压、解对（3 档），Python 在 Mac 终端里中文对（4 档） |
| 2026-12-19（手册轮次账 v5-12） | 14 / 130，**还剩 89.2%** | 10 / 130，**还剩 92.3%** | 默认运行时 VS Code 2 档（v5-10）；底座 SumatraPDF 打开中文 PDF、翻页、搜字（3 档，里程碑 M3） |
| 2026-12-19（手册轮次账 v5-13） | 16 / 130，**还剩 87.7%** | 13 / 130，**还剩 90.0%** | DOOM Retro：默认运行时进得去（2 档），底座键盘走、鼠标转身开枪、存读档、全屏、出声，玩 1 分钟不崩（3 档，里程碑 M4） |
| 2026-12-19（手册轮次账 v5-16） | 16 / 130，还剩 87.7% | 16 / 130，**还剩 87.7%** | 底座 Notepad++ 打开中文文件、打字、存盘（3 档，里程碑 M5 的一半） |
| 2026-12-19（手册轮次账 v5-17） | 16 / 130，还剩 87.7% | 19 / 130，**还剩 85.4%** | 底座 Everything 按文件夹建索引、搜到文件、导出结果（3 档，里程碑 M5 做完） |
| 2026-12-19（手册轮次账 v5-18） | 27 / 130，**还剩 79.2%** | 19 / 130，还剩 85.4% | 默认运行时第一次量 VLC、GIMP、LibreOffice（3 档）、Firefox（2 档）；GIMP 要补上 `C:\windows\Fonts` 里的字体才看得清 |
| 2026-12-19（手册轮次账 v5-20） | 29 / 135，还剩 78.5% | 19 / 135，还剩 85.9%（加了一行，分母变大） | 加 osu!lazer 一行（里程碑 M6）：默认运行时 2 档，底座 0 档 |
| 2026-12-19（手册轮次账 v5-25） | 29 / 135，还剩 78.5% | 22 / 135，**还剩 83.7%** | 底座 osu!lazer 能玩（3 档，里程碑 M6 做完） |
| 2026-12-23（手册轮次账 v5-91 补记） | 31 / 135，**还剩 77.0%** | 22 / 135，还剩 83.7% | 默认运行时加我们自己写的 D3D12：影之刃零能玩（1 → 3 档） |
| 2026-12-24（手册轮次账 v5-96） | 31 / 135，还剩 77.0% | 30 / 135，**还剩 77.8%** | 底座：VLC、VS Code、Firefox 头一次有了档（里程碑 M9） |
| 2026-12-24（手册轮次账 v5-97） | 31 / 135，还剩 77.0% | 31 / 135，**还剩 77.0%** | 底座 Firefox 填表单、开标签、下载、放视频（2 → 3 档，里程碑 M9 做完），两条路打平 |
| 2026-12-26（手册轮次账 v5-101） | 31 / 135，还剩 77.0% | 31 / 135，还剩 77.0% | 档位没变；底座头一回从 Keainie 里双击装、点图标开（里程碑 M11），以前都是脚本直接起的 |
| 2026-12-30（手册轮次账 v5-116 补记） | 33 / 140，还剩 76.4% | 43 / 140，**还剩 69.3%** | 底座：Chrome、LibreOffice、GIMP（M12 就做到了，一直没补分）、Muck |

格子数每条路 28 个（游戏 15、软件 13；加了一行 Muck，以前的行按 27 个、26 个算）。没量的格子按 0 算，所以这个数会随着量得多掉得快，不全是软件变好了。
默认运行时上 Steam、CS2 这些用户一直在用的还没按尺子量，量了会掉一大截。

## 第二把尺子：随手挑的，头一次就开得了几成（2026-12-30，里程碑 M14）

固定的单子会越量越准，却答不了「任意软件」：单子上的每一款都修过。所以另记一把：**挑没碰过的，每款另走一种框架，挑的时候不知道会不会成，
不为它改任何东西，头一次就做得完平常的一件事、看着也没有明显做错的，占几成。** 修好以后再开的另记一列，不算进头一列。

| 批 | 日期、底座 | 头一次就开得了 | 其中没有明显做错的 | 照出的根修完以后 |
|---|---|---|---|---|
| 第一批十四款 | 2026-12-30，v5-112 | 9 / 14 | 9 / 14 | 14 / 14 开到主界面 |
| 第二批二十款 | 2026-12-30，v5-113 | 14 / 20 | 9 / 20 | 16 / 20；剩 DevWinUI Gallery（往前走了一道，停在 ALPC 端口）、NanaZip（系统 XAML），PhotoDemon、MusicPlayer2 缺另装的运行库，会说缺哪个 |
| 第三批二十款 | 2026-12-31，v5-125 | 17 / 20 | 没分开数 | 18 / 20，十八款每款做成一件平常的事（v5-128）；剩 TrafficMonitor 缺 mfc140u（B271）、STranslate 自己要另装 .NET 10 |
| 第四批二十款 | 2027-01-01，v5-127 | 16 / 20 | 没分开数 | 20 / 20，每款做成一件平常的事（v5-129） |
| 第五批二十款 | 2027-01-01，v5-129 | 16 / 20 | 14 / 20 | 20 / 20 开得到，十六款做成一件平常的事（v5-130）；两款要另装 .NET，其中一款还要换成 OpenGL 画 |
| 第六批二十款 | 2027-01-01，v5-130 | 18 / 20 | 15 / 20 | 20 / 20 开得到，十八款做成一件平常的事（v5-131）；Moonlight、Supersonic 要连别的电脑，只到设置页和登录框 |
| 第七批二十款 | 2027-01-01，v5-131 | 16 / 20 | 没分开数 | 19 / 20 开得到，十八款做成一件平常的事（v5-132）；PCSX2 没有 BIOS 只到主界面；剩 Playnite 要 Windows PowerShell 的程序集（B320） |
| 第八批二十款 | 2027-01-01，v5-132 | 18 / 20 | 没分开数 | 19 / 20 开得到，十七款做成一件平常的事（v5-133）；Cemu、mGBA 没有游戏只到主界面；剩 LibreHardwareMonitor 要重编 Mono 的类库（B326） |
| 第九批二十款 | 2027-01-01，v5-133 | 20 / 20 | 15 / 20 | 二十款都开到主界面，十七款做成一件平常的事（v5-134）；头一次 TigerVNC 收不到鼠标、OpenTTD 一开局就崩；Betaflight 没有飞控、UAD-ng 没有手机、Kodi 没有片库，没做成事，算没过 |
| 第十批二十款 | 2027-01-01，v5-134 | 18 / 20 | 16 / 20 | 二十款都开得到、每款做成一件平常的事（v5-135 十八款，v5-136 加 Starward、ContextMenuManager）；头一次 Simutrans 没有字、Ditto 双击没反应、ContextMenuManager 弹框的按钮空白、Starward 卡在欢迎页；PDF 补丁丁、Motrix 停在条款那一步，换了别的 |
| 第十一批二十款 | 2027-01-01，v5-136 | 20 / 20 | 19 / 20 | 没过的是 GitHub Desktop：仓库建好了、提交也成，可一进去就弹报错框（它带的 git-lfs 一启动就问「Negotiate」安全包，我们没有；v5-137 写好以后二十款全做成）；Collapse Launcher、OpenToonz 停在条款那一步，换了别的 |
| 第十二批二十款 | 2027-01-02，v5-137 | 16 / 20 | 13 / 20 | 十九款开得到，十九款做成一件平常的事：Pale Moon 的粗体中文、mRemoteNG 的属性表和里头的 PuTTY、electerm 的终端、Dependencies、TiddlyDesktop 都好了（TiddlyDesktop「建一个空库」会退，真 Windows 上一样，是它自己的毛病，改成加一个现成的库、写一条）；PDF4QT 要的朗读写好了，打开了一份三页的 PDF（v5-138）；剩 Wings 3D（B341）；Money Manager Ex 停在条款、AssaultCube 要先装的 OpenAL 带条款，换了别的 |
| 第十三批二十款 | 2027-01-02，v5-139 | 19 / 20 | 19 / 20 | 没过的是 Praat：一开就拿 `sscanf "%td"` 自查，我们不认；整类重写以后二十款全做成（顺手照出来它的菜单条是空的：插菜单项时说的那一项不在，真 Windows 加在最后，我们没加）；GanttProject 停在条款那一步，换了 Ludusavi |
| 第十四批二十款 | 2027-01-02，v5-140 | 19 / 20 | 16 / 20 | 四款照出四类根：Captura 录完弹「问不到任务栏」，Giada 一开声音就弹空白的警告框，Archi 的欢迎页整个空白，Kinovea 一开就崩。四类各照真机修完以后 20 / 20（Kinovea 打开一段片子、走几帧、画一条线都成）；BespokeSynth 停在条款那一步，换了 Surge XT |

## 测量记录

### 十四款没碰过的软件（2026-12-30，v5-112 那份底座，无窗口）

随手挑的，每款另走一种框架，挑的时候不知道会不会成。**9 / 14 开得了、平常的事做得成**：dnSpyEx、KeePass、Trilium Notes、Umi-OCR、Shotcut、Aegisub、JabRef、Luanti（每秒 60 帧）、DDNet（118 帧）。
不行的五款：ILSpy、SourceGit 窗口空白（合成器的虚拟表面），Readest、Tiny RDM、DevToys 走不过 WebView2。根和下载地址在 [fourteen-apps.md](fourteen-apps.md)。三个根都修了：五款都开得到主界面（DevToys 停在要点同意的条款框），合成一棵树以后还没重扫。

### 又二十款没碰过的软件（2026-12-30，无窗口）

**14 / 20 开得了**：PowerShell、NAPS2、小熊猫 C++、TuxGuitar、ArcCreate（这五款有明显做错的），QuickLook（慢）、Janice、Thonny、Gaphor、Pixelorama、AutoHotkey、Krokiet、WinMerge、Double Commander。
不行的六款：VNote（共享贴图）、Butterfly（着色器编译器）、PhotoDemon（VB6 运行库）、MusicPlayer2（要另装 VC 运行库，也不说）、DevWinUI Gallery（等待完成包）、NanaZip（系统 XAML）。逐条见 [twenty-apps.md](twenty-apps.md)。

### 第三批：又二十款没碰过的软件（2026-12-31，v5-125 那份底座，无窗口）

头一次十七款开得到主界面，当天修好一款，十八款。没成的两款：TrafficMonitor 缺 `mfc140u.dll`（B271），STranslate 自己要另装 .NET 10 桌面运行时。
做成一件平常事的十五款：Notepad3、PicView、ImageGlass、Notepad--、Subtitle Edit、PE-bear、Unciv、CherryTree、LibreSprite、DOSBox Staging、MPC-BE（放得出视频），
v5-127 又多六款：ConEmu、WindTerm、Tabby（带 Clink）里打命令、改命令、翻历史（[命令行](cmdline.md)），Lapce 写一段、存盘、终端里打命令，
Flow Launcher 按 Alt+空格叫出来、算数、有小图标（[文件的缩略图](file-pictures.md)），UniGetUI 搜 7zip 列出七款。
v5-128 补上最后一款：ScreenToGif 在画板上画几笔、录成动图、存盘，录屏幕七秒 107 帧（[手势识别库](gestures.md)）。
能开的十八款每款都做成了一件平常的事。

三批合起来：头一次 9/14、14/20、17/20。

### 第四批：再二十款没碰过的软件（2027-01-01，v5-127 那份底座，无窗口）

都从官方或官方 GitHub 发布页下，核对过摘要。MuseScore、Tiled 只有 msi，用我们自己的安装程序解开。
头一次十六款开得到主界面。四款没开成的根都不在那一款软件上：

| 软件 | 看到的 | 根 |
|---|---|---|
| System Informer 4.0 | 自己崩 | 系统共享页（0x7ffe0000）里十几格空着，它不经系统调用直接读 |
| Rainmeter 5.0.4 | 一开就退 | 盯文件夹没有长记录（`ReadDirectoryChangesExW`）；分层窗口不带图只换透明度时图没了 |
| TreeSheets 2.27.6 | 先弹一个警告框 | 系统库自报的文件版本是 Wine 的，它判成「没用对清单」；六百多个库一个都没对上 |
| Wireshark 5.0.1（开得到，连弹七个缺库框） | | 上级用 `SetDllDirectory` 说过的文件夹，子进程没接着用 |
| Neovide 0.17.7 | 退出 101 | 成品里 D3D12 一直不通：Wine 的 d3d12 认不得 DXMT 的 dxgi（v5-129 修好，[ADR 0407](../adr/0407-own-d3d12-in-the-base.md)） |

修后二十款，每款做成一件平常的事：

| 软件 | 框架 | 做成的事 |
|---|---|---|
| Greenshot 1.3.328 | WinForms | 打开一张图到它的编辑器 |
| Pencil2D 0.7.2 | Qt 5 | 画一笔，存成动画文件 |
| TreeSheets 2.27.6 | wxWidgets | 新建一张表，填两格 |
| x64dbg 2026.05.27 | Qt，调试器 | 调试一个小程序：停在入口、往下跑到结束 |
| Prism Launcher 12.0.0 | Qt 6 | 联网列出版本，新建一个实例（下载到一半我停了） |
| System Informer 4.0 | 直接用系统调用 | 列出进程，用了多少处理器、内存、读写都有数 |
| Zotero 11.0.1 | Gecko | 新建一条书目，填书名 |
| Rainmeter 5.0.4 | 分层窗口 | 桌面小部件在走 |
| Geany 2.1 | GTK 3 | 打字，存成文件 |
| Xournal++ 1.3.8 | GTK 3 | 手写一笔 |
| Wireshark 5.0.1 | Qt 6 | 打开一份抓包，六个包解得对 |
| LosslessCut 3.70.2 | Electron、ffmpeg | 打开一段视频，导出一份 |
| GoldenDict-ng 26.11.3 | Qt WebEngine | 联网查一个词 |
| Mindustry 160.9 | Java、LibGDX | 开一局自定义地图，在跑 |
| SolveSpace 3.3 | 自绘、OpenGL | 画一个带约束的方块，存盘 |
| QOwnNotes 27.1.0 | Qt 6 | 走完向导，笔记开得到 |
| Qalculate 5.13.2 | Qt 6 | 2^10+√16＝1028 |
| MuseScore 4.7.8 | Qt Quick | 新建长笛谱，写八个音 |
| Tiled 1.12.2 | Qt 6 | 新建一张地图，存盘 |
| Neovide 0.17.7 | winit、Skia，DirectX 12 | 接上 nvim，打两行字（v5-129） |

### 第五批：再二十款没碰过的软件（2027-01-01，v5-129 那份底座，无窗口）

都从官方或官方 GitHub 发布页下，核对过摘要。Zed、Pinta 只有安装向导，换成 Chatterino、Czkawka。头一次十六款开得到主界面：

| 软件 | 看到的 | 根 |
|---|---|---|
| WezTerm、ImHex | 「没有 OpenGL」「要 3.1，只给 2.1」 | 我们早做好的新版 OpenGL（Mesa）没随包发；放进去两款都开 |
| Git Extensions | 要 .NET 10 | 真 Windows 上也弹同一个框；装上就开。开仓库时另弹「没做」：窗口的任务栏身份（补丁 1035） |
| PixiEditor | 要 .NET 8，装上后说 no interop was found | 它默认让 Vulkan 和 Direct3D 11 共用贴图，还没做（B312）；用 `--opengl` 开得了 |
| Chatterino（开得到） | 右边、下边一条白 | 窗口形状变了以后客户区大小没告诉程序 |
| Czkawka（开得到） | 窗口外圈该透明的是黑的 | 透明窗口整类，见 [glass-windows.md](glass-windows.md) |

修后二十款全开得到；十六款做成一件平常的事，PPSSPP、ScummVM、LMMS、LocalSend 四款只到主要界面：

| 软件 | 框架 | 做成的事 |
|---|---|---|
| PPSSPP | 自带界面，D3D11 | 只进了设置，没有游戏可试 |
| Lite XL | SDL、Lua | 打字，存成文件 |
| CudaText | Lazarus | 打字，存成文件 |
| Alacritty | Rust、OpenGL、伪控制台 | 打命令，看到结果 |
| WezTerm | Rust、OpenGL | 打命令，看到结果 |
| ImHex | Dear ImGui、OpenGL | 新建一个文件，字节表和模式编辑器都在 |
| Sioyek | Qt、OpenGL | 打开一份 PDF，翻页 |
| ScummVM | SDL | 只进了设置，没有游戏可试 |
| Yaak | Tauri、WebView2 | 建一个工作区 |
| Blockbench | Electron、WebGL | 新建模型，加一个方块 |
| Cutter | Qt 6 | 分析一个小程序，看到函数 |
| LMMS | Qt 5 | 打开钢琴窗；没写音、没放声音 |
| DBeaver | Java、SWT | 连示例库，列出表和视图 |
| Freeplane | Java、Swing | 新建导图，加一个节点 |
| PixiEditor | Avalonia | 新建画布，画一笔 |
| Czkawka | GTK 4 | 找出重复的文件 |
| Flameshot | Qt 6 | 框选屏幕一块，工具条都在 |
| Chatterino | Qt 6 | 匿名进一个频道，看到消息 |
| LocalSend | Flutter | 开到收件页（会在局域网里广播自己，马上关了） |
| Git Extensions | WinForms、.NET 10 | 打开一个小仓库，看三次提交 |

同一天为了试 DirectX 12 另开了三款，不算进这一批：Godot 4.8 的三维场景第一次就画对，约 119 帧；Ruffle 放自己做的小动画（先补了着色器 5.1 版的资源数组）；
Rio 终端打得了命令（它默认开 PowerShell，成品里没有引擎，一开就退，要 `-e cmd`，B150）。

### 第六批：再二十款没碰过的软件（2027-01-01，v5-130 那份底座，无窗口）

都从官方或官方 GitHub 发布页下，GitHub 上的核对过摘要；Emacs、MKVToolNix、KeePass、RetroArch、Sublime Text、Audacious、Kdenlive、OpenRA、Explorer++
官网没给摘要，只有加密连接。开以前换掉四款：Halloy 没有 Windows 包，Gephi 只有安装向导，darktable 的安装包拆不开，VirtualDub2 一开是许可框；
换成 Aegisub、Helix、Audacious、WinDirStat。头一次十八款开得到主界面：

| 软件 | 看到的 | 根 |
|---|---|---|
| calibre | 一开就退 | Python 对 NUL 问当前位置，我们答错误；Python 做的图形程序都会碰到（补丁 1036） |
| Supersonic | 一开就崩 | 播放控制只有第一代接口（补丁 1037） |
| Explorer++（开得到） | 信息栏发黑、文件夹图标是白纸 | GDI+ 借了程序的画面不还原（1038）；系统图标的编号和次序（1039） |
| Sublime Text（开得到） | 标签和状态栏的字特别细 | 按 LOGFONT 挑字体时，没说粗细就给了最细的一份（1042） |
| Moonlight（开得到） | 说没有能用的视频硬件解码 | Direct3D 11 的视频解码还没做（B316） |

修后二十款全开得到：

| 软件 | 框架 | 做成的事 |
|---|---|---|
| Supersonic | Go、Fyne、OpenGL | 到主界面，弹连服务器的框；没有服务器，停在这 |
| calibre | PyQt 6 | 走完向导，主界面列出一本书和封面，阅读器打开一份文字 |
| Emacs | 自己的界面 | 新建文件、写字、存盘 |
| Kdenlive | KDE、MLT | 导入一段视频，读出参数，监看窗口有画面 |
| Aegisub | wxWidgets | 写一行字幕，存成 .ass |
| MKVToolNix | Qt 6 | 读进 mp4，合成出 mkv |
| KeePass | WinForms、.NET Framework | 打开密码生成器 |
| OpenRA | .NET、SDL 2 | 下好内容，开一局遭遇战 |
| Explorer++ | Win32 | 进 C 盘、Program Files |
| Sublime Text | 自绘 | 打字 |
| Lapce | Rust、wgpu | 在里头的终端打 dir |
| draw.io | Electron | 画一个方框，写上字 |
| PrusaSlicer | wxWidgets、OpenGL 三维 | 打开一个方块，切好片 |
| Audacious | GTK、Qt | 读进一段音频的曲目信息；台子没有声音设备，没放 |
| PDFsam Basic | JavaFX | 把两页 PDF 转 90 度，存出来 |
| Moonlight | Qt Quick | 只到设置页；要连另一台电脑才有画面（会在局域网里找电脑，看完就关） |
| RetroArch | 自带界面、Direct3D 11 | 键盘翻菜单，列出游戏资料库 |
| Bulk Crap Uninstaller | WinForms、.NET | 走完向导（联网的三样都没勾），搜到一个程序；没卸任何东西 |
| WinDirStat | Win32 | 扫一个测试文件夹，色块图画对 |
| Helix | 控制台 | 打字 |

九批合起来：头一次 9/14、14/20、17/20、16/20、16/20、18/20、16/20、18/20、20/20。最近三批开得到的 54/60，正好九成。
**这还不是 M14 的验收。** 验收看的是「头一次就做得完平常的一件事、没有明显做错的」那一列：第九批 15/20，第七、八批当时没分开数，补不回来。
从第十批起两列都在动手修以前记好，挑的时候避开没有设备、没有账号就做不成事的。
**按验收那把尺子数：第九批 15/20、第十批 16/20、第十一批 19/20，合起来 50/60，还差四款到九成（54）。** 
**第十二批头一次 13/20，第十、十一、十二批合起来 48/60，离 54 差六款，没过。** 往后滚：第十一、十二、十三批最多 52，所以要第十三、十四两批都好才够。
**第十三批头一次 19/20，第十一、十二、十三批合起来 51/60，离 54 差三款，没过。** 第十二、十三、十四批最多 52，也不够；要第十四、十五两批合起来至少 35/40。
**第十四批头一次 16/20，第十二、十三、十四批合起来 48/60，离 54 差六款，没过。** 第十五批要 19/20 才够（第十三、十四、十五批合起来）。

第十一批各做了什么（头一次，都在动手修以前记）：

| 软件 | 画界面用的 | 做了什么 |
| --- | --- | --- |
| XnView MP | Qt | 开一夹图，缩略图带 HEIC、WebP，看大图 |
| Obsidian | Electron | 建一个库、写笔记、看关系图 |
| MarkText | Electron | 写几行 Markdown 存盘 |
| GitHub Desktop | Electron、git | 建仓库、提交两次；进去时弹报错框，算没过 |
| Anki | PyQt6 网页引擎 | 加一张卡、背一遍 |
| SMPlayer | Qt6、mpv | 放一段自己造的片 |
| Kate | KDE 6 | 打字存盘 |
| Meld | GTK 3、Python | 照双击 msi 装好，比两份文件 |
| Scribus | Qt5 | 排一个文本框、打字 |
| ImageGlass | .NET WinForms | 开图、转图 |
| TuxGuitar | Java SWT | 放几个音符存下来 |
| Butterfly | Flutter | 手写几笔，自动存 |
| Wox | Go、Flutter | Alt+空格叫出来，搜到记事本打开 |
| Dungeon Crawl | SDL，32 位 | 开一局，自动探索几步 |
| AkelPad | 老式 Win32 | 打字存盘 |
| TreeSheets | wxWidgets | 加几格存盘 |
| raddebugger | 自己画、Direct3D 11 | 加目标、停在 main、单步 |
| klogg | Qt6 | 开一份日志，滤出 ERROR |
| Sonic Visualiser | Qt | 看一段声音的波形 |
| Teeworlds | SDL、OpenGL | 连自己本机的局，走、跳、开枪 |

第十二批各做了什么（头一次，都在动手修以前记）：

| 软件 | 画界面用的 | 做了什么 |
| --- | --- | --- |
| Detect It Easy | Qt 5 | 认一个 exe 是什么编的 |
| RawTherapee | GTK 3 | 开一张照片、导出 |
| Logseq | Electron | 写两条带链接的笔记 |
| Spek | wxWidgets、ffmpeg | 看一段声音的频谱 |
| Furnace | SDL、ImGui | 填几个音，导出 wav |
| ImageJ | Java AWT | 开图、量一块 |
| PDF Arranger | GTK 3、Python | 两份 PDF 合成五页 |
| QEMU | GTK 3 | 虚拟机的 BIOS 走完，里头联了网 |
| TurboWarp | Electron、WebGL | 搭几块积木跑起来 |
| Lagrange | SDL | 上网看一个 Gemini 页 |
| En Croissant | Tauri | 走几步棋 |
| muCommander | Java Swing | 两栏之间复制一个文件（便携包要另给 Java，真机也一样） |
| OpenTyrian | SDL | 开一局，打了几下 |
| Pale Moon | 自己的引擎 | 开本地网页、点链接；「你好」少了「你」，算没过 |
| mRemoteNG | WinForms、嵌 PuTTY | 属性表左边一栏整块黑，算没过 |
| electerm | Electron | 新标签一闪就没，算没过 |
| PDF4QT | Qt 6 | 没开：问朗读声音，答成功却给空的 |
| Dependencies | WPF | 没开：Mono 说没有 `pa-IN` |
| Wings 3D | Erlang、wxWidgets、OpenGL | 没开：同一段代码映射两份，改了看不见（B341） |
| TiddlyDesktop | NW.js | 没有窗口 |

第十三批各做了什么（头一次，都在动手修以前记）：

| 软件 | 画界面用的 | 做了什么 |
| --- | --- | --- |
| RSS Guard | Qt 6 | 加一个本机的订阅，看一篇中文文章 |
| LazPaint | Lazarus | 画一笔、存成 PNG |
| Ludusavi | Rust iced | 加一个自定的游戏、备份存档 |
| MyPaint | GTK 3、Python | 画一笔、存成 PNG |
| Nushell | 控制台 | 列文件夹、算一条管道 |
| Praat | 自己的 | 没开：`sscanf "%td"` 自查没过 |
| NetHack | Win32 图块 | 开局走三步 |
| Twine | Electron | 写一段、链出新的一段 |
| Ksnip | Qt 5 | 开图、加箭头、存 |
| Veusz | PyQt | 画一条正弦、导出 |
| Cute Chess | Qt | 走几步棋 |
| Mudlet | Qt、Lua | 连自己本机的小服务，发一句、收到回话 |
| Freeciv | GTK 4 | 开一局、走一回合 |
| KDiff3 | KDE | 比两份文件 |
| MusicBrainz Picard | PyQt 6 | 改歌名、写进 wav |
| MuPDF | Win32 | 开三页 PDF、翻页 |
| Jmol | Java Swing | 看一个分子、转 |
| Hourglass | WPF | 倒数十秒 |
| TrenchBroom | Qt、OpenGL | 新建地图、画一块、存 |
| Goxel | ImGui、OpenGL | 画几个体素、存 |

第十四批各做了什么（头一次，都在动手修以前记）：

| 软件 | 画界面用的 | 做了什么 |
| --- | --- | --- |
| Archi | Java SWT、网页控件 | 放两个框、连一条线、存；开头的欢迎页是空白，没算 |
| REHex | wxWidgets | 改一个字节、存 |
| Digital | Java Swing | 两个输入接一个与门，跑起来会亮 |
| Textadept | Qt | 写两行代码、存 |
| Zeal | Qt WebEngine | 下一份文档、搜一个词 |
| GDevelop | Electron、WebGL | 新建项目、放一行字、预览 |
| Surge XT | JUCE | 换音色、存成自己的 |
| NuGet Package Explorer | WPF、新 .NET | 打开一个包，看里头的文件 |
| GPXSee | Qt | 打开一条轨迹，地图和高度图都在 |
| Captura | WPF | 录两秒存成 GIF；录完弹一个错误框，没算 |
| Hydrogen | Qt 5 | 填一段鼓点、存 |
| Giada | FLTK、RtAudio | 存得成；一开弹的警告框是空白的，没算 |
| Unciv | LibGDX、自带 Java | 开一局、走一回合 |
| Pure Data | Tcl/Tk | 放两块、连起来、存 |
| Tux Paint | SDL | 画一笔、存 |
| gitui | 控制台、Rust | 看改动、暂存、提交 |
| AkelPad | Win32 | 打一段中英文、存 |
| Simon Tatham 的拼图集 | Win32 GDI | 玩一局 |
| Chocolate Doom 加 Freedoom | SDL 2 | 进游戏走几步、开枪 |
| Kinovea | WinForms、.NET Framework、VB.NET | 没开 |

每次一段：版本、来源、摘要核没核、哪条路、到了几档、卡在哪。

### 2026-12-18：7-Zip 26.06、Notepad++ 8.9.9.1、Everything 1.4.1.1032（ADR 0305）

- 来源：7-Zip 官网的链接指向官方 GitHub 发布页（`ip7z/7zip` 26.06，`7z2606-x64.exe`），Notepad++ 官方 GitHub 发布页
  （`npp.8.9.9.1.Installer.x64.exe`），Everything 官网（`Everything-1.4.1.1032.x64-Setup.exe`）。三个的 sha256 都和官方公布的对上了
  （GitHub 发布页的 digest、voidtools 的 `Everything-1.4.1.1032.sha256`）。参照用官方 Mac 版 `7z2606-mac.tar.xz`（摘要也对上）。
- **默认运行时**（`keainie-wine-cx26.3.0-k7`，每个软件一个新环境 `t7zip`、`tnpp`、`tevery`，建一个 13 秒）：
  - 7-Zip：`/S` 静默安装装好；7zFM 开出主窗口，标题是中文路径 `C:\t\数据\`；7z.exe 压缩一个 43 MB、5344 个文件、带中文文件名的文件夹再解开，
    `diff -r` 一模一样。**3 档**。没到 4：没试输入法。没到 5：压缩 6.09 秒（Mac 原生 5.49，慢 11%），解压 4.81 秒（Mac 原生 0.50，慢 9.6 倍）。
  - Notepad++：`/S` 装好；带一个中文名的文件打开，主窗口标题 `C:\测试.txt - Notepad++`。**2 档**。没到 3：打字、存盘要操作界面，这一轮没做。
  - Everything：`/S` 装好，主窗口开出来，还起了自己的服务进程（`Everything.exe -svc`）。**2 档**。没到 3：没在搜索框里搜。
- **底座**（x86 release，钉死的 k6 ntdll）：
  - 7-Zip：安装包没在底座上跑，用 Mac 版 `7zz` 解出来（1 档）。命令行的 7z.exe 在底座上能跑：启动 0.09 秒，压缩、解压同一个文件夹对，
    中文文件名对；压缩 5.69 秒（和 Mac 原生差 4%），**解压 10.6、10.8 秒（Mac 原生 0.51，慢 20 倍）**。图形界面 7zFM 在底座上崩：
    `fatal runtime error: Rust cannot catch foreign exceptions`（困难地图），还有 20 个窗口、菜单的系统调用没做。所以只算 **1 档**
    （命令行这一半到了 3 档）。
  - 解压慢在哪（带计数的底座）：`NtQueryDirectoryFile` 10175 次 5.68 秒（每次 0.56 毫秒），`NtCreateFile` 20244 次 2.44 秒。
    7-Zip 解出每个文件前用确切的名字查一次在不在（`FindFirstFile`），底座每次把整个文件夹（几百项）读一遍、逐项取信息再挑。下一轮底座修。
- 官网 `https://www.7-zip.org/a/7zr.exe` 下来的是 32 位的旧版（摘要和 26.06 的 `7zr.exe` 对不上），这一轮先在底座上跑了才发现，
  底座答「给别的处理器的映像」（还没做 32 位）。以后下载的东西先对摘要再跑。
- 删干净：三个环境 `keainie env delete` 再清出废纸篓，下载的安装包、运行日志都删了。底座那份 7-Zip 和测试数据留在草稿目录给下一轮量，修完删。
- 后来（ADR 0306，同一天）：底座按名字查文件不再把整个文件夹比一遍，7z.exe 解压 10.7 → **4.25 秒**（比默认运行时的 4.81 快，
  Mac 原生 0.51），压缩 5.69 → 5.3 秒。7zFM 还崩，底座 7-Zip 仍是 1 档。
- 再后来（ADR 0307）：7zFM 崩是建弹出窗口时给了 `CW_USEDEFAULT`、底座原样交给 AppKit。照真 Windows 换掉、交给 AppKit 的窗口框收进范围以后
  不崩了，主窗口出来、画出地址栏和列表，子窗口还挤在左上角（挪窗口、菜单还没做）。底座 7-Zip 1 → **2 档**。

### 第三次量（2026-12-19，手册轮次账 v5-1、v5-2，只量底座）
- 7-Zip 26.06（同一份，摘要见上）：命令行 `7z.exe` 在底座上把 43 MB、5344 个文件、带中文名的文件夹压了再解，解出来和原生 `7zz` 解的逐字节一样，
  修改时间、大小一样。**3 档**（2 档是 ADR 0307 的 7zFM 主窗口）。没到 4：7zFM 里没试输入法。
  够快那一项先记着：解压 1.1 秒（原生 0.52）、压缩 0.62 秒（原生 0.40），都慢过 20%；默认运行时解压 4.81、压缩 2.06。
- Python 3.14.11（同一份）：在 Mac 终端里（底座把终端当控制台）`print('中文')` 显示对，`input()` 用 Mac 的输入法打中文读回来对，
  启动没有提示。**4 档**。没到 5：参照是 Mac 原生版，底座经 Rosetta，量过的脚本底座 0.51 秒、默认运行时 0.55～0.69，原生没量，估计差得多。
  管道里打中文报 `UnicodeEncodeError`：代码页跟着英文的 Mac 是 1252，和英文的真 Windows 一样，不扣分。
- v5-3（M1 做完）：7-Zip 命令行、Python 在底座上没做的调用清零，`time.process_time()`、7-Zip 基准的 CPU% 对了，终端里 `^D` 当 Ctrl+Z。
  档位不变：M1 的验收比的是默认运行时（都过了），这里的 5 档比的是 Mac 原生（7-Zip 解压 1.13 对 0.52、压缩 0.64 对 0.40，都慢过 20%，
  差的多半是 Rosetta，等 M8 不经 Rosetta 再看）；Python 原生同版本没量。
- v5-5（M2 第一轮）：7zFM 在底座上带包打开，工具栏、地址栏、列表、中文文件夹名、状态栏都摆对了（以前挤在左上角）。档位不变：
  图形界面还缺滚动条、菜单栏、地址栏的图标，四步没走通。
- v5-6（M2 第二轮）：7zFM 的列表有了滚动条，双击文件夹进得去（以前底座不生成双击）。档位不变：菜单栏、地址栏的路径、快捷键、
  插入符还没有，四步没走通。
- v5-7（M2 第三轮）：7zFM 的地址栏、解压对话框的输入框有字了；验收脚本 `tools/milestones/M2.sh` 用合成输入走通前三步：打开浏览、
  解到文件夹（5344 个文件和原生一样）、新建压缩包（原生 7zz 校验过）。档位不变：菜单栏还不画，M2 验收只差这一条。
- v5-8（M2 第四轮）：7zFM 的菜单栏画出来了，点在上面认得出是菜单栏。档位不变：点了还弹不出菜单（菜单循环没做），M2 验收只差这一条。
- v5-9（M2 第五轮，**M2 做完**）：7zFM 的菜单点得开（Help → About 7-Zip 弹出关于对话框），验收脚本 `tools/milestones/M2.sh` 四步都过。
  7-Zip 那一格档位不变（3 档）：图形界面能打开、浏览、解、压了，到 4 档还要在地址栏用输入法打中文，到 5 档要不经 Rosetta（M8）。
- v5-10（主线轮）：VS Code 1.151.1（官方 Windows 压缩包）默认运行时 0 → 2 档：以前主窗口整块白，是新版把 Chromium 的文件放进了
  带提交号的子文件夹、没认出要加 `--in-process-gpu`；改成也看 exe 自己导出的 `GetHandleVerifier` 以后欢迎页画对了（ADR 0138「后来」）。
  到 3 档要打开文件夹、编辑、存盘，没测。测完程序、环境都删了。
- v5-11（M3 第一轮）：SumatraPDF 3.6.1（同上次的便携版，摘要一样）底座 1 → 2 档：一开就崩是 `CreateDIBSection` 给了文件映射、底座没做；
  照真 Windows 的 8 道答案做了以后，打开一个三页的中文 PDF，标题、页码、正文的中文都画对了。到 3 档要翻页、搜字，键盘还没反应（快捷键没做）。
- v5-12（M3 做完）：同一个便携版，底座 2 → 3 档：快捷键表照真 Windows 的 22 道答案做了，按键归取消息时的焦点（提前打字）也改对了；
  `tools/milestones/M3.sh` 三步都过（打开、PageDown 翻页、Ctrl+F 搜 orange3 跳到第 3 页）。启动到文档加载完冷 1.16 秒、热 0.43 秒。
  没到 4 档：没试输入法打中文。看得出的毛病：搜到的字盖着一块黑框（本该半透明）、工具栏图标是黑的（AlphaBlend、8 位 DIB 没做）。

### 第二次量（2026-12-18，ADR 0308）

- 下载：SumatraPDF 3.6.1 64 位便携版（官网，`SumatraPDF-3.6.1-64.zip`，sha256 `98b33a518d42986856d225064b0cd2d3643ecf78cbf84ab873d26cc51877a544`，
  官网和 GitHub 都没公布摘要）；Python 3.14.11（`python-3.14.11-amd64.exe`，sha256 `6151191bc5710e215e92edd214056313415330105e563c8028b78054539dabae`，
  和官方 sigstore 签名包里记的一样）。
- **默认运行时**：
  - SumatraPDF 2 档：打开一个带中文的 PDF，标题和正文的中文都对；翻页、搜字要操作界面，没做。
  - Python 3 档：静默装好 11 秒；脚本跑完结果对，0.55、0.69 秒，空跑 0.2 秒（这台 Mac 只有 3.9，同一个脚本 0.41、0.43 秒，版本不同只当参考）。
    往管道里打中文报错：环境的代码页是 1252（跟着 Mac 第一语言英文），真 Windows 英文系统也一样；控制台里打中文没测，没给 4 档。
- **底座**：
  - SumatraPDF 1 档：一开自己退出（退出码 5），菜单、快捷键表那些调用没做。
  - Python 1 档：拿不到随机数（`_Py_HashRandomization_Init`），`cryptbase.dll` 走的 `NtQuerySystemInformation` 那一类底座不认得。
- 删干净：两个环境 `keainie env delete` 再清出废纸篓，下载的、日志都删了。底座那两份留在草稿目录给下一轮，修完删。
- 后来（ADR 0309）：底座造 PEB 时没填处理器个数，Wine 的 cryptbase 按它算要多少随机数，要到 0 个。填上、第 23 类照 Wine 的约定给随机数以后，
  底座上 Python 脚本跑通、结果对，0.51 秒（默认运行时 0.55、0.69），底座 Python 1 → **3 档**。
- 后来（ADR 0310）：底座做了菜单和快捷键表。SumatraPDF 菜单、快捷键表的调用不缺了，还是一开自己退出（退出码 5），剩下最可疑的是
  `NtGdiCreateDIBSection` 32 位色带文件映射或压缩的那种；7zFM 菜单都建出来了、进了消息循环（到 `TranslateAccelerator`）。档位都不变。

### 2026-12-19：DOOM Retro + Freedoom 第二部（手册轮次账 v5-13，里程碑 M4）

- 来源：ADR 0294 那份（开源，整轮检查一直在用的 `doom-d3d`），这轮没有新下载。
- 底座：`tools/milestones/M4.sh` 六项都过（声音、键盘、鼠标转身、鼠标开枪、F6 快存 F9 快读、Alt+Enter 全屏），另跑 1 分钟不崩。**3 档**。
  没到 4：游戏里没有中文要显示，也没有聊天框，这一档对它不适用，不硬算。
- 默认运行时（k7）：`keainie run` 进到第 1 关、画面对、100 帧/秒。**2 档**。没到 3：合成输入只接在底座上，键盘鼠标没量（要给默认运行时也接上才比得了）。
- 同一块主屏并排（`-nosound`）：底座每帧 18.2 百万条指令、1.86 毫秒 CPU、274 帧/秒；默认运行时 93 百万条、10.6 毫秒、100 帧/秒（手册记分牌）。
- 更正（v5-14）：默认运行时那 100 帧是掉回 wined3d 的（装的 DXMT k1 不认 `SetRotation`，SDL2 的 D3D11 渲染器建不成）。
  默认运行时指到 DXMT k3 再量：每帧 16～20 百万条、220～280 帧/秒，和底座打平。k3 发布以前，默认运行时上所有 SDL2 D3D11 程序都走这条慢路。


### 2026-12-19：Notepad++ 8.9.9.1 便携版（手册轮次账 v5-15、v5-16，里程碑 M5）

- 来源：官方 GitHub 发布页的 64 位便携版 zip，摘要核对过（v5-13 下的那份）。
- 底座：`tools/milestones/M5.sh` 前三项都过：命令行打开一个 UTF-8 的中文文件，标题、行号、中文都对；Ctrl+End 跳到末尾打 keainie、回车，
  标题带上 `*`；Ctrl+S 存，读回文件是原来的字节加上 `keainie\r\n`，标题的 `*` 没了。**3 档**（和 M3 的 SumatraPDF 一样：打英文算，
  打中文要输入法归 4 档）。核心操作里的「新建」没量，用的是打开现成的文件。
- 一路补上的：第 6 版公共控件（底座摆出 `C:\windows\winsxs`）、列文件夹的六类、Wine 读清单的大小（`base/wine-patches/0004`）、钩子。
  标签栏、状态栏那两条还是黑的，光标（caret）那一组、剪贴板格式还没做。

### 2026-12-19：Everything 1.4.1.1032 便携版（手册轮次账 v5-17，里程碑 M5）

- 来源：voidtools 官网的 64 位便携版 zip（`Everything-1.4.1.1032.x64.zip`），sha256 `698df475…940c` 和官网公布的对上。
- 底座：`tools/milestones/M5.sh` 第④项过：Everything.ini 里关掉自动收 NTFS 卷和服务、`folders` 给一个放测试文件的文件夹（官网
  「Folder Indexing」：按文件夹建索引不要管理员、不要服务），带 `-search keainie` 开，标题 `keainie - Everything`，列表里正好是该有的两个文件
  （一个中文名、在子文件夹里），Ctrl+S 导出成 CSV 读回来：完整路径、大小、修改时间和 Mac 上的一样，界面上的修改时间照本地时区显示。**3 档**。
  没到 4：搜索框里打中文要输入法。按卷建索引（读 NTFS 的主文件表、USN 日志）是另一条路：底座的盘不是 NTFS，Everything 自己就不收。
- 一路补上的：最接近的颜色（`GetNearestColor`，结果列表原来整块黑）、时间和时区（第 3、44、102 类，修改时间原来差了三百年）。
  还差：0 字节的文件大小显示成「 KB」（借来的 kernelbase 在 LeadingZero 是 0 时把 0 格式化成空串，问真 Windows 的题在路上）；
  1 位、8 位的 DIB section 还建不出来（`nearest_dib8`、`nearest_dib1` 两道错着）。

### 2026-12-19：VLC 3.0.24、Firefox 162.0.1、GIMP 3.2.8、LibreOffice 26.8.3（手册轮次账 v5-18，主线）

- 来源和摘要：VLC 官方下载站的 `vlc-3.0.24-win64.7z`（站上的 `.sha256` 对上）；Firefox 官方发布目录的 `Firefox Setup 162.0.1.exe`
  （`SHA256SUMS` 对上）；GIMP 官方下载站的 `gimp-3.2.8-setup.exe`（`SHA256SUMS` 对上）；LibreOffice 官方下载站的
  `LibreOffice_26.8.3_Win_x86-64.msi`（站上的 `.sha256` 对上）。都在一个新环境 `v18probe`（`keainie-wine-cx26.3.0-k7`，DXMT k3）里量，量完删掉。
- **VLC**：解开就能用。`--loop` 放一段 10 秒的 H.264 + AAC 测试视频（中文文件名），画面在动（D3D9 视频输出），按进程问 CoreAudio
  这个进程在出声，标题是中文文件名。**3 档**。
- **Firefox**：`/S` 静默装好，打开本地网页，主窗口和网页都画出来了（自动加了 `--in-process-gpu`：它带着 Chromium 的沙箱，导出
  `GetHandleVerifier`），第一次启动盖着一层「继续就是同意使用条款」的对话框。接受条款要用户本人点头（NEEDS_YOU），所以停在 **2 档**。
- **GIMP**：`/VERYSILENT /CURRENTUSER` 装好。主窗口出来了，但界面上所有的字（英文也是）都是方块：GIMP 带的 fontconfig 扫
  `C:\windows\Fonts`，Wine 把 Mac 字体登记在注册表里，文件夹却是空的。默认运行时补上（`crates/keainie-wine/src/fonts.rs`：建环境、
  注册表变了以后的启动时，把 CoreText 给的 260 个字体文件链进去）以后，界面字、中文文件名、表情符号都对。打开图、裁剪、导出用 GIMP
  自己的批处理（Script-Fu：`gimp-file-load`、`gimp-image-crop`、`gimp-file-save`，导出时照常起插件进程），导出的图和原图那一块逐像素一样。**3 档**。
  启动：正常退出过一次以后主窗口 12.4 秒（三次 12.4～12.8）；第一次 107 秒，在挨个查 131 个插件（每个插件起一个进程）。只要没正常退出过
  （进程被杀），下次还会全部重查：GIMP 正常退出时才把界面语言写进 gimprc，没有就当语言变了（GIMP 源码 `app/app.c` 的 `query_all`）。
- **LibreOffice**：`msiexec /qn` 装好（1.4 GB）。Calc 主窗口、工具栏、欢迎对话框都画对了（它走 Windows 的字体接口，不碰上面那个问题）。
  无界面模式把一个带公式的 CSV 存成 xlsx：B4 是 `SUM(B1:B3)`，算出来的值 42.5，中文格子都对。**3 档**。
- 都没到 4：输入法打中文没量。都没到 5：Mac 原生版没并排量。

### 2026-12-19：osu!lazer 2026.1215.0（手册轮次账 v5-20，里程碑 M6）

- 来源：官方 GitHub 发布页 `ppy/osu` 的 `osulazer-2026.1215.0-lazer-full.nupkg`（Velopack 的包，就是 zip，解开 `lib/app/osu!.exe`），
  sha256 `64bac177…bf94` 和发布页的 digest 对上。参照：同一版的 `osu.app.Apple.Silicon.zip`（没下）。
- 默认运行时（新环境 `v20probe`）：第一次启动的设置向导画出来了，**2 档**。底座：.NET 8 运行时起来，跑进 Main，卡在 Velopack
  找自己的路径（打开自己的进程、列进程），**0 档**。

### 2026-12-19：osu!lazer 2026.1215.0 在底座上能玩（手册轮次账 v5-24、v5-25，里程碑 M6）

- 底座：`tools/milestones/M6.sh` 四项都过（空的 C: 盘导入自己做的谱面；打的时候进程在出声；放完一首进结算；回放里 72 个圈全是 GREAT、
  1,000,000 分），连跑五遍都过。**3 档**。没到 4：中文界面没量；osu! 的聊天要登录，不测。
- 参照：同一版的 Mac 原生版 `osulazer-2026.1215.0-lazer-osx-arm64-full.nupkg`（官方发布页，sha256 `08a95146…b512` 对上），
  跑时写了 `~/Library/Application Support/osu`、`~/Library/Logs/velopack.log`，量完删了。
- 三边并排（副屏 60 Hz、窗口 800×600、不限帧、主菜单第 20～30 秒，手册记分牌）：Mac 原生 57～61 帧、0.55 个核、0.14 瓦；
  默认运行时 306～615 帧、0.9 个核、1.1 瓦（只画四分之一的像素）；底座 47～96 帧、0.75 个核、0.5 瓦。到 4 档以后才比帧率那一档。
  **v5-26 更正帧率**：上面默认运行时的 306～615 帧是窗口被挡着量的。窗口在最前面、同一块 60 Hz 副屏重量：底座 42～61 帧、默认运行时 38～53 帧，
  两边都跟着屏幕走（底座放到高刷新率的主屏是 147～245 帧）。量法：`fair-run.sh`，量前把窗口提到最前面并确认没被挡。

### 2026-12-19：影之刃零（手册轮次账 v5-27，插队）

- 用户在 Steam 环境里装好（Steam 应用号 4115450，140 GB）。主程序 `platform/steam/PBZ.exe`（485 MB，虚幻 5.7.4），前面一个小启动器 `steam/PBZ.exe`。
  导入 d3d12、directml、libxess、amd_fidelityfx、libcef、eossdk、steam_api64、tbs 等；节名打乱、有一节 230 MB，像 Denuvo 一类的加壳。没有反作弊的文件。
- 默认运行时（keainie-wine-cx26.3.0-k4）：Steam 先弹「这游戏最好用手柄」，点 OK 后启动器报缺 VC++ 2015-2022 运行库。原因：Steam 装的原版是 14.52.37025，
  Wine 内置的是 14.42.34433，默认用内置的，启动器按文件读的版本比注册表旧。原版先用（DLL 覆盖 n,b，只加在这次开的 Steam 上）就过了。
- 本体起来，报 SM6-DEVICE：建不了 DirectX 12 设备（Wine 的 d3d12 经 vkd3d、MoltenVK 1.4.1）。卡在 D3D12 → Metal 这一层。


### 2026-12-19：从我们自己的外壳开（手册轮次账 v5-28，里程碑 M7）

- 底座上开 `base/shell` 的外壳，合成输入从开始菜单开 7-Zip 文件管理器（子菜单里）、DOOM Retro、Everything、Notepad++、SumatraPDF，五个都开出窗口（`tools/milestones/M7.sh`，连跑三遍）。
- 外壳打开快捷方式时 `ShellExecuteExW` 在底座上不成，退回自己照 [MS-SHLLINK] 读目标、`CreateProcessW`；为什么不成还没查。

### 2026-12-24：大软件和十六个常见的开源程序在底座上（手册轮次账 v5-94～v5-96，里程碑 M9）

清单上的三个：
- **VS Code 1.151.1**（官方 Windows 压缩包，默认开关，沙箱和多进程都开着）：`tools/milestones/M9-code.sh` 12 / 12——打开文件夹和文件、打字（英文一个个键打，
  中文和表情直接送）、存盘一个字节不差、撤销、命令面板、在别的文件里搜、点叉退出。**3 档**。没到 4：中文输入法没试，表情画成一个方框。
  10 个进程，`footprint` 量的实占加起来 3.1 GB（v5-96 是 7.8 GB：底座给每个进程多留了两份 227 MB 的 exe，v5-97 改了）；里头 1.4 GB 是它自带的
  `runtime.node` 一个进程要的，一次 16 KB 要了十二万回，真 Windows 上是不是也这么多还没比。
- **Firefox 162.0.2**（官方安装包解开）：主窗口、标签、地址栏、本地网页（颜色、渐变、中文、脚本写的字）都画对，沙箱开着，鼠标、键盘、Alt+F4 都灵；
  `tools/milestones/M9-firefox.sh` 13 / 13，到头一回启动的条款页为止：点「Continue」就是同意 Mozilla 的条款。
  2026-12-24 用户本人点了头，带上开关往下验，一共 32 / 32：地址栏、填表单（中文、勾选、下拉框）、复制粘贴、放大缩小、页内查找、滚轮、右键菜单、主菜单、
  前进后退、标签、设置页、新窗口、最大化、下载一个字节不差、放 VP9 和没有声音的 H.264。**3 档**。没到 4：带声音的 mp4 放不了（没有 AAC 解码器，网页照实报错），
  中文输入法没试，右上角三个窗口按钮是方框（没有系统的图标字体）；代理指着没人听的口，没试过联网。
- **VLC 3.0.24**：`tools/milestones/M9-vlc.sh` 27 / 27——放片子、停、拖、菜单、六页设置、中文、正常退出。放片子时拿 CoreAudio 问，VLC 的进程真的在往外送声音。**3 档**。没到 4：中文输入法没试。

清单外拿来找毛病的（官方发布页下的，摘要都和官方的对过；不进上面那把尺子，免得分母一直变）：

| 软件 | 版本 | 做过、对的 | 还差的 |
|---|---|---|---|
| Notepad++ | 8.9.9.1 便携版 | 打开、打字、存盘，菜单和真 Windows 一个样 | 查找替换、插件没试 |
| 7-Zip 文件管理器 | 26.06 | 选文件压成 .7z、进包看、解出来逐字节一样 | |
| SumatraPDF | 3.6.1 | 开 PDF、翻页、书签、查找标黄、最近打开的缩略图 | 窗口最顶上一条是黑的（程序以为系统会画那条标题栏） |
| WinMerge | 2.16.60.2 | 比两个文件、逐处跳、抄过去、存盘 | 刚开时菜单条上没有字：借来的 comctl32 删按钮时把字也放掉了，真 Windows 不放 |
| SciTE | 5.7.0 | 改用 GDI 画字时语法上色、打字、存盘都对 | 默认的画法（Direct2D 直接画进窗口）正文是空的 |
| PuTTY、plink | 0.85 | 连本机小服务，颜色、反白、收发都对 | SSH 没试 |
| Double Commander | 1.2.12 | 双栏、图标、进文件夹、菜单 | 复制、看文件没试 |
| HeidiSQL | 12.23 | 连本机 SQLite，建表、插入、查询，着色和结果表都对 | 任务对话框边上切掉一点 |
| KeePassXC | 2.8.0 | 建库、加条目、密码生成器、设置、存盘 | 「不许截屏」没做，窗口顶上会说一声 |
| DB Browser for SQLite | 3.13.1 | 开门 | 别的没试 |
| Audacity | 3.7.9 | 生成一段声音、加效果、存工程 | 播放、录音没试 |
| Inkscape | 1.4.4 | 画图、上色、打字、复制粘贴、存盘、导出 PNG | 要带 D3D11 的运行时（它拿 Direct2D 画字） |
| Python 嵌入版 | 3.14.11 | json、sqlite3、ssl、多进程、asyncio、ctypes | 建符号链接没做 |
| Node.js | 26.15.1 | 自己写的 23 项过 22 项 | 列网卡那一项的底子（`\\.\Nsi`）这一批补了，没重跑 |
| Git for Windows（MinGit） | 2.56.1 | 建库、提交、分支、看差异、整理，Mac 的 git 核对仓库没报错 | 本机 clone 不成（它带的 sh.exe 起不来） |
| ffmpeg | 9.1 的每日构建 | 转码，和 Mac 版解出来的画面一样 | 走 Media Foundation 的编码器没有 |

### 2026-12-24 夜里：二十二个开源的 32 位程序在底座上（手册轮次账 v5-99，里程碑 M10）

都从官方来的，对过摘要，测完删了；没有要点头同意许可的。底座只开 32 位的那一份，同名的 64 位只在出毛病时拿来对照。

- **能用的十九个**：ripgrep 16.0.0、jq 1.8.2、busybox（FRP-6354）、Python 3.14.11（sqlite、ssl、ctypes、子进程、asyncio）、
  Node 22.24.0（即时编译、wasm、Worker、fetch）、PuTTY 0.85（连本机、中文、打字）、Tera Term 5.7.2（连本机、收发）、WinDirStat 2.9.3、SumatraPDF 3.6.1、
  SciTE 5.7.0、WinMerge 2.16.60、Double Commander 1.2.12、PeaZip 11.5.0、JPEGView 1.3.46、VLC 3.0.24、DB Browser for SQLite 3.13.1、
  WinSCP 6.7.2（没连服务器）、GTKWave 3.3.100、Chocolate Doom 3.1.0＋FreeDM（只看了自动演示）。
- **开不了的三个**：Code::Blocks 25.03（一开栈就满）、OpenTTD 15.3（要调色板）、Far Manager 3.0（要控制台窗口）。前两个的真 Windows 答案已经问到。
- 能用但看得见的毛病：Tera Term 的 MS Gothic 换成了不等宽的字；填不存在的主机后进程没了；WinDirStat 32 位的菜单条字只剩一截、几个图标是色块；
  SumatraPDF 刚开时要点一下才理键盘；SciTE 默认的画法正文是空的（64 位也一样）；PeaZip 自带的 Arc.exe 卡住。
- 试出来修好的一类：32 位程序开第二条线程以后隔一阵乱跳崩掉（Node 的 Worker、fetch 每次都崩）。借来的 wow64cpu.dll 靠处理器的品牌字串认 Rosetta，
  我们答的不是 CPUID 那 48 个字节；照真 Windows 答了就好。

### 2026-12-25 凌晨：安装包在底座上（手册轮次账 v5-100，里程碑 M10）

都从官方来的，对过摘要，测完删了。没有许可页要点的才往下装；有许可页的（Notepad++、Double Commander、ShareX、lite-xl、espanso、lively）停在那一页，等用户本人。

- **装、从开始菜单开、卸都走通的**：7-Zip 26.06（NSIS 之外它自己的安装程序，64 位和 32 位各一遍，开始菜单里开得起来，卸干净）；
  PuTTY 0.85 的 MSI（64 位和 32 位都装得上，装完 `plink -V` 不用写全路径就能用；64 位的卸干净，32 位的卸载没在最后一版上重试）；
  Ditto 3.25.113.0（Inno Setup，装和卸，没开它本身）。
- 另有自己做的 NSIS、MSI、自解压三份，和真 Windows 2025 装完的样子逐行比（文件、快捷方式、登记项、环境变量）。脚本 `tools/milestones/M10-install.sh`，42 / 42。
- 同一轮试的两个 32 位小游戏：Neverball（OpenGL，捡到五个金币），Woof 加 Freedoom 的地图（SDL2 走 D3D9），画面都对。
- 昨晚开不了的三个 32 位程序，两个能用了：Code::Blocks 25.03（菜单、新建、打字、存盘；编辑区的正文还是空白，开了编辑框点叉退不掉），
  OpenTTD 15.3（走通了，用的是软件画面，它说没有合用的显卡）。Far Manager 还是要控制台窗口。昨晚记的毛病里又好了几样：SumatraPDF 刚开就能按键翻页，
  WinDirStat 的菜单字全了，Tera Term 出错框里的字和图标都有了（填不存在的主机后退出是它自己的设置，不是毛病）。
- 知道不一样的：换新版时旧版卸不掉，照文档该停，现在接着装；`/qb+` 装完那个框没有；MSI 登记的大小略有出入。

### 2026-12-26：从 Keainie 里用底座（手册轮次账 v5-101，里程碑 M11）

App 是自己编的一份（换了包名），环境、图标都在临时文件夹里，测完删了；不碰用户装着的 App 和环境。脚本 `tools/milestones/M11-app.sh`，59 / 59。

- **双击装、启动台里有、点开能用、从 App 里卸干净**：7-Zip 26.06 的 exe（压一个文件再解开，逐字节对）、PuTTY 0.85 的 msi。7-Zip 的 msi 有许可页，停在那一页没点。
- **从 App 里开**：VS Code 1.151.1、VLC 3.0.24、Firefox 162.0.2（绿色版）。
- 坏的、半截的、别的处理器的安装包说得出为什么开不了；停环境、卸程序时没存的先问。
- 双击安装包到看见窗口：底座中位 1341 毫秒，默认运行时 9291 毫秒。

### M12 的名单：二十五款常用软件（2026-12-26 定，手册里程碑表）

动手以前定死，不许换容易的。版本用动手那天官方最新的稳定版。「平常的一件事」从 Keainie.app 点开、开真窗口做，拿成品文件或截图证。
重扫：`tools/milestones/M12-apps.sh <keainie> <底座运行时夹> <下载夹> <出夹> [名…]`，一款款下载、开、做完那件事、拿成品核对。它走 App 用的那几条命令
（建环境、run），窗口画在内存里；M12 的分从 Keainie.app 点开、开真窗口重扫才算。过的线：22 款。
**验收（2026-12-26，v5-104）：22 / 25 过线**，用的是 GitHub 整编、后来公开发布的 `keainie-base-0.1.0`；有窗口的 17 款再开真窗口，都开得好：16 款从 Keainie.app 里双击，mpv 走「用它打开文件」放片子（直接双击不出窗口，B145）；命令行的四款和 jadx 走脚本。

| 软件 | 平常的一件事 | 2026-12-26 早上（v5-101） | 同一天傍晚（v5-104，公开发布的那个包） |
|---|---|---|---|
| ImageMagick | 生成、转换、缩放、旋转一张图 | 做完 | 过：in.png、转成 out.jpg |
| Node.js | 跑脚本，npm 列版本 | 做完 | 过 |
| Go | go run 一个程序 | 做完 | 过 |
| Java 21 加 jadx | 编译运行；反编一个类、切页、开菜单 | 做完 | 过 |
| Git for Windows | bash 里建库、提交、clone | 一部分：bash 一起就崩（M12 里正在修） | 过：建库、提交、clone、push、fsck（原来一起就崩：程序直接从 gs 读栈底、栈顶，那几格没放） |
| Krita | 新建图、画一笔、存成 PNG | 做完（没存） | 过：存出 out.png |
| GIMP | 新建图、画一笔、存成 PNG | 做完（没存） | 过：存出 out.png |
| Inkscape | 新建、画矩形、存成 SVG | 做完（没存） | 过：存出 out.svg |
| OpenSCAD | 写代码、F6 渲染 | 做完 | 过：out.stl 860 个面 |
| MeshLab | 载入网格并渲染 | 做完 | 过：out.off |
| LibreCAD | 画圆、开菜单、存盘 | 做完（没存；安装包的许可页没点，用解包的） | 过：out.dxf |
| Audacity | 生成一段音、导出 WAV | 菜单弹在左上角、点了没反应 | 过：导出 30 秒 WAV（等垂直同步原来不等，窗口画完第一张就不动） |
| HandBrake | 把一段片子转成 MP4 | 编码那步要系统的网页服务（http.sys），底座没有 | 过：转出 4 秒 MP4（网页服务接口自己写了一份）。要先装 .NET 桌面运行时，和真 Windows 一样 |
| MPC-HC | 放一段片子 | 一直在打开，报错的框排到了主窗口下面 | 过：H.264 的 MP4 在放。没压缩的 RGB AVI 用默认渲染器是黑的，记在 B144 |
| mpv | 放一段片子 | 缺 icu.dll | 过（icu.dll 自己编了一份，贴图上限照真 Windows 答） |
| OBS Studio | 录五秒屏、放得出来 | 缺一个 gdi32 的函数 | 过：录下屏幕，1280×720 每秒 30 帧（DXGI「复制桌面」） |
| ShareX | 截一张图、存盘 | 截图那步空指针 | 过：整屏截图里有旁边开着的程序 |
| Chrome for Testing | 开网页、填表单、下载 | 自己断在断点上 | 过：开网页、填表单、下载 |
| LibreOffice | 写一页、存成 docx 和 PDF | 没试（安装包 356 MB） | 过：page.docx 和 page.pdf |
| Thunderbird | 账户向导走到要登录那步 | 只到登录，不算过 | 到登录页，不算过 |
| Telegram | 引导页走到要登录那步 | 只到登录，不算过 | 到登录页，不算过 |
| WinSCP | 32 位：建文件夹、本机拷一份 | 32 位做完；64 位开不了 | 过（32 位） |
| KeePassXC | 建库、存一条、关掉再开 | 只做了密码生成器 | 过：存一条，关掉再开还在 |
| qBittorrent | 下一个公开的种子 | 安装包说要管理员；解包的停在 Legal Notice，没点 | 停在 Legal Notice，要用户点头 |
| Godot | 建项目、进编辑器、跑起来 | 做完（没跑起来） | 过：建项目、进编辑器、跑起来 |

### 只看开不开得起来（opens）

前两轮试的 24 款和待核对的 30 款在 [opens.tsv](../../tools/milestones/opens.tsv)。
和 M12 分开记分。这里只问到点时有没有主窗口、画面上有没有那几个字，或者命令能不能正常退出、打出指定的字。

```bash
tools/milestones/opens.sh "$runtime" "$dl" "$out" notepad4 love heidisql deno yt-dlp gvim winmerge
```

- `runtime` 是有 `bin/keainie-base` 的运行时夹。省略末尾的名字就全扫。默认两款并排，每款等 45 秒，用 `OPENS_JOBS`、`OPENS_SECONDS` 改。每次在出夹里另建一夹，按款留标准输出、错误输出、窗口树和截图。用过的家和解开的软件随即删掉。
- 加一款用制表符分列，依次填名、官方包的直链、sha256、解开后的相对路径、参数、期望、备注。只填文件名时可以隔着版本目录找，重名要写全。参数按空白分开，不交给 shell 执行。下载夹里的包按网址末尾的文件名复用，每次核对摘要。第三列空着只报摘要，不解开、不运行。先对照官方发布记录核对包和摘要再填，下载到的值本身不能证明来路。7z 和自解压包用 M12 同一版 7zz。
- `窗口=标题片段` 看最后一轮可见窗口，`字=画面片段` 用 `screen.m` 和 Vision 认字，`输出=输出片段` 看标准输出。首窗秒数按秒采样，可能是启动画面。看到报错框或只剩小对话框都算没过。只留在托盘里的也不算开出了窗口。
- 最后一列写 `还不行：原因` 的照跑，已知问题不影响退出码，过了会提示去掉标记。新失败或没法确认收干净返回 1。下载、摘要有问题或待核对的单列，没跑的不进分母，返回 2。看表里三种错误的行数和表后去重的名字，再查各自的 `err.txt`。
