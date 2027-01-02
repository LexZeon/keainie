# 底座攻坚手册

每轮开头读这一页，结尾更新它。决定和理由在 [ADR 0119](adr/0119-own-base.md)。

## 第一性（用户定的，2026-12-13，ADR 0202）
以后每个决定都要能从这三条推出来，ADR 里注明靠的是哪一条（写「第一性 1」「第一性 2」「第一性 3」）。

1. **目的**：一个人只有一台 Mac，也能用 Windows 软件——任意的，游戏只是其中一类（2026-12-18 用户扩的，[ADR 0304](adr/0304-target-list-any-windows-software.md)；原来是「和朋友玩同一个 Windows 游戏」，现在是其中一件）。
   离终点还剩多少按[目标清单](research/targets.md)数。
   做什么、先做什么，都拿这个问一遍：它能不能让这一天早点到？不能的往后放。
2. **事实**：Windows 程序看不见 Windows，只看得见「我问，系统答」。指令能执行，每个请求的回答和真 Windows 一样，
   画面、声音、输入送到 Mac 的硬件，程序就分不出自己不在 Windows 上。
   所以**唯一的标准是真 Windows 的回答**，文档和 Wine 的做法都只是线索（ADR 0201）。
3. **代价**：从程序的一个请求到 Mac 硬件真正做事，中间每一层都要花时间（短链、留出与释放性能）。
   每一层都要回答「凭什么不能少了你」，答不出来的就拿掉，答案要拿测量数据说话。

**底线**（不是推出来的，是给自己划的边界）：干净、合法；净室规则（[docs/LEGAL.md](LEGAL.md)），不绕反作弊和 DRM，照旧。

对照现状（2026-12-13）：
- 第 2 条最扎实：考卷 1662 道题全来自真 Windows，底座对上 1597 道（补丁版 1603），按调用全对的 54 / 60（第四十八批原子以后）。
- 第 3 条还没量过：下一组底座先量性能（底座和 k7 比，ADR 0203）。
- 第 1 条要靠真程序检验：挑一个真的开源程序当靶子（NEEDS_YOU.md 第 4 项等用户点头）。

## 总纲 v5（2026-12-18，用户让定的新计划；[ADR 0312](adr/0312-plan-v5-explore-first.md)）

**目标**：一个人只有一台 Mac，也能用任意 Windows 软件；做成有界面的「Windows 系统」；硬件性能放到最足，尽量比现有的（CrossOver 那些）快；轻；全部开源。
**怎么走**：不是一圈一圈补缺口，是**朝着目标一个里程碑一个里程碑往前，每个里程碑交一个能用的成品**。
**野心**（用户原话，[short-chain.md](research/short-chain.md)）：「更具野心」「有创造力的底层大重写，不需要写硬而复杂低性能的兼容」「直接缩减软件到硬件」「允许失败的野心举动」。

为什么改：12 月 13 日以后五天没有探路，全在「软件撞上哪个调用就补哪个」；分数在涨，但没有一样东西能交给人用；手续越来越重。

### 什么定死、什么由当时干活的 agent 定（用户 2026-12-18：很多事情不能写死）
- **定死的**：目标、三条第一性、底线、要用户本人点头的那几类事、「成品」的样子（一条命令能重现、验收过、能演示）。
- **定死的（用户 2026-12-19 加）：单体安装、全开源、能重写的自己重写**。用户只装我们仓库出的东西（和我们从源码编、钉版本、随我们发布的开源件，
  像现在的 Wine、DXMT）就能做到我们承诺的全部；不靠用户再去下仓库以外的东西（比如苹果 GPTK 的 D3DMetal、要登录才能下的组件）。
  选路时先拿这条对一遍：要用户另装闭源或外部组件的路不走；借来的开源件能自己重写、重写了更快更通用的，就自己重写。
  **不允许再分发的（苹果的 D3DMetal、微软的 VC 运行库、DirectX 运行库这类）一律自己重写**：既不让用户另装，也不打进我们的发布。
  程序自己带来、自己装好的（比如 Steam 给游戏装的 VC 运行库）照常让它用。
  **已经在用的借来的东西也要挑战**（Wine 的 dll、DXMT、MoltenVK 这类）：每一样回答凭什么不能自己重写，拿数比自己写的会不会更快、更通用。
  每个里程碑收尾时挑一样拿出来探路（最多 3 轮），成了就换掉，不成记一行为什么留着。
- **当时的 agent 看当场的数据自己定的**：先走哪条路、怎么做、探路还是直接做、一批做多大、里程碑的次序和要不要拆开或合并、
  验收的门槛定在多少才合理（改了写明为什么）、什么时候换路、主线轮什么时候做。
- 下面的里程碑表、「线索」一列、记分牌上的数，都是 2026-12-18 这一天看到的情况，是起点，不是规定。发现它和第一性对不上、或者有更好的路，
  就改，在轮次账写一行为什么。只有一条：改了以后还得是「朝着目标、交得出成品」。

### 里程碑（每个都从第一性推出来；做完一个交一个成品，再做下一个）
成品的样子：仓库里一条命令能重现；验收脚本 `tools/milestones/<编号>.sh` 退出 0；目标清单上那一格到 5 档（能装、能开、能用、中文、够快）；
给用户发演示（截图或录屏、数字）。要不要发布、要不要在 Keainie.app 里给开关，用户定（记 NEEDS_YOU）。

| 编号 | 成品 | 靠第一性 | 怎么算做成（验收；门槛是现在的估计） | 线索（现在看到的，不是规定） |
|---|---|---|---|---|
| **M1**（v5-3 做完） | **命令行工具在底座上能用、够快**：7-Zip 命令行、Python | 1（任意软件，先拿最近的）、3（文件这一层 10 倍的开销凭什么） | ① `7z x` 解 5344 个文件 **1.5 秒以内**（v5-1 做到 1.1，原生 0.52，默认运行时 4.81），压缩不慢于默认运行时（v5-2 量：底座 0.62、默认运行时 2.06），解出来逐字节一样、中文名对；② Python 脚本不慢于默认运行时；在 Mac 终端里（控制台）中文读写都对，启动没有报错的提示（管道里的中文跟着代码页走，和同语言的真 Windows 一样，v5-2 改）；③ 这两个程序在 `missing.py` 里没做的调用清零 | 探路：读写文件这一层重写（见下）；定型：系统小件一批（区域设置、进程线程信息、令牌权限、DeviceIoControlFile） |
| **M2**（v5-9 做完） | **7-Zip 图形界面**：打开压缩包、浏览、解到文件夹、新建压缩包 | 1、2 | 在副屏上用合成输入走一遍这四步，结果对；菜单栏画出来能点；界面中文对 | 摆窗口和滚动条一批、画菜单和菜单消息、快捷键、对话框和列表控件缺的 |
| **M3**（v5-12 做完） | **SumatraPDF**：打开中文 PDF、翻页、搜字 | 1、2 | `tools/milestones/M3.sh` 三步都过：标题是文件名、页面画出来；PageDown 翻页；Ctrl+F 搜英文词，页面跳到那一页（打中文要输入法，归目标清单 4 档） | 快捷键（`TranslateAccelerator`）、键盘焦点；工具栏的图标（8 位 DIB、AlphaBlend） |
| **M4**（v5-13 做完） | **DOOM Retro 完整可玩**，比默认运行时省 | 1、3 | `tools/milestones/M4.sh` 六项都过：声音（游戏进程在出声）、键盘走路、鼠标转身和开枪（原始输入）、F6 快存 F9 快读、Alt+Enter 全屏；和默认运行时并排每帧省 5 倍以上（v5-13 量；**v5-14 更正**：省的大半是默认运行时装的 DXMT k1 让游戏掉回了 wined3d，换上 k3 两边差不多，见 M4 段）。原写的「每帧 CPU 降 15%」挪成探路，理由见 M4 段 | 原始输入（WM_INPUT）、改大小时换 Mac 窗口的样式；探路：交帧不过 Mac 主线程 |
| **M5**（v5-17 做完） | **Notepad++、Everything** | 1 | `tools/milestones/M5.sh` 四项都过：Notepad++ 打开中文文件、打字、存盘逐字节对；Everything 按文件夹建索引，搜到该有的文件（中文名、子文件夹），导出的路径、大小、修改时间和 Mac 上一样 | WinSxS、钩子、最接近的颜色、时间和时区 |
| **M6**（v5-25 做完） | **osu!lazer 在底座上能玩**（开源节奏游戏，自带 .NET 运行时（v5-23 实测是 .NET 10.0.12，以前写的 .NET 8 不对）、SDL3、D3D11，GitHub 官方发布带摘要，不要登录、没有反作弊） | 1（.NET 是一大类软件：tModLoader、各种工具）、3 | 导入一张自己做的谱面（.osz，自己生成的音频），放完一首、按键得分、出声；帧率和默认运行时、Mac 原生版（官方有）并排 | v5-20：.NET 8 在底座上已经跑进 Main，卡在 Velopack 找自己的路径（`Process.MainModule`：打开自己的进程 NtOpenProcess 没做，再列进程 NtQuerySystemInformation 第 5 类答了参数错）。之后的 3A：**用户 2026-12-19 说会弄来《影之刃零》**，等用户装好、登录（「等用户准备」），先查反作弊（带的不测、不绕）、D3D11 还是 D3D12 |
| **M7**（v5-28 做完） | **有界面的 Windows 系统 v0**：桌面、任务栏、开始菜单、文件管理，底座自己的窗口层直接做 | 1（用户的长期目标） | 开出桌面，从开始菜单启动 M1～M5 的软件 | v5-27 定：自己写外壳 `base/shell`（只用文档的 Win32，真 Windows 上也能跑）；不借 Wine 的 explorer（靠 Wine 私有的桌面标志） |
| M7b（v5-27 用户定） | **自己写 D3D12 → Metal**，影之刃零能进游戏 | 1（3A 游戏只有 D3D12）、单体安装全开源（不用苹果的 D3DMetal） | 一关一关：最小 D3D12 程序在 Metal 上建出设备、交换链、画出三角形 → 资源绑定、命令列表、围栏 → DXIL（SM6）着色器翻译成 Metal → 影之刃零进主菜单 | 探路起步；标准是 D3D12 公开规范、DXIL 公开文档和真 Windows 实测，DXMT、vkd3d-proton 只当线索 |
| M8 | **不经 Rosetta**：arm64 版的 7-Zip（官方有）在底座上原生跑 | 3（Rosetta 那 2 倍凭什么）；macOS 28 起 Rosetta 没保障 | `7z t` 从 0.20 秒回到原生的 0.10 秒上下 | 探路：16 KB 的页、TEB 用的寄存器两堵墙；上苹果商店也要它（[app-store.md](research/app-store.md)） |
| **M9**（v5-97 做完） | **大个儿的真软件在底座上能用**：VLC 放片子、VS Code 改文件、Firefox 开网页 | 1（目标清单上底座还是 0 档的日常软件，这三个用的人最多，一个是 Qt，一个是 Chromium 加 Node，一个是自己的引擎）、2 | `tools/milestones/M9-vlc.sh` 这样一个软件一份，不开窗口、一分钟内跑完：VLC 放、停、拖、菜单、正常退出、中文；VS Code 打开文件夹、改、存；Firefox 开本地网页、填表单。v5-97：VLC 27 / 27、VS Code 12 / 12、Firefox 32 / 32 | 先补线程之间发消息、剪贴板，再查两处崩溃；不开窗口也能截图、点按钮（`KEAINIE_BASE_STAGE`），好让很多个 agent 同时试 |
| **M10**（v5-100 做完） | **装得上、开得了 32 位的**：32 位（x86）的 Windows 程序在底座上跑，普通的安装包装得上、从开始菜单开得起来、卸得掉 | 1（多数安装包的外壳、Steam、一大批老程序都是 32 位的，底座一个都开不了；目标清单第一档就是「装得上」）、2 | `tools/milestones/M10-install.sh`：NSIS、MSI、Inno Setup、自解压四种打包，静默装和点着装各一遍，开始菜单里有、开得起来、卸掉以后不留东西，装完的样子和真 Windows 2025 逐行比；32 位的整卷题和真 Windows 对；64 位的热路不变慢。v5-100：48 / 48 | 64 位进程里经苹果公开的 `i386_set_ldt` 切到 32 位代码段，Rosetta 认（v5-97 量：来回一次 63 纳秒，32 位里满速）；不借 32 位的 unix 那半，系统调用全走 64 位这边 |
| **M11**（v5-101 做完） | **自己点得着的底座**：在 Keainie 里双击一个安装包，照平常那样装，装完在启动台里找得到、点开就用，全程走底座 | 1（M9、M10 做完的本事还只有脚本用得上，用户一次也没用过底座；再往下补更多的软件，不如先把做好的交到人手里）、3（没人用就没有真毛病的来源） | `tools/milestones/M11-app.sh`，从 Keainie.app 起头、开真窗口，每一步拿截图和文件两样证：① 双击一个安装包 → 点着装完：exe 用 7-Zip 的，msi 用一个没有许可页的真软件（7-Zip 的 msi 有许可页，还替人先勾好了「我接受」，点「下一步」就是替用户同意，不点，停在那一页）；② 启动台里有它，名字、图标是它自己的；③ 点图标开得了，压一个文件再解开逐字节对，程序坞里显示的也是它的名字和图标；④ 退掉 App 再开，图标还在、还开得了；⑤ 从 App 里卸，图标没了、文件不留；⑥ VS Code、VLC、火狐从 App 里开；⑦ 坏的安装包、没装 Rosetta 这类开不了的，用人话说为什么，不许没反应；⑧ 停一个环境、卸一个程序时没存的先问，一直等到用户答；答「取消」就什么都不删，不理人的由用户说了才强行结束，停住了的也收得掉；⑨ 用户别的环境、默认运行时、装着的 App 一个字节不变；⑩ 从双击到看见窗口几毫秒，和默认运行时并排报 | 先决条件是硬链接名那一批（会丢数据）进 main；App 里先当一个选得上的运行时，不改默认 |
| **M12**（v5-104 做完） | **常用软件拿来就用**：从 Keainie 里点开二十五款常用的 Windows 软件，每款做完它最平常的一件事，全程走底座 | 1（目标是任意软件；M11 做完，人能自己点着用底座了，头一件会问的就是「我那款开得了吗」。2026-12-26 扫了二十四款，核心做完 13，卡住的十款里有好几款是同一个根，修一处开几款，比 Steam 划算：Steam 要用户本人登录，挪到 M13，可以并着做）、2（每个根先问真 Windows 再改） | 名单和每款的「平常的一件事」写在 docs/research/targets.md，动手以前定死、不许换容易的：命令行和开发（ImageMagick、Node、Go、Java 加 jadx、Git）、画图和设计（Krita、GIMP、Inkscape、OpenSCAD、MeshLab、LibreCAD）、影音（Audacity、HandBrake、MPC-HC、mpv、OBS、ShareX）、上网和办公（Chrome for Testing、LibreOffice、Thunderbird、Telegram、WinSCP、KeePassXC、qBittorrent）、做游戏（Godot）。过的线：25 款里 22 款，从 Keainie.app 点开、开真窗口、拿成品文件和截图证；要登录才有的核心，做到登录页为止、照实写，不算过。脚本留在仓库里，每次进 main 前后都能重扫，只许升 |
| **M13**（v5-104 定） | **发出去的底座站得住，Steam 在上面走通**：别人从公开的发布页装上底座，Steam 装得上、登得进、下一个小游戏、开得起来玩得动，全程走底座 | 1（底座刚公开，头一件会做的事就是装自己的软件和游戏；Mac 上用 Windows 软件的人里，冲着 Steam 来的最多，它自己也是第一大挡路石：一通，后面是一整个库）、3（在底座上开游戏没有服务进程，正好并排量快慢） | 装、更新、登录页由脚本走（`tools/milestones/M13-steam.sh`，v5-105 接上 main，11 / 11）；登录要用户本人，登好以后下一个免费的小游戏、开起来、量帧率和默认运行时比；发布页来的毛病插队修。穿插做：再扫一批二十五款没扫过的软件，按「修一处能多开几款」挑根 |
| **M14**（v5-116 定） | **没碰过的软件，头一次就开得了**：再随手挑三批、每批二十款没碰过的，头一次就做得完平常的一件事、看着没有明显做错的，三批合起来九成 | 1（目标是「任意」：固定的单子每一款都修过，答不了没碰过的行不行；头两批头一次就成的是 9 / 14 和 14 / 20，看着没做错的只有 9 / 20）、2（照出的根先问真 Windows 再改） | 挑法和两把尺子写在 `docs/research/targets.md`「第二把尺子」。一批一批来：扫一批、按「修一处能多开几款」修、再扫下一批，头一次的成数一批比一批高才算走对；三批过了线，再挑一批全新的验一回。要另装的运行库（VB6、VC）自己重写一份算进这里 | 先决条件是 0.1.1 发出去；挑的时候专挑国内常用的、老的、.NET 的、系统 XAML 的，各占一份 |

- v5-93 开 M9 的缘由：M7b（影之刃零）从 Steam 开、进关卡、边跑边转视角边打，58 帧，剩的是重场面掉一两帧、更新后头一回进关卡的停顿，
- v5-97 定 M10 的缘由：M9 只剩火狐后半段；目标清单往上推，下一个最大的挡路石是 32 位——装不上安装包，后面的软件都要手工解压。M8（不经 Rosetta）和「底座进 Keainie.app」排在它后面。
  都不挡「能玩」；而清单上日常的大软件在底座上一个还开不了。M7b 的验收脚本另补（`tools/milestones/M7b.sh`），掉帧接着在轮与轮之间减。
- M2 以后的都是候选：到时候看目标清单、`missing.py`、记分牌再定做哪个、怎么做。M8 这种纯探路的，可以在等答案、等 CI 时穿插。

#### 借来的东西排队重写（用户 2026-12-19：能重写的自己重写，以前的进展也要排进来，先后要合理）
排先后只看三样：挡不挡当前的里程碑、重写了能快多少或通用多少（拿数）、工作量。一次只开一样，站住了再开下一样；每个里程碑收尾挑一样探路。

| 次序 | 现在借的 | 为什么排这儿 | 怎么算换掉了 |
|---|---|---|---|
| 1 | D3D12：Wine 的 vkd3d 经 MoltenVK；DXMT 试验性的 D3D12 | 挡住所有 3A（影之刃零）；现有的路都建不出虚幻 5 要的设备 | M7b：自己的 `dxgi.dll`、`d3d12.dll`、DXIL → Metal 翻译，影之刃零进主菜单 |
| 2 | VC 运行库（Wine 内置的 msvcp140 这一组，版本旧） | 小；挡影之刃零的启动器；微软的原版不许再分发，不能靠用户另装 | 主线：我们给的这一组版本不旧过程序认的、行为照真 Windows；先写测试。**先做完了一半（v5-70）**：装了原版、或者程序自己带了一份的，先用原版（`crates/keainie-wine/src/vc_runtime.rs`），不用再手工加覆盖；什么都没装、程序又要比 14.42 新的，还是会报缺 |
| 3 | D3D10/11、dxgi：DXMT | 游戏每帧的开销现在和默认运行时打平，就因为两边是同一份 DXMT；D3D12 站住以后 Metal 那一半能共用 | 同一批游戏（DOOM Retro、osu!）每帧指令、帧率不输 DXMT，再换 |
| 4 | 程序这一侧的系统库：Wine 的 ntdll、kernelbase、user32、gdi32、shell32… | 最大的一块；按「软件撞上哪个不对、哪个最热」一个个来，不一口气换。现成的入口：`ShellExecuteExW` 开 `.lnk` 在底座上不成 | 每换一个，整轮分数不降、对应的软件照样过验收 |
| 5 | 指令翻译：苹果系统自带的 Rosetta（不用再分发，但纯计算比原生慢约 2 倍） | 最难；里程碑表 M8「不经 Rosetta」探路；等前面几样有了数再定 | 同一个计算程序（`7z t`、Python）比经 Rosetta 快 |
| 6 | 默认运行时整套（Wine、wineserver、MoltenVK） | 底座能装能开的软件够多了，默认运行时就能退休；现在它是今天给人用的那一份 | 目标清单上底座的档不低于默认运行时 |

**重写要重写干净（用户 2026-12-21 定）**：底座能独立跑、不再借 Wine 的文件以后，再定要不要把协议换成用户自己的 LexZeon License；在那之前协议文件不动。
为了留着这条路：新写的代码照公开文档和真 Windows 的实测写，不照 Wine 的写法；非对上 Wine 内部接口不可的，单独放一个文件，写明看了哪个文件、只用了接口还是照着写的。
要重写和要逐个查的文件列在 BACKLOG B126。

以前自己写、但走了稳路的，同样排着（探路候选）：交帧不过 Mac 主线程（M4）；外壳窗口登记、工作区改成几个进程共用（M7）；
控制台窗口（M7 没算进去的 M1）；Everything 按卷建索引（M5）。

- **M1 做完了（v5-3，2026-12-19）**：验收脚本 `tools/milestones/M1.sh` 退出 0。解压 5344 个文件 1.13 秒（原生 0.52、默认运行时 4.81），
  和原生解出来的逐字节一样；压缩 0.64 秒（默认运行时 2.06），压出来的包原生 7zz 校验过；Python 脚本从敲命令到退出 0.72～0.80 秒
  （默认运行时 0.91～0.95）；Mac 终端里中文读写对、`^D` 结束输入和 Windows 上按 Ctrl+Z 一样；`time.process_time()` 有数；
  `missing.py` 里两个程序没做的调用 0 个。验收命令（跑过，退出 0）：
  `S=/private/tmp/claude-501/s/818295191470/scratchpad; tools/milestones/M1.sh $S/base-target/x86_64-apple-darwin/release/keainie-base $S/rt-0013/lib/wine/x86_64-windows/ntdll.dll $S/b7z $S/bpy`
  （7-Zip 文件夹要有 `app/7z.exe`、`mac/7zz`、`w/out.7z`，Python 文件夹要有 `Python314/`、`t/bench.py`；草稿目录没了照 targets.md 重下，
  数据用任意一个几千个小文件、带中文名的文件夹先压一遍）。
- **M1 复盘**（三行）：① 对照目标没歪：4 轮交出了能用的命令行成品，三项都比默认运行时快（解压 4.3 倍、压缩 3.2 倍、Python 1.2 倍），
  每个行为都有真 Windows 的答案；但还只是命令行，离「任意软件」「有界面的系统」最近的一步是图形程序。② 慢在哪：比 Mac 原生还慢 2 倍上下，
  `7z t` 只算不写就差 2 倍，是 Rosetta；Python 纯算两边都经 Rosetta，底座只快在起动。③ 下一步：主线一轮，然后 M2 7-Zip 图形界面；
  M8（不经 Rosetta）是追原生的唯一路，等答案、等 CI 时穿插探路。
- **主线 v5-4 查过了**：v5-2 记的「`keainie run` 把中文参数换成 `_`」是误判。中文参数、中文路径（相对的，或者用对盘符的）都对；
  当时是我给 7-Zip 写错了盘符（k7probe 里 7-Zip 的文件夹是 Q:，P: 是 Python 的），7-Zip 往管道里打印时代码页显示不了中文，才看到 `_`。
  顺着查出一个真的：传 **Mac 路径**时 7-Zip 把 `/` 换成 `\`，当成当前盘上的路径找不到（Python 经 Wine 认得 `/` 开头的路径，没事）。
  改了：`keainie run` 启动前把参数里的 Mac 路径换成环境里的 Windows 路径，所在文件夹没有盘符就配一个，主目录本身、Keainie 的数据目录不配
  （和 `open --with` 一样，ADR 0107）。下一次主线大约 4 轮以后。
- **M2 做完了（v5-9，2026-12-19）**：验收脚本 `tools/milestones/M2.sh` 退出 0，四步在副屏上用合成输入走通：带包打开 7zFM、双击进中文名的文件夹；
  工具栏 Extract、对话框 OK，解出来的 5344 个文件和原生 7zz 解的一样（9.2 秒，含起动和脚本里固定等的 6.5 秒）；选中文件夹、Add、
  7zG 的对话框 OK，压出来的包原生 7zz 校验过、再解出来一样（15.5 秒，同样含固定等待）；菜单栏画出来，点 Help 弹出菜单、点 About 7-Zip
  弹出关于对话框。菜单栏题 13 道里消息次序 8 道和真 Windows 一字不差，只有每项宽差一两个像素（Mac 上没有 Segoe UI）。
  验收命令（跑过，退出 0）：
  `S=/private/tmp/claude-501/s/818295191470/scratchpad; tools/milestones/M2.sh $S/base-target/x86_64-apple-darwin/release/keainie-base $S/rt-0013/lib/wine/x86_64-windows/ntdll.dll $S/b7z $S/m2/shots`
  （7-Zip 文件夹要有 `app/7zFM.exe`、`app/7zG.exe`、`mac/7zz`、`w/out.7z`；点的位置写在脚本开头，换版本要重量）。
- **M2 复盘**（三行）：① 对照目标没歪：5 轮（v5-5～v5-9）交出第一个能用的图形程序，靠的是摆窗口、滚动条、双击、文字度量、菜单栏、
  菜单循环这些通用的窗口层，每一样都先问真 Windows（这 5 轮新出 150 道，两台一样），不认软件名；目标清单 7-Zip 那一格还是 3 档：
  到 4 档要输入法打中文（地址栏），到 5 档要不经 Rosetta（M8）。② 慢在哪、缺在哪：图形界面的速度还没和默认运行时并排量（要给默认运行时也接上合成输入）；
  快捷键（`TranslateAccelerator`）、插入符、列表选中行、右键菜单（`TrackPopupMenuEx`）、子菜单里再开子菜单还没做，日常用会碰到；
  界面字宽靠 Mac 的替代字体，差一两个像素。③ 下一步：主线一轮（上一次是 v5-4，已经 5 轮）；然后定 M3：拿 `missing.py`
  比 SumatraPDF（目标清单 1 档）和 Notepad++（目标清单 0 档、默认运行时 2 档）谁离能用近，先做近的。
- **M2：7-Zip 图形界面**（v5-5 开始）。凭什么先它：接着 M1 的同一个软件，用户拿到第一个完整的图形程序；7zFM 在底座上已经能开着不退，
  缺口最清楚；SumatraPDF 卡在 GDI 的退出码 5，排后。
  - **v5-5 做了摆窗口一批**（MoveWindow、DeferWindowPos 三件、SetParent，问真 Windows 28 道，26 道对）：7zFM 带包打开时工具栏、地址栏、
    带列头的列表、中文文件夹名、状态栏都摆对了（以前全挤在左上角）。顺手查出两个通用的：父窗口挪了子窗口不跟着走（矩形存的是屏幕坐标）；
    `CreateWindowExW` 的 `hInstance` 给 NULL 找不到类（真 Windows 建得出来）。
  - 看画面：合成输入脚本加了 `shot <文件>`，把头一个窗口的整幅画面存成 BMP，`sips -s format png` 换 PNG。第一条命令（跑过）：
    `S=/private/tmp/claude-501/s/818295191470/scratchpad; printf 'wait 4000\nshot %s/m2/fm.bmp\n' $S > $S/m2/shot.txt; cd $S/b7z/w && KEAINIE_BASE_SHOW_ON=1 KEAINIE_BASE_FAKE_INPUT=$S/m2/shot.txt timeout 10 $S/base-target/x86_64-apple-darwin/release/keainie-base --ntdll-start $S/rt-0013/lib/wine/x86_64-windows/ntdll.dll $S/b7z/app/7zFM.exe out.7z`
  - **v5-6 做了滚动条和双击**（问真 Windows 滚动条 32 道、双击 21 道，两台一样；底座对 31、20）：`SetScrollInfo`（`SetScrollPos`、
    `SetScrollRange` 也走它）、`ShowScrollBar`、`GetScrollInfo`；用得着时自己显示、用不着时自己藏（带 `SIF_DISABLENOSCROLL` 的不藏），
    显示、藏起像换边框那样摆一次；DefWindowProc 的 WM_NCPAINT 画滚动条、WM_NCHITTEST 认滚动条。看得见的子窗口变了：父窗口重画它前后占的两块、
    当场擦背景，父窗口先画、子窗口后画（以前子窗口先画好又被父窗口盖掉）。双击照文档：同一个窗口、同一个键、双击时间内、
    挪开不到 SM_CXDOUBLECLK 的一半（4 时 1 个像素算、2 个不算），类带 `CS_DBLCLKS` 的换成双击，第三下又是普通的。
    7zFM 双击「数据」进得去，17 个子文件夹列出来。
  - **v5-7 做了文字度量一批和验收脚本**。地址栏的路径是一个黑块、解压对话框的输入框没字：借来的 Uniscribe（usp10）把一串拆成一段段，
    经 `NtGdiGetCharABCWidthsW` 问每个字形多宽，底座以前不认，每段宽 0、全画在同一个位置。借来的 gdi32 按字形号问时第二个数是
    「几个」（`first=0x41 last=1`，从 first 起连着的号），按字问时才是「最后一个」。做了 `NtGdiGetGlyphIndicesW`、
    `NtGdiGetCharABCWidthsW`、`NtGdiGetCharWidthW`（INT、FLOAT、按字形号）、`NtGdiGetTextCharsetInfo`、`NtGdiGetFontData`、
    `NtGdiGetOutlineTextMetricsInternalW`（`base_nt::font::outline_text_metrics` 照文档排 64 位的 232 字节，名字放在后面）。
    问真 Windows `tools/nt-answers/w_glyph.h` 56 道（两台一样），底座对 40：宽一字不差；浮点宽是整数宽除以 16（11 像素答 0.6875）；
    0 个字答 GDI_ERROR、倒过来的范围错误码 87、坏 DC 错误码 6；没对的是 ABC 的左右空白（A、C，真 Windows 经 TrueType 微调，
    底座全给 B，15 道，7zFM 看不出差别，等有程序要再做）和 Uniscribe 跟 GDI 比像素那道（真 Windows 自己的 Uniscribe 就和 GDI 不一样，
    底座用的是借来的，改不到）。
  - **验收脚本 `tools/milestones/M2.sh`**：合成输入走四步，答 0 才算过。压缩时 7zFM 另开 7zG.exe：环境变量
    `KEAINIE_BASE_FAKE_INPUT_CHILD` 给子进程一份自己的脚本（再往下的孙进程没有）；`shot <文件> last` 截最后建的窗口（对话框）。
    现在前三步过（解 5344 个文件 9.3 秒、压缩 15.5 秒，都含起动和等对话框），第四步菜单栏画出来了、点开还不行。第一条命令（跑过）：
    `S=/private/tmp/claude-501/s/818295191470/scratchpad; tools/milestones/M2.sh $S/base-target/x86_64-apple-darwin/release/keainie-base $S/rt-0013/lib/wine/x86_64-windows/ntdll.dll $S/b7z $S/m2/shots`
  - **v5-8 做了菜单栏「画出来、点得中」**。问真 Windows `tools/nt-answers/w_menubar.h` 13 道（两台一样）：菜单栏在标题栏下、
    客户区上，高 SM_CYMENU 少一行；每项从左排起，宽是字宽加两边留白；最后一项右边空着的地方也答 HTMENU；画了字。
    决定**在窗口里画**，不放进 Mac 的菜单栏：真 Windows 的答案是菜单栏在窗口里（程序拿 `GetMenuBarInfo`、`GetMenuItemRect` 问位置），
    程序还可能自己画菜单（owner-draw）或自己处理 WM_NCPAINT，放到 Mac 的菜单栏这些都对不上。做法：
    顶层窗口在 Mac 上露出来的从客户区换成「窗口去掉边框和标题栏」那块（`base_nt::window::inner_rect`：菜单栏、滚动条、客户区），
    画面盖住整块，客户区视图只占客户区那块（Metal 视图仍挂在它上面，游戏不受影响；没菜单的窗口两块一样大）；
    DefWindowProc 的 WM_NCPAINT 画菜单栏（底色 COLOR_MENUBAR，字用菜单字体，`&` 去掉、按 Alt 以前不画下划线），`NtUserDrawMenuBar` 重画；
    WM_NCHITTEST 认菜单栏（HTMENU）和标题栏（HTCAPTION）；找鼠标下的窗口看整个窗口矩形，命中不是 HTCLIENT、没抓着鼠标的
    取消息时换成 WM_NC* 的（`base_nt::input::non_client`，wParam 是命中、lParam 是屏幕坐标）；非客户区不管类带不带 `CS_DBLCLKS`
    都有双击（以前没对的 `dblclk_caption_twice` 对了）。底座答菜单栏题：位置、点中、画字对；每项宽差一两个像素（Mac 上没有 Segoe UI，
    换成 Helvetica Neue，19、21、25 对 32、34、39 的留白一样）；8 个点击场景都只走到 `ncdown:5`，菜单循环还没做。
  - **v5-9 做了菜单循环，M2 验收过了**。真 Windows 的次序（`Window/menubar_click_*`、`menubar_alt_*`、`menubar_move_across`）：
    WM_NCLBUTTONDOWN(HTMENU) → DefWindowProc 发 WM_SYSCOMMAND SC_MOUSEMENU → WM_ENTERMENULOOP(0) → WM_INITMENU(菜单栏) →
    WM_MENUSELECT（鼠标选的带 0x8000）→ WM_INITMENUPOPUP(子菜单, 第几项) → 队列空了 WM_ENTERIDLE → … → WM_UNINITMENUPOPUP →
    WM_MENUSELECT(0xFFFF0000, 0) → WM_EXITMENULOOP(0) → 投 WM_COMMAND。Esc 关了弹出的再选回菜单栏那项（不带 0x8000）；鼠标挪到
    别的项上先关、选回原来那项、再选新的、再弹；点开着的那项再点是关；点变灰的不算；单按 Alt（松开时还是 WM_SYSKEYUP）是
    SC_KEYMENU 0，只亮头一项不弹；Alt+F 是 SC_KEYMENU 'f'，弹出来、选中头一项。底座：`calls/track.rs` 在 DefWindowProc 里转自己的循环
    （从这条线程的队列什么都取，鼠标、键盘归菜单，别的照常交给窗口过程，WM_CANCELMODE、`NtUserEndMenu` 叫它关）；弹出菜单是
    `#32768` 类的窗口，底座自己登记、摆在那项下面、画（借来的 user32 的窗口过程转回 `NtUserMessageCall` 的 0x29c）；
    `GetMenuItemRect` 认弹出来的菜单（给 NULL 窗口也行）；菜单栏上选中的那项亮起来。纯算的放在 `base_nt::menu`
    （`select_wparam`、`mnemonic`、`next_item`、`popup_items`）。弹出菜单每项多高、多宽真 Windows 没答过，照经典样式排。
  - **还差（不挡验收，挡日常用）**：① 快捷键 `NtUserTranslateAccelerator`；② 插入符 `CreateCaret`、`SetCaretPos`、`ShowCaret`、
    `GetCaretPos`；③ 列表选中的那行字是白的、底没画蓝；④ 右键菜单 `NtUserTrackPopupMenuEx`、子菜单里再开子菜单（7zFM 的 CRC）；
    ⑤ 界面字宽（Selawik，见下）。
  - 候选：Microsoft 开源的 Selawik 字体（SIL OFL）和 Segoe UI 度量兼容，打包它能让界面字宽和真 Windows 一样；要写 ADR，以后定。
  - 量性能要带 `KEAINIE_BASE_SHOW_ON=1`（开在副屏上、有垂直同步，三遍差不到 0.3%）；不带时帧率不封顶，同一版三遍能差 30%。
    比两版要背靠背交替量，两次量不能同时跑（`game-cost.sh` 的临时文件夹会互相删）。
  - 盘：cargo 新的构建目录（`<目标目录>/…/build/base-host/<散列>`）每编一次多一份几十 MB，10 小时攒了 105 份、十几 G，盘满时整卷
    `NtSetInformationFile/eof_section_*` 两道会错。每轮开头清：`find <目标目录> -path '*/build/base-host' -maxdepth 5 -type d -exec rm -rf {} +`
    （草稿目录的 base-target、test-target 和 `~/.keainie/build/vq-main-target` 都要清，下次编时构建脚本重跑一次）。
  - 双击进文件夹的截图（跑过）：`S=/private/tmp/claude-501/s/818295191470/scratchpad; printf 'wait 4000\nclick 30 106\nclick 30 106\nwait 3000\nshot %s/m2/fm-in.bmp\n' $S > $S/m2/into.txt; cd $S/b7z/w && KEAINIE_BASE_SHOW_ON=1 KEAINIE_BASE_FAKE_INPUT=$S/m2/into.txt timeout 12 $S/base-target/x86_64-apple-darwin/release/keainie-base --ntdll-start $S/rt-0013/lib/wine/x86_64-windows/ntdll.dll $S/b7z/app/7zFM.exe out.7z`
  - 两道没对、规矩还分不清的：`Window/layout_parent_moved` 真 Windows 给看不见的顶层窗口改大小后问了三次图标（`Window/resize` 看得见的没问）；
    `layout_parent_popup` 弹出窗口换成子窗口后真 Windows 激活它自己，底座激活了它的父窗口。滚动条那批题里加了两道把前一条分开。
    还没对的：`Window/scroll_info_vert`（`GetScrollBarInfo` 没做）；`dblclk_caption_twice`（真 Windows 在标题栏上双击给 WM_NCLBUTTONDBLCLK，
    不要 `CS_DBLCLKS`；底座顶层窗口的标题栏是 Mac 画的，点不到窗口里，ADR 0310）。
- **M3：SumatraPDF**（v5-11 开始）。凭什么是它：目标清单里离能用最近的下一个（底座 1 档，Notepad++、Everything 0 档），
  阅读器是日常软件里最常见的一类；M2 做的窗口层它都用得上。验收门槛改了一处（看数据定的）：原来写「页面截图和默认运行时的比对得上」，
  两边字体、窗口大小都不一样，逐像素比不了；换成标题、页面有字、翻页和搜字后画面变了，中文对不对看截图（发给用户的那几张）。
  搜字只搜英文词：合成输入只能按键，打中文要输入法，那是目标清单的 4 档。
  - **v5-11**：一开就崩（退出码 5）查清了：`CreateDIBSection` 给了文件映射（hSection），底座只做了自己要一块内存的那种，答 0，
    程序往空指针里写。出题 `w_dibsec.h` 问真 Windows 8 道，两台一样：像素就是映射里偏移处那一块（两边写的互相看得到），
    GDI 自己映射的视图从偏移往下取整到 64 KB 的地方起（偏移 4100 的像素地址低 16 位是 0x1004）；`DIBSECTION` 的 dshSection 是程序给的句柄、
    dsOffset 是给的偏移；偏移不是 4 的倍数的答 0、错误码不动；映射放不下、只读的答 0、错误码 87；映射的句柄关了位图照样能用；
    DeleteObject 以后 GDI 那个视图没了，程序自己的视图不受影响。底座照着做（`new_dib_in`），8 道全对，弄坏三处都抓到。
    **SumatraPDF 在底座上打开了中文 PDF**：标题、页码「1 / 3」、正文的中文都画对了（底座 1 → 2 档）。
  - **v5-12（M3 做完）**：出题 `w_accel.h` 问真 Windows 22 道（两台一样）：按键对上表里一项（虚拟键要 Shift、Ctrl、Alt 都一样，
    多按了也不算；字符项看 WM_CHAR、分大小写，要不要 Alt 看 lParam 第 29 位）答 1，当场给传进来的窗口送 WM_COMMAND(命令, 1)、lParam 0，
    焦点在子窗口也送给它；命令在窗口菜单里的先送 WM_INITMENU、一路的 WM_INITMENUPOPUP(子菜单, 第几项)，变灰的不送命令、照样答 1；
    表不对答 0、错误码 1403，窗口是 NULL、不是按下的答 0、错误码不动；按住不放每下都翻。底座做 `NtUserTranslateAccelerator`
    （纯算的 `base_nt::menu::accel_command`、`command_path`），弄坏三处（变灰的照送、不送 WM_INITMENUPOPUP、修饰键不严）都抓到。
    跑验收时又查出两件：**按键归取消息时的焦点**（真 Windows 的 `Window/accel_typeahead`：按下时焦点在 child、取以前挪到 child2，
    WM_KEYDOWN 给 child2），底座原来在按下时就定了，点一下页面紧接着按 PageDown 时键落到旧焦点上；改成取消息时把还没取的按键消息改给
    这条线程此刻的焦点（`Queue::retarget_keys`，先写测试）。另一件是验收脚本自己的：合成输入的 Ctrl 要先发 Control 的 flagsChanged
    （真键盘就是这个次序），只在 F 上挂 Control 位底座不认；打字照人的快慢隔 0.1 秒（程序边打边搜，几毫秒连打完时回车赶在搜索结束以前，
    「下一个」还没亮，回车不算）；exe 复制到临时文件夹跑（便携版把开过的标签页存在 exe 旁边，上一次的会带过来）；第三步原来只比整张图，
    搜索框里有了字就算过，改成只比页面那块、还要最上面的窗口仍是主窗口（之前一次是 g 被当成快捷键打开了「跳到第几页」，也算过了）。
    **M3 验收过了**，整轮编的底座连跑三遍都退出 0。
  - **M3 复盘**（三行）：① 对照目标没歪：两轮交出第二个能用的图形程序，靠的还是通用的一层（DIB section 放在文件映射里、快捷键表、
    按键归谁），三样都先问真 Windows（这两轮 30 道，两台一样），代码里不认软件名；目标清单 SumatraPDF 底座 2 → 3 档。
    ② 慢在哪、缺在哪：验收脚本两次误判成过（只比「画面变了」），门槛要看结果本身（页码、页面内容），不能只看有没有变化；
    搜到的字盖着黑框、工具栏图标是黑的（`NtGdiAlphaBlend`、8 位 DIB、`CreatePatternBrushInternal`），还有插入符、路径、变换一批没做；
    启动到文档加载完冷 1.16 秒、热 0.43 秒，默认运行时还没并排量。③ 下一步：M4（DOOM Retro 完整可玩、比默认运行时省），
    这是性能那条腿：M1 以后再没拿「够快」的数往前推过；v5-14 轮到主线。
  - **原来写的还差（v5-11）**：① 键盘：PageDown、Ctrl+F 都没反应，撞上 `NtUserTranslateAccelerator` 没做（M2 记着的快捷键），
    先出题问真 Windows 快捷键表怎么翻成 WM_COMMAND（和菜单的关系、WM_INITMENU、按住不放、Alt 组合），再看键盘焦点在不在页面上；
    ② 工具栏的图标是黑的：8 位 DIB（`CreateDIBSection` 子号 8）、`NtGdiAlphaBlend`、`NtGdiCreatePatternBrushInternal`；
    ③ 路径一批（`BeginPath`、`EndPath`、`FillPath`、`PolyDraw`）、变换（`GetTransform`、`ModifyWorldTransform`）、`EnumFonts`、插入符。
    验收命令（v5-12 跑过，三步都过）：
    `S=/private/tmp/claude-501/s/818295191470/scratchpad; tools/milestones/M3.sh $S/base-target/x86_64-apple-darwin/release/keainie-base $S/rt-0013/lib/wine/x86_64-windows/ntdll.dll $S/m3/app $S/m3/shots`
    （`$S/m3/app` 里是官网的 SumatraPDF 3.6.1 64 位便携版，sha256 `98b33a51…877a544`，见目标清单）。
- **M4：DOOM Retro 完整可玩、比默认运行时省**（v5-13 开始）。凭什么现在做它：目标里「硬件性能放到最足、比现有的快」这条腿，
  M1 以后没再拿数往前推过；DOOM Retro 在底座上已经能跑（ADR 0295），离完整可玩最近的游戏就是它。验收照里程碑表：声音、键盘鼠标、
  存读档、全屏都行，每帧 CPU 比现在降 15% 以上，和默认运行时并排不输。门槛是现在的估计，v5-13 先量清楚再定。
  - 起点（v5-12 量，整轮编的底座，60 帧的那两遍）：每帧指令 18.30 百万条，每帧 CPU 5.66～6.32 毫秒，每帧能量 1.70 毫焦，
    帧间隔 p99 18 毫秒；整轮里那次每帧 CPU 4.48～4.78 毫秒（量的时候机器忙不忙会差一截，比两版要背靠背交替量）。
  - 第一条命令（v5-12 跑过）：
    `S=/private/tmp/claude-501/s/818295191470/scratchpad; KEAINIE_BASE_SHOW_ON=1 tools/base-perf/game-cost.sh $S/base-target/x86_64-apple-darwin/release/keainie-base $S/rt-0013/lib/wine/x86_64-windows/ntdll.dll $S/doom-d3d $S/m4-base0 3`
    然后看声音（底座有没有声卡那一层）、存读档、全屏各缺什么，和默认运行时同一份 DOOM Retro 并排量。
  - **v5-13 做了什么**：先摸清缺什么：声音底座早就通了（ADR 0263，CoreAudio 按进程问，游戏进程在出声）；键盘、F6 快存 F9 快读
    都对；缺两样。① **全屏**：Alt+Enter 以后 Mac 窗口还带标题栏、没盖满屏。SDL 切无边框全屏是 SetWindowLong 去掉边框、再 SetWindowPos
    只改大小，不带 SWP_FRAMECHANGED；底座只在带它时换 Mac 窗口的样式。问了真 Windows（`Window/restyle_resize`，两台一样：只改样式、
    只挪时边框不变，改大小那一刻照新样式重算），改成改了大小也换样式。② **鼠标**：底座只做了原始输入的登记，从没发过 WM_INPUT；
    SDL2 的相对鼠标模式（看 SDL 2.32 的开源代码当线索）转身、开枪都只认 WM_INPUT。出题 `w_rawin.h` 问真 Windows 10 道，两台一样：
    WM_INPUT 在老的鼠标消息前面、一个 MOUSEINPUT 一条、wParam 0、注入的 hDevice 是 NULL、整条 48 字节（头 24）、额外信息照给的；
    RIDEV_NOLEGACY 只有 WM_INPUT；GetRawInputData 句柄不对 -1/6、头大小不对 -1/87、放不下 -1/122 并写回要的大小、命令不对 -1/87、
    没给大小 -1/998；派发完旧句柄问不到（探路）。底座：`base_nt::raw_input` 的 `Mouse`（RAWINPUT 的排法、SendInput 标志换成 RI_MOUSE_）、
    `read`（GetRawInputData 怎么答）、`Records`（句柄表），先写测试；`calls/raw.rs` 在 SendInput 和 Mac 的鼠标挪、按、滚三处先放 WM_INPUT
    （Mac 来的 hDevice 是设备表里那个鼠标），`NtUserGetRawInputData`。10 道全对，故意弄坏三处（WM_INPUT 放到后面、不管 NOLEGACY、
    放不下不写回大小）题都抓到。有两道（`rawin_no_target`、`rawin_removed`）老的 WM_MOUSEMOVE 在真 Windows 上两遍落的位置不一样
    （有一遍晚到、算进下一道），改成只数 WM_INPUT。
  - **验收脚本** `tools/milestones/M4.sh`：DOOM 画在 Metal 上，合成输入的 shot 读不到，截图用 `screencapture -l <窗口号>`
    （`window-of.c` 找窗口号；录屏权限只查不问）；合成输入加了 `mark`、`until` 两条和脚本对时（脚本截完图才往下按）。声音用
    `audio-running.c`（CoreAudio 公开的 `kAudioProcessPropertyIsRunningOutput`，按进程问；带 `-nosound` 答 0）。开枪要按住 150 毫秒
    （游戏每 1/35 秒看一次按键，合成的按下松开挨着会落在同一拍里漏掉），看左下角弹药数那一小块变没变（50 → 49）；只比整张图时
    开枪没开也过不了门槛，是看截图才发现的。整轮编的底座连跑三遍都退出 0。
  - **和默认运行时并排**（同一份 DOOM Retro，都在 280 Hz 的主屏，`-nosound`，见记分牌）：默认运行时 100 帧/秒，每帧 93 百万条指令、
    CPU 10.6 毫秒、能量 30.7 毫焦；底座 274 帧/秒，每帧 18.2 百万条、CPU 1.86 毫秒、能量 4.5 毫焦，省 5～7 倍，帧率高 2.7 倍。
    默认运行时的帧率 xctrace 录不到（Wine 起的进程，按进程号挂上去说程序退出了，录全部进程又没有它的交帧），从游戏自己画的帧率读
    （`tools/base-perf/default-cost.sh`）。**门槛改了一处**：原写「每帧 CPU 比现在降 15%」是没有默认运行时的数时定的，现在量到
    已经省 5 倍以上，「比现有的快」这条过了；副屏 60 Hz 时每帧 CPU 6.3 毫秒、主屏 274 帧时 1.86 毫秒，每帧 CPU 大半是跟着秒走的固定开销，
    拿它当门槛不稳。挪成探路（交帧不过 Mac 主线程），不挡 M4，先去让下一个软件能用（第一性 1）。**M4 验收过了**。
  - **M4 复盘**（三行）：① 对照目标没歪：一轮交出第一个完整可玩的游戏，补的两样（原始输入、改大小时换样式）是所有 SDL、
    多数游戏都走的通用路，先问真 Windows（11 道，两台一样）；并排量第一次把「比现有的快」落到同一游戏上：每帧省 5 倍以上。
    ② 慢在哪：验收脚本又差点误判（开枪只比整张图），门槛要落在结果本身（弹药数）；临时文件夹里攒了 171 GB 的 xctrace 中间文件
    （每轮量性能都留，盘一度只剩 4.7 GB），frame-cost.sh 改成录完删这次新多出来、没有进程开着的（xctrace 不认 TMPDIR）。③ 下一步：v5-14 轮到主线；
    然后 M5（Notepad++、Everything：打开、编辑、保存中文文件；搜文件）。
  - **v5-14 更正「比默认运行时省 5～7 倍」**：v5-13 并排时默认运行时的 DOOM 根本没走 DXMT。默认运行时装的 DXMT k1 的
    `SetRotation` 答 `E_NOTIMPL`，SDL2 的 D3D11 渲染器建不成，退回 D3D9，走 Wine 自己的 wined3d（经 OpenGL）：抽样看到 `wined3d_cs` 线程在忙、
    `opengl32.so` 在交帧，游戏把配置改回 `vid_scaleapi "direct3d"`。底座那边一直用 k3（补丁 0003 照真 Windows 答转向，ADR 0295），走的是 D3D11。
    同一份 DOOM、同一块主屏、同一种量法（`rusage.py` 第 8～15 秒，游戏进程加 wineserver）再量：
    默认运行时 + k1（现在发给用户的）每帧 93 百万条指令、10.6 毫秒 CPU、30.7 毫焦、100 帧/秒；
    **默认运行时 + k3**（CI 编的，`KEAINIE_DXMT` 指过去）每帧 16～20 百万条、约 2.2 毫秒、约 2.8 毫焦、220～280 帧/秒；
    底座 + k3 每帧 18.2 百万条、1.83 毫秒、4.45 毫焦、273 帧/秒（3 遍）。所以 DOOM 这种显卡闲着的游戏，底座和默认运行时打平：
    底座 CPU 时间少两成，但时钟跑得高（2.9 对 2.1 GHz），能量反而多五成。底座在「比现有的快」上还没有游戏方面的证据，
    只有文件那一层（7-Zip 解压 1.1 对 4.8 秒）和起动。门槛那一条（「每帧省 5 倍以上」）撤回，M4 验收里能用的那几项照旧过。
    **默认运行时这边的收获更大**：所有用 SDL2 D3D11 渲染器的程序在默认运行时上都掉回 wined3d，发了 k3 就回到 DXMT，DOOM 帧率 100 → 220～280、
    每帧指令少 8 成。k3 不必等本机装 Metal 工具链：CI 的 Mac 机器上能整份编（run 50499679700，只编不发），产物核对过摘要，
    转向题 195 / 195，默认运行时 DOOM 走 D3D11。发布要用户点头（NEEDS_YOU）。
  - **k3 发布了（v5-17，2026-12-19 用户同意）**：推标签 `dxmt-v0.81-k3`，CI 编好发到 GitHub Releases（带源码包）。下载核对 sha256
    `f08702c3…7365be`，用发布的这份跑转向 195 / 195、三角形 12 / 12（d3d11、dxgi 是重新编的、和测过那份不是逐字节一样，所以重跑；winemetal.so 和 k1 的
    一字不差）。`components.rs` 默认钉到 k3，k1 留成 `DXMT_K1`：只装了 k1 的环境在装上 k3 之前照旧用它，排在官方版前面（先写测试）。
    `keainie component install dxmt` 真装过一次，摘要对。转向、三角形、小游戏这几个脚本的默认 DXMT 换成装好的 k3。
- **M5：Notepad++、Everything**（v5-15 开始）。凭什么：目标清单里离能用最近的两个日常软件（默认运行时都是 2 档，底座 0 档），
  一个编辑器、一个搜文件，代表最常见的两类小工具。验收照里程碑表：打开、编辑、保存中文文件；建好索引搜到一个文件。
  - 起点（v5-13 跑过）：官方 GitHub 发布页的 Notepad++ 8.9.9.1 便携版（`npp.8.9.9.1.portable.x64.zip`，sha256 `cbcefa34…51b47779`，
    和发布页的 digest 对上）解在 `$S/m5/npp`，底座上一开弹出「Exception On WM_CREATE」；前面撞上的没做的调用：`NtGdiEnumFonts`、
    `NtUserGetCaretBlinkTime`、`NtOpenThreadToken`、`NtDuplicateToken`、`NtGdiCreatePatternBrushInternal`、`NtFsControlFile` 的一种用法。
  - 第一条命令（v5-13 跑过）：
    `S=/private/tmp/claude-501/s/818295191470/scratchpad; cd $S/m5/npp && printf '%s\n' "wait 6000" "dialog" > $S/m5/in.txt && KEAINIE_BASE_SHOW_ON=1 KEAINIE_BASE_FAKE_INPUT=$S/m5/in.txt timeout 20 $S/base-target/x86_64-apple-darwin/release/keainie-base --ntdll-start $S/rt-0013/lib/wine/x86_64-windows/ntdll.dll notepad++.exe 2> $S/m5/err.txt | grep -a MacInput`
    然后看 WM_CREATE 里哪一步抛的（先补上面几个调用，再看 Everything），写验收脚本 `tools/milestones/M5.sh`。
  - **v5-15：第 6 版公共控件**。出错框的正文是「Unlisted exception」，stderr 里是 `unimplemented function COMCTL32.dll.381`：
    第 381 号是 `LoadIconWithScaleDown`，只在第 6 版公共控件里有。Notepad++ 的清单要 `Microsoft.Windows.Common-Controls` 6.0，
    真 Windows 给的是 WinSxS 里那一份；借来的 ntdll.dll（Wine 的）照清单到 `C:\windows\winsxs\manifests` 找，底座的 C 盘里没有，拿到了
    system32 里的旧版。补了三样：① **winsxs**：运行时 dll 自己带的清单（`RT_MANIFEST` 类、`WINE_MANIFEST…` 名字的资源，13 个 dll 里
    10 个程序集）照 Wine 建前缀时的名字摆成一个 Mac 文件夹（`~/.keainie/base/winsxs/<运行时指纹>`，dll 用硬链接），只读地挂成
    `C:\windows\winsxs`（`base_nt::side_by_side`、`side_by_side.rs`，先写测试 3 + 1 个；指纹和注册表的种子共用，起动只查一次）。
    ② **列文件夹的另外六类**（1、2、3、37、38、60）：Wine 找清单用第 3 类，底座只做了 12、63。出题（第五十四批，`q_listdir.h`）问真 Windows，
    六类排法和底座照文档排的一字不差；不是列文件夹的类（4、20、29）都答 C0000003，底座原来 29 答 C0000002，改了；29 是文档列着的，真 Windows 还把 IO_STATUS_BLOCK 的
    Information 写成 0（4、20 不写），像是过了参数检查、由文件夹那边拒的，底座在看过句柄以后照写。32、33、50 没问，仍答「还没做」。
    ③ **读清单的大小**：Wine 的 ntdll 拿 `NtQueryInformationFile` 第 20 类（文件尾）查，真 Windows 不答（64 位 C0000003、32 位 C0000002，
    `/end_of_file`）。照第 ② 关的先例底座照真 Windows 答，改 Wine：`base/wine-patches/0004` 改用第 5 类（标准信息，两边都答）。
    运行时副本 `$S/rt-m5` = `rt-0013` 换上打了 0004 的 ntdll.dll（自己的开发目录 `$S/wine-m5`，`scripts/wine-dev.sh setup ~/.keainie/build/wine-dev`
    克隆出来、不动原来那份，编出来去掉调试信息；不改时编出来的和 rt-0013 的只差 6 个字节，是时间戳和校验和）。从 v5-15 起整轮检查用 `rt-m5`。
  - v5-15 过了公共控件，出错框换成「DockingManager::init : SetWindowsHookEx() function return null」：`NtUserSetWindowsHookEx` 没做。
  - **v5-16：钩子**。Notepad++ 源码（只当线索）里：主窗口建好就给本线程装 `WH_CALLWNDPROC`（装不上抛异常），保存对话框装 `WH_KEYBOARD`、
    `WH_CALLWNDPROC`，拖停靠面板装 `WH_MOUSE_LL`、`WH_KEYBOARD_LL`。出题 `tools/nt-answers/w_hook.h` 问真 Windows 22 道，两台一样：
    装不上的错误码（类型 1426、过程 NULL 1427、全局没模块 1428、线程不在 87、低级钩子给线程 1429；低级钩子不给模块行），卸过的 1404；
    后装的先叫、`CallNextHookEx` 才轮到先装的；`WH_CALLWNDPROC` 只在发给窗口过程时叫（派发投递的不叫），wParam 本线程发的是 0、
    别的线程发的是 1（和文档字面说的反过来）；`WH_GETMESSAGE` 只看的 wParam 0、取走的 1，改了 MSG 窗口收到改过的；`WH_KEYBOARD` 只看的 code 3、
    取走的 0，答非 0 按下、松开都扔；`WH_MOUSE` 移动也叫、命中码 1；低级鼠标钩子带「注入的」标志 1 和额外信息、答非 0 那一下扔；
    低级键盘钩子在这台机器上没叫（照记）。底座：`base_nt::hook`（装、卸、次序，先写测试 3 个），`calls/hook.rs` 经 5 号回调
    （user32 的 `User32CallWindowsHook`）叫，插在发给窗口过程前后、取消息时、鼠标问过点在哪以后；程序在本线程 `SendMessage` 本来是 user32 自己调
    窗口过程，装了这两种钩子时改由底座经回调调（约定里没摆参数块答的就是结果）。22 道里对 19 道，差跨线程 `SendMessage`（底座还没做，
    `hook_other_thread`）和低级鼠标钩子还没叫（要在装的线程上叫，`hook_mouse_ll*`）。故意弄坏三处（次序反、键盘钩子不扔、改的 MSG 不写回）题都抓到。
    `hook_focus` 第一次打了焦点消息 wParam 里的句柄，每次不一样，改成只记是哪个窗口再问了一次。
  - **Notepad++ 主窗口开出来了**：菜单、工具栏、编辑区、行号都画对，标签栏、状态栏是黑的。撞上没做的：光标（caret）那一组、剪贴板格式、
    `LockWindowUpdate`、跨线程 `SendMessage`、`NtUserQueryInputContext`。
  - **验收脚本 `tools/milestones/M5.sh`**：Notepad++ 三项第一次跑就都过（命令行打开中文 UTF-8 文件、Ctrl+End 打 keainie 回车、Ctrl+S 存，
    读回文件逐字节比；标题照文件名、改过带 `*`、存了没 `*`）。目标清单 Notepad++ 底座 0 到 3 档（底座还剩 87.7%）。第四项 Everything 还没写。
    下一步：Everything（1.4.1.1032 便携版）在底座上开一遍，看建索引卡在哪（它在 NTFS 上读 MFT、USN，别的卷走「文件夹索引」，
    底座的 C 盘不是 NTFS，先看它怎么认卷），再写第四项。
  - **v5-17：Everything**。voidtools 官网的 1.4.1.1032 64 位便携版（sha256 `698df475…940c`，和官网公布的对上）解在 `$S/m5/ev`。
    一开主窗口就出来了（菜单、搜索框、列头），结果列表整块黑、什么都没索引。两件事：
    ① **建索引走哪条路**：Everything 默认只收 NTFS 卷（读主文件表、USN 日志，要管理员或它自己的服务），底座的盘不是 NTFS，它就不收；
    官网「Folder Indexing」说按文件夹建索引不要管理员、不要服务，Everything.ini 里 `folders=` 给文件夹（键名是在 exe 的字串里核对的）。
    这条路是通用的（任何程序看到的都是普通文件夹），所以验收走它；按卷建索引要照真 Windows 答 NTFS 的那一组控制码，是目标清单往上的事。
    给了 `folders` 以后它列了文件夹、开了 `NtNotifyChangeDirectoryFile`（底座还没做，所以文件夹里后来的变化要重开才看得到），搜得到。
    ② **结果列表黑**：`NtGdiGetNearestColor` 没做、答 0，列表拿它挑背景和字的颜色，黑底黑字。出题 `w_nearest.h` 问真 Windows 6 道（两台一样）：
    屏幕、真彩位图原样；内存 DC 没选位图（默认 1x1 单色）、单色位图在黑白里挑近的（和画单色位图的像素同一个分界）；PALETTEINDEX(5) 查默认调色板
    是 0x800080；PALETTERGB 去掉标志；CLR_INVALID 当 0；不是 DC 答 CLR_INVALID。底座 `base_nt::gdi::nearest_color`（先写测试），对 4 道；
    1 位、8 位的 DIB section 底座还建不出来（`nearest_dib1`、`nearest_dib8`）。
    ③ **修改时间差三百年**（显示 1728 年）：kernel32 的 `FileTimeToLocalFileTime` 经 ntdll 的 `RtlSystemTimeToLocalTime` 拿第 3 类
    （SystemTimeOfDayInformation）的时区偏差，底座答不认，偏差是没写的内存。文件夹列出来的时间本身是对的（导出的原始数和 Mac 的一样）。
    出题（`q_info.h` 的 `q_system_zone`）问真 Windows 17 道，两台、32 位 64 位一样：第 3 类给的不超过 48 字节都成功、照给的写这么多
    （0 也成功），超过答 C0000004、要 48；第 44、102 类（GetTimeZoneInformation、GetDynamicTimeZoneInformation 用的）给少了答 C0000004，
    给够了只写 0xac、0x1b0；现在的时间在第 8 字节，偏差和第 44 类说的对得上。第一次问时打了开机时间偏差的原数，两遍不一样（0.8～1.2 秒），
    改成只问「在一分钟以内」；第二次单题的 dll 用了 `memcmp` 链接不上（不带 C 运行库），改成自己比。底座：`base_nt::zone`（结构，先写测试 3 个），
    `zone.rs` 照 Mac 的 `localtime_r` 在今年里找换夏令时的两刻（每天看一次、二分到秒），写成「几月第几个星期几几点」（带 TZ 跑测试，
    纽约、伦敦、悉尼、加尔各答四个时区的规则对；故意把开始时间按夏令时算，测试抓到）。时区名（Windows 的叫法）要一张对照表，还空着。
  - **M5 做完了（v5-17，2026-12-19）**：验收脚本 `tools/milestones/M5.sh` 四项都过（26 秒）：Notepad++ 打开中文文件、打字、存盘逐字节对；
    Everything 按文件夹建索引，带 `-search keainie` 开，列表里正好是该有的两个文件（一个中文名、在子文件夹里），Ctrl+S 导出成 CSV 读回来，
    完整路径、大小、修改时间和 Mac 上一样，界面上的时间照本地时区显示。目标清单 Everything 底座 0 到 3 档（底座还剩 85.4%）。
    验收命令（跑过，退出 0）：
    `S=/private/tmp/claude-501/s/818295191470/scratchpad; tools/milestones/M5.sh $S/base-target/x86_64-apple-darwin/release/keainie-base $S/rt-m5/lib/wine/x86_64-windows/ntdll.dll $S/m5/npp $S/m5/ev $S/m5/shots`
    （Notepad++ 便携版解在 `$S/m5/npp`、zip 在 `$S/m5/dl/npp.zip`；Everything 便携版解在 `$S/m5/ev`、zip 在 `$S/m5/ev-dl`；草稿目录没了照目标清单重下）。
    还差的（不挡验收）：0 字节的文件大小显示成「 KB」（借来的 kernelbase 在自己给的 NUMBERFMT 里 LeadingZero 是 0 时把 0 格式化成空串，
    问真 Windows 的题 `w_numfmt.h` 在路上）；Notepad++ 的标签栏、状态栏黑；光标（caret）一组、跨线程 `SendMessage`、`NtNotifyChangeDirectoryFile` 没做。
  - **M5 复盘**（三行）：① 对照目标没歪：3 轮交出两个日常软件，补的都是通用的（WinSxS、列文件夹、钩子、最接近的颜色、时间和时区），
    共问真 Windows 54 道；Everything 没硬做 NTFS 那条路，走了软件自己就有的、不要管理员的文件夹索引，第一性 1（早点能用）。
    ② 慢在哪：出题这一侧三次返工（打了每次不一样的数、单题 dll 用了 C 运行库的函数、v5-16 的句柄），每次多等 15 分钟；
    下次出题前先在本机把单题 dll 编一遍（`answers.sh build-single`），打的数先想「两遍一样吗」。③ 下一步：v5-18 轮到主线（上一次是 v5-14）；
    然后定 M6（里程碑表写的是 Steam 库里一款 D3D11 游戏，登录要用户本人，先看目标清单和 `missing.py` 再定）。
  - **下一轮（v5-18，主线）第一条命令**（跑过）：
    `S=/private/tmp/claude-501/s/818295191470/scratchpad; CARGO_TARGET_DIR=$S/main-target cargo build -q --release -p keainie && $S/main-target/release/keainie env list`
    然后在 k7probe 里量目标清单上默认运行时还是 0 档的日常软件（VLC、GIMP、LibreOffice、Firefox 的官方 Windows 版，下载核对摘要，测完删）；
    顺带补 Wine 的 kernelbase：自己给 NUMBERFMT、小数 0 位时整数部分是 0 照写 0（`numfmt_zero_d0_l0`、`numfmt_small_d0_l0`，下一个 Wine 补丁）。
  - **v5-18（主线）做完了**：默认运行时第一次量 VLC、GIMP、LibreOffice、Firefox（官方 Windows 版，摘要都对上，新环境 `v18probe` 里量，量完删）：
    VLC 放视频出声、LibreOffice 存出带公式的 xlsx、GIMP 打开裁剪导出（逐像素对）都到 3 档，Firefox 停在 2 档（第一次启动要接受使用条款，
    要用户本人点头，NEEDS_YOU 第 8 项、B121）。目标清单默认运行时 16 到 27 / 130（还剩 79.2%）。**最大的收获是字体**：GIMP 界面上所有的字
    （英文也是）都是方块，查清是它带的 fontconfig 扫 `C:\windows\Fonts`，Wine 把 Mac 字体只登记在注册表里、文件夹是空的，凡是自己扫字体
    文件夹的程序（GTK、fontconfig 这一类）都这样。默认运行时补上：`crates/keainie-wine/src/fonts.rs` 在建环境时、注册表变了以后的启动时，
    把 CoreText 给的字体文件（Wine 找 Mac 字体用的也是它，这台 260 个）在那个文件夹里放同名的符号链接，已有的真文件不动，失效的链接删掉（光链不登记会让 Wine 把注册表里的字体删光，v5-74 补上登记）；
    一遍约 20 毫秒，注册表没变就只多一次 stat。先写测试（4 个），故意弄坏五处（不认前缀、不删失效链接、覆盖真文件、记号不比时间、
    CoreText 列表不取）都抓到。没读 Wine 的注册表是因为它等第一个程序用到字体才登记，新环境里第一次跑的程序就看不到（实测新环境 0 个）。
    顺带量清 GIMP 每次启动 107 秒的原因不在我们：被杀掉的 GIMP 没写 gimprc，下次当界面语言变了，131 个插件全部重查；正常退出过一次以后 12.4 秒。
    smoke 的 crash-probe-i686 偶发答 0（B120，重跑就过）。kernelbase 的数字格式补丁没做，挪到下一轮。
  - **下一轮（v5-19，底座）第一条命令**（跑过）：
    `S=/private/tmp/claude-501/s/818295191470/scratchpad; grep -n "LeadingZero" $S/wine-m5/src/wine/dlls/kernelbase/locale.c`
    先补 Wine 的 kernelbase：自己给的 NUMBERFMT 小数 0 位、整数部分是 0 时照真 Windows 写 0（`w_numfmt.h` 的 `numfmt_zero_d0_l0`、
    `numfmt_small_d0_l0`，`base/wine-patches/0005`，在 `$S/wine-m5` 编，照 0004 的做法换进运行时副本），Everything 的「 KB」就对了；
    然后定 M6：里程碑表写的是 Steam 库里一款 D3D11 游戏（用户的 Steam 环境不碰，要在测试环境里装就得用户本人登录），用户 12-19 说会弄来
    《影之刃零》（3A，等用户准备，NEEDS_YOU 第 9 项）；先看目标清单和 `missing.py` 再定，按「每件事先探最多 3 轮」开头先摸清那个软件自己有哪条现成的路。
  - **v5-19（底座）做完了**：Wine 补丁 `base/wine-patches/0005`（kernelbase）：自己给的 NUMBERFMT 小数 0 位、整数部分是 0、LeadingZero 是 0 时，
    一个字都没写出来就照真 Windows 写 `0`（有小数的照旧省掉 0：`.00`、`.5`，和真 Windows 一样）。运行时副本换成 `$S/rt-m6`（`rt-m5` 用 `cp -cR` 克隆，
    换上打了 0005 的 kernelbase.dll，32、64 位都换，`--strip-all`）。不改时编出来的和原来那份大小一样、差 54704 个字节：全是 locale.c 编进去的
    源码路径长短不同（开发目录在草稿目录里，原来的在 `~/.keainie/build/wine-cx`），`.rdata` 多 0x20 字节、后面的地址跟着挪，`.text` 一样大。
    整轮（`r-v19`，比 `r-m5d`）：窗口 1166 到 1168 / 1314，新对的正是 `numfmt_zero_d0_l0`、`numfmt_small_d0_l0`，新错 0；整卷 2392 / 2449 和别的都不变，
    每帧指令 18.30 百万条。Everything 空文件的大小就是「0 KB」了（没再开 Everything 看，按题算）。以后整轮用 `KEAINIE_BASE_RT=$S/rt-m6`。
  - **下一轮（v5-20）第一条命令**（跑过）：`ls ~/.keainie/targets/`（手头有的开源目标：cglp、doomretro、freedoom）
    这一轮定 M6：Steam 的游戏在测试环境里要用户本人登录（用户的 steam 环境不碰），底座上跑还得先跑 Steam 客户端，都不是一两轮的事；
    先看不要登录、能直接下的同类软件（不带反作弊的 Unity、.NET、Unreal 游戏或演示，开源的优先），按「先探最多 3 轮」摸清能走多远，再写进里程碑表。
  - **v5-20 定了 M6：osu!lazer**（`2026.1215.0-lazer`，GitHub 官方发布的 `osulazer-…-full.nupkg`，就是个 zip，摘要对上，解在 `$S/v20/osu`）。
    凭什么是它：不要登录、没有反作弊、开源；.NET 8 自带运行时（coreclr），是一大类软件；画面走 SDL3 + D3D11（和 M4 同一条显卡路）；
    有官方 Mac 原生版，比快有参照。默认运行时上开出来了（第一次启动的设置向导画对，2 档）。底座上第一次跑：.NET 运行时起来了、跑进
    `osu.Desktop.Program.Main`，Velopack 找自己的路径时 `Process.GetCurrentProcess().MainModule` 打开自己的进程（NtOpenProcess 没做）、
    再列进程（第 5 类，底座答参数错）抛异常退出。同一次还撞上没做的：NtQueryInformationJobObject、NtQueueApcThreadEx2、NtOpenThreadToken、
    NtGetCurrentProcessorNumber、NtFlushInstructionCache、NtQueryDefaultUILanguage、NtCreateDebugObject（出错以后 winedbg 的）、
    NtGdiCreatePatternBrushInternal，NtQuerySystemInformationEx、NtFsControlFile 的新用法。
  - **下一轮（v5-21，M6）第一条命令**（跑过）：
    `S=/private/tmp/claude-501/s/818295191470/scratchpad; cd $S/v20/osu/lib/app && KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 timeout 90 $S/base-target/x86_64-apple-darwin/release/keainie-base --ntdll-start $S/rt-m6/lib/wine/x86_64-windows/ntdll.dll "$S/v20/osu/lib/app/osu!.exe" 2>&1 | grep -v "^   at " | head -30`
    出进程那一组题（新文件 `q_process.h`）：NtOpenProcess 打开自己（各种权限）、打开不存在的进程号、第 5 类列进程（给少了答什么、要多少，
    自己在不在里面、进程号和名字、每条怎么接下一条、线程跟在后面多大一格），EnumProcessModules 第一个是不是 exe；只问关系，不打会变的数
    （进程个数、别的进程的名字）。出题前先 `answers.sh build-single` 本机编一遍。
  - **v5-21（M6）做完了**：出题 `q_process.h`（打开进程、读进程的内存；列进程那几道在单题里跟 NtQuerySystemInformation 一起答）问真 Windows 24 道，
    两台、32 位 64 位一样：NtOpenProcess 打开自己（各种权限、MAXIMUM_ALLOWED）成功，什么权限都不要答 C0000022，进程号不存在和 0 答 C000000B，
    线程号不是这个进程的也答 C000000B，CLIENT_ID 和名字两样都不给、两样都给答 C0000030；只要 SYNCHRONIZE 的句柄查进程答 C0000022。
    NtReadVirtualMemory 有一点读不了就答 8000000D、**一个字节也不给**（Wine 会给读得到的那部分）、读了多少写 0，权限不够的也写 0；读 0 个成功。
    第 5 类给少了答 C0000004、写要多大；头一条是空闲进程（进程号 0、没有名字）；每条 8 的倍数对齐，线程一格一格跟在 0x100 字节后面（每格 0x50，
    ClientId 在第 0x28 字节，这个大小来自 Wine 的头文件、由真 Windows 验过），名字（带结尾的 0）在线程后面。第一版问「每个线程多大」
    （名字的位置减去固定部分除以线程数），真 Windows 每次答得不一样（0x76、0xac、0x108），说明名字不是紧挨着线程，改成照每格的 ClientId 核对。
    底座：`base_nt::process` 的 open_target、open_access、process_list（先写测试 2 个），calls.rs 接上 NtOpenProcess（现在只打得开自己）、
    NtReadVirtualMemory（只读自己；按底座记的 Windows 页判断能不能读，`Space::windows_readable`，arm64 上一个 Mac 页有 4 个 Windows 页，
    Mac 那边整页能读，先写测试）、第 5 类（空闲进程、System、自己）。故意弄坏五处都抓到。底座的题目测试（questions）没有真的 PEB，
    列进程的题改成经 NtReadVirtualMemory 读 PEB，不会读到坏地址；`process_own` 在那里跳过。
    同时出了 IO 完成端口那一组（`q_iocp.h`，27 道，只在整卷问，kernel32 的公开函数）收进标准答案：先进先出、空的等 0 毫秒答 258、端口本身
    有包时有信号、关联两次答 87、关联了的文件**同步写完也来包**、读到文件尾异步答 997 再来一个错误码 38 的包、设了成功不要包就不来、
    管道先挂读（997）另一头写了才来包。底座这组现在都错（端口建不出来）。
    整轮（`r-v21b`，比 `r-v19`）：整卷 2392 / 2449 到 2416 / 2473（新对 24、新错 0；分母多的是 IO 完成端口 27 道和进程 24 道，进程那 24 道全对），
    按调用 78 / 90 到 80 / 92，窗口 1168 / 1314 和别的都不变，每帧指令 18.35 百万条（3 遍 18.31～18.38，上一轮 18.28～18.37，来回的范围里）。
    osu! 在底座上过了 Velopack，下一个挡的是 NtCreateIoCompletion（.NET 线程池建 IO 完成端口，建不了就「Failed to create an IO completion port」退出）。
  - **下一轮（v5-22，M6）第一条命令**（跑过）：
    `S=/private/tmp/claude-501/s/818295191470/scratchpad; cd $S/v20/osu/lib/app && KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 timeout 120 $S/base-target/x86_64-apple-darwin/release/keainie-base --ntdll-start $S/rt-m6/lib/wine/x86_64-windows/ntdll.dll "$S/v20/osu/lib/app/osu!.exe" 2>&1 | grep -v "^   at " | head -30`
    做 IO 完成端口：端口对象（NtCreateIoCompletion、NtSetIoCompletion、NtRemoveIoCompletion、NtRemoveIoCompletionEx，参数照 Wine 的 winternl.h
    当线索）、能等、文件关联（NtSetInformationFile 的 FileCompletionInformation、FileIoCompletionNotificationInformation）。
    底座的读写现在都当场做完；管道先挂读要真的挂着（另起线程读完再写 IO_STATUS_BLOCK、触发事件、放包），这是这一组最大的一块。
  - **v5-22（M6）做完了**：IO 完成端口。`base_nt::completion`（端口是一队包，先进先出；文件上记关联的端口和键、通知方式；
    读写做完放包：同步成功的也放，设了「成功了不要包」的不放，没给 APC 参数的不放；先写测试 3 个，故意弄坏四处都抓到），
    对象种类加 `Object::Completion`（有包算触发，等到也不拿走）。calls.rs 接上 NtCreateIoCompletion、NtSetIoCompletion、
    NtRemoveIoCompletion、NtRemoveIoCompletionEx（等的办法和 NtWaitForSingleObject 一样：没有就睡，有东西变了再看；到时间答 102、
    Ex 写拿了 0 个），文件的第 30 类（关联）、第 41 类（通知方式），NtReadFile、NtWriteFile 做完放包。照真 Windows 的 `file_read_eof`：
    异步打开的文件读到末尾也答 PENDING、结果在包里。管道先挂读：建管道时记上打开方式，异步打开、有人连着、现在一个字节也没有的读，
    马上答 PENDING，另起一条 Mac 线程等着读（Mac 的 read 直接写进程序给的地方），读完写 IO_STATUS_BLOCK、触发事件、放包。
    27 道全对。比分的 compare.awk 以前不认 `IoCompletion/` 前缀（这一组没算分），加上，单算一项。
    整轮（`r-v22`，比 `r-v21b`）：整卷 2416 / 2473 到 2443 / 2500（新对 27、新错 0），按调用 80 / 92 到 81 / 93，别的不变，
    管道 19 / 20（一次没出 zz）；单独跑 40 遍、四个一起跑 60 遍都全对，先记着，下一轮整轮再掉就查。每帧指令 18.28 百万条。
    osu! 在底座上过了建 IO 完成端口，.NET 线程池起来了，下一个挡的是 **NtSuspendThread**（垃圾回收挂起别的线程、读它们的寄存器、改道），
    同一次新撞上 NtSetInformationThread 的新用法、NtYieldExecution、NtIsProcessInJob、NtOpenThread、NtFlushProcessWriteBuffers。
  - **下一轮（v5-23，M6）第一条命令**（跑过）：
    `S=/private/tmp/claude-501/s/818295191470/scratchpad; cd $S/v20/osu/lib/app && KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 timeout 120 $S/base-target/x86_64-apple-darwin/release/keainie-base --ntdll-start $S/rt-m6/lib/wine/x86_64-windows/ntdll.dll "$S/v20/osu/lib/app/osu!.exe" 2>&1 | grep -v "^   at " | head -30`
    挂起别的线程（NtSuspendThread、NtResumeThread 对别的线程，NtGetContextThread、NtSetContextThread 对挂起的线程）：
    按「先探最多 3 轮」，大胆的路是用 Mac 的信号让那条线程停在信号处理里、把寄存器存成 CONTEXT，改了再照着回去；
    先出一组题问真 Windows（挂起计数、挂起后读到的 CONTEXT 是不是停在用户代码、改 Rip 以后恢复走到哪）。
  - **v5-23（M6）做完了**：osu! 在底座上画出了界面、进了主菜单、在放音乐，自己做的谱面导入成功。一路过的挡板：
    - **挂起别的线程**（探路第一轮就通了）：挂起次数从 0 变 1 时 `pthread_kill` 发 SIGUSR2。信号处理看 gs:0x30 判断那条线程在哪一侧：
      在 Windows 代码里就在信号处理里交出 CONTEXT、等到恢复，改过的写回信号现场；在 Mac 这一侧（答系统调用）只记下参数在哪，
      系统调用回去以前停下（`suspend::before_return`），改过寄存器的走 `resume::request`。NtGetContextThread、NtSetContextThread 照
      ContextFlags 只拷要的几组，带了 CONTEXT_EXCEPTION_REQUEST 的答停在哪（停在系统调用里多带 0x10000000）。
      出题 `q_suspend.h` 13 道（两台、32 位 64 位一样），底座全对。
    - **等管道连接、断开再连**（ConnectNamedPipe、DisconnectNamedPipe）：以前答「不支持」，osu! 的单实例通信一直重试，20 秒堆了 2 万多条通知。
      实例记三样：等着的另一头、让不让人连、第几次连接。断开时新建一对套接字，`dup2` 原地换掉服务端的 fd（句柄不用变），
      号加 1，等着的以 C00000B0 收场；断开以后要再等连接才让人连；老客户端写的时候号对不上答 C00000B0（233），对面关了才是 232。
      出题 `q_listen.h` 13 道，底座全对。先写测试，故意弄坏五处都抓到（有一处让等的线程永远等，测试改成最多等 2 秒）。
    - **Realm（osu! 的数据库）fail-fast**：查清是 Wine 的 kernelbase `FlushViewOfFile` 调 NtFlushVirtualMemory 第 4 个参数给 0。
      出题问真 Windows：给 NULL 答 C0000005（`flush_null_io`），FlushViewOfFile 本身成功（`flush_kernel32`）。底座原来就对，错在 Wine：
      **Wine 补丁 0007**，照公开文档把第 4 个参数声明成 `IO_STATUS_BLOCK *`、FlushViewOfFile 传一个（连带 wow64、ntdll 的声明）。
    - **着色器编译**：d3dcompiler_47 导入 wined3d（vkd3d 在那里面），wined3d 导入 opengl32，opengl32 的 unix 那一半底座还装不上，
      DllMain 答 FALSE，一串都「DLL initialization failed」。**Wine 补丁 0006**：装不上也照样载入（真 Windows 的 opengl32 有没有驱动都载入），
      之后的 GL 调用才失败。
    - **键控事件**：Wine 的 RtlRunOnce（一次初始化）有人在等时用句柄 0 的键控事件睡、叫醒；底座没有，等的人马上回来又把自己挂进链里，
      读到乱地址崩了（MIDI 线程）。`base_nt::keyed`：等和放要碰头，同一个键、另一边、最早来的那个；到时间答 102。出题 `q_keyed.h` 16 道，
      真 Windows、Wine、底座三家一样。先写测试 5 个，故意弄坏四处都抓到。
    运行时副本 `rt-m7` = `rt-m6` + 补丁 0006 的 opengl32 + 0007 的 kernelbase（32、64 位，去掉调试信息后和原来一样大）。
    DXMT 现在是在 osu! 的文件夹里放 d3d11、dxgi、winemetal 三个指向 `$S/dxmt-k3` 的符号链接，只是测试；正式的办法（底座按运行时配置找 DXMT）还没做。
    联网都答 10050（底座还没有网络这一层），osu! 离线能用，不挡验收。
    挂起那部分故意弄坏四处，挂起上限 127 次没测试抓，补了一个。
    **插队修了 v5-22 带进来的一个丢数据的毛病**：整轮的「管道」连着两轮 19 / 20。6 个一起跑 `cmd /c "echo zz| sort"` 120 遍，
    v5-21 的底座错 0 遍、v5-22 的错 15 遍（v5-23 的 25 遍）：sort 什么都没输出、退出码 0。原因是交给子进程的句柄只带「系统记位置」，
    以前只算磁盘文件，同步打开的管道到了子进程打开方式成了 0，被当成异步的；sort 读得比 echo 写得早时，v5-22 的挂着读答 PENDING，
    kernelbase 等句柄马上等到，结果还没写好，当成读到末尾。改成按打开方式算，子进程照它设同步；底座自己的标准句柄也按同步打开。
    先写测试，故意弄坏两处都抓到；修好以后 120 遍错 0 遍。
  - **下一轮（v5-24，M6）第一条命令**（跑过）：
    `S=/private/tmp/claude-501/s/818295191470/scratchpad; cd $S/v20/osu/lib/app && KEAINIE_BASE_SHOW_ON=1 timeout 90 $S/base-target/x86_64-apple-darwin/release/keainie-base --ntdll-start $S/rt-m7/lib/wine/x86_64-windows/ntdll.dll "$S/v20/osu/lib/app/osu!.exe" 'C:\keainie-test\keainie-test-beat.osz'`
    （谱面用 `$S/tools-osu/make_map.py` 生成：120 BPM、40 秒、72 个圈，音频是脚本合成的；osu! 的 game.ini 已设 `ShowFirstRunSetup = False`。）
    离验收还差：放完一首、按键得分、出声（要在 Mac 上真听到 / 量到 CoreAudio 在出声）、帧率并排。下一步用 `KEAINIE_BASE_FAKE_INPUT`
    的脚本从主菜单进选歌、开始、照谱面的时间点移鼠标按键，看结算画面的分数；同时量出声。
  - **v5-24（M6）做完了**：osu! 在底座上打完了一首，72 个圈全是 GREAT、1,000,000 分、SS；打的时候游戏进程在往 Mac 的输出设备送声音。
    写了验收脚本 `tools/milestones/M6.sh`（四项：导入、声音、打完、得分）和它用的 `osu.py`（生成谱面、生成合成输入、和游戏时钟对时、
    读回放 .osr），在空的 C: 盘（`KEAINIE_HOME` 指到临时文件夹）上连跑三遍都过。一路学到的：
    - 主菜单：回车展开按钮，游客会弹出登录面板，它会吃掉按键（第一次试打进了用户名框）；点下面的空白收起来，再 P、P 进选歌。
      Esc 在这一层是退出（试过一次，osu! 关了）。鼠标点的位置不写死：谱面 512×384 放在窗口里 4:3 那块正中、往下挪 8 个单位，照窗口大小算。
    - 对时：合成输入以前只有 `wait`，从按回车算起，可游戏时钟晚两秒多才走，第一遍一个圈都没打中。改成看 osu! 的日志等
      `StartGameplayClock`（`osu.py sync` 建一个文件，合成输入 `until` 它），合成输入加了 `zero`、`at <毫秒>` 照绝对时间按，
      `until` 每 5 毫秒看一次（以前 100）：一长串 `wait` 每次多睡一点，40 秒下来会越积越多，打到一半对不上（准确率 22%、61% 处失败）。
    - 偏移扫了三档：0 是 72 个 GREAT，+80 是 72 个 MEH（一个没漏），-80 又是 72 个 GREAT。推出这边对时晚 60～80 毫秒，而且 72 下落在
      同一档判定里（抖动不到 20 毫秒）；验收默认提前 70 毫秒（`KEAINIE_M6_OFFSET`）。故意晚 400 毫秒，「得分」那项抓到了。
    - 得分不读截图：结算按 F2 存回放，`osu.py replay` 照 osu! wiki 的 osr 格式读各档判定数、分数、连击。
    - 声音照 M4 的办法：CoreAudio 按进程问（`audio-running.c`），打的时候隔 5、10、10 秒问三次。进程号要底座本身的（`$!`），
      `pgrep -f` 先找到的是外面的 timeout，答 0。
    - 截图只截 osu! 的窗口（`window-of` 加 `screencapture -l`），不截整个副屏：整屏截到过桌面，删了。
    - 撞上的还没做的调用（不挡）：NtUserChangeDisplaySettings、NtUserGetClipboardSequenceNumber、NtUserTrackMouseEvent；联网照旧 10050。
  - **下一轮（v5-25，M6）第一条命令**（跑过）：
    `S=/private/tmp/claude-501/s/818295191470/scratchpad; tools/milestones/M6.sh $S/base-target/x86_64-apple-darwin/release/keainie-base $S/rt-m7/lib/wine/x86_64-windows/ntdll.dll $S/v20/osu/lib/app $S/m6-shots`
    离验收还差：帧率和默认运行时、Mac 原生版并排。量法当场定：osu! 自己的帧率显示、每帧 CPU、交帧次数，三边要同一把尺；
    Mac 原生版从官方 GitHub 发布下，核对摘要，测完删。
  - **v5-25（M6）做完了，M6 验收过了**。三边并排（同一块副屏 60 Hz、窗口 800×600、不限帧、osu! 自己的帧率显示，主菜单放着音乐，
    第 20～30 秒用 `rusage.py` 数进程；默认运行时连它的 wineserver 一起算；各三遍）：

    | | 帧率（osu! 显示） | CPU（一个核算 1） | 功率 | 每秒指令 |
    |---|---|---|---|---|
    | Mac 原生版（同一版，arm64） | 61、57、61（跟着屏幕同步） | 0.51～0.61 | 0.13～0.15 瓦 | 0.95 十亿条 |
    | 默认运行时（k7，DXMT） | 338、615、306 | 0.85～0.93 | 1.03～1.24 瓦 | 4.0～4.2 十亿条 |
    | 底座改以前 | 67 | **7.6** | **7.0 瓦** | 9.0 十亿条 |
    | 底座改以后 | 47、71、96 | 0.70～0.80 | 0.45～0.71 瓦 | 2.1～2.3 十亿条 |

    默认运行时的窗口是 400×328 点（Wine 把 800×600 当成实际像素），只画别的两边四分之一的像素，帧率对它有利。
    - **找到并修了一个大的**：底座跑 osu! 主菜单要 7.6 个核。分账（`--features count` 的 `KEAINIE_BASE_PROFILE`）说 95% 在
      `libsystem_kernel`，按函数分是 58% `__psynch_mutexwait`、15% `__psynch_mutexdrop`、20% `kevent`，都从底座来；按调用数，
      NtSetTimer 每次 146 微秒、NtSetEvent 159、NtReleaseSemaphore 192。原因是等待只有一个全局的代数：每秒几千次设计时器、触发事件，
      每次把睡着的几十条线程全部叫醒，醒来的都抢 `CHANGES` 那把锁。改成睡着时挂上自己等的那几样（`wait_for_change_on`），
      事件、信号量、互斥体、计时器、完成端口变了只叫等它的（`changed_at`）；别的（线程结束、文件读完、消息队列）照旧全叫，不会漏。
      改后 NtSetTimer 7 微秒、NtSetEvent 10 微秒，抢锁从 73% 到 7%；CPU 少 10 倍、功率少 10～15 倍、指令少 4 倍。
      先写测试 3 个（只叫等它的、挂的是等的那几样、五种东西变了说的是自己），故意弄坏三处都抓到（第一版测试有两处抓不到：单元测试里
      没有底座给的「睡和叫醒」，走的是条件变量全叫；改成按线程记最近一次说的是谁、等的线程醒了再睡直到被看到）。
    - 插队：提交时 check.sh 撞上管道测试偶尔失败。断开管道用 `dup2` 换上的 fd 不带 `FD_CLOEXEC`（`dup2` 会清掉），
      同时跑的别的测试起了子进程，子进程拿着它，老客户端那头的对面没关，写不出错。程序里一样：断开以后起的子进程都会拿着。
      补上 `FD_CLOEXEC`；列文件夹的 `dup` 也改成 `F_DUPFD_CLOEXEC`。先写测试（断开后的 fd 带不带），没修时失败。
    - **还差的、下一件最贵的**：不限帧时底座只有 47～96 帧，默认运行时 300～600 帧（同一份 DXMT k3，都关了显示同步）。没有哪条线程
      占满，是在等：DXMT 交帧以后等一个事件（帧延迟），那个事件由 Metal 的完成回调经 winemetal 的 unix 那边设，底座这条路慢在哪还没查。
      这是探路第一轮的题目。
    - 目标清单：osu!lazer 底座 0 → **3 档**（能玩：打完一首、按键得分、出声，跑了 100 多秒不崩）；默认运行时 2 档不变（合成输入只接在底座上）。
    - Mac 原生版写了 `~/Library/Application Support/osu` 和 `~/Library/Logs/velopack.log`（跑以前都没有），量完删了；包留在草稿目录。
    - **M6 复盘**：① 对照目标没歪：.NET 这一大类在底座上能跑了，一路补的（挂起线程、IO 完成端口、键控事件、管道监听）都是通用的；
      ② 慢在两处：等待叫醒全叫（修了）、交帧被卡在 60～90 帧（没修）；验收脚本拿日志对时、读回放，比截图看分数稳；
      ③ 下一步：探路查交帧为什么卡（最多 3 轮），然后定 M7。
  - **v5-26（探路第一轮）：交帧没被卡住，是上一轮量错了**。上一轮说「不限帧底座 47～96 帧、默认运行时 300～600 帧」，这一轮查下来：
    - 先把问题和 osu! 分开：写了个最小的 D3D11 程序（800×600，每帧清屏、`Present(0, 0)`，DXMT k3）。窗口在 60 Hz 副屏上，底座正好每秒
      120 帧（翻转、老式两种交换都是），像被屏幕卡住；默认运行时第一次量出 555 帧，可那次窗口躲在别的窗口后面。被挡住的窗口不用等合成，
      画布马上回收，帧率就上去了。窗口放在主屏最前面再比：**底座 220～324 帧，默认运行时 97～214 帧**。
    - 量了 Metal 图层实际的属性（临时代码，没进 main）：显示同步关着、画布 800×600、3 块轮换，和 DXMT 设的一样；把父视图链都设成托管图层也不变。
      等待本身也不慢：`Sleep(1)`、等事件带 1 毫秒超时、两条线程互相叫醒，底座和默认运行时都在同一档（叫醒一趟底座 13 微秒、默认运行时 9 微秒）。
    - osu! 用新的量法重量（`$S/tools-osu/fair-run.sh`：第 15 秒提到最前面，第 22、26、29 秒各截一次读帧率，第 20～30 秒数进程），
      **同一块 60 Hz 副屏：底座 56、42、61 帧、0.56 个核；默认运行时 53、52、38 帧、0.46 个核**（只算游戏进程）。
      底座放到主屏（高刷新率）：245、147、196 帧。所以上一轮表里默认运行时的 306～615 帧不能用，多半也是窗口被挡着量的；
      上面 v5-25 的表照原样留着，以这一段为准。帧率在两边都是跟着屏幕走，不是底座慢。
    - 顺带：CPU 那一列读法要小心。`rusage.py` 的 `cpu_ms` 是 10 秒里用掉的 CPU 毫秒，4867 是 0.49 个核，不是 4.9 个。
    - **探路收尾**：一轮就弄清了，不再追交帧。量帧率以后要先确认窗口在最前面、没被挡，两边在同一块屏上（`fair-run.sh`）。
      M6 的复盘第 ② 条「交帧被卡在 60～90 帧（没修）」作废。
  - **v5-27（M7 第一轮）：自己写的外壳在底座上开出桌面、任务栏、开始菜单，从开始菜单启动了 SumatraPDF**。
    - **走哪条路**：不借 Wine 的 explorer。它起桌面靠 Wine 私有的 `CreateDesktopW(DF_WINE_VIRTUAL_DESKTOP)`、`DF_WINE_ROOT_DESKTOP`，真 Windows 没有，
      照第一性 2 底座不该答；默认运行时已经有它（`keainie env set --shell on`）。改成自己写外壳 `base/shell/keainie-shell.c`：只用文档里的
      Win32（桌面 `Progman` 铺满主屏放最底下、`SetShellWindow`；任务栏 `Shell_TrayWnd` 置顶，「开始」按钮和时钟；开始菜单列两个开始菜单文件夹里的
      `.lnk`，子文件夹做子菜单；点了先 `ShellExecuteExW`，打不开照公开的 [MS-SHLLINK] 自己读目标、`CreateProcessW`）。界面文字在资源里，中英两份。
      同一个 exe 真 Windows、默认运行时、底座都能跑，好对照。`tools/milestones/lnk.py` 照 [MS-SHLLINK] 写快捷方式（测试用）。
    - **底座补的**：`NtUserTrackPopupMenuEx`（文档「TrackPopupMenuEx」）。菜单循环改成一层层的弹出菜单（以前只有菜单栏下面一层）：
      光标停 400 毫秒弹子菜单、点有子菜单的项马上弹、右键开左键关、Esc 关最上面一层，关了子菜单再发一次上一层选中项的 WM_MENUSELECT；
      TPM_RETURNCMD 答命令、不然投 WM_COMMAND 答 1；TPM_NONOTIFY 不发进出、弹出收起的消息，WM_MENUSELECT、WM_ENTERIDLE 照发；回来时错误码清 0。
      开着菜单时鼠标全给菜单的主人（`Shown::grab`）：以前点到菜单外面没窗口的地方，消息没人收，菜单关不上。
      先问真 Windows：新题 `tools/nt-answers/w_popup.h`（20 道：摆在哪、点项、点外面、点变灰的、子菜单点和键盘和悬停、助记键、NONOTIFY、
      坏句柄、外壳窗口、工作区），2022、2025 的答案进了 `window/`。底座除了摆的宽度（真 Windows 两版就不一样：116、124，底座 70，字体量法不同）
      和外壳窗口、工作区（没做）都对上。题多了以后真 Windows 一遍窗口题超过 90 秒，看门狗放到 150 秒、CI 那一步放到 7 分钟。
    - **在底座上跑**：临时 C 盘（`KEAINIE_HOME`）的开始菜单放 7-Zip（子文件夹）、DOOM Retro、SumatraPDF 三个快捷方式，合成输入点「开始」、
      下下下回车：菜单画出来（三项 + 分隔线 + 退出），`ShellExecuteExW` 没成，自己读快捷方式 `CreateProcessW` 起了 SumatraPDF。
    - **还差**：验收脚本 `M7.sh`（从开始菜单把 M1～M5 都开一遍，子菜单里的也要）；`SetShellWindow`、`SPI_SETWORKAREA` 是整个系统一份，
      底座每个进程各管各的，要放进几个进程共用的表才对（真 Windows：有外壳时再登记答 0；工作区改了别的程序最大化跟着让），这一轮没做；
      `ShellExecuteExW` 打开 `.lnk` 在底座上为什么不成没查；外壳的菜单宽度照真 Windows 的量法。
    - **插队：影之刃零（Phantom Blade Zero，Steam 4115450，140 GB）在默认运行时上**：虚幻 5.7、只有 D3D12（要 Shader Model 6），有 Denuvo 一类的
      加壳（节名打乱），没有反作弊；只正常跑，不绕。一路卡了两处：
      ① 启动器说缺「Microsoft Visual C++ 2015-2022 运行库」：Steam 装了 14.52.37025 的原版，注册表也写了，可 Wine 的内置 msvcp140 是 14.42.34433，
      默认先用内置的，启动器按文件读版本（连读文件都被换成内置的）对不上注册表就报缺。真 Windows 上读到的就是装的那份。让这几个库先用原版
      （`WINEDLLOVERRIDES=msvcp140,msvcp140_1,msvcp140_2,vcruntime140,vcruntime140_1=n,b`，只加在这次开的 Steam 上，没改环境）就过了。
      这是一类问题（装了新版 VC 运行库的程序都会撞），归主线：装了比内置新的原版就用原版，或者按文件读版本时读真文件。
      ② 游戏本体起来了，报「SM6-DEVICE：这张卡建不了 DirectX 12 设备」。默认运行时的 d3d12 是 Wine 的 vkd3d 经 MoltenVK，建不出要 SM6 的设备。
      **3A 的大门是 D3D12 → Metal**：DXMT 只做 D3D10/11。路有三条：用户自己装的苹果 D3DMetal（CrossOver 走这条，要用户下 GPTK）、
      vkd3d-proton 经 MoltenVK 或 KosmicKrisp（缺的 Vulkan 功能多）、自己写 D3D12 → Metal（像 DXMT 那样，最大）。下一步先探路比这三条。
  - **v5-28（M7 第二轮）：M7 验收过了**。验收脚本 `tools/milestones/M7.sh`：临时 C 盘的开始菜单里用 `lnk.py` 现写 5 个快捷方式（7-Zip 放子文件夹），
    底座开外壳，合成输入点「开始」、按方向键选、回车，一个个开：**7-Zip 文件管理器（子菜单里）、DOOM Retro、Everything、Notepad++、SumatraPDF
    五个都开出了自己的窗口**（标题 `7-Zip`、`MAP01: … · DOOM Retro`、`Everything`、`new 1 - Notepad++`、`SumatraPDF`），连跑三遍都过；
    故意少开 SumatraPDF，抓到、退出 1。底座这一轮一行没改：上一轮补的弹出菜单、外壳退回自己读快捷方式就够了。
    外壳、每个程序的窗口都截了图（`screencapture -l`，只截程序窗口）。Notepad++、Everything 从官网重新下（sha256 和官方公布的对上），只放在草稿目录（下一轮第一条命令要用），没装进任何环境。
    - 门槛改了一处：里程碑表写「启动 M1～M5」，M1 是命令行（7-Zip 命令行、Python），从开始菜单开要先有控制台窗口（真 Windows 是 conhost 开的），
      底座的控制台现在只接 Mac 的终端，这一轮不做；M7 按图形的 M2～M5 验收，控制台窗口记进后面的线索。
    - 看到没修的：Notepad++ 的标签栏和状态栏那两条是黑的（M5 时就这样，不挡用）；外壳的工作区、外壳窗口登记还是每个进程各一份。
    - **M7 复盘**：① 对照目标没歪：「有界面的 Windows 系统」第一版出来了，外壳是我们自己写的、只用文档接口，同一个 exe 真 Windows 上也能跑；
      ② 快在没借 Wine 的 explorer：省掉了 Wine 私有的桌面那一套，底座只补了一个通用的 TrackPopupMenuEx；
      ③ 下一步：用户定了自己写 D3D12 → Metal（M7b），影之刃零当主力测试对象，按探路起步。
  - **v5-29（M7b 第一轮，探路）：先量清楚现在 D3D12 差在哪**。写了最小的 D3D12 程序 `tools/d3d12-probe`（问能建到哪一级、各项功能，
    再清一张渲染目标、拷到回读缓冲读一个像素；每样一行 `D3D12/<名字>`），在现有的几条路上各跑一遍：

    | | 建设备 | 功能级别 | 着色器模型 | 资源绑定 | 清屏回读 |
    |---|---|---|---|---|---|
    | 默认运行时，图形 auto（DXMT 的 dxgi + Wine 的 d3d12） | **建不出**（四级都答 E_NOINTERFACE） | — | — | — | — |
    | 默认运行时，图形 wined3d（vkd3d 经 MoltenVK） | 只到 11_0（12_0 起答 E_INVALIDARG） | 11_0 | 6.0 | 1 档 | 对（64,128,191,255） |
    | DXMT 上游试验性的 D3D12（我们 CI 编的测试版 `DXMT_FEATURES=d3d12`，`KEAINIE_DXMT=` 换上） | 四级都答能建 | 自报最高 11_1 | 6.0（问 6.5 以上答 E_INVALIDARG）；没有波前运算 | 2 档 | 对 |
    | 真 Windows（CI 的 WARP 软件适配器；答案在 `tools/d3d12-probe/answers/`） | 11_0、12_0、12_1 能建，12_2 答 DXGI_ERROR_UNSUPPORTED | 12_1 | 2025 上 6.7，2022 上 6.2 | 3 档 | 对 |
    | **我们自己写的（`base/d3d12`，v5-30 起，底座上）** | 11_0 能建，12_0 起答 DXGI_ERROR_UNSUPPORTED（如实报） | 11_0 | 5.1（着色器还没做） | 1 档 | 对 |

    影之刃零（虚幻 5.7）报 SM6-DEVICE 就是这张表：**现在没有一条开源的路建得出 12_0、着色器模型 6.6 的设备**，默认的图形设置下连设备都没有
    （这是主线的一类问题：图形 auto 时所有 D3D12 程序都起不来，要记进主线的活）。
    - **翻到的旧账**（上一份总结漏了）：ADR 0148、0170、0182 在 12 月 13 日编过 DXMT 的 D3D12 测试版（`DXMT_FEATURES=d3d12`）：bgfx 一个场景比 vkd3d 快约 2.45 倍，
      56 个示例跑通 54 个，有 37 处没写完就 `abort()`；它自报的级别不够虚幻 5 用。它是线索和要超过的基线，不是我们要交的东西。
    - **量了一个架构的数**：同一份 Metal 编码程序（每帧 2 万次绘制，每次换两个缓冲偏移），原生 ARM 每次绘制 55～57 纳秒，经 Rosetta 84～87 纳秒，慢 1.5 倍。
      所以我们的 D3D12 可以试把 Metal 那一半（编码、着色器翻译和编译）放进原生 ARM 的进程，游戏线程只往共享内存里写命令流：
      D3D12 的命令列表本来就是先录后交的。DXMT 是在同一个进程里经 Rosetta 编码。成不成要再量跨进程交接的开销。
    - **M7b 的起步计划**（一关一关，每关先在真 Windows 上拿答案；着色器在 CI 的 Windows 上用系统自带的 dxc 编好存进仓库）：
      ① 自己的 `dxgi.dll`、`d3d12.dll`（PE 那一半）加 unix 那一半，在底座上把 `d3d12-probe` 每一行答对：建设备、如实报功能、命令队列、围栏、清屏、回读；
      ② 交换链、DXIL 着色器画出一个三角形（照 `triangle.c` 那样读两个像素）；
      ③ 自己的 DXIL → Metal 着色语言翻译（依据：LLVM 位码格式的公开文档、DXIL 的公开说明文档；不看微软的源码）；
      ④ 根签名、描述符堆（Metal 的参数缓冲）、管线状态，把 12_0 要的功能一项项如实做出来；
      ⑤ 拿 bgfx 的 56 个示例当回归（`tools/bgfx-bench/examples.sh`），帧率和 DXMT 测试版、vkd3d 并排；
      ⑥ 影之刃零进主菜单。
      照「单体安装、全开源、能重写的自己重写」对一遍：交给用户的 `dxgi.dll`、`d3d12.dll` 和着色器翻译都是我们仓库里自己写的，
      不带苹果的 D3DMetal、Metal 着色器转换器，也不带微软的运行库；DXMT 的 D3D12、vkd3d 只当线索和要超过的基线；
      dxc 只在 CI 的 Windows 上用来编测试用的着色器，不进发布。D3D12 站住以后，同一套 Metal 那一半拿来挑战现在借的 DXMT（D3D11）。
    - 顺手修了 main 上红了两轮的 `answers`：v5-23 加的题（挂起线程那组）存进仓库时的位置和程序打的次序不一样，内容一字没差；
      照 CI 打的次序重排了 `windows/`、`windows32/` 四个文件（内容集合核对过一样）。
  - **v5-30（M7b 第二轮）：第 ① 关过了，我们自己写的 dxgi.dll、d3d12.dll 在底座上经自己的 Metal 那一半清屏、上传、回读，像素和真 Windows 一样**。
    - **真 Windows 的答案回来了**（CI 的软件适配器 WARP，`tools/d3d12-probe/answers/`）：WARP 能建到 12_1（12_2 答 887A0004，DXGI_ERROR_UNSUPPORTED）、
      着色器模型 2025 上 6.7、2022 上 6.2、资源绑定 3 档。两版除了功能那些行一字不差。顺带学到两条：
      问的着色器模型比运行库认得的新，**不报错、改小了答成功**（2022 只认到 6.2，问 6.7 答 6.2；文档写的是 E_INVALIDARG，以实测为准）；
      运行库不认的功能项答 E_INVALIDARG（2022 的 OPTIONS11、12）。
    - **`base/d3d12/`**（ADR 0314）：Windows 那一半 `pe/dxgi.cpp`、`pe/d3d12.cpp`（C++）；Mac 那一半 `unix/gpu.mm`（Objective-C++，只用 Metal 的公开接口；v5-33 起从 `gpu.m` 改名，好直接调 C++ 的着色器翻译）；
      中间的约定 `kgpu.h`：画图的命令先录成一串，`ExecuteCommandLists` 时整串过桥一次。没做到的 COM 方法由 `stubs.py` 现生成桩
      （答 E_NOTIMPL、头一次说一行）。功能如实报：现在 11_0、着色器模型 5.1、绑定 1 档，12_0 起答 DXGI_ERROR_UNSUPPORTED。
      做了的：工厂、显卡（名字和建议内存从 Metal 问）、建设备、`CheckFeatureSupport` 18 项、命令队列、分配器、命令列表、围栏（事件）、
      `CreateCommittedResource`（缓冲、二维纹理 9 种格式）、`GetCopyableFootprints`、描述符堆、渲染目标视图、`ClearRenderTargetView`、
      `CopyTextureRegion`（缓冲和纹理之间整层拷，带 mip）、`Map`。
    - **测试**：`tools/d3d12-probe/ours.sh` 现编两半和探针，在底座上跑，和真 Windows 的答案比每台机器都该一样的行，进了整轮检查（`自己的 D3D12`）。
      故意弄坏：清屏不带颜色、围栏不推、行距不对齐都抓到；「拷的时候错一行」第一版抓不到（整张图一个颜色），
      所以探针加了「上传一张每个像素都不一样的图（100×30、两级 mip）再回读」，vkd3d、DXMT 试验版、真 Windows、我们四边一样。
    - **还差**（M7b 后面五关）：交换链和画三角形（要 DXIL 着色器翻译）、根签名和描述符堆、管线状态、12_0 要的功能、bgfx 回归、影之刃零。
      围栏现在在 `Signal` 里等画完（慢但不错）；别的进程、默认运行时上还没试（Wine 要 dll 带「内置」记号才给装 unix 库）。
  - **v5-31（M7b 第三轮）：台阶 A 过了——影之刃零装上我们自己的 dxgi.dll、d3d12.dll，建了设备、读了我们如实报的功能，自己列出要什么**。
    - **游戏弹的单子**（错误码 SM6-IGPU,HW）：功能级别 12_0（我们报 11_0）、资源绑定 2 档（报 1 档）、着色器模型 6.6（报 5.1）、64 位原子运算、波前运算；
      另一条「只找到集成显卡」（我们照实在 ARCHITECTURE 里答 UMA）。这就是到台阶 B 要做的整张单子。
    - **它按先后问了我们什么**（`KEAINIE_D3D12_TRACE=<文件>` 记的）：`D3D12CreateDevice`（最低 11_0，要建）→ `CheckFeatureSupport` 的
      FEATURE_LEVELS（问了三次）、SHADER_MODEL、D3D12_OPTIONS、OPTIONS1、OPTIONS9、ARCHITECTURE；dxgi 那边要了 `EnumOutputs`、`CheckInterfaceSupport`（还没做）。
    - **一路撞上的两处，都是一类问题**：① 第一次游戏弹 SM6-PROBE「检查显卡时驱动出错」：它**延迟装载** d3d12.dll、**按序号**要 #101、#102，
      我们只导出名字，装载时抛 c06d007f（找不到函数），被游戏接住。Wine 的导出表（线索）说 101 是 `D3D12CreateDevice`、102 是 `D3D12GetDebugInterface`；
      探针加一道序号题问真 Windows，答的一样（`100=没名字 101=D3D12CreateDevice 102=D3D12GetDebugInterface`），照这个定了序号；
      顺手占住别的有文档的导出名（`D3D12SerializeRootSignature` 这几个，答 E_NOTIMPL）。读游戏要什么只读了 exe 的导入表，没反汇编。
      ② 游戏经 Steam 起，标准错误没人接，记录改成可以写进文件。
    - **看到的**：用我们的 dxgi 时，DXMT 的 d3d11 问显卡对象要它自己的私有接口（`IMTLDXGIAdapter`），认不出就不干（「Not a DXMT adapter」），
      所以给 D3D11 游戏时 dxgi 还得用 DXMT 的；D3D12 游戏两种 dxgi 都行（我们的 `D3D12CreateDevice` 不看传进来的显卡）。游戏自己的日志是加密的（文件头 PBZLOGE1），不解。
    - **怎么开**（可重复）：`base/d3d12/build.sh` 编出来的两个 dll 现在带 Wine 的「内置」记号；和 DXMT k3 的三个文件拼一个文件夹，`KEAINIE_DXMT=` 指过去，
      带上 VC 运行库的覆盖重开 Steam 环境的 Steam，`-applaunch 4115450` 起游戏。
  - **v5-32（M7b 第四轮）：DXIL → Metal 着色语言的翻译第一版，三角形的两个着色器翻出来、Metal 直接画，像素和真 Windows 一字不差**。
    - **标准先有了**：探针加「用 DXIL 着色器画三角形」（空根签名、输入布局两项、管线状态，64×64 清黑，三个顶点红绿蓝，数盖到的像素、读 8 个点）。
      真 Windows（WARP）答 盖住 512 个像素、8 个点的颜色；vkd3d 答的一模一样。存进 `answers/windows-2025.tsv`（2022 的等 main 上的 answers 跑）。
    - **翻译 `base/d3d12/dxil/`**（C++，只照 LLVM 位码格式的公开文档和 DXIL 的公开说明）：三层——位流（变长整数、块、缩写、BLOCKINFO）、
      模块（类型表、全局值和函数、常量、元数据、函数体，值按 LLVM 的编号规则排：全局 → 模块常量 → 参数 → 函数常量 → 指令结果，相对编号、往前引用带类型）、
      写 Metal（入口签名从 `dx.entryPoints` 的元数据读：语义名、编号、分量类型、系统值、插值；`dx.op` 的 LoadInput、StoreOutput；四则运算、类型转换）。
      不会的东西记进 `missing`，不出错误的代码。坑一个：整数 0 在位码里存成「空」常量，不是整数记录。
    - **放在 Mac 那一半**（ADR 0314 补一条）：Mac 上直接编、直接测，不经 Wine；以后 Mac 那一半搬进原生进程，翻译跟着原生。
    - **测试** `base/d3d12/dxil/test_triangle.mm`：拿仓库里的两段 DXIL 翻、用 Metal 编、画同一个三角形，打出和探针一样的两行，和真 Windows 的答案逐字比，
      进了 `check-base.sh`（没 Metal 设备退出 77 当跳过）。故意弄坏四处都抓到：写输出分量倒过来、插值变成不插值、浮点常量读错、相对编号差一。
    - **底座上我们的 d3d12：24 / 28**，差的 4 行就是画三角形（`D3D12SerializeRootSignature` 还答 E_NOTIMPL）。
  - **v5-33（M7b 第五轮）：我们自己的 d3d12 在底座上画出三角形，`ours.sh` 33 / 33**（上一轮 24 / 28，这一轮探针多了 5 行根签名题）。
    - **根签名先问真 Windows**：探针加三种根签名（空的、带描述符表常量根描述符静态采样器的 1.0、同样内容的 1.1）序列化出来的确切字节，
      再问改坏以后认不认。答：校验码改一个字节、内容改一个字节 CreateRootSignature 都照样认，只有长度比容器自己说的短答 E_INVALIDARG。
      摆法照字节读出来写进 `pe/d3d12.cpp` 的注释（24 字节头、每参数 12 字节、内容按参数次序、表格后面紧跟范围、最后静态采样器原样 52 字节）。
    - **DXBC 校验码**（`pe/dxbc.h`）：MD5 的压缩函数，补位写法不同；拿 dxc 编的两段 DXIL 和真 Windows 的三个根签名对过，逐字节一样。
    - **管线状态**：`CreateGraphicsPipelineState` 把 DXIL 原样过桥，Mac 那一半翻成 Metal 着色语言、编、建管线；输入布局按语义名和编号对到顶点着色器的输入签名，
      步长用 Metal 的动态步长（D3D12 画的时候才给步长）。深度模板、混合、几何着色器这些还没做的如实答 E_NOTIMPL 并说一行。
    - **画图命令**：`SetPipelineState`、`IASetPrimitiveTopology`、`IASetVertexBuffers`（GPU 虚拟地址就用 MTLBuffer 的 gpuAddress，Mac 那一半认回缓冲）、
      `RSSetViewports`、`RSSetScissorRects`、`OMSetRenderTargets`、`DrawInstanced`，照旧录成一串、交的时候过一次桥；Mac 那一半记着状态，换编码器时再设一遍。
    - **故意弄坏五处都抓到**：校验码补位少个 1（30 / 33）、范围的表内偏移不写、顶点属性偏移当 0、视口高度减半、属性号对反（都是 31 / 33）。
    - 撞上一个：dxgi.so、d3d12.so 同一份代码进同一个进程，Objective-C 类名重复，系统警告会认错类；build.sh 按 dll 给类改名。
  - **v5-34（M7b 第六轮）：着色器能读资源了——根常量、描述符表、纹理加采样器、计算着色器写缓冲，`ours.sh` 38 / 38**（探针多了方块、计算两题共 5 行）。
    - **标准先有**：探针加两题，着色器在真 Windows 上用 dxc 编（`tools/d3d12-probe/shaders/quad.hlsl`、`compute.hlsl`，`dxil_header.py` 生成字节数组头文件）。
      方块：根签名写在着色器里（根常量 4 个、描述符表、静态采样器），顶点着色器按顶点号摆位置，像素着色器 `纹理采样 × 根常量`；
      表从堆的第 2 格起，表里纹理前面还有一个着色器不用的 CBV 范围（这样表的起点、范围在表里的偏移都要算对）。
      计算：根常量 2 个、根 UAV，一组 64 个线程、两组，写 `(线程号 × 3 + 7) ^ ((组号 << 16) | 组内序号)`，再拷回来读。
      真 Windows（WARP）、vkd3d 两边答的一样：方块盖 2304 个像素、8 个点的颜色；计算 [64] = 65735、总和 4219264。
    - **翻译**（`base/d3d12/dxil`）：读 `dx.resources` 的四张表（SRV、UAV、CBV、采样器：空间、起始寄存器、形状、元素类型、结构缓冲一项多大）和入口属性里的线程组大小；
      Metal 里缓冲、纹理、采样器各自从 0 编号（缓冲的 16 号起留给顶点缓冲）。加了 dx.op：CreateHandle、CBufferLoadLegacy、Sample、SampleLevel、TextureLoad、
      BufferLoad、BufferStore、ThreadId、GroupId、ThreadIdInGroup、FlattenedThreadIdInGroup；顶点号、实例号（D3D 的实例号不含起始实例，Metal 的含，要减掉）；
      普通指令加比较（浮点有序 / 无序、整数有符号 / 无符号）、选择、取结构成员。计算着色器出 `kernel`。还不会的（资源数组、类型缓冲、读资源的状态位）照旧记进 missing。
    - **Mac 上直接测** `base/d3d12/dxil/test_shaders.mm`（原 test_triangle）：三题都翻、用 Metal 编、照翻译给的号摆资源，5 行和真 Windows 逐字比，进了 `check-base.sh`。
    - **d3d12 两半**：描述符堆的一格就是 `kgpu.h` 的 `kgpu_descriptor`（32 字节，和真 Windows 答的增量一样），CPU、GPU 句柄都是这一格的地址，Mac 那一半照地址直接读；
      `CreateShaderResourceView`、`CreateUnorderedAccessView`、`CreateConstantBufferView`、`CreateSampler`（同样设置只建一个）、`CopyDescriptors(Simple)`；
      根签名把 RTS0 段交给 Mac 那一半读、建静态采样器；命令加设根签名、根常量、根描述符、描述符表（图形、计算各一套）、`Dispatch`、`CopyBufferRegion`；
      `CreateComputePipelineState`。画、算之前 Mac 那一半按着色器要的（类、空间、寄存器）在根签名里找来处绑上（根常量用 setBytes，补满 16 字节一行）。
    - **故意弄坏五处**：根常量错一个数（36 / 38）、线程组大小当 32（37）、结构缓冲一项字节数当 8（37）、常量缓冲读错一行（36）都抓到；
      「描述符表不算范围的起点」第一版抓不到（表里只有一个范围，起点就是 0），所以给方块的表里在纹理前面加了一个范围，重问真 Windows（答案一字不变），之后抓到（36 / 38）。
    - 撞上一个：生成头文件的 Python 在 Windows 上标准输出按系统代码页编，写不了中文注释；脚本里固定成 UTF-8。
    - **五轮复盘**（v5-29～v5-33：先量差距、台阶 A、DXIL 翻译、三角形、根签名）：① 对照目标没歪：自己写的 D3D12 → Metal 从零到在底座上画出三角形、
      影之刃零开口说了它要什么，每一步都先问真 Windows、和它逐行比；② 慢在每加一题都要等真 Windows 五分钟，和第一版测试抓不到的弄坏（拷错一行、表的起点）——
      所以出题时就要想「哪种错这题看不出来」，一题里放两个不一样的东西；③ 下一步：影之刃零要 12_0 和资源绑定 2 档，现在根参数、描述符、计算都有了，
      差的是如实报上去前还要补的那几样（见下一轮），然后重跑游戏看台阶 B。
  - **v5-35（M7b 第七轮）：影之刃零过了设备检查，往下走了两步（建堆过了，现在停在 `CreateCommandSignature`）；堆、放置资源、深度模板做了，`ours.sh` 49 / 49**。
    - **先让游戏开口**：加探路开关 `KEAINIE_D3D12_EXPLORE=1`（v5-74 已删：一样样量过，照实多报两样就够；当时默认关，不认程序名，开着时头一次用到说一行）：功能往高了报（12_1、着色器模型 6.6、绑定 3 档、
      波前运算、64 位原子、当成独立显卡），让卡在设备检查的程序接着走，一次说出后面还要什么。照实报的那一套不变；根签名如实报到 1.1（序列化、读、建都做了）。
      第一次开着跑，游戏弹「Missing full support for Direct3D 12」：它要了 `ID3D12Device1`、`ID3D12Device2` 和 `IDXGIFactory7`，我们不认。
      接口有到第几版跟着运行库走、和显卡会什么没关系，所以设备认到 `ID3D12Device10`、命令列表到 7、资源到 2、围栏到 1、工厂到 7（新版本里没做的方法照旧是桩）。
      第二次：过了设备检查，问了 60 多种格式（第 3 项，FORMAT_SUPPORT），停在 `CreateHeap`（答 E_NOTIMPL）；第三次（做了堆以后）停在 `CreateCommandSignature`。
    - **标准先有**：探针加两题问真 Windows。堆：建上传、回读、纹理三种堆；堆自己说多大多齐；资源要占多大（`GetResourceAllocationInfo`）；
      放歪了（偏移不齐、放到堆外、纹理放进只许缓冲的堆）答什么；放对了缓冲能 Map、纹理拷进拷出；放在同一处的共用内存、放在别处的不共用。
      深度：两个三角形四遍（清成 1 用「小于」、清成 0.5 用「小于」、清成 0.5 用「大于」不写深度、清成 0.25 用「小于」且三角形正好在 0.25）。
      真 Windows 和 vkd3d 有两处不一样，以真 Windows 为准：偏移不齐真 Windows 答 E_INVALIDARG（vkd3d 答成功）；256×256 的纹理真 Windows 占 262144 字节（vkd3d 答 327680）。
    - **实现**：堆是 Metal 的放置堆（`MTLHeapTypePlacement`），资源按偏移放进去，放在同一处的真共用内存（ADR 0314 补一条）。
      资源占多大：缓冲凑到 64K；纹理问 Metal（`heapTextureSizeAndAlign`）再凑到 64K。苹果芯片给纹理多留无损压缩的地方，256×256 答 327680；
      这个数各家显卡本来就不一样，答小了程序会把下一个资源叠上来，所以 `ours.sh` 这一行改成查「不比真 Windows 小、按 64K 对齐」。
      深度模板：深度格式和建深度纹理常用的无类型格式（D24S8 在苹果芯片上用 32 位浮点深度加 8 位模板）、`CreateDepthStencilView`、`ClearDepthStencilView`、
      `OMSetRenderTargets` 带深度、`OMSetStencilRef`，管线照 `D3D12_DEPTH_STENCIL_DESC` 建 Metal 的深度模板状态，加深度偏移。
    - **故意弄坏七处都抓到**：偏移不查对齐、清深度的值不用、纹理占用答小了、放进堆的缓冲都放在 0、「小于」当成「小于等于」。
      后两处第一版抓不到（一个堆只放一个缓冲；没有深度正好相等的情况），补了「共用内存」「深度相等」两小题重问真 Windows 才抓到。
  - **v5-36（M7b 第八轮）：影之刃零又往前走了三步（命令签名、显存预算、时钟校准都过了），现在停在建一张 `R8G8B8A8_TYPELESS` 的渲染目标；`ours.sh` 60 / 60**。
    - **标准先有**：探针加四题问真 Windows。带索引的绘制（16 位、32 位索引，起始索引、基准顶点）；命令签名认什么（步长比参数短、不是 4 的倍数、改根常量却不给根签名、
      一条里两个画或算，都答 E_INVALIDARG）；间接绘制、间接带索引绘制（不带计数、计数 1、计数 0、计数 9 但最多 2）；间接计算（同样四种）。
      vkd3d 在 Mac 上带计数缓冲的几种一个都不画，以真 Windows 为准：计数小于最多几条时只画计数那么多条，大于时画到最多那么多条。
    - **实现**：`IASetIndexBuffer`、`DrawIndexedInstanced`；命令签名先做一条参数只有一个画、带索引画或算的（参数的摆法 D3D12 和 Metal 一样，照步长一条条交给 Metal 的间接画、间接算）；
      别的参数种类答 E_NOTIMPL 并说一行。带计数缓冲时先用一小段计算着色器把前 min(计数, 最多) 条照抄进挨着摆的临时缓冲、后面的清零（画 0 个、算 0 组 Metal 什么都不做），
      全在 GPU 上，不用等回 CPU 读计数。
    - **游戏往下走**：做了命令签名后停在 `IDXGIAdapter3::QueryVideoMemoryInfo`，做了以后停在 `ID3D12CommandQueue::GetClockCalibration`，做了以后停在建资源。
      显存预算和时钟各加一题问真 Windows：建设备以前 `SetVideoMemoryReservation` 连 1MB 都答 E_INVALIDARG，建了才认；节点号不是 0、组号不认答 E_INVALIDARG；
      真 Windows 的 GPU 时间戳就用 QPC 的刻度（频率一样、校准时两个数一样步长）——和我们的做法一样，以后做时间戳查询时 Metal 的 GPU 时间换算到这把尺上。
      苹果芯片上显存就是内存：预算答系统建议的量，用了多少问 Metal 这个进程现在占了多少，「非本地」全 0。dxgi 和 d3d12 两个 dll 不共用内存，「建过设备」用一个带进程号的有名事件记。
    - 撞上一个：问显存预算时给结果指针 NULL，真 Windows 不查这个参数、探针直接崩了；以后不问空指针那种题（真 Windows 不查的我们查了也没人知道）。
    - **故意弄坏八处都抓到**：起始索引不算、基准顶点当 0、计数缓冲不看、每条都读第一条参数、命令签名步长不查、预留不看建没建过设备、节点号不查、校准的 CPU 时间不对。
  - **v5-37（M7b 第九轮）：格式和纹理形状整类做了，影之刃零建过了资源，现在停在 `CreateQueryHeap`；`ours.sh` 75 / 75**。
    - **标准先有**：探针加三题问真 Windows（WARP 和 vkd3d 答的一字不差）。拷贝摆法：块压缩（BC1、BC7、比一块还小的 BC4 mip）、半浮点、R11G11B10、R8、128 位、无类型、
      三维（两级 mip）、数组（三层两级）、一维数组、从中间一个子资源起问；无类型纹理用 UNORM、UNORM_SRGB 两种渲染目标视图清屏读回字节（含 BGRA 和半浮点）；
      块压缩、三维、数组、一维、半浮点填进去再读回来，块压缩从一张拷一块到另一张，三维只读一片，数组整个 `CopyResource`。
    - **实现**：一张两半共用的格式表 `base/d3d12/formats.h`（92 种：DXGI 的数、一块几字节、块宽、Metal 的格式、哪一类），两半各用宏展开，不再各写一张。
      拷贝摆法照表算（块压缩宽高凑成 4 的倍数、行数按块行，三维一级 mip 好几片，第一个子资源就在给的基准上、后面的起点对齐 512）；`MipLevels` 给 0 是一直到 1x1。
      纹理建法：一维、一维数组、二维、二维数组、三维；无类型的建成同样大小的 Metal 格式、允许换格式的视图。视图格式和资源不一样时问 Mac 那一半要换格式的视图，
      视图挂在纹理身上（`objc_setAssociatedObject`），纹理没了视图跟着没，格子里直接记视图，所以清屏、渲染目标、着色器读都不用改。
      `CopyTextureRegion` 三种方向都做了（盒子、目标起点、子资源分 mip 和层、块压缩的坐标按块折成字节，Mac 那一半夹到 mip 的边上），加 `CopyResource`。
      格式支持按表里的类答（以前只要认识就答能当渲染目标，块压缩也算）。
    - **探路开关改了一处**：以前往高了报的还有按块分配资源、保守光栅化、ROV、逻辑运算。这些程序是「有就用」，报了它就挑我们没做的路走
      （这一轮游戏因此走到 `CreateReservedResource`），现在探路时只往高了报设备检查会拦的。
    - **故意弄坏九处，八处抓到**：块压缩宽不凑整、子资源起点对齐 256、三维片数不报、视图不换格式、纹理那边的片不算、子资源不分层、纹理拷纹理不看盒子起点、
      `CopyResource` 只拷 mip 0。没抓到的一处：无类型纹理不加「允许换格式的视图」——苹果芯片上 sRGB 和非 sRGB 互换不要这个标志，探针问的正好是这种；照文档留着。
    - **游戏往下走**：建过了 `R8G8B8A8_TYPELESS` 的渲染目标和后面一串资源，先停在 `CreateReservedResource`（改了探路开关就不走了），再停在 `CreateQueryHeap`。
      路上还说了「二维纹理以外的着色器资源视图」没做。
  - **v5-38（M7b 第十轮）：影之刃零过了查询堆和驻留管理器，游戏窗口开出来了，现在停在着色器翻译（计算管线建不成）；`ours.sh` 85 / 85**。
    - **标准先有**：探针加十行问真 Windows。查询堆：四种建法（个数 0 答 E_INVALIDARG，vkd3d 答 0）、遮挡数像素（方块 484）、二值遮挡、什么都不画、同一个堆重用、
      一个查询跨两次 `OMSetRenderTargets`（715 = 484 + 231）、时间戳往前走、8192 个时间戳的大堆跨 4096 那条缝解析；围栏在 CPU 上等（事件给 NULL 一直等到值、
      挂 100 个事件只亮到了值的那些）；私有数据（太小答 `DXGI_ERROR_MORE_DATA` 并给出要多大、没有答 `DXGI_ERROR_NOT_FOUND`、`SetName` 存在调试名的 GUID 下连结尾 0 共 8 字节、
      接口读一次 AddRef 一次、对象没了跟着 Release）；`GetAdapterLuid` 和 `EnumAdapterByLuid`；队列在 GPU 上等围栏（调用马上回来，后面的拷贝和推围栏等到值才做、
      跨队列推、已经到了的、两个等叠着）。
    - **实现**：查询堆（遮挡用 Metal 的可见性结果缓冲，一个查询跨好几个渲染过程时用累加模式接着数——这个开关 macOS 26 才有；二值折成 0、1；解析抄完清 0）。
      时间戳用 Metal 的计数器采样，苹果芯片上是纳秒、和 CPU 同一把尺，频率改报 10 亿；采样挂在派一个线程的小计算过程末尾（空过程采不到）；
      一个采样缓冲 8192 个建不成，从 4096 个一块起建不成就减半。在 GPU 上解析（拷贝过程的 `resolveCounters`）300 次错 10～20 次、读到上一回的数，
      同一个命令缓冲怎么排、放进下一个命令缓冲、用事件等都一样，只有命令缓冲跑完以后在 CPU 上解析一直对：程序给的缓冲 CPU 能写就这样做，写不了才退回 GPU 上解析。
      管线统计建得出来、解析全 0、说一行。围栏：事件给 NULL 真的等，挂的事件不设上限（以前满 64 个、或者给 NULL 都不吭声答 E_NOTIMPL）。
      私有数据一份代码两个 dll 共用（`common.h`），d3d12 每个对象、dxgi 的显卡和工厂都有。显卡 LUID 两个 dll 答同一个数。
    - **队列有了自己的线程（性能改动）**：前面没排着活时交命令照旧在调用的线程上直接交；等不到的围栏连同后面的活排进队列，队列的线程按顺序做；
      推围栏只记下「这条队列最后交的是第几号」，交给专门推围栏的线程等那一号做完再推（Mac 那一半交的时候发号码，编号和提交在一把锁里，做完的号码只连续往前走）。
      程序的线程上 200 次「交 + 推」：**改前 53 毫秒（三次 54.7、53.1、51.3），改后 9～11 毫秒（三次 9.2、11.1、9.8）**，以前 `Signal` 在程序的线程上等 GPU 闲。
    - 建资源、建堆、建查询堆失败各说一行；管线没建成的原因以前中文成了乱码：NSString 的 `%s` 按系统默认编码读，不按 UTF-8，改用 `%@` 加 `@(...)`。
    - **故意弄坏十四处，十三处抓到**：二值不折、解析完不清 0、渲染过程不累加、新过程不接着数、时间戳采样位置错、个数 0 不查、解析不看偏移、CPU 解析分块写错位置、
      采样位置不按块算、`Wait` 不等、前面有排着的也直接交、推围栏不等 GPU、号码不跟着更新。没抓到的一处：做完的号码不连续也往前跳——同一条 Metal 队列上的命令缓冲
      本来就按顺序做完，碰不上，照文档没保证的留着防守。
    - **流程改一处**：碰 GPU 同步、时序的改动，比对连跑 8 遍再算过（这一轮时间戳偶尔往回走，跑一遍看不见，跑 8 遍错 3 遍）。
    - **游戏往下走**：先停在 `CreateQueryHeap`；做了以后报「显存不够」（8192 个时间戳的堆建不成），分块以后游戏窗口（1280x720，还是白的）开出来，
      再停在驻留管理器的 `ExecuteCommandLists`（80004001）：先是 `GetAdapterLuid`、`EnumAdapterByLuid` 两个桩，做了以后是 `ID3D12CommandQueue::Wait`。
      做完这些，游戏过了驻留管理器，开始建管线：十几个计算管线翻译不了——「CALL 的参数不够」11 个；「翻译还不会」的有着色器模型 6.6 的动态资源
      （dx.op 216、217，资源句柄不是直接从 `CreateHandle` 来）、不止一个基本块（分支、循环）、`EXTRACTVAL`、dx.op 21、23、24、27、29、35、36、37、38、67、131、139、163、220。
      还说了 `IDXGIAdapter::EnumOutputs`、`CheckInterfaceSupport`、二维以外的着色器资源视图没做。
    - 性能待办：遮挡查询开始时那一格没清过会断渲染过程；时间戳每次断编码器（以后挂在渲染过程的采样附件上）；前面有排着的活时交命令要拷命令串；
      下一步是围栏直接挂 Metal 的共享事件，推围栏不再要一个线程等。
    - **五轮复盘**（v5-34～v5-38：着色器读资源、堆和深度、间接绘制、格式和纹理形状、查询和同步）：① 对照目标没歪：影之刃零从过不了设备检查一路走到建着色器管线、
      窗口开出来，每一处都按一类做、先问真 Windows，`ours.sh` 33 → 85；这一轮还拿到第一个性能数（交加推 53 → 9 毫秒）。② 慢在 GPU 上的时序毛病跑一遍看不见
      （所以加了连跑 8 遍那条），和 Steam 卡住白跑两次（`-applaunch` 没人接：用同样的变量重开 Steam）。③ 下一步：着色器翻译是现在最大的挡路的，
      按游戏的着色器一类类补（动态资源、流程控制、那一批 dx.op），然后看台阶 B 的下一处。
  - **v5-39（M7b 第十一轮）：着色器翻译补齐影之刃零要的，它的 15 个计算着色器全部翻得出、Metal 编得过；游戏过了建管线，现在停在 `CreateSwapChainForHwnd`（交换链）；`ours.sh` 91 / 91**。
    - **标准先有**：探针加三行问真 Windows。`flow`（着色器模型 6.6，`shaders/flow.hlsl`）：带 break 的循环、if/else、switch（会出 PHI），6.6 的句柄
      （`CreateHandleFromBinding`、`AnnotateHandle`），最大最小、开方指数对数取整、`pack_u8`、`dot4add_i8packed`、`f16tof32`，原始缓冲读、结构缓冲写、可读写纹理写；
      `shared`（`shaders/shared.hlsl`）：组内共享内存（一维、二维，常量和变量下标）、组内同步、每个线程自己的数组、常量表、无符号取大、三维点积、带小数的向下取整；
      `device_identity`：再建一次设备答同一个、子对象 `GetDevice` 给回它、子对象拿着设备一个引用、要错接口答 E_NOINTERFACE 并写 NULL。
    - **翻译（按公开的 `DXIL.rst`）**：模块记下全局变量（地址空间、初值）；PHI、ALLOCA、LOAD、STORE、GEP（指令和常量表达式）、原子、SWITCH、向量指令这些
      产生值的指令都占编号了——以前没占，callee 的相对编号对不上，游戏 11 个着色器报「CALL 的参数不够」。多个基本块：切块、算支配和后支配，
      回边找循环出 `while (true)`（跳回头 `continue`、去出口 `break`），条件跳转、switch 在直接后支配点汇合，PHI 在边上经影子变量赋值，值的声明提到函数开头。
      指针当成能赋值的表达式（`g3[i]`），共享内存出 `threadgroup` 数组，ALLOCA 出局部数组，`llvm.lifetime` 和给它的指针换类型不出代码。补了二十几个 dx.op。
      `f16tof32` 撞上一个：真 Windows 把发信号的 NaN 照位转，Metal 的硬件转换改成安静 NaN，无穷和 NaN 改成自己按位拼。
    - **设备**：一块显卡只有一个设备（文档：已经有了再建答同一个），子对象有 `GetDevice`，活着就拿着设备一个引用（探针最后设备正好放到 0，没漏）。
    - **故意弄坏十七处，抓到十五处**：PHI 总用第一个来处、回到循环头当 break、switch 情况值错、打包字节倒过来、点积按无符号、IMax 当 IMin、UMax 按有符号、
      共享内存当成每线程的、按绑定找资源不看寄存器、结构缓冲不乘步长、纹理写坐标对调、半精度不按位、不认汇合点、向下取整当向上（第一版题里 floor 只碰整数，抓不到，
      补了带小数的才抓到）、子对象不拿引用。没抓到：屏障不出（苹果 GPU 上两个 32 线程的组碰巧按顺序做完）、GEP 的变量下标不先存（HLSL 里造不出 PHI 在后面改下标的样子，留着防守）。
    - **CI 修一处**：v5-38 用了 macOS 26 才有的 `visibilityResultType`，CI 的 Xcode 16.4 编不过（ci 红了一次）；老 SDK 编时，系统有这个公开属性就按选择子调。
    - **游戏往下走**：过了建计算管线，接着崩在 `ID3D12DeviceChild::GetDevice` 的桩；做了以后停在 `IDXGIFactory2::CreateSwapChainForHwnd`。
      之前还说了二维以外的着色器资源视图、`IDXGIFactory5::CheckFeatureSupport` 没做。草稿工具：`$S/v39/dxt`（翻、报缺）、`$S/v39/mslc`（拿 Metal 运行时编）。
  - **v5-40（M7b 第十二轮）：交换链和显示器做了，影之刃零建了交换链、真的 Present 了；关掉 Steam 覆盖层时它一口气建了 1250 多个管线，全卡在 `ID3D12Device2::CreatePipelineState`；`ours.sh` 101 / 101**。
    - **标准先有**：探针加九行问真 Windows（`swap_*`）：允许撕裂、建法的规矩（给设备、1 个缓冲、BLT、sRGB 都答 `INVALID_CALL`）、同一个窗口建第二个答 `E_ACCESSDENIED`、
      宽高 0 按客户区、缓冲的样子（二维、渲染目标标志、默认堆）、`Present` 后序号往前走而 `TEST` 不走、读回画进去的颜色、改大小（拿着缓冲答 `INVALID_CALL`，
      改完序号回 0，个数和格式跟着变，个数 1、sRGB 改答 `E_INVALIDARG`）、`GetDevice` 转给设备问（D3D10、D3D11 的设备答 `E_NOINTERFACE`）、旧式 `GetDesc`（刷新率 0/1）。
    - **实现**：交换链放在 d3d12.dll（要建 D3D12 的缓冲、在队列上交命令），dxgi 的工厂经导出函数 `KeainieCreateSwapChain` 转过去；缓冲是默认堆的渲染目标；
      `Present` 是命令串里的一条（排在队列前面的活后面），Mac 那一半拿 Wine Mac 驱动公开导出的函数在窗口的内容视图上建 Metal 视图、取它的 `CAMetalLayer`，
      每次用一个全屏三角形把后缓冲画到 drawable 上；同步间隔 0 关掉显示同步。dxgi 加了显示器（`EnumOutputs`、描述、显示模式、找最近的模式、`WaitForVBlank`），
      交换链的 `GetContainingOutput` 挑窗口所在的那个。CI 的真 Windows 没有显示器，这些按文档做。
    - **故意弄坏十二处都抓到**：序号不往前走、`TEST` 也往前走、拿着缓冲也能改大小（探针直接崩）、改完序号不回 0（第一版题里改大小前序号碰巧是 0，抓不到，
      补了先 `Present` 一次的题才抓到）、同一个窗口能建两个（探针崩）、sRGB 也认、缓冲不带渲染目标标志、宽高 0 不按客户区、刷新率分母 0、`GetDevice` 一律不给、
      撕裂的结构大小不查、改大小的个数 1 答 `INVALID_CALL`。`Present` 碰 GPU 时序，比对连跑 8 遍都是 101 / 101。
    - **游戏往下走**：建交换链 2560x1440、R10G10B10A2、3 个缓冲，挂上了窗口；接着崩在 Steam 覆盖层（`gameoverlayrenderer64.dll`）里读空指针加 0x802，
      调用它的是 FSR 3 插帧的 dll（游戏开了 `r.FidelityFX.FI.OverrideSwapChainDX12`）。新写的 `tools/minidump/where.py` 读虚幻留下的小转储，说出崩在哪个 dll 的哪里。
      不经 Steam 直接开也一样（Steam 开着时游戏的 steam_api 自己加载覆盖层）。对照实验：这一次进程里用 `WINEDLLOVERRIDES=gameoverlayrenderer64=d` 不加载覆盖层，
      游戏就过去了：建了几百个资源和视图、真的 `Present` 了一次（带允许撕裂）、建了 1250 多个管线，全部是 `ID3D12Device2::CreatePipelineState`（按管线状态流建）答 E_NOTIMPL，
      虚幻报「着色器编译失败是致命的」退出（崩溃文件夹里的 `ProjectPBZ.log` 是明文的，读得到这些）。还说了 `GetLastPresentCount`、一项 `CheckFeatureSupport`、二维以外的视图没做。
      覆盖层到底缺我们哪样还不知道：它崩之前没调我们任何东西（最后是推围栏、问设备移除原因），猜它在找交换链用的命令队列。
  - **v5-41（M7b 第十三轮）：按管线状态流建管线、混合做了；影之刃零（不加载 Steam 覆盖层）不再退出，一直开着、Present 了好几次，现在挡路的是图形着色器的翻译；`ours.sh` 105 / 105**。
    - **标准先有**：探针加四行问真 Windows。`stream_rules`、`stream_rules2`：只给六样（根签名、两个着色器、输入布局、图元类型、渲染目标格式）的流建得成、计算的流建得成、
      长度 0 和只有根签名答 E_INVALIDARG、图形和计算着色器一起给答 E_INVALIDARG、同一种给两次答 E_INVALIDARG、不认识的类型答 E_INVALIDARG、节点 2 不认 1 认、
      最后一个子对象只给一半（连类型都只给一半）**照样建得成**、不认识的标志位和调试标志答 E_INVALIDARG；`stream_draw`：拿最少六样的流画，默认剔背面（屏幕上逆时针的那个不画）、
      写全部颜色；`stream_blend`：透明度混合、相加、反减、取小取大、混合因子、目标透明度和颜色、饱和透明度、写掩码、不调 `OMSetBlendFactor` 时因子是 {1, 1, 1, 1}。
    - **实现**：`ID3D12Device2::CreatePipelineState` 按文档拆流（每个子对象开头 4 字节类型、结构按自己的对齐、整个凑到指针大小；新版的深度模板 2、光栅化 1 和 2 也认），
      填进老的图形或计算描述，没给的用文档的默认值，交给现成的建法；没有深度模板格式就不做深度测试。混合：每个渲染目标的因子和做法、透明度转覆盖、
      `OMSetBlendFactor`（新命令，跨渲染过程一直有效）；逻辑运算混合 Metal 没有，照旧答 E_NOTIMPL。第一版除了截断和标志，别的和真 Windows 一字不差。
    - **故意弄坏十五处都抓到**：源透明度当目标透明度（第一版题里画的和底色透明度都是 0.5，抓不到，补了底色 0.25 的一种才抓到）、减法和反减对调、取小当取大、
      混合不打开、透明度那一路用颜色的设置、新渲染过程不设混合因子、混合因子初值 0、流默认不剔、同一种给两次也认（探针崩）、不认识的类型跳过、
      计算和图形一起也认（探针崩）、标志不查、截断严格、着色器按 4 对齐、节点不查。比对连跑 8 遍都过。
    - 游戏另跑一次：9.6 秒就以 `c0000409`（快速失败）退出，紧跟着一串管线失败；上一次开过 170 秒。死不死看先要到哪个管线，挡路的都是同一类。
      游戏自己的日志打在标准错误上（keainie 的运行日志里有 `LogD3D12RHI`、`LogRHI` 的行）。
    - **游戏往下走**（`NOOVL=1` 不加载覆盖层）：管线状态流过了，游戏不再退出，三个后备缓冲轮着 `Present`，跑到脚本 170 秒的时限还开着。
      1031 个管线没建成，都是图形着色器翻译不了：剪裁距离 `SV_ClipDistance`（665 个）、`EXTRACTVAL`（564）、类型缓冲 `Buffer<T>`（资源形状 10，537）、
      渲染目标数组下标 `SV_RenderTargetArrayIndex`（69）、正反面 `SV_IsFrontFace`（67）、深度输出 `SV_Depth`（30）、dx.op 82（31）、61（27）、几个计算着色器的 dx.op 113、78、116～121。
  - **v5-42（M7b 第十四轮）：图形着色器翻译补齐游戏要的，影之刃零画出了第一帧（它自己的「Compiling Shaders」画面），台阶 C 过了；`ours.sh` 120 / 120**。
    - **标准先有**：探针加四题问真 Windows，HLSL 在 CI 的 Windows 上用系统带的 dxc 编（`bits`、`pixel`、`atoms` 三个文件）。
      `bits_*`：类型缓冲（`Buffer<T>`，视图故意不从 16 字节对齐处起）照格式读、写 `RWBuffer`、原始缓冲上的原子（拿原值再做原子）、位运算、十二种波运算；
      `pixel_*`：剪裁距离、正反面、丢弃像素、像素着色器写深度、带偏移的采样、粗细导数；`atoms_*`：纹理和类型缓冲上的原子（或、取大、加、换、比较交换、有符号取小）、
      组内共享内存的原子、不带同步的栅栏、数投票的位数、带梯度的采样、问尺寸；`quadop_pixels`：四个一组读左右、上下、对角的邻居。一个波几条道记成 `info_wave_lanes`（不比）。
    - **实现**（`base/d3d12/dxil`、Mac 那一半）：类型缓冲是 Metal 的纹理缓冲，起点凑整到 16 字节、多出来的元素经第 30 号缓冲槽告诉着色器；
      系统值剪裁距离、渲染目标层号、视口号、正反面、采样号、图元号、覆盖掩码、三种深度输出；dx.op 30～34（位运算）、61、63、72、79、82～86、110～121、123、135、136，
      纹理和类型缓冲上的原子（Metal 3.1 的纹理原子，可读写的 32 位整数纹理加 `ShaderAtomic` 用途），64 位纹理原子取大取小（`ulong` 纹理，读写经宏拆拼），
      组内共享内存的 `atomicrmw`、`cmpxchg`，不带同步的栅栏用 `atomic_thread_fence`。`OPTIONS1` 照实答支持波运算，道数从 Metal 问（苹果芯片 32）。
    - **真 Windows 抓到的**：`FirstbitHi`、`FirstbitSHi` 是从最高位往下数（HLSL 的 `firstbithigh` 由编译器再拿 31 减），第一版写反了。别的第一版都一字不差。
    - **苹果编译器的一处毛病**（拿最小 Metal 程序确认过）：地址全组一样的原子被合成一次，答回来的原值被当成全组一样，再拿去做原子就错（64 个线程答 1024，真 Windows 2016）；
      组内共享内存的原子也一样。原子答回来的值按自己的线程号 `simd_shuffle` 洗一次就对。
    - **插队修了一个崩溃**：探路记录那一行的缓冲区只有 320 字节，管线没建成的原因一长就写出界、盖掉返回地址（游戏里 `0xC0000005`，崩溃地址是一串汉字和数字）。
      三处行缓冲都按「前缀 + 1024 + 换行」开（`wvsprintfA` 最多写 1024）。没有探针题盖到（要开探路记录、要很长的原因），游戏上重跑不再崩。
    - **故意弄坏**：第一批十六处抓到十五处（可读写的类型缓冲建成只读没抓到：苹果芯片不查这个用途，照文档留着），这一批比对连跑 8 遍都过。
      第二批十四处（原子、四个一组、数位数、带梯度采样、问尺寸、栅栏）只跑完头两处（纹理取大当取小、类型缓冲原子不加偏移，都抓到），后面十二处跑的时候机器的 GPU 坏了，结果不算；
      v5-43 重启后补跑：十二处抓到八处。没抓到的：比较交换答新值（题里从没查 UAV 上比较交换答回来的原值，题有漏洞，补进下一轮的无绑定题）、
      纹理原子的原值不洗（题里没有全组同一个地址的纹理原子，也补进无绑定题）、纹理不带原子用途（苹果芯片不查）、栅栏不带同步时什么都不做（碰巧按次序）。
    - **机器的 GPU 进了坏状态**（游戏第二次跑到一半起）：交上去的命令缓冲有两成被拒（`Internal Error 0x206`，底下是 `IOGPUCommandQueueErrorDomain 518`，编码器一步没做），
      连最简单的缓冲拷贝也会；原生的最小 Metal 程序开头也一阵一阵地坏，后来好了，我们的进程还是坏。上一个提交原样跑，也从 105 / 105 掉到 102 / 105，所以不是这一轮的代码。
      驱动没报重启，内存也没满，游戏进程都停了也不恢复。以前 GPU 没做成，我们的程序只会读回一片 0，现在命令缓冲做完时出错会说一行（最多三行）。
    - **游戏一路**（`NOOVL=1`，探路开关开着）：存下来的 416 个着色器里 409 个翻得出、Metal 全编得过（这一轮开始时 310 个里只有 19 个）。游戏一直开着，
      窗口里是它自己画的加载画面「Compiling Shaders… 13%」，截图发给了用户（台阶 C 过）。还有 512 个管线没建成（游戏走得更远、建得更多）：
      有好几个出口的循环（约 270）、资源的分量类型 14（89）、输入布局第 14 槽或格式 2（45，图形管线）、dx.op 73（70）、结构缓冲问尺寸（37）、通过换了类型的指针读写（27）、dx.op 10（9）。
  - **v5-43（M7b 第十五轮）：着色器翻译从「游戏要的」补到「游戏存下来的几乎全部」，影之刃零过了「Compiling Shaders」，到了下一个加载画面；新题和真 Windows 一字不差。中途机器的 GPU 彻底坏了，用户重启以后验完、提交**。
    - **怎么挑的活**：上一轮游戏只存了 416 个着色器。这一轮开了「全存」，攒了 13549 个去重的（像素 5916、顶点 2220、计算 5399，只放在本机，不进仓库），
      拿翻译器离线全翻一遍，按缺的东西排序，从最多的那类往下做：一开始 13549 个里只有 410 个什么都不缺，做完 13416 个（99.0%）。
    - **标准先有**：`shaders/loops.hlsl` 五个入口，在 CI 的 Windows 上用系统带的 dxc 编，探针加 `loops_*`、`arrays_pixels` 共十二行。`cs_main`：循环里 return、
      两处 break 各写一处、两层循环里 return（跳出不止一层）、结构缓冲和原始缓冲问尺寸、Gather 四个通道和偏移、unorm 纹理写了再读邻居、二维线程组求导、16 位整数、
      局部 float 数组当整数存取；`cs_line`：一维线程组求导；`cs_more`：十六个特殊浮点值的 isnan、isinf、isfinite、`f != f`、`f == f`，带偏移的 Load；
      `vs_main` + `ps_main`：签名里一项占三行、行号是变量的读写，顶点缓冲故意放在第 17 号槽。
    - **实现**（`base/d3d12/dxil`、Mac 那一半）：
      ① 有好几个出口的循环：出口不止一个时记下从哪个出口出去（`kx<头>`），循环后面按它分支；跳到外层循环的头或出口出 `continue`、`break`，算出所有出口共同的汇合点；
      ② 签名数组：一项占几行就展开几个 Metal 成员，行号是变量时挑；③ Gather（四种形状、通道、偏移），资源的 unorm、snorm 分量，16 位整数纹理；
      ④ 缓冲问尺寸：视图的字节数绑的时候经第 30 号缓冲槽给（`FACT_BYTES`）；⑤ 通过换了类型的指针读写（指令和常量表达式里的 bitcast 都认），读写时按位转；
      ⑥ 计算着色器求导：二维线程组按线程号的 2x2 方块（真 Windows 抓到：第一版按每 4 个连着的分组），一维的按每 4 个连着的；
      ⑦ `IsNaN`、`IsInf`、`IsFinite`、`IsNormal` 按位判断（Metal 默认开快速数学，`isnan` 会被当成永远假）；带偏移的 `TextureLoad`、多重采样纹理、`SampleIndex`；
      ⑧ 采样器超过 16 个：第 16 个起放进参数缓冲（第 29 号槽，Metal 3 的 `gpuResourceID`）；只写不读的可读写纹理声明成只写，不占 Metal 的 8 个名额；
      ⑨ 顶点缓冲：D3D12 有 32 个输入槽，Metal 这边只留 14 个位置，改成一个管线用到的槽依次占，画的时候照当前管线的表绑。
    - **Metal 编译**：翻得出的着色器全部让 Metal 编一遍，编不过的只剩 1 个（一个计算着色器真的读写 13 张纹理，超过 Metal 的 8 张）。
    - **无绑定资源（着色器模型 6.6 的 `ResourceDescriptorHeap[i]`）先做了翻译这一半**：资源的样子怎么编码，文档没写，写了一个用遍各种资源类型的着色器让真 Windows 的 dxc 编、
      读它的反汇编（第一个数低 8 位是形状、第 12 位可读写、第 15 位比较采样器；第二个数是分量类型和个数、结构缓冲的步长或常量缓冲的字节数）。
      翻译把堆当成一串 32 字节的格子，按资源的样子用几种视角读（每种一个缓冲槽，从 28 号往下）。样本里用无绑定的 144 个，不带光线查询的 24 个全部翻得出、Metal 编得过；
      别的 120 个都还要光线查询。Mac 那一半（描述符那一格开头放 GPU 用的句柄或地址、堆的内存直接包成 Metal 缓冲、资源常驻）要动所有描述符的路径，没有 GPU 验不了，
      先拦住：着色器要从堆里取资源，照实说「Mac 这边还没接上」、管线不建。题（`heap.hlsl`）放在草稿里，等 Mac 那一半一起进仓库。
    - **真 Windows 抓到的**：二维线程组的求导分组（上面 ⑥）。十二行别的第一版一字不差（后加的 `loops_specials`、`loops_offset` 两行重启后验的）；顶点缓冲换到 17 号槽，真 Windows 画出来的像素和 0 号槽一样。
    - **故意弄坏**：十二处抓到十处。没抓到的两处说得清：16 位移位数按 31 掩（dxc 自己先掩成 15，我们这道是防守）；unorm 纹理当整数声明（苹果 GPU 按纹理格式转换，和声明的类型无关）。
      重启后本机 `ours.sh` 133 / 133，比对连跑 8 遍都过、GPU 一次没出错。
    - **游戏一路**（`NOOVL=1`，新 dll）：过了「Compiling Shaders」，窗口变成黑底右下角一个「Ø」标志（下一个加载画面）；没建成的管线从 512 个降到约 57 个：
      输入布局第 14 号槽 45 个（上面 ⑨ 做了，游戏还没重跑）、无绑定资源加光线查询的计算着色器约 12 个。台阶 D（主菜单）还没到。
    - **机器的 GPU 彻底坏了**：游戏跑完以后，连最小的原生 Metal 程序每次交命令都被拒（`Internal Error 0x206`），停掉游戏和 Steam 也不恢复；
      NEEDS_YOU 第 11 条改成「现在挡路了」，请用户重启。磁盘只剩 5 GB，删了能重新生成的 MSL 输出（8.6 GB），现在剩 12 GB。
      重启可能清掉 `/private/tmp`，下一轮要用的草稿备份在 `~/.keainie/build/keep-v43`（编好的底座和运行时、DXMT 那份、小工具、脚本、着色器样本）。
    - **五轮复盘**（v5-39～v5-43：计算着色器、交换链、管线状态流、图形着色器、全量着色器）：① 对照目标没歪：影之刃零从建不出计算管线走到画出自己的加载画面、
      过了编着色器那一关，每一处都按一类做、先问真 Windows，`ours.sh` 91 → 133 行。② 慢在两处：游戏一次只露一小批着色器，
      一轮只补一小批（这一轮改成全存下来离线翻，一轮从 3% 补到 98.8%）；GPU 坏状态白耗了一轮半，而且很可能是我们自己的什么东西弄坏的，还没查清。
      ③ 下一步：重启后先把这一轮验完提交；再重跑游戏看台阶 D；查 GPU 怎么坏的（下次一出现 0x206 就停、留下当时在跑的着色器）；然后是无绑定资源和光线查询。
  - **v5-44（M7b 第十六轮）：v43z 验完提交；无绑定资源（着色器模型 6.6 的 `ResourceDescriptorHeap[i]`）Windows、Mac 两半都接上，新题和真 Windows 一字不差；
    跑游戏时 GPU 又坏了，这次在内核日志里找到了线索。没提交：这一轮的改动要等重启后在本机比对**。
    - **先收尾 v5-43**：用户重启后 GPU 好了，比对 133 / 133、连跑 8 遍都过，第二批故意弄坏补跑（十二处抓到八处，见 v5-43），v43z 提交、推送（18 步全过）。
    - **标准先有**（`heap.hlsl`，CI 的 Windows 上 dxc 编两趟：先编出 DXIL，再带着头文件拿答案）：十四种资源全从堆里按下标取，下标从根常量来、故意不从 0 起，
      采样器从采样器堆里取（两个不同的，按线程挑）；变量下标（`NonUniformResourceIndex`）；UAV 缓冲和纹理上的比较交换答原值（上一批故意弄坏的漏洞）、
      全组同一个地址的纹理原子各拿到不同的原值（苹果编译器那处毛病）；空描述符（资源给 NULL）读到 0。探针七行，各类按列算摘要，错了一眼看得出是哪一类。
    - **做法**：描述符那一格 32 字节重排，开头 8 字节给 GPU 读：纹理、采样器放 Metal 的 `gpuResourceID`，类型缓冲放它的纹理缓冲视图的 `gpuResourceID`，
      别的缓冲、常量缓冲放 GPU 地址（D3D12 的 GPU 地址就是 Metal 的 `gpuAddress`）；建视图时填（纹理、采样器、类型缓冲问一次 Mac 那一半，别的 Windows 那一半自己填）。
      着色器看得见的描述符堆按 64K 对齐整块分配，Mac 那一半把这块内存直接包成 Metal 缓冲（不拷），`SetDescriptorHeaps` 记下两块，着色器按资源的样子用几种视角读同一块（16～28 号缓冲槽）。
      资源全进一个常驻集合（`MTLResidencySet`，挂在队列上），着色器摸得到任何一个。视图按 `ViewDimension` 建形状和 mip、层范围（立方体、二维数组、三维…，
      Metal 文档列的兼容表外的不建），普通绑定那条路也跟着对了（以前只认格式）。空描述符给按形状、格式建的全 0 替身。
    - **真 Windows 和本机抓到的**：① 第一次读回全 0：着色器经堆摸到的资源没绑在编码器上，Metal 排不出先后，拷回结果跑在派发前面；
      D3D12 的 ResourceBarrier 我们一直不翻译、靠 Metal 按绑定排。改成：一次交的命令里用到从堆里取资源的管线，就让编码器一个接一个（`MTLFence`），用不到的照旧不多花。
      ② 堆里的纹理被判成「只写」（同一种视角几处共用，一律按可读写）。③ 题自己的错：共用体里前面纹理的字段留进了缓冲视图；立方体 +X 面的 x 通道刚好算出 0。
      改完七行里六行和真 Windows 一字不差；`heap_pipeline` 那行带了着色器模型和绑定档（真 Windows 答 6.6、第 3 档，我们照实答 5.1、第 1 档），
      这两个数按显卡不同，挪到 `info_` 行（`ours.sh` 本来就不比 shader_model、options）。加空描述符那一版真 Windows 答了，本机还没跑（GPU 坏了）。
      故意弄坏写好了十一处（`/private/tmp/claude-501/s/818295191470/scratchpad/v44/breaks3.py`，只挑 GPU 上安全的弄法），还没跑。
    - **游戏一路**（新 dll，`NOOVL=1`，240 秒）：又在编着色器（「Compiling Shaders 36%」，上一轮 300 秒内过了这一关，这次慢，原因没查）；没建成的约 80 个全是光线查询
      （形状 16 的加速结构、dx.op 178～215）和 64 位原始缓冲读写。**跑到三分半时机器的 GPU 又坏了**，和 v5-42、v5-43 一样，要重启。
    - **GPU 怎么坏的（这次找到线索）**：内核日志第一次出错在游戏跑到三分半时，同一毫秒里游戏旁边的进程 `platform\steam\PBZ.exe` 报
      `vm_map_will_insert_update_map: map size 0x5fd04000 over RLIMIT_AS 0x60000000`（地址空间上限 1.5 GB），紧接着 `IOGPUSysMemory::retainCPUWireMapping: failed to map memory for CPU wire mapping`、
      `AGXk: map block failed for cpu`，从此全机的 GPU 内存映射都失败，进程都停了也不恢复。只有这一个进程撞过这个上限。对照实验：普通进程的 RLIMIT_AS 是无限大，
      建 3000 个管线每个只占约 10 KB，攒 2.5 GB 的 CPU 看得见的缓冲也没事，所以不是管线多、也不是共享缓冲多。谁给这个进程设的 1.5 GB 还不知道（Wine 和 wine-cx 源码里只往大了抬）。
      加了一处诊断：Mac 那一半建设备时读本进程的 RLIMIT_AS，软上限低于硬上限就抬上去，读到的有上限就写进记录。
    - **流程改一处**：GPU 好坏用 `v44/sizes`（八种大小的填充加一次计算），不用只交一次的 `gpuok`；跑游戏前后各查一次。
  - **v5-45（M7b 第十七轮）：GPU 还坏着（用户没重启），先做不靠 GPU 的：着色器从游戏给的 DXIL 到 Metal 库第一次要多久，量出来、砍下来。没提交**。
    - **为什么挑这个**：上一轮游戏卡在「Compiling Shaders」比前一次慢，性能第一，先量。我们的翻译一个平均 23.7 毫秒，最大的 160 多毫秒，越大越慢、比大小涨得快。
    - **翻译**（系统的 `sample` 抓热点、一处一处改，每改一处把 13549 个全翻一遍和改之前的结果逐字节比，都一字不差）：
      ① 支配关系以前是每块一个位集合求交、迭代到不变（块数平方乘迭代次数），直接后支配每问一次又是块数平方；换成 Cooper、Harvey、Kennedy 的支配树算法，
      树上编先序进出的序号，「谁支配谁」一次比较，几个块最近的共同后支配是树上的最近公共祖先。② 把声明提到开头那一步每行跑一次 `std::regex`，换成手写的匹配。
      ③ 查重用的 `std::set<string>` 换成哈希表。13549 个合计（8 路并行加起来的 CPU 时间）321 → 115 → 65 → 61 秒，快 5.2 倍。
    - **苹果编译**才是大头：一个平均 535 毫秒、最慢 3.4 秒，是翻译的一百多倍；13416 个一个线程编要两个多小时。对照实验（同一份源码插一行随机注释绕开系统缓存，量三次 310 毫秒很稳）：
      提前声明改成定义处声明、去掉 `as_type`、删掉输出让整段变死代码，都还是 310 毫秒；**只留函数头和 `return` 也要 253 毫秒**。最小的 kernel 30 毫秒，
      参数里加一个 `texture2d<float>` 就 156 毫秒，四种纹理类型 470 毫秒：苹果的编译器每用到一种纹理类型付一笔固定开销，和着色器算多少无关。
      这笔钱跟着 Metal 着色语言的版本走：同一个四种纹理的 kernel，默认（这台是 4.1）475 毫秒、4.0 是 183、3.2 是 170、3.1 是 99（头一次用某个版本多付约 300 毫秒，像是载入那一版的预编译头）。
      抽 105 个真着色器：默认 535、4.0 270、3.2 269、3.1 198 毫秒。3.1 有我们要的纹理原子、64 位纹理、`gpuResourceID`；只有带内存序和范围的 `atomic_thread_fence` 要 3.2（13549 个里 21 个）。
      **做法**：翻译器记下这个着色器至少要哪一版（`Shader::msl_version`，默认 3.1，写那种栅栏时抬到 3.2），Mac 那一半编译时照这个设 `languageVersion`（内部的小着色器也用 3.1）。
      13416 个按各自的版本全编一遍：只有 1 个编不过，就是上一轮记的那个（可读写纹理超过 8 张），和默认版本一样。语言版本会不会改着色器的意思，要 GPU 好了用 `ours.sh` 对真 Windows 才算数。
    - **还量到的**：同一份源码第二次编系统有缓存（0.2 毫秒，换个进程也命中），游戏第二次进会快很多；一起交 40 个异步编译墙钟 3.5 秒、一个一个编 18 秒，
      Windows、Mac 两半建管线都没有全局锁，游戏的多个线程本来就在并行编。还没量的：建管线时苹果再编成机器码那一步（要 GPU 好）。
    - **GPU**：开机 1 小时 8 分（没重启），`v44/sizes` 照样坏；NEEDS_YOU 第 11 条还挂着。
  - **v5-46（M7b 第十八轮）：GPU 还坏着（开机 2 小时 9 分，没重启）。编译时间再查一层就停；补上样本里除光线查询外还翻不了的那几类，先问真 Windows。没提交**。
    - **编译时间查到底了**：3.1 版下一个顶点着色器全文 130 毫秒，只留函数头 75（纹理占 25），`#include <metal_stdlib>` 不花钱（系统有预编译模块），每次编译约 30 毫秒底价。
      计算着色器建管线（GPU 坏着也建得了）：源码编成库平均 361 毫秒，编成机器码平均 134 毫秒。最大的计算着色器 MSL 1.5 MB、DXIL 本身 129 KB、约一万九千个值，编 1.2 秒；
      去掉 `as_type`、改定义处声明都不变，是苹果编译器处理这么多值本身的时间，我们这边砍不动了。（v5-50 更正：砍得动，开头那两万多个值的「赋 0」占三成多，见 v5-50。）这条线停在这里；还能做的是把几个着色器并成一份一起编（底价和纹理类型的钱只付一次），要等真的嫌慢再说。
    - **样本里还翻不了的**（13549 个里 133 个）：光线查询 120 个（我们对 OPTIONS5 答不支持光线追踪，多半是虚幻预存的管线缓存带的，不挡路）；另外 13 个：
      比较采样 SampleCmpLevelZero（65 号）8 个（多半是阴影）、64 位原始缓冲读写 3 个、像素着色器的覆盖掩码（91 号）1 个、WaveMatch 和 WaveMultiPrefix 1 个。
    - **标准先有**（`cmp.hlsl`，CI 上两趟）：深度纹理是 R32_TYPELESS 带深度模板标志、视图 R32_FLOAT（游戏的阴影贴图就这样），三个静态比较采样器（点采样小于、线性小于等于、点采样大于加绕回）；
      纹素中心、四个纹素正中间、权重不均、绕回、带偏移、比较值大于 1 和小于 0、线性加偏移、出界夹边；64 位：原始缓冲读一个和两个、写两个、结构缓冲写。探针四行 `cmp_*`。
      真 Windows 答了：线性过滤混出 0.5、0.375、0.1484375（38/256，D3D 的权重按 1/256 量化），比较值大于 1、小于 0 都答 0。SampleCmp（64 号，自己算细节层）这一轮不出题、不做：
      题里放在计算着色器，Metal 的计算函数没有隐式求导；游戏那 8 个用的全是 65 号。
    - **做法**：被比较采样的纹理在 Metal 里要声明成深度类型（`depth2d` 等，只有它有 `sample_compare`），它的其他读法也从四个分量变成一个（补成 `(r, 0, 0, 1)`，和 D3D 的 R32_FLOAT 视图一样）。
      翻译器是边走边写的，走到比较采样时前面可能已经按普通纹理写过：记下这张纹理，翻完标成深度、从头重翻一遍（翻译几毫秒，只有用到比较采样的翻两遍）。
      64 位原始缓冲：读时一个分量拼两个 32 位字，写时拆开。覆盖掩码接上已有的 `[[sample_mask]]` 输入。
      全部样本重翻：只有 13 个变了，12 个现在全翻得出、Metal 全编得过（翻得出的 13416 → 13428），其余一字不差。新题本机翻得出、建得成管线，GPU 坏着读回全 0，比对要等重启。
    - **故意弄坏**又写了五处（比较采样丢偏移、比较值取反、64 位读高低字颠倒、64 位写只写低字、静态比较采样器的比较函数当成小于），在 `breaks3.py` 里，一共十六处，GPU 好了一起跑。
  - **v5-47（主线轮：连着八轮底座以后该轮到默认运行时了；挑的是 GPU 为什么一跑游戏就坏——用户的机器整机 GPU 坏到要重启，算插队的那一类）**：
    - **先排除**：在默认运行时的 k7probe 环境里跑探针（`keainie run`，我们的 dll 放进 `KEAINIE_DXMT` 那个目录），直接启动和经 `cmd /c` 拉起的子进程，建设备时读到的 RLIMIT_AS 都是无限大；
      游戏那两个 exe 都是 64 位，导入表里只有查询作业对象、没有设置；Wine、wine-cx、DXMT 的源码和我们的仓库都没有往小了设 RLIMIT_AS 的地方。
      想用调试器附到 Wine 进程上读：Keainie.app 的签名不让附（这是对的，不绕）。
    - **转折**：把三天内所有「over RLIMIT_AS」的内核日志按进程汇总，07:20 以后报的不止游戏进程：我们的 `sizes`、`keainie-base`，系统的 mediaanalysisd、WebKit、通知中心，连 `kernel_task` 都有；
      而且「map size」越涨越大（游戏 0x5fd04000，两分钟后 `sizes` 0x5fe44000），各进程报的是同一个数。所以 0x60000000（1.5 GB）不是哪个进程自己的上限，
      而是全机共用的一块（和 `IOGPUSysMemory::retainCPUWireMapping`、`AGXk: map block failed for cpu` 同时出现，像是 GPU 驱动把内存映射给 CPU 用的那块空间），被用满了、一直没还。
      最先撞上的是游戏进程（Mac 的进程号 11262；记录里的 1348 是 Windows 的进程号，多半是同一个），那时它正在大批编着色器，三次 GPU 坏都在这个时候。
    - **最像元凶的**：游戏启动那一刻起的一个 `MTLCompilerService`（Metal 着色器编译服务，进程号 11270），游戏退了两个多小时它还活着、占 728 MB（上一轮看是 1.6 GB），别的实例都只有几 MB。
      不是我们启动的，按规矩我不能停；写进 NEEDS_YOU 第 11 条请用户在活动监视器里强制退出它：GPU 因此好了，就坐实了是它，以后也不用重启；不好再重启。
      上一轮的对照（GPU 坏着照样攒得出 2.5 GB 共享缓冲）也说明普通共享缓冲不占这块空间。
    - **删掉一处猜错的**：v5-44 在建设备时读、抬本进程 RLIMIT_AS 并写进记录，是按「进程自己的上限」猜的，现在知道不是，永远用不上，删了。
    - **备好了不开游戏的重现**：`/private/tmp/claude-501/s/818295191470/scratchpad/v44/mt/repro.sh [个数] [MB]`，把存下来的着色器连编带建计算管线跑一大批，每 2 秒看新起的编译服务占多少内存、内核报没报，出现就停。
  - **v5-48（GPU 还坏着；做不靠 GPU 的两样量）**：
    - **系统的编译服务内存跟着本进程建的管线涨，本进程一退就还**：`repro.sh` 不开游戏连编带建 609 个计算管线，新起的编译服务 7.5 分钟涨到约 1 GB（每个管线一兆多），
      程序一退它就没了；内核这回没报。所以 11270 那个（728 MB）是游戏被停掉以后被留下的，不是正常样子；游戏一趟建几千个管线，编译服务会涨到几个 GB，这和三次 GPU 坏都在大批编着色器时对得上，还没坐实。
    - **凭什么不自己存编好的管线**：同样的源码换个进程再建，库 0.2 毫秒、计算管线 0 毫秒（系统按源码把库和机器码都存在磁盘上），加一行随机注释就回到每个 244 毫秒。
      所以第二次进游戏不用再编；自己用 MTLBinaryArchive 再存一份是多余的一层，不做。慢只在第一次，剩下的是苹果编译器本身的时间（v5-45 已量）。
    - **翻不出的只剩光线查询**：13549 个里 121 个翻不出，全都带光线查询（形状 16 的加速结构、dx.op 178 起）；WaveMatch、WaveMultiPrefix 只出现在其中 2 个里，单做没用。
      我们对 OPTIONS5 答不支持光线追踪，游戏照理不该用到；要做得先有加速结构（建、更新、拷），另排。
  - **v5-49（GPU 还坏着，11270 还在）**：把 GPU 好了以后要跑的备齐，到时一步到位：`/private/tmp/claude-501/s/818295191470/scratchpad/v44/verify4.sh`（备份三个文件，跑 breaks3 的十六处，复原核对，再连跑 8 遍），
    `/private/tmp/claude-501/s/818295191470/scratchpad/q-v44.py`（v5-44～48 一起提交的说明，验收的数留着「待填」，没填它不让跑）。两样都备份在 `~/.keainie/build/keep-v43/`。
  - **v5-50（GPU 还坏着；苹果编译时间再砍一刀）**：
    - **编译时间几乎全跟行数走**：抽 113 个逐个量，编译时间和 MSL 行数的相关 0.98（字节 0.96、循环数 0.56、纹理类型数 0.36）；最大的一个 5.7 万行、编 1.9 秒，其中两万五千行是函数开头的「类型 名字 = 类型(0);」。
    - **花钱的是赋 0，不是行数**：同一个着色器把声明合成每种类型一行（字数一样）1890 → 1880 毫秒，不变；去掉赋 0 只声明 → 1190 毫秒。v5-46 那次说「改定义处声明不变、砍不动」是错的。
    - **改法**：`declare()` 只声明不赋 0。凭什么能不要：SSA 里定义支配使用，读之前一定写过；PHI 的影子变量每条进来的边都赋值（undef 进来的赋 0）。局部数组照旧。
      13549 个全量重翻：除了去掉赋 0 以外逐字一样；13428 个全部按各自版本编，编不过的还是原来那 1 个，苹果编译器没报「没初始化就用」。抽样 113 个平均 283 → 218 毫秒（快 23%），最慢的 1810 → 1105。
      对不对还要 GPU 好了比对坐实（探针里几十个着色器都走这条路）；比对不过就退回。
  - **v5-51（GPU 还坏着；苹果编译时间再砍一刀：内联）**：
    - **合成实验先定方向**：两万个值的一串算术，每个值一句（先声明后赋值）290 毫秒、定义处声明 287（声明放哪不要紧）、每 10 个并成一句表达式 148。花钱的是语句数。
    - **改法**：`define()`：比较、选择、二元运算、类型转换、一元浮点、取大取小（有符号、无符号、浮点）、乘加（浮点、整数），只有一处用、用的指令在同一块、不是 PHI 的操作数、表达式不超过 160 个字，
      就不写这一句，名字直接换成括起来的表达式。读内存、采样、原子、导数、波运算一律不内联。凭什么能挪：纯运算没有副作用，操作数是 SSA 变量，这一块这一趟里不会再被赋值。
    - **数**：最大的那个 56907 → 27535 行；抽样 113 个平均 223 → 187 毫秒（这一轮），最慢的 1110 → 825；13428 个全部编过，编不过的还是那 1 个，没有警告；八路并行全量编的 CPU 总时间 2708 → 2392 秒。
    - **量过不做的**：浮点常量写成十进制字面量（现在是 `as_type<float>(0x…u)`），最大的那个 1033 → 1000 毫秒，只快 3%，还要逐个核对字面量能不能精确回到原来的位，不值。
    - 对不对和 v5-50 一样，等 GPU 好了探针比对坐实；不过就退回。
  - **v5-52（主线轮；GPU 还坏着）**：
    - **编译时间这条线停了**：内联以后最大的那个还剩 12160 个声明、9846 句赋值，多的是真被用了好几次的乘、减（`V * V` 一种就 1262 句）；再内联取向量分量最多省约 5%，不做。
    - **B119 实测过了**（屏幕没锁、电脑空了两个多小时，手册写的主线第一件）：补丁 0013 让程序被激活时的卡顿 38.5～42.5 → 3.4～7.0 毫秒，日志里有「displays unchanged」（ADR 0274「实测」）。
      挪进 `patches/wine/` 要改那边的 README，那个文件有别的会话没提交的改动，按规矩不碰，等它提交了再挪；`k7fp`、`fpprobe`、`~/.keainie/build/b119` 也等挪完再删。
      输入法窗：解锁时让第一次显示多约 73 毫秒（ADR 0214 那时 159）。
    - ADR 0274、BACKLOG、`patches/wine-pending/README.md` 改了，没提交（check.sh 有要 GPU 的几步，GPU 坏着过不了）。
  - **复盘（v5-44～52，九轮）**：
    1. 对照目标歪没歪：主攻没歪（还在影之刃零的台阶 D 上），可九轮里七轮 GPU 坏着进不了游戏，台阶 D 一步没往前挪；能挪的是「第一次用快」（翻译快 5.2 倍、苹果编译快约 4 倍）和 B119，都是真本事，但都还没提交。
    2. 最贵的一课：游戏一趟跑太久、大批编着色器时 GPU 坏到要重启，三次都这样；开始只猜进程上限、绕了两轮，汇总全机内核日志才看出是全机共用的那块空间。以后遇到「整机坏了」，先汇总全机的日志，再猜单个进程。
    3. 改一处流程：GPU 坏着时不空等，备好 GPU 一好就能一步跑完的验收和提交脚本（v5-49 起），这一段改的东西都排进同一个待验收的批里，验收不过的那一刀单独退回。
  - **v5-53（GPU 还坏着，11270 还在，开机 7 小时）**：跑游戏加看门狗 `/private/tmp/claude-501/s/818295191470/scratchpad/v40/guard.sh <秒> -- <命令…>`：后台盯内核日志，
    一出现「over RLIMIT_AS」「retainCPUWireMapping」「map block failed」就停掉影之刃零自己的进程，每 5 秒记新起的编译服务占多少内存，停完查一遍 GPU（结果在 `v40/guard.txt`）。
    拿 `sleep 12` 试过：内核这会儿不报（GPU 坏着也没有误报），停的原因、GPU 检查都写对。以后跑游戏一律套它：`guard.sh 60 -- env NOOVL=1 OURS=<dll目录> /private/tmp/claude-501/s/818295191470/scratchpad/v40/pbz-direct.sh 50 40`。
    第一条命令这一轮头一次跑出 `D3D12 18 / 146`（第一次等 GPU 就超时 258，60 秒到点被掐），代码和上一轮一样，紧接着再跑又是 82：GPU 坏着时偶尔整个卡住，不是代码的事。
  - **v5-56（用户在活动监视器里强制退出了 11270）**：GPU 马上「好」了：`sizes` 八种大小和计算全对，没重启。坐实元凶是游戏被停掉以后留下的那个着色器编译服务。
    可比对是 137 / 146，连跑两遍一样，每遍 3 次 GPU 命令被拒（atoms 四行全 0、indirect_dispatch、typeless_views、两行遮挡查询、cmp_linear）；同一刻内核报「map block failed for cpu」「retainCPUWireMapping」。
    关掉 v5-50、v5-51 两刀照样 137；已提交的 75da095（提交时在刚开机的机器上 133 / 133）现在 79 / 133、也是 3 次被拒。所以不是代码，是全机那块映射空间只腾出一部分，探针里大一点的命令还是撞上；要重启才全好。
    以后防住：游戏一律套 `guard.sh`，被停掉以后看一眼有没有留下占几百 MB 的 `MTLCompilerService`（它不是我们启动的，要用户点）。
  - **v5-58（用户重启了 Mac）**：草稿被清了，从 `~/.keainie/build/keep-v43` 恢复；`sizes` 全好，重启后内核一条映射失败都没报（17:54 那批是关机前系统的图标服务撞上的）。
    比对 145 / 146，GPU 一次错都没有：上一轮的 9 行里 8 行是 GPU 坏着带出来的，真不一样的只有 `cmp_linear`。
    查法：照规范写一个小模型（`v44/cmpmodel.py`，每一步按 32 位舍入），坐标小数部分分别试截到 1/256、四舍五入到 1/256、不截：旧题只有截断和真 Windows 一字不差，WARP 把坐标截到 1/256、权重精确。
    苹果 GPU 不截，而且坐标落在格点上权重也差一点（0.34375 答 0.34387）。规范只保证至少 8 位小数精度，两家都合规范，逐位比只是在比 WARP 的实现。
    改题：线性过滤的坐标全放在 1/256 格点上（模型三种截法答得一样），结果按 1/256 四舍五入再算摘要；CI 上两趟（先编 DXIL、再拿答案），真 Windows、模型、我们三边一字不差，146 / 146。
    验收：故意弄坏十六处抓到十五处，原样连跑 8 遍都是 146 / 146、GPU 一次没错。没抓到的是「重用的采样器给错句柄」（`known[0].gpu`）：探针里没有把同样的采样器建两次、且它不是头一个的题，下一批补。
  - **复盘（v5-53～58，换了模型以后用户让反思；做法落在「流程」的「v5-58 的反思落成的八条」）**：
    1. 对照目标歪没歪：歪了一截。目标是任意软件早点能用，v5-43 以后十五轮没有一个提交、台阶 D 一步没动、没有一样新东西到用户手上。GPU 坏着是起因，
       可歪在我自己：三轮干等；把没验过的改动摞了十五轮；请用户动手绕了两圈；「会把机器弄坏」只当成开发上的麻烦，没当成产品的毛病排到最前。
    2. 最贵的一课：这一段真正的瓶颈不是代码，是「进一次游戏可能赔上一次重启」。翻译、编译时间这些离线能做的都做得快（样本存下来了）；
       一到要开游戏就停。所以下一步最值的不是再补功能，是把进游戏这一步变得不伤机器、能反复做。
    3. 做对了、要接着用的：离线样本（13549 个着色器）；先写模型再判断是谁的毛病（`cmp_linear` 二十分钟）；坏着的时候把验收和提交脚本备齐（重启后一个半小时走完）。
  - **v5-59（提交以后：工具进仓库，查「怎么不伤机器」）**：v5-44～58 提交、推送了（58d00ba，18 步全过）。
    - **工具进了仓库 `tools/gpu-health/`**：`check.mm`（查 GPU 好不好，以前草稿里的 `sizes`，坏了退出 1）、`stress.mm`（不开 Windows 程序，自己生成着色器大批编、建管线；
      能调同时编几个、每个多大、留不留管线、建到第几个强停自己）、`guard.sh`（套着跑一个命令，每 2 秒打新起的编译服务占多少、内核报没报，报了、超了、到时间就停，
      停完说留下了哪个编译服务、再查一遍 GPU）、`build.sh`。草稿里的 `sizes`、`v40/guard.sh`、`mt/repro.sh` 不用了。故意弄坏的清单还没搬（下一轮和补采样器的题一起）。
    - **纯 Metal 的进程重现不了「留下编译服务」**（都套着 `guard.sh`，每种至少一遍）：正常退出、`kill -9` 自己、被 SIGTERM 停、16 个线程各编着两万条语句的着色器时被停、
      经 Rosetta 的 x86 版正常退和半路被停：新起的编译服务都在 5 秒内没了，GPU 一直好。探针在默认运行时（Wine）里用我们的 d3d12 正常跑完（175 行，答案和底座上一样）也不留。
    - **游戏一分钟就重现了**：`guard.sh --seconds 75 … pbz-direct.sh 55`，游戏开出 1280×720 的窗口、在轮着拿交换链的缓冲（活着、在画），新编译服务 12 秒到 684 MB、17 秒最高 954 MB、
      之后 350～790 MB；用 SIGTERM 停掉游戏的两个进程以后，**编译服务 13887 留着，714 MB，CPU 0%**；再让我开的那份 Steam 正常退出、所有 Wine 进程都没了，它还在。这时 GPU 是好的（`check` 全好）。
      所以「留下」和「GPU 坏」是两件事：留下一个不坏；前几次坏是跑得久、它涨到一个多 GB、再加上别的。它不是我们起的进程，不能停，要用户在活动监视器里退。
    - **编译服务占多少看什么**：小着色器（400 条语句）100 个和 300 个都是约 160 MB，不跟个数涨；看的是同时在编的有多大、多少个：8 个线程各编 4000 条语句的，6 秒过 900 MB；
      一个两万条语句连成一串的着色器（故意造的病态样子）一个就编 28 秒以上、过 1.1 GB。有两遍看到「留着管线时每个慢 6 倍、内存到 300 MB」，同样的命令再跑四遍都不慢，没稳定重现，不拿它下结论。
    - **还不知道**：游戏和纯 Metal 进程差在哪才留下（Wine 进程被信号停？渲染管线？别的状态？）。下一轮先分这一刀，分清以前不再开游戏（每开一次可能再留 700 MB）。
    - 顺带撞上一处主线的毛病（记 BACKLOG B122）：测试环境 k7probe 的盘符 G:～Y: 全用完了，`keainie run` 给 Mac 路径直接报错；19 个盘符里 13 个指着早就删掉的文件夹，没人收回。
  - **v5-60（查清了：伤机器的是我们采时间戳的做法踩中系统的一个毛病，改了）**：一句话：同一个命令缓冲里，普通的计算过程后面跟一个「带时间戳采样缓冲」的计算过程，
    这台机器的系统就让整个命令缓冲失败（`kIOGPUCommandBufferCallbackErrorOutOfMemory`，里面的活全丢），进程死后系统还可能收不回它名下的服务。
    我们的 `EndQuery(TIMESTAMP)` 原来正是开一个小的计算过程来采样；引擎的 GPU 计时把每一步计算都夹在两个时间戳中间，影之刃零每次开都踩中。
    采样改挂在一个小的拷贝过程上（往 `tick_buffer` 填 16 个字节），前后跟计算、拷贝、渲染哪种过程都不出毛病。
    - **改完的数**：游戏开 29 秒被停（编译服务到 702 MB）、开 75 秒被停（到 814 MB），停完都不留编译服务、进程都被系统收回、GPU 好；改之前按时间停的、开过 17 秒的 8 次全留下
      （最多一次 528 MB；连分段时自己停的算上，两轮里一共 12 次游戏运行没被系统收回）。调用记录里「GPU 命令没做成」0 次（改之前留下的那几次每次都有）。`ours.sh` 147 / 147，连跑 8 遍都是，和真 Windows 一样。
    - **标准先有**：探针加 `compute_timed`（时间戳、计算调用、时间戳、计算调用、时间戳在同一个命令列表里，算出来的要和 `compute_write` 一样、时间戳不是 0 且不往回走）。
      真 Windows 答的和改完的我们一字不差；故意改回旧做法，这一行答全 0（整批命令丢了），抓得到。以前没有「计算调用后面跟时间戳」的题，所以一直没发现。
    - **怎么查到的**（每一步都是一次是或否的实验，价钱写在后面）：
      ① 留下的编译服务自己是闲着的（`sample` 看主线程在等信号），不是卡死；是 launchd 没收它。`launchctl print pid/<死掉的进程号>` 里 `death port` 不归 0、名下的服务都还挂着：
      **游戏进程在内核里没收干净**。这一条成了准的探测：两小时里死掉的 117 个进程挨个问，只有游戏的主进程没收回。
      ② 按「开多久」分段有噪声，走了三次弯路：以为是往窗口交画面（不交也留）、以为是常驻集合（18 秒那次碰巧没走到，27 秒照样留）、以为要把改集合和交命令排开（25 秒照样留）。
      每次留下一个几百 MB 的编译服务。**教训：分段要按事件，不按时间。**
      ③ 给 Mac 那一半加临时开关「到第 N 次某件事就自己 SIGKILL」，再记每种命令头一次用在第几次提交：第 30 次提交后停不留；碰到头一个 `Dispatch`、还没提交就停不留；
      那个命令缓冲跑完再停就留。再在那个停点上逐样跳过：不发计算调用还留；连绑定一起跳过不留；把堆里缓冲上的视图换成不在堆里的还留；**不采时间戳就不留**。
      ④ 照这个写了 60 行只用公开接口的原生程序，一次就重现（进了仓库：`tools/gpu-health/repro-timestamp-pass`）。次序 `cs`、`es`、`scs`、`sbcs` 失败；`sc`、`ss`、`cc`、`bs`、`sbs`、`srs` 成；
      采样挂在拷贝过程上的 `cS`、`bS`、`rS`、`ScS`、`SbS`、`SrS`、`ScbrS` 连跑 200 遍都成；每个过程各用一个命令缓冲也成。`scs` 跑完被杀，试了十来次，3 次系统收不回（不是每次都出；游戏里一次运行有几十个这样的命令缓冲，每次都出）。
      ⑤ 回头看日志：留下的那几次，Mac 那一半其实都打了一行「GPU 命令没做成：Insufficient Memory」，写在运行时的日志里，每轮只看调用记录，没人看见。
      现在个数和原因随下一次提交带回 Windows 那一半，记进调用记录（头 5 个每个记，以后每满 100 个记一次）。
    - **排除掉的**（都量过，不再怀疑）：纯 Metal 进程怎么停（v5-59）；渲染管线；Wine 里的探针带着活的编译服务被 SIGTERM、八个线程正在建管线时被 SIGTERM、先冻住再杀；
      Wine 里开着窗口的记事本、正在放声音的小程序被 SIGKILL；铺满一块屏幕交画面的原生程序；64 MB 不拷贝的缓冲（原生、经 Rosetta 都试）；
      放置堆里小缓冲上的可读写纹理缓冲视图。内核报的 `preparedBytes != requiredBytes`（常驻集合一边改一边交命令时原生也能打出来，一次 5 万条）和收不回没有因果：
      系统自己的 `mediaanalysisd` 也报，不用常驻集合照样留。
    - **工具**：`guard.sh` 多查一样：停掉的进程死后，最多等 20 秒，系统收没收回它名下的服务（没收回退出 4，说出是哪几个服务）。`stress --render` 建渲染管线。
      Mac 那一半留了两个诊断开关：`KEAINIE_D3D12_COMPILE_LOG=<Mac 上的文件>` 每次编着色器、建管线写「开始」「结束 毫秒」；`KEAINIE_D3D12_FRESH_SHADERS` 让系统的磁盘缓存帮不上。
    - **顺带量到的，没做**：游戏 75 秒里编了 4420 次着色器库（八个线程合计 499 秒，超过 20 毫秒的 1457 次）、2633 次计算管线（312 秒），一直停在自己的加载画面、Present 只有 3 次。
      系统的磁盘缓存对被强停的游戏进程没攒下多少（30 秒那次 2345 次里 1774 次不到 2 毫秒，其余每次都重编）。这是「每次开」的时间，下一轮进游戏时一起看。
    - **机器现在**：15 个死掉的进程没被系统收回（12 次游戏、3 次原生重现），它们名下的编译服务还活着，内存被系统压缩了（压缩区 2.5 GB），只有重启能清。
      GPU 是好的、不挡活；已写进 NEEDS_YOU 请用户有空重启一次。
  - **v5-61（进游戏：挡住主菜单的是「Compiling Shaders」这一关要编五万个着色器，系统的缓存接不住）**：游戏在我们的 D3D12 上把自己的加载画面画得好好的、进度条在走，
    开了五次共 50 分钟（3、5、17、15、10 分钟），每次停完都不留编译服务、进程都收回、「GPU 命令没做成」0 次。没到主菜单：最远一次进度条到七成多。
    - **量到的**（Mac 那一半的编译记录加了时刻和「翻译」这一步，按分钟统计）：
      ① 游戏这一关一次预编里，编着色器库 110425 次、不同的 49695 个；计算管线两万三千多个，后面是图形管线。14 个线程同时建，系统的编译服务把 12 个核占满（原生 arm64，不经 Rosetta）。
      ② 全新编：库平均 290 毫秒、计算管线平均 160 毫秒（都是 13 个线程挤着时的线程时间），一分钟过 1640 个计算管线，8 分钟进度条到 38%，照这个算全新一遍要二十多分钟。
      ③ **系统的着色器缓存有上限，满了就不再收**：按程序标识分文件夹（`getconf DARWIN_USER_CACHE_DIR` 下的 `<标识>/com.apple.metal`），里面库和管线机器码两类文件。
      游戏进程用的那个文件夹停在 4026 MB（库两个文件各约 1060 MB、管线两个 822 和 1059 MB）；没有标识的命令行程序共用的那个停在 4186 MB。
      到了以后再编的不进缓存：第四次里，上一次编过的头 19000 个库不到 2 毫秒，后面的库每个又编 280 毫秒，而它们的管线是快的（管线那类比库晚满三分钟）。
      所以 v5-48「系统已经按源码存了，自己再存一份是多余的一层」只在着色器少的时候成立；v5-60 记的「每次都重编四分之一」也是这个，不是强停的缘故。
      ④ 一个库在缓存里约 100 KB；这款游戏光库就要 5 GB，超过上限；而且同一个标识下所有 Windows 程序共用这 4 GB。翻译器一改，源码变了，以前存的全部作废（第五次从第一个起全是慢的）。
      ⑤ 这台机器没装苹果的离线 Metal 编译器（只有命令行工具），公开接口里也没有把运行时编出来的库存成文件的办法，所以「自己存库」这条路走不通；
      管线机器码可以用公开的 MTLBinaryArchive 自己存，但建管线前仍然要先有库。
    - **改了的**：
      ① 最近编过的 256 个着色器留着（Mac 那一半，键是着色器字节的两个 64 位摘要加长度）。同一个着色器配不同状态反复建管线时不再重翻、重编。
      拿第四次的记录算：只留 256 个就接住 88% 的重复（53596 次），全留只多接 12%，而全留要几个 GB。故意把键弄成一样，比对掉到 70 / 147，抓得到。
      ② 翻译器的一处毛病：只用一次的转换内联时外面多括一层，`(float((int(v1)))) * v2` 被 C++ 当成「转成函数类型再解引用」，编不过（先转整数再转回浮点的截断，游戏里 3 个着色器）。
      整个就是一次调用或转换的表达式不再括。全量 13568 个重翻，13343 个的源码变了，全部重编：编不过的 4 个降到 1 个（剩下的是超过 8 张可读写纹理，已知没做）。
      ③ 离线的两个工具进仓库 `tools/shader-corpus/`（v5-58 反思第六条欠的）：`translate` 全量翻、`compile` 全量交给系统编（能调线程数、建计算管线、绕开缓存），
      `run.sh <着色器文件夹> <输出目录>` 一条命令跑完并按「还不会什么」统计。和草稿工具翻的逐字节一样。现在的底：13568 个里翻得出 13447，缺的 120 个是光线查询、1 个是 WaveMatch。
    - **还没建成的管线**（游戏照样往下走）：光线查询 120 多个；像素着色器输出 float4、渲染目标是 R32_UINT（Metal 不让建，9 个）；8 倍多重采样（苹果 GPU 最多 4 倍，3 个）；
      WaveMatch 1 个；超过 8 张可读写纹理 1 个；带几何、外壳、域着色器的。
    - **下一步怎么走（探路，第 1 次）**：台阶 D 被「每次开都要等十几二十分钟」挡着，不解决它，后面每试一次都要这么久。能动的只有两头：
      一是**不等**：建管线时只记下着色器，立刻答成功，苹果那边的编译放到后台按次序做，画的时候真用到还没编好的才等它（插到队头）。游戏的这一关会一下子过去；
      每次开真正要编的只是用到的那几千个，系统那 4 GB 也只装用得着的。要量：过这一关多久、进不进得了主菜单、头一回用到时卡多久。
      二是**不经 Metal 源码**：DXIL 本来就是 LLVM 的中间码，苹果的库里装的也是，直接转过去就不用苹果的前端编（全新编里占六成多），库也就能自己存。
      这是大改，要先装苹果的离线编译器看它出的东西长什么样（要用户装 Xcode，记进 NEEDS_YOU），放在第一条之后。
  - **v5-62（探路第 1 次就成了：建管线不等苹果的编译，影之刃零两分钟过了 Compiling Shaders，进了主菜单）**：
    - **做了什么**（`base/d3d12/unix/gpu.mm`）：建管线时只做翻译（要拿资源表、输入输出，翻不了当场答错，和以前一样），苹果那边编库、建管线
      放进一条队，后台线程按建的次序做，建管线马上答成功。交命令之前先扫一遍这批命令用到的管线：还没开始建的插到队头、自己也动手建，
      后台在建的就等它。程序放掉的管线不建（队里只拿弱引用）。后台没建成的管线当没有管线：后面的画、算不做、答错（和管线不存在一样）。
      排队时不留翻出来的源码（一个一百多 KB），只留一份着色器字节，轮到了再翻一遍（平均 4.5 毫秒）。
      默认开，后台线程数取 CPU 核数的一半；`KEAINIE_D3D12_LATER_PIPELINES` 能改，0 是只在用到时建，-1 是和以前一样当场编完。
    - **游戏里量到的**（系统的着色器缓存还是满的，所以每个都是全新编）：第一次开 10 分钟、8 个后台线程：80 秒里六万一千多次建管线全答完
      （以前十四个线程等着编，8 分钟才到 38%），截图 120 秒时 Compiling Shaders 100%；后台在 132 秒编完它要的（库 4263 个、计算管线 2110、
      渲染管线 4337），后面停在一个等按键的页面上，什么都不编。第二次开 15 分钟：4 分半过了这一关和光敏警告、到了第一次开才有的亮度校准，
      用只发给游戏进程的按键（不经最前面的程序，`CGEvent` 的 `postToPid`）按三下 Space 照默认值确认，**进了主菜单**（New Game、Settings、
      Bonus Collection、Quit Game，截图发了用户）。交命令前等管线一共 36 次、合计 0.9 秒，中位 5 毫秒、最长 183 毫秒，超过 100 毫秒的 3 次。
      GPU 命令没做成 0 次，停完不留编译服务、进程都收回、GPU 好。
    - **比对**：不开后台（-1）、只在用到时建（0）、4 个、8 个后台线程都是 `D3D12 147 / 147`，8 个和 0 个轮流连跑 8 遍都过。
      故意弄坏两处都抓到：交命令前不等（106 / 147）、后台建好了不交回管线（124 / 147）。
    - **主菜单还差的**：背景是黑的（真 Windows 上是什么还不知道）。这时候还没建成的管线：光线查询（形状 16 和第 178 到 180 号操作）约 130 个、
      一个用 165、166 号操作的；桩报的没做：`ClearUnorderedAccessViewUint`、`DiscardResource`、`SetResidencyPriority`、`GetLastPresentCount`、
      带几何外壳域着色器的管线。
  - **v5-63（主菜单的背景是一段视频，黑是因为 D3D11 建不出来；点 New Game 进到加载画面，卡在几何着色器）**：
    - **先补看不见的地方**：命令串里哪条画、算没做成，以前只把最后一条的命令号放在答案里、Windows 那一半没人看。
      现在每条都带原因（没有管线、哪个资源找不到、为什么找不到），每种原因头一回、以后每满 1000 条记进调用记录。
      第一次加的时候用了 `%llu`，`wvsprintfA` 不认，参数错位，`%s` 读到数当地址，游戏开到 5 分钟崩了；改成 32 位，流程第 9 条的又一例。
    - **主菜单那一帧没做的只有两种，每帧都有**（4 分钟攒到一万七千多条）：一是计算着色器声明了空间 999 的根 UAV（引擎的诊断缓冲），
      程序把根描述符设成 0；二是没有渲染目标的画（像素着色器只往可读写缓冲写）。真 Windows 上这两种照做。
      更糟的是我们在一条没做成以后**整串都停**，后面的命令全丢。
    - **标准先有**：`unset.hlsl`（顶点、像素、只写 UAV 的像素、计算四个入口）在 CI 的真 Windows 上用 dxc 编；探针加 `unset_*` 四行：
      根描述符设成 0、描述符表指向没写过的一格、着色器这一回不碰，画出来的颜色、没有渲染目标时画了几个像素（4x4 视口是 16）、
      计算写的数。真 Windows 答的和改完的我们一字不差，`ours.sh` **151 / 151**。
    - **改了的**：找不到的资源拿全 0 的替身顶上（缓冲、按形状和分量类型的纹理、类型缓冲、采样器），以前整个画、算不做；
      没有渲染目标时按视口大小开不带附件的渲染过程（`renderTargetWidth`、`defaultRasterSampleCount`）；一条没做成只跳过这一条。
      故意弄坏抓到三处（算不用替身 150、画不用替身 149、没有渲染目标就不画 150）；「一条没做成整串停」抓不到：补完以后探针里没有做不成的命令了，
      只有我们自己还不支持的东西才会碰到，记在这里。
    - **游戏里**：改完以后主菜单那一帧一条没做的命令都没有了，背景**还是黑的**。原因在 Wine 日志里：背景是一段视频，
      虚幻的视频播放器要建一个 D3D11 设备来解码，`D3D11CreateDevice` 答 0x80070057，借来的 DXMT 说 `Not a DXMT adapter`
      （它只认自己的 dxgi 适配器，我们的 dxgi 是自己写的）；游戏自己的诊断行写着 menu-video-failed。
      按 Space 点 New Game、默认难度，画出了进一局前的加载画面（截图对），然后建一个带几何着色器的图形管线，我们答没做（0x80004001），
      虚幻把建管线失败当致命错误，退出码 1。那一回建不成的管线 480 个**全带几何着色器**，几何着色器 16 种，其中一种用了 415 次。
      游戏存下来的着色器里一个几何着色器都没有：带几何着色器的管线在存之前就答没做了。
  - **v5-64（几何着色器用网格着色器做成了；进一局把 GPU 卡死两次、用户重启两次，查到元凶是没清的计数缓冲）**：
    `ours.sh` **162 / 162**，和真 Windows 一字不差，连跑 8 遍都过，后台线程 -1、0、默认三种都对。
    - **几何着色器**（这一类以前一律答没做）：带几何着色器的管线，顶点、几何着色器各翻成普通函数（`kdxil::Options.function`，放进命名空间 kvs、kgs），
      `kdxil::mesh_entry` 拼成一个 Metal 的网格着色器：一个线程组管一个输入图元的一个几何实例，组里自己按索引从顶点缓冲读顶点（按 DXGI 格式拆字节）、
      调顶点着色器、按语义把输出接到几何着色器的输入、调几何着色器，发出来的三角形条带拆成三角形。层号、视口号放每个图元上。
      顶点缓冲在 16 到 27 号槽、索引 28、画的参数 29。读顶点、读索引过了视图的界答 0（D3D 的输入装配就是这样，探针 `gs_bounds`）。
      间接画带几何着色器的管线还没做（答失败并进调用记录）；外壳、域着色器照旧答没做。游戏的 16 种几何着色器离线都能翻、能编。
    - **按层画到哪里**（探针 `layers_` 六行）：渲染目标视图、深度视图看几层（三维纹理是几片）从 Windows 那一半带过来，渲染过程按它开；
      三维纹理的视图从第几片起用 `depthPlane`；清的时候视图里每一层都清；层号过了界画到视图的头一层，而像素着色器读到的还是几何着色器写的原数
      （所以像素着色器读的层号改从网格着色器每个图元带的 `klayer` 拿，不拿光栅化用的那个）。以前三维纹理一律当 1 片，着色器往第 47 片写。
    - **故意弄坏**：不读索引 154、实例号总是 0 154、图元号总是 0 154、不管输入项的偏移 152、断条带不做 154、顶点缓冲的零头不给 153（这六个是 155 行时测的）；
      三维视图只算 1 片 160 / 162、像素着色器读夹过的层号 159 / 162、数组视图不管从第几层起 161 / 162。**不夹层号**这一处不敢弄坏（会卡 GPU），
      清每一层、深度视图的层数这两处现有的题抓不到（纹理建出来就是 0；过界的那个实例深度比较本来就不过），记着。
    - **进一局把 GPU 卡死**（会把机器弄坏的毛病，插队）：带几何着色器的管线建成以后游戏不再退出，进到一局前的加载画面，然后渲染线程 120 秒没动静，
      GPU 上有一个命令缓冲永远做不完；游戏进程卡在退出里（内核栈停在 GPU 驱动），系统的窗口服务跟着看门狗超时，整台机器卡死，用户重启了两次。
      头一回猜是往不存在的层写（那是真毛病，上面修了），修完照卡。**猜不中就加记录**：`KEAINIE_D3D12_SUBMIT_LOG=<文件>` 每个命令缓冲交之前记一行（刷盘）、
      做完记一行；旁边放一个同名加 `.split` 的文件就一条画、算、间接各交一个命令缓冲，记下着色器的名字（字节的 FNV-1a，和 `KEAINIE_D3D12_DUMP` 存的文件名一样）
      和大小，间接的参数先读出来记下，间接算的个数超过 65535 的跳过。`KEAINIE_D3D12_DUMP_WANT=<名字,名字>` 只存点了名的着色器。
      草稿 `v64/stall.py` 盯着这份记录，哪个交出去 10 到 15 秒没做完就打出那一行、停掉游戏：套上它以后卡了四回，机器一回没死，GPU 自检都是好的。
    - **查到的**：卡住的命令缓冲里一个网格画都没有。先卡的是间接算（ExecuteIndirect 的 Dispatch）：线程组个数是前一个着色器（1 组、每组 5 个线程，
      `7a87b1bb7fe4d781`）算出来写进缓冲的，读出来是 22369622 这一类的数（874 次，别的是 0、1、5）；把离谱的跳过以后，卡在一次只有 5 组的间接算
      （`82382888f427ce81`），是着色器自己转不出来。两处都像读了没清的计数：`ClearUnorderedAccessViewUint` 我们一直是空桩（调用记录每次都有这一行「没做」）。
      下一轮先做它。那 6 个着色器存在本机 kdump 里（不进仓库）。
    - 草稿 `v64/fresh.sh`：游戏被停掉以后 Wine 里留着「已经开着一份」，下一次开只弹这个框；每次开游戏前把自己开的游戏、后台 Steam 停掉，
      关掉 steam 环境的 wineserver 再开。没开游戏时 `ioreg` 里的 GPU 占用也常是 100%（别的程序在用），不能当「卡住」的信号。
  - **v5-65（清可读写视图做了，影之刃零进到一局、开场过场动画画出来了；库里自带「GPU 卡住」的保险）**：
    `ours.sh` **182 / 182**，和真 Windows 一字不差，连跑 8 遍都过；`hang.sh`（新）4 / 4。
    - **清可读写视图**（`ClearUnorderedAccessViewUint`、`ClearUnorderedAccessViewFloat`，以前是空桩）。标准先有：探针加 `uavclear_` 20 行
      （缓冲 11 种、纹理 9 种，资源先填成 0xEE 再清，看清到哪里、写进去什么字节）。**真 Windows 答的**：
      整数的清法不换格式，照各分量的位数取低位（0x1ff 清进 8 位是 ff），用在浮点、归一化格式上也是照搬这些位（0x3f800000 清进 R32_FLOAT 读出来是 1.0）；
      结构缓冲只用头一个数；浮点的清法照格式换（归一化的夹到 0～1，半精度、R11G11B10 都对）；只清视图看到的那一段缓冲、那一级 mip、那几层；
      三维纹理的视图给了从第几片起、几片，就只清这几片；矩形在每一片上都生效。**无类型的原始缓冲（R32_TYPELESS 带 RAW）问不了**：CI 的真 Windows（WARP）清它时自己崩。
    - **做法**：缓冲在 CPU 上拼出一格的字节（分量几位、哪一种数从 DXGI 的名字读出来，不另外维护表），每个字节都一样又对齐的（清成 0 是最常见的）用 Metal 的填充，
      别的铺进一块临时缓冲再拷。纹理交给一个小计算着色器写（一维、一维数组、二维、二维数组、三维五种形状，浮点、无符号、有符号三种数，用到才编），
      格式怎么存由 Metal 换；整数的清法用在浮点类格式上，先算出这些位是哪个数再写。三维视图看哪几片借描述符那一格的 offset、size 带过去。
      `DiscardResource` 照文档是提示，什么都不做（内容留着也对）。
    - **故意弄坏**：缓冲不管从哪起 173 / 182、整数的清法在归一化格式上当浮点换 181、三维不管从第几片起 181、三维不管几片 181、不管矩形 180、
      一格超过 4 字节的只铺前 4 字节 180、清成 0 那条路不清 181、结构缓冲不用头一个数 181、归一化不夹 181、清纹理不管分量的位数 181，十处都抓到。
      抓不到、记着：半精度凑整（题里的数都能正好表示）；数组视图只有一层的题分不出「层号写死成 0」（要一道看两层的）。
    - **游戏里**：进一局不再卡在加载画面。开场过场动画在我们自己的 D3D12 → Metal 上画出来了（人物特写、雨、字幕），接着**进了关卡**：
      主角站在场景里，山、水、荷叶、竹子都画出来了，**用户亲手试了能走动**（截图发了用户）。画面还很乱：有的视角出现巨大的错三角形、水面有黑方块，
      用户的原话是「从一些特定的角度看会有比较贴近游戏的画面」。最后两遍在关卡里各跑了 390 秒、300 秒，到时间正常收掉，没有卡，GPU 好。
      头一遍（只有清视图的版本）进一局约 80 秒时有一个只有 22 条带索引画的命令缓冲 15 秒没做完、被外面的看门狗停了，后面三遍没再出现，原因没查到，记着。
      **量到的**（`Present` 每 600 帧往调用记录记一行用时，新加的）：加载画面和主菜单稳在 60 帧/秒（600 帧正好 10.0 秒，是被限住的）；
      关卡里站着不动约 31 帧/秒（600 帧 19.3～19.7 秒），游戏进程占 2.6～3.1 个核、内存 11 GB，窗口 1280×720。
      这个数是开着交完记录（每个命令缓冲写一行并刷盘）量的，画面也还不对，只当起点，不算台阶 E 的验收。
      **画面乱的头号线索**：调用记录里关卡这几分钟「命令没做」九万多条，绝大多数是同一种——设顶点缓冲时地址不在我们认得的任何缓冲里，
      这一槽就留着上一回的缓冲，后面的画拿错的顶点去画（正好对得上「巨大的错三角形」）。加了一处诊断：头 20 回把槽号、地址、长度和它前面最近的缓冲打进运行时日志。
      其次是「算：没有计算管线」：光线查询的 120 个计算管线、12 个像素管线没建成（dx.op 178～184、形状 16 的资源），还有一个 WaveMatch。
      顺手量到：这台机器 1.96 亿个线程组的小计算 0.3 秒做完，所以上一轮那个「两千多万组」本身不是卡死的原因，是每组里的活重（读了乱的计数在里面转）。
    - **GPU 卡住的保险（进了库，默认开）**：交出去的命令缓冲排在最前面 `KEAINIE_D3D12_HANG_SECONDS` 秒（默认 20，0 是关）没做完，就不再往 GPU 交，等着的都放行，
      `GetDeviceRemovedReason` 答 `DXGI_ERROR_DEVICE_HUNG`、`Present` 答 `DXGI_ERROR_DEVICE_REMOVED`、围栏走到 UINT64_MAX（文档写的设备没了的样子）；
      再过 `KEAINIE_D3D12_HANG_EXIT_SECONDS` 秒（默认 10，0 是不管）进程还在，就把自己停掉——Metal 没有撤回命令的办法，进程没了系统才把 GPU 收回来。
      凭什么：Windows 上 GPU 没反应是系统两秒重置、程序拿到设备挂起；我们这边没人管，程序接着一帧帧往后排，窗口服务跟着卡死，上一轮用户重启了两次。
      默认 20 秒凭的是：外面的看门狗设 10 秒时在游戏启动那一段误报过一次（那一回真有命令缓冲 10 秒多才做完），15 秒没再误报。
      这个没有真 Windows 的答案可比，本机测：`tools/d3d12-probe/hang.sh`（探针 `--long` 交一个约 3 秒做得完的大计算）四种情形——默认门槛不误报、
      门槛 0.5 秒就放行并报挂起且后面的不再交、赖着不走的被停掉、门槛 0 是关。故意弄坏三处都抓到（等着的不放行 2 / 4、不停进程 3 / 4、卡住以后照样交 3 / 4）。
      **头一版自己有毛病**：先读钟、再读「从什么时候起排在最前面」，中间正好做完一个，一减成了天文数字，游戏启动 39 秒时误报了一次
      （「第 11396 个命令缓冲 18446744073.7 秒没做完」）。改成先读后者再读钟，并且再核对一遍没有新做完的。这个竞争探针测不出来（要上万次提交才撞上一次），记着。
      那一次误报顺带验证了整条链：虚幻打出 `GPU crash detected: Device 0 Removed: DXGI_ERROR_DEVICE_HUNG`，5 秒没退被我们停掉，GPU 是好的。
    - 外面的看门狗进了仓库：`python3 -I tools/gpu-health/stall.py <交完记录> <秒> <进程样式>...`，哪个命令缓冲交出去这么久没做完就停掉点了名的进程、退出码 3
      （自测过：造一份「交了不完」的记录，被盯的进程被停；都做完时不报）。它是库里那道保险外面的第二道，不靠被盯的进程自己还能动。
    - 交完记录（`KEAINIE_D3D12_SUBMIT_LOG`）每个命令缓冲多记两样：最大的一条画（过一百万个顶点才记，带着色器名字）、最大的一条算（过一百万组才记）。
    - 出题脚本的毛病：刚推上去马上触发 CI，有一回 CI 用的还是上一个提交，答案里没有新题。草稿 `v65/ask.sh` 改成等几秒再触发、核对那次运行的提交号。
      真 Windows 自己会崩的题：一种一个命令列表分开问，崩在哪一种一眼看得出，别的照样有答案。
    - 草稿 `v64/fresh.sh` 按名字停自己开的进程：自己的查看命令里也别出现它认的那几个名字（这一轮一条 `sleep` 因为带着 Steam 进程的名字被一起停了，写成 `AGEN[T]`）。
  - **复盘（v5-60～65，六轮）**：① 对照目标没歪：这六轮从「游戏停掉留下编译服务」一路做到影之刃零在自己写的 D3D12 上画出关卡里的过场动画，每一处都按一类修
    （时间戳采样、后台建管线、替身资源、几何着色器、按层画、清可读写视图），代码里没有认游戏名；会弄坏机器的毛病两回都插队做了，第二回把保险放进了库。
    ② 哪里慢：GPU 卡死头一回是猜的（白搭用户一次重启），有了交完记录和一条一交以后一轮就查到；出题一来一回两三分钟不慢，慢的是每次进游戏 5 分钟。
    ③ 下一步：查关卡里那条做不完的画，进到能操作的地方就量帧率进记分牌（台阶 E）；主线已经欠了几轮，B122、B123 排在这之后。
  - **v5-66（顶点缓冲视图落在边上照真 Windows 读 0；探针 188 / 188）**：
    - **查到的**：关卡里九万多条设顶点缓冲没做成，数打出来是同一种：起点在一个 32 字节缓冲末尾往后 0x20～0x2c、长 4～16、步长 0。
      我们找不到这个地址就跳过这一条，第 1 槽留着上一回的缓冲，后面的画拿错的数据去画。
    - **标准先有**：探针加 `vbedge_` 6 行（三角形着色器的颜色从第 1 槽、步长 0 读；先把这一槽设成白色的缓冲再设成要考的那个，盖满 4x4 读中间一个像素）：
      起点 0 长 16、起点在缓冲末尾、视图跨出末尾而元素本身在里面、视图比一个元素短、解开、地址 0。
      **真 Windows 答的**：起点在缓冲末尾以后、视图比一个元素短，读出来都是 0（像素全 0）；跨出末尾而元素在里面的照常读。我们以前答白色（留着上一个）和照常读出颜色。
    - **改了**：槽没设、地址不在哪个缓冲里、视图装不下一个顶点要读的那几项（建管线时按输入布局算出每槽要读到第几个字节），都绑一块全 0 的小缓冲、步长 0。
      地址找不到不再算没做成。故意弄坏两处都抓到（找不到时不重绑 187、不比视图够不够一个顶点 187）。
      还没管的：步长不是 0、视图装得下前几个顶点、后面的顶点读过界——Metal 按顶点描述读缓冲不查界，要把读顶点挪进着色器里（像几何着色器那条路）才做得到，等画面看得出是它再做。
    - **游戏里还没看到效果**：用户玩过以后主菜单多了 CONTINUE，我按两下 Space 没进关卡；高亮一直被拉回 QUIT GAME（像是真鼠标停在那一项上，悬停会抢选中）。
      试过只发给游戏进程的方向键（不动）、W 键（动一下又回去）、发给进程的鼠标移动事件（Wine 读的是真鼠标的位置，没用）。没去动用户的真鼠标。
      **下一轮进游戏前先看主菜单的截图，高亮在哪再按**；在 CONTINUE 上按 Space 是读用户的存档进关卡（不新开存档）。
    - **两样顺手的**：① 见过两回（run13、run16）进关卡不到一分钟游戏不再交命令、Wine 报一个线程等锁超时（那行字写着 60 sec，其实等了 5 秒就打头一次，v5-70 更正）、游戏自己退出（退出码 5），
      另两回跑了五六分钟没事。原因没查到；盯游戏的草稿 `v66/watch.sh` 改成一见到等锁超时就 `sample` 游戏进程，下回出现就有线程快照。
      ② 计算着色器用了超过 8 张可读写纹理（游戏里一个计算管线因此编不过）：查到这个上限只管直接绑在函数上的，放进参数缓冲（Tier 2）就没这么小的限制
      （出处：[苹果开发者论坛 707619](https://developer.apple.com/forums/thread/707619)、[MTLArgumentBuffersTier](https://developer.apple.com/documentation/metal/mtlargumentbufferstier/tier2)）。
    - 用户 2026-12-21 说可以随时上网查最新资料，留出处和鸣谢、注意许可证（原有底线不变）。用户报的 Steam 标签闪黑记成 BACKLOG B124。
  - **v5-67（顶点号不算起始顶点和基础顶点；可读写纹理不再限 8 张；探针 199 / 199）**：
    - **先进关卡看 v5-66 的效果**：设顶点缓冲没做成的一条都没有了，但竹叶、地面的大三角形还在，说明那不是主因。没做成的命令只剩一种、每帧都有：
      一个计算着色器用了 13 张可读写纹理（每张做原子「或」），Metal 编不过。不是光线查询。这一局 410 秒没卡，没有等锁超时，约 37.5 帧/秒（开着记录量的）。
    - **可读写纹理超过 8 张**：第 9 张起放进参数缓冲（和第 16 个以后的采样器同一个，`Resource::more` 是第几项）。
      探针加 `rw10`（10 张，一半原子「或」、一半读了再写），真 Windows 答的和我们一字不差；以前管线答成功、算完纹理一个数没变。
    - **顶点号**：着色器里的 `SV_VertexID`，真 Windows 答**不算**起始顶点、也**不算**基础顶点（索引 10、基础顶点 100，读到 10）；我们以前照 Metal 答 110。
      翻译器里那条「和 Metal 一样」的注释是 2026-12-19（2254303）自己假设的，题全从第 0 个顶点画起，从来没考到。凡是自己按顶点号取顶点数据的程序都会错。
      改了普通的画、间接画、带几何着色器的三条路；探针加 `ids_` 9 行（起始顶点、正负基础顶点、起始实例，直接、间接、几何着色器各问一遍）。
    - 故意弄坏 5 处都抓到。游戏存下来的 14009 个着色器全部重翻，13860 个能编的只有 14 个编不过：是配几何着色器用的顶点着色器，没有位置输出，单独编不了，拼进网格着色器就行。
  - **v5-68（真当整数是 -1、不是 1，关卡里满屏的大三角形就是它；叠着放的缓冲按堆认地址；像素着色器的 w 不再给倒数；探针 240 / 240）**：
    - **大三角形的元凶**：DXIL 里一位的数带符号扩展（LLVM 语言手册的 `sext`、`sitofp`），真是 -1、-1.0；翻译器一律给 1。虚幻的几何簇把贴图坐标的负数按反码存，
      解的时候拿「真扩成的 -1」去异或，我们只翻了最低一位。竹子把枝条的支点打包在贴图坐标里，风一吹就从错的支点转，拉成大三角形。
      存下来的 14110 个着色器里 **2795 个**用到了（五分之一，光照、裁剪的计算着色器也在里面）。探针 `cast_` 8 行，改之前凡是真的 5 行全错。
    - **游戏里的结果**：影之刃零第一关开场位置，没藏任何东西，木板路、竹林、绳子栏杆、人物都对，走几步、转身也对，「命令没做」一条没有。
      帧率（最高画质、2560×1440、开着交完记录）约 15.7 帧/秒，GPU 占 98%，瓶颈在 GPU。以前量的 37.5 不能比：错的大三角形把后面的景全挡住了，GPU 省了活
      （同一个 dll 只把那几个大三角形藏掉，速度就减半）。按堆认地址和按缓冲认，当场来回切着量，一帧不差。
    - **怎么定位的**：不猜了，造了个跑着的时候能问的工具。交完记录旁边放同名加 `.ctl` 的文件，写 `hide <着色器名字>` 就藏掉用到它的画，`list` 把一帧里的画、算列出来
      （每次显示一帧看一眼文件变没变）。一帧 1014 条画、算，101 种间接画的顶点着色器，一个一个放出来截图比，一局之内缩到 5 个，都带风的位移；读其中一个的翻译就看见了。
      **教训**：三轮都在猜是哪一类毛病，造这个工具只花了半小时。画面错先二分到着色器，再读。打分别只看「离坏图多远」：木板路多画出来也算「变了」，差点冤枉一个对的，得看图。
    - **排除了的**：有顶点在摄像机背后的三角形（深度裁剪开、关，剔正面、反面），探针 `behind_`、`unclipped_`、`back_`、`front_` 12 行，本来就和真 Windows 一样。
    - **怎么找到的**：顶点号那个坑是「自己假设、没考过」，就专门派四路照公开规范审一遍这一层（着色器运算、资源读写、顶点到像素、命令和同步），
      每一路再有一个反着查的。报了 61 条，反着查以后站得住的 53 条（清单在本机草稿 `v68/audit.json`）。两路各自独立指到同一处，就是下面第一条。
    - **更正 v5-66**：那九万多条设顶点缓冲没做成，不是起点落在缓冲末尾以后。日志里每条的偏移加长度都正好是 48：那里本来有个 48 字节的缓冲，
      同一处后来又放了个 32 字节的，我们按起点只记得住后建的，大的后半截就找不到。v5-66 改成读 0、不再报，等于把错藏起来了。
      （照真 Windows 读 0 那几行答案本身没错，考的是真的过界。）**教训**：把「没做成」改成「安静地答默认值」之前，先证明程序真的就是要这个默认值。
    - **叠着放**：同一段堆里可以叠着放几个缓冲（文档：Memory Aliasing and Data Inheritance）。现在每个堆建一个从头盖到尾的缓冲，堆里的地址都按堆认；
      顶点、索引、根常量、根只读缓冲四条路一起好。探针 `overlap_` 4 行（同一起点、小的在中间、小的建完放掉）：以前四条路全错，一个像素都不画。
    - **`SV_Position.w`**：像素着色器读到的，D3D 是裁剪空间的 w，Metal 给 1/w。游戏 6326 个像素着色器里 3234 个读它（当线性深度用）。探针 `posw_` 2 行。
    - 顺手的三处：重复设同一个根签名不清根参数（`root_twice`）；无符号整数除以 0，商和余数都是全 1；单精度转半精度向 0 舍、放不下的是 65504（`math_` 8 行）。
    - **排除了的**：Metal 默认的快速数学。位置里有写死的 NaN、w 是 NaN、加无穷，三角形都不画；NaN 的判断、夹取、最大最小，和真 Windows 一样（`poison_` 5 行、`math_`）。
    - 顺手修了看门狗 `guard.sh`：自己被提前停掉时不收走它开的日志监听，攒了 8 个一直在转。
    - 故意弄坏 8 处都抓到（「截成一位取最低位」现在的题考不到，记着）；游戏存的着色器两次重翻，变了的 3835 个和 2812 个没有新的编不过。
  - **v5-92（主线：Steam 顶上的菜单不闪黑了，随 k8 发布；`tools/first-frame` 16 / 16，旧运行时 3 / 16）**：
    - **毛病在哪**：菜单每弹一次都是新窗口、新交换链。Wine 的 Mac 窗口层给 Metal 那一层垫了黑底，又在建好那一层的时候就当窗口画过了，于是第一张画面到之前先是一块黑、再是一块灰。DXMT、Vulkan、我们自己的 D3D12 都走这一层，修一处三家都好。
    - **先问真 Windows**：一个小程序在 CI 的真 Windows 上照各种次序开窗口、建交换链、画，每毫秒读一次屏幕上那一点的颜色。答案：第一张画面到之前看见的是 GDI 画过的，什么都没画过就透出底下的窗口。
    - **补丁 `patches/wine/0013-…`**：去掉黑底；头一张真上了屏的画面才算画过；在 0×0 的窗口上交的画面（Chromium 收菜单时就交一张 64×64 的黑画面）不拉大给人看；窗口还没画过时垫一层看不出的底，免得点击穿到后面的程序。
    - **真 Steam 录屏**（离线留着的登录，光标在三个标签之间来回划 12 次，只录 Steam 自己的窗口）：旧的闪 8 次，每次 17 到 50 毫秒；新的 2 次，都是某个菜单这辈子头一回弹出来，那张黑的是 Chromium 自己交的整张画面，真 Windows 上先交黑的、再显示窗口也照样看见黑的。
      D3D11、Vulkan、OpenGL、我们自己的 D3D12 各开两个 bgfx 示例，画面都对，窗口都不透明。
    - **走过的弯路**：头两版改在 DXMT 里，小程序上好了，真 Steam 还闪，才看出要改的是底下那一层；`KEAINIE_WINE` 指新运行时没生效，环境绑死了运行时的名字，那几趟全作废，后来装了一份改了名的副本；一度认定闪的是那张 64×64 的黑画面，给几种来源各染一种颜色才分清。
    - 请人只读审了一遍，都改了。补丁里 3 处：画面拿了没交，留着的引用没人放（改成弱引用）；没画过的窗口点击穿过去（量过：全透明的穿过去，千分之一的不透明度就接得住）；从 0×0 变大先变灰。
      检查脚本里 11 处，要紧的：几回的颜色并在一起比，三回里错两回也算对；录晚了照样判对；在 UTF-8 的终端里跑一种就退出（bash 3.2 把变量后面的全角冒号当成变量名）。
    - 快慢（v5-93 补量，k8 的正式包对 k7，交替着跑）：不开窗口的 bgfx 1614 对 1607 帧，每帧处理器 1.393 对 1.401 毫秒。发布以前同一份源码编的测试版：开着窗口的 11409～12400 对 11564～12439 帧；热启动都是 0.13 秒；四种图形接口（D3D11、OpenGL、Vulkan、自己写的 D3D12）各开两个示例，画面都对。没变慢，k8 设成默认运行时。
    - 故意弄坏 8 处，抓到 6 处。另外 2 处看不出差别：最小化的窗口系统压着「上屏了」的通知不发，藏不藏一个样；交了画面不报「画过了」，窗口一直算透明的，画面看着一样，只是系统合成多一道。
    - 收了又退回去的一条：带 `WS_EX_NOREDIRECTIONBITMAP` 的窗口 GDI 画的不显示，照真 Windows 改过 wineserver，小程序上都对。没收，缘由在 BACKLOG B130。
    - **补上一版漏的**：v5-91 说故意弄坏新加 26 处、抓到 25 处，其实有 3 处当时没跑（视图身上挂的视图不还、没有分支的着色器不看、视口变大不断开）。这一轮补跑了，3 处都抓到，那个数是对的。
  - **v5-91（第三批考题 Godot 画对了：20 步里 15 步和真 Windows 只差 0.02 以内，其余 5 步不比它走 Vulkan 差；`ours.sh` 2396 / 2396，Mac 原生那套 2392 / 2392，七种跑法各连跑 8 遍一样）**：
    - **为什么拿 Godot**：影之刃零、bgfx 的着色器都是微软编译器出的，Godot 的是 Mesa 出的，写法不一样。考出来三样不会的、一样苹果编译器的毛病，每一样都先问真 Windows 再改。
    - **三样不会的**：取位、插位、答两半的乘除；描述符是一张的、着色器声明成数组（或反过来）；多重采样的标准位置那一档。补上以后天空的环境光、多重采样都对了。
    - **苹果的着色器编译器会丢常数表的后半截**：先清零、再一格一格填常数、按动态下标读，表大了后面几十格读出来是 0。全局光照因此差 0.33，看最终的图看不出是哪一步；换成引擎自己带的中间图，那一步差 59，再用替换着色器二分了二十来回。
      现在填好的常数直接写进初值，没人再写的整张放到程序级（`find_tables`）。
    - **标准换得更硬了**：CI 上的真 Windows 能直接跑整个 Godot 出图（`tools/godot-bench/windows.sh`），不用再拿 Vulkan 猜。24 盏灯那步我们 0.00，Vulkan 反而差 0.02。
    - **提交前请人只读审，挑出 6 条都是真的**：换了形状的视图挂在视图上，资源放掉只清头一层，几层的阴影贴图放掉以后内存永远不还（新题 `freed_layers`，改以前答 0）；没有分支的着色器漏了常数表那一步；坏着色器能把译文撑到几百 MB；等等。
    - **整套检查又抓到一处一直在漏的**：调进来的是 Windows 程序的线程，没有苹果的自动释放池，程序放掉的缓冲要到线程退出才真还（新题 `freed_buffers`，真 Windows 还了，我们改以前没还）。现在每个入口自己带池子，快慢没变。
      `mac.sh` 平常就开着 `OBJC_DEBUG_MISSING_POOLS=YES`，再漏就算不过。
    - 影之刃零存下来的 54949 个着色器重翻，54919 个一字不差，30 个变了、都编得过。故意弄坏新加 26 处，抓到 25 处，另外 1 处写了缘由。
    - **影之刃零核对**（和左殇真打，边跑边快速转视角、同时攻击、跳，各两遍 30 秒）：43.5、44.1 帧，显卡每帧 22.6～23.0 毫秒；上一版在同样条件下 42.7、42.8 帧，23.3 毫秒。
      比 v5-90 的 57～59 帧低，是因为这回显示器没接着，系统给的是 1080p 的虚拟屏，游戏自己把内部画面从 856×480 提到 1280×720，像素是 2.2 倍。画面对，内存 10 GB。
    - 知道还差的：采样点全在正中的那一档照标准位置画；别家编译器还可能用到的指令（按顶点取属性、`WaveMatch` 这些）没补，用到会照实说没做。
  - **v5-89（引擎一开门常碰的几样：管线库、管线自带的缓存、一次等几条围栏、把根签名读回来、交换链的几个问法；`ours.sh` 2301 / 2301，Mac 原生那套 2297 / 2297，七种跑法各连跑 8 遍一样）**：
    - 以前这些一律答没做，拿它们当必备的引擎一开门就停，或者每回开机都重编。先问的真 Windows，新题 68 行。
    - **管线库里不放编好的东西**：我们自己本来就存在盘上，交给程序的只有名字和「照什么建的」。哪几格改了就不认，一格一格问了真 Windows：头一版把关着的混合、深度、模板里填的数也算进去，又漏了多重采样那几格，两头都改了。
    - **程序交回来的字节什么样都可能**：新加 `bytes.sh`，乱改了重新盖章再喂，开着内存检查跑 30 万回。请人只读审挑出一条它抓不到的：条数写少了照收，后面几条悄悄没了；修了，也进了这个检查。
    - 影之刃零开门没用管线库，进关卡打一局和以前一样：头一遍 58.3 帧，停顿 3 次、共 0.27 秒（着色器都存过了），平常显卡每帧 14 到 15 毫秒。
    - 故意弄坏新加 25 处，抓到 24 处，另外 1 处答案一样、写了缘由。
    - 查「再省显卡时间」时的一条假线索，记下来免得再走：一张 54×30 的小画布每帧要 1.4 毫秒，看着像苹果按 32×32 分工、两个核心在干。单独量只要 0.04 毫秒，它是排上了队、等旁边那个 2560×1440 的全屏计算让出核心，
      账全算到了先开始的头上。叠着跑的要平摊，平摊以后一帧里没有哪一样超过 1 毫秒。
  - **v5-90（和左殇真打不卡了，新招式头一回的停顿短了一大半；`ours.sh` 2237 / 2237，Mac 原生那套 2233 / 2233，七种跑法各连跑 8 遍一样）**：
    - **用户说「这场战斗还是有点卡」**。同一场、同样的打法（边跑边快速转视角、同时左键攻击、空格跳）量：v5-88 是 45.7 到 46.8 帧，显卡每帧 19 到 21 毫秒。现在 57 到 59 帧，显卡每帧 15 到 17 毫秒，平常最长间隔 33 毫秒。
    - **显卡那头**：最贵的几个着色器把常量缓冲整块抄进局部数组再读，Metal 真的给每个线程留一份。翻译时认出这种抄法，直接读常量缓冲，显卡每帧少 3 到 4 毫秒，帧数大半是这一样来的。
      题 12 行（`copied_`）：一处来源、两处来源、抄完又改、从描述符堆里取、老字节码，头一遍就和真 Windows 一样。以为会省的两样都没省：精确算式、隔断，来回换着量几乎不花钱。
    - **处理器那头**：同一个库两局帧率不一样，查下去是诊断开关把「分给几条线程编」关掉了，关掉的反而快。给每道手续记账（ctl 的 `cost`）才看出来在抢锁。锁换了，平时改成当场编，跟不上才分。
    - **停顿**：一套招式头一回出，引擎当场建 200 来条管线，时间几乎全花在苹果编着色器库上。光声明一种贴图类型就要 50 毫秒，按老一点的语言版本只要 11。照每个着色器真正用到的报版本，顶点、像素两份一起编。
      同一套「换着出招、当系统没存过」的打法，两遍合起来：以前停 17 次、共 4.2 秒，现在 7 次、共 1.2 秒，最长 0.3 秒。
    - **存盘还有一处老毛病**：一口气预建的那批占满了上限的一半，总数却没满，就永远不腾，以后哪一局预建的都存不进、每局重编。换着色语言版本正好会撞上。先补题（只错这一条），再改成单独腾。
    - 5.4 万个着色器按新版本全部重翻重编，编不过的还是那 14 个。故意弄坏 16 处，抓到 13 处，另外 3 处出不了题、写了缘由（提交说明和 STATUS 里写成 15 处、12 处，数错了）。
    - 提交前请人只读审，挑出来的都改了，要紧的两条：抄来的数组认得太宽（抄的圈在 if 里、只抄一部分的也认，换成直接读就会碰到程序本来不碰的地方，显卡可能缺页），收紧成「读以前一定已经整个抄满了」才认，影之刃零的一万二千多个数组一个没丢；
      「分不分线程」的账是全进程一本、按墙上时间算，两条队列一起来会算倒、编的途中停一下会当成忙，改成每条线程各记各的、按处理器时间算。锁没挑出错。
    - 知道还差的：显卡每帧 15 到 16.5 毫秒，刚压在 60 帧的线上，重的场面还会掉一两帧；换了语言版本，着色器存盘的名字全变，更新后头一次开要重编一遍，旧的靠「先丢最久没用的」换掉；那一局刚进关卡的半分钟后台还在编，停顿多（第 113 局 14 次、共 3 秒）。
  - **v5-88（打半小时左右游戏无声无息没了，查到、修好；贴图上的原子操作后面的拷贝、画会等了；索引多又开了断开值的画不再是平方；`ours.sh` 2225 / 2225，Mac 原生那套 2221 / 2221，七种跑法各连跑 8 遍一样）**：
    - **没了的那一局（第 104 局，用户自己打的）**：打到左殇那一场，窗口一下没了，没有崩溃报告。系统日志里是苹果的显卡驱动说「加不进集合」：常驻资源的集合装到 739519 个就再也装不下，系统当场停掉程序。
      装的几乎全是类型缓冲的 Metal 视图：引擎每帧从一块大缓冲里切新的一段来用，我们每个位置建一个视图，建了不放，半小时攒了 73 万个。
    - **怎么改的**：一块缓冲、一种格式只建一个盖着整块的视图，从第几个起、看几个由着色器自己加、自己拦（`typed_view`、`FACT_FIRST`、`FACT_COUNT`）。实战两局打了十来分钟，常驻的一直是 7500 到 8000 个，不涨。
    - **题**：读、写、原子都故意过界，有的加上起点刚好绕回缓冲开头；视图跨在 2 的 27 次方个元素那条线上（`typed_edge_`、`typed_far_`，12 行），头一遍就和真 Windows 一样。小测试里二十万个位置只建 4 个视图，放掉以后一个不剩。
    - **连跑 8 遍才露出来的另一处**：同一行偶尔答错。Metal 替我们给编码器排先后，贴图、类型缓冲上的原子操作它不算写：前面的拷贝、后面的拷贝和画都不等。写了小程序单独量，32 位、64 位都一样，明说一声要写就等了。
      出了一道一定露馅的题（`atomics_wait`）：旧代码一百万格里九成以上是旧的。影之刃零的资源从描述符堆里取，另有一道栅栏，没碰上；别的程序会。
    - **为什么**：v5-87 审查时挑出来的。几何着色器、曲面细分两条路上，每个图元都从头数一遍前面有几个断开的。量了：1 万块面 1.1 变 13 毫秒，4 万块面 187 毫秒，再多就撞上卡住保险。有的引擎不管画什么都开着断开值。
    - **怎么做的**：画以前先列一张表（`kdxil::cut_entries`、`gpu.mm` 的 `list_cuts`）。用只有物体着色器、什么都不画的两条画来列，不用断开渲染过程。4 万块面 187 变 3.2 毫秒，和不带断开值的差不多。
    - **题**：断开的正好在块边上、一段跨好几块、整块都是断开的、一个断开的都没有，四种图元各来一遍（`cuts_`，40 行），加曲面细分的一道；头一遍就和真 Windows 全对上。又把门槛改成 0，让以前所有带断开值的题都走新路，也全对。
  - **v5-87（曲面细分：外壳、域着色器，新老字节码都会；`ours.sh` 2164 / 2164，Mac 原生那套 2160 / 2160，七种跑法各连跑 8 遍一样）**：
    - **为什么**：地形、水面、毛发、贴图起伏的游戏靠它；以前这种管线一律答没做，程序一开始就停。D3D11 那一代就有，老游戏用得比新游戏多，所以新老字节码一起做。
    - **怎么做的**：物体着色器一组管一块面，跑顶点、外壳着色器；网格着色器照 D3D 的规矩自己切、跑域着色器。规矩先从真 Windows 倒出 88 MB 切点离线推，写成一份 Metal 和 C++ 都能编的 `dxil/tess.h`，拿全部数据核对。逐条在 `docs/research/d3d12.md`。
    - **顺带改对的**：没有像素着色器、深度和模板测试又都关着的不光栅化，遮挡查询该数到 0，我们以前照数；着色器翻译里算插值的按下标读找错了种类。
    - **查了最久的一处**：画几十块面，每回随机少几块。物体着色器交出去的数据长度不是 16 的倍数，Metal 不报错，几块面的数写到了同一处。
    - **请人只读审查挑出 15 条，核对下来 14 条是真的，都改了**，要紧的三条：顶点、外壳着色器都用常量缓冲时管线建不出来（最常见的写法，题里正好没有）；顶点号是 -1 时 32 位加法绕回来，会去读 4 GB 以外；坏的老字节码能让建管线停几分钟。
      补了题和弄坏；顶点号那条不弄坏（会让显卡缺页），只问真 Windows 画出来什么样。剩一条没当场做：开了断开值的是平方，下一版（v5-88）做掉了。
    - **题里绕开的**：真 Windows 的软件渲染器在曲面细分上自己有三处不对，新老字节码答得不一样时至少一边是错的，先手算再定。
  - **v5-86（一次设 16 个视口、裁剪框，顶点着色器自己说画到第几层、第几个视口；`ours.sh` 1854 / 1854，Mac 原生那套 1850 / 1850，七种跑法各连跑 8 遍一样）**：
    - **为什么**：以前只认头一个视口。一趟画几块的（分屏、级联阴影、VR）会全叠在第一块上。
    - **真 Windows 的规矩**（探针 `views_`，63 行）：没设的视口、没设的裁剪框都什么也不画；过了界的号当 0，像素着色器读到的还是原来的数。逐条在 `docs/research/d3d12.md`。
      我们有一处本来就错：没设裁剪框时当整张画布画，现在改了。
    - **顺带报上一项能力**：顶点着色器自己就能分层。影之刃零存下来的着色器里 401 个是这样写的；报了以后引擎不用走几何着色器，我们省一道网格着色器。第 102 局量了：它没有因此少用，每帧还是 19 条，画的条数和画对的那局一样多，混着做 30 秒 59.2 帧，最长间隔 33 毫秒，存档没变。
    - **小心的地方**：层号写到没有的层会把显卡卡死，这一趟一共几层交给顶点着色器，过了界的在里头当 0。
    - **题要会考**：弄坏 9 处头一遍漏了 3 处。画以前又设了一遍目标，我们的 `OMSetRenderTargets` 总会断开渲染过程，状态全重设，「同一趟里换状态」就没考到；占位的视口只盖一个像素，被裁剪框挡住就看不出来。改了题都抓到。
    - 改了翻译器，54949 个存下来的着色器重翻：54548 个一个字没变，401 个就是自己写层号的，都编得过。故意弄坏 9 处都抓到。
  - **v5-85（间接画、间接算带着根常量、根地址、顶点和索引缓冲，带几何着色器的间接画；`ours.sh` 1791 / 1791，Mac 原生那套 1787 / 1787，七种跑法各连跑 8 遍一样）**：
    - **为什么**：56 个示例的日志里剩下的「没做」，这一样最挡路。显卡自己挑画什么的引擎靠它给每条画换参数，以前建命令签名就答没做，这种程序一开始就停。
    - **真 Windows 的规矩**（探针 `args_`，29 行）：建签名时根参数要从小到大排；做完以后动过的根常量全是 0，别的还空着，文档只说「不确定」。逐条在 `docs/research/d3d12.md`。
    - **做法**：只带根常量的（最常见）全在显卡上，一趟计算给每条画拼一份，不用等；要照地址找缓冲的、带几何着色器的，先读出参数，摊开成平常的命令。
    - **花多少**（一帧 1000 条画）：平常命令逐条设根常量 475 微秒，间接带根常量 481 微秒，要等显卡写完抄回来的 744 微秒。
    - **自己读一遍挑出来的**：中途画不了就退出去的那几条路上，换过的根常量没还原，后面的画会接着用旧的一份。改成出大括号就还原，不靠每条路自己记得。
    - 故意弄坏 12 处都抓到。
  - **v5-84（56 个 bgfx 示例逐个和 D3D11 比画面，挑出一处真毛病：新建的贴图该是 0；`ours.sh` 1762 / 1762，Mac 原生那套 1758 / 1758，七种跑法各连跑 8 遍一样）**：
    - **第二批程序的结论**：55 对图逐个对着看（`50-headless` 没有窗口），我们画错的只有 `08-update` 一处：立方体贴图有几块从没写过，画成洋红。别的不一样都查到了缘故，不是示例自己随时间变，就是借来的 DXMT 画错
      （`21-deferred` 的深度图），或者 Metal 的采样器只有三种边框颜色。逐条在 `docs/research/d3d12.md`。为影之刃零写的这一层，换一批没见过的程序，要补的只有索引条带断开值和这一处。
    - **真 Windows 的规矩**（探针 `fresh_`，84 行，全是 0）：单独建的、放在新堆里的、放掉再建的、只写了左半边的右半边，十几种格式、深度带模板、三维、多重采样，没写过的地方都读出 0；程序说了不用清的除外。
    - **Metal 的脾气**：私有的贴图没写过，读出来是全 1 或者洋红，看是哪种格式、哪种用途；缓冲是 0。
    - **做法**：建的时候记进单子，下一次交命令以前先清一趟，从一块零里拷。堆里的只清头一回有人占的那一段，占过的里头可能是别的资源还要用的数。
    - **第 101 局（进关卡，这一版的 D3D12 加 v5-83 的解码器，从 Steam 里开，什么都不绕）**：画面正常，画的条数和画对的那局一样多，报错一条没有，内存最多 9.9 GB，存档没变。
      边跑边快速转视角、同时左键攻击、空格跳，30 秒平均 59.3 帧，最长一次间隔 50 毫秒；来回跑 57 到 58 帧，超过 60 毫秒的停顿只有 1 次（79 毫秒）；刚进关卡的头 8 秒 58.6 帧（上一局 37.7）。
      头 8 秒变顺多半不是这一版的功劳：上一局编过的着色器系统留着，这一局不用再编。头一回开的人还是会碰到那几下停顿，没修。
    - **教训**：做完对的以后要单独量一次花多少。头一版对是对，每一级小图开一趟渲染过程，2000 张贴图多花 630 毫秒，加载时会卡；改成拷零，一张多不到 10 微秒。
  - **v5-83（解码器推送以后又审一遍，挑出来的都改了；真 Windows 的答案 377 行变 484 行，全对）**：
    - **能被坏文件卡住、撑爆的两条**：片头一直不变，一幅画就永远不完，码流多长内存就吃多少（32 MB 的码流多占 324 MB），现在片数到了宏块数、总长到了 64 MB 就不再收；每一幅都换一套参数集、又都解不出来的，每幅开一个会话，
      30 万个字节要 34 秒，程序就停在那一次调用里，现在连着 64 个会话没解出画就扔掉这一份剩下的。两种都进了 `native.sh`。
    - **照真 Windows 改的**：码流没说像素宽高比、颜色矩阵的，沿用前一段的，头一段前面是输入类型里说的（颜色范围不沿用）；没说放多久的，给一份就要出一幅的模式只看和上一幅隔多久；没说时间的从 0 数起，前面说过的不算数；
      排干以后再给的是新的一段：等到能从头解的那一幅，不拿前一段的画当参考，时间、长度都重新数；一场一份、各说各的，长度加起来；只有一场的画，把有的那一场照抄过去。
    - 加了四条小视频：没说宽高比的（`square`）、前后两段说法不一样的（`aspects`、`ranges`）、一场一场编的（`fields`，自己拼的，x264 不会）。故意弄坏的清单 32 处变 52 处，都抓得到。头一遍有两处没抓到，补了两问，一问当场抓出真毛病：关键帧只来了一场，解过它的会话就坏了，后面完整的也一幅不出，现在那以后重开。
    - **还差的**（`gaps.tsv` 新加 6 行）：半路少了一场、又不是关键帧的那一幅出不来，苹果的解码器不肯；真 Windows 出画晚几幅，看得到后面说了时间的，会从那里往回数，我们出得早，数不了。
    - **教训**：推上去以后换个人从头再审一遍，还能审出卡 34 秒这种；故意弄坏没抓到的，别急着删那句代码，先想它管的是哪种情形、补一问；「没说」的字段有三种补法（照默认、沿用前一段、听外面的），逐个问，别类推：宽高比和矩阵沿用，颜色范围就不沿用。
  - **v5-82（丁：第二批 D3D12 程序。索引条带断开值，bgfx 的 56 个示例全能开了；`ours.sh` 1678 / 1678，Mac 原生那套 1674 / 1674，七种跑法各连跑 8 遍一样）**：
    - 拿 v5-80 把 bgfx 的 56 个示例各开 15 秒：52 个撑满，`50-headless` 自己正常退出，`20-nanovg`、`34-mvs`、`35-dynamic` 三个开不了，同一个缘故：管线带索引条带断开值（`IBStripCutValue`），我们答没做。
      补上以后三个都画出来了。**能开、撑满不等于画对**，逐个比画面放在下一件。
    - **真 Windows 的规矩**（探针 `cut_`，五种图元、关着和两种断开值、两种索引宽，111 行）：拿断开值和索引的数比，和索引几位宽没关系；比的时候还没加基础顶点；断开以后绕向从头算、图元号只数凑成了的；成列表的图元也断，凑到一半的扔掉（规格 8.12 也这么写）。
    - **Metal 的脾气**：条带总在索引格式的最大值断开，关不掉；列表从不断开。平常程序的写法（条带、断开值和索引一样宽）两边正好一样，原生画就行；带几何着色器的是我们自己读索引，五种图元都照规矩做了。
      剩下 19 行列进 `gaps.tsv`：条带没设断开值、索引里又真有 65535，断开值和索引宽对不上，列表里放断开值。要补得先拿一趟计算把索引改写一遍，平常的画就都要多付这一趟，等真有程序碰到再做；宽对不上的日志里说一声。
    - **第 100 局（进关卡，这一版的 D3D12 加 v5-81 的解码器，从 Steam 里开，什么都不绕）**：v5-80 说要核对的那两条管线报错没有了（第 94 局 2 条，这一局 0 条）；边跑边快速转视角、同时左键攻击、空格跳，30 秒平均 59.2 帧，最长一次停顿 100 毫秒；
      站着 57 到 59 帧，来回跑 52 到 55 帧（显卡每帧 16.2 到 17 毫秒，刚好顶在 60 帧的线上；超过 60 毫秒的停顿 6 次）；内存最多 9.9 GB，存档没变。
      不好看的也记下：刚进关卡的头 8 秒只有 37.7 帧，有一次停了 872 毫秒，那时东西还没画齐（一帧网格画 14 条，后面是 19 条）。
    - 补的检查：影之刃零存下来的 54949 个着色器重翻，译文一个字没变；苹果的命令检查、内存检查、七种跑法各连跑 8 遍、随机流程、改坏的字节码、Mac 上的小测试都过。
    - **存盘的测试时好时坏，查清了**：退出前 0.2 秒里编的本来就存不下，判断的门槛却写死成二十个以内，机器快的时候那 0.2 秒里编了 55 条。改成查「重编的都在最后一成里」（量到的是 1610 条里第 1521 条起）。偶尔错一次的，先看错的是哪几条、落在哪。
  - **v5-81（丙：主菜单的视频。自己写的 H.264 解码器，影之刃零主菜单的动画背景放出来了；真 Windows 的 377 行答案全对）**：
    - **为什么黑**：虚幻引擎自己拆视频文件，只向系统要一个 H.264 解码器。借来的那个差两处：头一个报的格式不是 NV12；程序把 D3D11 设备交给它时答「收下了」，程序就一直等显卡里的画，等不到。
      真 Windows 上设备不会解视频时答「没有这种接口」，程序改用内存里的画。探路局（第 95 到 97 局）只改这两处，背景就出来了。
    - **定型**：不改借来的，自己写一份 `msmpeg2vdec.dll`（`base/media`，[ADR 0316](adr/0316-own-h264-decoder.md)），Mac 那边用系统公开的 VideoToolbox，和 D3D12 的四个文件放一起随 App 发，不用另装 GStreamer。
      第 98、99 局用它开的，什么开关都没带，背景跟着菜单换场景。
    - **题**：`tools/media-probe/h264.cpp`，接口上每一问、24 条小视频的每一幅，windows-2025 和 windows-11 答得一样。`ours.sh <环境>` 在 Wine 里跑、逐行比；`native.sh` 不用 Wine，
      只试 Mac 那一半，再喂专门造来卡死、撑爆内存的，和改坏的 4000 份（带内存检查），进了 `check-base.sh`。知道不一样的 11 行在 `answers/gaps.tsv`，`break.py` 故意弄坏 32 处都抓得到。
    - **请人只读审了一遍（四路审、反着查）**：挑出二十来条真的，随机改坏的 4 万份一条也没碰到。最重的几条：20 个字节的坏参数集能让它转不出来；一份几十 KB 的码流全交给系统，几百幅大画占掉几个 GB
      （现在只交够定下一幅的再多三幅，3840×2160 放 200 幅，系统的解码服务只占 22 MB）；系统的解码服务半路死了，后面全黑（现在重开，从下一个能从头解的地方接着放）；没人用的参数集里有一份系统不收，整条就放不了。
    - **照真 Windows 改的**：没说放多久的，照下一幅的时候减这一幅的算，从不看码流里写的帧率；从开放的一组画中间开始放，前面放的那几幅不出；换了输入类型，输出类型要重新挑，没挑以前照收不出；时间可以是负的。
    - **国际电联的一致性测试流**（`conformance.py`，204 条）：171 条逐字节和标准答案一样，33 条是知道不会的（10 位、4:2:2、Extended 档、宏块乱序，还有一条苹果自己解错的），没有别的不一样。
      自己的小视频全过了以后它又挑出三处真毛病：半路换 PPS 参考的画全丢、换了 SPS 还拿旧的 PPS 解、把参考全扔掉的那一幅放错次序。照着造了三条小视频（`sets`、`pps`、`forget`）补进题里。
    - **快慢**：3840×1600 的画，走 Rosetta 每秒解 480 幅，从喂码流到拷进内存一共花 0.7 秒处理器。
    - **教训**：①自己造的题全过，不等于对，有公开的标准测试就拿来跑；吃外来文件的代码，请人读一遍比随机改坏管用。②说「报错没有了」以前，先看旧版在同样的地方报没报过（v5-80 差点写错：那两条进了关卡才报，拿主菜单那局比，新旧都是 0 条）。③出题别在一次函数调用的参数里又设又问：编译器从右往左算，问到的是设之前的（有几行答案因此白问了一趟）。
  - **v5-80（像素着色器出的类型和画布对不上，照样画得出；`ours.sh` 1586 / 1586，Mac 原生那套 1582 / 1582，七种跑法各连跑 8 遍一样）**：
    - 影之刃零的日志里有两条管线没建成：像素着色器出小数，画布是无符号整数。Metal 不让建，真 Windows 让，而且画出来的不是换算，是**那 32 位原样搬过去**，再照画布的格式存。
      三种类型两两对不上、六种画布、老字节码和新字节码都问了真 Windows（探针 `cross_`，55 行）；写掩码全关的什么都不写。
      那两条是进了关卡才报的，这一版只开到过主菜单（第 99 局），**下次进关卡要拿日志对一遍**。
    - 做法：建管线时拿输出签名和画布比，对不上的那个画布，着色器改成出画布要的类型，数用 `as_type` 搬。对得上的译文一个字不变：影之刃零的 54949 个着色器重翻全部一样。
    - 有一行不比（`info_cross_int_10`）：-1 的那些位当半精度小数看是 NaN，NaN 剩哪些位规格没定死。
    - **教训**：头一遍故意弄坏没抓到，不是题不够，是那 27 行名字都带着 `info_`（只打出来看、不比的）。弄坏没抓到，先看题的行是不是不比的。
  - **v5-79（翻译器：等别的线程写的数，要真的等得到；消得掉的不当靠着；64 位的一次读完；`ours.sh` 1531 / 1531，Mac 原生那套 1527 / 1527，七种跑法各连跑 8 遍一样）**：
    - v5-77 推送以后请人只读地又审了一遍，再反着查一遍，八条是真的，都先出题、问过真 Windows 再改。
    - **写明全局一致（globallycoherent）的缓冲在循环里反复读**：等别的组写数的程序永远等不到，没设圈数上限的就是死循环。两个缘故：苹果的编译器把平常的读挪到循环外面；
      就算每圈真的读（原子的读、volatile 的读），读到的也一直是自己那颗显卡核心缓存里的旧数。隔一道设备一级的栅栏，两样都好（量过：两组来回传二十下球，不隔十回里 0 回传得满，隔了 10 回）。
      所以圈里的这种读，读以前都隔一道；证得出每圈读的都是没读过的格子的才不隔（一个像素一个像素往前走的那种，隔了白花时间）。每一层圈都要证：里圈挨个看八格、外圈等着的，转着看八格的，都要隔。
    - **先读一格、再写同一格，写的数靠着读到的就不用隔**，这个判断漏了消得掉的：`mad(x, -1, 5) + x`、`max(x, 0) - x`、同一格读两次相减、小数连乘两回很小的数，苹果的编译器折成常数以后，
      写就跑到读前面（旧的翻译器 128 遍里错 468 到 4112 回）。现在另记一组「可能沾着」的位，两边都可能沾着同一格的加、减、异或，还有所有的乘，一律不算靠着。
    - **64 位的读拆成两次会撕开**（读到新的高半截加旧的低半截，v5-77 改出来的）：按 8 字节对齐的一次读完。
    - **一个缓冲上混着两种 64 位原子**：以前整个着色器做不了，可是两个字段、隔着屏障、走不同分支的都常见、都没事。现在照翻，日志里说一声；`last_wide_mixed` 从 `answers/gaps.tsv` 去掉。
    - 影之刃零的 54949 个着色器只有 9 个译文变了，每个多一两道，都编得过。
    - 学到的出题办法：等别的线程的题要来回传球（你加一下、我等到了再加），两组差不多同时起步的话，只读一次也能碰巧看到。改用原子读那一版就是这样混过去的，换了题才露馅；圈里什么都不写的等待，dxc、fxc 自己也会把读挪出去，要用 `-Od` 编。
  - **v5-78（每次绘制的开销：绑资源不再来回数引用；一帧 1600 次绘制 384 → 262 微秒，bgfx 离屏 927 → 972 帧）**：
    - **采样看到的**：编 Metal 命令的线程醒着的时间，一半多在给对象的引用数加一减一，绑一个缓冲来回四五趟。改成不计数的指针：按地址找到的由 `near` 拿着，
      静态采样器由根签名拿着，替身一直在；从描述符里取的程序随时可能放掉，另拿一份在 `held` 里；绑进编码器以后，命令缓冲自己留着引用（用的是会留引用的那种）。
    - **数字**（M2 Max，两边轮着各三回）：Mac 原生 `probe --draws 1600 1500` 一帧 389、387、377 → 257、255、274 微秒；
      走 Rosetta 的 bgfx 离屏 1600 次绘制 928、933、920 → 978、970、968 帧/秒。DXMT 测试版的 D3D12 同一个模式记过 952 到 964 帧（12-13 量的，没有同一天重量）。
    - **剩下的**：编命令这条线程的时间，苹果的驱动 52%，我们自己 36%（没换的资源本来就不重找），再抠这里收益不大。
      bgfx 一帧 1.03 毫秒里编 0.31、交到显卡开始 0.12、显卡 0.08，别的是程序自己录、等上一帧做完再醒来。
    - 内存检查（用坏了的指针会当场报）、苹果的命令检查、七种跑法各 8 遍都过。
  - **v5-75 到 v5-77（自己写的 D3D12 补上别的程序常用的两批，再加上老字节码；`ours.sh` 1525 / 1525，Mac 原生那套 1521 / 1521，七种跑法各连跑 8 遍一样）**：
    - **为什么三批一起交**：两批常见用法在 v5-74 的审查里和接启动器同时写的，等 v5-74 先出去；老字节码从铺路变成挡着用户的那一件（Steam 覆盖层开着就崩），三批碰的是同一个翻译器，分开交每批都要把 5.4 万个着色器重翻一遍，用户也要重编三遍。
    - **v5-75（建资源、画、拷贝里常用的）**：多重采样整套（建、画、按采样点读写、解析成平均、最小、最大，深度和模板也行）、SampleMask、命令包、条件画（SetPredication）、BeginRenderPass、清除带矩形、
      深度和模板两个平面分开拷、CPU 直接读写贴图、着色器自己写明要几道的 `[WaveSize]`、MakeResident 这些，`CheckFeatureSupport` 的一批照实答。
    - **v5-76（着色器里常用的）**：资源数组按算出来的下标挑、可读写缓冲带计数器、比较采样和四格比较、CalculateLevelOfDetail、按采样点插值、24 位深度和普通贴图互拷、采样器的细节层偏移
      （以前一直没起作用：Metal 采样器上的 `lodBias` 只有 M5 起才管用，现在加在着色器里）。
    - **一条线程自己在一张可读写贴图（类型缓冲也算）上的先后，Metal 不保证，真 Windows 保证**：写完自己马上读、做完原子再读，读到的可能是旧的；读完、做完原子紧跟着写，写会跑到前头去。
      翻译器顺着控制流往前推「还悬着的」（`dxil.cpp` 的 `find_stale`），四种情形四种补法：写了再读、读了再写，隔一道 `fence()`；32 位原子以后再读、再写，把原子答回来的数当场判一下、隔 `fence()`、
      贴图声明成 `memory_coherence_device`；64 位取大取小不答原值，写完转着看，看到了再往下走。连着写两次不乱，结构化缓冲、字节缓冲没有这些事。
      - **怎么发现的**：连跑 56 遍里有 1 遍，一道老题多转了一圈。没当运气放过去，写了个小程序把同一件事放大到几千万次，哪种写法错多少当场看得见：32 位原子以后只隔 `fence()`，百万次里错几次；
        加上设备一级的栅栏，小程序里是 0，放进真的译文、格子刚清过的时候还有百万分之几；用 `atomic_load` 读，原子写的读得到，平常写的反而读不到；把答的判一下，才真是 0。
      - **默认都隔，证得出来的才不隔**。前三版是反过来的：认得出是同一格的才隔，审查挑一遍就多一种漏的（老字节码每读一次输入都是一个新的数、两个循环里的坐标、分支合拢以后的写、按下标挑的贴图忘了声明 coherent，
        最后这一样会让比较交换的重试一直换不成）。现在只有这几样不隔：坐标里有一样是不同的常量；要写的数就是拿读到的算出来的；只为省事先看一眼的。
        反过来以后又审了一遍，挑出来的 12 处都是「证明」本身写松了：选择指令的三个参数认反了次序；等到的只是最近那一次，循环里前几圈的、别的线程隔着组屏障做的不算；64 位的高半截正好相等时，看到旧的会改掉低半截；
        几何着色器断条带的没当成「留下了东西」。都先出题问真 Windows 再改（`own_turns_group`、`own_turns_last`、`last_own_turns_wide` 后面几个数），证不出来的一律回到隔。
        改完再请两路审，又挑出 9 处：「靠着读到的数算出来的」以前是一样样排除，漏了 x - x、乘 65536 两回、和 0 相与这些算出来是定死的，反过来只认五种（取分量、换类型、加减异或、乘平常的小数、选择的两边都靠）；
        屏障分成两句写（DeviceMemoryBarrier 接 GroupMemoryBarrierWithGroupSync）的没当成等过；同一张上 64 位取大、取小混着做，取小以前那一眼看到旧的就跳过不做了；循环里反复读 64 位缓冲，编译器只读一回；
        缓冲同一格上混着两种 64 位原子的（拆成两半做，不是一个整的）照实报做不了；R32G32_TYPELESS 的贴图没按整数建。
        代价量过：多一道 `fence()` 在「读、改、写回去」这么紧的着色器里多三成，循环里最多一倍半，平常的看不出来；声明 coherent 不要钱。影之刃零存下来的 54949 个着色器一共隔 26026 道，要声明 coherent 的 2210 个，要写完看着的 2112 处（多半是虚幻的软件光栅：高半截严格小于才写）；第三版那种「认得出来才隔」是 19423 道、7540 个、3598 处。进游戏量过（第 92、94 局，画的和画对的第 88 局一样多）：显卡每帧 15.5 到 16.8 毫秒，不比 v5-72 多，看不出代价。
      - 进了探针 `last_own_turns`：上万条线程、每样上千万回，数错了几回，真 Windows 全是 0。`probe --turns 2000` 在 Mac 上反复跑，每样三百多亿回，一回都没错；改之前的译法每样错几十万回。
        **线程一组几条也要紧**：读了再写那一样，8 到 32 条一组才露，64 条一组几乎不露；同一张贴图上做过原子（声明了 coherent）也不露。
        **题在末尾拿平常的读去核对，会替翻译器把前面的都等齐**，弄坏了也露不出来：改成拿下一圈原子答回来的数、或者由下一个着色器核对。
      - **写明全局一致的资源（`globallycoherent`）以前没认**：一组写完、数一下自己是第几个，最后到的那组把别的组写的全读一遍（单遍生成 mip 的着色器都这么写）。放大量，缓冲 210 万格里读错 202 万格；
        没有屏障、只靠原子计数接头的（从叶子往上建包围盒树），105 万对里错 63 万。等齐以后再隔一道设备一级的栅栏、每次原子前后也隔，两样少一样就错；声明成 `coherent(device)`（贴图是 `memory_coherence_device`）是 Metal 着色语言规格要的，这块显卡上量不出差别。
        这样写的着色器很少，影之刃零 54949 个里只有 33 个。头一回改完照旧错，是根本没认出来：DXIL 里的「真」存成 -1，拿它和 1 比了；探针 `last_own_turns_far` 当场看出来。
    - **v5-77（老字节码：着色器模型 4.0 到 5.1；2020 年以前的 D3D12 程序、用 D3DCompile 现编的程序、Steam 覆盖层都是它）**：`base/d3d12/dxil/shex.h` 把老字节码读成和 DXIL 一样的内部指令表，后面写 Metal 的那一半一行不用另写。
      寄存器能反复写、控制流一层套一层，读的时候就地变成单赋值，边读边建，不用先算支配关系。
      - **编码从哪来**：没有公开的编码表，微软那份头文件属于不看的。fxc 官方选项 `/Fc /No` 给每条指令的汇编标出字节偏移，和编出来的字一对，编码就是现成的事实；写一份把每种指令、修饰、声明都用到的 HLSL，编一遍就是一份表。
      - **没做的照实报**：曲面细分、双精度、带函数表的 fcall、第 0 路以外的几何流、剔除距离。
      - **问真 Windows 学到的**：条带里单数个三角形的三个顶点是 n、n+2、n+1（领头的还是它自己的第一个），几何着色器出条带、条带喂给几何着色器都一样，我们以前换错了位置；
        像素着色器能读剪裁距离，Metal 不让，另抄一份当普通的传过去；EvaluateAttribute 按下标挑输入，规格 22.4.23 到 25 写明下标算数，软件渲染器（WARP）没理它，这一行只记不比。
    - **控制流换了写法：游戏内存涨到 39 GB 是翻译器自己造成的**。照用户的路子、覆盖层开着玩第 82 局，看门狗报「显卡卡住」，其实是整台机器在换页：汇合点套汇合点的着色器，老写法把后面的代码每条路抄一遍，译文成倍地长，编译服务吃到几十 GB。
      Metal 的着色语言没有 goto、没有带标号的 break，只能用 if、switch、while。现在平常的照旧写；要抄的超过 100 条指令、或者套了 64 层，就换成「每块只写一遍、用一个记号说下一块去哪」的写法，长度和原来的成正比。
      第 85 局开着覆盖层在主菜单上跑 18 分钟，内存最多 7.3 GB。
    - **坏字节码不许弄崩程序**：翻译器在程序自己的进程里跑，坏的着色器真 Windows 只答建不成。每个读数都查界，个数比剩下的字节还多就算坏，类型和常量不许绕圈，套太深的不收，漏网的异常最外面接住、答「翻不了」。
    - **三样新工具**：`tools/d3d12-probe/mac.sh` 把探针和两半都编成 Mac 原生程序，整套比对几十秒，还能开苹果的命令检查层、内存检查、数据竞争检查（真 Windows 程序走底座那套 `ours.sh` 留到提交前）；
      `tools/shader-corpus/flow.sh` 随机造控制流，三种写法各翻一遍、和直接解释跑出来的比；`tools/shader-corpus/bad.sh` 拿改坏的字节码喂翻译器。`tools/d3d12-probe/break.py` 一处处故意弄坏，看这几样抓不抓得到。
      比对以前只有真 Windows 程序走底座那一种跑法，一遍四分钟，改一行等四分钟；现在改一行等半分钟。
    - **出处和鸣谢**：控制流照支配树写的办法见 Norman Ramsey《Beyond Relooper》（ICFP 2022），边读边变成单赋值见 Braun 等人《Simple and Efficient Construction of Static Single Assignment Form》（CC 2013），都只用了论文里的办法；
      接口的声明用 mingw-w64 的公开头文件；老字节码每条指令的意思照微软公开的 [D3D11.3 功能规格](https://microsoft.github.io/DirectX-Specs/d3d/archive/D3D11_3_FunctionalSpec.htm)，fxc 的选项见 [fxc 的说明](https://learn.microsoft.com/en-us/windows/win32/direct3dtools/dx-graphics-tools-fxc-syntax)。
    - **整套比对有了 Mac 原生版**（`tools/d3d12-probe/mac.sh`）：探针、我们 Windows 那一半、Mac 那一半都编成 arm64，中间一小块「Windows」自己写；编 25 秒、跑 10 秒，还能开苹果的命令检查层、内存检查、数据竞争检查。
      改一处就跑一遍，英特尔那套（`ours.sh`）留到提交前。故意弄坏的清单 `break.py` 也用它跑。
    - **提交前四路审查挑出 25 处，每一类先出题问真 Windows 再改，两处照真 Windows 不改**：
      - 审查说没有渲染目标、`ForcedSampleCount` 写 0 该当一个采样点（规格 3.5.6.4 这么写），真 Windows 的 D3D12 按 `SampleDesc` 画（`bare_four`）；审查说「循环外有人先走了，剩下的合计」不该分开算，真 Windows 也是走不同路来的各算各的（`last_join`、`last_join_or`），照审查改反而错。
      - 循环里的合计才要合起来算（`last_join_loop`）：带波操作的块在循环里不许抄第二份。
      - 顺带照出一个更平常的坑：HLSL 里 `WaveActiveSum(1)` 的 1 是 64 位的，Metal 的 `simd_`、`quad_` 函数一律不收 64 位的，整条管线建不成。现在拆成 32 位的算（`last_wide_waves`）。
      - 问大小时级数过了界，真 Windows 连级数都答 0（规格说级数照答）；采样点号过了界，位置答 0。
      - 坏字节码：64 KB 能展开成二十亿个数、类型套一万层、三十层循环每层六十个 if 都能弄崩老版本，现在 190 样手造的、几万份改坏的都不崩，arm64 和 x86_64 各跑一遍（除以 0 只有 x86_64 会崩，发出去的就是它）。
    - **v5-74 出去的那一版，影之刃零关卡里竹子、树干、木板路都不画，是我们少报了一项能力**：可选能力 `AtomicInt64OnDescriptorHeapResourceSupported`（描述符堆里取的资源上的 64 位原子）。
      不报它，游戏照样开、不弹窗，只是虚拟几何整个不走：一帧间接画从 2650 条掉到 114 到 340 条，帧数反而更好看。v5-74 删探路开关的时候一样样去掉量过，量的是「还开不开」，没看关卡里画了什么。
      - **怎么发现的**：第 87 局看截图，天上飘着树叶、地上没有树干；和画对的旧局比一帧画几条，差二十倍。帧率一直是 58 到 59，光看它看不出来。五样能力对半分着开，四局（第 88 到 91 局）定到这一样。
      - **怎么修的**：先做出来再报。描述符堆里直接取的、资源数组按下标挑的贴图上 64 位取大取小，缓冲上不要原值的加、与、或、异或、取大、取小（Metal 只有取大取小有整个 64 位的，别的拆成两半各做，低半截满了往高半截进一）。
        探针 `last_wide_heap` 7 行、`last_wide_buffers` 2 行，真 Windows 都一样。要原值的、有符号取大取小的照实报缺。
      - **以后怎么防**：`tools/gpu-health/frames.py` 每段打出一帧画几条，给它一局画对的，差两成就说「画的不是一样的东西，帧率不能拿来说」；「进没进关卡」看交完记录，不看截图大小；
        去掉一项能力量「要不要」，要看画面和条数，不能只看开不开。
      - 探针的打印函数加了 `format` 属性：我给一行加了一格忘了补参数，打出来的是栈上的随机数，差点怪到真 Windows 的软件渲染器头上。现在编不过。
    - **真的程序**：bgfx 自带的 325 个老字节码着色器全翻得过、编得过；影之刃零存下来的 54949 个全部重翻，变了的都编得过（单独编报错的 14 个是专门喂给几何着色器的顶点着色器，没有位置，新旧版一样，不是毛病）。
      照用户平常的路子开影之刃零（第 92 局：从 Steam 里开，覆盖层开着，什么都不绕，最低画质，屏幕 60 赫兹）：到菜单、进关卡、往前走、往回走、左右转，各段 57.1 到 59.5 帧，显卡每帧 13.3 到 16.9 毫秒，
      60 毫秒以上的停顿 2 次（70、63 毫秒），内存最多 10 GB，存档没变；一帧画的和画对的那局一样多，截图里竹林、木板路、绳子栏杆都在。主菜单背景还是黑的（视频没做）。
  - **v5-74（自己写的 D3D12 接进启动器：图形后端多一个 `keainie-d3d12`，不改默认；主线轮；`ours.sh` 900 / 900，七种跑法各连跑 8 遍一样，保险 4 / 4，存盘 33 / 33）**：
    - **怎么接的**见 [ADR 0315](adr/0315-own-d3d12-in-the-launcher.md)：四个文件随 App 发（1 MB 一个），两份 dxgi 并存，D3D11、D3D10、Direct2D 还走 DXMT。
    - **要报多少能力，一样样去掉量的**：影之刃零最少要 12_0、着色器模型 6.6、绑定 2 档、带类型资源上的 64 位原子，缺一样就弹窗退出；以前探路开关一口气多报的 12_1、绑定 3 档、独立显卡都不用。
      `KEAINIE_D3D12_EXPLORE` 删了。M1 没有 64 位纹理原子，照实答没有，这类游戏要 M2 起。
    - **成品照用户的路子真开一次，头一次就崩**：开发用的脚本一直带着 `WINEDLLOVERRIDES`，把 Steam 覆盖层和内置的 VC 运行库绕开了。覆盖层把上屏、改大小的函数开头改成跳去它那里，
      我们 `ResizeBuffers1` 直接调 `ResizeBuffers`，钩子套着进了两回；有的函数开头它还认不出来。问了真 Windows（探针 `swap_hook`）：这些函数互相不经过对方的入口。
      现在入口各自调里面同一个函数，开头带一条它认得的空指令。
    - **编得过、单看也对的代码，一调就崩**：那条空指令（`ms_hook_prologue`）碰上「类里的方法各占一个可合并的节」，虚表里 161 个地址全偏了 0x20（GCC 16.2.0、binutils 2.47）。
      跑不了的时候，是审查读编好的成品看出来的。编的时候关掉那种节（`-fno-weak`），`base/d3d12/check_dll.py` 每次编完核对每一格虚表是不是函数开头。
    - **审了两遍，真的十几处**：建纹理时给 M1 写上它没有的用途，Metal 会把整个程序停掉（一张很普通的两分量整数纹理就够）；延迟装 d3d12.dll 的程序（虚幻引擎都是）被当成只用 D3D11 的；
      独占全屏的亮度曲线；多重几样「安静地答成功」。第二遍挑出来的一半是第一遍的改法、刚加的检查自己带出来的：一步检查把后面的把关废了、怎么都会过。
    - **翻译器没变**：游戏存的 54949 个着色器，改前改后的译文一字没变（`tools/shader-corpus/compare.sh a3bc16d`）。
    - **照用户的路子真开一局**（第 84 局：新构建的 App，图形选 `keainie-d3d12`，从 Steam 里开始，只关了 Steam 覆盖层）：进程内存 6 到 7 GB 稳着，到时间正常收局，存档没变，显卡好的。
      **这里原来写「进第一关以后 57 到 59.7 帧」，是错的（v5-77 改正）**：那一局一直停在主菜单，脚本按截图大小猜「进关卡了」，猜错了；交完记录里每帧只算 53 次，关卡里是两百来次。
      连带着，上面「一样样去掉量的」只量了弹不弹窗、进没进菜单，漏了一样，关卡里少画了一大半，见 v5-77。
    - **Steam 覆盖层开着还不行，等 v5-77**：覆盖层自己画界面用的是老字节码（着色器模型 5），翻译器还不会，它的管线建不出来，接着在上屏的时候崩。所以这一轮只做成可选的，不劝用户换。
    - **Steam 的窗口出不来，是我们自己以前的漏洞**（v5-18 把 Mac 字体链进 `C:\windows\Fonts`）：Wine 开会话时先扫这个文件夹，在里面找到的就不算「外来的字体」，接着把它以前登记过的外来字体从注册表里全删掉，
      只剩 6 条。DirectWrite 只认注册表，浏览器内核一种字体都找不到。头一次开是好的、第二次才坏，所以一直没看出来。真 Windows 上文件夹里有的，注册表里都登记着；现在链了就登记，
      开会话以前对一遍。`tools/font-probe/check.sh` 连开三次新会话数字体：修以前 DirectWrite 认得 2 种，修以后每次 267 种。
    - **耽误了一阵**：用 lldb 起英特尔程序，系统弹出授权窗，窗开着的时候新起的英特尔程序全卡住，等用户回来才能接着跑。以后不用它；等的时候先改能用本机小测试验的那一半。
  - **v5-73（用户报的「过检查点还是会卡」：最长停顿 1238 → 62 毫秒；错在我们自己开游戏的脚本，库里的代码 v5-70 就写对了）**：
    - **根子**：程序建管线，真 Windows 编完才答；虚幻引擎在别的线程上建，没答之前先不画那一样，画面不停。v5-62 为了过「几万条一口气建」的开头，改成先答、丢到后台编；
      v5-70 改回平常编完才答，只有一口气建一大堆时才先答。可是本机开游戏的脚本从 v5-62 起一直带着 `KEAINIE_D3D12_LATER_PIPELINES=8`（一律先答），把 v5-70 那一处整个盖掉了，
      **v5-70 以后到第 75 局，用这个脚本开的每一局，用户玩的、我们量的，都是旧做法**（翻了这几天的命令，没有一局关过它；脚本把空的也当 8）：引擎以为建好了，拿去就画，交命令时整条停下来等。v5-71 的 3641 → 138 毫秒是真的，靠的全是存盘；头一次走到的地方没有存盘可取，照样卡。
    - **怎么查到的**：用户在第 75 局走过检查点停了 1.24 秒。交完记录里那一下是三个命令缓冲各编了 189、356、677 毫秒，编译记录里画画的线程正好有三次「等管线（后台在建）」189、356、676 毫秒，一一对上；
      可是照代码平常不该有「后台在建」，一查是脚本开的。
    - **对照**（同一份库；第 76 局从第 75 局的存盘拷一份，抹掉进关卡以后才存的 8 格，让它重新编）：
      | | 第 75 局（用户走的，开关开着） | 第 76 局（脚本走的，开关去掉） |
      |---|---|---|
      | 过检查点编了多少 | 20 个着色器库，连管线 5.1 秒线程时间 | 29 个（同一批的 17 个，最大的五个都在），6.0 秒 |
      | 最大的一个编多久 | 611 毫秒 | 675 毫秒 |
      | 画画的线程等了几次 | 11 次，最长 676 毫秒 | **0 次** |
      | 最长一次停顿 | **1238 毫秒** | **62 毫秒** |
      只对照了一局。两局的路不一样（一局人走，一局脚本走，镜头朝下），所以看的是「编同样的东西时画面停不停」，不比帧率。开头到主菜单也没变慢：编着色器 210 秒 → 140 秒（第 76 局存盘更全，不全是这一处的功劳）。
      进关卡后头一回往前走还有一次 86 毫秒，没查。
    - **以后怎么防**：库建设备时把开着的 `KEAINIE_D3D12_` 开关一行行打进日志；脚本里的开关默认都不给，要用时当场给。
    - **平视走动**（第 74 局，着色器还在头一遍编）：站 58 到 60 帧、显卡 15.7 到 16.7 毫秒；往前走 59.0 帧、15.9 毫秒；往回走 58.1 帧、16.5 毫秒；转视角 56.4 和 59.5 帧。右转时停过一次 366 毫秒，也是等管线（开关还开着）。
  - **v5-72（用户报的「会掉帧」：显卡每帧 19.6 → 16.8 毫秒，第一关开场 49 到 50 → 57 到 59 帧/秒，屏幕上限是 60；探针 890 / 890，存盘 33 / 33，保险 4 / 4）**：
    - **一局里来回切着量**（最低画质，进关卡后原地不动，每种 5 段、每段 5 秒，每帧显卡忙多少毫秒）：
      | 局 | 比什么 | 前 | 后 |
      |---|---|---|---|
      | 61 | 清屏并进后面那趟画、挨着的时间戳合用一格 | 19.89 | 19.59 |
      | 63 | 几次计算之间没隔屏障时，重的先开工 | 19.40 | 18.60 |
      | 67、66 | 堆的档次照实报第 1 档（隔局比，同一个位置） | 18.49 | 18.02 |
      | 66 | 时间戳隔着列表也合用 | 18.02 | 17.87 |
      | 68 | 上一行加上「只采时间的列表整个不交」，一帧的命令缓冲 125 → 81 个 | 18.00 | 17.66 |
      | 68、70 | 着色器里只读的缓冲从 `device` 换成 `constant` 地址空间（隔局比，同一个位置） | 17.66 | 16.81 |
      | 72 | 提交的这一版：省小过程、挪次序的几样全关（`KEAINIE_D3D12_TIDY=0`）对全开 | 18.13 | 16.82 |
      每局都核对过一帧画了几条、算了几次（间接算 2357 次上下，别的差不到 3%），截图没有少东西。第 71 局是换新版头一次开、着色器现编，画面还在补齐，每帧从 14.4 慢慢涨到 16.5，不能拿来比，所以又开了 72。帧率全开 57 到 59，全关 53 到 55。
    - **只读的缓冲放进 `constant` 地址空间**（一处改五行，省得最多）：编译器知道没人会改它，读可以合、可以提前。怕的是它把「判断成立才读」的也提前读了，碰上空的指针就访问越界：
      写了个只用 Metal 的小程序，绑空、表里是 0、表里是乱的地址、判断不成立，都不出错，答案和 `device` 一样。
    - **重的先开工**：D3D12 说不放 UAV 屏障的几次计算可以按任何次序、也可以叠着做。显卡照交的次序一个个开，前一个的组全放出去才放后一个的；最长的排在最后，前面的都做完了它还要单独做很久。
      所以先看这一串到哪（遇到屏障、换描述符堆、别的活就停），重的（编出来的代码长的）先交。只对「写可读写资源只用同一种原子（加、取大、取小……）、原值没人要」的着色器做；读自己也在写的资源的不挪，
      除了「先看一眼要写的那一格、比不过就不写」这种。这种认的是一条能证明的写法：看到的数只拿去和要写的数按大小比一次（64 位的比高 32 位，顶多再夹到 0 到 1）、只拿去跳转，
      比得过的那条路上只多写看的那一格、不带值出来、不绕回来。格子只会越来越大，比不过旧的，要写的数就一定不比现在的大，所以看到旧的顶多白写一次。
      规范允许挪任何没隔屏障的；**漏放了屏障的程序很多，只挪挪了也看不出来的**（`info_line_up_peek` 十六行盯着，真 Windows 也都是照交的次序）。
    - **堆的档次**：以前探路时为了让引擎往前走多报成第 2 档。照实报第 1 档，引擎把缓冲、渲染目标、别的纹理分在三个堆里。Metal 按整个堆记谁读谁写，
      混在一个堆里的渲染目标和缓冲会互相等；分开以后硬件光栅和软件光栅真的叠起来做了。**多报一档能力反而慢**。
    - **时间戳**：游戏一帧采 190 次，Metal 在苹果显卡上只能在过程边界采，每次要单开一个小过程。中间没有活的几次本来就是同一个时刻，合用一格；一条列表只采时间、前面那次采完到现在又没有活，整条都不交。
      系统整个进程只给 32 个采样缓冲（量出来的，文档没写），草稿里一个查询堆一个，第 65 局游戏就是这样自己退出的；现在全进程共用一池格子，跑完了的抄出来、格子还回去。
    - **顺带修好的（v5-71 那一版就错，探针都有题）**：① 一趟画里前一条往缓冲里写、放屏障、后一条读，以前不断开，读到的是没写的（`wash_write_read`）；反过来先读、放屏障、后写也一样，读到后来的数（`wash_read_write`）。
      ② 同一号隔几帧重采，答的是上一回的（`stamp_ring`，错 85 回）；③ 紧跟在拷贝过程后面采的全是 0（`stamp_busy`、`stamp_many`）；④ 查询堆第 31 个起建不出来（`stamp_heaps`）。
    - **草稿里引进来、审查三遍挑出来的，都先造出错的样子再改**：① 上屏以后交一条只采时间的列表，答的是上屏以前的号码，围栏的值往回走，等它的人永远等不到（底座里没有真窗口，题考不到；
      在 Wine 里真开窗口跑，头一版草稿 4 回错 4 回，围栏停在 11，该是 12）；② 清完深度换成只读的深度视图、同一趟里又当贴图读，读到没清的（`wash_read_depth`）；叠着放的两张轮着清，后清的先落（`wash_alias`）；
      ③ 合用前一条列表的时间戳，要是那次早就采完了，答的时刻比交它的时候还早（`stamp_not_before`，150 回错 94 回）。加了下限，三种填法量下来：
      定在交给我们的时候，后一条很长、编它的十来毫秒也算成显卡在忙（`stamp_encode`，11.9 毫秒）；定在显卡真开始做它的时刻（`GPUStartTime`，和时间戳是一个钟，量过 600 次差 0），没牵连的后一条会先开工，又倒退了（`stamp_between`）；
      用的是真正交给显卡的那一刻。还差的一点：显卡要是正歇着，从交到醒过来开始做要半毫秒上下，会算进去。
      ④ 解析到默认堆的那条路，下限在编的时候就读死了，那时还没填，等于没有（`stamp_encode` 的 bare，12 回里 7 回）；现在等这一条要交出去时再填进对照表。
      ⑤「先看一眼」判宽了：和定死的数、不相干的数比的，顺带还写别的格子的，也被挪到前面（`peek_gate`、`peek_turn`、`peek_ids`）。收紧以后影之刃零那一帧能提前的 49 个一个没少。
    - **走动**（第 73 局，同一版，脚本按键：站、右转、左转、往前走 12 秒、往回走）：站着 16.7 毫秒、58 到 59 帧；转视角 13.1 到 13.2 毫秒、59 到 60 帧；往前走 12.8 毫秒、59 帧。
      两次上屏隔多久，中位和九成五都是 16.7 毫秒，最长的一次 67 毫秒（左转时）。存档跑前跑后一样。脚本先转的视角，转完镜头朝下、画的东西少，所以这几个数**偏好看**，要平视着再走一局才算。
    - **提交前又审了第四遍**（只看第三遍的改法），挑出四条，也是先造出错的样子再改：① 还是「先看一眼」：拿 a 比、写的是从 a 算出来的更大的数，比不过这一格就去写另一格，照样判成能挪。
      以前是「哪些写法有毒」一样样排除，审一遍多一种；改成上面那条只认一种写法的规则，每一步都能证。新出的九题里旧判法错五题。游戏存的 5.4 万个着色器里有 110 个（材质把深度又改过一遍再写）写的数和拿来比的数不是同一个，旧判法照样让它挪，可能出错；
      别的 2012 个一个没少。② macOS 26 以前，正数着遮挡查询时碰上屏障，断开一趟画就只数得到后一段（那时的系统不会隔着渲染过程接着数）：数着的时候不断开（假装成旧系统跑，改前 128、改后 256，真 Windows 256）。
      ③ 开着诊断（`.split`、`time`、`passes`）时，解析到默认堆的下限填晚了，300 次里早了 108 次，改完 0 次。
    - **整机死机一次（2026-12-22 05:47，系统自己重启），原因没查清，证据比 12-21 那次多**：系统报告写的是「界面服务 120 秒没应答」。死机前系统自己拍的快照里，显卡驱动自己的线程
      （`AGXHardwareWorkLoop`）拿着一把锁不放、睡着等，界面服务交活、活动监视器读数、Claude 的窗口、放掉显卡对象的线程全排在这把锁后面，等了 32 秒以上。没有「显卡卡住、已重启」那种报告，所以系统也没去救。
      对时间线：05:45:33.2 `ours.sh` 最后一份探针（`TICK_BLOCK=64`）正常退出，05:45:33.5 界面服务留下最后一行日志；`repeat.sh` 的七份那时刚起，还没走到建 Metal 设备，是后来被它拖住的，**不是起因**。
      排除了：着色器写死循环（探针最后几步都等显卡做完才退）、内存不够（报告里不紧张）、七份抢显卡。没排除：两个半小时以前我们几次把显卡弄到「已重启」（03:09，题里一条画 100 万圈那次），重启过的显卡驱动后来更容易出事。
      公开资料里没找到同样的现象和触发条件；驱动不反汇编，所以到此为止，**没有再造一次去验**（代价是整台机器死机）。12-21 02:09 那次界面服务也卡在驱动里，但停的地方不一样；15:27 那次不在驱动里。
      立的规矩：显卡被我们弄到「已重启」过（`/Library/Logs/DiagnosticReports/gpuEvent-*`），那一回开机里连跑和压测能留到下次开机的就留着；死机以后先把系统报告和那两分钟的日志存下来再干别的。
    - **故意弄坏 34 处**（第四遍以前）：题抓到 30 处；第四遍的规则又一条条拆了 10 处，抓到 7 处，另 3 处（有没有符号、往组内共享的内存里存、比的结果不是拿去跳转）留着当保险。「没有活的长列表后面不接着合用」题考不到（要两条队列正好插进来），另写了多线程压测：三条线程各当一条队列，乱着交长短列表，数同一条队列的时刻倒退几次。弄坏的 8.4 万回里倒退 6 次，改好的 8.4 万回 0 次，v5-71 那一版 2.6 万回里 7.5 万次。
      还抓不到的 3 处留着，为什么写在这：格子有没有等着读的（靠时机）、画过的目标放屏障（合法的程序都会换目标）、早就跑完了的不合用（答案差不到一毫秒，只为准）。
    - **数据竞争检查器**跑同一份压测：0 处。头一遍报了 7 处，都是交给 Metal 的完成回调（检查器看不见 Metal 里面的先后）；在交出去和回调开头各标一下先后，再跑两遍都是 0。
    - **划掉的线索**（都量过）：编码器之间少放栅栏，不省；1846 次间接计算的那个着色器平时只占 0.2 毫秒；屏障本身便宜；无损压缩开关没差别；逐个过程计时那种模式里的几百微秒空档是量法造成的，平时每帧空闲只有 0.03 毫秒。
    - **还贵在哪**（第 69 局，把时间轴平摊到每类过程，毫秒）：硬件光栅 2.0，软件光栅 1.7（84 次计算、两趟），材质 1.2，单开的小过程 0.7（约 88 个：21 个夹在两次计算中间省不掉，约 35 个后面紧跟画或拷贝，可以挂到那个过程的开头，估计省 0.15），
      全屏后处理的一条画 0.6，26fbc0d5 那七步 0.55，阴影 0.54。
    - **没补的**：在显卡上解析刚采的时间戳（目标是默认堆，CPU 写不了）仍可能读到格子里的旧数（v5-38 就知道；压测 3.6 万回里倒退 1.3 万次，v5-71 那一版 2.6 万回里 7.9 万次）；没写过的纹理在 macOS 27 上是洋红色，真 Windows 一般是 0。两条都记进 BACKLOG B125。
  - **v5-71（着色器自己存盘：第二次开起不再现编编过的，关卡里的停顿 3.6 秒 → 0.14 秒，一进关卡画面就齐；探针 845 / 845，存盘 33 / 33）**：
    - **停顿的根子**：系统按源码给每个程序存着编好的着色器，存到约 4 GB 就不再收；影之刃零早满了，每次开都把编过的从头编。没编好的管线引擎先不画，所以以前一进关卡少木板路、灌木、树影，过一会儿才冒出来。
      **少画了东西，帧率会虚高**：v5-70 表里「刚进关卡 57 帧」是缺着东西量的，画齐了是 49 到 50 帧。
    - **做法**（`base/d3d12/unix/store.h`，全是公开接口）：编好的管线装进 `MTLBinaryArchive`，一格最多 64 条，满了或攒了 5 秒就存成文件；下次开拿这个文件当库（`newLibraryWithURL`）取函数，再当现成答案（`binaryArchives`，要求没命中就答失败）建管线。
      只收编了 15 毫秒以上的（系统的缓存没接住的）。翻译的结果（用哪些资源、输入输出是什么，不含译文）也存一份，5.4 万个着色器 27 MB，第二次开一次都不用翻。
      键是源码、编译选项、管线状态的摘要；漏了一项也不会用错，对不上时系统答没有，照常现编。放在 `~/Library/Caches/Keainie/shaders/<系统版本、显卡>/`，最多占 min(4 GB, 磁盘剩余的一成)，满了丢最久没用的，坏了退回现编。
    - **影之刃零（最低画质，开着交完记录；量的是进关卡后同一段约 63 秒的路线）**：
      | 局 | 存盘 | 翻译 | 现编的着色器库 | 60 毫秒以上的停顿 |
      |---|---|---|---|---|
      | 53 | 空的 | 64327 次、625 秒线程时间 | 几乎全部 | 15 次共 3641 毫秒 |
      | 57 | 空的（最终版） | 63555 次、692 秒 | 3506 | 4 次共 1154 毫秒 |
      | 58 | 第二次开 | 0 次 | 3043，以前编过的 14 个 | **1 次 138 毫秒** |
      | 60 | 第四次开（提交的这一版，翻译器的摘要变了所以重翻） | 64261 次、699 秒 | 2008，以前编过的 0 个 | **1 次 65 毫秒** |
      从启动到稳定 60 帧：约 90 秒 → 35 到 40 秒（第 53、56 局）。引擎每次开都从五万多条里预编不一样的一批，所以每局还有新的要编，开几局才会越来越全；四局攒了 1.4 GB。第 58 局那 14 个是上一局停掉前几秒里编的，没来得及存。（提交说明里写的「重编 0 个」是第 58 局还没收就数的，以这里为准。）
    - **审查挖出来的一处差点白做**：头一版一个档案装满以前反复存。上一回存完以后要是装进去的都是里面已经有的，系统答「存不成」，头一版当成磁盘满了，**这一局从此什么都不存，也不出声**；第 55、56 局都是这样断在进关卡以后，丢了 587 和 478 个，下一局又编一遍。
      改成一格只存一次、存不成要打一行。教训：**「失败就关掉」的分支一定要出声**；「每局都还编几百个」当时猜是没来得及存，改了等的时间，没去看那一刻到底发生了什么。
      另外修的：带几何着色器的管线只存不取；编译选项没算进名字（以后改了会拿旧的用，还看不出来）；换了位置时会把名字像的用户文件夹整个删掉（现在只删认得出是自己写的）；开着苹果的着色器检查时读档案会崩（关掉存盘）；
      程序一口气预先建的和平常建的分开装，前一批最多占一半。
    - **翻译器提速和修正**：缓冲一次读写几个分量的成组读写；半精度换单精度让硬件做（看得见 NaN 的位时才走慢路）；整个着色器都要精确时，程序没要求精确的那几条放开。最贵的 22 个着色器合计快 6% 到 7%；
      **到游戏里量不出来**（同一个角度每帧显卡忙 19.8 到 20.0 毫秒，换之后 19.7 到 19.9）。修了两处错：半精度换出来的 NaN，`x == x` 答成相等（写了 precise 也一样）；从描述符堆里取的整数可读写纹理整个编不过（游戏存的里有 78 个）。
      探针 `pack_` 4 行，旧版错 2 行，弄坏 6 处都抓到。取负遇到 NaN 答哪一个没有规定，真 Windows 的软件适配器给处理器的样子，题里归成同一个。游戏存的着色器全部重翻重编：54949 个都翻得出，还不会的 149 个和以前一样（基本都是光线查询），编不过的只剩 14 个（只配几何着色器用、没有位置输出的顶点着色器，单独编不了）。
    - **存盘的比对**：`tools/d3d12-probe/store.sh`，冷、热、改坏、截短、写了一半、换翻译器、关掉、强行停掉再开、满了丢谁；弄坏 8 处都抓到。没考的写在文件头。`ours.sh`、`repeat.sh`、`hang.sh` 关着存盘跑，不写用户的文件夹。
    - **下一个上限是显卡**：画齐的开场角度，显卡每帧忙 19.6 毫秒（计算 10.1、渲染 7.6、**单独开的小过程 1.6**、拷贝 0.3）。小过程一帧 254 个：清屏、采时间戳各开一个编码器，里面什么都不画。清屏能并进后面那一趟画的开头，时间戳能挂在别的编码器上，是下一轮头一件；
      其次 `ca1eeb96897a709c` 一帧间接算 1846 次、1.5 毫秒，像是大多数是空的。
  - **v5-70（进关卡时自己退出查到了、修了：每种格式能怎么用照真 Windows 答；并排的计算读间接参数不等前一个，修了；VC 运行库先用原版；探针 841 / 841）**：
    - **进关卡自己退出**：引擎建水面模拟（Niagara）时问每种格式能不能「带类型地读写」，我们 `CheckFeatureSupport` 的 Support2 一律答 0，它找不到能用的格式，初始化失败，之后随机撞上就退。
      怎么查到的：把每一局运行日志里「找不到格式」那条错误出现几次，对着退没退列成一张表，没退的 17 局都是 2 次以上，退的 7 局都只有 1 次（退在第二次之前）。
      现在照表答（`base/d3d12/format_uses.h`，一行一个标志，从真 Windows 的答案减去我们没做的）；显卡报的读写档不够（Metal 的 `readWriteTextureSupport` 不到 2 档）就只答 32 位单通道那三种。
      探针 `typed_`、`info_format_`；真 Windows 答行、我们答不行的，连同为什么，全列在 `tools/d3d12-probe/answers/format-gaps.tsv`，`ours.sh` 盯着：多答一个不行，少答的要和单子一样。旧版还多答了不少（比如整数格式能采样）。
      **修好以后的局数**：第 42 到 52 局开了 11 局，一局都没自己退出（第 47、50 局只到主菜单）；修之前 19 局里退了 4 局。没退出不能证明再也不会，接着看。
    - **报的能力变了，等于打开一条新路**：引擎知道格式能读写以后，打开了以前关着的一整批效果（多了 105 种计算着色器，像是整套间接光），第一关近处全黑。
      根子在上一轮的「计算并排」：两个并排的计算编码器挨着，后一个照前一个算出来的间接参数算，**Metal 不等前一个**。小程序量的：只看照着算的那个着色器用了什么，
      没用到组号、组内号、simd 内的号、组数的必错，用到了的都等；排队的编码器、隔着渲染或拷贝的、分在两个命令缓冲里的、间接画，都等。
      修法：并排的计算编码器关的时候放行一道栅栏，下一个计算编码器开头等它（`Recorder::steps`）。探针 `order_indirect_alone`、`order_indirect_pair`（旧版两行都错，新版对）。
      出题走了三次弯路才考到：头两次两边碰了同一块别的内存，第三次的着色器用了原子加（翻出来带 simd 内的号）。**写「先后」的题，先用原生小程序找到必错的样子，再照着出**。
    - **帧率上不去、像垂直同步的毛病（用户报的）**：不是垂直同步。游戏开着补帧，画画一条队列、补帧和上屏另一条队列，用围栏互相等；我们以前真在 CPU 上等 GPU 做完才交下一帧，两条队列互相干等。
      现在同一台设备的几条队列本来就排在一条 Metal 队列里，先后按交的次序已经对了，等别的队列推过的围栏不用在 CPU 上等（`Queue::Wait`），只有从描述符堆里直接取资源的才真等。
      交命令也换到队列自己的线程上，不占游戏的线程。改的时候出过一个毛病：两条队列各有一个推围栏的线程，后推的先到，围栏倒退，`order_queues` 连跑 8 遍抓到两遍；现在推围栏统一记账，按号码推（`DueList`）。
    - **编命令太慢，一帧 12 到 19 毫秒，刚进关卡就卡在它上面**：拿每帧的条数和用时做最小二乘拆（`cost.py`），看清三样：一帧 65 到 73 个命令缓冲是空的，白花 2.3 到 5 毫秒；每条计算 15 到 20 微秒，大半在重绑没变的东西；全在一条线程上。
      改了四样（`gpu.mm`）：①一串命令只改状态、没有活的，不交命令缓冲（`only_state`）。②着色器要的资源从根签名的哪一项来，对一遍记在管线身上（`Plan`）；根参数没变的不重找，已经绑着的不重绑（`Bound`）。
      ③类型缓冲的视图不再拿拼出来的字符串当键。④几条列表同时编：先在 Metal 队列里占好位置（`enqueue`，文档说 GPU 照占位置的先后做），再各找一条线程去编。
      占了位置不交会堵住别的队列，所以等画布、等现编管线都放在占位置之前。`KEAINIE_D3D12_ENCODERS=1` 退回一条线程；`ours.sh`、`repeat.sh` 每次五种跑法都比。
      审查员挑出三处「没变就不重绑」漏记的账，都先造出必错的样子再修：缓冲多到排进顶点缓冲位置的着色器（影之刃零有 97 个）和带顶点缓冲的交替画，互相顶掉；中间设过一条没建成的管线，这期间换的顶点缓冲丢了；
      表里放的描述符和着色器声明的不是一种（不去读就合法，问过真 Windows），照格子里的种类绑会顶掉别的资源。探针 `share_` 4 行，旧版错，新版对。
      第二路审查（先后和多线程）又挑出六处，都是先量到再修：① 从描述符堆里直接取资源的列表，Metal 看不见它碰了谁，和前后两条列表之间没人排先后（读到旧的，几乎每回都错）；
      现在这种列表等该排在它前面的真做完才交，后面的也等它（探针 `across_` 3 行，弄坏两处都抓到）。② 上面那个等以前占着编命令的名额，另一条队列会被堵 9 到 28 毫秒；挪到占位置之前，0.01 到 0.07 毫秒。
      ③ 一次交里取两回「没做的命令」，头一回的被盖掉。④ 程序没等显卡做完就退出，编命令的线程还在查已经析构的表，6 次崩 5、6 次；编译加 `-fno-c++-static-destructors`。
      ⑤ 开着记录时上屏那一行可能把前后两帧混在一起。⑥ 可读写纹理外面的比较交换，Metal 一直答「没换成、原值 0」，照「失败了再来」翻，比较值是 0 就永远出不来，显卡卡死；现在来回有数（`cas_` 2 行）。
      顺带：空的可读写缓冲以前写得进替身、别的空视图就读到它；现在带类型的整个挪到视图外面，别的换单独一块。空的可读写纹理写进 (0,0) 的还留得住，记在 B125。
    - **快慢**：同一段路线（最低画质，交出 1920×1080 补到 2560×1440，屏幕 60 赫兹，开着交完记录），每秒真的亮在屏上的帧：
      | 路段 | 围栏改之前（第 44 局） | 第 48 局 | 编命令提速后（第 51 局） |
      |---|---|---|---|
      | 刚进关卡 26 秒 | 38 | 49 | **57** |
      | 右转 | 没量 | 58 | 58 |
      | 左转 | 56 | 59 | 58 |
      | 站着 | 没量 | 58 | **59** |
      现在显卡每帧忙 12.7 到 15.4 毫秒，加上空等 2.3 到 4.5 毫秒，正好压在 16.7 毫秒的线上：剩下的一两帧要靠减显卡的活。量的时候帮手在编东西的那几段不算；第 51 局头一段站着的 7 秒里停了一次 0.8 秒（现编着色器），那段只有 52 帧，表里是后一段的。
      第二路审查那六处修完以后（第 52 局）：刚进 56、右转 58、左转 58、站 59，没退；这款游戏一条都没有从描述符堆里直接取资源，所以多出来的等对它没有代价。
    - **切成全屏画面就不动了（用户在游戏设置里碰到的）**：`SetFullscreenState` 以前答没做，虚幻一直重试、不再上屏。现在做了：去边框、盖满显示器、`GetDesc` 答不是窗口模式，切回来窗口回原处；`ResizeTarget` 也做了。不改显示器的分辨率。
      CI 的真 Windows 没接显示器，切进去问不了，`ours.sh` 照公开文档核对我们的；切回来、改大小、参数不对那几种真 Windows 答得出，照它。
    - **深度格式**：带模板的 8 种不许当渲染目标；R24_UNORM_X8、X24_G8 这几种能当深度缓冲建（`deep_` 14 行）。还没改的几处记在 BACKLOG B125。
    - **转视角还是卡（用户报的，画质调到最低也卡）**：用户说换上第二版（围栏不在 CPU 上等）以后好多了；现在左右转和站着一样快，见上面的表。**剩下的停顿查到根子了，下一轮修**：进关卡以后后台那两条编着色器的线程一直是满的，编的是以前每一局都编过的（第 51 局 100 毫秒以上的、第 49 局也编过的 575 个，514 个又从头编了一遍），系统的着色器缓存早满了、不再收（v5-61 量的）。
    - **VC 运行库**：装了原版、或者程序自己带了一份的，先用原版（`crates/keainie-wine/src/vc_runtime.rs`）；影之刃零的启动器按说不用再手工加覆盖（没用真原版跑过）。
    - **除法**：真 Windows 的单精度除法和 IEEE 逐位一样（`divide_` 22 行），我们现在的也全对。更快的写法离线核对过 1600 万对任意位，带范围保护的一个不差，14.4 → 9.5 毫秒；下一轮和别的翻译器改动攒成一次做。
    - 工具进仓库：`ask.sh`（出题、编着色器两种用法）、`repeat.sh`（五种跑法各连跑几遍）。
  - **v5-69（地面不黑了、人物身上的小黑点没了：换格式拷贝、读模板图；计算能并排就并排，每帧显卡忙 72.1 → 51.4 毫秒；探针 329 / 329）**：
    - **地面发黑、转身时东西闪**（用户报的）：游戏把深度图拷进一张单精度的图，再从那张读。文档许可同一类型族、每格字节数相同的互拷，Metal 的拷纹理不认深度和颜色互拷，
      我们拷了个空。改成格式不同时过一个中间缓冲。探针 `recast` 深度互拷 4 行。
    - **照说明书补的保证**：像素着色器标了先做深度测试（earlydepthstencil）的照做；位置、深度、标了 precise 的四则和取余不让编译器改写；
      比较、取大取小、夹到 0～1 照 DXIL 说明里 NaN 的规矩。探针 `early_`、`precise_`、`strict_`。**后加的几行改之前也全对**，所以是补保证，不是修好了什么，别当成画面变好的原因。
    - **计算并排**：Metal 的计算编码器默认一次一次排队，D3D12 只在程序放了屏障的地方才要等。一帧 731 次计算里 534 次和前一次之间没有屏障。
      现在用并排的编码器，程序放屏障、清资源、直接算换了管线才等；间接参数是这个编码器里刚算出来的，就换一个编码器再读（苹果的文档只保证「这个过程开始以前」写好的参数）。
      第一关原地站着、开着交完记录，来回切 5 遍：**每帧显卡忙 72.1 → 51.4 毫秒，其中计算 43.9 → 26.3**，每遍差不到 0.5 毫秒（改完视图和登记以后第 34 局又量了 3 遍：71.4 对 51.5）；两种排法的截图差（3.54）和同一种排法隔几秒自己的差（3.62）一样大。
      `KEAINIE_D3D12_CONCURRENT=0` 退回一次一次来。探针 `order_` 10 行，`ours.sh` 每次把三种排法都跑一遍，答案要一字不差。
    - **人物身上的小黑点**（用户报的）：读**模板图**的视图没做对。引擎把「这个像素归哪组灯管」写在模板里，再用 `X32_TYPELESS_G8X24_UINT` 视图抄成一张整数图；
      我们把这种视图给成了整张深度图，深度的位当整数读就是随机数，照人物的补光一半像素算「不归我管」，就成了黑点（剑被别的灯错照成沙黄色也是它）。
      改成用 Metal 只看模板的格式，再用视图自带的换分量把数放到 G。真 Windows 答的：模板在 G，R、B 是 0，A 是 1；深度只在 R，别的分量也是 0、0、1（Metal 会把深度抄到三个分量上，一起改了）。
      顺带做了 `Shader4ComponentMapping`（读的时候换分量，以前不理）。探针 `planes_` 14 行，旧版错 13 行；故意弄坏 7 处都抓到。
      问的时候学到：看模板的视图 `PlaneSlice` 要写 1，写 0 真 Windows（WARP）把设备摘掉。
    - **黑点是怎么定位的，也是这一轮最大的教训**：猜了三次都错（两遍画的深度没对上、接触阴影、环境光遮蔽），每次都像那么回事；
      最后做了「当场换着色器」，把补光着色器读到的每张贴图直接画在屏幕上，几分钟就看见是哪张花了。**画面问题先把中间图画出来看，再下结论。**
      藏掉一个计算，它写的贴图停在上一帧，画面会「没变化」，不能当成不相干的证据。
    - **提交前审查挖出来的两样（都先实测再修）**：① 视图拿着它的纹理、纹理又拿着挂视图的字典，程序放掉以后谁也放不掉：小程序量过，20 张 4 MB 的图漏 80 MB，断开以后不漏。
      以前换格式、只看一级的视图就漏，这一轮让深度图也都挂了视图，会漏得更多；探针 `freed_memory` 盯着。
      ② 描述符堆里留着已经放掉的资源的旧格子，着色器声明了、这回不读它，真 Windows 照样算；我们直接拿那个地址当对象用，**访问越界**（探针 `freed_` 4 行，旧版一跑就崩，最普通的贴图也崩）。
      现在描述符能指的对象都登记，放掉时除名，除了名的当没给。交完记录里踩到会写「旧格子」：影之刃零第 34 局 0 次，但那一局本来就没退出，所以它是不是下面那条自己退出的原因**还不知道**，要看退出的那一局里有没有。
    - **整机卡死一次（2026-12-21 15:27，用户强制重启），原因没查清**。当时同时在跑：游戏第 27 局、故意弄坏「先后」的测试。头一个说法是弄坏的测试让 GPU 拿乱数去跑，
      反查推翻了：最可疑的两处弄坏都一秒左右正常跑完，之后游戏又正常交了 22 秒以上的活。剩下两个嫌疑：游戏带着没做完的活自己退出（就是下面那条）；
      早先第 25 局停在内核里收不掉的进程（占着 6.7 GB）。第 25 局本身是当场藏掉了一个算个数的计算，后面的间接算读了没写的数，被保险停掉的。
    - **没修：进关卡加载时自己退出**，走到关卡加载的 19 局里有 4 局（更早还有 2 局同样的结尾）。六次一模一样：游戏进程自己没了，一句话没留；
      启动器的主线程把它的退出码原样交回来，是 5（访问越界 `0xC0000005` 截成一个字节正好是 5，还没证实）。没有游戏的崩溃文件夹，也没有系统的崩溃报告（所以不像 Mac 那一半崩的），GPU 上只剩排着队的活、没有卡住的。
      日志里「等锁」那行不是原因：没退出的局也有，抓到的快照里是编着色器的线程在排队等系统的编译服务。
      `run.sh` 已经默认带 `WD=+seh,+loaddll`：第 34 局没退，只见线程命名和调试输出两种正常的异常；下回再退就有地址。
    - 立的规矩：往缓冲里写数、从描述符堆取资源的计算，当场控制一律不让藏，点了名又不让藏的会在交完记录里写一行「不藏」；弄坏「先后」的测试不和游戏同时跑，一次一处，在拷贝里弄，每处之后查 GPU；
      开游戏前先查有没有收不掉的旧游戏进程，有就先重启；自动按键的脚本，两分钟内有人动过键鼠就不按；下结论前先让反查的人对时间线。
    - 新的诊断（都靠交完记录旁边的 `.ctl`，或者环境变量）：`passes <帧数>` 每个编码器的起止时间、`order <0|1|2|9>` 当场换计算的排法、`always <像素着色器>` 深度总是通过；
      `KEAINIE_D3D12_SWAP=<文件夹>` 用里面的 `<着色器名字>.metal` 顶替翻出来的，文件一改，跑着的管线几秒内跟着换；把着色器读到的贴图直接画在屏幕上，或者按屏幕分成几条横带、每条换一种算法，一局就分得清是哪一步。
      `KEAINIE_D3D12_DUMP_WANT=*` 把进游戏以后才建的着色器也存下来：以前只存加载时没建成的，一帧用到的 698 个漏了 419 个；这一局从 14116 个涨到 54949 个（1.4 GB，只放本机）。
    - 故意弄坏：精确运算 5 处抓 4 处，拷贝 3 处全抓，深度 3 处抓 2 处，先后 4 处抓 2 处；抓不到的记在 BACKLOG B125。放掉了的资源 4 处全抓到。游戏存的 54949 个着色器全部重翻：老的 14116 个一个没变，新存的 40833 个里翻得出的全编得过；还不会的 149 个，基本都是光线查询。
  - **复盘（v5-66～69，四轮；早一轮做，因为正好交了一样看得见的）**：① 对照目标没歪：第一关从满屏错三角形到地面、人物、竹林都对，四处都按一类修（真当整数是 -1、叠着放的缓冲、换格式拷贝、看模板的视图），代码里没认游戏。
    ② 哪里慢：黑点猜了三次、改了两样不相干的，花掉大半轮；把中间图画出来以后几分钟就定位。进一次游戏 6～9 分钟，一轮进了十来次，远超自己定的两次。
    ③ 下一步：先抓自己退出（崩溃插队），再提速（每帧显卡 51 毫秒，先动时间戳小过程和清屏），主线轮欠着，抓完退出就插一轮。
  - **复盘（v5-70～74，五轮）**：① 对照目标没歪：四轮修的都是用户玩的时候说出来的（帧率上不去、过检查点卡、会掉帧），第五轮把东西交到启动器里；代码里没认游戏。
    ② 哪里慢：最贵的两次都是「量的不是用户走的那条路」：脚本里留着的老开关让好几轮的停顿数都是假的（v5-73）；脚本绕开了覆盖层和内置运行库，用户一开就崩（v5-74）。
    以后每轮至少有一局从启动器、从 Steam 里开，什么都不绕。③ 下一步：老字节码收尾让覆盖层能开着，再问用户换不换新版 App；然后拿第二个 D3D12 程序验泛化。
  - **复盘（v5-75～91，十七轮，早该做了）**：① 对照目标没歪，但只走了一条腿：D3D12 从「能进关卡」到「一场仗 57～59 帧、和 60 帧的屏幕差一两帧」，拿两批没见过的程序（bgfx 56 个示例、Godot 20 步）考过，为影之刃零写的东西换个程序只要补六样；
    目标清单上别的软件这十七轮一格没动，主线轮也欠着。② 哪里慢：好几轮的「快速转视角」镜头其实没转；同一处毛病靠猜改了二十来回，早把中间的数画出来就不用猜。
    ③ 下一步：短期计划的甲、乙、丙、丁都过了。先还主线轮：头一件是用户报的 Steam 顶上标签闪黑（BACKLOG B124，挂了两天），再从目标清单上挑一批低档的软件往上推，D3D12 只跟着新程序撞出来的补，不再预先补冷门功能。
  - **M9 复盘（v5-93～97，五轮）**：① 对照目标没歪：清单上用的人最多的三个日常软件在自己写的底座上真能用了，另有十几个常见的开源程序也开得起来，
    目标清单底座这一栏第一次和默认运行时打平（都还剩 77.0%）。补的都是通用的，软件名只出现在验收脚本里。② 快在哪：拿真软件撞、先问真 Windows、十几路并行；
    慢在哪：合并的当口。五轮里自己合坏过四处，三处整套检查看不见，是开真软件才发现的，所以小题、三个软件的验收都进了整轮；另有一批会丢数据的（删、改名认错文件）修了四遍才让核对的人挑不出，
    这种活应该先写清规矩再写代码。③ 下一步：M10。先让登记项留到下一次开程序（64 位也缺，装什么都白装），再把 32 位那份探路重写进来；并行几路照周额度排，不再一次十几路。
  - **短期计划（2026-12-21 定，v5-66 起大约 6～8 轮；**v5-91 做完**；用户要的，是起点不是规定，当轮的 agent 看当场的数据改，改了写一行为什么）**。
    一句话：**先把影之刃零头一关画对，再量快慢，再拿第二个程序证明是按一类修的**。现在的位置（v5-77 改）：甲过了；乙快做完：着色器自己存盘（v5-71）、每帧显卡 19.6 → 16.8 毫秒（v5-72），第一关开场的角度 57 到 59 帧/秒（屏幕 60 赫兹，最低画质）。平视着走动 58 到 59 帧、转视角 56 到 60 帧（第 74 局，着色器还在头一遍编）；用户自己转 57 到 59 帧（第 75 局）。过检查点的停顿 1238 → 62 毫秒（v5-73）。自己写的 D3D12 接进了启动器，自己选才用（v5-74）。老字节码（着色器模型 4、5）和常见用法两批收了（v5-75～77），Steam 覆盖层开着就能玩，用户平常从 Steam 里点开始的路子通了。**下一件：每次绘制的开销**（线索在下面「下一轮」），同时跑 56 个 bgfx 示例看还有哪些没做（丁）；乙只剩打起来的帧率，等用户玩的时候记。
    v5-74 当时为什么先接启动器：以前只有本机草稿里的脚本能用它开影之刃零（把两份 dll 拷进 DXMT 的文件夹、再给七八个环境变量），用户自己从启动器开走的还是旧路，打不开；做了十几轮的东西用户拿不到手，打起来掉不掉帧也只有用户玩才量得到。
    顺带还上欠着的主线轮。从哪下手：图形后端在 `crates/keainie-core/src/graphics.rs`，装组件、换文件夹在 `crates/keainie-wine`（`components.rs`、`lib.rs` 里给 `WINEDLLPATH_PREPEND` 的那段）；
    着色器存盘的位置照 ADR 0278 按环境给 `KEAINIE_D3D12_SHADER_STORE`；`KEAINIE_D3D12_EXPLORE=1` 还要不要，先量没有它开不开得了；D3D11 还是 DXMT 的，两份 dxgi 怎么并存要先想清楚（DXMT 的 D3D11 不认我们的适配器，主菜单的视频就卡在这）。
    打起来的帧率等用户玩的时候记（交完记录开着，用 `tools/gpu-health/frames.py` 看）。
    - **甲、画对（预计 2～3 轮，台阶 E 的前一半）**。次序按「一处错毁掉多少画面」排，不按难易：
      1. 设顶点缓冲没做成（关卡里九万多条，最像「巨大的错三角形」的原因）。先看运行时日志里那 20 行诊断是哪种情形，出题问真 Windows 再修。
      2. 「算：没有计算管线」每帧都有：**先弄清是哪个着色器**（把着色器名字带进没做成的原因里），别先认定是光线查询。
         我们照实报的是不支持光线追踪（OPTIONS5 没答），引擎照理不该在画面里用它；要是用的其实是 WaveMatch 或超过 8 张可读写纹理的那个，活小得多。
         真是光线查询再做（苹果有公开接口，按一类做，工作量 1～2 轮，算探路）。
      3. 每修一处都拿**同一个位置的截图**比（进关卡后不动，开场站的那个位置）；把这张图和「命令没做」的条数当这一段的记分，只许变好。
      4. 剩下的零碎（间接画带几何着色器、条带领头顶点、几个桩）等画面看得出是它们的毛病再做，不预先做。
      算过：开场位置转一圈，截图里没有错三角形、黑块；调用记录里「命令没做」每帧 0 条。把前后对比图发用户。
    - **乙、量快慢（1 轮，台阶 E 的后一半）**：关掉交完记录量帧率、几个核；`sample` 看 CPU 花在游戏里还是我们这一层；
      最贵的一处改掉、附前后数字。记分牌那一行换成算数的数。和 CrossOver 成品并排比要用户点头（NEEDS_YOU 里记着），没点头就只记自己的数。
      线索（v5-68）：交出去的命令缓冲六成以上是空的（一帧约 64 个，空的约 39 个）；一帧 1152 条画和算，先量 GPU 的时间花在哪几个渲染过程和计算上，别先动 CPU。
      已知的候选：网格着色器里一个字节一个字节拼顶点、清纹理一次一个计算调用、每次交命令前扫管线。
    - **丙、视频（1～2 轮，探路）**：主菜单背景和过场的视频要 D3D11 设备。这是换掉 DXMT 的入口：先做够视频解码用的最小 D3D11，
      共用 D3D12 这套 Metal 那一半；三条路见 v5-63，3 次不通走稳的（让 DXMT 认我们的适配器）。
    - **丁、泛化（1 轮，放在甲、乙之后）**：找第二个 D3D12 程序（用户 Steam 库里的，或者官方来源能下的免费演示），不改代码先跑一遍，
      数它撞上几处新的没做；撞上的按一类补。这一轮回答「攻下一个 3A 到底带出来多少通用的东西」，数字进手册。
    - **主线轮（每 4 轮 1 轮，已经欠着）**：插在甲做完以后。候选：VC 运行库（装了比内置新的原版就用原版，一类问题）、B123（着色器缓存按程序分开，
      直接缩短每次开游戏的 5 分钟）、B122。
    - **一直带着的**：开游戏一律套两道保险（库里的、`stall.py`）；每轮最多进两次游戏，进之前想好要看什么（一次 5 分钟是现在最慢的一环）；
      `ask.sh` 和故意弄坏的脚本进仓库；每 5 轮复盘。岔路口照探路规则：一条路 3 次不通就换。
    - **不在这个计划里的**（故意不做，免得散）：Rosetta 以外的指令翻译（M8）、程序这一侧系统库的重写、别的里程碑。甲到丁做完再排。
  - **M7b 接下来（v5-65 改；是起点不是规定；大的先后看上面的短期计划，这里是零碎的清单）**：
    1. 关卡里画面乱：先看运行时日志里「顶点缓冲的地址找不到」那 20 行是哪种情形（正好在缓冲末尾且长度是 0？放掉了的缓冲？放在堆里、保留的资源？），
       按情形出题（规范说顶点缓冲读过界答 0）再修；修完看截图里的错三角形还在不在。
    2. 光线查询（约 130 个管线，关卡里每帧都有「没有计算管线」的算）：苹果有对应的公开接口，按一类做；WaveMatch 一个。
       画面对了以后再量帧率、几个核、几瓦进记分牌（台阶 E 的验收；要关掉交完记录量）。
    2b. 头一遍在关卡里 80 秒处做不完的那个命令缓冲（22 条带索引的画）没再出现；再出现时库里的保险会报设备挂起，照交完记录查。
    3. 间接画带几何着色器的管线；几何着色器发的条带里单数个三角形的头一个顶点（还没出题）。
    4. ~~主菜单背景的视频~~（v5-81 做了）；过场里的视频走的是不是同一条路还没看；解出来的画直接进显卡的纹理还没做，现在多一趟内存拷贝。
    5. 超过 8 张可读写纹理的计算着色器（这一轮日志里又见到一个）。
    6. 性能：网格着色器里顶点是一个字节一个字节拼的、一组只有一个线程；清纹理一次一个计算调用。
    7. 用过两轮的工具进仓库（流程第六条），已经进的：`ask.sh`、`repeat.sh`、`store.sh`、`stall.py`；v5-72 又进了四个：`tools/d3d12-probe/one.sh`（拿一份 dll 只看几行题）、
       `tools/d3d12-probe/ticks.sh`（时间戳多线程压测；搬的时候发现草稿里有一种命令本来就不合法、一直在报错却没人看，换掉以后 5.8 万回不倒退、不出错，v5-71 那一版 2.8 万回倒退 8 万次）、`tools/shader-corpus/compare.sh`（改翻译器前后各翻一遍，说碰到了哪些）、`tools/gpu-health/frames.py`（按段说每帧花在哪、停顿几次）。
       还没进：故意弄坏的清单。开游戏的 `run.sh`、`fresh.sh`、`hunt-6.sh` 认游戏和 Steam 的名字，留在本机（备份在 `keep-v43`，**改了当场备份**：12-22 死机丢了四个没备份的）；主线：B122、B123。
  - **下一轮（v5-100）第一条命令**（底座，M9 的三份验收，跑过）：`tools/milestones/M9-code.sh <keainie-base> <运行时的 ntdll.dll> <VS Code 1.151.1 解开的文件夹> <截图放哪>`（12 / 12），
    `tools/milestones/M9-vlc.sh <keainie-base> <ntdll.dll> <VLC 3.0.24 的文件夹> <片子>`（27 / 27），`FIREFOX_TERMS=agreed tools/milestones/M9-firefox.sh <keainie-base> <ntdll.dll> <火狐的 core 文件夹> <截图放哪>`
    （33 / 33，带那个开关就是跑的人自己同意火狐的条款，用户 2026-12-24 点过头；不带的到条款页为止，13 / 13）；软件从哪下写在脚本开头。运行时里要先装上自己写的小 dll
    （`base/dlls/build.sh <运行时>/lib/wine`）、`base/media/build.sh` 编的几个文件，和打了 `base/wine-patches` 0007～0024（0018、0019、0022、0023 留给安装包、硬链接名、换前台那三路）编的 `ntdll`、`kernelbase`、`userenv`、`advapi32`、`dbghelp`、`dwmapi`、`combase`、`ole32`、`wow64`（dll，两种位数）和 `dwrite.so`；
    拿 Direct2D 画字的程序（Inkscape、SciTE）还要 DXMT 那几个 dll。下一件：M10 的验收脚本 `tools/milestones/M10-install.sh`；会丢数据的硬链接名那一批照新的改法修；32 位的 D3D 收尾
  - **D3D12 的（v5-92）第一条命令**（跑过，`D3D12 2392 / 2392`，编 25 秒、跑 10 秒；改过代码先跑 `python3 -I tools/d3d12-probe/break.py --find`，一秒）：
    `tools/d3d12-probe/mac.sh target/d3d12-mac | tail -1`；每次绘制花多少：`cd target/d3d12-mac && KEAINIE_D3D12_SHADER_STORE= ./probe --draws 1600 1500`（一帧 262 微秒上下）；
    解码器：`tools/media-probe/native.sh`，在 Wine 里比是 `tools/media-probe/ours.sh <环境> <build.sh 编出来的文件夹>`（484 / 484）。
    **尺子**：bgfx 离屏时它的 D3D12 每帧先等上一帧做完（`renderer_d3d12.cpp` 里 `m_cmd.finish`，后台缓冲只有一号），D3D11 不等，两个不能直接比；能比的是同样会等的 DXMT 测试版 D3D12。
    采样这么跑：在 `target/d3d12-mac` 里 `./probe --draws 1600 20000 &`，等 3 秒，`sample $(pgrep -f "^./probe --draws") 5 1`。
    还能省的是「录完才编」：边录边编，或者 Close 的时候先编、交的时候核对描述符变没变，变了重编；先问真 Windows 哪些录完还能改。重放在 `base/d3d12/unix/gpu.mm`（`encode`、`ready_to_draw`、`bind`）。
  - **以前的（v5-74）第一条命令**（v5-72 跑过：`check` 答好，比对 `D3D12 890 / 890`，保险 `4 / 4`，存盘 `33 / 33`）：
    `tools/gpu-health/build.sh > /dev/null && target/gpu-health/check`，再跑下面的比对和保险的测试。
    草稿不在先 `mkdir -p /private/tmp/claude-501/s/818295191470/scratchpad && rsync -a ~/.keainie/build/keep-v43/ /private/tmp/claude-501/s/818295191470/scratchpad/`。
    跑游戏（**一律套看门狗**）：先 `/private/tmp/claude-501/s/818295191470/scratchpad/v64/fresh.sh`，后台开 Steam（命令在 `v40/pbz-direct.sh` 上面那段说明里；用完按任务停），
    80 秒后 `WD=+seh,+loaddll STALL=30 OURS=<base/d3d12/build.sh 编出来的文件夹> LIMIT=9000 /private/tmp/claude-501/s/818295191470/scratchpad/v64/run.sh <编号> <秒>`；约 4 分钟到主菜单，
    `/private/tmp/claude-501/s/818295191470/scratchpad/v62/tools/keypid <游戏进程号> 49` 按一下 Space 过标题；**先截一张看主菜单高亮在哪**（有存档时第一项是 CONTINUE），在 CONTINUE 上再按 Space 进关卡。
    不用自己看菜单、按键：后台跑 `v69/enter.sh <编号>`，等主菜单、看图确认高亮在 CONTINUE、两分钟没人动键鼠才按，再等进关卡。盯游戏、到时截图、等锁超时就抓快照：`/private/tmp/claude-501/s/818295191470/scratchpad/v67/watch.sh <编号>`（只按一下过标题，截 `menu<编号>.png`；看过高亮、按了 Space 以后 `touch v67/go<编号>` 才开始计时）。按键没反应先看最前面是不是系统弹窗（`lsappinfo front`），是就等用户，不去点。交完记录在 `~/.keainie/build/keep-v43/v64/submit<编号>.log`（重启清不掉），
    `touch` 它旁边的 `.split` 就是一条一交。自己的查看命令里别出现游戏、Steam 进程的名字（写成 `PB[Z]`、`AGEN[T]`）。游戏自己的英文日志在 `~/.keainie/logs/steam-*.log`。
    当场藏画、列画：`python3 -I v69/ctl.py <编号> list`、`shot <名字> [藏的清单]`（草稿目录里，靠交完记录旁边的 `.ctl` 文件）；数帧：交完记录里每次显示有一行「帧」。
    比对（v5-72 跑过，`D3D12 890 / 890`，约 1 分钟，七种跑法都在里面；同样三个参数换成 `repeat.sh` 是七种跑法各连跑 8 遍，约 1 分半）：
    `tools/d3d12-probe/ours.sh /private/tmp/claude-501/s/818295191470/scratchpad/base-target/x86_64-apple-darwin/release/keainie-base /private/tmp/claude-501/s/818295191470/scratchpad/rt-m7/lib/wine/x86_64-windows/ntdll.dll /private/tmp/claude-501/s/818295191470/scratchpad/v44/ours`
    存盘（v5-72 跑过，`存盘 33 / 33`，约 45 秒）：先跑过比对，同样三个参数换成 `tools/d3d12-probe/store.sh`。
    保险（v5-72 跑过，`卡住的保险 4 / 4`）：同样三个参数换成 `tools/d3d12-probe/hang.sh`，工作文件夹用 `/private/tmp/claude-501/s/818295191470/scratchpad/v44/hang`。
    出题：`tools/d3d12-probe/ask.sh answers <答案存到哪> [新行的前缀]…`（把工作区里的探针推到出题分支、等真 Windows 的 CI 答完，约 1 分钟，自动收新行、核对旧行）；编着色器用 `ask.sh dxc`，用法写在文件头。
  - **攻影之刃零的短期计划（2026-12-19 用户提的打法，v5-31 起用；上面六关的内容都还要做，先后改成听游戏的）**。
    打法一句话：**拿影之刃零当矛头，它卡在哪就先做哪；每一处都按一类修，修完就是全项目的**。这里只定方向和每级台阶怎么算过，
    怎么走、先做哪样、用什么结构，当轮的 agent 看当场的数据定，改了写一行为什么。用户许可：这款游戏随时随意用，装在本机的游戏文件也可以用
    （只拿来跑、看它调了什么、读它自带的配置和日志；不反汇编、不绕 DRM 和反作弊，游戏文件不进仓库）。
    - **每轮怎么转**：① 先让游戏（或者它够不着时最近的那级台阶）在我们自己的 D3D12 上跑一次，读它停在哪：桩打的「没做 X」、第一个答错的调用；
      ② 排在最前面的那一类就是这一轮的活；③ 照老规矩做：探针加题 → 真 Windows 答 → 实现 → 逐行一样，代码里不认游戏名；
      ④ 收尾再跑一次游戏，记下它往前走了多远。一条路 3 次不通就换。
    - **五级台阶**（过没过看得见的东西，不看写了多少代码）：
      | 台阶 | 算过 | 现在知道的、没定的 |
      |---|---|---|
      | A 让游戏开口 | 影之刃零装上我们的 dxgi.dll、d3d12.dll 跑一次，拿到它按先后要的东西的清单（公开记在 `docs/research/d3d12.md`） | 游戏经 Steam 起，先在默认运行时上试（那边认 `WINEDLLPATH_PREPEND` 和「内置」记号，DXMT 就是这样装的）；底座上哪天能起 Steam 再搬 |
      | B 过设备检查 | 不再报 SM6-DEVICE，走到建交换链、编着色器 | 功能照旧如实报。可以加一个只给探路用的开关（默认关、不认游戏名）先多报一点，看它后面还要什么，好一次看到整张单子 |
      | C 第一帧（v5-42 过了：加载画面「Compiling Shaders」） | 游戏窗口里出现它自己画的任何一帧（启动画面也算），截图 | 要 DXIL → Metal 着色语言的翻译、根签名、管线、描述符堆、交换链。翻译先出 Metal 着色语言的文本（全公开的路）；编得慢再探别的 |
      | D 进主菜单（v5-62 菜单出来了；v5-63 查清背景是视频，D3D11 建不出来） | 主菜单画面对，截图发用户 | 这时候才知道它真用到哪些 12_0 以上的功能 |
      | E 能玩、量快慢（v5-64 几何着色器；v5-65 清可读写视图，**进了关卡、能走动**，约 31 帧/秒，画面还乱：顶点缓冲地址找不到、光线查询没做） | 进一局；帧率、几个核、几瓦进记分牌，和现有的路并排 | 这一步才谈快：Metal 那一半放进原生 ARM 进程、着色器缓存，都拿数说话 |
    - **小台阶一直留着**（几分钟验一次，游戏是罗盘、它们是速度表）：探针（`ours.sh`，每次改都跑）、DXIL 的三角形、bgfx 的示例。
      游戏一轮动不了的时候，就在够得着的最近一级上做。
    - **怎么泛化**：每过一级，拿一个不是这款游戏的 D3D12 程序验一次（bgfx 示例、别的虚幻 5 游戏），再过才算；
      到 D 以后，同一套 Metal 那一半拿去挑战现在借的 DXMT（D3D11）。
    - **会卡住的地方，先说好怎么办**：碰到反作弊、DRM → 不绕，换一款同样用虚幻 5 的游戏当尺子，这款记进 NEEDS_YOU.md；
      连着 5 轮没往前走一级 → 复盘时换小一号的尺子（虚幻 5 的小游戏、bgfx）；Metal 上没有对应的功能 → 如实报不支持，看游戏肯不肯降级。
    - **不变的**：主线大约每 4 轮 1 轮；进 main 的代码照定型的标准；借来的东西排队重写的先后表照旧，只是 D3D12 这一项由游戏牵着走。
- 和真 Windows 写法不一样、明知的一处（v5-2）：文件句柄的对象名（`NtQueryObject` 第 1 类）底座答 `\??\Z:\…`，真 Windows 答
  `\Device\HarddiskVolumeN\…`。借来的 kernelbase（Wine）的 `GetFinalPathNameByHandleW` 只认前一种，程序最常用的是它，它答的 `\\?\Z:\…`
  和真 Windows 一样（控制台题 `final_path_*`）；直接问 `NtQueryObject` 的程序会看到不一样的写法，等有软件撞上再说。

### 流程（每道手续都拿第一性 3 问过：凭什么不能少）
**留下的**（少了会交出错的东西，或者以后要返工）：
1. **真 Windows 的回答是唯一标准**（第一性 2）。只问当前里程碑的软件真用到的行为；一类一次问完；出题前过下面六条。
2. **先写测试再实现**，核心逻辑故意弄坏一两处看抓不抓得到。
3. **提交先在干净机器上整套跑过**：压成一笔推到 check- 开头的分支，GitHub 跑整套检查，全过、main 没动过，才把同一棵树推上 main（本机那条验证队列也行，看哪边快、哪边不占用户的电脑）。**整轮检查**分数只升不降。这两样是自动的，不占心思。
4. **性能改动附前后数字**，变慢退回；比快记分牌每个里程碑更新。
5. **手册里「下一步的第一条命令」要真跑过**：换人、换模型接手时不会断。
6. **能独立做的先派 Codex，这边只写任务书、审、问真 Windows、合**（用户 2026-12-26 定）：任务书写清依据、材料、算做完的样子；它说的 Windows 行为一律先问真 Windows 再收（2026-12-27 那批七道题里两处要照真答案改，一个开关一款软件也救不了，没收）；同时最多两件，后一件排在前一件后面自动接上。
6. 底线（净室、不绕反作弊和 DRM、不用私有接口、不碰用户的环境）。

**删掉的**：
- 「每轮一条 ADR」→ 方向、架构、难改的决定才写；小步骤写在提交说明里。
- 「每轮改进一处流程并记日志」→ 真有改进才记。
- 「软件撞上一个调用补一个、每个调用一轮」→ 按类成批（ADR 0311），只补挡住当前里程碑的。
- 「为题目分数追细枝末节」（像素一点不差的拟合这类）→ 不挡成品的放后。
- 「先量再说」当挡箭牌 → 大胆的想法直接开探路分支试，量是探路的第一步，不是不动手的理由。

**做法**：
- 当前里程碑的验收没过，就做挡住验收的那一件最大的事（哪件最大，当时看数据定）；过了，交成品，下一个。
  默认运行时是今天给人用的那一份，主线的活不能一直放着：大约每 4 轮做 1 轮，具体哪一轮、做哪件自己定。
- **按性价比排活**（用户 2026-12-26 定）：一件活值不值，看「有多少软件会碰到 × 碰到了多糟 ÷ 要花多少额度」。机器时间便宜，额度贵。
  ① **开一路以前写一行**：做完了用户多得到什么、大约花多少。写不出来的不开。
  ② **挡不挡**：平常的用法就会碰到，而且会坏掉用户原来的文件、会崩、会漏隐私的才挡；要凑齐几样才碰得上的，一两行能收就收，要动设计的记待办。
  ③ **审查**：只审动用户文件、吃外来字节的代码，一块一个人、一轮；修完只让人看改的那几十行。同一处第三轮还挑出同一类，是设计错了，换设计，不加审
    （停环境审了九轮，越审越少见，最后两轮用了约 146 万 token，各挑出一条挡的；早两轮就该换成「一家子一条证明」）。
  ④ **能让机器白跑的不花额度**：随机考、弄坏、整卷、比快慢都写成脚本，一条长等待跑完只看总结那几行；几批不相干的并成一批，整套只跑一遍。
  ⑤ **先广后深**：先拿脚本把一批常用软件各开一遍，按「修一处能多开几款」排次序，再挑头一名深做；不顺着一款软件的角落一直往下补。
  ⑥ **冒险单独一份，不拿上面的算式去卡**（用户同一天定：冒险精神和野心不能变，允许失败，但失败必须有价值）：任何时候都留一路在赌大的，约占额度四分之一。
    赌以前写三行：问的是哪个能答「是或否」的问题、赌成了改变什么、**赌输了学到什么、哪个决定会因此变**。第三行写不出来的，换个问法再赌。
    封顶一两轮；输了也要交东西：撞的是哪堵墙（带能重跑的小程序和数）、绕过去要什么条件、什么时候值得再试，记进「探路记录」。只写「没成」不算交活。
  ⑦ **管额度是为了开发不断**（用户 2026-12-26 定）：主线一直往前走，不因为周额度到了几成就停、就把活推到重置以后。紧的时候先减并行的帮手和重复的审查，剩下的按到重置还有几天匀着用；机器能白跑的照常跑。
    同样的额度和时间换最多的成果：先做修一处能多开几款的；机器在编、在测时同时写下一件，不干等；互不相干的才并行；几条命令并成一次，一条长等待代替反复看；输出只留要看的几行；机械的普查用便宜的模型；查过的结论记进文件，不重查。
- 要拿「够快」的数或者换架构，用**探路**（ADR 0212）：本机分支，不先出题、不写 ADR、不跑整套检查，一两轮弄清行不行；
  成不成都在「探路记录」写一行、公开；成了按定型的标准重写进 main。一条路 3 次不通就换。
- **每个里程碑先给大胆的路最多 3 个探路轮**（用户 2026-12-19 定）：开头先花几分钟摸清软件自己有哪条现成的路（开一遍看缺哪些调用、
  读它的配置和官网文档，M5 的 Everything 就是这样找到不要管理员的文件夹索引）；有更大胆、更短的路就先试，最多 3 轮，成了照定型的标准
  重写进 main，3 轮还不通就在这件事上走稳的那条，成不成都在轮次账、探路记录各记一行。**不按固定比例排**（不是「3 轮稳、1 轮探」）：
  每件事先探，3 次不通才稳。**已经做完的里程碑**里当时走了稳的路、还有更大胆做法的，
  同样可以拿出来探路（最多 3 轮）。现成的候选：M4 的「交帧不过 Mac 主线程」；M5 没走的 Everything「按卷建索引」（照真 Windows 答 NTFS
  那一组控制码）；M8 的不经 Rosetta。
- **等真 Windows 答题的那 15 分钟穿插探路**（不占整轮）：答案回来就回到正题。出题前先在本机把单题的 dll 编一遍
  （`answers.sh build-single`，它不带 C 运行库），打出来的数先想「两遍一样吗、换台机器一样吗」（M5 三次返工都在这两条上）。
- **很多路并行怎么合**（v5-94，十几路、三百多个文件学到的）：① 各路从同一个提交出发、各在自己的工作区提交；合的人一个个提交摘过来、按标题去重，不整枝合并。
  ② 每解一处冲突就编一次（`cargo check`，几秒）；合的那棵树和专门用来测的那棵分开，边合边测。③ 检查全过就先送进 main，审出来还没修的写进待办，修好一块进一块；
  等全修完再送，别的路又往前走了，越攒越难合。④ 会丢数据的改动，修完一定换个人从头核对：删链接那件修了两轮，核对的人两轮都挑出修的时候新带出来的丢内容。
  ⑤ 编出来的底座离不开它的编译文件夹（替身库 `winemac.so` 留在那里）：只留成品、删了编译文件夹，再跑就退出 66（v5-96 几份旧成品这样废的）。
  ⑥ 一个软件「合起来以后画不出来」，先核对两回用的运行时是不是同一份，再去翻合并：Inkscape 那次差的是运行时里的 D3D11，查提交查不出来。
  ⑦ 台子、截图这类量具自己也会错：VS Code「存盘内容错一个字」查到最后，是台子把直接送的字和按键排成了两条队。
  ⑧ 「全套检查都绿」只管得到全套里有的题：审查时加的一道核对把 `WaitForInputIdle` 整个拒了，整卷、窗口题、单元测试全绿，补跑火狐那份小题才看见。
  新写的题当场接进 `tools/base-round/round.sh`（小题写进 `tools/nt-answers/small.txt`），不接进去的等于没写。
  ⑨ 会开自己当孩子的题，另拼一个 `main` 去跑时先看参数是不是孩子：没看的那一次一层套一层，几分钟开出一千一百个进程，机器负载到 480。
  ⑩ 题的底、答案单子只许往上改，合的时候撞上了取大的那个数：v5-97 有一份从 24 退到 16，被当成新的底登记了，VS Code、火狐的画面因此空了一下午，
  小题却一直报「没有退步」。`small.sh` 现在和 `origin/main` 的单子比，改低了就退出 1；整轮加了 `ROUND_SOFT`，三个大软件的验收每回合完都跑。
  ⑪ 一个查询有两种用的人（答程序的、底座自己拿来认内存的），改答案以前先看谁在用：让 `VirtualQuery` 把 Mac 自己占着的答成占着，
  底座搬别的进程的内存时就把自己的缓冲认成了程序的，十来份跨进程的题全错。分成两个函数，各答各的。
  ⑫ 验收没跑完先看是谁停的：火狐那份只过了 10 项、连总结行都没有，是自己套的 200 秒时限掐的，不是退步。时限给足，掐断了要说是掐断的。
  ⑬ 整个软件花了多少处理器，拿 `ps` 的时间把它所有进程加起来，新旧交替、机器空着量：负载二十几时量出来只差 2%，空下来是 18%（40.8 变 33.4 秒，v5-97 少叫醒那一处）。
  带账本的底座自己每个进程要占 5%，看「放着不动」不能用它。
  ⑭ **两头各有测试、接起来没有，等于没测**。共用一份映像时，「另抄一份、改到别处」单独测过，「先映射、后定地方」也单独测过，
  接在一起映着的却是没改的那份：一千个进程里有一个开门就没（ntdll 的表指着别人的 dll）。改了底下怎么存，就补一条从最上面那个调用走到底的。
  抓它靠的是没放过「四十遍里一遍不一样」：先写一个只反复开关进程的小程序把它变成一分钟一次，再存现场。
  ⑮ **会一直攒的东西，进 main 以前先量「攒了 3 千、10 万以后开门慢多少」**：登记项的流水账头一版写得对、测试也全过，攒到 10 万笔开一个小程序要 752 毫秒，
  加了压成一份以后 37.6（v5-98）。大软件的验收跑着时自己不编译、不跑弄坏：同时跑的那一次火狐只有 25 / 32，单跑 32 / 32，不是退步。
  ⑯ **`cargo test` 碰到头一个没过的测试程序就停**，后面的都没跑：一条忙时才错的网络测试挡在前面，后面两组一跑就崩的集成测试藏了一天（v5-99）。
  跑全部一律带 `--no-fail-fast`，数「过了几组」要对得上。汇编里在函数中间加全局标签要带 `.alt_entry`，不然苹果的链接器把没人引用的那半截扔掉。
  ⑰ **给一个少见的毛病加保险，先数保险自己带来的毛病**：改名前先把文件挪到临时名上核对，防的是几十微秒里被别的程序换掉；
  代价是每次改名都有一段文件没有名字，进程那时被结束，文件就「没」了。后一种常见得多（v5-99，硬链接名那一批，因此没合）。
  ⑱ 换一种位数时，64 位的小题整份用 32 位编了再问一遍真 Windows、再跑一遍，两边互相比，是找错最快的办法；「怎么算通了」只拿一两个程序验过的，网络这种一次没试的就藏着。
  ⑲ 很多路并行以前先量检查脚本每跑一回占多少盘：小题每份一个新的底座文件夹，一回 6 GB，十路一起跑盘掉到 8 GB；改成备好一份、APFS 克隆、跑完就删，一回 98 MB。
  ⑳ 合进来的每一路，交活时没量快慢的，合好先和 main 那版交替量再往下走：几个进程合用一块桌面那一路题全对、单元测试全过，一量才知道只开一个程序时 `GetWindow` 慢了 8 倍，退了回去改。
  ㊸ **盯文件夹的考题少几行，先量系统说得晚不晚**：不经底座直接听 FSEvents 也会晚几十秒、先后颠倒（系统的 fseventsd 忙）。先跑一个只听不管的小程序，它也晚就不算退步；代码里别拿「没听到」当「没发生」。
  （76）**单独编一个借来的 dll，要照正式构建的次序打齐补丁，换进去就跑一遍小题整卷**：先 patches/wine、再 base/wine-patches，漏了前一批，编辑框退回几个月前。
  旧编译夹里别的目标文件可能还是老的，只重编一个文件也链出没补丁的 dll（d3d11.dll 就这样让一道题掉到 0）：显卡库一律走 GitHub 整编。
  （77）**沙盒里看到的毛病，先在外面重跑一遍再信**：Codex 的沙盒看不见显卡、连不上本机套接字，「拖放缺代理」「没有显卡」都是假象；
  反过来，真显卡上才照得出的三处（Vulkan）沙盒里一处也没有。它交了就先在真机上跑，再谈合。
  （78）**成片的协议，整类问一遍真 Windows 比一款款试便宜**：终端的转义和按键问一回 107 行，照着重写一遍就两种位数全对，三款终端跟着都开了。
  （80）**同一个库有两种放法，先试离系统最近的那一种**：新 OpenGL 头一版是把 Windows 版 Mesa 的三个 dll 放到每个程序旁边，两种位数各一套，还要开关。同一份源码编成 Mac 的库、直接在底座进程里跑，三个 dll 全省了，两种位数一起有，画面还能由 GPU 直接写进窗口的那块内存。想清楚「这一层凭什么在程序那边」只要一刻钟。
  （81）**往公开仓库推的脚本要核对作者**：v5-105、106 两笔的作者邮箱被自己写的 git 小壳写死成别的地址，GitHub 不会算成仓库主人的。脚本里凡是写死身份的地方都改成读仓库自己的配置，推以前核对一遍。
  （82）**帮手说「要换一套办法才行」，先看根在哪一行**：跨线程的 COM 一直不通，Codex 交来的是换一套短线程号、共享表升版、进程号对换，动了二十来处。真根是借来的 combase 把线程号截成 16 位存、拿 32 位比，两行改对。收大改动以前先问一句：最小的改法是什么，为什么不行。
  （83）**合进来的每一批都要过「什么都不用的程序有没有多装东西」那道门槛**：气泡通知把 Mac 的通知框架直接链进底座，每个程序开门多 2 到 3 毫秒，功能的题全对，只有开门装了哪些框架那条单元测试（tests/main_thread.rs）和冷启动照得出来。平常程序用不到的，一律用到才装。
   （84）**编号、槽位这种「谁都能往后加一个」的地方，要有一条测试看着不撞**：两路各加一种跨进程问话，都用了 20，后一种把「列进程」盖住，
   前台权限那份题少六行才照出来。现在 every_question_has_its_own_number 编出来就红。
   （85）**题要有真软件的样子**：自定义特效的题全对，paint.net 一开就崩，因为 .NET 写的对象两个接口地址不同，C 写的题里总是同一个。
   题里要造一个「按接口分家」的对象。.NET 程序不出声就退的，用它自己的事件记录抓（DOTNET_EnableEventPipe，例子见 docs/research/d2deffects.md）。
   （86）**量别人的库先看是哪条线程在花**：Mesa 每一笔慢一倍，按信号采样只看得到主线程在等；它的工作线程屏蔽了信号，
   改成停住线程读指令地址（tools/base-bench/glprofile.c），八成的钱在两个函数里。
   （87）**借来的树里新添头文件要登记**：`include/` 里加了 keainie_icc.h 没进 Makefile.in，增量编看不出来，重新配置才炸。
   （88）**一处变快以后，回头看当初因为它慢做的决定**：老 Direct3D 留在苹果是因为 Mesa 慢，Mesa 快了没人回头，
   多留了半天；决定里写明「因为哪个数」，那个数变了就重看。
   （89）**工具也要量它吃多少**：一条命令全跑 Direct2D 的题，每份各造一个 C 盘，一趟吃 5 GB，磁盘只剩 4 GB 才发现。
   换测试运行时只走一个脚本：手工拷漏看了一处，把真的 ntdll.so 盖成替身，小题少三行，白查一圈。
   （90）**平均值对不等于边缘对**：图形画对了一大片，边上全是锯齿；读坏的 XML 答的错对，只是有几种永远读不完。
   画面看分布、看边缘，吃外来字节的给时限。
   （91）**帮手的沙盒跑不了的那一段，收的时候第一个跑**：终端里直接跑命令行程序，单元测试 37 条全过，真跑标题就是空的，
   占位的句柄号撞了借来的 dll 的记号。交来的报告里「没验到」那几行就是收件清单。
   （92）**给帮手的材料派活当天现拷，收差异打不上的那段逐行比**：材料旧一截，差点把后来加的两处删掉。
   （93）**一个软件缺什么，让它一次说全**：把 E_NOTIMPL 临时换成会记文件、行号的函数编一份 dll，开一遍软件，
   真碰到的缺口全在清单里（paint.net 一百多处没实现里真碰到的只有三处），不用一关一关撞。
  （79）**程序的清单会改掉「系统的」答案**：WezTerm 的清单说自己用 UTF-8，底座从它的进程里问系统代码页就问不到，伪控制台开不了。凡是替系统答的，别从程序自己那里读。
  （75）**「偶尔红、是系统说得晚」要拿出必现的来才算数**：`moves_are_told_at_once_and_in_pairs` 红了几天，一直记成 Mac 把几次改名并成一批说。整套检查连红两回，把少的那两句对起来看：两个文件夹断在同一处，少的都是一次改名的后一半，根是底座到点（半秒到一秒）就不等另一头。写一条「两头分开说、中间隔 1.7 秒」的测试，必现，十分钟修好。凡是写着「忙时偶尔红」的，先问：能不能把那个「忙」装出来？
  整套检查在跑的时候，别同时重编、造新的 C 盘家、大批删文件：盯文件夹那类测试靠的是整台机器共用的一个系统服务。拿 45 秒造文件通知的压力去试，把那个服务拖满一个核一个多小时，别再这样试；留下的空文件夹删掉，它才缓过来。
  （74）**不开窗口的验收全过，真窗口里照样可能没有画面**：两条路各走各的，不开窗口时画面是底座自己拼的，真窗口的是 macOS 照视图拼的。Steam 登录页 11 / 11 过了，真窗口里一直转圈，因为子窗口里的 DirectX 画面在真窗口那边从来没做。挡里程碑的那一步要在真窗口里看一眼、认得出该有的字；只看「画面在动」「颜色够多」，转圈也算过。
  （73）**停下的分支接回来，先对哪几笔已经进去了**：steam1 停了两天，整个合撞 11 个文件、26 处；按提交的标题一对，六笔里三笔早跟着别的批进去了，剩三笔一笔笔摘，撞 5 个文件，十分钟。
    验收里「它自己的日志没有错」这样的条，红了先看它在找什么：Steam 每回开都记两行找不到，是它自己的包里没有那个文件，真 Windows 上一样
  （72）**机器打的勾要配一眼截图**：M12 从 App 里开真窗口，脚本数「有窗口、画出来了、名字对」，Inkscape 的报错框三样全占，记成了过；拼成一张图一看就露馅。
    验收里凡是「出来了」，都要再问一句「出来的是不是它该有的样子」；用台子（C 盘里）过了的，换成用户的走法（Mac 文件夹里双击）还要再过一遍，两条路给程序看的盘不一样。
  （71）**从源码编出来的每个库，编完真用一遍；GitHub 编的和本机编的不是同一个工具链，拼好的包要跑整卷**：gmp 自带的老 libtool 把自己链成扁平名字空间，
    GitHub 那台机器（Xcode 16.4）的链接器又把「跳进函数中间」改成「跳板 + 4」，一生成 RSA 密钥就崩；本机的链接器没这毛病，从 v5-101 起几轮都没看出来，
    `crypt.c` 在 GitHub 的包上一跑就红。现在 `base/deps.sh` 编完跑 `deps-check.c`（生成密钥、签名、四种 TLS 握手），坏的包出不来。
  （70）**合进来的每一批都跑一遍窗口调用的快慢**：外壳那扇窗口的牌每次都现问 Mac 有几块显示器，顺着次序找下一扇窗口慢了一千倍（0.09 变 130 微秒），题全对、测试全过，
    只有量快慢的那一步照得出来。凡是「现算一张牌」的，先看里面有没有问系统的调用。
  （69）**验收算过，要看成品里真有东西**：截图里得有旁边那个程序的窗口，录像里得有屏幕；ShareX 头一回「过」的图里只有桌面底色。造的测试片子要是平常人用的格式：
    MPC-HC 那次黑屏，查了半天是脚本造了一段没人用的没压缩 AVI。认字的工具会漏小字，换两三种裁法各认一遍，别拿一遍当准。
  （68）**同名的检查别叠着跑两遍，也别往别的脚本正用着的运行时夹里换底座**：各拷一份（APFS 克隆不占地方）。本机一个个换 dll 拼出来的运行时会少打补丁
    （排字那两道题掉了一大半，根是 gdi32.dll 编的时候少一个补丁），验收以 GitHub 从全部补丁编的为准。
  （67）**答得比真 Windows 快也会让软件坏**：连没人听的端口，我们当场答拒绝，真 Windows 隔半秒再敲、一共约两秒；HandBrake 开了帮手马上去连，十次重试 0.1 秒就用光了。
    测试也别赌几十微秒：GitHub 的机器上 200 回里没有一回 50 微秒内问得完，main 因此红过一回。
  （66）**自己动手以前先翻各路的任务书和最近的提交**：mpv 那件事派出去的那路已经在做，我又从头做了半小时。
  （65）**审查也要写明花多少**：三块一轮、反着核对一遍，花了 125 万 token，换来五条都不挡的。以后每块的任务书里写上限，到了就停、照实说没看完的是哪些。
  （64）**没量过的数，说的时候就标「估计」**：开「不经 Rosetta」那一把以前说过「算东西大约快一倍」，量出来是两成多。和别的活抢着机器时量的也不算数：负载 41 时 8 线程量出 0.6，静下来是 0.75。
  （63）**收一串互相等的进程，要整串停住再一起收**：从里往外一个个收，外面那层会把「里面没了」当「做完了」，接着往下做；断一次写最多坏一个新文件，接着往下做坏的是原来的文件。同一个道理：中途收掉的别答 0，开它的程序见 0 就去删原件（第九、第十轮各翻出一次，ADR 0320）。
  （62）**「证明它没事做」要看一小段，不看一刻**：停环境第七轮把默认反过来以后，还有两种程序 0.08 秒就被结束、文件没存上：看的那一刻线程正好闲着，下一刻才开始存。凭一刻的样子下手的地方，改成看满一段、从头到尾都没动静；多等的 1 秒是代价，写明白。
  （61）**考题自己也要弄坏一回**：随机考的两份成品答得都对，拿一个根本开不起来的程序去考，24 个里 21 个也判「对」：没跑起来的、没等到的、被排除单挡掉的都算进了对的那边。新考题先喂它一个必错的，再看它数不数得出来。
  （60）**下载、等锁这类要等别人的，一定要有「不往前走就算断」**：curl 对「对面停住、连接不断」会一直等；后台那个又占着锁，App 关掉重开也没用。停住 20 秒算断，从断的地方接着下，连着两回都不往前走才报错。
  （59）**偶尔错一次的毛病，先把容错那几回去掉再考**：改名时认名字「扑空三回才算没有」，六千回里错一回，本机跑 24 遍都不红；临时改成扑空一回就算没有，再把设的那条线程排到慢核上，5000 回里错几十回，修没修好一眼看得出。测试就照这样写。
  （58）**「快了、慢了几倍」先换个地方再量一遍**：放一块 4 MB 的内存，几版之间差出 5 倍，每版自己又回回一样，看着就是退步；同一份成品只换了块落脚的地址，就从 2.5 微秒变 7.8。每版落在哪块地址是定的，几遍一样不能证明是代码的事。量的时候把地址也打出来。
  （57）**「程序现在能不能停」这种要猜的规矩，用随机拼的程序来考**：停环境六轮审查、254 格的表全对，换成随机拼的 500 个小程序，一下错了 98 个，还多撞出两种丢数据的样子。拼法只要几个词（开窗口、存盘、弹框、等另一条线程），规矩只要几句不变的话（没写完的不许断，没事做的不许拖）。
  （56）**快检要和正式检查一步不少地对上**：提交检查第 18 步查写死的中文，快检里没有这一步，白等一回；补进去以后同样的错一秒就看见。
  （55）**靠系统通知的测试，先等系统缓过来再考，该来的来了就往下走**：Mac 的文件通知是整台机器共用的，别的程序成千上万地搬文件时，它自己能晚三分多钟（量到过 216 秒）。只等 3 秒的写法一忙就红一片。但红的里头可能夹着真毛病（那回 13 条里有 1 条是真的），所以重跑到绿不算治好。
  （54）**代码和成品都定了、只剩对照的时候就冻结开审**，不等交活的汇报：审一回要三四十分钟，和那一路自己的整套检查并着跑，省一整段。
  （53）**同一处第三次给挑出漏的，就别再补，把默认反过来**：硬链接那批「改名以后发现搬错了、再搬回去」补了三轮，每轮都有新漏法；反过来定成「只动一次，改完谁在就留着谁」，漏法一起没了，代码还少。审查挑出的真毛病如果都比 main 现在的轻，先进 main，简化放下一批，别拖住里程碑。
  （52）**换一个外面的库，要跑画字、加密、上网的题**，只比「函数一个不少」不够：新编的 FreeType 函数全在，少开了 PNG，表情和符号的单色画法就全没了（`glyphs/mono.c` 118 掉到 84）。
  （51）**检查忽然红了，先数材料少没少**：系统会清掉 `/private/tmp` 里三天没读过的文件。2026-12-25 一回清掉一大批，NSIS 的 441 个文件只剩 9 个，安装包那段红了两条，看着像退步；VS Code 只剩十个文件。要留几天的东西每天读一遍，或者放到别处。
  ㊽ **GitHub 的 Mac 机器紧张时，作业排满 15 分钟会自己取消**（显示成 failure，日志是空的）：先看作业的结论是 cancelled 还是 failure，取消的重排就行，别去查代码。
  ㊾ **停进程别拿命令行里的字去找**：`ps | grep 文件夹名` 会找到自己那条 shell（命令行里就有同样的字），再取它的父进程就停到了别人头上。2026-12-25 一路审查这么停掉了跑整场会话的程序，八路全断两个多小时。只停 `$!` 和它的孩子，停以前核对父进程号和可执行文件的完整路径。
  ㊼ **搬真 Windows 的规矩以前，先问用户这时候在做什么**：2026-12-25 把关机的规矩「没有看得见的窗口最多等 5 秒」照搬到「停环境、卸载」上，程序刚藏起窗口在存盘就给结束了，文件剩一半。关机时没人可问，点「卸载」时人就在跟前。改「停」和「收」的规矩，拿上一版同一套走法全走一遍：这一轮挡着的四条，上一版一条也没有。
  ㊻ **发布的包和测过的包要逐文件比，先把编译时间抹平**：k9 的 1777 个文件里 1562 个不一样，抹平以后 1561 个一字不差，剩一个是写着提交号的说明。`tools/base-round/same-build.py <甲> <乙>`。
  ㊺ **借来的运行时别一个个换文件往上拼**：底座跑题用的那一份（rt-m23）从只打到补丁 0007 的老版一路换 dll 换过来，和从源码编的差 1568 个文件，别人照着仓库编不出来，不能发布。以后要新的就 `KEAINIE_BASE=1 scripts/build-wine.sh` 整套编，再 `base/pack.sh` 拼。
  ㊹ **同样结实的两种锁，先量没人抢时别的进程慢不慢**：表锁从系统的锁换成表里一个字，单进程没变，四个进程各开各的文件却慢了 27%～35%。改锁一定量「旁边有几个进程各忙各的」这一档。
  ㊷ **照「此刻的硬件」补记的状态，排在后面的旧事件会再翻它一回**：切过来就按 Ctrl，先问硬件记成按着，迟到的「按下」又被当成松开，Ctrl+V 成了打字。事件自己带着状态的就看它带的，别靠翻转去猜。
  ㊶ **量具也会骗人，先拿上一版同样跑一遍再定谁的错**：2026-12-25 跨进程那批火狐 14 / 33，上一版 33 / 33，两遍十分钟就分清了；根却在台子上：每个进程都照着同一份命令打字，合用桌面以后没有窗口的那个也送到了前台。
  台子（`KEAINIE_BASE_STAGE`）从那以后只有一个进程带头读 `in`（锁着那个文件夹），一行交给该做的那个，做到哪记在 `done`、鼠标按在谁那里记在 `mouse`；
  带头的没了别的接着做。有一个进程给停住了，后面的行都等着它，过三秒在标准错误里说是哪个：台子不动了先看那里。
  ㊵ **几路人抢一台机器，排队用 `tools/base-round/turns.sh`**：编译 `turns.sh build <命令>`（最多六个），量快慢和大软件验收 `turns.sh alone <命令>`（等编完、一次一个）；检查 `turns-test.sh`。
  ㊴ **给底座打的借来 dll 的补丁，每进一份就问一句「默认运行时中不中」**：火狐不理键盘、头一次开就崩，底座早在 v5-95、v5-96 就修了（0008、0009），默认运行时又带着同样两个毛病过了好几版，直到 k9 开窗口验收才看见。火狐那二十份题在默认运行时上也跑得了，几分钟一遍。
  ㊳ **「窗口出来了、画面对」不算能用，要打几个字进去**：火狐在默认运行时上截图一直是对的，键盘却一个都不收。软件验收至少有一步是往里打字，再截图看字在不在。
  ㊲ **软件要在全新的环境里开头一次，再开第二次**：用过的环境里火狐回回开得出来，全新的环境头一次点了没反应（头一次它多走一个启动进程，崩过一回就不再走）。拿旧环境验收，正好把用户头一眼看到的那一回漏掉。
  ㊱ **新包和旧输出逐行比，先把会变的字抹掉、再逐个问剩下的**：日期、临时名、盘上剩多少占了大半；剩下八行是当时盘上留着的旧文件夹，照样摆上就变回零差，才算说清。
  ㉟ **同意过的取舍要写上代价**：「问窗口是哪一版不跟着变」当时只写了「少改一处」，没写「装和拆用的规矩不一致的程序会写坏自己的内存」，下一轮审查才查清。取舍后面补一句「谁会因此坏、坏成什么样」，写不出来就先去问。
  ㉞ **审查回来以后先问「还有谁走同一条路」**：安装包借快捷方式拿到没给的文件夹，照审查的单子改好了；自己再读一遍改动，发现命令行里敲 C:\ 路径、那里是指到外面的链接时还会配盘符。同一根的别的入口，动手前先列全。
  ㉝ **独占和排队要留空档**：量快慢的一个接一个占着，前后只隔半秒，排着的编译一秒看一回，十四分钟没轮上。排队的工具里，前一个放开以后隔几秒才许下一个占。
  ㉜ **会抢前台的测试要真拦，不能只打印一句「有人在用」**：打印了、没拦，窗口照开，用户正打的字进了测试窗口。开真窗口一律套 `tools/milestones/idle.sh`（键盘鼠标停够五分钟才跑，人来了就停）。
  同样，起底座的脚本一定给自己的 `KEAINIE_HOME`：二十六个没给，C 盘、登记项都写进了默认的 `~/.keainie/base`，提交检查现在拦着。
  ㉛ **「认不准」的时候默认当成「就是它」，是一类根子**：硬链接那一批连着三轮挑出的删错、换错，多半是问不出文件号、凭据过期、Mac 答回另一个名字时照旧往下做。反过来写：不知道就是不知道，不删、不换、不挡，而且这个判断全代码只写一处。
  ㉚ **量快慢要连「旁边有一两个进程也在忙」一起量**：只开一个进程量，看不见共用锁的代价。只开一个进程时看着没事，旁边有人在改名、删文件时，开文件平均慢 1.7 到 4 倍，那把锁的进程被暂停时每开一个文件卡 2 秒。
  比两版时两个家的路径要一样深：路径长的那边每查一回多花的，会算成代码慢。
  ㉙ **测试里「等几秒就当它好了」，机器一忙就错，还看着像底座的毛病**：改成等它自己说好了。盯文件夹「偶尔漏头一件」查到底有两个真根子（到点硬换流、Mac 给的编号会颠倒），也有测试自己等得不够的。
  Mac 整台机器一共约 1024 条 FSEvents 流，一个进程占光了，别的程序也盯不了文件夹。
  ㉘ **后合的几路也要审，不能只审头一批**：头一轮审完以后又合了安装包、线程、图形、窗口四路，每路自己的检查都全过，再审一遍还是挑出 43 处真的。审的人写随机差分最管用：
  同一串随机动作在真 Windows、旧版、新版上各跑一遍比画面，1500 个场景里一下就看出哪几类错、是不是这一批新带来的。
  **修法也要再审一遍**：第二轮挑出的修完，第三轮只看修法，新毛病有 18 处。审到这一轮新带来的里没有会崩、会丢数据的为止，剩下影响小的记待办。
  ㉗ **系统调用的参数，窄的要照宽窄取**（`Arguments::u32`、`boolean`，或者当场 `as u32`）：x64 上 ULONG、BOOL、BOOLEAN 的高位没定，多半碰巧是 0，栈上是旧东西时才错。
  「有几格」照 64 位比，窗口过了 127 扇就写坏程序的堆，在 main 上藏了很久。加了系统调用就跑 `python3 tools/base-round/dirty.py`（只扫代码，1 秒）；
  每轮收尾加上 `<运行时> <工作夹>`：编一份把高位都弄脏的底座（特性 `dirty`），和清干净的同时跑整卷、窗口题，三分多钟；有可疑的自己再跑一遍，一共五六分钟（窗口题里抓标题栏的 `ba_hold_away`、`ba_return_2` 本来就晃）。
  ㉖ 一路说「检查全过」时先问跑的是哪几样：图形那一路只跑了自己碰过的两个库的测试，合进来才发现另外两组没过、每个程序开门慢了 3 毫秒。交活以前跑的要和合并以后跑的是同一份（全部测试、两种架构的静态检查、窗口调用的快慢）。
  ㉕ 在库里写一句「链接某个系统框架」，等于叫每个进程开门时都把它装起来：Metal、OpenGL、IOSurface、CoreFoundation 四个加在一起，冷启动 38.2 变 41.4 毫秒，连不画图的小程序也要付。改成头一次用到才装（`host/src/late.rs` 的 `late!`）以后 38.5。以后要用新的框架一律照它写，有测试守着。
  ㉔ 套在工具外面的小脚本会把开关悄悄丢掉：问真 Windows 的脚本外面那一层指着旧工作区，不认「问 32 位」这个开关，照 64 位问、照样答得像模像样，五路的 32 位答案都要重问。凡是带开关的工具，开头要把自己当成什么在跑打出来，新开关头一回用先拿一个答得出「我是几位」的小程序试。
  ㉓ 题全对、单元测试全过、快慢也量过的一组，请四个人分块只读审，还是挑出 28 处，反着核对 28 处全是真的（四处会崩，一处是早就在 main 上的：几条线程同时建、删画图对象，写程序内存那一项放在了锁外面）。底座里凡是「表在锁里改、程序看得见的那份在锁外写」的地方都要当成错的。大组进 main 以前这一步不能省。
  ㉒ 成品要自己站得住：底座的替身库（`ntdll.so`、`winemac.so`）先在程序旁边找、没有才去编译夹，编完要一起拷过去；没拷的，删了编译夹成品就废了，看着像「软件开不出窗口」。
  ㉑ 窗口题的 4895 道里，Server 2022 和 2025 有 322 道答得不一样。记分只看 2025；要照 2022 的答案改底座以前，先看 2025 是不是也这么答。
   （94）**进检查分支以前，小题整卷要用这一批最后编的底座跑**：v5-110 收任务对话框时只单跑了它自己那两份题，都满分；推了检查分支才跑整卷，照出取消息那步带走别的窗口的重画和定时器，检查分支白推一次。动了窗口、消息、线程这几样人人都走的路，单跑几份不算验过。整卷低于底的先单跑，单跑也低就拿上一版底座跑同一份题逐行比，几分钟找得到是哪一笔。另外两条：测试夹一律放临时夹、跑完自己删，提交前看一眼有没有不认识的夹（差点把系统字体提交进去）；数「对几行」时结尾记号、标题行不算（`END` 多算了 33 行）。
   （95）**偶尔才红一回的，先写脱离本体的小程序、把嫌疑分组开关**：Rosetta 偶尔中止 .NET 程序，头一个猜想（正在改代码的页）十二组各跑八秒就排除了，再分两组就照出真凶（问寄存器撞上收信号），两小时里从「攒证据」到修好。会卡死的测试自己带闹钟。
   （96）**用户亲手用一遍，照得出跑分照不出的**：小题八万行、窗口题都过，用户开 Steam 头几分钟就报了两件：两倍屏上糊、Cmd-V 没反应。两件都不是坏了，是从来没做，测试用一倍屏、直接送 Ctrl，看不见。每个里程碑验收加一条：真窗口里照 Mac 用户的习惯用一遍。
   （97）**帮手说「这样简化就够了」，先拿一个真软件跑一遍再定默认**：高清屏头一批说「一个进程一个倍数」，自己的题全过，Steam 一开就空转，因为它一个程序里两种窗口混着。同一扇窗口的尺寸从几个出口问得到时（窗口矩形、位置消息、裁剪框、重画区），要出一道「所有出口互相对得上」的题。
   （98）**交给程序的临时文件，收的时候只收没人动过的**：从 Mac 拖进来的图先存成临时文件，退出时整夹删，会把用户改完存回去的那份也删掉。交出去以前记下大小和时间，变过的留着。
   （99）**换系统库别只换「这次重编的」，要拿编译树和成品逐个比**：验收两天的改动时只换了当场重编的 94 个，另外 25 个库早一天就编好了，一直没进成品，
        打印那题整卷 163 行变 0 分，差点当成退步去改代码。改成补丁碰过的每个库都去掉调试信息逐字节比，不一样的全换（`tools/rt-sync.sh`）。
   （100）**机器忙的时候量出来的低分先别信**：负载 25 时重排那题 23 分、随处编辑 12 分，旧版在同样的忙碌里是 17 和 8；空下来重跑满分 186。
        有时限的题低于底，先和旧版同场比一次，再等空下来单跑，两样都低才算退步。
   （101）**沙盒里过了不算过**：在不能开窗口、没有字体服务的沙盒里量的底，拿到外面对不上；外面真并行跑时，各测试的临时夹同名互踩、家在符号链接后面就打不开，
        沙盒里都看不到。没人看着做的活，收的时候整套在外面重跑，「沙盒限制」不能当没过的理由。
   （102）**两条线各自全过，合起来不一定编得过**：各加一种枚举、各改一个函数的参数，文字上不撞，编的时候才撞。每合一条先跑三份 clippy，再说通过。
   （103）**没人看着的脚本，每种出错都拿假的走一遍**：额度用光、断网、重启、磁盘满各演一次。真断过一次电以后才发现系统临时夹会清空、git 对象没落盘会坏，
        改成草稿不放临时夹、`core.fsync=all`、开机自己接着跑。
   （104）**考题要印原始答案，别只印「和我们猜的差几个」**：四十题里有几题只印差几处，真 Windows 答了也不知道该改成什么，得重出一遍。
        答案会跟着机器变的（屏多大、几个核、装没装打印机），题里先把这些印出来，登记时写明条件（`screen=1024x768`）。
   （105）**真 Windows 也会超时，存答案以前看退出码**：进程来去那题的 32 位答案里混着「退出码 124」，后三行其实从没问到，照样登记了几个月。
        一题光空等就要五十秒的，拆成几段跑，忙的时候不会假红，哪段慢也看得出来。
   （106）**验收脚本里照自己机器当时的样子写死的，换一天就红**：这台 Mac 开着防火墙隐身，连没人听的端口一直没有回音，题却要求马上被拒绝；
        时限照空机器定，忙时全超。先问环境是什么样再判，时限给一个能放宽的倍数，没轮上的和没过的分开报。
   （107）**「叫醒」和「拿走」分成两步，当中就会丢**：自动事件、上限是 1 的信号量连着触发两次会少一次，两条线程抢一把锁时后来的老抢得到。
        共享状态的交接要一步做完：触发的人当场写明归谁，醒来的不再查。写同步的代码先问一句，两步之间别人插进来会怎样。
   （108）**两份东西能不能逐字节比，先看打包有没有写进当前时间**：去调试信息的工具会把「现在几点」写进文件头，跨一秒就不同，
        看着像库没换齐。设 `SOURCE_DATE_EPOCH`，连比三回一样才算数。
   （109）**账本记的是「系统存成了什么」，不是「我给了什么」**：安装库写卸载命令时没带结尾的 0，系统替它补上，账本以为是别人改过的，
     失败时就不退；下一回以为已经装好，答成功却什么都没登记，换新版换到一半取消，旧版就没了。这一条每一步单看都过，
     **接着上一次的失败再做一遍**才照得出来，所以整份安装包验收落地以前一定要跑，快测里也加了「失败以后接着装」
   （110）**认「哪一次编出来的」等于没认**：底座照 winemetal.so 的 LC_UUID 认 DXMT，本机那份登记过，天天跑都好；GitHub 重编一次就不认得，
     正式包里 D3D11 的窗口画不出来，只在标准错误里说一句。要认的是布局，就让那一头导出布局的记号，旁边放断言。凡是正式包另外编的东西，拿正式包从头跑一遍整卷
   （111）**发布版和调试版分数不一样，先看是不是读了别人的残值**：程序自己用错的那种格子，字没有结尾，后面跟的是内存里剩的，真 Windows 也一样乱；
     两份底座交叉配两份库各跑三遍，十分钟就分得清是库、是底座、还是残值
   （112）**系统库换齐，三样一起比**：补丁改过的、和它共用源码的（PARENTSRC）、它在 Mac 那半的 `.so`。漏了 `.so`，加密题 933 只对 901，看着像退步
   （113）**工位改了行为，要连 `tests/` 里的集成测试一起跑**，只跑 `--lib` 的话，照旧答案写死的测试到合树才红；那种测试问到真答案以后连 ADR 一起改
   （114）**两路各自都对、合起来才错的地方，当场写一道跨两路的小题去问**（只读加盖写，copyro.c 抓到的）
   （115）**输入全对称的题看不出方向反了**：卷积核一直画反，直到题里用了不对称的核
   （116）**没有答案、按同一条路推的，要列成单子凑一道题问掉**：这一批推了三条错两条
   （117）**两路各自满分，合起来不一定**：合完四路，有三道题各低几行，单看哪一路都是满分——一路把客户区多换了一道坐标，
   另一路刚立了「坐标可以反着、可以差得装不下」的规矩；编译树不认 rc 引的 rgs，新的类没登记。所以合完要跑整卷，不能拿各路的分数顶。
   （118）**老测试红了，先查它的预期是问来的还是推来的**：合树后交叉组红了四处，全是老测试的预期错——枚举显示器、匈牙利和印尼的金额、
   列依赖服务失败时缓冲区清不清零，当时都照文档或 CLDR 推的，真 Windows 不这样答。别为了让它绿去改回代码；问一遍，把依据写进测试。
   （119）**几个工位共用一个对象库，自动整理要关**（`git config gc.auto 0`）：推送那一刻后台整理正好收走刚写的提交，推送断了。推之前先核一遍那笔读得到。
   （120）**只有整编才走到的脚本，改了就在本机真走一遍那一段，或者当场在检查分支上起一回整编**：构建脚本里加了一行抄文件，路少写一层，平常的检查跑不到，0.1.1 白编三十五分钟、又白排一回队。编完才用的文件放到编以前就查在不在。
   （121）**点名跑的东西，脚本找不到要报错，不许略过**：小题脚本以前碰到写错后缀的题名一声不吭，21 道只跑了 17 道，得分全满，差点当成全过。现在退出 2，说出是哪几道。
   （122）**合记分的表，只有一边动过的照那一边，两边都动过才取高的**：合并器以前一律取高的，有意改低的底（答案改对了，少一行）被另一边的旧数盖回去，整卷里就多出两份「稳定差一行」，查了十分钟才知道不是代码。底比答案的行数还多，一眼就能看出来，合完先数一遍。
   （123）**「忙的时候会晃」不是原因，要造一个让它必红的条件再下结论**（v5-115）：两条单元测试在并行跑时偶尔红，单独重跑都过，前后三个人都记成机器忙。改完各跑 22 遍，改前改后都没红，什么也说明不了；临时加一条不停开子进程的测试，改前 8 遍全红、改后 8 遍全过，才坐实是别的测试开子进程那一瞬间把锁和连线带走了一份。对照两边都不红的，不能算修好。
   （124）**题全对不等于没变慢：每次发包以前，真窗口开一款游戏，和上一份底座轮着量。** 流输出那个补丁 91 行全对，说明里自己写着「没有测帧率」，
   没人回头量，就进了正式包，帧率掉三成。量的时候先换件（底座、每个 dll 各换一份旧的），十分钟就知道是哪一份；先猜根再去改，这回猜错了一次。
   （125）**做完一类接口，当天拿真软件从头走一遍用户会做的事。** 调试那一路六份题全满分、复审也过了，真的 gdb 头一个断点就下错地方：
   「开进程」那件事里线程块的地址是空的，题里没有问过这一格。题问的是接口答什么，软件要的是拿这些答案能不能算出下一步；两样差在哪，只有软件自己走一遍才看得见。
   （126）**证明「不依赖某样东西」，不等于证明「答得对」。** Mono 事先编的代码换个装载地址再编差 0 行，说明没写死地址；可那几个字段读出来全是 0，
   三十行的对照题只差 6 行，写到 119 行才看清是一类。换做法以前先把对照题写宽，两样各证各的。
   （127）**量快慢以前先排掉「头一回」。** 新编的 `.so` 头一次装载，macOS 要查几百毫秒，第二次 3.6 毫秒；差点当成每开一个程序都白付半秒去改架构。
   一份运行时配一个家，各先暖一回，再交替着量。
   （128）**一整族程序先把导入一口气对完，再开。** WinUI 3 一道一道撞了十来道，才写了 `tools/why/imports.py` 把整个程序夹对着
   运行时比一遍，剩下的缺口当场全列出来。程序夹里自带的文件类型也先点一遍：86 种语言的 `.mui` 摆在那里，我们从来没找过这一类。
   （129）**探路用的替身，收尾要一处不剩地拿掉，拿掉以后再开一遍照出它的那个软件。** 只记录、答成功的替身能一路看到后面缺什么，
   但留在主线里就是骗程序。拿掉以前整份存一份补丁，下一轮打回来接着走。
   （130）**所有程序都走到的函数，改完当场量一次。** 找资源改成照语言清单挑，答案全对，一次从 0.05 微秒变 1.0；多半的资源只有
   一种语言，先看这一条就回到 0.05。
   （131）**没有公开文档的接口，每一格吃几个参数拿 32 位的真 Windows 量**：叫完看栈退了多少。64 位上多递少递都不出事，结构按值传也看不出，
   照猜的写，32 位程序一叫就崩；一回量出八处。考题自己也一样，叫法要按每一格的个数写。
   （132）**两边从同一处起步一步步走，头一处不同就是根。** `tools/why` 的 `-s` 在真 Windows 和底座上各走一份，一次就拿全后半程要的每一格，
   比一格一格撞快十来倍。起步点挑「只有出事那一帧才叫」的函数，先用不走步的断点找出来。
   （133）**试编的源码树要从头铺一遍补丁再用。** 接着旧树改，旧树是某份补丁定稿以前的样子，出补丁时会把复审修好的退回去。
   （134）**自己加的「顺手报个错」也要有真答案。** `SetPrimitiveBlend` 不认的值我们顺手记了一个错，真 Windows 不理也不报；多问一次一分半钟。
   （135）**一百回里错一回的，当场加压抓，别当「会晃」放过。** 事件那题十六回掉过一回，单跑三百回都好；压满处理器、十二条一起跑，
   八百回出一回，写个带看门狗的小程序（卡住十秒把每条线程的调用栈打出来）一轮就看清：编着色器的线程收工时叫醒落空。
   这是上游一直就有的毛病，谁家程序退不掉都可能是它。
   （136）**标着「没做」的画图函数要成批扫，看它答的是不是「好了」。** 拿图当遮罩填色什么都不画、录下来的命令里有一句清屏就整份不画，
   都不报错，画面上只是少一块，没人会往这里想。
   （137）**验收脚本隔一阵没跑，它报的「不过」先当真。** M11 停在「取消安装」那一步，第一眼像脚本过时，其实是 App 自己退步了：
   用户自己取消，却被说成「程序没有正常结束」，还递上一串诊断。
   （138）**会删、会盖用户文件的代码，写完先答三问。** 目标会不会就是来源自己、或者它的上一层；断在半路，旧的还在不在；要删的那一份是不是我自己建的。StorageFile 头一问就照出「名字只有空格又选替换」会删光上一层。断在半路造得出来：把来源后半段锁住，读到那里一定失败。
   （139）**收下不照办、也不说一声的口子，最难查。** WinUI 3 的字全没了，根是「这张图里只有这一块能画」只答成功；侧边栏少两项，根是图层的一个选项当没有。不认识的选项要留一句警告；自己当年标过「没人解释过」的口子，先当头号线索。
   （140）**画得不对，先在真机上开同一个程序拍一张**（一分钟）。示例程序横幅上那层灰雾，真机一样有，差点当毛病去查。
   （141）**编译器补写法，编得过不算完。** 要真跑出数、和真机对：四十来个着色器头一次跑就照出三样编得过但算错的。再连编几百回量内存，漏在哪一种写法一量就知道。
   （142）**复审只给会丢数据、会崩、人人都走到的改动，题目出窄。** 只问「哪里会丢用户的文件」，一回换来七条真的。整卷一版只跑一遍，两三路攒成一版。
   （143）**画面只在「重画一小块」时缺东西，就每一步各存一张。** 收起一栏少了几行，猜了三样都不是；把那张小贴图在推进图层、放回图层、叫回程序前后各存一份拼成一张大图，一眼看见每放回一次就丢一次，根是裁剪多套了一遍。
   （144）**程序忽然退出，先开全部「没做」的记录跑到那一刻。** 按一下就退、滚一下就退、翻页就退，三个根都是最后一行就写着的缺函数（`TF_Notify`、手势库没有名字的 2500、主题动画），比一步步跟快得多。没有名字、只有号的导出也算，下断点的小工具现在认得号。
   （145）**没有文档的函数，先录真程序怎么叫，再自己喂数。** 参数少给一个就崩在没填过的内存上，说明还有下一个；答案里的零头先当成换算问题：手势库的 26.458 其实是取整的屏幕尺寸相除，要在一样大的屏上比。
   （146）**补丁的对照夹要指着这一版的底。** 指着上一版时补丁里混进已经有的改动，写完从头打一遍才照出来：以后写完一律打一遍、和源码逐个比（`wp.sh` 的做法）。
   （147）**底座有两种芯片两份编译，提交前两份都要查。** 本机只查英特尔那份，v5-120 推上去才知道苹果芯片那份编不过，白等一轮。
   （148）**先读出那几张图的像素，就知道是「画错」还是「叠错」。** 右上角那块黑，三张按钮图本身全对，黑的是窗口自己涂的底，查一回就从画图那头挪到窗口那头。
   （149）**一个程序里看到的一处不对，追下去常是文件头自己写着「没做」的一整类。** 动手前先翻那个文件的开头，按类做，答案用几种样式组合的一张大表一次问完。
   （150）**真机上同样出现的报错不是线索。** 示例程序日志里标题栏那两处失败，真 Windows 上一字不差也有，退一步走的是同一条路：先在真机上看有没有，再决定追不追。
   （151）**没文档的接口，格子跟着系统版本挪。** 真机上问出来是第 11 格，照着写了，程序换个错号照样退：它看我们报的是 Windows 10，叫的是第 10 格。
   没写的格子把带进来的几个数打出来，和真机那一格的数一对，就知道是同一件事挪了位置。
   （152）**问「为什么没画」，先拿同一把尺子量真机那一刻到底画没画。** 查了一天「引擎叫到了每一块却一笔不交」，真机那一刻同样一笔没交：
   方块走的是另一条路。两边一样的地方不是毛病，头一处不一样的才是；一天的活应该先花一小时量真机。
   （153）**真机的答案也看是哪种机器答的。** 问话的三台都没有显卡，底下是微软的软件显卡，答「有」的接口有的只属于它。
   和显卡有关的口子，拿空设备（`D3D_DRIVER_TYPE_NULL`）再问一遍，两种答案不同的就是软件显卡自己的，我们不能照答。
   （154）**「答了有」比「答没有」危险。** 没有，程序自己走回平常的路；有却不干活，画面悄悄少一半，也不报错。认不全的接口宁可要不到。
   （155）**程序突然没了，先看它自己说的原因。** 退出号 `c000027b` 是 WinRT 程序遇到没人接的异常，线程上就挂着那句话；让我们的库在停下以前打出来，
   一分钟知道缺哪个系统类，不用跟。
   （156）**补一个系统类：先把真机问成上千行，再机械出表、一遍写完。** 数字格式两千三百行代码，第一遍和真机一千两百行答案差四十来行，
   一个下午收完。题按「公开的表」机械出（IANA 登记表里两百来条换法各问一句），比凭记性挑例子既全又省。
   （157）**引擎缺什么，看它失败以前最后要的那个接口。** 数字输入框建不出来，报错的是数字框，缺的是另一个类的静态接口；
   开着 `trace+combase` 看最后一次要接口的号，再用 `tools/ask-windows/winmd.cpp` 查那是谁，两步就到。
   （158）**考题里的小数写死，别让编译器算。** `.1 + .2` 在 32 位编译时按更高的精度算好了，成了 0.3，看着像我们 32 位错一行；
   问真机才知道是题的事。32 位那台不链 C++ 的运行库，考题里也别用 `new`。
   （159）**写补丁以前，先确认对照的底包含前面几份补丁。** 对照树停在上上版，前一版加的文件会又写进这一份；核对时只看「打得上」看不出来，
   要看「多出来的是不是都该是这一份的」。
   （160）**看着像一张大表的，先把自己系统里现成的东西列出来，和真机并排看。** 写日期这一类，九百种语言、六十多种要法，
   头一眼像要抄几千条；并排一看，全是从系统的几串日期格式里挑出来、换掉一两格，规矩二十来条，第一遍就对上大半。
   （161）**上面一层对不上，先问底下那层是不是也错。** 日历的月名不对，根在 `GetCalendarInfoEx`；在上面垫一张表，这一类好了，
   别的程序还是错的。改在根上，一处改动五百多种语言一起对。
   （162）**补问用一次扫全的考题。** 二百五十六种组合、九百种语言各打一行，一次两分钟；一样一样问，问了四回才知道漏了哪几样。
   （163）**「没给就用用户的」要拿改过设置的机器问。** 真机答 ZZ，正好像是「用户的地区」；当场把用户的地区改成别的再问一遍，还是 ZZ，
   才知道它根本不看用户在哪里。
   （164）**「没画面」先数帧断在哪一段。** 收到几帧、进混合器几帧、画了几回，三个数一摆就知道该看哪一层；一款播放器的「没画面」
   其实叠着七个根，每修一个都要重数一遍，别看见有画面就宣布好了。
   （165）**界面不动、程序没停，先看主线程是不是被一种消息刷屏。** 定时器排在最后，一直有东西要画它就一个也轮不到。
   控件在自绘里被弄脏又整个重画，就没完没了；真 Windows 的控件存着画好的图，没变化不再问。
   （166）**拿计数乘一千万再除频率，会溢出。** 电脑开机一天以上才错，刚重启的测试机永远照不出来。先整除、再算余数；修一处，全仓搜同一种写法。
   （167）**台子停没停掉，要看进程号。** 停的脚本只认某个夹子里的程序，别处开的它不停、也不说；后面几次其实都没开起来，
   拍到的一直是十几分钟前那一个，差点去改没有坏的代码。
   （168）**考题本机没编过，别推到真机。** 三台各白跑一趟，这一版两回。先看编译有没有报错，再问。
   （169）**画面上的差别，先分清是边的规矩还是取样的规矩。** 两样各拿一张整表问：取样用一张只有一格亮的图，问每个像素用了哪几格、各多少，
   公式自己就出来；边用一整块颜色，看外头盖到哪。混着猜，猜了两轮都不对。
   （170）**同一件事在几处各写一遍，就会各错各的。** 画位图和画特效走两条路，八百六十一行对不上；并成一条，当天剩五十四行。
   （171）**考题一段停得早，先看是不是建都没建出来。** 带字符串属性的特效整个建不成，以前当成「属性那几行不对」。
   （172）**两头互相记着的东西，哪头先没都要能解开**；引用隔着一层句柄的，也要顺着找过去。动画页只有第一帧、四页越界，都是这一类。
   （173）**给程序加了东西，量一次建起来多花多少。** 加取样时量了一下，照出每建一个设备都在现编着色器，老毛病比新加的大三倍多。
   （174）**拿一份老答案里没出错的数当退步以前，先看它的底。** 整份三十八行、底三十一，差七行就是平常；一慌换了两遍旧库。
   （175）**照真机把规矩收严，先看自己家里谁在用不合规矩的写法。** 给窗口开的画布真 Windows 不收「预乘透明」，照答拒掉以后，新题全满，
       合成器自己开的那张恰好这么写，合成画面整个不出来，要等整卷才看得见。改「收什么、不收什么」的，先在源码里搜一遍谁在调它，再把搜到的那几路的老题跑掉。
   （176）**插件认的是「调了哪个系统函数」。** 挂在 cmd 里的那几个终端，多写一次空串就错一步，少用一个系统函数就不肯挂。
       该用系统函数的地方直接用，别自己拆开做；没用的空调用删掉。
   （177）**真软件里顺手多按几个平常的键。** 核实提示符时按了一下 Esc，照出底座改一行字整类没做，一直没人知道。
   （178）**先把答案读成规矩再写。** 打字那一类先在纸上推出「现在这条」和「刚打完」两个记号，写成只管字的一小块、单独测，
       接上以后十二段头一遍就十段全对。
   （179）**记忆里的真 Windows 也要问。** 以为存盘框收朝右的斜杠，差点去「改好」一个对的答案；问了才知道不收，真毛病是少说一句话。
   （180）**写错的输入也整类问。** 命令写错一行、模式带乱位、名字不合规矩：好写法都对的时候，差的全在这里。
   （181）**考题自己的段头别和问答脚本的撞**；真机每次都变的数（没清过的标志、进程号）由题自己滤掉，别拿它当答案。
   （182）**同一个接口在服务器版和平常的电脑上默认不一样。** GitHub 那几台默认「只显示图标」，头一遍答案全是图标，
       差点照着写成不给缩略图。答案和公开文档说的不像，先找有没有一个开关。
   （183）**看没开成的软件，先问「这一问整类怎么样」。** TreeSheets 只问了一个库的版本，整类问出来六百多个一个都没对上；
       System Informer 只是多出两行红绿，整类问出来进程表大半是零。
   （184）**软件崩在自己代码里、系统调用都答对了时，想想它不经系统调用直接读的地方**：系统共享页、PEB、TEB、进程表里名字前面那段。
   （185）**出错框说缺某个库，不一定真缺**，先看上级进程有没有说过去哪找。
   （186）**图和透明度分开存。** 存图时就把整扇透明度乘进去，以后再也换不回来。
   （187）**批量编系统库会盖掉成品里不是 Wine 的那几个**（DXMT 的四个、自己写的 httpapi 和解码器），画面只剩空框。脚本里已经拦住；
       机械改几百份文件的脚本，写完先拿改前改后的清单逐份比，再编。
   （188）**成品里的每一类能力都要拿一款真软件试过才算有。** D3D12 在探测程序里早就好，成品里一次也没通过。
   （189）**整类问完，再留一份「有代表的」小题进题库。** 四十行的那份当场又照出五个漏改的，六百行的那份没人会重看。
   （190）**用真软件试新功能时，日志里一行不相干的「失败」也要追。** 试 DirectX 12 时 Ruffle 有一次停了 30 秒，追下去是所有 Rust 网络软件都会碰到的根。
   （191）**答「还差多少」的接口，手里的字节不够读长度时千万别去读。** 读到脏数据，程序就照着一直等；一半好一半坏的毛病先想这个。
   （192）**数组可以有四十亿格。** 凡是「整个抄一份」「一格格绕一遍」的地方，先问一句不限个数时怎样。
   （193）**HLSL 编译器住在 wined3d.dll 里**，只编 d3dcompiler 看不到改动：改完没动静，先在成品里找一句自己写的话。
   （194）**一样能力进成品以后，换一个真用这条路的新引擎开一次。** Godot、Ruffle 各开一回，就照出编译器一整类没做。
   （195）**真机自己会崩的写法单独放一段问**，不登题；跟着参数走的段名不带空格（题库把参数当一个字交给程序）。
   （196）**补丁写没写全，从干净源码把全部补丁重打一遍来比，二十秒。** v5-129 漏过一处，推送脚本现在每次自己比。
   （197）**做好了没随包发的等于没做。** 新版 OpenGL 躺了五天没进包，换没碰过的软件、照成品的搭法开才照出来。只有发布那趟才跑的测试坏了没人知道，两秒跑完的放进每次检查。
   （198）**一处崩了，先写几十行小程序把整类问一遍。** 一个聊天软件连不上一个网站，查出 cookie、请求头、回应、日期四类所有程序都走的毛病（[报告](research/winhttp.md)）。网络的考题在本机开个小服务当代理，什么域名都由它答。
   （199）**软件弹的出错框先看它的「详细」，里头常写着是哪个系统函数。** Git Extensions 的框直接写着 `SHGetPropertyStoreForWindow`，省掉整段跟踪；看的时候别点「发送」。
   （200）**答案的样子会说出真机怎么存的。** 255 个字上限、大小写不分、`#49152` 不行，三样一凑就知道是全局原子；再照这个去做，边角自己就对了，还照出原子表该整个桌面一份。
   （201）**题库的机器没有显卡，这一类答案不能照搬。** 它的软件 OpenGL 从不写透明度；拿同一台机器的 Direct3D 两种画法来定规矩。问窗口颜色要等打开动画放完（400 毫秒）。
   （202）**「不知道多长」写成全 1 的数，64 位和 32 位的比起来不相等，编译器不说。** 分块正文读成空的就是它。改长度的宽度时把所有 `~0u` 找一遍。
   （203）**在 `#[cfg]` 底下插一行 `mod` 会把条件抢走**，本机编得过，另一种处理器那份才红；靠 clippy 照出来。测试给路径写正斜杠，有的程序只认反斜杠，看着像丢数据。
   （204）**「看着像控件的毛病」先拿那个控件单独问真机。** 控件一样，就是上一层次序的事，别改控件（地址栏滚掉一个字）。
   （205）**登记表指着的东西要真的在。** 图标号、程序文件一直指空没人发现；写一份考题把登记表里的路径逐个打开。
   （206）**凑巧相同能一直骗过考题。** 消息号两个进程碰巧一样，考题全对；考「几个进程共用」时先让两边次序不同。
   （207）**考题里打「相同不相同」，不打图的样子、表里第几个、文件名**：那些每台机器都不同，登进题单分数就没有意义。别打「== 」开头的行，答案会从那里断开。
   （208）**先写整行再调用。** `打印(调用(&x), x)` 里 x 先被取走，这一版又错一次；调用单独一行。
   （209）**台子上按键没反应，先按住一秒再下结论**：每帧问一次键盘的程序看不见一按就松的键（RetroArch）。
   （210）**断定「画错了」以前看那块是谁涂的**：Bulk Crap Uninstaller 底下那条黑是它自己先涂的底。
   （211）**工位跑的是调试版，成品是发布版**：会晃、比快慢的题，进主线前用本机编的发布版再跑一遍。
   （212）**没有这一格，和有这格但是空的，是两回事。** 程序少拿到一格就可能当场中止（btop），所以成片的名单照真机问全，没值的答空。
   （213）**补成「认得」以后，看条件查询会不会变成翻整个盘**：以前因为不认得直接答错，认得了就会从 C 盘一路翻到 Z 盘的整个 Mac。
   （214）**「一共多宽」不等于「会画到哪」**：程序给的步长可以是零、负的，裁的范围照字的框算。
   （215）**软件从「下载」里直接开（Z 盘）是正常用法**：凡是写死 `C:\` 的检查都要问凭什么。
   （216）**窗口白着很久，先看它正开着哪个文件**（每隔三分之一秒看一次），再猜是哪段代码慢。
   （217）**接一个现成的机制，先拿最小的一份数据跑通**：系统库里读性能数据的起点多挪了一个头，机制在、却从没通过。
   （218）**量快慢用发布版，前后是同一份**：空的系统调用调试版一微秒，发布版五分之一。
   （219）**写脚本改源码，定位的字串要够长、先数一遍只有一处**：短字串会先撞上别处，把文件截坏。
   （220）**答「没做」也会让软件崩**：有的框架把警告弹成框，弹在窗口没建完的时候。空壳接口重不重要，看谁在听，不看它自己。
   （221）**不按行读要把手头的字一次给全**：转义串被拆开，程序就把头一个字节当成 Esc。
   （222）**考题里会等输入的读法，先想好什么时候停**（读到标记字为止），不然真机那边整段卡死，后面的答案全丢。
   （223）**看见空白图标、旧画面，先看是哪家画的**：软件自己不画的不是我们的毛病，照出来的小题对过真机再动手。
   （224）**问在哪、要哪张图是两件事。** 给缺图的程序文件补一张兜底图，连「图标在哪」的编号也跟着变了，整卷才照出来：兜底只放在真要画的那条路上。
   （225）**测试的开法要和用户的一样**：台子多接了一个标准输出，把两款好的量成坏的。图形程序双击开的没有标准句柄。
   （226）**键盘到得了、鼠标到不了，先看是一款还是一个工具包。** 测试服务先把每条都印出来，再猜是谁丢的。
   （227）**叫回程序以前写进它内存的，它自己会盖掉**：要给它的答案先攒在自己这边，回调全做完再一次写好。
   （228）**里层失败、外头照答成功的，崩在后面**：几份转储寄存器一样就不是抢先后，去看崩的前一个调用答了什么。
   （229）**拿两份名单比结果先核次序**：题单中间插过行，按行号对会整片错位；按题名加底去配。
   （230）**报「到线了」以前把验收原文再读一遍**：拿「开得到」的 54/60 当成了「做得完一件事」的九成，差点照松的那列宣布过关。
   （231）**「答成功、什么都没做」比「没做」难查**：程序以为办成了，坏在很后面。修到一处，把同一个库公开的函数一次问完。
   （232）**猜两次都不对就别猜了**：把同一个程序放到真机上，两边收到的每条窗口消息都记下来对着看，一对就看出来。
   （233）**查「哪一版弄坏的」以前，先把日志里答没做的全列出来**：云母底倒回三份补丁都没用，日志里早就写着是哪个没做。
   （234）**单测脚本要把 `tests/` 里相关的几份也跑上**：只跑库里的，改了答案漏改那边的期望，主线红过一回。
   （235）**问真机的题会弹框的，放进作业里、到点收掉**，不然整趟挂到超时，什么都拿不到。
   （236）**一行里既设又问，印出来的可能是设以前的**：参数从右往左算。设和问分两句。
   （237）**重跑过配置的编译夹要核对编译开关**：32 位少了 `-msse2` 也照样编得出，只是浮点慢几十倍；这回是用了 SSE 的那份编不过才发现。
   （238）**编译命令的输出先写进文件再看，后面不接 `| head`**：管道提前关，后面没编完的就停了，装进去的是旧的，照着旧的查了两轮。
   （239）**真机「列出来」不等于「能用」**：没装的扩展也在清单里，开的时候才说装不了。问到「失败」先看那台机器是不是少装了东西。
   （240）**借一份库以前先看系统自己会不会**：WebP、HEIC、AVIF 本来打算带解码库，Mac 的公开接口四种都会，一个字节不用带。
   （241）**给一个空壳对象比答「没有」更坏**：软件拿到对象就接着问下去，崩在离根很远的地方。没有的东西照真机答没有。
   （242）**两张表假装两个进程，过了不等于两个真的进程能用**：父窗口再隔一层就错了。能起两个进程问的就起两个。
   （243）**写着「不用做什么」的注释也要有一道题**：「x86 看得见改过的指令，刷新指令缓存不用管」在同一段代码映射两份时 2000 次错 1999 次。
   （244）**重编别人的库，先把新旧两份的全部成员列出来比**：拿错文件单照样编得过、开得了，双缓冲和打印却换了一套。
   （245）**往回写的参数，先查文档是不是也往里读**（`GdipGetNearestColor`）：声明成只出不进，交进去的就是 0。
   （246）**随包发的运行库用上游同一套编译器**：gcc 编的 32 位多要一个 `libgcc`，换个夹装就载不进去。
   （247）**本机真跑过，也要拿最旧的那份发布版再跑一遍**：GitHub 上打包用的运行时里没有 Mono，本机工位带着。
   （248）**两种位数的题共用一个有名字的内存，要先后跑**，同时跑会互相写花；起孩子进程的题自带几十秒自己收，不然命令一直等。
   （249）**软件第二次开不出来，先看磁盘线和进程号变没变**，再去查软件。
   （250）**写一样东西以前先查仓库里有没有**：PowerShell 的替身早就有，白写了一份又撤掉。
   （251）**拿一张图查毛病时，把不该有的字也看一眼**：`程序 > nul` 的字印到窗口上，就是这么顺手看见的，所有批处理都中。
   （252）**跨进程比时刻，对面的钟可以比这边快一格**：「点下去」比「现在」晚 16 毫秒，减出来是四十亿，就当成晚到、不换前台。
   机器忙时点别的程序的窗口偶尔点不到前面，就是它。新题在忙的时候连跑几遍，会晃的那一格先当真毛病查。
   （253）**软件做不成一件事，先查它自己的问题单**：有的在真 Windows 上一样做不成。查清了换一件事做，别算在自己头上，也别算做成。
   （254）**测试里不许做的事，做一个假的来走完那条路**：念到喇叭那条路因为不许出声一直没跑过，做了一块只收不放的假声卡
   （[tools/silentsound](../tools/silentsound)），头一次跑就照出三处。「没跑过」要写出来，别当成「没问题」。
   （255）**等系统框架回叫的地方，先想「它永远不说完」**：Mac 碰到空的一段字从不说念完，程序就挂死。没料的自己先收尾，再加一条「多久没动静就算完」。
   （256）**系统说的「一句」「一个词」未必是真机的说法**，到的次序也未必对：拿原文自己分，按声音的位置排好再交。
   （257）**真机答「没收到」、我们也「没收到」，先疑心考题**：要的事件少给一位，两边都安安静静，看着像对了。
   （258）**考题里一行别叫两次有先后的事**：`printf(…, 甲(), 乙())` 谁先谁后不定，问回来的答案就是错的。拼新考题先在本机两种位数编过再问。
   （259）**一个函数有一处不对，先排成格子问一遍再决定补还是重写**：Praat 只报了 `%td`，把长度写法和字母排成格子，照出来 202 行差 77 行，
   四轮问完一次重写，比一处处补省。问的时候连「停在哪个字、答多少、存没存」一起印。
   （260）**对了真机还要量快慢**：重写的头一稿一行不差，可比以前慢五成。最常走的那条路单独拉直，就快了一倍。性能改动要有数，重写也要有。
   （261）**真机也有读过界、写过界的地方**，答案看隔壁放着什么，同一道题两台机器就不同，宽的还会崩。这种行挑掉，我们按不出界的做。
   （262）**软件开得到、做得完，还要看一眼画面上该有的是不是都在**：Praat 声波画出来了，菜单条是空的；根是插菜单项时说的那一项不在，
   真 Windows 加在最后。这一类以前的考题只问了「在」的。
   （263）**考题会在家里留东西的，开头自己收拾**，只删认得出是自己编的；不然先后次序一换，分就变。
   （264）**参数怎么传这类，先把「什么东西 × 进还是出 × 谁拿着」排成表再出题**：Kinovea 修好空字符串又停在 `ref` 接口，
   修好接口才看见 `ref` 的类和数组也是乱的、写了 `[Out]` 的字符串数组从来没抄回来过。头一回就排表，能省两趟四十分钟的整编。
   （265）**只能靠 GitHub 编的大件，推以前在本机查一遍语法**：稀疏取源码、配一份假的配置头、`-fsyntax-only`，一秒钟，当场抓到三处。
   改动脚本先在副本上试套。
   （266）**没初始化的内存不进考题**：缓冲区末尾、结构的补白每次都不一样，印出来就成了假的「差」。
   （267）**真机整页答同一句错，先怀疑带过去的东西**：一百多行「坏映像」是小 dll 长胖了、装它的缓冲区不够；空答先看日志末尾是不是网断了。
   （268）**一款软件照出一个缺的系统小零件，就拿它用的那个库写二十行，把那个库的各条路都走一遍**：照着 RtAudio、NAudio 走，
   转采样率、压缩声音、老放音接口一次补齐，还照出「系统自己拆媒体文件」那一半整个没有。
- 加快出题：自动成批出题（固定种子）、拿 Wine 自带的测试当出题清单（只当线索）。等答案、等 CI 时并行做下一件，独立的活交给子代理。
- **先拿数再动手、等的时候不空等、提交前先过快的检查**（v5-29，用户问怎么开发得更快更好）：
  ① 新的一大块先写一个探测程序，在真 Windows、现有的路、我们的路上各跑一遍，照差的那几行排活（`tools/d3d12-probe`）；
  量性能前先确认窗口在最前面、同一块屏（v5-26 量错一次，整轮结论推翻）；
  ② 等 CI、等真 Windows 的十几分钟排上别的活（写下一块、量架构、修红着的 CI），不排队；互不相干的几块可以分给几个会话同时做（要用户点头）；
  ③ 放进提交队列以前，先在本机跑 `scripts/check.sh` 里快的那几样（脚本里变量后面不能直接跟中文、shellcheck、actionlint），
  别让一个格式问题白等一整遍（v5-28 白等了一遍）；
  ④ 每轮开头看的 CI 要把 `answers` 也算上：它从 v5-23 红了两轮才发现（存的答案和程序打的次序不一样，内容没错）。
  ⑤ 开一大块以前先翻 `docs/research/`、`docs/adr/` 里以前的调研（v5-29 差点重写一遍 12 月 13 日就有的 D3D12 探针和测试版，`docs/research/d3d12.md`）。
- **v5-58 的反思落成的八条**（2026-12-20，用户让换了模型以后反思；每条后面是它花掉的东西，凭这个留下）：
  ① **没有「等」这种轮**。挡住当前里程碑的东西在别人手里（等用户重启、等 CI、机器坏着）时，当前里程碑停，换一件不靠它的活整轮做：
  主线（默认运行时今天就有人用）、M8 不经 Rosetta 的探路、`missing.py` 上不碰图形的调用、文件和进程那几层。
  v5-54、55、57 三轮只记了一行「等」，理由写的是「没有不靠 GPU、又挡台阶 D 的活」：这是把「做什么」读窄了，目标是任意软件，不是只有台阶 D。
  ② **验证的东西坏了，先修它，别往没验过的批上再摞**。v5-44～58 十五轮没有一个提交：比对要本机 GPU，GPU 一坏全卡住，中间还摞了两刀会改结果的（不赋 0、内联）。
  这次碰巧全对；不对的话要在十五轮的改动里找。以后没验过的批最多攒 3 轮；到了 3 轮还验不了，只做不改结果的活（工具、文档、测量、别的里程碑），
  能分开验的分开提交（比如只靠离线全量翻译逐字比就能坐实的，不用等 GPU）。
  ③ **要用户动手的事，一次要够，说清不做的代价**。GPU 坏了先请用户退一个进程（好了一半、40 分钟又坏），再请重启，多绕一圈、多等六个小时。
  整机状态可疑时直接请最彻底的那一样（重启）；通知里头一句写「不做的话每小时空转一轮」这种话，并且发推送（用户可能不在电脑前）。
  ④ **会把用户的机器弄坏的毛病，算崩溃，插队**。「游戏大批编着色器、被停掉以后，整机 GPU 坏到重启」不只是开发不方便：用户用我们的 D3D12 开游戏、中途强退，
  也会这样，比程序崩了还糟。它排在台阶 D 前面：先弄清怎么不伤机器（下面「M7b 接下来」），再让游戏跑长。每坏一次的价钱是用户重启一次加半天。
  ⑤ **题只出在规范定死的地方**（出题前第六条，见下）。CI 上的真 Windows 没有显卡，D3D12 的答案是 WARP（微软的软件实现）给的：
  规范定死的行为它就是标准；规范留了余地的（过滤的小数精度、浮点最后一位、没定义的值、时间），它只是合规范的一种，照着它做是在抄一家的实现。
  v5-56 看到 `cmp_linear` 不一样，头一个念头是「照真 Windows 把权重量化」，那就走歪了；v5-58 先写了个照规范算的小模型，把没定死的那一样换三种做法各算一遍，
  二十分钟看清是题的毛病。以后 GPU 上对不上的行，先问「规范定死了吗」，拿模型试，再决定改我们还是改题。
  ⑥ **用过两轮的工具进仓库，草稿目录只放跑出来的东西**。查 GPU 好坏的 `sizes`、跑游戏的看门狗 `guard.sh`、不开游戏的重现 `repro.sh`、
  故意弄坏的清单 `breaks3.py`、验收 `verify4.sh` 都只在草稿目录里，重启就清，全靠手动备份活下来；手册的「第一条命令」也指着草稿路径，换台机器接不上，
  和「仓库里一条命令能重现」对不上。**故意弄坏的清单尤其该进仓库**：每轮手写一份、用完就丢，等于每轮重造；放进 `tools/d3d12-probe/` 就是一套能重跑的变异测试，
  新一轮只往里加。认软件名的启动脚本可以进 `tools/`（验收脚本本来就认），游戏文件照旧不进。
  ⑦ **抓一次，离线反复用**。v5-43 把游戏的 13549 个着色器存下来离线全翻，一轮从 3% 做到 99%，是这一段最值的一步；之后十五轮没能进游戏，这批样本照样养活了翻译和编译时间的活。
  同样的办法往上推一层：游戏建管线、建资源那一串调用也能记下来离线重放（记录的开关已有），分小批、看着内存建，不用每次冒着弄坏 GPU 开整个游戏。做不做、怎么做当轮定。
  ⑧ **轮次账只记做了事的轮**。只查了一眼、什么都没变的，并进下一行，不单占一行、不单算一轮（不然「每 5 轮复盘」数的是闹钟，不是活）。
  ⑨（v5-60 加）**查不明白的毛病，先造一个答是或否的探测，再按事件分段，不按时间**。留下编译服务这件事查了两轮：头一轮半靠「开多久」「有没有留下进程」猜，三次猜错、每次赔几百 MB；
  有了 `launchctl print pid/<进程号>` 这个准的探测、加上「到第 N 次某件事就自己停」的开关以后，十来次运行就落到一行代码上。还有一条：**我们自己打的失败行，要进每轮都看的那份记录**，
  只写在没人看的日志里等于没打（「GPU 命令没做成」在日志里躺了三轮）。
- （v5-74 加）**成品要照用户的路子真开一次才算数**：开发脚本里绕开的东西（覆盖层、VC 运行库），正好把用户会撞上的崩溃藏住了。
  **编得过不等于对**：跑不了的时候先读成品；编完能静态查的（虚表指没指在函数开头）写进构建脚本，每次都查。
  **新加的检查也要先证明它会失败**：C++ 一个调用里的几个参数，哪个先算说不准，「调用」和「看结果」要分两句写；「两边一样就算过」的检查，两边都没做成也会过，要让它在真该成功的条件下跑。
  **不用 lldb 起、附英特尔程序**：系统会弹授权窗，窗开着时新起的英特尔程序都卡住。
  **改环境的东西（注册表、往环境里放文件）要连开三次新会话再算过**：头一次好的，第二次可能才坏。
  **偶尔错一次的别当运气**：写个小程序把那一件事单独放大到几千万次，错率马上看得见，哪种改法真归零也当场知道；「读到旧的」和「读到太新的」分开数，不然会改错方向；小程序里归零的，放回真的译文里再放大一遍（缓存冷热、一组几条线程都会变）（v5-77）。
  **同一处第二次被挑出漏的，就把默认反过来**：从「认得出来的才管」换成「证得出来的才不管」，先量多管的那些贵多少，贵得起就别再一样样补（v5-77 这一处补到第四版才换，早换省半天）。
  **一样东西放大了量过才写进注释**：以前手册写「64 位的声明成 coherent 就读得到」，是在几千次里没错得出来的，放大一千倍就不对了。
  **弄坏没抓到，先分清是弄坏没弄成、还是题的量不够**：把弄坏的那份单独编出来反复跑，看露不露。
  **界面上量字宽的检查以 CI 那台老系统为准**：弹出按钮的边框 macOS 27 上 47 点、15 上 103 点，本机过了不算；推送以后 ci、smoke 两条都看过才算完（v5-74 的 ci 红了几个小时才发现）。
  **看门狗报「显卡卡住」先看内存**：进程占了多少、交换文件涨没涨；整机换页的时候显卡的活也排不上（v5-77 那条分支上，翻译器把译文写成成倍地长，内存吃到 39 GB，看着像显卡卡住）。开游戏时旁边一直记内存，超了自动停。
  **程序自己的日志先读，再采样猜**：Steam 的断言、覆盖层的日志里写着原因。
- （v5-89 加）**叠在一起跑的几趟，时间要平摊**，不能算给先开始的那个；看着贵得离谱的一趟，先单独造一份量，对不上就是在等别人。吃外来字节的代码要有「乱改了重新盖章再喂」的检查，光截短、乱写考不到里头。
- （v5-92 加）**一两帧的闪，录屏一格一格看，别靠眼睛和猜**：`tools/first-frame/record` 只录自己程序的窗口。认不出一帧是谁画的，就给每种来源各染一种颜色再录一遍。
  **改完先证明用上的是改过的那一份**：看日志头里的运行时名字；修在哪一层，要拿用户报的那个程序核，小程序过了不算。
  **检查脚本也要请人审**：这一轮审出来的一半在脚本里，头一版在最该抓的地方正好抓不到（三回里错两回也算对）。
- （v5-91 加）**画面差一点点，先要引擎的中间图**：最终的图差 0.33，中间那张差 59，一眼就知道是哪一步。引擎自带的调试画法、替换着色器一次改一处，比读译文猜快。标准能用真 Windows 跑整个程序就别拿别的后端猜。
  **一个数怎么改都「传到了」，就去查读它的那一头**：二分二十来回，前面十几回都在查名单怎么算、怎么传，其实是接收那头的常数表坏了。早一步把收到的数编成颜色画出来，能省一半。
  **换一种编法才答错的，别当成那种编法的脾气**：「贴图放掉内存没还」只在数据竞争检查那种编法里答错，顺着查出来的是平常也在漏的缓冲。数出来的「漏」还要在平常的编法里量一遍：一万一千多个里有六千多个系统过一阵自己会收。
  **比帧率先看显示器**：这一轮有一局只有 44 帧，是显示器没接着，系统给了一块 1080p 的虚拟屏，游戏自己把内部画面从 856×480 提到 1280×720；拿上一版在同样条件下再开一局（42.7 帧），才知道不是变慢。
  **改完代码先跑 `break.py --find`**（一秒）：看每一处要弄坏的句子还在不在。这一轮发现有一处从 v5-86 起就悄悄没了，那几轮等于没验它。
  **新认出一种写法时，几条路都要走到**：没有分支的着色器走的是另一条路，头一版漏了，是审查挑出来的。
- （v5-90 加）**「多线程更快」「少一道更快」要拿账核对**：给每道手续记处理器时间，来回切着量三四轮。同一个库两局不一样，先查诊断开关有没有改了走法。编着色器慢，拿最小的一份二分是哪样东西贵，别只看总数。
  发给游戏的动作里有星号，要放进 bash 脚本；量完先看那一段是不是真有那么多秒，没发出去的段只有零点几秒。
- （v5-73 加）**量的那一局要先证明走的是平常那条路**：诊断开关从脚本里一层层带下来，忘了一个，十几轮量的都是旧做法，用户报了三次同一个毛病。读数以前先看日志开头「开着的开关」那几行；修好一处以后，在游戏里找一条只有新做法才会有的痕迹（这回是「画画的线程等了 0 次」），没有就是没生效。
- （v5-77 加）**报帧率以前，先证明画的是一样的东西**：少画一大半，帧数反而好看。`frames.py` 给它一局画对的，差两成就不许说帧率；说「画面对」以前拿画对的截图并排看，竹子、树干、房子、人，一样样点。
  量「某一项能力、某一个开关要不要」也一样：不能只看开不开得了，要看进去以后画了什么。规矩早就写在手册里（「比帧率以前先比画了几条」），靠记性还是漏，所以做进了工具。
- （v5-77 加，用户要的）**量流畅度要混着做**：边跑边快速转视角，同时攻击、跳，单独报这一段的帧率和停顿。一段只走、一段只转，数偏好看，真玩的时候这些是一起来的。
  （v5-88 更正）**v5-77 到 v5-87 各局写的「快速转视角」，镜头其实没真转**：左键点过一次，游戏就把光标圈在窗口里，Wine 改从系统事件入口收鼠标，发给单个进程的鼠标移动它收不到。跑、攻击、跳是真的。鼠标要从系统入口发，截几张图证明镜头真转了再报数。
  往窗口发鼠标，位置要写「光标现在的位置加上挪的量」：写死一个位置，游戏每帧把光标摆回正中，镜头就一直被往那边拽，第 93 局成了俯视，一帧少画一大半，帧数反而好看。量完先看这一段一帧画几条、截图是不是平视。
- （v5-77 加）**真 Windows 答得离谱，先查自己的题**：答的数比最大可能的还大，查了两圈，是打印的时候少给了一个参数。
- （v5-72 加）**下「没用」的结论以前，先证明开关真的打开了**。小程序里量出来的单价不能乘上次数当游戏里能省的，要进游戏来回切着量：清屏和时间戳小过程照单价算该省 1.6 毫秒，切着量只有 0.3；没当回事的地址空间反而省 0.85。
  **审查改完以后，把改动再审一遍，直到这一遍挑不出真的**：这一轮审了四遍，第二遍起挑的全是前一遍的改法带出来的。同一处第二次被挑出来，就别再补一条排除，换成「只认能证明的那一种」。「少交一次」的捷径，要想清楚它答的号码、时刻会不会让别人的账往回走。
  弄坏了题抓不到，先看题走没走到那条路（v5-72 有四处是题没走到，改题以后都抓到了）；真走不到的，拿多线程压测试：两条队列插队的那条，题考不到，压测 8.4 万回抓到 6 次、改好的 0 次（头一回只有 2 比 0，太少，加跑到够了才算数）。
  和旧版比，旧版要拿 main 上编的，不是自己的头一版草稿（差点把草稿里自己弄出来的毛病记成「修好了老毛病」）。向系统多要资源的地方，先量系统给几个。门槛要离「正常的抖动」够远：七份一起跑还得答一样。
- （v5-71 加）**比帧率以前先比画了几条、再看截图**：少画了东西帧率会虚高（v5-70 就这样多报了七帧）。「失败就不再做」的分支一定要打一行。
  说一处修好了，拿下一局的日志对一遍：该没有的是不是真的一条都没有了（重编的个数从 407、105 到 14、0，才算修好；还没收的局别急着数；中间那次以为修好了其实没有）。
- （v5-70 加）**碰先后、碰线程的改动，五种跑法各连跑 8 遍再算过**：围栏倒退那次，单跑一遍是全对的。**加题先问真 Windows，再写做法**：拿 R24_UNORM_X8 这几种当深度缓冲建，照道理猜是该答失败，真 Windows 答成功。
  新题要拿「故意弄坏」验过才算数：这一轮头一版的空列表那题，弄坏了也照样过（列表里一条命令都没有，根本没走到要考的那条路）。
- （v5-70 加）**报给程序的能力一变，等于打开一条新路**：进 main 以前拿同一个位置的截图和旧版比，别只看探针；只看亮度的数会被菜单、过场骗，要看图。
  查「有时候才出」的毛病，先把日志里每条错误在每一局出现几次，对着出没出毛病列一张表（v5-70 一张表就定了位，之前盯了四轮的线程和内存都不是）。
  机器上有人在用的时候不切诊断、不按键；切之前先看多久没人动键鼠。
- （v5-69 加）弄坏「先后」、会让 GPU 拿到没写过的数的测试，不和游戏同时跑，一次一处，每处之后查 GPU；开游戏前查有没有收不掉的旧进程。
  机器出事以后先对时间线再说原因（v5-69 头一个说法是错的，反查才推翻，已经跟用户说了）。改完一类毛病，先拿旧版跑新题：旧版也对的，写「补保证」，不写「修好」。
  接着往后写的记录要按组切开再算（v5-69 头一遍把两种排法的数混在一起，差点得出「只快一点」）。
- （v5-65 加）出题：推上去以后核对 CI 那次运行用的是不是刚推的提交；真 Windows 自己会崩的题，一种一个命令列表分开问。
  按名字停进程的脚本在跑的时候，自己的命令里别带那些名字。
- （v5-64 加）会让 GPU 上的命令做不完的活（新的画法、开游戏走到新地方）一律套看门狗跑：交完记录写在重启清不掉的地方，交出去十几秒没做完就停自己开的进程。
  卡住以后先看记录里最后哪条没做完，别猜（v5-64 猜了一回「往不存在的层写」，修的是真毛病却不是元凶，白搭用户一次重启）。
- 每做完一个里程碑、或者每 5 轮，复盘三行：对照目标歪没歪、哪里慢、下一步；跑 `missing.py`，更新比快记分牌。
- 给用户：先说离当前里程碑的验收还差什么，再说数字、下一步；白话，全用中文；方向上的大选择给明确建议由用户拍板，小事自己定。
- 崩溃、丢数据、隐私、用户报的问题随时插队。
- 探路分支（worktree）和 main 别共用 `CARGO_TARGET_DIR`：base-host 的构建脚本会记住 worktree 的路径，删了 worktree 以后测试编不过
  （`cargo clean -p base-host` 治好）。v5-2 整轮检查因为这个测试一组没跑，第二遍才对。
- 开窗口的测试（手动跑的也一样）一律带 `KEAINIE_BASE_SHOW_ON=1`：接着副屏就放副屏，没接就放主屏，不因为没有副屏就不显示（用户 2026-12-18）。
  例外是整轮检查：`round.sh` 自己给三角形、小游戏这几样开副屏，**别给整个 round.sh 带这个变量**，窗口题的答案里有屏幕尺寸，
  要在主屏上答（v5-3 带了，窗口题因为副屏是竖着的 1692×3008 新错 5 道，单元测试 `nothing_moves_without_show_on` 也错）。
- 真 Windows 的答案没回来以前，测试里别写自己猜的行为（v5-2 的「终端读到头交空的」就是猜的，v5-3 验收撞上 Python 报错才发现）；
  出题的 C 文件先在本机两种架构编过再推（v5-3 一个变量叫 `far`，是 Windows 头文件里的宏，推上去才编不过，白跑一次）。
  `round.sh` 默认就这样；程序看到的只有那一块屏，答案不变（ADR 0295）。

**出题前六条**（菜单那一轮答了三遍才稳）：① 会改状态的调用、`GetLastError` 先存变量再打印；② 句柄、地址、时间、跟机器走的值不进比的那一行；
③ 改了 DC、窗口、全局状态的问完改回来；④ 缓冲区先算够，新题号开头加进 `compare.awk`，读真内存的题只放整卷；⑤ 存答案照答题日志 diff 给的行号放。
⑥（v5-58 加，GPU 的题）答案是规范定死的吗：过滤、浮点舍入、没定义的值这类留了余地的，输入放在各家都答得一样的点上（坐标放在 1/256 格点），或者按规范给的精度取整再比；拿不准就照规范写个小模型，把没定死的那一样换几种做法算，几种答得不一样就是题没出好。

### 比快记分牌（第一版，2026-12-18，M2 Max；空着的是还没量）
| 项目 | Mac 原生 | 默认运行时 | 底座 | 差在哪 |
|---|---|---|---|---|
| 7-Zip 解压 43 MB、5344 个文件 | 0.52 秒 | 4.81 秒 | **1.1 秒**（v5-1 以前 4.5） | 比默认运行时快 4 倍 |
| 同一个包只算不写（`7z t`） | 0.05～0.10 秒 | | 0.14～0.20 秒 | Rosetta 翻译，约 2 倍 |
| 每个文件的读写开销（上两行相减 ÷ 5344） | 0.08 毫秒 | | 0.17 毫秒（v5-1 以前 0.8） | 剩下多是 `open`、`stat` 本身 |
| 7-Zip 压缩同一批文件（`a -mx1`） | 0.40～0.45 秒 | 2.06 秒（`keainie run`，含它自己约 0.4 秒） | **0.62 秒**（v5-2 三遍都是） | 比默认运行时快 3.3 倍 |
| Python 脚本（循环、JSON、sha256、读写文件），从敲命令到退出 | | 0.91～0.95 秒（程序自己量 0.52～0.56） | **0.72～0.80 秒**（程序自己量 0.53～0.61） | 快 1.2 倍，快在起动；纯算两边都经 Rosetta，差不多（v5-3 量，以前记的是程序自己量的） |
| 最小程序启动到退出 | | 热 65 毫秒、冷 1021 毫秒（k6，mach9-compare.md） | 72 毫秒（`7z i`，不分冷热） | 底座没有 wineserver |
| 程序写过一大堆登记项以后，开一个小程序 | | 还没并排量 | 没写过 37.7 毫秒，写过 3 千个值 37.5，10 万个值 **37.6**（v5-98） | 改动映射着，用到哪把键读到哪；默认运行时每次开头整份读 `.reg` 文件 |
| 32 位程序启动到退出（冷） | | 还没并排量 | 小程序 48.4 毫秒（64 位同样的 43.5），装十二个 dll 的 **80.1**（改以前 102.9，v5-99） | 32 位的 dll 放在同一处、摆好的一份大家映着用；剩下多出来的是换参数那几个 dll 自己开门 |
| DOOM Retro 每帧指令（60 帧时） | | | 18.27 百万条（v5-13） | |
| DOOM Retro 同一块主屏（280 Hz，`-nosound`）每帧：指令、CPU、能量、帧率 | | 装的 DXMT k1：93 百万条、10.6 毫秒、30.7 毫焦、100 帧/秒（掉回 wined3d）；**换 k3：16～20 百万条、约 2.2 毫秒、约 2.8 毫焦、220～280 帧/秒**（v5-14，`default-cost.sh`，帧率读游戏自己画的） | 18.2 百万条、1.83 毫秒、4.45 毫焦、273 帧/秒（v5-14，3 遍） | 同样用 k3 时打平（v5-13 记的「省 5～7 倍」是比到了 k1 的慢路，v5-14 更正）；k3 等发布 |
| 7-Zip 图形界面（7zFM）走 M2 的四步 | | 还没并排量 | 能用（v5-9），解到文件夹 9.3 秒、新建压缩包 14.6 秒，都含起动和脚本里固定等的六七秒 | 要给默认运行时也接上合成输入才比得了 |
| SumatraPDF 启动到文档加载完（三页中文 PDF，程序自己打的 `LoadDocument` 那一行） | | 还没并排量 | 冷 1.16 秒、热 0.43 秒（v5-12） | 默认运行时要接合成输入、读得到程序的日志才比得了 |
| osu!lazer 主菜单（副屏 60 Hz、窗口 800×600、不限帧），每秒：CPU、功率、帧率 | 0.51～0.61 个核、0.13～0.15 瓦、57～61 帧（跟屏幕同步） | 0.85～0.93 个核、1.03～1.24 瓦（v5-25）；帧率 38～53（v5-26 窗口在最前面重量；v5-25 记的 306～615 是窗口被挡着量的） | **0.56～0.80 个核、0.45～0.71 瓦**、42～61 帧（v5-26 重量；改以前 7.6 个核、7.0 瓦） | 底座功率最低；帧率两边都跟着屏幕走（底座放主屏 147～245） |
| D3D12 着色器第一次用：DXIL 翻成 Metal 源码、苹果编成库（影之刃零存下来的 13416 个，一个线程，平均每个） | | 默认运行时没有自己的 D3D12（走 D3DMetal，不能再分发） | 翻译 **4.5 毫秒**（v5-45 以前 23.7）；苹果编 **198 毫秒**（v5-45 以前按系统默认的 4.1 版 535，抽 105 个量）；v5-50 不给值赋 0、v5-51 只用一次的纯运算内联，一共再快 34%（另抽 113 个：283 → 218 → 187，最慢的 1810 → 1105 → 825） | 苹果编译器每种纹理类型一笔固定开销，版本越新越贵；同一份源码第二次编系统有缓存，0.2 毫秒 |
| D3D12 大游戏开头预编着色器那一关（影之刃零，约五万个不同的着色器，14 个线程同时建；v5-61、v5-62） | | 默认运行时没有自己的 D3D12 | **约 2 分钟过、进主菜单**（v5-62 管线放到后台建：六万多次建管线 80 秒答完，交命令前等管线合计 0.9 秒、最长 0.18 秒）；v5-61 当场编：8 分钟到 38%，一遍二十多分钟 | 系统缓存满着、每个都全新编也这么快；还能快的是不经 Metal 源码（苹果前端占全新编的六成多） |
| D3D12 大游戏关卡里（影之刃零头一关开头，1280×720 窗口，站着不动；v5-65） | | 默认运行时没有自己的 D3D12 | 约 31 帧/秒、2.6～3.1 个核、11 GB（画面还不对、开着逐条记录量的，只当起点） | 主菜单 60 帧/秒是被限住的；还没和别家并排量 |
| D3D12 大游戏真打一场（影之刃零和左殇，2560×1440 无边框、画质最低、开垂直同步，边跑边快速转视角、同时攻击、跳；v5-90） | | 默认运行时没有自己的 D3D12 | **57～59 帧/秒**（屏幕 60 赫兹；v5-88 是 45.7～46.8），显卡每帧 15～17 毫秒，内存 10～12 GB | 显卡每帧刚压在线上，重的场面掉一两帧；和 CrossOver 并排还没量（要用户点头） |
| 同一个引擎换后端（Godot 4.8，20 种效果逐张和真 Windows 比；v5-91） | | 走 Vulkan（MoltenVK） | 画面 15 步差 0.02 以内，其余不比 Vulkan 差；快慢没量（两边都顶着 60 帧） | |
| 从 Keainie 里双击安装包（7-Zip）到看见它的窗口 | | 9291 毫秒（同一个 App 选默认运行时；头一回 25 秒） | **1341 毫秒**（M11，v5-101，五遍中位） | 新环境的登记项在选运行时的时候就备好了，没有服务进程要等 |
| 点启动台里的图标到看见窗口 | | 还没并排量 | 423～1067 毫秒 | |
| 程序抄一次整个屏幕（1280×720 点那块，`BitBlt` 从屏幕抄；v5-103） | | 还没并排量 | 空桌面 1.07 毫秒，满屏是自己的窗口 **1.28～1.41**（改以前 31.2），满屏是别的程序的窗口 **4.7～5.3**（改以前 40.6） | 以前一个点一个点算，现在整行抄；录屏每秒 30 帧跟得上 |
| 编辑框里一段五万字，打一个字（折行，v5-102） | | 还没并排量（同一份 Wine 代码，估计和改以前一样） | **40 毫秒**（改以前约 2 秒） | 还是整段重排，真 Windows 也慢，没并排量 |
| 刚装好的运行时，头一个用显卡（D3D11）的程序载入显卡库 | | 还没并排量（带着同一个文件，应当一样慢） | **0.05 秒**（改以前 9.5 秒，v5-105；装好时后台先翻译一遍，十几秒） | 系统翻译过的留着，挪了地方重来 |
| DirectWrite 列系统字体（VS Code、火狐、Chrome、WPF 开门都要，每个进程一回） | | 还没并排量（同一份 Wine 代码） | 64 位新进程 **5.5 毫秒**，32 位 6.2（v5-112，改以前 90、93），真 Windows 0.7 | 370 个文件的资料建好一份大家映着用（ADR 0348，[量法](research/font-list.md)）；头一回建那份还要扫一遍 |
| 进程数、内存（轻不轻；2026-12-30，footprint） | | 睡 20 秒的小程序：7 个进程、约 76 MB（k8，刨掉马上要走的 wineboot） | 同一个程序：**1 个进程、6.4 MB**；开着一个窗口的（没开真窗口）1 个、12 MB，记事本 13 MB | 没有 wineserver、services、winedevice 这些常驻的；用到服务才开，走光就收 |

- 默认运行时就是 CrossOver 26 的源码加我们的补丁，同机同数据比它，就是和 CrossOver 那条路比。
- CrossOver 成品、Parallels、苹果的移植工具：上网查了（2026-12-18），都是零散的个人报告，没有受控对比，只当参考，不进记分牌。
  要同机比 CrossOver 成品得用户点头（交接说明：不碰 CrossOver），记在 NEEDS_YOU。Mach9 整套比过（mach9-compare.md）。
- 做不到的照实写：内核级反作弊、要装驱动的，不做，会一直输给虚拟机。
- 量法：解压那几行 `cd $S/b7z/w`，原生 `$S/b7z/mac/7zz t|x out.7z`，底座 `keainie-base --ntdll-start <ntdll> $S/b7z/app/7z.exe t|x out.7z`，各两遍。

### 已有的数说了什么（2026-12-18 把研究文档、交接说明通读了一遍）
- **「常用调用当场答」不值得做**（算出来的，没动手）：游戏一帧里底座的系统调用只占每帧 CPU 的 2～3%（[frame-cost.md](research/frame-cost.md)），
  每帧 26～28 次、每次 0.06～0.09 微秒（[nt-traffic.md](research/nt-traffic.md)）；解压 5344 个文件的进出合计也就几毫秒。少过几次桥赚不到。
- **游戏一帧花在哪**：Windows 主线程约 55%（Rosetta 翻译过的游戏和 DXMT 的代码），Mac 主线程约 20%（三成在提交 Metal 命令缓冲区），
  DXMT 渲染线程约 17%，显卡几乎闲着。
- **手里已经比别人快、还没拿出去的**：32 位 DXMT 去掉 SJLJ 登记（32 位 bgfx 快 67～81%，`dxmt-v0.81-k2` 等用户点头发布，NEEDS_YOU 第 5 项）；
  DXMT 帧延迟的修复（窗口模式 56 → 98 帧，上游还有这个毛病）；k8 一直没发（补丁 0012、0013 在 v5-93 随 k8 发了，0011 还没进）。
- **过时的文档**（主线轮顺手改）：BACKLOG 的 B104 和主线次序、[nt-answers.md](research/nt-answers.md) 开头的分数、[compat.md](compat.md) 没有底座一列、
  [post-rosetta.md](research/post-rosetta.md) 没有底座那一行（底座的 x86 代码同样靠 Rosetta）。
- **交接说明里准了、一直没用的**：自动成批出题、拿 Wine 的测试当出题清单、在 GitHub 的真 Windows 上跑真游戏留截图；
  要用户点头的：本地真 Windows 直接答题（每问一次 15 分钟缩到一两分钟，方案还没写，记 NEEDS_YOU）。

### 和 Codex 合作（2026-12-26 晚用户恢复）
直接用命令行派：`codex exec -C <它自己的克隆> -s read-only 或 workspace-write -o <结果> "$(cat 任务书)"`，放后台，跑完有通知；同时最多两件，不再隔着桥等。它（GPT-6.3 Astra）强在命令行里长时间自己干、
在现成的大仓库里改代码、按任务算便宜（[OpenAI 的发布说明](https://openai.com/index/introducing-gpt-6-3-astra/)，都是它自己的数），额度又和我的分开算，所以派：独立审查、照明确目标的提速、机械的活、普查、难题探路。底座的设计、
过关判断、提交推送我留着。沙盒不放开：它的[系统说明](https://deploymentsafety.openai.com/gpt-6-3-astra)里，被拦以后硬做的比例比上一代高。它的成品当线索，我审过、测过再收。

2026-12-18 到 26 没有 Codex 的时候，
[codex-tasks.md](codex-tasks.md) 里没收尾的，照第一性重排：

| 题 | 怎么办 |
|---|---|
| T-293 审 `winmeta.rs`（属性、时间存错会丢信息） | 做：M1 重写文件这一层时一起审 |
| T-238 句柄继承三处 | 做：改开子进程那一类时一起修 |
| T-245、T-235 界面语言层的毛病 | 做完了（2026-12-13 的主线轮，ADR 0213「后来」第六轮；v5-10 核对过） |
| T-212、T-217 底座每次调用固定的成本 | 当线索：结论是每次零点几纳秒到二十几纳秒，不是大头 |
| T-230、T-231 DXMT 的显卡成本、不用 sudo 量显卡时间 | 当线索：M4、M6 |
| T-246 窗口线程交接 | 当线索：M4、M7 |
| T-016、T-109 整块桌面全屏 | 并进 M7，在底座的窗口层上做，不改 Wine 的 Mac 驱动 |
| T-294、T-300、T-302、T-303、T-305（属性后续、HALFTONE、粗线、缺字的宽、椭圆区域的像素拟合）、T-115 | 放后：不挡成品 |
| T-279、T-297 | 已经自己做了（`q_share.h`、`w_memdc.h`） |

Codex 交过的成品在桌面的沟通桥里（不进仓库），只当线索；底座的代码照真 Windows 的答案自己写。

### 轮次账（每轮一行；类型：探路、定型、主线、插队）
| 轮 | 日期 | 里程碑 | 类型 | 做了什么 | 结果、离验收还差什么 |
|---|---|---|---|---|---|
| v5-33 | 2026-12-19 | M7b | 定型 | 我们的 d3d12 画出三角形：根签名序列化（照真 Windows 的字节）、DXBC 校验码、管线状态（翻译接进 Mac 那一半）、画图那几条命令 | `ours.sh` 33 / 33（根签名三种字节、改坏认不认、三角形像素都和真 Windows 一样）；故意弄坏五处都抓到。离影之刃零台阶 B 差：根参数和描述符绑定、纹理采样、计算着色器、12_0 要的功能 |
| v5-34 | 2026-12-19 | M7b | 定型 | 着色器读资源：翻译加资源表、句柄、常量缓冲、采样、读写缓冲、线程号、比较、选择；d3d12 加描述符、根参数、计算管线、Dispatch | `ours.sh` 38 / 38（方块、计算两题和真 Windows 一样），`test_shaders` 5 / 5；故意弄坏五处都抓到（表的起点那处补了题才抓到）。离影之刃零台阶 B 差：12_0 要的其余功能（深度模板、混合、类型化 UAV 读）、如实报上去、重跑游戏 |
| v5-35 | 2026-12-19 | M7b | 定型 | 探路开关让游戏过设备检查；接口认到最高版本；堆和放置资源（Metal 放置堆）、深度模板 | `ours.sh` 49 / 49（堆、共用内存、深度四遍和真 Windows 一样，占用大小查不比它小）；故意弄坏七处都抓到（两处补了题才抓到）。影之刃零：过了设备检查、建了堆，停在 `CreateCommandSignature`。离台阶 B 差：间接绘制和计算、如实报 12_0 前还缺的功能 |
| v5-36 | 2026-12-19 | M7b | 定型 | 带索引的绘制、命令签名和 `ExecuteIndirect`（计数缓冲在 GPU 上处理）、显存预算、时钟校准 | `ours.sh` 60 / 60（索引、间接画、间接算、签名检查、显存、时钟和真 Windows 一样）；故意弄坏八处都抓到。影之刃零：过了命令签名、显存预算、时钟，停在建 `R8G8B8A8_TYPELESS` 的渲染目标。离台阶 B 差：格式和纹理维数整类、如实报 12_0 前还缺的功能 |
| v5-37 | 2026-12-19 | M7b | 定型 | 两半共用的格式表（92 种）；拷贝摆法（块压缩、三维、数组）；一维、三维、数组纹理；无类型纹理和换格式的视图；三种方向的拷纹理和 `CopyResource`；探路开关不再多报「有就用」的功能 | `ours.sh` 75 / 75（摆法 12 行、无类型视图、来回拷都和真 Windows 一样）；故意弄坏九处抓到八处。影之刃零：建过了资源，停在 `CreateQueryHeap`。离台阶 B 差：查询堆、二维以外的着色器资源视图、如实报 12_0 前还缺的功能 |
| v5-38 | 2026-12-19 | M7b | 定型 | 查询堆（遮挡、二值、时间戳分块、CPU 上解析）；围栏空事件真等、不设上限；私有数据、显卡 LUID；队列自己的线程和推围栏线程（Mac 那一半发号码） | `ours.sh` 85 / 85（查询五行、围栏、私有数据三行、队列等围栏都和真 Windows 一样）；程序线程上 200 次交加推 53 → 9 毫秒；故意弄坏十四处抓到十三处。影之刃零：过了查询堆和驻留管理器，窗口开出来，停在建计算管线（着色器翻译）。离台阶 B 差：动态资源、流程控制、一批 dx.op、二维以外的着色器资源视图 |
| v5-39 | 2026-12-20 | M7b | 定型 | 着色器翻译：流程控制（循环、分支、switch、PHI）、6.6 的句柄、共享内存和局部数组、二十几个 dx.op；设备单例、子对象 GetDevice 和设备引用；CI 老 SDK 编得过 | `ours.sh` 91 / 91（flow、shared、device_identity 都和真 Windows 一样）；影之刃零 15 个计算着色器全部翻得出、Metal 编得过；故意弄坏十七处抓到十五处。游戏过了建管线，停在 `CreateSwapChainForHwnd`。离台阶 B 差：交换链和 Present、二维以外的着色器资源视图 |
| v5-40 | 2026-12-20 | M7b | 定型 | 交换链（建、缓冲、Present、改大小、GetDevice）、显示器；读小转储的工具 | `ours.sh` 101 / 101；故意弄坏十二处都抓到，连跑 8 遍都过。影之刃零建了交换链；有 Steam 覆盖层时崩在覆盖层里，不加载覆盖层时 Present 了一次、建 1250 多个管线全卡在 `CreatePipelineState`（管线状态流）。离台阶 C 差：管线状态流、覆盖层 |
| v5-41 | 2026-12-20 | M7b | 定型 | 管线状态流（`CreatePipelineState`）、混合、混合因子 | `ours.sh` 105 / 105；故意弄坏十五处都抓到，连跑 8 遍都过。影之刃零（不加载覆盖层）不再退出、一直 Present；1031 个管线卡在图形着色器翻译。离台阶 C 差：图形着色器的剪裁距离、`EXTRACTVAL`、类型缓冲等，和覆盖层 |
| v5-42 | 2026-12-20 | M7b | 定型 | 图形着色器翻译：类型缓冲、系统值、丢弃、导数、位运算、波运算、纹理和组内原子、四个一组；修探路记录写出界的崩溃 | `ours.sh` 120 / 120；苹果编译器合成原子的毛病绕过去了；影之刃零 409 / 416 个着色器翻得出，**画出了第一帧（台阶 C 过）**。离台阶 D 差：多出口循环、分量类型 14、输入布局等 512 个管线 |
| v5-43 | 2026-12-20 | M7b | 定型 | 游戏的着色器全存下来离线翻：多出口循环、签名数组、Gather、unorm、缓冲问尺寸、换类型的指针、计算着色器求导、IsNaN 那几条、多重采样、16 个以上的采样器、只写纹理、32 个顶点缓冲槽；无绑定资源的翻译（Mac 那一半先拦住） | 13549 个里 13416 个翻得出（上一轮 3%），Metal 编不过的只剩 1 个；新题十二行真 Windows 答了，本机一字不差，故意弄坏十二处抓到十处（上一轮欠的第二批补跑十二处抓到八处）。影之刃零过了「Compiling Shaders」，没建成的管线 512 → 约 57。中途 GPU 彻底坏了，用户重启后验完、提交。离台阶 D 差：重跑游戏、无绑定资源和光线查询 |
| v5-44 | 2026-12-20 | M7b | 定型（未提交） | v43z 验完提交；无绑定资源两半接上（描述符那一格放 GPU 句柄或地址、堆的内存直接包成 Metal 缓冲、资源全常驻、用到堆的命令串成一串）；视图按形状和 mip、层范围建；空描述符给全 0 替身 | 无绑定题七行六行和真 Windows 一字不差（第七行是按显卡不同的两个数，挪到 info 行）；加空描述符那版没在本机跑。游戏又在编着色器，跑到三分半 GPU 又坏了：内核日志里游戏旁边的进程撞上 1.5 GB 的地址空间上限，同一刻 GPU 内存映射失败。离台阶 D 差：重启、弄清谁设的上限、光线查询、64 位原始缓冲 |
| v5-45 | 2026-12-20 | M7b | 定型（未提交） | GPU 坏着，量着色器第一次用要多久：翻译换支配树、去掉正则（快 5.2 倍，13549 个一字不差）；苹果编译按着色器要的最低语言版本（3.1、3.2）编，不用默认的 4.1 | 翻译平均 23.7 → 4.5 毫秒；苹果编 535 → 198 毫秒（抽 105 个），全部 13416 个只有原来那 1 个编不过。离台阶 D 差：重启、本机比对后提交 v5-44 和 v5-45、弄清地址空间上限、光线查询 |
| v5-46 | 2026-12-20 | M7b | 定型（未提交） | GPU 坏着：编译时间查到底（剩下是苹果编译器本身）；比较采样 SampleCmpLevelZero、64 位原始缓冲读写、覆盖掩码，先问真 Windows | 样本翻得出 13416 → 13428（除光线查询外只剩 1 个 WaveMatch）；新题真 Windows 答了，本机要等 GPU。离台阶 D 差：重启、本机比对后提交 v5-44～46、弄清地址空间上限 |
| v5-47 | 2026-12-20 | 主线 | 查清一半 | GPU 一跑游戏就坏：不是哪个进程的地址空间上限（默认运行时的进程都是无限大），是全机共用的一块 1.5 GB 映射空间被用满了，各进程都撞上；最像元凶的是游戏起的那个着色器编译服务，游戏退了它还占着几百 MB | 请用户强制退出那个进程试试（不行再重启）；删掉 v5-44 那处猜错的诊断；备好不开游戏的重现脚本。离台阶 D 差：GPU 恢复、提交 v5-44～47、防住这个坑 |
| v5-48 | 2026-12-20 | M7b | 量了两样 | GPU 还坏着（进程 11270 还在）；系统编译服务内存随建的管线涨、程序退了就还，11270 是被留下的；系统已经把编好的库和管线存在磁盘上，第二次 0 毫秒，自己再存一份不做；翻不出的只剩光线查询 | 离台阶 D 差：GPU 恢复（等用户退掉 11270 或重启）、比对后提交 v5-44～48 |
| v5-49 | 2026-12-20 | M7b | 备齐 | GPU 还坏着；写好弄坏验证脚本 verify4.sh 和提交脚本 q-v44.py，GPU 一好就能比对、验收、提交 | 离台阶 D 差：GPU 恢复（等用户退掉 11270 或重启）、比对后提交 v5-44～49 |
| v5-50 | 2026-12-20 | M7b | 定型（未提交） | GPU 还坏着；苹果编译时间跟 MSL 行数走，花钱的是开头两万多个值的赋 0：只声明不赋 0，抽样平均快 23%、最慢的快 39%，全量翻译除此以外逐字一样、编不过的还是那 1 个 | 离台阶 D 差：GPU 恢复（等用户退掉 11270 或重启）、比对后提交 v5-44～50 |
| v5-51 | 2026-12-20 | M7b | 定型（未提交） | GPU 还坏着；只用一次的纯运算内联进用它的那一句，抽样平均再快 16%、最慢的再快 26%，最大的着色器行数减半，13428 个全编过 | 离台阶 D 差：GPU 恢复（等用户退掉 11270 或重启）、比对后提交 v5-44～51 |
| v5-52 | 2026-12-20 | 主线 | 实测过了 | GPU 还坏着；编译时间那条线停（剩下的是真被用好几次的运算）；B119 补丁 0013 解锁时实测：程序被激活时的卡顿 40 → 5 毫秒，等 patches/wine/README.md 别的会话提交后再挪 | 离台阶 D 差：GPU 恢复（等用户退掉 11270 或重启）、比对后提交 v5-44～52 |
| v5-53 | 2026-12-20 | M7b | 备齐 | GPU 还坏着；跑游戏的看门狗 guard.sh：内核一报映射空间满就停游戏，记编译服务内存，停完查 GPU | 离台阶 D 差：GPU 恢复（等用户退掉 11270 或重启）、比对后提交 v5-44～53 |
| v5-54 | 2026-12-20 | M7b | 等 | GPU 还坏着（开机 7 小时 56 分，11270 还在）；main 的 CI 绿；没有不靠 GPU、又挡台阶 D 的活了，拉长到一小时一查 | 离台阶 D 差：GPU 恢复（等用户退掉 11270 或重启）、比对后提交 v5-44～53 |
| v5-55 | 2026-12-20 | M7b | 等 | GPU 还坏着（开机 8 小时 56 分，11270 还在） | 离台阶 D 差：GPU 恢复（等用户退掉 11270 或重启）、比对后提交 v5-44～53 |
| v5-56 | 2026-12-20 | M7b | 查清 | 用户退掉 11270：GPU 好了一大半（简单测试全对，坐实元凶），比对 137 / 146，3 次命令被拒、老版本也一样；40 分钟后又坏回去（没有新的大编译服务），只能重启 | 离台阶 D 差：重启、比对后提交 v5-44～53 |
| v5-57 | 2026-12-20 | M7b | 等 | 还没重启（开机 10 小时 26 分），GPU 坏着 | 离台阶 D 差：重启、比对后提交 v5-44～53 |
| v5-58 | 2026-12-20 | M7b | 验收 | 重启后 GPU 全好；cmp_linear 是题出在规范没定死的地方（WARP 截到 1/256、苹果不截），坐标改到格点上、按 1/256 比，146 / 146 | 离台阶 D 差：提交 v5-44～58，进游戏看停在哪 |
| v5-59 | 2026-12-20 | M7b | 插队（伤机器） | 提交推送 v5-44～58；工具进仓库 `tools/gpu-health/`；纯 Metal 进程怎么停都不留编译服务，游戏一分钟就留下一个 714 MB 的（GPU 没坏）；游戏窗口开着、在画 | 离台阶 D 差：分清游戏为什么留下编译服务、换一种不留的停法，再进游戏看停在哪 |
| v5-60 | 2026-12-20 | M7b | 插队（伤机器） | 查清并改掉：计算过程后面跟带时间戳采样的计算过程，系统让整个命令缓冲失败、进程死后收不回；采样改挂拷贝过程；探针加 `compute_timed`，147 / 147；原生最小重现和「收没收回」的检查进仓库 | 离台阶 D 差：过游戏自己的加载画面（75 秒还在编着色器）、11 个计算管线和带几何着色器的管线没建成 |
| v5-88 | 2026-12-23 | M7b | 定型 | **打半小时左右游戏没了：修好**（类型缓冲的视图只添不减，攒到 73 万个）；贴图上的原子操作后面的拷贝、画会等了；断开值列表从平方变线性 | `ours.sh` 2225 / 2225（七种跑法各连跑 8 遍一样），保险 4 / 4，存盘 33 / 33；实战两局常驻 7500 到 8000 个不涨；和左殇真打、镜头真转 45.7 到 46.8 帧，显卡每帧 19 到 21 毫秒；离验收还差：真打稳 60 帧（要减到 16 毫秒以内），新招式头一回现编着色器的停顿 |
| v5-91 | 2026-12-23 | M7b | 定型 | **第三批考题 Godot 画对了**：别家编译器出的 DXIL、换形状的视图、标准采样位置；绕开苹果着色器编译器丢常数表的毛病 | `ours.sh` 2396 / 2396；Godot 20 步里 15 步差 0.02 以内；影之刃零同样条件下 43.5～44.1 帧，上一版 42.7（这回显示器没接着，游戏内部画面是 1280×720，平常是 856×480） | 离验收差：重的场面还会掉一两帧；头一回进关卡的停顿 |
| v5-92 | 2026-12-23 | 主线 | 插队（用户报的） | **Steam 顶上的菜单不闪黑了**：Wine 的 Mac 窗口层等第一张画面真上了屏才算画过，补丁 0013；新工具 `tools/first-frame`（录屏和真 Windows 比）、`tools/ask-windows`（随便一个 C 程序去问真 Windows） | `tools/first-frame` 16 / 16（旧运行时 3 / 16）；真 Steam 上来回划 12 次，闪黑 8 次变 2 次，剩下的是程序自己交的黑画面；故意弄坏 8 处抓到 6 处。要发布 k8 才到用户手上（NEEDS_YOU 第 17 条）。离 M7b 验收差：重的场面还会掉一两帧；头一回进关卡的停顿 |
| v5-93 | 2026-12-23 | M9 | 定型 | **大软件要的头一批**（给线程排队的调用、监看登记项、列字体和字体文件夹、字的轮廓、图案画刷、窗口菜单、别睡、界面语言跟着 Mac）；并行放了二十来路 agent，这是头一份合进来的 | VLC 从开不了到放得出片子；窗口题 1182 变 1300 / 1473，整卷 2487 / 2544，没有退步；冷启动 39 毫秒，和以前一样；故意弄坏 25 处，头一遍抓到 22 处，另外 3 处补了题 | 离 M9 验收差：线程之间发消息（第二批）、剪贴板、VS Code 和 Firefox 的崩溃、三份验收脚本 |
| v5-94 | 2026-12-24 | M9 | 定型 | **大软件要的第二大批**：并行十几路合到一起（别的进程的内存、句柄、窗口，套接字，剪贴板，作业，摆窗口，滚动条，画图和字体，盯文件夹，安全描述符，自己写的 icuuc.dll）；修了「删 Mac 符号链接删掉那头的原文件」；同一天默认运行时换成 k8 | 火狐的窗口整个画出来了；`M9-vlc.sh` 27 / 27；窗口题 2571 / 3076、整卷 3228 / 3286，没有退步。总审挑出 89 条，一部分改了，其余 B132 | 离 M9 验收差：VS Code 窗口里面是空的（往别的进程的窗口上画，已做好还没合）；火狐要用户点头接受条款；B132 里丢数据、崩溃的几条；三份验收脚本进仓库 |
| v5-101 | 2026-12-25 | M11 | 定型 | **从 Keainie 里双击安装包装、点图标开、卸，全程走底座**（ADR 0320，做完了，2026-12-26 用进了 main 的代码从头验收 59 / 59）：家指到一个环境、停和列、图标和程序坞、报错说人话；选用底座时先备一遍。同时在改的：硬链接名那一批（三轮审查）、重启后再换文件（ADR 0321，审出十条）、几个进程合用一块桌面的快慢、老程序的字和内存 | `M11-app.sh` 真窗口连着三轮 40 / 40；双击 7-Zip 安装包到看见窗口，底座中位 1.37 秒，默认运行时约 9 秒（头一回 27.6）；点图标 0.38～0.82 秒 | **默认运行时 k9 发布、设成仓库默认**（八份补丁，用户点头）。硬链接名那一批五轮审查、停环境六轮审查，和运行时从源码一条龙编成品（GitHub 上从头编 56 分钟，包 72 MB）一起进 main。**停环境第六轮又审出几条正在存的会断在半路的**（进 B142 ⑮）：照样子一种种补，每轮都漏一种，第七轮把默认反过来（默认等它自己走，要当场结束得证明没有事做），再加随机拼程序的考题。底座运行时还没发布，用户现在碰不到这段，所以先进 main，不让修好丢数据的硬链接那批陪着等。第七到第十轮把默认反过来、一家子整串停住一起收，审过进 main；下载挪到安装锁外。验收那遍：双击 7-Zip 安装包到看见窗口底座中位 1341 毫秒、默认运行时 9291 毫秒，点图标 423～1067 毫秒。**M11 验收过了**；底座运行时还没发布，用户手里的 App 用不上，发布要用户点头 |
| v5-102 | 2026-12-26 | M12 | 定型 | **五路的活合成一批进 main**：几个程序合用一块桌面、.NET 程序开得了、编辑框照真 Windows、按句柄做事不看路径、泰文一类的字不写出数组。扫了二十四款常用软件，照结果定下 M12。探路两把都赢，没进 main：arm64 程序不经 Rosetta（压缩快两成多）、自己翻译 x86-64（压缩到 Rosetta 的 0.75～0.84） | 小题 76692 行没有退步，安装包 48 / 48，.NET 32 / 32；列全部窗口快 33%，切换窗口快 22%，画字慢 3% | 离 M12 验收差：13 款做完（没走 App），要 22；正在修 Git Bash（窗口里能用了）、Chrome、Qt 6 的线程号（直接读 gs:0x48）、小字间距 |
| v5-103 | 2026-12-26 | M12 | 定型 | **常用软件一批根**：网页服务接口（http.sys、httpapi.dll）自己写；没人听的端口照真 Windows 再敲两秒；桌面上常驻的那扇窗口（Progman）；截屏看得见别的程序的窗口；DXGI 复制桌面；系统自带的 ICU；gs 里的栈底和线程号；等垂直同步；播放器接得上系统的渲染器。重扫脚本 `tools/milestones/M12-apps.sh` 进仓库 | 22 / 25 从头做到尾、拿成品核对（不过的：Thunderbird、Telegram 只到登录，qBittorrent 停在许可页）；抄一次全屏 31 毫秒变 1.4 毫秒，别的程序的窗口 41 变 5.3；VLC 27 / 27、VS Code 12 / 12、火狐 33 / 33 | 离 M12 验收差：换成 GitHub 整编的运行时，从 Keainie.app 点开、开真窗口再扫一遍（v5-104 做完） |
| v5-104 | 2026-12-26 | M12 | 定型 | **M12 验收，底座公开发布**：GitHub 整编的包从头验收（小题、.NET、M11、二十五款、真窗口）；用户点头后把 `keainie-base-0.1.0` 和三个附件发到仓库，App 里选了就下。真窗口照出一处自己的毛病：程序在 `bin` 里时只给它看得见 `bin`，GIMP 开不了、Inkscape 弹报错框，改成给到软件自己那一层（ADR 0075「后来」） | 二十五款 22 / 25；有窗口的 17 款从真窗口里都开得好（mpv 要拿它打开片子，直接双击不出窗口）；M11 59 / 59；.NET 32 / 32 | M12 过了。离 M13 差：Steam 那一路接上 main，用户登录 |
| v5-106 | 2026-12-27 | M13 | 定型 | **终端、Vulkan、托盘、退出，几类一起补上**：伪控制台（ConPTY）从头写，程序开的终端里能跑 cmd、改大小、认转义和修饰键；AF_UNIX 套接字父子进程能连；以前底座完全没有 Vulkan，现在接上 Mesa 的 KosmicKrisp，叠上 Zink 还有带兼容配置的 OpenGL 3.3（先放在开关后面，ADR 0326）；托盘图标放到 Mac 菜单栏（ADR 0325）；Cmd-Q 先关窗口再退，Unity 游戏不再一半机会崩（ADR 0324）；自己写的 powershell.exe 把命令转给装着的 PowerShell 7；有 WARP 那块适配器。大半是 Codex 写、这边问真 Windows、审、在真显卡上跑 | 扫的二十四款从 16 款到 **20 款**（多了 Alacritty、WezTerm、ImHex、PPSSPP）；屏幕题 58 行、转义按键题 107 行两种位数和真 Windows 一字不差；Vulkan 三角形两种位数画对；Muck 连退八回都正常 | 离 M13 验收差：用户本人登录一次，登录后下、开一款小游戏量帧率。接着：把文件拖进窗口、自带 conpty.dll 的终端、Vulkan 驱动打进运行时 |
| v5-107 | 2026-12-27 | M13 | 定型 | **程序之间说得上话**：同一个程序里一条线程调另一条线程的 COM 对象，以前在底座上一次都没成过（借来的 combase 把线程号截成 16 位，补丁 0076），外壳的对话框、拖放、.NET 都走它；程序之间的拖放跨进程也通了，对方只收老式消息（WM_DROPFILES）的也投得到（补丁 0077），两种位数各 179 行和真 Windows 一字不差；从访达拖文件 33 行全对（ADR 0327）。常驻的软件用得了：全局热键、气泡通知走 Mac 的通知中心、听得到别的程序的窗口事件（ADR 0328）。终端收尾：conpty.dll 用自己的（补丁 0069），鼠标、系统消息补到 1579 条（补丁 0075）。装着官方的 PowerShell 7 时 pwsh 进 PATH。新 OpenGL 改成不用每个程序放 dll（ADR 0329），等 GitHub 编出那几个库再在真显卡上验，没有时照旧。通知框架用到才装，冷启动回到 43.1 毫秒。扫的软件加到 55 款，开得了 53 款，剩 paint.net（Direct2D 特效）和 Windows Terminal。教训 82、83。离 M13 还差：用户本人登录 Steam，登录后量帧率 |
| v5-110 | 2026-12-27 | M13 | 定型 | **Direct2D 的边不再是锯齿**：每个点 8×8 格平滑，1522 行真答案两种位数全对（补丁 0176 到 0179、0217 到 0229），一万方块 246 毫秒变 205，折线第二回起 1 毫秒；特效套特效 243 行对 247（0200），直接拿 WIC 位图当位图（0201），剩下的方法 337 行对 243。**控制台**：在 Mac 的终端里直接跑 Windows 命令行程序（0213），转义按看得见的一屏算 131 行全对（0214），`system` 开的子进程照号码拿得到控制台。图片编解码第二轮（0190 到 0199），坏图片五种格式各三十万份不崩；XmlLite 读坏 XML 不再卡死，3253 行全对（0237）；任务对话框定大小、能滚、不空转（0230）；着色器反射 575 行全对（0244、0245）。Direct2D 画到一半换目标 90 行全对（0252），颜色管理认真的 ICC（0250、0251，对了三分之一）。取消息带走别的窗口的重画和定时器，整卷照出、修好。paint.net 主窗口里面也画得出，停在系统的合成器（B160，在做）。Rosetta 断言中止记 B159。教训 90 到 94。离 M13 还差：用户本人登录 Steam，登录后量帧率 |
| v5-111 | 2026-12-27 | M13 | 定型 | **在底座自己的 Steam 里下了一款游戏、开起来玩**：用户本人登录以后，自动登录、下载（100 MB，7 秒）、装好、从 Steam 里点开 Muck、联网开房间进局，站着 120 帧封顶，边走边快转边打边跳 114 帧，最长停 164 毫秒。挡在前面的是磁盘文件带完成回调的读写，以前答没做（`fileapc.c` 86 行对 84）。**Rosetta 偶尔中止程序的根修好**（B159）：别的线程正收信号时去问它的寄存器，改成停下马上放开，paint.net 连开二十五回一回没中止。**新环境头一次开从两秒到不到半秒**：拼包时就登记好随包带走。**在 Mac 上照 Mac 的习惯按键**（B162 头一批）：Command 当 Ctrl，剪贴板双向的文字、图、文件都实测过。**DirectComposition 画得出来**（B160 第二步）：真显卡上 8124 行对 7600、7704。颜色管理认真的 ICC 23906/25550，加密接口 86 行全对、第二份 1027 行对 499，着色器拆段 282 行对 219。台子加 `frames`，报每秒几张、最长停顿。教训 95、96。离 M13 还差：真窗口里的帧率、和默认运行时并排；公开包要换成带这些的 0.1.1 |
| v5-112 | 2026-12-30 | M13 | 定型 | **「在 Mac 上用着顺手」一整类**：窗口按屏幕真像素画、跨屏换倍数（ADR 0331、0339），打印（0334）、打开和另存用 Mac 的面板（0350）、废纸篓（0344）、输入法和键盘布局（0337、0338）、声音和代理跟着 Mac（0346、0347）、WebView2 用 Mac 自带的网页引擎（0351）、界面 30 种语言。**半路断掉也不丢**：注册表、存盘、改名、覆盖（0371 到 0377、0391 到 0398），每个断点停下来演过，没真拔电。Codex 连着两天写了 544 件，这边换齐系统库、分七块审、坐实的毛病带测试修掉 | 空程序 121 毫秒变 67、开窗口 173 变 116、.NET 554 变 489；小题 778 份 117563 行，比上一版多 923 行；真 Windows 四十题 1660 行从 470 对到 775 | 离 M13 验收差：真窗口里重量帧率和处理器占用；底座 0.1.1 发布要用户点头。下一轮头一件：触发当场归排着的人（B261，写好了）；再按类修四十题剩下的八百来行 |
| v5-113 | 2026-12-30 | M13 | 定型 | **照真 Windows 的答案一口气修十一类**：正装载着的 exe、dll 不给写坏，符号链接和附加流是真的（ADR 0401、0402），窗口坐标到 32 位尽头，窗口消息，高斯和卷积核，表情，合成器给 Avalonia 用的那几样，Vulkan 登记，WebView2 三道坎（0403），地区名，作业对象、服务、加密错误码。**正式包从头验**：换版来回五次不丢存档，整卷照出 D3D11 窗口画不出来，根是底座照编译编号认 DXMT，改成认布局记号（DXMT 0018）。**再扫二十款没碰过的软件** | 前一批卡住的五款都开得到主界面；大半径高斯 164 毫秒变 2.9，列字体 90 变 5.5；睡眠小程序 1 个进程 6.4 兆，默认运行时 7 个约 76 兆；新的二十款 14 款开得了 | 离 M13 验收差：真窗口里重量 Muck 的帧率和处理器（键鼠接在另一台电脑上，不能开真窗口）；0.1.1 要在带 0018 的提交上重编、重验，再请用户点头发布 |
| v5-114 | 2026-12-30 | M13 | 插队（丢数据）加定型 | **半路断掉不丢东西，着色器编译器不再慢、不再画错**：装 MSI 装到一半安装器没了、盘写满，下一次装卸先退干净，用户后来改的一律留着（补丁 0895）；几个程序同时存一份 ini 不再互相盖掉（0896）；复制到盘满不留半截（0897）；着色器循环展开改成线性、铺不平的 if 照编、五处旧毛病改对（0910 到 0919）。0.1.1 头一回在主分支上整编，红在构建脚本一行写错的路径，改对，编以前先查 | 随机断 30 回里 23 回停在半新半旧，变成各种断法四百多回 0 回；展开十轮 2735 毫秒变 1；安装包 92 / 92 | 离 M13 验收差：真窗口里重量 Muck（键鼠还在另一台电脑上）；0.1.1 在这一笔上重编、从头验，再请用户点头发布 |
| v5-116 | 2026-12-30 | M13 | 定型 | **拿真软件重开，照出来的几样**：没开视觉样式的 WinForms 程序一放按钮就崩（窗口类的编号照真 Windows 从 C001 起）；SWT 写的软件工具栏一片黑（0961）；另存框打字插在旧名字前面（0962）；VNote 的网页预览来回切二十次不再空，复审又堵上三处会让显卡从此不理这个程序的（DXMT 0019、0021）。**调试别的程序走通了**：真的 gdb、小熊猫 C++ 下断点、单步、看变量都对（0970 到 0975）；WinUI 3 要的等待完成包三个接口、往别的进程里建线程。**.NET Framework 程序开得快**：Mono 的十八个系统库事先编成机器码（B278）。**系统库在每个进程里都装在同一处**：以前几百个里有一个例外，浏览器改子进程、调试器中断别的程序会因此写错地方（B136 第 7 条）。目标清单补了分，立了第二把尺子和里程碑 M14 | 整卷 1195 行，低的 7 行都是忙时会晃的老题；单测 3566、3345、App 476 全过。.NET Framework（秒，现编→事先编好，负载约 7）：控制台 0.49～0.57→0.35～0.42，窗体 1.96～2.41→1.27～1.53，空 WPF 7.62～10.31→4.23～4.66，答案一字不差，附件多 24 MB。系统库装在哪：3000 个进程里 5 个和别的不一样，改完 6000 个里 0 个。0.1.1 在 v5-115 上编的那份从头验过：安装包 92 / 92、.NET 32 / 32、二十五款 22 / 25 | 离 M13 验收差：0.1.1 在这一笔上重编、从头验，再请用户点头发布；带事先编好的库的 Mono 附件也要点头 |
| v5-117 | 2026-12-30 | M13 | 定型 | **WinUI 3 从一开就没走到页面内容全部建完**（[报告](research/winui3.md)，B276）。一路上照真 Windows 把一整类空壳写真了，对所有程序都有用：进程间端口（ALPC）、WinRT 错误信息、系统的「盒子」、网址和界面设置、替补字体的规则、照粗细挑字体、一段一段设字体轴的值；**语言文件（.mui）和「程序说自己要什么语言」**，以前微软式多语言程序的字串、菜单、对话框一样也取不到（补丁 0976 到 0984）。C# 写的 WinRT 程序不再一层层套到栈用完。看程序停在哪的小工具收进 tools/why | 新题 78 行进题单，两种位数，57 行和真 Windows 一字不差；整卷 1272 行没有退的。FindResource 一次照旧 0.05 微秒（头一版慢到 1.0，加了一条快路） | WinUI 3 画面还是白的：差两条线程隔着句柄交画面那一段，要先问真 Windows；0.1.1 在 v5-116 那一笔上重编，正从头验 |
| v5-118 | 2026-12-31 | M13 | 定型 | **WinUI 3 的画面那一段写真了**（[报告](research/winui3.md)，B276）：同一个合成句柄两头都能开；显卡「前面都画完了叫我」真的会响，响了马上读得到（DXMT 0023）；**着色器拼接器从零写**（补丁 0987），WinUI 3 的每种画刷、Direct2D 的自定义效果都靠它；一张纹理的某一层当画布，Direct2D 的五种叠法（以前只记着不用，0986）；可视块怎么画的开关（0985）；线程池和定时器两个系统类（0988）；句柄叫什么名字、显卡是哪一代、窗口被挡住告诉我。标了继承的注册表键，子进程里用得了了。拿图当遮罩填色、录下来的命令里有清屏的，以前什么都不画（0986）。**放掉 D3D11 设备偶尔永远卡住、程序退不掉**是 DXMT 一直就有的，抓到根修了（0023）。App：自己取消安装的不再被说成「没有正常结束」。真 Windows 上也能一步步走的小工具收进 tools/why | 十五道新题两种位数进题单，十一道一字不差，差的是五行颜色取整差一级、问名字里有意不同的一行、机器自己的显卡号。画的路径连跑八遍一行不差 | WinUI 3 差输入那一半和读文件的系统类（v5-119），主线上的示例程序还开不到画面；0.1.1 差真窗口装 App 走一遍，再请用户点头 |
| v5-119 | 2026-12-31 | M13 | 定型 | **读写文件的系统类 StorageFile 一整类写真**（补丁 0991，[报告](research/storage.md)）；**着色器编译器**会编成库、会问库里有什么，平常的写法补上一大类（0992，[报告](research/hlsl.md)）；**Direct2D 让程序自己画**、图层的两个选项（0993），显卡「只有这一块能画」（DXMT 0024）——WinUI 3 示例程序主页的字、图标、卡片全出来，和真机同一屏对得上；后台回到界面线程用的上下文回调写真（0990）；系统夹子和「本地磁盘」（0994）；32 位程序问显卡失败时的号（0995）。会丢用户文件的七处合进主线以前改掉 | 新登题单六十行，两种位数；断在半路、名字怪的都不丢文件，真 Windows 自己反而会丢 | WinUI 3 差输入那一半（点得动、标题栏），主线上的示例程序还开不到画面；`system32` 能写排下一版头一件（B289）；0.1.1 差真窗口装 App 走一遍，再请用户点头 |
| v5-120 | 2026-12-31 | M13 | 定型 | **`C:\Windows\System32`、`SysWOW64` 能写了**（[ADR 0406](adr/0406-system32-is-a-layer.md)，补丁 0996，B289）：老安装程序往里放控件、运行库装得完，168 个运行库许程序用自己的盖上去，运行时自己的文件一个不动。**WinUI 3 点得动了**（[报告](research/winui3.md)，B276、B285）：鼠标当指针给（0997）、输入口（0997、0998）、手势库从头写（0999）、`TF_Notify`（1000）、主题的动画（1001），图层放回去不再多裁一次（1002） | 新登题单八十七行；手势库六段 727 行一行不差，输入口三十段多半满分；开空程序 136 对 139 毫秒、装三十个系统库 115 对 116，没有变慢 | 垫着替身的示例程序点、滚、翻页、返回都对，主线上还停在 `CoreUICreate`；0.1.1 差真窗口装 App 走一遍，再请用户点头 |
| v5-121 | 2026-12-31 | M13 | 定型 | **WinUI 3 示例程序在主线上自己开得到画面、点得动**（[报告](research/winui3.md)，B276）：`CoreUICreate`（1003）、两个输入的系统类（1004）照真答案写；**没有自己底图的窗口**一整类（分层还没说怎么透明的、`WS_EX_NOREDIRECTIONBITMAP`，顶层的和子窗口）看得见什么、谁挡谁、要不要重画、点不点得到，右上角三个窗口按钮出来了 | `barewin.cpp` 十一段、`coreui.c` 十三段，三台真 Windows 答案一样；图改大小（`surfsize.cpp`）、特效支不支持（`effcaps.c`）也照真答案写，拉窗口、最大化、弹框、打字不再退出；新登题单六十一行；整卷 1500 行 1096 秒，低的两条单跑都满 | 示例程序标题栏上的图标和搜索框看不见（点得着、打得进）、页面里的示例内容还没有；半透明的子窗口（B291）；0.1.1 验完了，等用户点头 |
| v5-122 | 2026-12-31 | M13 | 定型 | **WinUI 3 横平竖直的方块和字全出来了**（[报告](research/winui3.md)）：标题栏的图标、搜索框、亮暗按钮，弹出列表的底和阴影，以前都看不见。根是一个只属于微软软件显卡的接口我们答了有（DXMT 0025） | 自己写的 WinUI 3 小程序四段界面、二十四种画法和真机并排看不出差别；外人画的攒到收尾才叫（1006，`d2dcall` 166 到 181）、映射和抄传错东西照真机答、求逆矩阵逐位一样、WinRT 错误口子（1007）；新登题单十二行 | 示例页中间是空的（B292）、有数字输入框的页会退出（B293），都是缺系统类，下一版头两件；0.1.1 等发布 |
| v5-123 | 2026-12-31 | M13 | 定型 | **WinUI 3 的示例页有内容了，带数字输入框的页不退了**（[报告](research/winui3.md)）：缺的是三个系统类，都先问真机再写（补丁 1008）。数字格式一整类、语言类、显示器信息 | 示例程序「Basic input」十四页里十一页打得开、内容齐；`numfmt` 九段 1260 行差 10、`langs` 标签换名文字三段 941 行一字不差（全部 2657 行对 2179，差在语言名字的数据）、`dispinfo` 138 行差 1，两种位数；新登题单四十四行 | 剩三页带日历，缺 `Calendar` 一类（B294），下一版头一件；0.1.1 等发布 |
| v5-124 | 2026-12-31 | M13 | 定型 | **WinUI 3 带日历、时钟、日期的三页打得开了，「Basic input」十四页全通**（[报告](research/winui3.md)）：日历和写日期两个系统类写真（补丁 1009），顺带改对系统库里几种历法的月名、年号、日期格式 | `cal` 二十二段 5060 行差 122（103 行是语言数据版本差），`dtf` 十段 2699 行差 461（几乎都是语言数据），`calnames` 442 行差 166（同上）；两种位数；三台真机一致；新登题单七十行；另外十栏的栏目页都开得到 | 二百八十个示例页还没逐个点；语言数据的版本差（B295）；0.1.1 等发布 |
| v5-125 | 2026-12-31 | M13、M14 | 定型 | **播放器放得出视频、按点放、时间会走**（[报告](research/player-video.md)）：自带呈现器的播放器以前一放就锁死，七个根（补丁 1013）；滑块控件存一张画好的图（1014）；先画好的子窗口不再被父窗口擦掉。**中文里简体独有的字不再画成方框**，WinUI 3 碰到某些字就停住的两个根（1010、1011，[报告](research/winui3.md)）；列得出打开着的资源管理器窗口（1012，ImageGlass 靠它开得到）；D3D11 压缩贴图和不压缩的互抄、命令表套命令表（DXMT 0026） | 第三批二十款没碰过的软件头一次十七款开得到主界面，修后十八款；MPC-BE 五种编码按点放、供不上 0；滑块 526 行一字不差、尺寸 840 格差 18；没字体的字 13143→3201；新登题单一百一十四行；整卷 1762 行 1226 秒 | WinUI 3 示例二百八十一页里二十九页退出、九页没动；第三批还有七款没做平常的事；0.1.1 等发布 |
| v5-126 | 2026-12-31 | M13 | 定型 | **WinUI 3 示例以前退出的二十九页只剩一页退**（[报告](research/winui3.md)）：WinRT 的流一整类（补丁 1015）；合成画布第二到四代接口和没文档的「给句柄」，给窗口开的翻页画布共用同一份规矩（DXMT 0027）；动画页只显示第一帧、四页访问越界、几千个点的折线图要几十秒三样的根（1016、1017）；六种取样、DrawImage、特效设属性、图像画刷（1017）；点在哪个字上、两端对齐、制表符（1018）；Direct2D 的着色器编过就留着，常用的八份事先编好 | 头一个 Direct2D 设备 100→7 毫秒，再建一个 67→0.1；特效设属性 853 行、命令表 203 行一字不差；新登题单一百四十行；整卷 1902 行 1286 秒，拦住一个真退步：合成器自己开画布用的写法正好不合新规矩，合成画面整个不出来，改好后那一路重跑全满 | Stars 一页缺倾斜计；图片解码、声音图没有；九页没动的没看；第三批还有七款没做平常的事；0.1.1 等发布 |
| v5-127 | 2027-01-01 | M13、M14 | 定型 | **命令行整类照真 Windows**（[报告](research/cmdline.md)）：ConEmu、WindTerm、Tabby、Lapce 里有提示符、能打命令；cmd 怎么显示、写错怎么停、`dir`（补丁 1023）；控制台里能左右移动、中间插字、Esc 清行、F7 翻历史；占两格的字读回来只给一次、换颜色不多字；整个程序暂停继续；图像、传感器、异步来源登记三类系统类（1019～1022、DXMT 0028），以前退出的二十九页一页都不退；存盘框打错名字会说话（1024）；文件的缩略图和图标（1025） | 命令行七份题两种位数，打字 1203 行一字不差，`dir` 812 行差 8；新登题单一百八十六行；整卷 2088 行 1432 秒，低的只有两条老的会晃的 | 第三批十七款做成一件平常的事，只剩 ScreenToGif 缺手势识别库；别名、doskey 没写；声音图没有；0.1.1 等发布 |
| v5-130 | 2027-01-01 | M14 | 定型 | **第五批没碰过的二十款**（[目标清单](research/targets.md)）：照现在的包头一次 16/20，带上新版 OpenGL 18/20，修后二十款全开得到、十六款做成一件平常的事。根按类修：**新版 OpenGL 以前没随包发**（多 5.6 MB；顺手修好主线拼不出包，检查里加上）；程序自己翻的系统字体文件（[报告](research/font-files.md)）；**透明窗口**（[报告](research/glass-windows.md)，DXMT 0031、补丁 1032）；窗口形状和最大最小尺寸；**WinHTTP 整类和日期**（[报告](research/winhttp.md)，1033、1034），1,393 行一行不差；窗口的任务栏身份（1035，313 行一行不差），全局原子表整个桌面一份。新登题单一百二十二行。离 M14 验收还差：0.1.1 公开发布（等用户点头）；最近三批头一次合起来 49/60，要到九成 |
| v5-131 | 2027-01-01 | M14 | 定型 | **第六批没碰过的二十款**（[目标清单](research/targets.md)）：头一次 18/20，修后二十款全开得到、十八款做成一件平常的事。七类根先问整类真机再写（[报告](research/sixth-batch-roots.md)）：设备当文件用（1036，calibre 和 Python 做的图形程序）；播放控制两代接口，Mac 的播放键和「正在播放」（1037）；GDI+ 借来的画面要还、渐变画刷（1038）；**系统图标的编号和次序、一百零七种文件类型、系统自带文件的位置**（1039、1041），资源里同一张图只存一份，shell32 从 10.7 MB 到 4.9 MB；编辑框变宽后归位（1040）；**按 LOGFONT 挑字体**（1042）。登记的消息、格式、类的号整个桌面一份（ADR 0217）。新登题单 132 行。离 M14 验收还差：0.1.1 公开发布（等用户点头）；最近三批头一次合起来 50/60，离九成差四款。 |
| v5-132 | 2027-01-01 | M14 | 定型 | **第七批没碰过的二十款**（[目标清单](research/targets.md)）：头一次 16/20，修后十九款开得到、十八款各做成一件平常的事（PCSX2 没有 BIOS，只到主界面），剩 Playnite。六类根（[报告](research/seventh-batch-roots.md)）：一条指令写到没碰过的页（1043，UZDoom）；网页控件的本地页哪个盘都认（OrcaSlicer 走完向导、切好片）；Synfig 头一次打开 77.7 秒变 33.7，文件位置记在底座这边（[ADR 0408](adr/0408-file-position-in-the-host.md)），挪一次 443 纳秒变 99；步长为零的字不再被切；**性能计数器整类**（1044、1045，二十个对象三百九十七个计数器）；**WMI 四十三个类的属性补齐、盘和分区的关联**（1046，btop）。新登题单 27 行。离 M14 验收还差：0.1.1 公开发布（等用户点头）；最近三批头一次合起来 50/60，离九成差四款，要第八批。 |
| v5-133 | 2027-01-01 | M14 | 定型 | **第八批没碰过的二十款**（[目标清单](research/targets.md)）：头一次 18/20，修后十九款开得到、十七款各做成一件平常的事，剩 LibreHardwareMonitor。六类根（[报告](research/eighth-batch-roots.md)）：**控制台「终端字节」的输入方式整类**（九十多个键配十一种修饰，yazi 的方向键）；标题栏缩放（1048，mGBA）；把画布交给控件画（1050，Cemu）；类型图标（1049）；控制台的字不再被切掉尾巴；**把盘当设备打开整类**（1047，[ADR 0409](adr/0409-the-disk-as-a-device.md)）。新登题单 44 行。离 M14 验收还差：0.1.1 公开发布（等用户点头）；最近三批头一次合起来 52/60，离九成差两款，要第九批。 |
| v5-134 | 2027-01-01 | M14 | 定型 | **第九批没碰过的二十款**（[目标清单](research/targets.md)）：照用户双击的路头一次 20/20 开得到主界面，最近三批 54/60；**按验收那把尺子（头一次就做得完一件平常的事、没有明显做错）是 15/20，没到九成**。修后十七款各做成一件平常的事。四类根（[报告](research/ninth-batch-roots.md)）：**取消息时程序的 MSG 办完一圈才写**（TigerVNC 以前收不到鼠标，根在它用的工具包 FLTK）和附的话（1052），206 行一行不差；没有声音设备时照真机答失败（1051，OpenTTD）；往回读正在画的窗口；标准句柄的权。新登题单 18 行。0.1.1 候选包整卷 2,530 行核过，没有新的真毛病，只读发布验收也过了。离 M14 验收还差：按验收那把尺子三批合起来九成（第十批起重新数）；0.1.1 公开发布（等用户点头） |
| v5-135 | 2027-01-01 | M14 | 定型 | **第十批没碰过的二十款**（[目标清单](research/targets.md)）：头一次 18/20 开得到、**16/20 做得完一件平常的事**；和第九批合起来 31/40，离九成差五款。修后十九款开得到、十八款做成。八类根（[报告](research/tenth-batch-roots.md)）：双击、快捷方式、批处理、cmd、start 开程序的命令行照真机（Ditto）；新环境补 158 个常在的登记键、243 个值；登记表字体按名字排（Simutrans 有字了）；热键给谁谁到得了前台；建窗口时怎么显示（WinUI 3 把绑定写在窗口上的软件以前字全空）；窗口设置二十来个函数从「只答成功」改成真做，云母底设得上；钩子归装它的线程；`shell32` 的 91 个标签；GDI+ 的汉字统一一款。补丁 1053～1059，新登题单 87 行。离 M14 验收还差：第十一批起三批合起来九成；0.1.1 公开发布（等用户点头）。下一版头一件：网页控件画进合成画面的开法（B329） |
| v5-136 | 2027-01-01 | M14 | 定型 | **第十一批没碰过的二十款**（[目标清单](research/targets.md)）：头一次 20/20 开得到、**19/20 做得完一件平常的事**，到现在最好的一批。离验收：第九、十、十一批合起来 50/60，还差四款到九成；第十二批头一次要 19/20 以上。第十批修后二十款全做成。三类根：WinUI 3 软件里的网页控件（合成开法，以前全空白，[报告](research/webmore.md)）；没打包的程序问包身份照真机答「没有」，以前给一个空壳，第二次开就崩（补丁 1060）；WebP、HEIC、AVIF、JPEG XL 图片能读，交给 Mac 自己的图片库，成品一个字节不多（1061，[报告](research/wic.md)）。整卷 2639 行，低的 12 行里「盯文件夹」那几份是 Mac 的文件事件当时晚 0.3～0.95 秒（直接量的），其余单跑满分，只有 chromium/ph.c 在调试版里照旧差一行。没做：实体盖着的弹层（B329）、图片解码剩下的（B334）、VP9 一类解码（B335）。下一件：集成登录的安全包（NTLM、Negotiate）自己写，GitHub Desktop 那个框就是它。 |
| v5-137 | 2027-01-02 | M14 | 定型 | **第十二批没碰过的二十款**（[目标清单](research/targets.md)）：头一次 16/20 开得到、**13/20 做得完一件平常的事**。离验收：第十、十一、十二批合起来 48/60，要 54，还差六款，没过；要第十三、十四两批都好才够。修后十八款做成，第十、十一批都是二十款全做成。这一版的根：①集成登录整类自己写（NTLM、Negotiate，照公开规格，两种位数各 736 行一行不差，不再要 Samba 的程序，[报告](research/logon.md)，补丁 1062），GitHub Desktop 好了；②回声和 ping（103 行一行不差，1063）；③别的程序的窗口嵌在自己窗口里（mRemoteNG 里的 PuTTY，[报告](research/farchild.md)，两个真的进程 161 行差 1 行），键盘、放大都跟着；④**点别的程序的窗口偶尔到不了前面**：两个进程的钟差一格，被当成晚到，所有软件都中；⑤粗体中文少字：挑替身字体也看字够不够；⑥GDI+ 现做的粗体多拉宽两成（1066）；⑦控制台里 `程序 > nul` 的字照样印到窗口上，所有批处理都中；脱离开的程序不带三个标准文件（1065）；⑧同一段代码映射两份、刷新指令缓存以后还跑旧的；⑨.NET：认系统认得的地区名、属性表左栏全黑（[patches/mono](../patches/mono/README.md)，要随新附件发布）；⑩终端默认开 PowerShell 一闪就没。[上苹果商店怎么走](research/app-store.md)研究完：能上，先要改四件。改嵌入窗口以前整卷 2679 行低 10 行，都是忙时会晃的；改完以后用到前台、焦点、父窗口的 250 行全好、窗口老题 410 行只有盯文件夹的那几行低，整卷再跑的数记在下一行。新登题单 58 行 |
| v5-138 | 2027-01-02 | M14 | 定型 | **朗读整类**（[报告](research/speech.md)，补丁 1067、1068）：新式的 `SpeechSynthesizer` 两种位数 70 行、老的 SAPI 的说给谁听、脚本、设备 133 行，对真 Windows 一行不差；嗓子用 Mac 公开的朗读，成品不带一把嗓子。第十二批的 PDF4QT 开得了、打开了一份 PDF，**第十二批修后 19/20**，只剩 Wings 3D（B341）。Electron 网页里的朗读看得到 50 把嗓子、念得了中文、暂停和取消都对。离验收没变：第十、十一、十二批头一次合起来 48/60，要 54，**没过**；要第十三、十四两批都好才够。测试添了一块不出声的假声卡。新登题单 28 行。上一版的整卷第二遍：2697 行，低 14 行都是忙时会晃的，单跑核实过四份，1835 秒。这一版整卷的数记在下一行。流程改了一处：单测、编库、写记录同时走，整卷只等代码定下来跑一遍。 |
| v5-139 | 2027-01-02 | M14 | 定型 | **第十三批没碰过的二十款，头一次 19 款开得到、19 款做得完一件平常的事；修后 20/20**（名单和各做了什么在[目标清单](research/targets.md)）。没过的 Praat 一开就拿 `sscanf "%td"` 自查：把 `scanf`、`printf` 整类照真 Windows 重写（[报告](research/scanf-printf.md)，补丁 1071），新老两代运行库、两种位数 4676 行一行不差，读三个整数从 228 纳秒到 110。它的菜单条是空的：插菜单项时说的那一项不在，真机加在最后，我们没加，改了。拼写检查接上 Mac 自己的词典（[报告](research/spelling.md)，补丁 1069），虚拟桌面照真机答（1070）。离验收：第十一、十二、十三批头一次合起来 **51/60，要 54，没过**；要第十四、十五两批合起来至少 35/40。v5-138 那一版的整卷：2725 行低 11、高出底 110、1896 秒，低的都是盯文件夹和会晃的，当时量到 Mac 自己的文件事件晚 0.3～0.7 秒。流程改了一处：给台子发命令以前先看它开没开，没开只说一句。 |
| v5-140 | 2027-01-02 | M14 | 定型 | **第十四批没碰过的二十款，头一次 19 款开得到、16 款做得完一件平常的事；修后 20/20**（Kinovea 打开一段片子、走几帧、画一条线都成；名单和各做了什么在[目标清单](research/targets.md)）。四类根都整类修：①工作区、任务栏、停靠条照真机，最大化让开 Mac 的菜单栏和程序坞（[报告](research/taskbar.md)，补丁 1072）；②系统的转采样率自己写，压缩声音的驱动、老放音接口两种位数一字不差（[报告](research/media-parts.md)，1073 到 1075），C# 最常用的 NAudio 三种放法都通；③网页控件里写着 `file:///C:/…` 全地址的图、样式、脚本能显示，只给页面自己那套和程序自己的安装夹（ADR 0403），Eclipse 家族的欢迎页都看得了；④.NET 传参数整类（[报告](research/pinvoke.md)，patches/mono/0004，随下一份附件）：真机两版、两种位数十四段 548 行，除登记着的 38 行都一样；调用快慢没变。照出大缺口：系统自己拆媒体文件那一半（DirectShow、Media Foundation）整个没有，下一版自己写（B348）。离验收：第十二、十三、十四批头一次合起来 **48/60，要 54，没过**；第十五批要 19/20。v5-139 那一版的整卷：2773 行低 10、高出底 109、1935 秒，低的九行是盯文件夹的（Mac 的 fseventsd 占满一个核，连最简单的小程序都晚 0.1～1 秒才收到），一行是 `sayodd` 的底记高了。流程改了一处：靠 GitHub 编的 Mono，推以前先在本机查语法。 |
| v5-129 | 2027-01-01 | M14 | 定型 | **自己写的 DirectX 12 进了底座的成品**（[ADR 0407](adr/0407-own-d3d12-in-the-base.md)，DXMT 0030、补丁 1028）：探针 2396 行一字不差，成品搭法连跑八遍稳；共享贴图、围栏、合成画布八段 209 行差 2 行。第四批最后一款 Neovide 因此开得了，二十款全做成一件平常的事；Godot 4.8 三维场景第一次就画对，约 119 帧。**着色器 5.1 版的资源数组**（1029，512 行一字不差），wgpu 一家都靠它。插队修了**加密下载停 30 秒**（[报告](research/tls-records.md)，1030）：八次断四次改成十六次不断，Rust 写的网络软件都会碰到；顺带系统钥匙一生成就存。新登题单三十七行。离 M14 验收还差：0.1.1 公开发布（等用户点头），发布后再测三批没碰过的 |
| v5-128 | 2027-01-01 | M14 | 定型 | **第四批没碰过的二十款**（[目标清单](research/targets.md)）：头一次 16/20 开得到主界面，照出来的根都不在哪一款软件上，按类修完 19/20，十九款每款做成一件平常的事。修的六类：系统共享页十几格空着（System Informer 自己崩）；进程表照真机填满，两种位数的头、线程、线程后面那段扩展；盯文件夹的长记录；分层窗口不带图只换透明度；上级用 `SetDllDirectory` 说过的文件夹子进程接着用（1026）；**六百多个系统库自报的文件版本照真机**（1027、DXMT 0029）。[手势识别库](research/gestures.md)自己写（ScreenToGif 开得了画板），进程来历、盘符表、驱动表 | 新登题单一百三十来行，代表系统库的四十一个两种位数一行不差；单测 1419＋1770 过；整卷 2166 行只低一条老的会晃的（chromium/ph.c）。验收还差：0.1.1 公开发布要用户点头（已问），发布后再测三批。下一步 v5-129：**D3D12 进成品**（B306），第一条命令 `git -C ~/.keainie/build/acc/fx/wu/tree apply --check ~/.keainie/build/acc/keep/d12/chain-maker.diff` |
| v5-115 | 2026-12-30 | M13 | 定型加插队（变慢） | **真窗口量 0.1.1，照出流输出每笔等显卡空闲**：换件对分，十分钟认出是 `d3d11.dll`；算得出落点的改成顶点着色器直接写（DXMT 0022）。合进四路：系统主题（0950 到 0960）；缺运行库弹框、看不见的控制台、缩小图片（0930 到 0933）；Direct3D 11 共享贴图（ADR 0404，DXMT 0019、0020）；错误号和挂起线程（ADR 0405，0900 到 0902） | Muck 主菜单 98 帧变 144，默认运行时 138；流输出两道题 172 行、91 行全对；线程挂起拿错寄存器 144 回里 51 回变 288 回 0 回 | 离 M13 验收差：0.1.1 在这一笔上重编、从头验（整卷、二十五款、换版来回、只读发布验收），再请用户点头发布 |
| v5-109 | 2026-12-27 | M13 | 定型 | **新 OpenGL 变快，老 Direct3D 换到它上面**：每画一笔只抄用得到的描述符，画 30 万次 979 毫秒变 209（苹果 417）；驱动里三千个没有定义的弱符号换成占位，初始化 203 毫秒变 20（patches/mesa 0002 到 0004）；老 Direct3D 9 画 20 万笔 119 毫秒、苹果 294，自带的画面测试错 178 条对 264 条（ADR 0329）；像素格式从 16 种加到 120 种，两条路两种位数全过。**Direct2D**：图形运算 55 处没做的接上，13483 题对 13392（补丁 0105 到 0119）；虚线以前全画成实线，渐变不理平铺和颜色空间，开始、结束、Flush 配不上，都照真 Windows 改了（0130 到 0133），题一条命令全跑（d2d.sh）。**动画库**从没做到 2536 行对 2535（0120 到 0129）。DXMT 0010、0011：表面取还 DC、IDXGIDevice4。图片编解码（WIC）从 178 行到 317（0150 到 0159），常用的转换快两到十倍；Direct2D 剩下的方法头一版（0160 到 0175）。paint.net 主窗口开出来了，停在特效里套特效那个接口，真答案已问到。照出一件大的：Direct2D 画的图形边缘全是锯齿，规则问清了（每个点 8×8 格），已派出去。教训 87 到 89。离 M13 还差：用户本人登录 Steam，登录后量帧率 |
| v5-108 | 2026-12-27 | M13 | 定型 | **双击命令行程序有窗口了**：没有终端时，cmd.exe 这类有自己的控制台窗口（ADR 0330），真 Windows 49 行两种位数都对，冷启动没变。**装完要重启的安装包走得完**：重启以后换文件、RunOnce、外壳启动都接上（ADR 0321、补丁 0080），M10 从 48 项到 92 项全过。**Direct2D 特效从没有到两轮**（补丁 0082～0104）：66 种都登记，自定义特效 339 行一字不差，画图 228 组对 218 组。新 OpenGL 在真显卡上两种位数 40 项全过，没指定核心版的都给最高的兼容版，ImHex、WezTerm 不用旁边放 dll；不等屏幕换一千次画面 8.3 秒变 0.09 秒。DXMT 0009：着色器两头对不上时只少画一笔，不再整个程序没掉。教训 84 到 86。paint.net 走到主窗口，停在图形运算和动画库两样通用的缺口，已派出去。离 M13 还差：用户本人登录 Steam，登录后量帧率 |
| v5-105 | 2026-12-26 | M13 | 定型 | **Steam 接上 main，窗口程序开起来像双击的**：服务管理器按需开、平常的程序走光就收；几条线程一起找它不再一半答错；从官方安装程序装起，自己更新，开到登录页，点得动，再开、关都行。双击开的窗口程序不再拿到标准输出，子进程的三个也照真 Windows 给（问了三回，185 行），mpv 双击出得来界面。顺带照出一类：开子进程时只给几条环境变量的（Node、Python、更新程序、服务），用户名成了 crossover、用户文件夹一个都答不出，补上了。mpv 的字幕、屏幕字一个也没有，查出是照完整名（「Arial Bold」）找不到字体、问字体在哪个文件答不出，两样都补了（164 行真答案对 145，差的多是 Mac 没有的 Segoe UI），HandBrake 烧字幕、Aegisub 走的也是这条路。刚装好的运行时，头一个用显卡的软件白等 10 秒，是 Rosetta 在翻译显卡库，改成装好时后台先翻。从 Keainie.app 里走才照出来的一件最要紧：**画在子窗口上的 DirectX 画面，真窗口里从来没做**，登录页一直转圈；每个这样的子窗口现在有自己的一块，照真 Windows 裁（210 行）。盯文件夹：改名的两头 Mac 隔久了才说全的，不再只说一半（是真毛病，以前记成测试碰运气）。列系统字体 121 毫秒变 48（补丁 0058、0059） | Steam 11 / 11 连两遍，装好的再反复开关 19 回都出得来；头一回载入显卡库 9.5 秒变 0.05；VS Code 12、VLC 27、火狐 33、.NET 32、安装包 48、App 里 33 和 36 都全过；单元测试 1803 条 | **用 Mono 的 Unity 游戏开得了**：以前开门几秒就没了，它编出来的代码直接从 gs 读线程本地存储，那一片底座没铺；现在格子就放在 gs 里（ADR 0323，gstls.c 24 行全对），Muck、Helltaker 开到主菜单，画面、点按钮、退出都对。离 M13 验收差：登录表单在真窗口里出来了（16 秒），用户登录一回；两款免费小游戏已经开得起来，帧率等能开真窗口时和默认运行时比 |
| v5-100 | 2026-12-25 | **M10 做完** | 定型 | **安装包装得上、开得了、卸得掉**：NSIS、MSI、Inno、自解压，静默和点着装都有（补丁 0018、0019，两个令牌和提权，线程句柄交给别的进程，登记项里的环境变量）；32 位的 D3D、OpenGL 小游戏玩得了；同一批：异形窗口、窗口事件钩子、焦点交回、调色板、彩色表情和系统图标字体、AAC 解码器收尾、线程现场、系统消息的 wParam。进 main 以前分块请人只读审、再反着核对：头一轮 28 处全是真的，修了 25 处（几条线程同时建、删画图对象会崩，是 main 上早就有的）；第二轮又分四块审后来合的（安装包、线程、图形、挪窗口和补焦点），43 处也全是真的：安装包取消时删掉用户原来的文件、要内存时死循环卡住整个程序、切无边框全屏时整幅画面错位，都是这一批新带来的，六十三组测试和两万行小题一处都没抓到；第三轮只审这些修法本身，又挑出 23 处，还是全真，18 处是修法新带来的：线程正要跑排着的调用时被暂停寄存器串位、断点悄悄丢、同一版重装把用户改过的文件写回去、自绘窗口的内容被系统边框盖掉。要紧的 20 处都修了；第四轮再审这些修法，5 处全真，没有会崩的，三处当场修（画边框慢了一倍、装到另一个卷时用户正开着的同名文件会丢、提了权的程序换一种叫法开不了子程序），一处不修（只有上一版装的软件碰得到），一处是 Mac 自己丢断点；第五轮审第四轮的修法，头一回一处没挑出来，另审最后合的「窗口过程分 A 版 W 版」，三处全真、都是它自己带进来的，整条退回，改好下一组进 | 安装包 48 / 48（156 秒），三个大软件 VS Code 12 / 12、VLC 27 / 27、火狐 33 / 33；整卷 64 位 3910 / 3948（少的 3 行有意：底座扮没提权的管理员，出题的真 Windows 是提了权的），32 位 2452 → 2496 / 2542；窗口题 4430 → 4450 / 5025；小题 122 → 218 份、22617 行；两种架构测试各 63 组；冷启动 44.2 对 44.6 毫秒；取下一条消息 236 → 112 纳秒，显示窗口慢 7%、换前台慢 4% | M10 过了。没进这一组的：跨进程换前台时打的字进错程序（真开两个窗口才看得见，修好了，审查中）；Steam 在底座上装好、更新、开到登录页（没登录，界面走 D3D11 往别的进程的窗口交画面还没通）；硬链接名那一批（会丢数据，还在核对）。学到的：套在问答案工具外面的脚本悄悄丢了 32 位的开关，几路问回来的其实可能是 64 位的答案，改成开头先打出问的是几位；同一条测试错第二回时，先看它错在哪一句再说原因：监看漏报那条头一回被说成「名额占满」，没量过，错的 |
| v5-99 | 2026-12-24 | M10 | 定型 | **32 位的 Windows 程序开得了了**（ADR 0319）：32 位代码交给 Rosetta 直接跑，换参数归借来的 wow64.dll，底座照旧只认一种调用；32 位那边看到的登记项、COM 类照真 Windows 分两边，HKEY_CLASSES_ROOT 是合并的视图；32 位的 dll 每个进程放在同一处、共用一份（装十二个 dll 的程序冷启动 102.9 变 80.1 毫秒）。二十二个开源的 32 位程序试了一遍，十九个能用。同一批：自己写的 AAC 解码器，火狐放得了带声音的 mp4。检查：整卷 64 位 3908 变 3913 / 3948，32 位头一回算进来 2452 / 2542，窗口题 4430 / 5025、VS Code 12 / 12、VLC 27 / 27、火狐 33 / 33，都没有退步；常用调用和冷启动（39.4 对 39.5 毫秒）与上一版持平。 **离 M10 验收还差**：安装包的验收脚本（NSIS 点着装和静默装已经和真 Windows 逐行一样，MSI、Inno、自解压在做），32 位的 D3D 收尾，全套合起来再验一遍。硬链接名那一批审查挑出四十来条，不合，改法定了：改名一步做完、做完再核对。 |
| v5-98 | 2026-12-24 | M10 | 定型 | **登记项（注册表）几个进程共用、留到下一次开程序**（ADR 0318）：以前每个进程各一份，退了就没，装好的软件下次开什么都不记得。现在改一处记一笔账，大家照同一次序照做；账长了自动压成一份只记改动的。两份只读审查挑出十二处真毛病（断电、半路被杀、盘满、两个进程抢着改），全改了、都有测试 | 考题 `regshare.c` 48 行和真 Windows 2025 一字不差；攒了 10 万个值，开一个小程序还是 37.6 毫秒（只有账没有压是 752）；读、开一把键没变慢，改一个值 0.5 变 5.6 微秒；整卷 3908 / 3948、窗口题 4430 / 5025、三个大软件都没退步；故意弄坏二十几处都抓到 | 离 M10 验收差：32 位程序合进来（探路成了，在搬），32 位那边看到的登记项和它的 COM 类登记，安装包停在许可页要用户点头，验收脚本 M10.sh；会丢数据的硬链接名那一批等换人核对 |
| v5-97 | 2026-12-24 | **M9 做完** | 定型 | 火狐同意条款以后的那一段（崩掉、卡死、忽然没了的三处根都在借来的 dll 上，补丁 0011～0015）；并行几路合到一起：管道里怎么等、谁叫醒谁重理了一遍，名字树几个进程都看得见，两条线程之间的消息，菜单，转过的字，别的进程的窗口收系统消息时参数跟着搬；审查的二十来条和核对又挑出的六条都修了；更轻：映像的文件头只读开头、几个进程共用一份摆好的映像、不再动不动把线程全叫醒 | 火狐 **32 / 32**、VS Code 12 / 12、VLC 27 / 27；整卷 3908 / 3948，窗口题 4430 / 5025，小题 4951 行；VS Code 7.8 变 **3.1 GB**、开门的处理器时间少 18%，冷启动 40.1 变 **36.1 毫秒** | M9 过了。M10（安装包、32 位）离验收差：登记项几个进程共用、存盘（每个进程各一份，装的人写了谁也读不到），32 位那份探路重写进来，再拿三种安装包试；会丢数据的硬链接名那一批在合 |
| v5-96 | 2026-12-24 | M9 | 定型 | 十几路合到一起：**同步管道、匿名管道、命名管道重写**（VS Code 的终端、存盘、退出靠它），火狐的键盘鼠标（借来的「问进程减灾」答成功却不写，照真 Windows 重做，补丁 0009），网卡和路由、系统登记项、处理器种类、令牌和安全描述、键盘布局的 dll、字体微调（TrueType 字节码）、路径、坐标换算、滚画面、自己画的菜单、换前台和摆窗口；四路审查挑出的修法（套接字发完再走、盯文件夹、一百多个进程同时开着） | VS Code **12 / 12**（打字、中文、存盘一个字节不差、点叉退出，新验收 `M9-code.sh`），火狐 **13 / 13**（到条款页为止，键盘鼠标灵了，Alt+F4 退得干净，新验收 `M9-firefox.sh`），VLC 27 / 27、真的在出声；十六个别的开源程序十三个能用、三个差一点；整卷 3228 变 **3717 / 3758**，窗口题 2802 / 3343 变 **3821 / 4376**，两种架构的测试各 61 组全过；最后一遍补跑小题时抓到一处退步（`WaitForInputIdle` 被新加的核对拒了），修好了，小题从此进整轮；常用的调用和上一版比在 3% 以内，冷启动 40 对 41 毫秒 | 离 M9 验收只差火狐点条款以后的几步（要用户点头）；还没进来的：两条线程之间发消息和摆窗口、转过的字、管道和网络 15 条、菜单 10 条，和会丢数据的硬链接名那几条 |
| v5-95 | 2026-12-24 | M9 | 定型 | **往别的进程的窗口上画**（画面只有窗口主人那一份，别的进程读过去、画好、交回来，走共享内存），连同 Chromium 的沙箱要的令牌、窗口站和桌面、共享内存、映像在每个进程里放在同一处；摆窗口重做一遍（两条线程的输入连在一起、后台激活不抢前台、欠着的边框背景）；总审挑出的修好了四十几条；空的 PeekMessage 270 变 112 纳秒（main 229） | VS Code 的界面用默认开关整个画出来了（沙箱、多进程都开着），打开文件夹和文件、中文都对；火狐自己的启动进程走通了，本地网页画得对；`M9-vlc.sh` 27 / 27；窗口题 2802 / 3343，整卷 3228 / 3286，没有退步（有两行问文件占了多少盘的，APFS 记账晚一步，main 上也晃） | 离 M9 验收差：VS Code 打字、存盘、点叉退出（脚本写好了，管道重写那一批合进来再过）；火狐要用户点头接受条款；B132 里还在修的几条 |
| v5-90 | 2026-12-23 | M7b | 定型 | **和左殇真打不卡了**（抄来的数组直接读常量缓冲、锁拆开、跟得上就当场编）；新招式头一回的停顿短一大半（着色器按用得到的最低语言版本编，两份一起编） | `ours.sh` 2237 / 2237（七种跑法各连跑 8 遍一样），保险 4 / 4，存盘 36 / 36；现在 57 到 59 帧，显卡每帧 15 到 17 毫秒，平常最长间隔 33 毫秒。离验收还差：显卡每帧再省 1 毫秒，重的场面也稳 60 帧 |
| v5-89 | 2026-12-23 | M7b | 定型 | **引擎一开门常碰的几样**：管线库、管线缓存、一次等几条围栏、根签名读回来、交换链几个问法 | `ours.sh` 2301 / 2301（七种跑法各连跑 8 遍一样），保险 4 / 4，存盘 36 / 36；坏字节各改 30 万回不越界；故意弄坏新加 25 处，抓到 24 处、1 处写了缘由；影之刃零照旧 58 帧 | 离验收差：重的场面还会掉一两帧；头一回进关卡的停顿 |
| v5-87 | 2026-12-23 | M7b | 定型 | **曲面细分**：外壳、域着色器，新老字节码；细分器照真 Windows 倒出来的切点推，全量核对 | `ours.sh` 2164 / 2164（七种跑法各连跑 8 遍一样），保险 4 / 4，存盘 33 / 33；故意弄坏新加 20 处，抓到 17 处，另外 3 处出不了题、写了缘由；1 万块面、580 万个三角形 7.1 毫秒；离验收还差：和敌人真打的帧率 |
| v5-86 | 2026-12-23 | M7b | 定型 | **16 个视口、裁剪框**：没设的什么也不画；顶点着色器自己说第几层、第几个视口，报上这一项能力 | `ours.sh` 1854 / 1854（七种跑法各连跑 8 遍一样），保险 4 / 4，存盘 33 / 33；故意弄坏新加 9 处都抓到；离验收还差：和敌人真打的帧率 |
| v5-85 | 2026-12-23 | M7b | 定型 | **间接画、间接算带别的参数**：根常量在显卡上拼，带地址、缓冲、几何着色器的摊开成平常的命令 | `ours.sh` 1791 / 1791（七种跑法各连跑 8 遍一样），保险 4 / 4，存盘 33 / 33；故意弄坏新加 12 处都抓到；离验收还差：和敌人真打的帧率 |
| v5-84 | 2026-12-23 | M7b | 定型 | **56 个 bgfx 示例逐个和 D3D11 比画面**：我们画错的只有一处，新建的贴图该是 0，补上了 | `ours.sh` 1762 / 1762（七种跑法各连跑 8 遍一样），保险 4 / 4，存盘 33 / 33；故意弄坏新加 8 处都抓到；一张贴图多花不到 10 微秒；离验收还差：和敌人真打的帧率、间接画带别的参数 |
| v5-83 | 2026-12-23 | M7b | 定型 | **H.264 解码器第二批**：坏码流卡 34 秒、吃光内存的两条堵上；宽高比、长度、排干以后、只有一场的，照真 Windows 改 | 真 Windows 484 / 484；故意弄坏 52 处都抓到；一致性测试流 171 条一样、33 条知道不会，没有变差；离验收还差：新建的贴图该是 0（56 个示例比画面挑出来的），和敌人真打的帧率 |
| v5-82 | 2026-12-23 | M7b | 定型 | **第二批 D3D12 程序：bgfx 的 56 个示例全能开了**（索引条带断开值，三个示例就差它）；进关卡一局核对 v5-80、v5-81 | `ours.sh` 1678 / 1678（七种跑法各连跑 8 遍一样），保险 4 / 4，存盘 33 / 33；故意弄坏新加 5 处都抓到；影之刃零混着做 59.2 帧、两条管线报错没了；离验收还差：56 个示例逐个和 D3D11 比画面；和敌人真打的帧率 |
| v5-81 | 2026-12-23 | M7b | 定型（探路 1 次成） | **主菜单的视频**：自己写的 H.264 解码器，随 App 发，不用另装 GStreamer | 真 Windows 377 / 377；一致性测试流 171 条一样、33 条知道不会；影之刃零主菜单动画背景出来了；离验收还差：和敌人真打的帧率、第二批 D3D12 程序（56 个 bgfx 示例） |
| v5-80 | 2026-12-23 | M7b | 定型 | **像素着色器出的类型和画布对不上**：位原样搬过去，管线照样建得成 | `ours.sh` 1586 / 1586；54949 个着色器重翻全部一样；离验收还差：主菜单的视频（探路已成，正在写成正式的）、和敌人真打的帧率 |
| v5-79 | 2026-12-22 | M7b | 定型 | **翻译器的先后**：循环里等别的组写的真等得到、消得掉的不当靠着、64 位的一次读完 | `ours.sh` 1531 / 1531；54949 个着色器重翻，9 个变了；离验收还差：主菜单的视频、和敌人真打的帧率 |
| v5-78 | 2026-12-22 | M7b | 定型 | **每次绘制的开销**：绑资源不再来回数引用 | `ours.sh` 1525 / 1525；1600 次绘制一帧 384 → 262 微秒，bgfx 离屏 927 → 972 帧；离验收还差：主菜单的视频、和敌人真打的帧率 |
| v5-75～77 | 2026-12-22 | M7b | 定型（三批一起收） | **老字节码（着色器模型 4、5）整套，Steam 覆盖层开着就能玩**；多重采样、命令包、条件画、资源数组按下标挑、带计数器的缓冲这些常见用法两批；控制流换写法，译文不再成倍地长（内存从 39 GB 到 7 GB）；坏字节码不许弄崩程序；一条线程自己在一张贴图上的先后，放大几十亿回量到 0 错；整套比对有了 Mac 原生版（`mac.sh`，编 25 秒、跑 10 秒） | `ours.sh` 1525 / 1525（七种跑法各连跑 8 遍一样），保险 4 / 4，存盘 33 / 33；故意弄坏的清单进仓库（`break.py`，172 处）；5.4 万个着色器重翻，变了的都编得过；**v5-74 少报一样能力，影之刃零关卡里竹子、树干、木板路全没画，补上了**；照用户的路子、覆盖层开着：关卡里 57 到 59 帧，显卡每帧 16.8 毫秒，内存最多 10 GB | 边跑边快速转视角、同时左键攻击、空格跳（用户要的量法，第 94 局）：30 秒平均 58.2 帧，每秒 53 到 60，没有超过 50 毫秒的停顿。离台阶 E 还差：和敌人真打起来的帧率；主菜单的视频；每次绘制的开销（bgfx 离屏 887 帧，DXMT 测试版 D3D12 957 帧），下一轮做 |
| v5-74 | 2026-12-22 | 主线、M7b | 定型 | **自己写的 D3D12 接进启动器**：图形后端多一个 `keainie-d3d12`，不改默认；两份 dxgi 并存；能力报多少一样样量过；构建脚本每次核对虚表。照用户的路子真开出来两个以前的漏洞：上屏的钩子套着进两回（崩）、字体登记被 Wine 清空（Steam 窗口出不来） | `ours.sh` 900 / 900（七种跑法各连跑 8 遍一样），保险 4 / 4，存盘 33 / 33；内存 6 到 7 GB（原来写的「第一关 57 到 59 帧」是错的，那一局没进关卡，见 v5-77）；字体连开三次 2 种 → 267 种 | 离台阶 E 还差：Steam 覆盖层要老字节码（v5-77，挡着用户平常的路子）；打起来的帧率；主菜单的视频 |
| v5-73 | 2026-12-22 | M7b | 定型 | **用户报的「过检查点还是会卡」：开游戏的脚本里留着一个老开关，把「编完才答」盖掉了**，画画的线程停下来等编译；去掉开关，库开头把开着的开关打进日志。四个草稿工具进仓库 | 过检查点最长停顿 1238 → 62 毫秒，画画线程等管线 11 次 → 0 次（各一局，编的同一批着色器）；平视走动 58 到 59 帧 | 离台阶 E 还差：打起来的帧率；自己写的 D3D12 还没接进启动器，用户自己开不了；主菜单的视频；主线轮欠着 |
| v5-72 | 2026-12-22 | M7b | 定型 | **用户报的「会掉帧」：每帧显卡 19.6 → 16.8 毫秒**。只读缓冲换地址空间、没隔屏障的计算重的先开工、堆的档次照实报、时间戳合用、清屏并进画里；一趟画里写了再读读了再写、时间戳采到 0 或上一回的、查询堆只建得出 30 个，都修了；四遍审查挑出的先造出来再修 | 第一关开场 49 到 50 → 57 到 59 帧/秒（上限 60）；`ours.sh` 890 / 890（七种跑法一样），连跑 56 遍一样，保险 4 / 4，存盘 33 / 33；故意弄坏 34 处抓到 31 处（一处靠多线程压测）；数据竞争 0 处；走动量了一局：58 到 60 帧，没有超过 67 毫秒的停顿（镜头朝下，偏好看）；提交前第四遍审查又改了三处；连跑时整机死机一次，卡在显卡驱动里，原因没查清 | 离台阶 E 还差：打起来的帧率；主菜单的视频（D3D11）；主线轮欠着 |
| v5-71 | 2026-12-22 | M7b | 定型 | **用户报的「过检查点还是会卡」：编好的着色器和翻译结果自己存盘**（系统的缓存满了不再收）；翻译器成组读写、半精度换算提速，修了堆里的整数纹理编不过；四路审查挖出「存一次失败就整局不存」等十来处，都先造出来再修 | 关卡里 60 毫秒以上的停顿 3641 → 138 毫秒，启动到稳定 60 帧约 90 → 35 到 40 秒，第二次开重编的 0 个；`ours.sh` 845 / 845、存盘 33 / 33、保险 4 / 4，五种跑法各连跑 8 遍一样；弄坏 14 处都抓到 | 离台阶 E 还差：开场角度画齐以后 49 到 50 帧，卡在显卡（每帧 19.6 毫秒，其中 1.6 花在单独开的清屏、时间戳小过程上）；转一圈看画面；视频 |
| v5-70 | 2026-12-21 | M7b | 定型 | 进关卡时自己退出修了（格式能怎么用照真 Windows 答）；近处全黑修了（并排的计算读间接参数）；**用户报的帧率上不去：两条队列在 CPU 上互相干等，改成按交的次序；编命令提速（没变的不重绑、空的不交、几条列表同时编）**；切全屏画面会冻住，做了独占全屏；VC 运行库先用原版；深度格式几处照真 Windows；两路审查挖出九处（三处位置互相顶掉、六处先后和多线程），都先量到再修 | `ours.sh` 841 / 841（五种跑法答案一样），连跑 40 遍一样，保险 4 / 4；第一关 38 → 57 到 59 帧/秒（最低画质，屏幕 60 赫兹）；11 局没退出；编命令那一批故意弄坏 15 份抓到 14 份（剩一份合法的程序走不到） | 离台阶 E 还差：每次开都重编着色器，过检查点会停（下一轮自己存盘）；转一圈看；关掉记录量帧率 |
| v5-69 | 2026-12-21 | M7b | 定型 | 用户报的地面发黑（深度拷进单精度的图）、人物身上的小黑点（读模板图的视图）都修好；计算能并排就并排；先做深度测试、保守深度、精确四则、NaN 的规矩补齐；放掉了的资源还被碰到（访问越界）、视图漏内存；当场换着色器的诊断 | `ours.sh` 329 / 329（三种计算排法答案一样），连跑 24 遍一样，保险 4 / 4；每帧显卡忙 72.1 → 51.4 毫秒；第一关约 18.5 帧/秒（开着记录） | 离台阶 E 还差：进关卡时 19 局有 4 局自己退出（退出码 5，查）；转一圈看；关掉记录量帧率、再提速 |
| v5-68 | 2026-12-21 | M7b | 定型 | 真当整数是 -1（翻译器给成 1，五分之一的着色器受影响），影之刃零第一关满屏的大三角形没了、画面对了；叠着放的缓冲按堆认地址；`SV_Position.w`；跑着的时候能按着色器藏画的诊断 | `ours.sh` 240 / 240，故意弄坏 8 处抓到 8 处；最高画质 2560×1440 约 15.7 帧/秒（开着记录，卡在 GPU） | 离台阶 E 还差：转一圈看有没有别的错；量清 GPU 的时间花在哪、提速；其余站得住的排查项在 BACKLOG B125 |
| v5-67 | 2026-12-21 | M7b | 定型 | 顶点号照真 Windows 不算起始顶点和基础顶点（普通、间接、几何着色器三条路）；可读写纹理第 9 张起放进参数缓冲；编着色器的 CI 脚本能换着用 | `ours.sh` 199 / 199，故意弄坏 5 处抓到 5 处；游戏存的着色器全部重翻重编，没有新的编不过 | 离台阶 E 还差：进关卡看大三角形还在不在（改完以后的那一局被系统弹窗挡住按键，见 v5-67） |
| v5-66 | 2026-12-21 | M7b | 定型 | 顶点缓冲视图落在边上（起点在缓冲末尾以后、视图装不下一个元素、没设）照真 Windows 读 0；没建成的管线报没做成时带上着色器名字 | `ours.sh` 188 / 188，故意弄坏 2 处抓到 2 处 | 离台阶 E 还差：进关卡看画面变没变（这一轮被主菜单的高亮挡住没进去）；光线查询和超过 8 张可读写纹理的管线 |
| v5-65 | 2026-12-21 | M7b | 定型加插队（伤机器） | 清可读写视图（Uint、Float，缓冲和纹理）照真 Windows；GPU 卡住的保险进库（太久没做完就报设备挂起、不再交，程序不退就停进程）；`DiscardResource` | `ours.sh` 182 / 182 连跑 8 遍，`hang.sh` 4 / 4；故意弄坏 13 处抓到 13 处，2 处没法测记着；影之刃零进了关卡、用户试了能走动，连跑 390 秒不卡，关卡里约 31 帧/秒、3 个核（开着记录量的） | 离台阶 E 还差：画面乱（九万多条设顶点缓冲没做成、光线查询的管线没建）；画面对了才算得了帧率的数 |
| v5-64 | 2026-12-21 | M7b | 定型加插队（伤机器） | 几何着色器用网格着色器做（16 种都能翻能编）；按层画到哪里照真 Windows（三维纹理、深度数组、层号过界）；进一局把 GPU 卡死两次，加交完记录、一条一交、卡住就停的看门狗，查到是间接算读了没清的计数缓冲 | `ours.sh` 162 / 162，连跑 8 遍；故意弄坏 9 处抓到 9 处，3 处没法测记着；带看门狗卡四回机器没死 | 离台阶 E 还差：`ClearUnorderedAccessViewUint` 是空桩（下一轮先做）、间接算个数的保险；进一局以后还有背景视频、光线查询 |
| v5-63 | 2026-12-21 | M7b | 定型 | 没做的命令带原因进调用记录；没给的资源用全 0 替身、没有渲染目标也能画、一条没做成只跳过这一条 | `ours.sh` 151 / 151（unset 四行和真 Windows 一字不差）；主菜单背景是视频、D3D11 建不出来；New Game 到加载画面，卡在几何着色器（480 个管线）；离 M7b 验收：几何着色器、主菜单视频 |
| v5-62 | 2026-12-20 | M7b | 探路（第 1 次成） | 管线放到后台建、交命令前才等；默认开 | 影之刃零 2 分钟过 Compiling Shaders、进了主菜单（背景黑，待查）；等管线合计 0.9 秒；147 / 147 四种开法都过、连跑 8 遍；离 M7b 验收：主菜单的背景、进一局 |
| v5-61 | 2026-12-20 | M7b | 验收加定型 | 进游戏开了 50 分钟：加载画面画得对、停得干净；量清系统着色器缓存有 4 GB 上限、游戏要编五万个；最近编过的 256 个留着；翻译器一处括号毛病（3 个着色器）；离线全量翻译和编译的工具进仓库 `tools/shader-corpus/` | 离台阶 D 差：过「Compiling Shaders」这一关（全新二十多分钟，最远到七成多）；下一轮探路「建管线不等苹果的编译」 |
| v5-32 | 2026-12-19 | M7b | 定型 | DXIL → Metal 着色语言翻译第一版（`base/d3d12/dxil`）；探针加画三角形，真 Windows 给了标准；`test_triangle` 进 check-base | 翻出来的着色器 Metal 直接画，盖到的像素数和 8 个点和真 Windows 一字不差；故意弄坏四处都抓到。我们的 d3d12 上 24 / 28，差画三角形那一路（根签名、管线状态、画） |
| v5-31 | 2026-12-19 | M7b | 定型 | 台阶 A：我们的 dll 带 Wine 内置记号、按序号导出（真 Windows 核对过）、记录可写文件；影之刃零经 Steam 装上我们的 d3d12 | 游戏建了设备、读了我们如实报的功能，列出要 12_0、绑定 2 档、着色器模型 6.6、64 位原子、波前运算。离进主菜单还差：着色器翻译、根签名和描述符、交换链、管线 |
| v5-30 | 2026-12-19 | M7b | 定型 | 第 ① 关：`base/d3d12`（自己的 dxgi.dll、d3d12.dll、Metal 那一半、命令串约定、桩生成器）；探针加上传回读；真 Windows 的答案存进仓库；`ours.sh` 进整轮；ADR 0314 | 我们自己的 D3D12 在底座上建设备、清屏、上传、回读，和真 Windows 逐行一样；故意弄坏抓得到。离影之刃零还差：三角形和 DXIL 翻译、根签名和描述符、管线、12_0 的功能、bgfx 回归 |
| v5-29 | 2026-12-19 | M7b | 探路 | 写最小的 D3D12 探测程序，在默认运行时的两种图形设置上跑；翻出 DXMT 试验性 D3D12 的旧账（ADR 0170、0182）；量 Metal 编码原生 ARM 对 Rosetta；修 main 上红着的 answers（次序）；手册记开发方法四条 | 现在没有一条路建得出虚幻 5 要的设备：图形 auto 建不出，vkd3d 只到 11_0、SM 6.0，DXMT 试验版自报 11_1、SM 6.0。Metal 编码原生快 1.5 倍。离影之刃零进主菜单差整个 D3D12：起步计划六关，下一轮开写第 ① 关 |
| v5-28 | 2026-12-19 | M7 | 定型 | 写 `M7.sh`：临时 C 盘开始菜单 5 个快捷方式，从外壳的开始菜单逐个开；重新下 Notepad++、Everything（核对 sha256）；用户定新原则（单体安装、不许再分发的自己重写、挑战已有的）和 M7b | **M7 验收过**：7-Zip（子菜单）、DOOM Retro、Everything、Notepad++、SumatraPDF 都开出窗口，连跑三遍；M1 命令行要控制台窗口，没算进去 |
| v5-27 | 2026-12-19 | M7 | 定型＋插队 | 自己写外壳（桌面、任务栏、开始菜单，只用文档的 Win32）；底座补 TrackPopupMenuEx 和多层弹出菜单、开着菜单时鼠标归菜单；真 Windows 新题 20 道；插队测影之刃零 | 外壳在底座上开出来，从开始菜单起了 SumatraPDF；弹出菜单 20 道里除了宽度、外壳窗口、工作区都和真 Windows 一样。影之刃零卡在 D3D12（SM6），VC 运行库版本那一处找到原因。还差 M7.sh、外壳窗口和工作区跨进程 |
| v5-26 | 2026-12-19 | M6 收尾 | 探路 | 查不限帧时交帧为什么慢：最小 D3D11 交帧程序、量 Metal 图层实际属性（临时代码）、量等待精度、写 `fair-run.sh`（提到最前、确认没被挡、同一块屏） | 交帧没被卡住：上一轮默认运行时 300～600 帧是窗口被挡着量的。同一块 60 Hz 副屏重量：底座 42～61 帧、默认运行时 38～53 帧；最小交帧程序在主屏最前面底座 220～324、默认运行时 97～214。探路一轮收尾，下一轮开 M7（NtUserCreateDesktopEx 挡着 explorer） |
| v5-25 | 2026-12-19 | M6 | 定型 | 三边并排量 osu!（Mac 原生版从官方下、核对摘要、量完删数据）；分账找到等待全叫醒、抢锁占 8 个核，改成只叫等那样东西的（`changed_at`、`wait_for_change_on`），先写测试、弄坏三处抓到 | **M6 验收过了**：底座 osu! 主菜单 CPU 7.6 → 0.75 个核、7.0 → 0.5 瓦（Mac 原生 0.55 个核、0.14 瓦；默认运行时 0.9 个核、1.1 瓦）。不限帧底座 47～96 帧、默认运行时 300～600 帧：下一轮探路查交帧 |
| v5-24 | 2026-12-19 | M6 | 定型 | 写 M6 验收脚本 `M6.sh` 和 `osu.py`（生成谱面和合成输入、看日志和游戏时钟对时、读回放）；合成输入加 `zero`、`at` 按绝对时间按，`until` 每 5 毫秒看一次 | osu! 在底座上打完一首：72 个圈全是 GREAT、1,000,000 分、SS，出声，空 C: 盘连跑三遍都过；故意晚 400 毫秒得分那项抓到。离验收还差：帧率和默认运行时、Mac 原生版并排 |
| v5-23 | 2026-12-19 | M6 | 底座 | 挂起别的线程（信号让它停下，探路一轮就通）、等管道连接和断开再连、键控事件；Wine 补丁 0006（opengl32 装不上 unix 那一半也载入）、0007（FlushViewOfFile 传 IO_STATUS_BLOCK）；出题 q_suspend、q_listen、q_keyed、刷回两道，共 44 道 | osu! 在底座上画出界面、进主菜单、放着音乐，自制谱面导入成功。插队修了 v5-22 带进来的管道丢数据（子进程把同步管道当异步，120 遍错 15 到 0）。离验收还差：打一首、得分、出声确认、帧率并排 |
| v5-22 | 2026-12-19 | M6 | 底座 | IO 完成端口（端口、放包拿包、等、文件关联、通知方式、读写做完放包、管道先挂读另起线程完成）；compare.awk 认 IoCompletion/ | 整卷 2443 / 2500（新对 27、新错 0），按调用 81 / 93，管道 19 / 20 一次（单跑 100 遍全对）。osu! 的 .NET 线程池起来了，挡在 NtSuspendThread（垃圾回收挂起线程）；离验收还远 |
| v5-21 | 2026-12-19 | M6 | 底座 | 进程那一组（q_process.h，24 道）问真 Windows、做：打开自己的进程、读自己的内存（读不全一个字节也不给，按 Windows 的页判断）、列进程（第 5 类）；IO 完成端口那一组（q_iocp.h，27 道）先收进标准答案 | 整卷 2416 / 2473（新对 24、新错 0），按调用 80 / 92，别的不变。osu! 过了 Velopack，挡在 IO 完成端口；离验收还远（窗口还没开出来） |
| v5-20 | 2026-12-19 | M6 | 探路 | 定 M6：osu!lazer（.NET 8、SDL3、D3D11，开源、不要登录、没有反作弊、有 Mac 原生版作参照），官方包摘要对上。默认运行时开出设置向导（2 档）；底座上 .NET 运行时起来、跑进 Main，卡在 Velopack 找自己的路径（打开自己的进程没做、列进程答参数错），记下同一次撞上的 10 种没做的调用 | 离验收：进程那一组（打开进程、列进程、列模块）出题问真 Windows、做；之后看下一个挡的。目标清单加 osu! 一行 |
| v5-19 | 2026-12-19 | — | 底座 | Wine 补丁 0005：kernelbase 格式化数字时一个字都没写出来就写 `0`（真 Windows 的答案 `w_numfmt.h`，两台一样），运行时副本 `rt-m6`；查清新编的 kernelbase 和原来的只差编进去的源码路径 | 窗口 1166 到 1168 / 1314（新对 2、新错 0），别的都不变，每帧指令 18.30 百万条。Everything 空文件显示「0 KB」。M6 还没定，下一轮定 |
| v5-18 | 2026-12-19 | — | 主线 | 默认运行时第一次量 VLC 3.0.24、Firefox 162.0.1、GIMP 3.2.8、LibreOffice 26.8.3（官方版，摘要对上）：VLC、GIMP、LibreOffice 3 档，Firefox 2 档（要接受使用条款，等用户）。GIMP 界面全是方块：它的 fontconfig 扫 `C:\windows\Fonts`，Wine 只把 Mac 字体登记在注册表里。`fonts.rs` 建环境、注册表变了以后的启动时把 CoreText 给的 260 个字体链进去（一遍约 20 毫秒，先写测试 4 个，弄坏五处都抓到），GIMP 界面字、中文、表情都对。GIMP 每次 107 秒是没正常退出过（不写 gimprc 就重查 131 个插件），正常退出后 12.4 秒 | 目标清单默认运行时 16 到 27 / 130（还剩 79.2%）。不挡里程碑（M5 已做完）。还差：kernelbase 数字格式补丁挪到 v5-19；定 M6 |
| v5-14 | 2026-12-19 | — | 主线 | 查 v5-13 的并排为什么差 5 倍：默认运行时装的 DXMT k1 不认 `SetRotation`，SDL2 的 D3D11 渲染器建不成，DOOM 退回 wined3d（OpenGL）。默认运行时指到 k3 再量：每帧 16～20 百万条、220～280 帧/秒，和底座（18.2 百万条、273 帧）打平。让 CI 的 Mac 整份编 k3（只编不发，不用本机装 Metal 工具链），核对摘要、转向 195 / 195、默认运行时 DOOM 走 D3D11。更正记分牌和 M4 门槛；frame-cost.sh 改删 xctrace 新留的临时文件（它不认 TMPDIR） | 默认运行时的 SDL2 D3D11 程序等 k3 发布（要用户点头）；底座游戏方面还没有比默认运行时快的证据。下一轮 M5（Notepad++） |
| v5-15 | 2026-12-19 | M5 | 底座 | Notepad++ 的「Exception On WM_CREATE」查清是拿到了旧版公共控件（第 381 号 `LoadIconWithScaleDown` 没有）。底座摆出 `C:\windows\winsxs`（运行时 dll 自带的清单，10 个程序集），补齐列文件夹的六类；出题第五十四批问真 Windows 8 道，两台一样：六类排法和底座照文档排的一样，不是列文件夹的类答 C0000003（第 29 类还把 Information 写成 0），查文件尾答 C0000003。底座照答，Wine 读清单的大小改用第 5 类（`base/wine-patches/0004`，运行时副本 `rt-m5`）。故意弄坏两处（29 不写 Information、查文件尾答成功）题都抓到。 | Notepad++ 过了公共控件，卡在 `SetWindowsHookEx`（钩子没做）；还差钩子、保存中文文件、Everything。整卷 2367 / 2424 到 2375 / 2432（新题 8 道全对、新错 0），其余各项不变；每帧指令 18.27 到 18.24 百万条。 |
| v5-16 | 2026-12-19 | M5 | 底座 | 钩子：出题 `w_hook.h` 问真 Windows 22 道（两台一样），底座做装、卸、往下传（`base_nt::hook`），发给窗口过程前后、取消息时、鼠标问过点在哪以后叫，对 19 道；本线程 `SendMessage` 装了钩子时由底座经回调调窗口过程。故意弄坏三处都抓到。顺带：收答案的工具照 diff 的位置插新题（v5-15 那 8 道接在了末尾，main 上 answers 报旧答案变了），8 道挪回原位。 | Notepad++ 主窗口开出来了（菜单、工具栏、编辑区），标签栏、状态栏黑；M5 还差 Everything。窗口 1139 / 1280 到 1158 / 1302（新对 19、新错 0），别的不变；每帧指令 18.24 到 18.29 百万条（上一轮 18.27，在来回的范围里）。验收脚本 M5.sh 的 Notepad++ 三项都过（打开中文文件、打字、存），目标清单 Notepad++ 底座 0 到 3 档。 |
| v5-17 | 2026-12-19 | M5 | 底座 | Everything：结果列表黑是 `GetNearestColor` 没做（出题 `w_nearest.h` 6 道，两台一样，对 4 道，1 位、8 位 DIB 还建不出来）；修改时间差三百年是时间和时区那三类没答（`q_info.h` 17 道，两台、32/64 位一样，全对；`base_nt::zone` 结构、`zone.rs` 照 Mac 的时区找夏令时规则，四个时区测过）；建索引走官网说的文件夹索引（不要管理员、不要服务）。各弄坏一两处题都抓到。M5.sh 第④项写实：搜到的、导出的路径大小修改时间和 Mac 一样。数字格式题 `w_numfmt.h` 6 道（Everything 的 0 KB），真 Windows 小数 0 位时照写 0，Wine 的 kernelbase 答空串，要补 Wine。用户同意发布 DXMT k3：发了、核对、默认钉到 k3，k1 留着。流程加「每个里程碑先给大胆的路最多 3 个探路轮」 | **M5 验收过了**（四项，26 秒）；目标清单 Everything 底座 0 到 3 档（底座还剩 85.4%）。整卷 2375 / 2432 到 2392 / 2449（新对 17）、窗口 1158 / 1302 到 1162 / 1314（新对 4、新错 0），其余不变；每帧指令 18.29 到 18.31 百万条。下一轮主线（默认运行时量 0 档的日常软件），然后定 M6 |
| v5-13 | 2026-12-19 | M4 | 定型 | 摸清 DOOM Retro 缺什么：声音、键盘、存读档本来就好，缺全屏和鼠标。出题问真 Windows 11 道（两台一样）：改了样式只改大小时边框照新样式重算（`restyle_resize`），改成改大小也换 Mac 窗口的样式；原始输入 WM_INPUT（`w_rawin.h` 10 道），做 `base_nt::raw_input` 的 `Mouse`、`read`、`Records`（先写测试）、`calls/raw.rs`（SendInput 和 Mac 鼠标先放 WM_INPUT、`NtUserGetRawInputData`），弄坏三处都抓到。写验收脚本 `M4.sh`（截 Metal 画面、合成输入加 `mark`、`until` 对时、按进程问声音、看弹药数）；写 `default-cost.sh` 和默认运行时并排量；门槛「每帧 CPU 降 15%」挪成探路（已经省 5 倍以上）；清掉 xctrace 留的 171 GB 临时文件、frame-cost.sh 录完删 | **M4 验收过了**（六项，连跑三遍）；底座每帧比默认运行时省 5～7 倍、帧率高 2.7 倍；玩 1 分钟不崩，目标清单 DOOM 底座 3 档、默认运行时 2 档；窗口题新对 10、整卷新对 2（盘腾出来以后 eof_section 回来了）、新错 0；每帧指令 18.29 → 18.27 百万条。下一轮主线，然后 M5 |
| v5-12 | 2026-12-19 | M3 | 定型 | 出题 `w_accel.h` 问真 Windows 快捷键 22 道（两台一样），做 `NtUserTranslateAccelerator`，弄坏三处都抓到；按键改成归取消息时的焦点（`accel_typeahead`，`Queue::retarget_keys`）；验收脚本修了三处（Ctrl 先发 flagsChanged、照人的快慢打字、exe 复制到临时文件夹）、第三步门槛改严（只比页面那块、不许冒出别的窗口） | **M3 验收过了**（三遍都退出 0），SumatraPDF 底座 2 → 3 档；窗口题 1111 / 1252 → 1129 / 1270 新对 18，新错 0；整卷 2367 / 2424（整轮那次两道 `eof_section_*` 盘剩 6 GB 时错，腾到 11 GB 单跑整卷照旧对，偶发表有），别的不变；每帧指令 18.31 → 18.29 百万条。下一轮开 M4 |
| v5-11 | 2026-12-19 | M3 | 定型 | 定 M3 是 SumatraPDF（目标清单里离能用最近），写验收脚本 `tools/milestones/M3.sh`。一开就崩查清：`CreateDIBSection` 给了文件映射底座没做；出题 `w_dibsec.h` 问真 Windows 8 道（两台一样），照着做：GDI 自己映射一个视图（偏移往下取整到 64 KB），DIBSECTION 记句柄和偏移，删的时候还回去；先写测试，弄坏三处都抓到 | **SumatraPDF 打开中文 PDF 画对了**（底座 1 → 2 档）；M3 验收 ① 过、②③（翻页、搜字）卡在键盘：快捷键 `TranslateAccelerator` 没做。窗口题 1103 / 1244 → 1111 / 1252 新对 8，新错 0，别的不变；每帧指令 18.30 → 18.31 百万条（60 帧的几遍；整轮那次两遍落在 47 帧，改动以前的代码交替量也一样，是环境）。下一轮出快捷键的题 |
| v5-10 | 2026-12-19 | — | 主线 | B96 真 Electron 程序第一次看窗口：官方 VS Code 1.151.1 在 k7 上主窗口整块白，文件都在带提交号的子文件夹里、没认出要加 `--in-process-gpu`。识别多一条「exe 自己导出 `GetHandleVerifier`」（`keainie_core::pe::exports` 照规范二分找，真 Code.exe 每次 0.11～0.13 毫秒）；先写测试，弄坏两处都抓到 | VS Code 默认运行时 0 → 2 档（欢迎页画对了）；补丁 0003 同样改等 k8。M2 已做完，下一轮拿 `missing.py` 定 M3 |
| v5-9 | 2026-12-19 | M2 | 定型 | 菜单循环：DefWindowProc 的 WM_NCLBUTTONDOWN(HTMENU) 发 SC_MOUSEMENU、WM_SYSKEYUP(Alt、F10) 和 WM_SYSCHAR 发 SC_KEYMENU，WM_SYSCOMMAND 进 `calls/track.rs` 的循环；弹出菜单是底座自己登记、画的 `#32768` 窗口（`NtUserMessageCall` 0x29c）；`GetMenuItemRect` 认弹出的菜单；`NtUserEndMenu`；WM_CANCELMODE 关菜单；菜单栏选中项亮起来 | **M2 验收过了**（三遍都退出 0）：7zFM 点 Help 弹出菜单、点 About 7-Zip 弹出关于对话框；菜单栏题 8 个点击场景和真 Windows 一字不差；窗口题 1095 / 1244 → 1103 / 1244，新错 0，别的不变；每帧指令 18.28 → 18.30 百万条（+0.1%）。下一轮主线，然后定 M3 |
| v5-8 | 2026-12-19 | M2 | 定型 | 菜单栏画出来、点得中：Mac 上露出的从客户区换成窗口去掉边框、标题栏那块（菜单栏、客户区），客户区视图只占客户区；DefWindowProc 的 WM_NCPAINT 画菜单栏、`NtUserDrawMenuBar`；WM_NCHITTEST 认 HTMENU、HTCAPTION；非客户区的鼠标换成 WM_NC* 的；非客户区都有双击；`GetMenuBarInfo`、`GetMenuItemRect`；问真 Windows 13 道。定了在窗口里画、不放进 Mac 的菜单栏（真 Windows 答菜单栏在窗口里，程序会问位置、会自己画） | 7zFM 的菜单栏画出来了；M2 验收前三步过、第四步画出来过、点开没过（菜单循环没做）；窗口题 1090 / 1231 → 1095 / 1244，新错 0，别的不变；每帧指令 18.30 → 18.28 百万条（-0.1%） |
| v5-7 | 2026-12-19 | M2 | 定型 | 文字度量一批：`GetGlyphIndicesW`、`GetCharABCWidthsW`/`I`、`GetCharWidthW`/`I`/`Float`、`GetTextCharsetInfo`、`GetFontData`、`GetOutlineTextMetricsW`；查出地址栏黑块是按字形号问宽时第二个数是「几个」；问真 Windows 56 道；验收脚本 `tools/milestones/M2.sh`，合成输入给子进程（`KEAINIE_BASE_FAKE_INPUT_CHILD`）、截最后建的窗口；出菜单栏题 | 7zFM 地址栏、输入框有字；M2 验收前三步过（解 5344 个文件和原生一样、新建的包原生 7zz 校验过），只差菜单栏；窗口题 1050 / 1175 → 1090 / 1231，新错 0，别的不变；每帧指令 18.27 → 18.33 百万条（+0.3%，在误差里，改动不在游戏的路上） |
| v5-6 | 2026-12-19 | M2 | 定型 | 滚动条和双击：`SetScrollInfo`、`ShowScrollBar`、`GetScrollInfo`（用得着自己显示、用不着自己藏，DefWindowProc 画滚动条、认点在滚动条上）；看得见的子窗口变了父窗口重画、当场擦背景，父窗口先画；双击照文档（同窗口、同键、双击时间内、挪开不到 SM_CXDOUBLECLK 的一半、类带 `CS_DBLCLKS`，第三下是普通的）；问真 Windows 滚动条 32 道、双击 21 道；窗口题看门狗 20 秒放到 45 秒 | 7zFM 双击进得去文件夹、列表有滚动条；窗口题 999 / 1122 → 1050 / 1175，别的不变、新错 0（整卷两道 `eof_section_*` 盘快满时错、腾出空间重跑照旧对）；同样条件背靠背量每帧指令 18.29 → 18.32 百万条，在误差里。M2 还差菜单栏、地址栏的路径、快捷键、插入符、列表选中行、验收脚本 |
| v5-5 | 2026-12-19 | M2 | 定型 | 摆窗口一批：`MoveWindow`、`BeginDeferWindowPos`/`DeferWindowPos`/`EndDeferWindowPos`（一批分两段：先挨个 CHANGING、NCCALCSIZE，一次 WM_CHILDACTIVATE，再挨个 CHANGED；父窗口不一样的整批不摆）、`SetParent`；父窗口挪了子孙跟着走；看得见连父窗口算；`hInstance` 给 NULL 也找得到类；问真 Windows 28 道；合成输入加 `shot` 截整幅画面 | 7zFM 的子窗口摆对了；窗口题 973 / 1094 → 999 / 1122，别的不变、新错 0；M2 还差滚动条、菜单栏、地址栏图标、快捷键、验收脚本 |
| v5-4 | 2026-12-19 | — | 主线 | 查 v5-2 记的「`keainie run` 中文参数变 `_`」：是误判（盘符写错、7-Zip 管道输出的代码页）；查出真问题：Mac 路径参数 7-Zip 找不到。`winpath::mac_path_argument` 启动前换成 Windows 路径、按需配盘符，过 `share::shareable` 那道关；先写测试，弄坏三处抓到两处，抓不到的那道检查是多余的，删了 | 默认运行时里 7-Zip、Python 拿 Mac 路径（含中文文件夹）都对；下一轮开始 M2 |
| v5-3 | 2026-12-19 | M1 | 定型 | 进程、线程、令牌、系统信息一批：`missing.py` 也数「答了不认的类」（v5-2 就这样漏了 GetProcessTimes）；问真 Windows 108 道（查进程第 4、7、12、26、37 类，设进程第 12 类，查设线程的时间和名字，列线程，调特权，两个地址是不是同一个文件，处理器拓扑，清 TLS 槽）；终端 `^D` 当 Ctrl+Z；验收脚本 `tools/milestones/M1.sh` | **M1 做完**，验收三条都过；整卷 2268 / 2325 → 2367 / 2424、按调用 72 / 84 → 78 / 90，别的不变；下一轮主线，然后 M2 |
| v5-2 | 2026-12-19 | M1 | 定型 | 最小控制台：Mac 终端上的标准句柄当控制台（模式、读一行、写宽字、屏幕大小），问真 Windows 29 道；文件句柄的对象名（GetFinalPathNameByHandleW、Python 启动时问自己在哪）；默认区域两个调用，问真 Windows 3 道；控制台题接进整轮检查 | ① ② 过了；控制台 28 / 29（差的那道是借来的 kernelbase 拒了不认得的标志位，底座改不到）；整卷 2268 / 2325、按调用 72 / 84；还差 ③ 6 个调用 |
| v5-1 | 2026-12-18 | M1 | 探路 → 定型 | 读写文件这一层：取样找出三处，共用表空项占满（每次找走完整张表）、按确切名字查目录也读整个文件夹、路径一层层取信息；三处都改，补 4 个测试 | 解压 4.5 → 1.1 秒，① 的解压过了；还差压缩和默认运行时比、② 中文和提示、③ 8 个没做的调用 |
| v5-0 | 2026-12-18 | — | 定方向 | 总纲 v5、ADR 0311、0312，工具 `missing.py`；通读研究文档、交接说明、Codex 的题；量出文件这一层每个文件 0.8 毫秒 | M1 三条验收都没过：① 4.5 秒；② 管道里中文报错、启动有提示；③ 还有 8 个没做的调用 |

### 循环 v4 的原文（重开循环用这一段；v3 作废）
```
Keainie 持续开发 v4：朝着目标一个里程碑一个里程碑做，每个里程碑交一个能用的成品，不要停。取代以前所有的 /loop。
目标：一个人只有一台 Mac 也能用任意 Windows 软件，做成有界面的 Windows 系统；硬件性能放到最足，尽量比现有的（CrossOver 那些）快；轻；全部开源。
野心：有创造力的底层重写，直接缩短软件到硬件的路，允许失败。主攻是从零写的底座。
1. 开头：读攻坚手册的「总纲 v5」（里程碑、流程、轮次账）和 STATUS.md 最后几行，看 main 上的 CI。
2. 做什么：当前里程碑的验收没过，就做挡住验收的那一件最大的事。过了，把成品演示发给我（数字、截图），更新目标清单和比快记分牌，再做下一个里程碑。主线（默认运行时）大约每 4 轮 1 轮。崩溃、丢数据、隐私、我报的问题插队。
   定死的只有目标、第一性、底线和成品的样子；走哪条路、怎么做、次序、门槛，你看当场的数据自己定，手册里的里程碑表和线索只是起点，改了写一行为什么。
3. 每个决定都要能从三条第一性推出来：让任意软件早点能用；唯一的标准是真 Windows 的回答；每一层、每道手续都要回答凭什么不能少，拿数说话。
4. 要拿「够快」的数或者换架构，开探路分支大胆试：不先出题、不写 ADR，一两轮弄清行不行，成不成都记一行、公开；成了按定型的标准重写进 main。一条路 3 次不通就换。
5. 进 main 的代码：按类成批，只补挡住当前里程碑的；先写测试；check.sh 全过才提交、推送；记分牌只许升；性能改动附前后数字，变慢退回。
6. 造桥要通用：代码里不认软件名、芯片型号。
7. 底线：不看微软源码、WDK 头文件、ReactOS、phnt；不反汇编微软和苹果的程序；不绕反作弊和 DRM；不用苹果私有接口。新底座单独放，不进默认，不碰我现有的环境、Steam、CrossOver。
8. 要我本人做或点头的：密码、登录、花钱、许可协议、sudo、系统弹窗、安装 REA、发布。写进 NEEDS_YOU.md，攒到 3 项或卡住里程碑时再通知我。测试用的第三方程序可以从官方来源下，核对摘要，测完删干净。
9. 记录：每轮在轮次账记一行（离验收还差什么）；方向和难改的决定才写 ADR；每做完一个里程碑或每 5 轮复盘三行，头一行写对照目标歪没歪。
10. 汇报：先说离当前里程碑的验收还差什么，再说数字、下一步；白话中文。没有顾问，没有 Codex。
11. 收尾：更新手册（轮次账、下一步的第一条命令要真跑过），留下能跑的提交。除非我说停，不要结束。
```

## 现在在哪
- **大目录筛名**（2026-12-28，B173 复测）：在仓库根运行 `bash tools/base-bench/find.sh`，两种位数各查七种条件，核对名字、漏项和重复。
- **头一小时第三遍**（2026-12-27，[ADR 0353](adr/0353-first-hour.md)）：拖进来的稿子、盘符、窗口大小和两种安装图标问题已有无窗口回归。[普查表](research/daily.md#第三遍第一次用的头一小时)列了实机还要试什么，快捷方式里几种路径打架的等真 Windows 答。
- **三角形画出来了**（2026-12-14，[ADR 0239](adr/0239-triangle-drawn-on-the-base.md)）：自己编的 D3D11 小程序（`tools/nt-answers/triangle.c`，用编好的着色器）在底座上经 DXMT 画进真的 Mac 窗口，读回的像素、每一步的答案和**真 Windows**（GitHub 的 Server 2022、2025 用 WARP 画，[ADR 0240](adr/0240-message-queue-and-real-windows-triangle.md)）、和 Wine k7 + DXMT 都一字不差（**三角形 12 / 12**），整个程序 390 毫秒（Wine k7 557）。每轮手动跑：`tools/nt-answers/triangle.sh <keainie-base> <ntdll.dll> <工作文件夹>`（会在屏幕上开窗口，不进 check.sh）。
- **第 ① 关过了，现在是第 ② 关（考卷）**（2026-12-12，Rosetta 恢复后第一次在 x86_64 上跑）：自己编的最小 exe（`tools/nt-answers/hello.c`）
  由启动程序 `keainie-base` 跑起来，打印一行字、退出码 0。进程里只有系统的库和 `keainie-base` 自己（`DYLD_PRINT_LIBRARIES` 看过，47 个），
  没有 Wine 的 unix 侧代码，没开 wineserver。一条命令复现：`keainie-base <钉死的 k6 ntdll.dll> hello.exe`（`tests/run_exe.rs`）。
  没走 ntdll.dll 自己的启动流程：exe 导入的函数由底座直接接上（[ADR 0133](adr/0133-start-data-and-direct-imports.md)）。
- **单题 26 / 32**：底座写了的 26 种调用，题经钉死的 k6 ntdll.dll 的入口在 x86_64 上全对，`scripts/check-base.sh` 每次都跑，一道变错就过不了检查、提交不了。
  恢复后跑出 3 个只在 x86_64 上露出来的问题，都修了：section 的内存不能执行，改用删了名字的临时文件（[ADR 0160](adr/0160-section-memory-in-unlinked-temp-files.md)）；
  能挪的映像落在了文件里写的地址上（[ADR 0161](adr/0161-movable-images-avoid-their-preferred-base.md)）；x86_64 的测试程序叫不动编译器（ADR 0160 顺带）。
- 第 ① 关以前：`base/crates/pe` 能读 exe、dll，摆成装进内存以后的样子，改好重定位，按名字查导出。
  64 位、32 位的 exe 和 dll 都和链接器的结果逐字节相同，真的 ntdll.dll 也摆对了（[ADR 0122](adr/0122-map-image-like-real-windows.md)）；老式文件不改、返回「不在首选地址」（[ADR 0125](adr/0125-only-dynamicbase-images-relocated.md)）。
  `base/crates/host` 把它们真的映射进内存、按节设好权限，**第一次执行了 Windows 代码**：自己编的 dll，还有借来的 ntdll.dll 里几个纯计算的函数
  （[ADR 0127](adr/0127-first-windows-code.md)）。系统调用的入口还没接上，跑不了完整的程序，所以分数还是 0。
- 工具：人流统计（B108，[nt-traffic.md](research/nt-traffic.md)）说清要写哪 34 种系统调用；
  标准答案机（B109，[nt-answers.md](research/nt-answers.md)）有 39 种的题（1282 道，单题 1197 道；第二十七批是等一个东西触发 ADR 0179，第二十八批是看一眼管道 ADR 0180，第二十九批是睡一会儿 ADR 0181，第三十批是句柄的标志和对象的信息 ADR 0183）和真 Windows 的答案，64 位、32 位各一份。
- 记分牌（[ADR 0120](adr/0120-base-breadth-then-depth.md)、[ADR 0121](adr/0121-answers-from-real-windows.md)、[ADR 0123](adr/0123-scoring-undocumented-calls-and-ratchet.md)，一种调用的题全对才算 1 分；异常的 25 道单算一项（[ADR 0146](adr/0146-exceptions-delivered-like-real-windows.md)），整卷满分 36）。
  分两栏，分开看，不相加（[ADR 0130](adr/0130-score-single-calls-and-whole-probe.md)）：「单题」是底座装进小 dll、经过 ntdll.dll 的入口答题；「整卷」是整个探针跑一遍：
  数「连续几轮分数没动」时，「整卷里对的题」涨了也算动了（2026-12-13 顾问复盘的建议：打通 ntdll 启动那几轮单题没涨，整卷从 0 涨到 1199 道）。
  「整卷里对的题」分两栏（2026-12-13 顾问的建议，ADR 0193 以后）：Wine 的补丁越攒越多时，要看得出底座本身走到哪了，补丁的账也单独有一份。
  - 两栏用的都是 Keainie 的 Wine（CrossOver 26.3.0 加 `patches/wine`）编的 ntdll.dll，底座不为补丁放宽。
  - 标准答案机是管理员，底座的令牌算普通用户、没提权（ADR 0195）：答案取决于权限的题，普通用户的答案记在 `windows-11-desktop.tsv`，两种都算对。
  - 「只换底座」只带 `base/wine-patches/0001`：打开 dll 多要 `FILE_EXECUTE`（ADR 0164）、新线程先由上往下碰栈页（ADR 0166）。
    这两处是 Wine 的 ntdll 在底座上跑起来必需的，在 Wine 本身上什么都不改，所以算底座的账。
  - 「再加改答案的 Wine 补丁」：`0002` 起，改的是 Wine 在程序这一侧的行为（`0002`：程序自己抛的异常带标志 0x80、叫「继续」处理函数，ADR 0193；
    `0004`：读清单的大小用真 Windows 答的第 5 类，v5-15）。
    这些以后也进默认运行时；它比「只换底座」多出来的，就是补丁的账。
  - 两栏都照官方比法：`LC_ALL=C awk -f tools/nt-answers/compare.awk 整卷.tsv tools/nt-answers/windows/*.tsv`。

| 谁 | 单题 | 整卷 | 整卷里对的题：只换底座 | 整卷里对的题：再加改答案的 Wine 补丁 |
|---|---|---|---|---|
| 自己的底座 | **35 / 41**（x86_64、经钉死的 k6 ntdll.dll 的入口全对，2026-12-13：`NtClose`、`NtWriteFile`、`NtTerminateProcess`、`NtAllocateVirtualMemory`、`NtFreeVirtualMemory`、`NtProtectVirtualMemory`、`NtQueryVirtualMemory`、`NtCreateSection`、`NtMapViewOfSection`、`NtUnmapViewOfSection`、`NtQuerySection`、`NtOpenDirectoryObject`、`NtOpenSection`、`NtQueryInformationProcess`、`NtQuerySystemInformation`、`NtQuerySystemTime`、`NtQueryInformationThread`、`NtQueryInformationToken`、`NtQueryVolumeInformationFile`、`NtQueryAttributesFile`、`NtOpenFile`、`NtCreateFile`、`NtCreateEvent`、`NtDuplicateObject`、`NtReadFile`、`NtCreateNamedPipeFile`、`NtQueryInformationFile`、`NtSetInformationFile`、`NtWaitForSingleObject`、`NtFsControlFile`、`NtDelayExecution`、`NtQueryObject`、`NtSetInformationObject`、`NtOpenSymbolicLinkObject`、`NtOpenProcessToken`（ADR 0195）；还差注册表 5 种） | **41 / 47**（2026-12-13，ADR 0211 底座开子进程以后照旧：`CreateProcess` 12 / 15、`NtTerminateProcess` 14 / 15 都还没全对；ADR 0209：第四十批多了开子进程一组 `CreateProcess`；ADR 0204 看时间 `NtQueryPerformanceCounter` 全对时 41 / 46；ADR 0200 列举子键、列举值、查键全对时 40 / 45；ADR 0199 查系统全对时 37 / 42；ADR 0198 注册表 5 种调用全对时 36 / 42；ADR 0196 查进程全对时 31 / 42；ADR 0195 查令牌、打开令牌全对时 30 / 42；ADR 0194 查线程全对时 28 / 41；ADR 0191 第一次跑完全卷时 27，以前跑不完记 0。两种 ntdll.dll 一样） | **1424 / 1459**（ntdll.dll 只带 `0001`，ADR 0211 底座开子进程；ADR 0209 时 1398；ADR 0204 时 1397 / 1444） | **1430 / 1459**（再加 `0002`，ADR 0211；ADR 0209 时 1404；ADR 0204 时 1403 / 1444） |
| k6（参照，只答过前四批） | — | 13 / 21 | 119 / 144 | — |

- **性能**（[ADR 0203](adr/0203-base-performance-column.md)、[0204](adr/0204-performance-counter.md)、[0205](adr/0205-read-the-clock-only-when-needed.md)，2026-12-13 15:01，
  `tools/base-bench/run.py` 交替 7 轮的中位数，同一台 Mac、同一个 x86_64 程序；只许变好；2026-12-13 15:18 重量，ADR 0207）：

  | 调用 | 底座 | Wine（k7） |
  |---|---|---|
  | 进出一次、什么都不做（编号不存在，ADR 0208） | 27 纳秒（ADR 0240 时 45，ADR 0246 起 40） | 量不了（Wine 的分派函数这样进去回不来） |
  | 看时间 `NtQuerySystemTime` | **55**（ADR 0208 以前 72） | 52 |
  | 看时间 `NtQueryPerformanceCounter` | 67（ADR 0204 才有） | 65 |
  | 看时间 `QueryPerformanceCounter`（程序平常用的那一层） | 71 | 65 |
  | 睡 0 `NtDelayExecution` | **238**（ADR 0205 以前 277） | 245 |
  | 等一个已经好了的事件 | **59**（ADR 0205 以前 95） | 101 |
  | 触发事件 `NtSetEvent` | 61 | 52 |
  | 读注册表值 `NtQueryValueKey` | **491** | 9693 |
  | 复制再关句柄 | **128** | 15908 |
  | 读文件 4 个字节 `NtReadFile`（ADR 0242 才有，2026-12-14 交替 10 轮） | **868** | 1061 |
  | 冷启动到退出（输出写文件） | **52** 毫秒（ADR 0246 起同一个空程序交替量 59 → **32**；更新后第一次 0.4 秒） | 59（wineserver 在跑）、1005（没在跑，用户第一次打开） |

  冷启动以前写过 78、81、1026，含 Python 3.9 限时等退出时多睡的 15～35 毫秒；改成线程里阻塞等（`tools/base-bench/timing.py`，ADR 0207）。
  ADR 0203 的 4586 是接管道时等后台服务放开管道，不算数（ADR 0203「后来」）。
  同一份底座两次量差 ±4%；改了代码，没改到的路也会因为代码挪位置动 4%～11%（ADR 0205「量法学到的」），小于 10% 的变化要拿对照比。

- arm64 预演（**不计分**，Rosetta 卡住时用的，恢复后以 x86_64 为准，[ADR 0145](adr/0145-stop-stacking-unverified-code.md) 第 5 条）：底座的考题把题目编成 Mac 程序、直接调底座答，上面那 21 种调用的题在 arm64 上都对得上
  （虚拟内存那组有几道只能在 x86_64 或整卷里问，没算）。只为看得到进展；分数照旧要真 ntdll 加 x86_64 真跑。

- 线程数据块（TEB、PEB）和进出时的切换写好了（[ADR 0128](adr/0128-swap-gs-slots-on-every-crossing.md)，草稿）；
  `base/crates/nt` 能读出 258 个系统调用的编号，写了句柄表、`NtClose`、`NtWriteFile`（普通文件、管道、终端，真的写出去，[ADR 0131](adr/0131-check-data-first-and-mac-keeps-position.md)）和 `NtTerminateProcess`，104 道题在 arm64 上和真 Windows 全部一样（[ADR 0129](adr/0129-syscall-numbers-and-shared-page.md)，草稿）。
- 程序的内存（申请、释放、改保护、查询，[ADR 0135](adr/0135-own-page-table-for-program-memory.md)，草稿）、共享内存和文件映射（建、映射、取消、查询，
  [ADR 0136](adr/0136-sections-and-first-write-copies.md)，草稿）、映射 exe 和 dll（[ADR 0137](adr/0137-images-laid-out-once-placed-on-first-use.md)，草稿）写好了，
  在 arm64 上答得了的题和真 Windows 全部一样。答不了的：8 道和 arm64 进程的限制有关（没有低地址、一页 16 KB），9 道要拿探针自己当样本，只有「整卷」问得了。
- 低 8 GB 地址、共享数据页和系统调用的入口写好了（[ADR 0132](adr/0132-low-addresses-and-entry.md)，草稿）：2026-12-12 Rosetta 恢复后在 x86_64 上跑过了。
- （Rosetta 卡住时的计划，2026-12-12 已照做）Rosetta 恢复后先跑 `tests/low.rs`，再跑「单题」：真的小 dll 从借来的 ntdll.dll 的入口进来答题，全对就是「单题」的前 8 分。
  然后跑第 ① 关的 exe：`tests/run_exe.rs` 让启动程序 `keainie-base` 执行 `tools/nt-answers/hello.c`。启动参数、接导入的函数、启动程序都写好了（[ADR 0133](adr/0133-start-data-and-direct-imports.md)），同一个 exe 在真 Windows 上已经跑过。
  在那之前能做的：把 28 种调用里别的题搬进共用的 `q_*.h`，写它们的规则（arm64 上就能对答案）。底座自己放的 exe 和 ntdll.dll 已经走内存表了
  （[ADR 0139](adr/0139-loader-places-images-through-the-memory-table.md)，草稿，arm64 上测过），进程数据块、线程数据块、启动参数也从内存表里要了
  （[ADR 0140](adr/0140-process-and-thread-blocks-in-the-memory-table.md)，草稿，arm64 上照真 Windows 的答案测过）。
  保护页（PAGE_GUARD）碰一次就去掉、栈一页一页往下长的规则也写进内存表了（[ADR 0141](adr/0141-guard-pages-once-and-stack-growth.md)，草稿，arm64 上照真 Windows 的答案测过）。
  线程的栈也从内存表要了：照 exe 文件头预留，最上面提交，下面一页保护页，碰到保护页由那条线程的栈往下长一页（[ADR 0143](adr/0143-thread-stacks-from-the-memory-table.md)，草稿，arm64 上照真 Windows 的答案测过）。
  Windows 代码换到这个栈上跑了：进 Windows 时换栈，回 Mac 这边（系统调用也是）换回 Mac 线程自己的栈；栈碰到保护页往下长一页、StackLimit 跟着改（[ADR 0144](adr/0144-windows-code-runs-on-its-own-stack.md)，草稿，**x86_64 上还没跑**）。
  **恢复以前不再写只能在 x86_64 上验证的新代码**（[ADR 0145](adr/0145-stop-stacking-unverified-code.md)，顾问复盘的建议）。等的时候依次做：排验证队列（攒着的改动分成小提交，每份写明跑哪条命令算过）、
  让真 Windows 先答「异常怎么交给程序」、不靠 Rosetta 的主线小活；都做完还没恢复，循环放慢到 20～30 分钟一次。
  验证队列排好了（`~/.keainie/build/verify-queue.sh`：13 步从下往上、5 组提交，arm64 上空跑过）。异常的题真 Windows 答完了：第十一批 25 道
  （[ADR 0146](adr/0146-exceptions-delivered-like-real-windows.md)）。栈用完的位置照答案改了：离底「1 + 保底」页处报，保底那几页提交，最底下一页只预留（arm64 上测过，故意改坏 14 处都抓住）。
  恢复以后：`verify-queue.sh run` 从下往上跑、过一组提交一组，再照第十一批写把异常交给程序（`KiUserExceptionDispatcher`），再是有名字的 section（`NtOpenSection`）。
- 名字空间的 31 道题（`NtOpenDirectoryObject`、`NtOpenSection`）挪成了单题（`tools/nt-answers/q_names.h`，[ADR 0147](adr/0147-object-names-in-process-first.md)），真 Windows 核对过单题和整卷一样；名字空间先放在本进程里。
- 名字空间写好了（`base/crates/nt/src/names.rs`，ADR 0147）：arm64 上这 31 道全对，故意改坏 23 处都抓住；kernelbase 不带名字建 section 也不再回 C0000002。
- 名字空间第二批 20 道边角问了，7 处和先定的不同，照答案改了：名字跟着句柄活，视图还映射着也没（ADR 0147）；arm64 上 51 道全对，新规则故意改坏 13 处都抓住。
- 查进程、查系统、查时间（`NtQueryInformationProcess`、`NtQuerySystemInformation`、`NtQuerySystemTime`）挪成单题、补问了文档写着「保留」的格子，底座写好了
  （`base/crates/nt/src/info.rs`，[ADR 0149](adr/0149-query-calls-fill-reserved-fields-by-measurement.md)）：保留的格子装什么、哪几格系统不写都是量出来的；arm64 上这三种 20 道全对，故意改坏 30 处都抓住。
- 查线程（`NtQueryInformationThread`）挪成单题、补问了权限和先后顺序，底座有了线程对象（`base/crates/nt/src/thread.rs`，[ADR 0150](adr/0150-thread-objects-and-thread-queries.md)）：
  arm64 上 18 道全对，故意改坏 13 处抓住 11 处，另 2 处改了等于没改。
- 主线程从哪开始跑问了（第十五批 3 道）：exe 的入口。底座给每条 Mac 线程记「正在当的 Windows 线程」，主线程进入口前登记
  （[ADR 0152](adr/0152-main-thread-starts-at-exe-entry.md)）：arm64 上全对，故意改坏 7 处抓住 6 处，另 1 处改了等于没改。
- 出题这一侧扛得住会崩的机器（[ADR 0153](adr/0153-answers-survive-a-machine-that-crashes.md)）：栈用完那组挪进子进程，答题前先打出处理器和寄存器区大小，
  失败分「只缺新题的答案」和「出题这一侧坏了」两类。
- 查令牌（`NtQueryInformationToken`）挪成单题、补问了 11 道，底座有了进程的令牌（`base/crates/nt/src/token.rs`，
  [ADR 0154](adr/0154-process-token-and-token-queries.md)）：arm64 上 15 道全对，故意改坏 15 处都抓住。题共 895 道（32 位 893 道），单题 772 道。
- 查卷（`NtQueryVolumeInformationFile`）挪成单题、补问 15 道，底座答是哪类设备，Mac 的文件、管道、终端各对应磁盘、管道、控制台
  （[ADR 0156](adr/0156-volume-device-information.md)）：arm64 上 18 道全对，故意改坏 13 处都抓住。题共 910 道（32 位 908 道），单题 790 道。
- 按名字查属性（`NtQueryAttributesFile`）挪成单题、补问 23 道，底座有了盘符表和文件名：`\??\X:\…` 先拆开查写法，再在 Mac 上一段一段、
  不分大小写地找（[ADR 0157](adr/0157-drive-letters-and-file-names.md)）：arm64 上 26 道全对，故意改坏 17 处都抓住。题共 933 道（32 位 931 道），单题 816 道。
- 打开已有的文件（`NtOpenFile`）挪成单题、补问 24 道，底座先查参数、再按 ADR 0157 找、Mac 上照权限打开，多了文件夹这一种文件
  （[ADR 0158](adr/0158-open-existing-files.md)）：arm64 上 29 道全对，故意改坏 16 处都抓住。题共 957 道（32 位 955 道），单题 845 道。共享方式还没管。
- 建文件（`NtCreateFile`）挪成单题、补问 31 道：先查参数，找到了按 disposition 打开或清空，没有就在那个文件夹里建，关上时删掉跟着最后一个句柄走
  （[ADR 0168](adr/0168-create-files.md)）：**x86_64 上经真入口全对，单题 21 → 22**，故意改坏 5 处都抓住。题共 988 道（32 位 986 道），单题 891 道。
- 建事件（`NtCreateEvent`）先出了第二十一批 20 道（原来没有它的题），名字照 section 那一套（[ADR 0169](adr/0169-create-events.md)）：
  **x86_64 上经真入口全对，单题 22 / 28 → 23 / 29**（第 29 种有题的调用），故意改坏 4 处都抓住。题共 1008 道（32 位 1006 道），单题 911 道。
- 复制句柄（`NtDuplicateObject`）先出了第二十二批 25 道（[ADR 0171](adr/0171-duplicate-handles.md)）：
  **x86_64 上经真入口全对，单题 23 / 29 → 24 / 30**，故意改坏 7 处都抓住。题共 1033 道（32 位 1031 道），单题 936 道。
- 读文件（`NtReadFile`）先出了第二十三批 40 道（[ADR 0172](adr/0172-read-files.md)）：
  **x86_64 上经真入口全对，单题 24 / 30 → 25 / 31**，故意改坏 7 处都抓住。题共 1073 道（32 位 1071 道），单题 976 道。
- 开管道（`NtCreateNamedPipeFile`）先出了第二十四批 60 道（[ADR 0173](adr/0173-named-pipes.md)）：一个实例是一对 Mac 套接字，
  **x86_64 上经真入口全对，单题 25 / 31 → 26 / 32**，故意改坏 11 处都抓住。题共 1133 道（32 位 1131 道），单题 1036 道。
  有题的 32 种里底座写了 26 种，还差文件 1 种（`NtFsControlFile`）、
  注册表 5 种（`NtCreateKey`、`NtOpenKey`、`NtOpenKeyEx`、`NtQueryValueKey`、`NtSetValueKey`）。
- 第 ② 关是整卷：整个探针经 `keainie-base` 跑，和真 Windows 的标准答案比，通过数和当时的默认运行时（k7）比（[ADR 0119](adr/0119-own-base.md)）。
  2026-12-13（ADR 0191）整卷第一次经底座跑完，对上 1207 / 1325；同一份题 k7 答到第 161 行就在 `reserve_shared_page` 后栈溢出崩了（133 道）。
  第 ② 关还没过：ADR 0119 要比的另一半「Wine 自己的 ntdll、kernel32 测试」还没在底座上跑。
- 整卷经底座跑了一次（2026-12-12）：`keainie-base` 说「还没做：有线程局部变量（TLS）的程序」，退出码 126。
  更根本的是探针导入的不止 ntdll.dll：还有 KERNEL32、ADVAPI32、SHELL32 和 C 运行库的一组（`api-ms-win-crt-*`）。
  第 ① 关是绕过 ntdll.dll 自己的启动流程、由底座直接接上导入才过的；整卷要让 ntdll.dll 走它自己的启动流程（`LdrInitializeThunk`），
  由它去装这些 dll、跑它们的初始化。人流统计（B108）那 34 种调用就是为这一步数的。
- 第 ② 关怎么走定了（[ADR 0162](adr/0162-gate-2-through-ntdll-startup.md)）：照 Wine unix 侧的接法从 `LdrInitializeThunk` 进 ntdll.dll 自己的启动流程，
  不自己写装载器。还差 13 种系统调用（注册表 5、语言区域 4、文件 2、线程 2）和 ntdll 的 9 种 unix 调用。
- 开关做好了（ADR 0162「进展」）：`keainie-base --ntdll-start` 能进 ntdll.dll 自己的启动流程。
  线程数据块照 Wine 排好以后，ntdll.dll 的初始化走完了，停在「找不到 kernel32.dll」：底座还没配盘符。
- 盘配好了（[ADR 0164](adr/0164-drives-for-ntdll-start.md)）：Z: 是 Mac 的根，C: 是底座自己的文件夹，`C:\windows\system32` 只读地挂 ntdll.dll 所在的文件夹。
  ntdll.dll 找到了 kernel32.dll，停在 c0000022：Wine 的 ntdll 打开 dll 只要读权限，真 Windows 不给建能执行的映像 section，底座照真 Windows。
  开发目录里试过给 Wine 加补丁（多要 `FILE_EXECUTE`）：kernel32.dll 装上了，接着停在 API 集合表（PEB 的 `ApiSetMap`）。
- API 集合表放好了（[ADR 0165](adr/0165-api-set-table-in-the-peb.md)）：照 Wine 的 unix 侧只读地映射 `apisetschema.dll`，`.apiset` 节的地址填进 PEB。
  用带补丁的 ntdll.dll 跑，kernel32、kernelbase、ucrtbase 都映射进来了，崩在 kernelbase 的 `init_locale`：NLS 表的两个调用还没做。
- NLS 表给上了（[ADR 0166](adr/0166-nls-tables-and-stack-probe.md)）：`NtInitializeNlsFiles`、`NtGetNlsSectionPtr` 照 Wine unix 侧只读映射 `share/wine/nls` 里的表。
  Wine 清新线程的栈时越过了保护页（真 Windows 的栈按需提交），给 Wine 的改动是先一页页往下碰；两处 Wine 改动存在
  `base/wine-patches/0001-ntdll-what-the-base-needs.patch`（草稿，等中文候选窗口那组提交后挪进 `patches/wine/`，编号 0013：0012 是 B111 的，ADR 0174）。
  用带这两处改动的 ntdll.dll 跑，停在还没做的 `NtContinue`（SIGTRAP 退出）。
- `NtContinue` 做好了（[ADR 0167](adr/0167-nt-continue.md)）：在 Mac 那一侧查好、记下，回到 Windows 那一侧再换寄存器、跳过去。
  用带两处改动的 ntdll.dll，**hello.exe 经 ntdll.dll 自己的启动流程打出一行、退出码 0**（`tests/run_exe.rs`，要 `KEAINIE_BASE_PATCHED_NTDLL`）。
  整卷探针也走完启动流程、进了自己的 `main`，探针说「建不了临时文件夹」，退出码 2：还没做 `NtCreateFile`。
- 整卷经底座走到哪（ADR 0200，用带 `0001`、`0002` 的 ntdll.dll）：**一直跑到最后一行 `END ok`**，答了 1403 行，**1388 道对上**（共 1429 道；只带 `0001`、只看底座本身是 1382 道），按调用算 40 / 45（ADR 0199 时 1341 / 1382、只换底座 1335、37 / 42；ADR 0198 时 1322 / 1364、只换底座 1316、36 / 42；ADR 0196 时 1285 / 1360、只换底座 1279、31 / 42；ADR 0195 时 1270 / 1347、只换底座 1264；ADR 0194 时 1236 / 1328、只换底座 1230；ADR 0193 时 1214 道、只换底座 1208 道；ADR 0192 时 1208 / 1325；ADR 0191 第一次跑完时 1207 道；ADR 0189 时停在第 1214 道、1199 道对上；ADR 0188 时 1208 道、1193 道）。
  **从 ADR 0188 起照官方比法算**：`LC_ALL=C awk -f tools/nt-answers/compare.awk 整卷.tsv tools/nt-answers/windows/*.tsv`，
  和任意一个版本一样就算对。以前手动只拿 2022 比，少算了 5 道：ADR 0185 时其实是 1178 道对上，不是 1173（下面括号里是旧口径）。
  （ADR 0185 时答到第 1194 道、1173 道对上；ADR 0184 时答到第 1153 道、1120 道对上；ADR 0183 时 1113 道对上；ADR 0181 时答到第 1097 道、1039 道对上；ADR 0180 时答到第 1084 道、1026 道对上；ADR 0179 时答到第 1085 道、1021 道对上，少的那道是第二十七批拿掉的题；ADR 0177 时答到第 1052 道、978 道对上；ADR 0176 时第 1014 道、903 道；ADR 0175 时第 902 道、835 道；ADR 0173 时第 591 道、584 道）。
  - ADR 0175：程序自己碰保护页，底座照 Wine 的摆法把 0x80000001 交给程序。
  - ADR 0176：底座答处理器信息（`NtQuerySystemInformation` 第 1 类，标准答案第二十五批 7 道）。
  - ADR 0177：底座答文件读写到哪了（`NtQueryInformationFile`、`NtSetInformationFile` 的第 14 类，第二十六批 38 道）：
    读写文件对不上的从 56 道降到 19 道。
  - ADR 0179：底座会等一个东西触发（`NtWaitForSingleObject`，第二十七批 32 道）：建事件对不上的从 8 道降到 1 道，
    读文件全对上，写文件里「事件触发没有」的对上了。
  - ADR 0180：底座会看一眼管道里的数据（`NtFsControlFile` 的 FSCTL_PIPE_PEEK，第二十八批 15 道）：
    写文件里管道读不出来的 4 道对上，加上 1 道，写文件对不上的从 16 道降到 11 道，剩下的都是控制台句柄。
  - ADR 0181：底座会让线程睡一会儿（`NtDelayExecution`，第二十九批 13 道）：新加的 13 道全对，对不上的还是 58 道。
  - ADR 0183：底座会查、设句柄的标志和对象的信息（`NtQueryObject`、`NtSetInformationObject`，第三十批 56 道）：
    新加的 56 道全对，复制句柄 16 道、关保护的句柄 2 道对上，对不上的从 58 道降到 40 道。
  - ADR 0184：底座启动时把 ntdll.dll 的映像 section 放进 `\KnownDlls`：名字空间 7 道对上，对不上的从 40 道降到 33 道。
  - ADR 0185：底座有了会话目录和符号链接，会话号 1 写进 PEB（第三十一批 40 道）：经 kernel32 带名字建 section、事件的 12 道对上，
    新加的 40 道全对，多答出 1 道，对不上的从 33 道降到 21 道。
  - ADR 0188：整卷的结束进程那组开不了子进程就不问（原来拿到 NULL，第二次 `NtTerminateProcess(NULL, …)` 把探针自己结束了）：
    后面 `NtFsControlFile` 15 道全对。内存那 4 道、`file_trailing_backslash` 底座答的是 2025 的样子，照官方比法本来就算对。
  - ADR 0189：程序读写坏地址、跳进不能执行的页，底座把访问违例 C0000005 交给程序（和保护页同一条路）：异常那组新答的 6 道全对。
  - ADR 0191：除以零、断点、坏指令、特权指令也交给程序（SIGFPE、SIGTRAP、SIGILL，hlt 这类是陷阱号 13 的 SIGSEGV），
    整卷第一次跑完；第三十二批 3 道里商放不下那道还答错（该是 C0000095）。
  - ADR 0192：商放不下答 C0000095，解码那条 div/idiv 看除数是不是 0（Rosetta 给的信号和除以零一样）。
  - ADR 0193：程序自己抛的异常带标志 0x80、叫「继续」处理函数。Wine 在程序这一侧就交完了，底座碰不到，改的是借来的 ntdll.dll（`base/wine-patches/0002`）；
    先问了真 Windows 3 道（第三十三批）：0x80 是 `RtlRaiseException` 加的、留着程序给的标志，只有 64 位加。
  - ADR 0194：底座能开第二条线程（`NtCreateThreadEx`、`NtResumeThread`、`NtTerminateThread`），等待真的会等：
    查线程 21 道原来整组没回答，现在全对；`SetThreadStackGuarantee` 那道也对上。两栏都多对 22 道。
  - ADR 0195：底座能打开进程的令牌（第三十四批 18 道）、会触发事件（`NtSetEvent`）；查令牌 15 道、打开令牌 18 道全对，两栏都多对 34 道。
    底座的令牌算普通用户、没提权；链接题照顾问在桌面机上以普通用户跑的结果改成只要查询打开。
  - ADR 0196：进程号是 Mac 的进程号乘 4（不是 0、是 4 的倍数），查进程补上第 18 类（优先级类别）、第 21 类（处理器掩码），
    第三十五批 13 道；进程号 2 道、新题 13 道全对，两栏都多对 15 道。
  - 还对不上的 13 道：
    - 写文件 11 道：都是控制台句柄不认（还有查卷 `device_console` 1 道）；
    - `NtQuerySystemInformation/basic_layout` 的物理内存页数、时钟间隔（`GlobalMemoryStatusEx`、`GetSystemTimeAdjustment` 要问的别的类没答）。
  - 异常组还对不上的：要开子进程的 2 道（只换底座那一栏还有 `0002` 改的 6 道）。
  - 没回答的：结束进程 15 道和栈溢出 8 道（要开子进程）、注册表 33 道、映射 4 道。
  - 一路上碰到没做的：`NtQueryInformationFile` 的第 4 类、
    `NtDeviceIoControlFile`、`NtOpenKey`、`NtCreateKey`、`NtQueryDefaultLocale`、`NtSetDefaultLocale`、`NtGetNextThread`、
    `NtQueryDirectoryFile`、`NtCreateUserProcess`。
  **底座删不了文件夹**：探针的临时文件夹 `keainie-answers-<进程号>` 会留下来。ADR 0196 起进程号是 Mac 的进程号乘 4，每次不一样，
  不会再「建不了临时文件夹」；整卷脚本拿后台那个进程的 Mac 进程号乘 4 算出名字删掉。
- 下一步的第一条命令：这一组底座 3 轮做完了（句柄的标志 ADR 0183、`\KnownDlls\ntdll.dll` ADR 0184、会话目录和符号链接 ADR 0185），
  之后主线一轮做了 B97 的 54-s2h（ADR 0186）。新一组底座第 1 轮修了标准答案机上的两处偶发（ADR 0187）：
  - 「栈溢出」那 9 道：5 次崩的机器全都开着 AMX（扩展寄存器第 17、18 位），没开的一台都没崩，是真 Windows 在这种机器上本来就这样。
    这种机器上改答一行「这台答不了」（`exception/stack_overflow*<TAB>not_on_this_machine`），`answers.yml` 比的时候跳过这组、打提示；
  - 32 位 `image_other_bits`：系统挑的地方被占了（答 40000003）就换个新文件重来，和 `image_view` 一样。
  第 2 轮（ADR 0188）：内存那 4 道照官方比法本来就对；整卷开不了子进程就跳过结束进程那组，答到 1208 道、对上 1193 道。
  第 3 轮（ADR 0189）：访问违例交给程序，整卷答到 1214 道、对上 1199 道。这一组底座 3 轮做完了，主线一轮做了 B98（ADR 0190）。
  新一组底座第 1 轮（ADR 0191）：除以零、断点、坏指令、特权指令交给程序，整卷第一次跑完，对上 1207 / 1325。
  第 2 轮（ADR 0192）：商放不下答 C0000095，解码 div/idiv 取除数，整卷对上 1208。
  第 3 轮（ADR 0193）：程序自己抛的异常带 0x80、叫「继续」处理函数，改的是借来的 ntdll.dll（`base/wine-patches/0002`），整卷对上 1214 / 1328。
  这一组底座 3 轮做完了，主线一轮测了 B95 的 macOS 那一边（ADR 0134）。
  新一组底座第 1 轮（ADR 0194）：开第二条线程，整卷对上 1230 / 1236（两栏）、按调用 28 / 41。
  第 2 轮（ADR 0195）：打开进程的令牌、`NtSetEvent`，单题 35 / 41，整卷对上 1264 / 1270（两栏，共 1347）、按调用 30 / 42。
  第 3 轮（ADR 0196）：进程号是 Mac 的乘 4，查进程第 18、21 类，整卷对上 1279 / 1285（两栏，共 1360）、按调用 31 / 42。
  这一组底座 3 轮做完了，主线一轮：补丁 0011 在 Wine 里跑过，没过关（ADR 0134）。
  新一组底座第 1 轮（ADR 0198）：注册表（先只在内存里），整卷对上 1316 / 1322（两栏，共 1364）、按调用 36 / 42。
  第 2 轮（ADR 0199）：内存用量和时钟调整（查进程第 3 类、查系统第 2、28 类，第三十七批 18 道），整卷对上 1335 / 1341（两栏，共 1382）、按调用 37 / 42。
  第 3 轮（ADR 0200）：列举子键、列举值、查键（第三十八批 47 道），整卷对上 1382 / 1388（两栏，共 1429）、按调用 40 / 45。
  这一组底座 3 轮做完了，主线一轮：补丁 0011 v2，7 种有 6 种对，`custom` 第一次组字还不对（ADR 0134「实测：v2」）。
  这一组底座 3 轮做完了，主线一轮做了 B112（ADR 0206，屏幕锁着）。新一组底座第 1 轮修了量法（ADR 0207），**下一轮是新一组第 2 轮**：
  - 第 1 轮做完了：量性能（ADR 0203）。要问 wineserver 的底座快 18～134 倍，冷启动 53 毫秒；便宜的调用底座慢 10～43%。
  - 第 2 轮做完了：看时间 `NtQueryPerformanceCounter`（ADR 0204，第三十九批 15 道）：频率 10 MHz，两个指针先查 4 对齐、再查能不能写，
    有一个不行就什么都不写。整卷对上 1397 / 1403（两栏，共 1444）、按调用 41 / 46。
  - 第 3 轮做完了：睡和等只在要「到哪个时刻」时才读钟（ADR 0205）：睡 0 273 → 240 纳秒，等已经好了的事件 96 → 59，比 Wine 的 247、92 都快了。
  - 主线一轮（屏幕锁着）：B112 Wine 第一次打开的 1 秒花在哪（ADR 0206）。
  - 新一组第 1 轮：先修量法（ADR 0207，Codex T-214、T-215）：多的 30 毫秒是 Python 等退出时多睡，改成阻塞等；失败的那次不进中位数。
  - 新一组第 2 轮：一次便宜调用的时间花在哪（ADR 0208）：进出底座约 27 纳秒，`NtQuerySystemTime` 自己约 46，大半在把 `SystemTime` 换成格数；
    改成直接读 `CLOCK_REALTIME`、u64 换算，73 → 55 纳秒（Wine 52）。整卷照旧 1397 / 1403、41 / 46。
  - 新一组第 3 轮：第四十批，先问真 Windows 开子进程（ADR 0209，`CreateProcess/` 15 道，四台服务器、顾问的 Windows 11 桌面机、k7 答得一样）。
    整卷 1398 / 1404（共 1459）、按调用 41 / 47：底座开不了进程，这组只对了 `bad_directory`（Wine 的 kernelbase 先查目录）。
    `probe.exe only CreateProcess` 只问这一组。这一组底座 3 轮做完了。
  - 主线一轮：B112 程序都退出后会话再留 30 秒（ADR 0210）：退出 5 秒后再打开 1051 → 105 毫秒，冷启动 1028 → 1006；留着时 97 MB、CPU 2%。
    改设置、换运行时、手柄要重启时空着的会话先停；还有程序就等，不结束程序。
  - 再下一组底座第 1 轮：**底座开子进程**（ADR 0211）：每个子进程另起一个 `keainie-base --child`，父子之间私有的套接字
    （开始、装好、放行、完整的 32 位退出码），父进程这边每个子进程一条收尾线程。`CreateProcess` 1 → 12 / 15，
    `NtTerminateProcess` 0 → 14 / 15（题本身要先开子进程），整卷 **1424 / 1430**（共 1459），按调用照旧 41 / 47，没有一道原来对的变错。
  - 插队一轮：修 ADR 0210 可能误停程序的路径（Codex T-221，写在 ADR 0210「后来」）：连续 3 次都空着才停、读不全算「说不准」不停、
    `msiexec` 只认纯 `/V`、停也算在总时限里、手柄新设置没生效时说一声。空着时改设置 0.395 → 0.67 秒。
  - **流程改了（ADR 0212，用户经顾问转来的建议；探路按比例排这一条 2026-12-19 作废，见「流程」：每件事先探，3 次不通才稳）**：每 4 轮是 2 轮底座定型、1 轮探路、1 轮主线；探路在本机分支上做，不推不合并、不走门禁；
    只有方向、架构、难改的决定才写新 ADR。
  - 第一轮探路做完了（见下面「探路记录」）：Wine 自带的 sort、findstr、cmd、reg 什么都不改就能在底座上跑；粗补三处后 hostname、whoami、dir /b、attrib、del、where 也能跑。
    **定型轮的顺序因此改了**：先修 T-224 的两处，再出第四十一批题问真 Windows「列文件夹」（`NtQueryDirectoryFile`：几种类、通配符、`.` 和 `..`、
    单条和重来、缓冲区不够、没有匹配和到头的两个错误号）和 `NtQueryInformationFile` 第 5 类，和 T-223 跨进程那几道题一起过一次桥；答案回来先做列文件夹，
    再做句柄继承（cmd 的管道靠它）。管道的验收（Codex T-226）：外面的标准输入给空的，左边先输出 b 再输出 a，
    整条命令的输出要正好是 a、b，两边都正常退出；同样的输入直接喂 sort 做对照。
    起始环境变量（`PATH`、`SystemRoot` 这些从哪来）和电脑名是「系统怎么搭起来」的事，做之前写 ADR。下一轮是底座定型轮（T-224 两处 + 出第四十一批题），再一轮主线。
  - **性能什么时候做**（ADR 0208「后来」）：某一层比 Wine 慢，或者占到帧时间 1% 以上才做。便宜的调用已经和 Wine 打平。
    `counter()` 比系统时间的钟贵 8 纳秒，不单开一轮，顺手时最多一刻钟比 `mach_absolute_time`、`clock_gettime_nsec_np(CLOCK_UPTIME_RAW)`；
    量一小段：`cargo test --release --target x86_64-apple-darwin -p base-host --lib per_call_pieces -- --ignored --nocapture`；
    改了要用 `python3 -I tools/base-bench/compare.py <改以前> <改以后> <rt-0012 的 ntdll.dll> 7 <结果文件夹>` 比，变慢就退回。
  - 主线轮（2026-12-13）：B114 查清了，Wine 会话里那 3% CPU 全是手柄驱动的 SDL 线程在轮询（关掉 SDL 降到 0），产品默认不动，
    改法等下一版运行时 k8 和 IME 的补丁一起做（BACKLOG B114）。用户又要「界面多语言可替换」（ADR 0213）：**下一个主线轮做 B116**，
    先在 Mac App 里建语言文件这一层。接着的底座定型轮出了第四十一批题（见下）。
  - 修了 Codex T-224 审出的几处（子进程收尾，ADR 0211「后来」）：交回了退出码以后迟到的结束请求答 C000010A、不盖掉它；
    Mac 进程先等不收、收和定退出码在状态锁里，结束请求不会把信号发给拿到旧进程号的别人；一直等的看到子进程都没了时世代已经变了，会再看一次；
    挂着就结束的子进程放掉放行用的通道；命名管道两端建好就设关闭标志。整卷照旧 1424 / 1430，没有一道变错。
  - **第四十一批题**（2026-12-13，底座定型轮；照 Codex T-225 的题稿，代码自己写，`tools/nt-answers/q_listdir.h`）：
    列文件夹 8 道（`NtQueryDirectoryFile` 第 63、12 类：一次一条和一次多条、缓冲区正好够和差两个字节、换条件重来、没匹配到、列到头），
    文件的标准信息 3 道（`NtQueryInformationFile` 第 5 类：文件、文件夹、管道）。两台真 Windows 的 64、32 位四份答案一样。
    和 Wine k7 不一样的 5 道：缓冲区不够（80000005，只抄进放得下的部分）以后，**下一次查还是这一条**，Wine 把它跳过了
    （`c63_one_short`、`c63_next_short`，程序换大缓冲区重查时在 Wine 上会少一个文件）；第 5 类 Windows 写满 24 个字节、补齐的 2 个是 0，
    Wine 只写 22 个；`CreatePipe` 的管道 Windows 答「待删」、分配量 0x2000。整卷 **1424 / 1470**、补丁版 1430 / 1470，按调用 40 / 48
    （新题底座都答 C0000002，没有一道原来对的变错）。顾问在一台 Windows 11 桌面机（普通用户）上 64、32 位各跑两遍，1439 / 1437 道全和服务器的一样。
  - **第 5 类做了文件和文件夹**（2026-12-13，底座定型轮）：`Storage::standard`，24 个字节写满、补齐的是 0；文件的分配量是 Mac 上真占的块
    （st_blocks × 512，APFS 按 4 KB 分），链接数照实；文件夹分配量、文件尾 0，1 个链接；打开着的都不待删。查、设共用的先后不变，
    每类要多少字节由调用自己说（查：位置 8、标准 24；设：位置 8）。整卷 **1426 / 1470**、补丁版 1432 / 1470，`NtQueryInformationFile` 19 / 20，
    没有一道原来对的变错。**管道那道没做**：只有一个数据点（CreatePipe 不给大小时 0x2000、待删），猜是两个配额加起来，
    等第四十二批（Codex T-228 的 3 道不等配额题）答了再定。
  - **列文件夹做了**（2026-12-13，底座定型轮，`base/crates/nt/src/listing.rs`）：第 63、12 类；每个文件夹句柄记着查找条件和列到哪，
    第一次（或重来）时读一遍 Mac 文件夹（`fdopendir` + `fstatat`），按条件筛、按大写后的名字排好，`.`、`..` 放最前（没问过）；
    缓冲区不够时写放得下的部分、答 80000005、这一条留着；多条 8 字节对齐；第一次一个都没有 C000000F，之后 80000006。
    `*`、`?` 不分大小写，DOS 的 `<`、`>`、`"` 没做。整卷 **1434 / 1470**、补丁版 1440，按调用 **41 / 48**，列文件夹 8 道全对，没有一道原来对的变错。
    实际效果：Wine 自带的 `cmd /c dir /b` 在底座上按名字列出文件夹（不要探路分支的临时补丁）；不带 /b 的 `dir` 还缺卷信息
    （`NtDeviceIoControlFile`）和 `NtQueryDefaultLocale`。题测试的单题版借 Mac 的 printf，`%lx` 会读 64 位，q_listdir.h 改成显式 64 位，打出来的字不变。
  - **顾问审 77d5fa0 改了两处**（2026-12-13，插队）：盘的根不交 `.`、`..`（顾问在一台 Windows 11 桌面机上看 `dir /a C:\` 没有、`dir /a C:\Windows` 有；根上的 `..` 在 Mac 上是环境外面的文件夹，原来会把它的时间、编号交给程序）；查找条件照文档「FsRtlIsNameInExpression」认 `<`、`>`、`"` 三个 DOS 通配符（借来的 kernelbase 把 `*.*` 换成 `*"*`，对接：Wine `dlls/kernelbase/file.c` 的 `fixup_mask`），`dir /b *.*`、`for %f in (*.*)` 现在列得出没扩展名的文件，`*.`、`a??.txt` 也照文档。分数没变（1434 / 1440），没有一道变错。挂上的文件夹（`C:\windows\system32`）的 `..` 还是 Mac 那边的上一层，没问过、先不管。要真 Windows 答的加进第四十三批（Codex T-232）：根有没有 `.`、`..`，NT 这层 `*.*` 对没扩展名的文件和文件夹、`<`、`>`、`"` 各一次。
  - **第四十二批出了、答了**（2026-12-13，底座定型轮，照 Codex T-228 的题稿、代码自己写）：6 道，四台一样。
    `CreateProcess/stdio_roundtrip`、`stdio_empty`、`stdio_hold`：三根匿名管道只把交给子进程的三端设成可继承，`STARTF_USESTDHANDLES`；
    子进程的三个标准句柄就是父进程放进去的那三个号码，读到头是失败且 `ERROR_BROKEN_PIPE`，父进程留着写端时输出还连着（`PeekNamedPipe` 不会等）。
    真 Windows 和 Wine k7 一模一样；底座答 `exit=3b000c00`（子进程拿到的不是那三个号码，什么也没读到）。
    `NtQueryInformationFile/standard_quota_13`、`_31`、`_12`：两头的分配量都是**进来和出去两个配额之和**（交换不变、改总量跟着变），
    读的一头文件尾是管道里现有的字节数、写的一头是 0，**两头都答待删**，链接数 1，补齐的是 0。Wine 的和对，只是待删答 0、补齐没写。
    四份事件继承题没出：旧的 `inherit_on`、`inherit_off` 已经用 CompareObjectHandles 问过同一个对象传没传过去。
    考卷 1476 道，底座照旧 1434、补丁版 1440，没有一道变错。
  - **管道的第 5 类做了**（2026-12-13，底座定型轮）：`NtCreateNamedPipeFile` 记下进来、出去两个配额，建的一头和打开的一头
    都拿着它们的和（规矩在 `base_nt::pipe::standard`）；文件尾是这一头现在能读的字节数（Mac 上 FIONREAD）；1 个链接、待删、不是文件夹。
    题测试里替 CreatePipe 的那一段原来直接建一对套接字、不经底座，改成照借来的 kernelbase 那样调底座的 `NtCreateNamedPipeFile`
    （两个配额都 4096）和 `NtOpenFile`。先写的两道测试先编译不过，故意把待删改成假会被拦住。
    整卷 **1438 / 1476**、补丁版 1444，按调用 **42 / 48**（NtQueryInformationFile 全对了），变了的只有这 4 道。配额是 0 或不整的时候怎么答还没问。
    **探路轮量过窗口这堵墙了**（第三轮探路，下面「探路记录」），定了 [ADR 0214](adr/0214-own-window-layer.md)：自己写窗口层。原来的计划：量窗口这堵墙。最小的开窗程序（notepad，加一个只开窗、建 D3D11 设备的自编小程序）从启动到出窗口要哪些 win32u 调用、各多少次；比三条路：自己在 AppKit 上写窗口层、只实现 Wine 内部协议里窗口相关的一小部分让 Wine 的 win32u 和 winemac.drv 原样跑（对接）、先后者出窗口再一块块换成前者；各估工作量、层数、性能代价，定了写 ADR。
    Codex T-233 已交静态推算（只读 Wine 源码，没跑 Windows）：一个普通顶层窗口到第一次显示约 15 次跨进程请求、连销毁约 22 次，
    另有冷启动、内建窗口类、焦点、绘制、消息循环；DXMT 新设备多 3+2 个工作线程。探路先在 k7 上用 `WINEDEBUG=+server` 数真的。
    **主线轮做过了**（2026-12-13）：收了 Codex T-235 的语言文件 7 处，`main.swift` 搬了 24 个键、剩 52 处（ADR 0213「后来」）。下一个主线轮先搬完它，再按 BACKLOG 往下。
    **底座定型轮做过了**（2026-12-13）：标准输入输出和能继承的文件、管道句柄交给子进程，号码不变（ADR 0211「后来」）。
    整卷 **1441 / 1476**、补丁版 **1447**，按调用 42 / 48，变的只有第四十二批的 3 道。cmd 的 `echo zz| sort` 通了，
    但 10 次里有 1 次丢输出：`NtWaitForMultipleObjects` 还没做，cmd 不等管道里的进程就退出。
    **第四十五批题出过了**（2026-12-13，底座定型轮）：同时等几个对象，`tools/nt-answers/q_waitmany.h` 39 道（任意一个、全都要、自动重置的拿走几个、
    64 和 65 个、0 个、空表、方式不认识、坏句柄、同一个句柄或同一个对象两次、伪句柄、结束了的线程、另一条线程隔 30 毫秒触发、经 kernel32 的）。
    两台真 Windows 64、32 位四份一模一样：等的方式 0 是全都要、1 是任意一个（和 Wine 的头文件一样）；任意一个答触发的号，几个都触发答最小的；
    全都要的没全触发时自动重置的一个也不拿；0 个和 65 个答 C00000EF；方式不认识答 C00000F1（Wine 答 0）；全都要时同一个句柄或同一个对象出现两次
    答 C0000030（Wine 照样等）；任意一个时可以；伪句柄（当前进程、线程）答 C0000008；坏句柄、空句柄先报 C0000008，不管前面有没有触发的。
    Wine k7 这一组 36 / 39。整卷 **1442 / 1515**、补丁版 **1448**，按调用 **42 / 49**（新加的这种调用 1 / 39：65 个那道 kernelbase 自己先挡了）。
    **探路轮做过了**（第四轮，下面「探路记录」）：GitHub 上的真 Windows 能开窗口、答窗口题，建、显示、画、改大小、销毁五段两台一模一样。
    **主线轮做过了**（2026-12-13）：`main.swift` 的界面文字搬完（54 个键配英文，ADR 0213「后来」第三轮）。
    **底座定型轮做过了**（2026-12-13）：`NtWaitForMultipleObjects` 照第四十五批做了（ADR 0179「后来」），39 道和真 Windows 一模一样。
    整卷 **1480 / 1515**、补丁版 **1486**，按调用 **43 / 49**，变的只有这 38 道；cmd 的管道写进文件 100 / 100 都有输出（以前 10 次丢 1 次）。
    **第四十四批题出过了**（2026-12-13，底座定型轮）：起始环境，`tools/nt-answers/q_env.h` 29 道，题名在 `CreateProcess/env_` 下
    （照 Codex T-237 的思路自己写；默认环境改用 CreateEnvironmentBlock 不继承地问，和谁启动探针无关）。两台真 Windows 64、32 位四份一模一样：
    默认环境 34 个名字里只有 PROCESSOR_ARCHITEW6432 没有，SystemRoot、windir 是 `C:\Windows`，PATH 依次有 system32、Windows、Wbem、
    WindowsPowerShell\v1.0、OpenSSH，块没排序、没有隐藏项；32 位进程自己的 PROCESSOR_ARCHITECTURE 是 x86、PROCESSOR_ARCHITEW6432 是 AMD64、
    ProgramFiles 是 `(x86)` 那个（默认环境里 32 位也一样被改写）。给子进程的：不给就一字不差是父进程的；给了一块就原样到，
    不添、不删、不排序，`=C:` 也照样到；空块能开、子进程里一项都没有；ANSI 的换成一样的 Unicode。
    Wine k7 会往子进程里加 10 项（给 4 项看到 14 项）、默认环境没有 PUBLIC、DriverData、PSModulePath。
    底座：默认环境建不出来（userenv 答 109），自己的环境只有 PROCESSOR_ARCHITECTURE，给子进程的块多 1 项。
    整卷 **1483 / 1544**、补丁版 **1489**，按调用 43 / 49，原来的题一道没变。`env_default_user` 的 temp=0 是 GitHub 机器的设置
    （TEMP 不在 LOCALAPPDATA\Temp），底座不追它。
    **探路轮做过了**（第五轮，ADR 0214「后来」）：底座从 ntdll.dll 旁边的 win32u.dll 读出窗口调用的编号对名字，没做的每种说一次名字，
    两张表都没有的编号也说。window.c 要 21 种、notepad 22 种、整卷每个进程都要 2 种，合起来 31 种；最先要接的是每个进程都调的
    `NtUserInitializeClientPfnArrays`、`NtUserGetSystemDpiForProcess`。整卷分数不变。Codex T-241 的表用来对一遍。
    主线轮做过了：访达里 8 个文件类型名进了 `InfoPlist.strings`（ADR 0213「后来」第四轮），下一个主线轮搬 CLI 的输出。
    **起始环境做过了**（定型轮，[ADR 0215](adr/0215-first-process-environment.md)）：底座从 Mac 这边开的第一个进程照真 Windows 的默认环境起，
    33 个名字、按名字排（补题 7 道量了 PATHEXT、次序、和系统信息对不对得上，四份一模一样），用户名固定是 Keainie，电脑名每个环境第一次起时生成一个 DESKTOP-XXXXXXX 存下来（顾问提醒局域网里会撞名），
    C: 盘上先建好 TEMP、用户文件夹这些。cmd 的 `set` 看得到整套，`cd /d %TEMP%`、`where cmd` 都行。
    整卷 **1486 / 1551**（新题之前 1483 → 1486 / 1544，变的只有 env_self 的 3 道）、补丁版 **1492**，按调用 43 / 49。
    新加的 7 道补题问的是 `CreateEnvironmentBlock`，底座上它出错 109（userenv 要读注册表），等做注册表时接。
    子进程多一项 `PROCESSOR_ARCHITECTURE` 是借来的 ntdll.dll 补的，记进困难地图。
    **「全都要」改好了**（定型轮，ADR 0179「后来」）：每个事件一把小锁，全都要的按地址排好一把把锁上、一起看一起拿，不再放回去
    （新测试里旧的 2 万次放回去 7800～9100 次，新的 0 次）；补题两道（全都要不先占着、反序 500 轮），真 Windows 四份和底座一样。
    整卷 **1488 / 1553**、补丁版 **1494**，按调用 43 / 49；cmd 管道写文件 50 / 50。互斥体、信号量以后也走 `Event::take_together` 这条路。
    **第六轮探路做过了**（ADR 0214「后来」）：接上每个进程都调的 `NtUserInitializeClientPfnArrays`（回调表记下来）、
    `NtUserGetSystemDpiForProcess`（答 96）。window.c 没做的窗口调用 21 → 19 种，下一个是窗口站、桌面、对象信息；
    notepad 最先缺 ntdll 的 `NtAddAtom`（全局原子），再是建位图、画刷。
    **主线轮做过了**（ADR 0213 第五轮）：CLI 的语言层建好（`crates/keainie/src/texts.rs`，和 App 同一份文件），`disc.rs` 搬完。
    **顾问审 f36997b 的一处改了**：电脑名、C: 盘从会被系统清掉的临时文件夹挪到 `~/.keainie/base`（`KEAINIE_HOME` 跟着走，ADR 0215「后来」）。
    **Codex T-242 审出的一处改了**：自动重置事件的触发也在它的锁里改（全都要复原到一半时触发会看到 01、还会丢，ADR 0179「后来」）。
    **信号量做过了**（定型轮，[ADR 0216](adr/0216-semaphores-and-mutexes.md)）：第四十六批 50 道（`q_sync.h`，Codex T-240 的题稿），
    真 Windows 四份一模一样。底座有了 `NtCreateSemaphore`、`NtReleaseSemaphore`、`NtQuerySemaphore`，有名字的和事件同一个名字空间；
    一起拿的规矩不分类型（`base_nt::take_together` 收 `Taken`）。放 0 个、-1 个真 Windows 答 C000000D（Wine 不对）。
    整卷 **1510 / 1603**、补丁版 **1516**，按调用 44 / 55，原来的题一道没变。
    第一次交卷卡到作业超时、什么都没拿到：收尾「放到放不动为止」在真 Windows 上停不下来；现在最多放 8 次，workflow 每遍限时 4 分钟。
    **互斥体做过了**（定型轮，ADR 0216）：拥有者、递归、被放弃（线程结束时 `Thread::exit` 先放弃它拥有的），加进 `Taken` 一起拿。
    第四十六批 50 道底座单问和真 Windows 一字不差。整卷 **1538 / 1603**、补丁版 **1544**，按调用 **49 / 55**；cmd 管道写文件 50 / 50。
    **第七轮探路做过了**（ADR 0214「后来」）：接上窗口站、桌面、对象信息（WinSta0、Default、看得见，和真 Windows 的窗口题一样），
    window.c 没做的调用 23 → 20 种，下一个是 `NtUserCallOneParam`（子号 9 系统指标，屏幕还答成 C0000002 当成的数）。整卷 1538 / 1603 不变。
    主线轮（第六轮界面文字）做完了：CLI 和 App 挑语言、读语言文件的规矩照 Codex T-245 对齐（ADR 0213「后来」第六轮）。
    **原子定型轮做完了（ADR 0217）**：`NtAddAtom`、`NtFindAtom`、`NtDeleteAtom`、`NtQueryInformationAtom`，第四十八批 59 道（`q_atom.h`）全对。
    整卷 **1619 / 1684**（2026-12-14 共享页时间的 5 道进卷以后，ADR 0231；以前 1614 / 1679）、补丁版 **1620**，按调用 **55 / 61**；记事本缺的调用 23 → 22 种，下一个是 `NtGdiCreateBitmap`、`NtGdiCreatePatternBrushInternal`。
    原子表先放在进程里（子进程看不到父进程加的）。题里 GlobalAtom/ 问 Win32 那一层，计分单算一项。
    **查信号量、互斥体计数上锁做完了**（ADR 0216「后来」，Codex T-248）：全都要拿到一半时别的线程查计数不会再看到 01（1497、1485 轮 → 0 轮）。
    T-248 另一条（任一等待先放首后放尾、可能取到尾留下首）要真 Windows 才能定，先不改。
    **系统指标探路做完了（ADR 0218）**：GetSystemMetrics 0～99 号，和机器无关的照真 Windows（2022、2025 一样的），屏幕有关的照 Mac 的显示器
    （CoreGraphics，用到时才打开，单位是点、配 DPI 96）。Wine 私有的子号集中进 `crates/host/src/wine.rs`（注明 CrossOver 26.3.0），
    启动时核 win32u 调用表的指纹（`0x092126b178b3e539`，对不上就不答这些子号）；题问 user32 那一层。window.c 的 `Window/pump` 改成注册消息打 `reg`，
    真 Windows 两遍一样了。记事本的 `NtUserCallOneParam` 从整个没做变成只差 GetSysColor（子号 6）。整卷不变（这批题不算分）。
    **主线轮（第七轮界面文字）做完了**：屏幕锁着、候选窗口那项送不了按键，按命令搬 CLI 的第一批是安装后建启动器（`post_install.rs` 12 处，ADR 0213「后来」第七轮）。
    **放掉的地址留在底座手里做完了**（定型轮，[ADR 0219](adr/0219-freed-addresses-stay-with-the-base.md)，顾问的建议）：低 8 GB 以外放掉的盖成占位、
    记在 `Space` 的 `spare`，程序再要同一个地址、不指定地址的再要都先用它。新测试 `freed_space.rs` 200 轮 149 → 0 轮要不回；
    `questions` 改前改后各 200 次见 ADR 0219「量」。另：核对借来的 Wine 也比版本串了（ADR 0218「后来」，顾问审出来的）。
    Codex T-250 审原子（桥上 `研究成果/Codex/成品/T-250/`）：引用数 u16 到 65,535 不再涨、加照样答成功，删一次少一份；
    `no_nul_room` 查的是原长的位置。之后一个原子小轮：在 GitHub 的真 Windows 上问到头的行为（拒绝还是照加），再改；补截断位、长名读回的题。
    **系统颜色做完了**（定型轮，[ADR 0220](adr/0220-system-colors.md)）：GetSysColor（子号 6）照真 Windows 两版答，强调色（13、29 号）照 2025；
    记事本缺的调用里 `NtUserCallOneParam` 整个没了。画刷、画笔（子号 7、8）等 GDI 对象。
    **原子的引用数到头做完了**（定型轮，[ADR 0221](adr/0221-atoms-pinned-at-the-limit.md)，Codex T-250 审出来的）：真 Windows 加到第 65,536 次就钉住
    （引用数 ffff、标志 1，删都答 40000019、一直在），底座照改；截短取双数、截断处写 0 本来就对。新题 17 道进整卷。
    另记：32 位 2022 的 `NtMapViewOfSection/image_other_bits` 两次问答得不一样（00000000、40000003，映像有时没放在自己的地址上），
    答案文件留着原来的；以后比答案时这道要认两个都对。
    顾问审 e2072b3（ADR 0219「后来」）攒下的定型活：一部分留着的先还再要有空档（只向 Mac 要缺的那几段再整段盖）、MEM_TOP_DOWN 从高往低挑留着的；
    题 `NtMapViewOfSection/image_other_bits` 不确定（首选基址那时被没被占），题里先确认首选基址是空的再问。
    **GDI 前一半探路做完了**（[ADR 0222](adr/0222-gdi-first-half-map.md)）：window.c 加了 32 道（库存对象、系统颜色画刷、屏幕和窗口的 DC、BeginPaint、FillRect），
    真 Windows 两版一样；底座上 GetStockObject 就崩（PEB 里没有 GDI 对象表），建窗口那一串也全没做。
    主线轮做完了：archive.rs、steam.rs 的界面文字搬进语言文件（48 个键，ADR 0213 第八轮），检查也改成扫完整个生产代码。
    **定型轮 ① 做完了**（[ADR 0223](adr/0223-hold-partly-spare-ranges.md)）：一部分留着的地址整段占下来（只向 Mac 要缺的几段，不再先还再要），
    MEM_TOP_DOWN 从留着的里挑最高的；32 位 `image_other_bits` 的题改成不带 DYNAMICBASE、放在空着的地方。整卷 1614 / 1679 不变。
    **定型轮 ② 做完了**（[ADR 0224](adr/0224-gdi-table-and-stock-objects.md)）：GDI 对象表（布局进 `wine.rs`、受版本核对管）、
    库存对象 0～19、默认位图、系统颜色画刷照真 Windows 答，删了照样在；GetStockObject(20)、(21) 是借来的 gdi32 自己答的，改不了。
    底座上 window.exe 窗口题对上 130 → 158，往下到屏幕的 DC（NtUserGetDCEx）和建窗口那一串。整卷 1614 / 1679 不变。
    **探路轮做完了**（[ADR 0225](adr/0225-window-chain-map.md)）：没做的窗口调用答 C0000002，被 RegisterClassExW、CreateWindowExW 当成了原子和窗口句柄
    （register、created 两道是假的对上，实际 156），接着拿假句柄用就崩；窗口过程要底座在系统调用里反过来调用程序（用户态回调），底座还没有。
    先后：没做的窗口调用答失败的值 → 用户态回调 → 窗口类（先问真 Windows）→ 看不见的窗口 → 显示和消息 → 屏幕的 DC 和画。
    **主线轮做完了**（ADR 0213 第九轮）：launcher.rs、diagnose.rs 搬进语言文件（62 个键），检查也扫跨行的原样字串了。下一个主线轮搬 doctor.rs（63 行）。
    **定型轮 ③ 做完了**（[ADR 0226](adr/0226-missing-window-calls-answer-failure.md)）：没做的窗口调用答 0（答状态码的 56 个照旧，名单进 `wine.rs`），
    window.exe 不崩了，在注册类失败处正常退出；窗口题 158 → 156（去掉 2 道假的），整卷 1614 / 1679 不变。
    **探路轮做完了**（[ADR 0227](adr/0227-window-classes-map.md)）：窗口类 31 道问了真 Windows，两版一样、Wine 也一样，答案进 `tools/nt-answers/window/`；底座对上 4 道（碰巧）。
    **定型轮 ④ 做完了**（[ADR 0228](adr/0228-window-classes.md)）：先按顾问提醒补问 7 道，类的原子在窗口系统自己那张表里（和注册的窗口消息、剪贴板格式共用，
    不在全局原子表）；做了窗口类表和 6 个调用，错误码写进 TEB。类的题 38 道对 37 道（差系统的 Button），注册类成功，停在建窗口；窗口题 194 / 212，整卷 1614 / 1679 不变。
    **主线轮做完了**（ADR 0213 第十轮）：doctor.rs 搬进语言文件（68 个键），zh 和原来一字不差、en 全英文；CLI 还剩 mcp 85、open 113、main 116。
    **定型轮 ⑤ 做完了**（[ADR 0229](adr/0229-user-callbacks.md)）：用户态回调。照 Wine 的 ntdll 在程序的栈上摆头、从 KiUserCallbackDispatcher 开始执行，
    回调里能再进系统调用、能套着开，NtCallbackReturn 带着数据跳回开它的那一层（`base_host::callback::user_callback`，开之前要放掉所有的锁）。
    顺带改了类题里 3 处恒假的比较（Codex T-256），真 Windows 两版一样。新测试 6 道；window.exe 不变（窗口题 194 / 212，类 37 / 38），整卷 1614 / 1679 不变。
    **定型轮 ⑥ 做完了**（[ADR 0230](adr/0230-create-hidden-window.md)）：窗口表、NtUserCreateWindowEx（照真 Windows 发 0024 0081 0083 0001）、
    DefWindowProc 的 NCCREATE、NCCALCSIZE（照文档的边框指标，304×201 和真 Windows 一样）、NtUserCallHwnd / CallHwndParam 的几个子号。
    window.exe 上建窗口的三道题和真 Windows 一字不差，窗口题 194 / 212 → 197 / 217。往下卡在消息循环：共享数据页里的时间不走，GetTickCount 不动，转不出来。
    **共享数据页的时间走起来了**（[ADR 0231](adr/0231-shared-data-time.md)）：同一块内存放两处，先写 High2、再 Low、最后 High1（顾问提醒，测试压过并发读），
    kqueue 周期定时器加 NOTE_CRITICAL 每 15.625 毫秒写一次（实测每步 15.4～15.9 毫秒；thread::sleep 平均要 21.5 毫秒），闲着时约 0.2% 一个核。
    整卷加 5 道 SharedTime（真 Windows 两版一样），1619 / 1684、按调用 55 / 61。window.exe 跑过消息循环，0.33 秒答完，窗口题 198 / 225。
    主线轮（第十一轮界面文字）做完了：mcp.rs 搬进语言文件（ADR 0213 第十一轮），给 AI 助手看的 38 个键只用随包的那份；扫法改成逐字跟着引号走。
    **回调里结束线程收好了**（[ADR 0232](adr/0232-ending-a-thread-inside-a-callback.md)，Codex T-260）：开回调的各层收到 STATUS_THREAD_IS_TERMINATING 照常回来、
    放掉拿着的东西，最外面那次系统调用回答完再结束；机器帧的 rip 照 Wine 填 0x14。普通系统调用照旧回到 0x1f：改了每次慢 4～5 纳秒（28 → 32～34），退回。分数不变。
    **窗口显示出来了**（[ADR 0233](adr/0233-showing-a-window.md)）：ShowWindow 照真 Windows 的 17 条消息（先给 window.c 加了每段的细节行、问过两版），
    前台、活动窗口、焦点，UpdateWindow 发 WM_PAINT。窗口题 198 / 225 → 201 / 225（加细节行 203 / 231），整卷不变。
    **顾问 2026-12-14 的方向（收下，改了次序）**：窗口还只在底座的表里，屏幕上什么也没有；ADR 0214「后来」那两条（第一关照游戏排、尽早读 DXMT 的
    winemetal 定对接）还没动。目标改成：自己编的 D3D11 小程序在底座上经 DXMT 画出三角形。窗口消息的细节先够三角形用就停，剩下的画出来以后再补。
    **探路轮做过了**（[ADR 0234](adr/0234-handing-windows-to-dxmt.md)）：DXMT 要底座给 Wine 的 unix 库（NtQueryVirtualMemory 1000 类、按句柄调 .so 的表，
    winemetal.so 装时要的 `@rpath/ntdll.so`、`@rpath/winemac.so` 先装底座的替身就行）、自己导出的 `macdrv_functions` 表、窗口客户区的 NSView。
    线程照 Wine 摆：Mac 主线程只跑 AppKit，Windows 主线程另开（甲乙两种量过）。三角形题 `tools/nt-answers/triangle.c` 在 Wine k7 + DXMT 上画对了
    （`WINEDLLPATH_PREPEND=~/.keainie/components/keainie-dxmt-v0.81-k1 WINEDLLOVERRIDES="d3d11,dxgi=b"`）；在底座上进 main 以前就退了（0xC0000142，dll 初始化失败）。
    **主线轮做过了**（ADR 0213 第十二轮）：`MOVED` 按路径列、每个都要真有；open.rs 搬了 116 个键，中文输出一字不差。下一个主线轮搬 main.rs。
    **unix 库接上了**（[ADR 0235](adr/0235-unix-libraries-of-other-dlls.md)，这一组底座 3 轮的第一轮）：1000 类照 Wine 答、unix 调用照表调，
    替身 `ntdll.so`（只有 NtSetEvent，转回底座）、`winemac.so`（空的）由 build.rs 编；只许系统库和替身跟着装，运行时自己的 unix 库不装。
    三角形题在底座上（旁边放 DXMT 的 d3d11.dll、dxgi.dll、winemetal.dll 的符号链接，不用别的开关）进了 main，DXMT 用 Metal 建好设备，
    建交换链时停：`GetWindowThreadProcessId` 底座答 0、不写进程号（NtUserCallHwndParam 的 GetWindowThread 子号没做），`Triangle/device 80004005`。整卷、窗口题不变。
    **窗口是谁的也做了**（[ADR 0236](adr/0236-whose-window.md)，这一组底座 3 轮的第二轮）：窗口题加了 GetWindowThreadProcessId 两问，
    真 Windows 两版一样；底座照答 NtUserCallHwndParam 的 17 号。窗口题 205 / 234（销毁那一问等做 DestroyWindow），整卷不变。
    三角形过了交换链的进程检查，停在 DXMT 要 Mac 的视图：「Failed to create metal view」（winemetal 的 unix 那一侧经 dlsym 找 `macdrv_functions`）。
    **线程摆好了**（[ADR 0237](adr/0237-mac-main-thread-for-mac.md)，这一组底座 3 轮的第三轮）：Windows 的主线程另开一条 Mac 线程（QoS 照主线程的给），
    Mac 的主线程等着做 `main_thread::on_main` 交来的事，头一回有事才装 CoreFoundation、转 run loop。启动、系统调用、窗口题、整卷都不变。
    主线一轮搬了 main.rs 的文字（ADR 0213 第十三轮）：157 个新键、172 处 `tr!`，41 条命令的中文输出和改之前一字不差，App 哪种语言的「错误：」开头都去得掉。
    下一个主线轮搬 `diagnose/` 的两个文件（T-264 的 `diagnose.tsv`）。
    **真窗口有了**（[ADR 0238](adr/0238-real-mac-window-for-dxmt.md)，新一组底座 3 轮的第一轮）：顶层窗口在 Mac 主线程上建 NSWindow 加客户区视图（有人要时才建），可执行文件导出 `macdrv_functions`，只填 DXMT 用的 5 项；先认 winemetal.so 的 LC_UUID，对过布局的两版 v0.81 才给表（顾问提醒）。三角形题过了建 Metal 视图，设备和交换链都建好，停在编着色器：Wine 的 d3dcompiler_47.dll 导入 wined3d.dll，wined3d 要它的 unix 那一半，底座不装运行时自己的 unix 库。
    **三角形画出来了**（[ADR 0239](adr/0239-triangle-drawn-on-the-base.md)，这一组底座 3 轮的第二轮）：triangle.c 有编好的着色器就直接用（Wine k7 上 `--save-shaders` 写出来、进了仓库），底座上 12 行和 Wine k7 一字不差，读回的像素对。
    **消息队列有了投递的一半**（[ADR 0240](adr/0240-message-queue-and-real-windows-triangle.md)，这一组第三轮）：PostMessage、PeekMessage、GetMessage、PostQuitMessage、GetQueueStatus；窗口题加了消息队列九行（Codex T-269，真 Windows 两版全是 1），底座对 3 行，窗口题 208 / 241；三角形加了 WARP 跑法，真 Windows 两版和底座一字不差；空队列 PeekMessage 底座 73 纳秒、Wine k7 299。
    **下一组底座**：消息队列的另一半。1）跨线程 SendMessage（同步发来的在 Peek、Get 里先处理，`send_order_*`）；2）SetTimer、KillTimer、WM_TIMER 和 WM_PAINT 排在投递的后面、ValidateRect（`priority_*`，做完 `queue_quit` 也跑得到）；3）取 Mac 窗口自己的事件（等 Codex T-271），三角形停留模式窗口不转圈；顺带 ShowWindow 不激活的命令 Mac 窗口不抢前台。
    之后：DestroyWindow（拆 Mac 那一半，Codex T-266 的表）→ GDI（别的窗口上 Mac 屏幕）、DC、改大小。计时精度（NtSetTimerResolution）等问过真 Windows 再做。
    底座那一轮的第一条命令：`grep -n "MESSAGE_CALL_\|fn message_call" base/crates/host/src/wine.rs base/crates/host/src/calls.rs | head -20`（跨线程 SendMessage 从 NtUserMessageCall 的子号进来）。
    **头一回跑别人写的程序**（[ADR 0241](adr/0241-first-real-programs-lua-sqlite.md)，用户点名插队）：Lua 5.5.1、SQLite 3.55.0 从官网下载、核对校验值、用 mingw 编（`tools/real-programs/build.sh`），`run.sh` 一行一题、`score.sh` 和真 Windows 比。Lua 在底座上全过：版本、算术、文件读写改名删除，官方测试 30 个文件 29 个走完，剩下的 files.lua 和 Wine 一样停在第 377 行（Wine 的 msvcrt.dll 的事，困难地图）。为它补了：栈最下面 64 KB 以上建线程时就提交（Rosetta 碰到 push 中途缺页交不出异常，Lua 递归深的 4 个文件以前进程直接退出）、NtQueryFullAttributesFile、按句柄查基本信息（第 4 类）、改名（第 10 类，新题 23 道，对 22 道）、在底座 C 盘里跑的当前文件夹写成 `C:\…`。整卷 1619 → 1623 / 1684、按调用 55 → 56 / 61，加上新题 1645 / 1707、56 / 62。**真程序 32 / 47**（真 Windows 两版一字不差的 47 行，`tools/real-programs/windows/`）。SQLite 打开了库，停在锁文件（NtLockFile）。Lua 的计算类测试底座和 Wine 一样快（同一套 Rosetta 翻译的代码）。
    主线一轮搬了 `diagnose/` 两个文件的文字（ADR 0213 第十四轮）：15 个键，命令行 crate 全搬完，中文输出一字不差、英文里没有中文了；下一个主线轮搬 `keainie_core`（Codex T-270 的表）。
    **SQLite 跑起来了**（[ADR 0242](adr/0242-file-locks-for-sqlite.md)，新一组底座 3 轮的第一轮）：文件锁（NtLockFile、NtUnlockFile）和写到盘上（NtFlushBuffersFile）。先出 68 道题问真 Windows（`q_lock.h`，两版、64 和 32 位一字不差；Wine k7 锁题 60 道里 54 道不一样），规矩放在 `base_nt::lock`，两个进程之间用 Mac 的 OFD 锁（`F_OFD_SETLK`，跟着打开的文件走，顾问以为 macOS 没有，更正了），写到盘上用 `F_FULLFSYNC`。底座 64 / 68：差另一个进程锁住时的读写 3 道（每次读写都问 Mac 要多 300 纳秒，没做），锁时给 NULL 的 IO_STATUS_BLOCK 1 道（借来的 kernelbase 就这么调，有意不照真 Windows）。整卷 1709 / 1775、按调用 58 / 65（老题 1645 不变）。**真程序 32 → 39 / 47**：SQLite 建表、两万行、索引、改、删、完整性、换 WAL 都和真 Windows 一字不差，停在 WAL 下头一回写要改文件尾（NtSetInformationFile 第 20 类）。
    **SQLite 全对了**（[ADR 0243](adr/0243-file-end-and-allocation.md)，这一组第二轮）：改文件尾（第 20 类）、分配量（第 19 类）。先问真 Windows 28 道（`q_eof.h`，两版、64 和 32 位一字不差；Wine k7 18 道不一样），底座全对：变长补 0、位置不动，负的和比 16 TB 大的 C000000D，要写数据的权限，有 section 的文件不许截短（C0000243，这个进程里的 section 记在 `files::MAPPED`），分配量按盘的块大小取整、比文件尾小才截。整卷 1737 / 1803、按调用 58 / 65。**真程序 46 / 47**：SQLite 14 行全对（WAL、检查点、VACUUM、退出码 0），只剩 Lua 的 files.lua（Wine 的 msvcrt.dll）。补了两道题下次问：截在视图以外行不行、变长超过盘上剩的答什么。
    **几个底座进程之间看得见了**（[ADR 0244](adr/0244-shared-table-between-base-processes.md)，这一组第三轮）：一张几个进程共用的表（`KEAINIE_HOME/base/shared-table-1`，mmap 共享，`base/crates/host/src/shared.rs`；起初放在 Mac 的临时文件夹，顾问指出系统会定期清，挪了）。进程槽用 OFD 锁占（进程没了 Mac 自己放，被 kill -9 的不用谁收尾，不靠进程号），锁的提示按桶每进程一位（读写时有别人的位才问 F_OFD_GETLK），section 按文件记哪些槽有。先问真 Windows 15 道（`q_xproc.h` 子进程拿着锁、不许共享地开着、映射着被结束前后各试一次，`q_shm.h` 映射文件共享 9 道是 Codex T-277 写的，再加 ADR 0243 补的 3 道），底座对 12 道；`NtLockFile/other_process_*` 3 道对了，整卷 1752 / 1818、按调用 56 / 66（两种调用各多一道还没做的新题）。启动多约 0.5 毫秒（同一个程序里开关量的），另有约 2 毫秒是 Rosetta 下的代码摆放（记进困难地图）。
    **共享方式**（[ADR 0245](adr/0245-share-modes.md)，新一组底座的第一轮）：已经开着的文件再开一次让不让（C0000043）。Codex 暂停了（X-124），题自己出：`q_share.h` 26 道（两次打开 18 道、覆盖和取代、复制的句柄、句柄关了 section 还在、按名字查属性、改名盖掉开着的、另一个进程只许读地开着），真 Windows 两版两种位宽一字不差、Wine k7 全对，底座全对（以前的 killed_child_share_none 也对了，NtCreateFile 全对）。规矩在 `base_nt::share`，几个进程之间记在 ADR 0244 那张表里；整卷 1779 / 1844、按调用 57 / 66。开、关一次多约 1.4 微秒。
    **量出来一件大事**：Rosetta 是在运行时翻译底座自己的代码的。x86 小程序照底座那样带一个占住前面 8 GB 的零填充段（`KEAINIE_LOW`），第一次调一个函数约 43000 条指令，普通链接的约 1000 条；函数放进 dylib、主程序带着那个段，又回到约 1000 条。ADR 0243、0244 说的「代码摆放」、这一轮头几次打开多出来的 1 毫秒都是它。
    **底座的代码搬进 dylib**（[ADR 0246](adr/0246-base-code-in-a-dylib.md)，这一组第二轮）：`keainie-base` 只占住低地址（`link/low_segment.rs` 单独编的目标文件）、打开旁边的 `libbase_host.dylib`（`RTLD_GLOBAL`），做事的都在 `base_host::cli`。空程序启动 59 → 32 毫秒、指令 5.73 → 2.83 亿条，多数调用快 1%～9%，看时间慢约 3 纳秒；更新后第一次多 0.4 秒（Rosetta 现翻译）。顺带：跑程序代码的线程自己装备用信号栈，以前靠标准库顺手装的。整卷 1779 / 1844 不变。**比较两个底座时把 dylib 一起拷**，每个版本先空跑一次再计时。
    **栈用完时交给程序，事件能复位**（[ADR 0247](adr/0247-stack-overflow-and-event-reset.md)，这一组第三轮）：线程把栈用完，底座以前整个进程崩，现在交 STATUS_STACK_OVERFLOW（写、碰的地址），程序设的保底（TEB+0x1748，在底座上量出来的）也照着留；查第二次用完为什么读到 0，发现底座没做 `NtResetEvent`，先问真 Windows 28 道（`q_sync.h` 的 `q_event_state`，四份一字不差），`NtSetEvent`、`NtResetEvent`、`NtClearEvent` 全对。栈用完那组 9 道全对，整卷 1779 → 1788 / 1844，带上新题 1816 / 1872、按调用 60 / 69。这一组底座 3 轮做完了，**下一轮是主线**（注册表预览，见下一行）。
    **映射的文件能写回去，底座整个库一起优化**（[ADR 0248](adr/0248-flush-and-one-codegen-unit.md)，新一组底座的第一轮）：`NtFlushVirtualMemory` 照 2025（地址取整到页、长度不动、Information 0，解除映射的 C0000019），盘上的文件 `msync`。Codex T-280～T-282 和自己出的第五十一批（关掉时删除，`q_dispose.h`）共 65 道新题问过真 Windows 两次。量出加了刷新等事件慢 9 纳秒，这条路没动，函数对齐也一样，改成一块编（`base/Cargo.toml` 的 `codegen-units = 1`）差距就没了，几乎每样还快 2%～11%。整卷新探针 1834 / 1937、按调用 59 / 69（旧探针 1816 → 1817）；真程序 46 / 47、窗口题 208 / 241、三角形 12 / 12、管道 50 / 50 不变。这一轮还修好了 GitHub 上从 39f9074 起一直红的 ci（ADR 0235「后来」：路径里有符号链接时认不出运行时自己的 unix 库）。
    **设成关掉时删除，程序能删文件夹了**（[ADR 0249](adr/0249-dispose-on-close.md)，这一组第二轮）：`NtSetInformationFile` 第 13、64 类。删除记在文件上（`files::OPEN_FILES` 多记一个），最后一个打开关了才删，照 POSIX 删的那个一关就删；按名字找到的答 C0000056（`files::locate`），查标准信息的待删也是真的；只读的（Mac 上没有写的权限）C0000121、不空的文件夹 C0000101。第五十一批 17 / 18（只读那道要等建文件时的属性），目录共享题跟着多对 7 道（以前删不掉文件夹就撞名）。整卷 1834 → 1858 / 1937、按调用 59 / 69；真程序 46 / 47、窗口题 208 / 241、三角形 12 / 12、管道 50 / 50 不变。
    **查卷的容量**（[ADR 0250](adr/0250-volume-capacity.md)，这一组第三轮）：`NtQueryVolumeInformationFile` 第 3、7 类（24、32 个字节），Mac 那边 `fstatfs`（一个簇是盘上的一块，按 512 字节一个扇区，调用者能用的是 f_bavail），`GetDiskFreeSpaceW`、`GetDiskFreeSpaceExW` 在底座上能用了。T-281 的 17 道全对，整卷 1858 → 1875 / 1937、按调用 59 / 69；真程序、窗口题、三角形、管道不变。这一组底座 3 轮做完了。
    **设属性、设时间、建文件带属性**（[ADR 0251](adr/0251-file-attributes-and-times.md)，这一组第二轮，开发流程 v4 的第一轮，[ADR 0252](adr/0252-dev-process-v4.md)）：第五十二批 40 道合进来（`q_basic.h`），`NtSetInformationFile` 第 4 类能设了，`NtCreateFile` 带的属性留下。Mac 能表达的用 Mac 的（只读是写权限、隐藏是 `UF_HIDDEN`、创建和写入是 Mac 的时间），别的记在扩展属性 `io.github.lexzeon.keainie.ntbasic`（`base/crates/host/src/winmeta.rs`），带文件指纹，对不上就照 Mac 答。整卷 1878 → 1915 / 1977、按调用 60 / 69，没对的两道是 `SetFileAttributesW`：Wine 的 kernelbase 只要同步权限就去设，底座照真 Windows 答 C0000022。第三轮见下一条。
    **删除的边界、借来的 SetFileAttributesW**（[ADR 0253](adr/0253-delete-edges-and-set-attributes-access.md)，这一组第三轮）：第五十三批 32 道合进来（`q_dispose2.h`），正在删的链接数少一个、有 section 的不能普通删、正在删的不能改名、第 64 类的 4 和 8，照 POSIX 删记回打开上（真 Windows 推翻了 ADR 0249 后来第 3 条）；`base/wine-patches/0003` 让 `SetFileAttributesW` 先要写属性的权限、被拒再照原来（wineserver 把它算写，只读文件会拒）。整卷 1915 → 1945 / 2009（只换底座 1943）、按调用 60 / 69，剩 4 道硬链接（/dispose2_link_*）。主线轮（ADR 0213 第十九轮）把共享盘出错的 14 句搬进了语言文件（`core.share.*`，`share_with`）；下一个主线轮搬 env.rs 的 14 句（T-270 表 `core-env.tsv`）。新一组底座第一轮做了硬链接（[ADR 0254](adr/0254-hard-links-and-delete-per-name.md)，整卷 1945 → 1962 / 2022）：第 11 类能建、第 9 类能查名字，删除挂在名字上，删和改名不再信 F_GETPATH（几个名字时它答最近查过的那个，以前可能删错名字）；第五十五批 13 道自己出的题（`q_hardlink.h`）。这组第二轮记住读过的属性记录（[ADR 0255](adr/0255-remember-records-by-change-time.md)）：Mac 上状态改动时间没变就不再问扩展属性，按名字查属性 0.90、列文件夹 0.93，分数不变；底座靠的 Mac 行为做成每轮重跑的 `mac-facts.c`。这组第三轮出了第五十六批 25 道（[ADR 0256](adr/0256-link-flags-and-names.md)，`q_hardlink2.h`）：第 72 类的 Flags、两个名字各设删除、第 9 类的边界，整卷 1962 → 1987 / 2047。这一组三轮底座做完。主线轮（ADR 0213 第二十轮）搬了 env.rs 的 14 句（`env::Words`、`texts::env_words`），T-270 表还剩 35 个键，下一个主线轮搬 paths.rs：`python3 -I tools/locale-move/move.py ~/Desktop/codex-沟通桥/研究成果/Codex/成品/T-270/core-paths.tsv paths.rs`。**下一轮起是新一组底座**，照下面换靶子。**下一组底座换靶子**（顾问 2026-12-14 的方向，ADR 0214「后来」第一关照游戏排；我同意，写 ADR 0257）：文件系统剩下的边角等靶子用到再补。
先自己写一个「小游戏」题：在三角形上加键盘鼠标（WM_KEYDOWN、WM_INPUT 原始输入、XInput 枚举）、声音（XAudio2 或 WASAPI 放 1 秒正弦波）、
改窗口大小和全屏切换（ResizeBuffers、SetFullscreenState）、固定帧率循环（QueryPerformanceCounter、Sleep、timeBeginPeriod）、存档写到 %APPDATA%；
跑到哪停就补到哪，困难地图按它排。之后挑一个开源的 D3D11 小游戏当真程序靶子：候选列给用户（NEEDS_YOU.md），点头了再下载。
    **新一组底座第一轮：小游戏题**（[ADR 0257](adr/0257-game-probe-and-user-folders.md)）：`tools/nt-answers/game.c` 分八段（计时、存档、用户文件夹、手柄、
    窗口和输入、D3D11 改大小、固定帧率、声音），真 Windows 两版一样；`game.sh` 比、`round.sh` 每轮跑，记分牌多一行「小游戏」。第一次在底座上跑卡在
    存档（运行时问用户名的 `KEAINIE_USERNAME` 没设，用户文件夹拼成 `crossover`），这一轮补了：起始环境设它、先建好文档、Saved Games、`AppData\LocalLow`、
    桌面、图片。小游戏 20 → 36 / 47（剩下 11 行是窗口和输入、改大小、WASAPI）；整卷 1987 / 2047 等别的都不变。**下一轮**补投给自己的按键、鼠标收不到（困难地图第一行：`DispatchMessageW` 要的那一种
    `NtUserMessageCall`），第一条命令：`KEAINIE_BASE_RT=$S/rt-0013 CARGO_TARGET_DIR=$S/base-target TMPDIR=$S tools/base-round/try.sh tools/nt-answers/game.c`
    （要 `TRY_LIBS="-ld3d11 -ldxguid -lwinmm -lole32 -lshell32 -luuid"`，DXMT 三个 dll 要链到旁边时用 `game.sh`）。再往下：窗口客户区、`NtUserSetWindowPos`、
    原始输入、声音。
    **这组第二轮：按键、鼠标送到窗口过程**（[ADR 0258](adr/0258-dispatch-and-translate.md)）：DispatchMessageW 先问 `NtUserMessageCall` 的 0x3001
    （取派发参数）拿窗口过程、在程序里自己调，底座以前答 0、消息丢了；现在照 `win_proc_params` 摆好。`TranslateMessage`（新的 `base_nt::keyboard`）
    照美式布局、没有按住的键把按下的键换成 WM_CHAR 投进队列。小游戏 36 → 39 / 47，别的都不变。认不得的 `NtUserMessageCall` 种类现在每种说一次
    （`try.sh` 结尾也列出来）。**下一轮**：窗口客户区（`AdjustWindowRectEx` 算出的窗口建出来客户区 304×201，真 Windows 320×240）和
    `NtUserSetWindowPos`（改大小没有 WM_SIZE），第一条命令：`KEAINIE_BASE_RT=$S/rt-0013 CARGO_TARGET_DIR=$S/base-target TMPDIR=$S tools/base-round/try.sh <只建窗口、打 AdjustWindowRectEx 和客户区的小程序>`。
    **这组第三轮：窗口改大小、挪位置**（[ADR 0259](adr/0259-window-rect-and-set-window-pos.md)）：`AdjustWindowRectEx` 走
    `NtUserCallTwoParam` 的 AdjustWindowRect 子号（子号表进 `wine.rs`），`window_rect` 和 `client_rect` 正好反过来；`NtUserSetWindowPos`
    接到 `place`，照真 Windows 的 `Window/resize`、新题 `Window/same_size`（大小没变：问过最大最小就没了）、`Window/move`（只挪也重画边框背景）。
    Mac 窗口跟着走。小游戏 39 → 43 / 47，开窗口 208 / 241 → 214 / 246，别的不变。这组 3 轮底座做完，**下一轮是主线轮**：搬 paths.rs 的字，
    第一条命令：`python3 -I tools/locale-move/move.py ~/Desktop/codex-沟通桥/研究成果/Codex/成品/T-270/core-paths.tsv paths.rs`。
    之后的底座组从小游戏剩下的往下：原始输入（`NtUserRegisterRawInputDevices`）、WASAPI（MMDevAPI 的类）、XAudio2 以后退出码 5；
    WM_NCPAINT 的区域、WM_ERASEBKGND 的 DC 要等区域和 DC。
    主线轮（ADR 0213 第二十一轮、[ADR 0260](adr/0260-typed-errors-translated-where-printed.md)）搬了 paths.rs 的 8 句：出错带类型、命令行打印时换字。
    T-270 表还剩 27 个键，下一个主线轮搬 winpath.rs。**下一轮起是新一组底座**，第一轮做原始输入：
    `KEAINIE_BASE_RT=$S/rt-0013 CARGO_TARGET_DIR=$S/base-target TMPDIR=$S tools/base-round/try.sh <只 RegisterRawInputDevices、GetRegisteredRawInputDevices 的小程序>`。
    **新一组底座第一轮：原始输入的登记**（[ADR 0261](adr/0261-raw-input-registration.md)）：先出题（`w_raw.h` 三十几题，真 Windows 两版一样），
    再照答案做三个系统调用（`base_nt::raw_input`）。开窗口 250 / 282、小游戏 45 / 47，只剩声音。**下一轮**：WASAPI，
    小游戏的 `CoCreateInstance(MMDeviceEnumerator)` 答 80040154（类没注册）。第一条命令：
    `KEAINIE_BASE_RT=$S/rt-0013 CARGO_TARGET_DIR=$S/base-target TMPDIR=$S TRY_LIBS="-lole32 -luuid" tools/base-round/try.sh <只建 MMDeviceEnumerator 的小程序>`，
    看运行时里有没有 mmdevapi.dll、它的类登记在注册表哪里、底座的注册表里缺什么。
    **这一组第二轮：注册表的种子**（[ADR 0262](adr/0262-registry-seed-from-runtime-scripts.md)）：运行时 dll 的注册脚本（203 个文件 271 段）
    每个环境跑一次存成 `runtime-registry.seed`，注册表用到哪把键才展开；子键按大写名字排好、二分查找。hello 每次仍是 42 毫秒，
    小游戏 46 / 47。**下一轮**：最后一行，XAudio2 建主声道时在 xaudio2_9.dll 里读空指针（退出码 5 是 C0000005 的最后一字节）。
    `GetDefaultAudioEndpoint` 答 80070490：winecoreaudio.drv 载入了但没报出设备。第一条命令：
    `KEAINIE_BASE_RT=$S/rt-0013 CARGO_TARGET_DIR=$S/base-target TMPDIR=$S TRY_LIBS="-lole32 -luuid" tools/base-round/try.sh <只问 GetDefaultAudioEndpoint 的小程序>`，
    看 winecoreaudio.so 在底座上载入、`process_attach`、`get_endpoint_ids` 各答什么。
    种子后来改成认运行时每个文件的指纹（顾问提醒，ADR 0262「后来」）：原地覆盖一个 dll 也会重跑，每个进程多 0.8 毫秒。
    **这一组第三轮：声音**（[ADR 0263](adr/0263-runtime-unix-libraries-and-batched-stand-in.md)、[ADR 0264](adr/0264-processor-features.md)）：
    声音驱动的 unix 那一半按 ADR 0235 第 3 条没装。现在运行时的 unix 库也装（底座顶替的 ntdll、win32u、winemac 除外），装以前读符号表、
    替身缺函数就不装并一次说全；替身 ntdll.so 成批过桥，一份名单 `base/crates/host/unix/ntdll_calls.rs` 两边 `include!`。
    驱动报出扬声器以后，放声音时 FAudio 调到空指针：共享数据页里处理器特性全是 0，照 cpuid 填上（出了 36 道真 Windows 题，底座对 35 道，
    fail-fast 先错着）。小游戏 47 / 47，整卷 2022 / 2083。
    主线轮把 winpath.rs 的 8 句搬了（ADR 0213 第二十二轮）：出错带类型 `winpath::WinpathError`，命令行打印时照语言说；T-270 还剩 12 个键
    （lnk.rs 4、pe.rs 8，都照 ADR 0260）。
    **新一组底座第一轮：fail-fast**（[ADR 0265](adr/0265-fail-fast.md)）：自己先出了 7 道题（`q_fastfail.h`），真 Windows 四份一样：
    `int 0x29` 不叫任何处理、退出码 C0000409；`RaiseFailFastException` 以记录里的代码结束（不给记录 C0000602）。底座在信号处理里认出
    一般保护错指着中断表第 0x29 项就马上结束进程，`NtRaiseException` 第二次机会以记录里的代码结束，共享数据页第 23 格开了。
    顺带：处理器题里 BMI2、MOVDIR64B 两道改成只问「没多报」（2022 不认识它们），比答案跳过 `info_` 说明行。
    **这一组第二轮：替身第二批**（[ADR 0266](adr/0266-stand-in-strings.md)）：Mac 和 Windows 的字互换、不分大小写比的 4 个小函数做在替身里
    （不过桥，`base/crates/host/unix/strings.rs` 替身和测试共用；Mac 的分解字用 CoreFoundation 合成 NFC），查域名、加密连接、打印、手柄的
    unix 库装得上了：加密握手第一步以前答 80090305，现在照微软文档答 00090312 并给出令牌。替身先在底座旁边找（以前只认编译目录，
    旧底座比前后用的也是新替身，比不出差别）。顺带：TickCount 按格取整（ADR 0231 后来），机器忙时不再一步只走几毫秒。
    **这一组第三轮：`Sleep` 用不合并的定时器**（[ADR 0267](adr/0267-precise-sleep.md)）：先在 Mac 上比了三种睡法（空闲、12 核占满，连 CPU 一起量），
    选 kqueue 带 NOTE_CRITICAL 的一次性定时器：`Sleep(1)` 空闲时平均 1.46 → 1.03 毫秒，占满时 1.6 → 1.1，最慢的 1% 2.2 → 1.7～1.9，CPU 一样。
    顾问提醒不自旋，时间约束调度只给要了 1 毫秒精度的程序；借来的 kernel32 的 `timeBeginPeriod` 是空壳，底座看不到，留到做 `NtSetTimerResolution`。
    主线轮把 lnk.rs 的 4 句搬了（ADR 0213 第二十三轮，`lnk::LnkError`），命令行打开坏的快捷方式时英文系统报英文；T-270 只剩 pe.rs 8 个键。
    **新一组底座第一轮：带超时的等待也用不合并的定时器**（[ADR 0268](adr/0268-precise-timed-waits.md)）：标准库里的条件变量、`park_timeout`、
    `sleep` 量下来一样不准，`base_nt::wait` 定了个 `Sleeper` 接口，底座给每条线程一个 kqueue（超时是 NOTE_CRITICAL 定时器，叫醒是 EVFILT_USER）。
    `WaitForSingleObject(…, 1)` 空闲 1.25 → 1.03 毫秒，占满 1.35 → 1.12，CPU 一样。
    **这一组第二轮：系统时钟的精度**（[ADR 0269](adr/0269-timer-resolution.md)）：真 Windows 的 17 道对 16 道，整卷 2046 / 2107、按调用 62 / 72；程序要了 1 毫秒时，
    等得短的线程开 Mach 的时间约束调度（最多 4 条）。直接调 `NtSetTimerResolution` 的程序 12 核占满时 `Sleep(1)` 1.06～1.11 → 1.019 毫秒。
    还错的一道：借来的 kernel32 里 `timeBeginPeriod` 是空壳，进不了 ntdll（困难地图）。
    **这一组第三轮：替身第三批**（[ADR 0270](adr/0270-unix-file-name-bridge.md)）：`ntdll_get_unix_file_name` 过桥，
    挂载管理、打印池的 unix 库不缺了，winspool.so 装得上（打印驱动 wineps.so 还要 win32u.so）。
    **主线轮：pe.rs 的 8 句**（ADR 0213 第二十四轮）：读程序头出错带类型（`pe::PeError`），英文系统下 `keainie inspect` 坏的 exe 报英文；T-270 搬完了。
    **新一组底座（Mac 真输入）第一轮：输入管道**（[ADR 0271](adr/0271-input-pipeline.md)）：顾问建议先挑真游戏靶子、先接输入，win32u.so 替身往后放。
    查下来底座的 Mac 主线程只转 CFRunLoop、从不取 NSEvent，底座里也没有「输入」。先出题 `w_input.h` 33 道（GitHub 的 Windows 是交互桌面，SendInput 进得去），
    真 Windows 2022、2025 一样；底座做了 SendInput、两份键的状态、光标、输入另排一队并合并移动和滚轮、TEB 里的消息时间和位置、ClientToScreen，
    33 道全对（改前 SendInput 答 0）。整卷 2046 / 2107、按调用 62 / 72 不变。开源游戏靶子的调研在 [real-game-targets.md](research/real-game-targets.md)，等用户点头下载（NEEDS_YOU 第 6 项）。
    **这一组第二轮：Mac 窗口的事件接进来**（[ADR 0272](adr/0272-mac-events-into-the-input-pipeline.md)）：主线程改转 AppKit 的事件循环，
    键码（SDK 的 `kVK_*`）按美式键盘的位置换成虚拟键、扫描码，Option 当 Alt，一条输入线程交给 ADR 0271 那条路；TranslateMessage 认 Shift、Caps Lock、Ctrl。
    新的自动题「Mac 输入」（`tools/nt-answers/macinput.sh`）：底座照脚本造 CGEvent 放进 AppKit 的队列，42 / 42，每轮都跑。整卷、按调用、窗口不变。
    查出来普通（GDI）窗口在 Mac 上还没有窗口，现在只有 D3D 程序收得到键盘鼠标。
    **这一组第三轮：前台、焦点、计时器**（[ADR 0273](adr/0273-foreground-focus-timers.md)）：先出题 `w_focus.h`（两个顶层窗口加另一条线程的一个，
    记每个窗口收到的激活、焦点消息的次序；计时器的各种答法），真 Windows 2022、2025 答得一样；底座照着做了 Z 序、换前台、换焦点
    （别的线程的在它自己取消息时做，队列里的「系统给的事」）、计时器（到点取的时候才生成 WM_TIMER，PM_NOREMOVE 看到的变成投递的）、
    MsgWaitForMultipleObjectsEx、PostThreadMessage、建窗口时的 WS_VISIBLE。Mac 那边不再硬抢前台（顾问的意见）。新题 29 道全对，窗口 285 / 315 → 314 / 344，别的分数不变。
    **主线轮（[ADR 0274](adr/0274-skip-unchanged-display-resync.md)，B119）**：屏幕锁着，B95、B96 测不了（T-252 的两个文件 ADR 0213 第八轮早搬完了，上面那句是旧的）。
    查到程序每次被激活（第一次开窗、Cmd-Tab 切回来）Mac 驱动都强制重查显示设备，在程序自己的线程上 24～46 毫秒；Wine 补丁 0013 改成显示器指纹没变就不重查（约 2 毫秒），
    先放新建的 `patches/wine-pending/`（构建不打），激活那条路等屏幕解锁实测（下面「下一个主线轮」）。
    **新一组底座第一轮：普通窗口也有 Mac 那一半**（[ADR 0275](adr/0275-gdi-windows-mac-half-destroy-hide.md)）：查下来底座连 DestroyWindow、SW_HIDE 都没做
    （IsWindow 也一直答 0，旧题碰巧对），先出题 `w_destroy.h`（销毁一棵窗口、看不见的、两次、不在的、别的线程的、投递和计时器、隐藏活动窗口、
    五种窗口多给的那一位），真 Windows 2022、2025 答得一样。底座照着做了 DestroyWindow（0x0090、先隐藏、销毁拥有的、激活下一个、WM_DESTROY 先父后子、
    WM_NCDESTROY 先子后父）、SW_HIDE、IsWindow；顶层窗口显示时建 Mac 那一半、隐藏 `orderOut:`、销毁关掉。答题时 `KEAINIE_BASE_HEADLESS=1` 不开 Mac 窗口；
    Mac 输入题去掉 D3D 改用普通窗口和计时器，41 / 41。窗口 314 / 344 → 325 / 352（新对 11 道，没有新错），整卷、按调用、三角形、小游戏、管道、真程序不变。
    round.sh 现在列出窗口题里底座说「还没做」的调用（15 种，大多是画：BeginPaint、EndPaint、GetDC、InvalidateRect、CreateCompatibleDC）。
    **这一组第二轮：Mac 窗口照 Windows 样式、关闭按钮交给程序、点后台窗口的第一下**（[ADR 0276](adr/0276-window-style-close-button-first-click.md)）：
    先出题 `w_close.h` 10 道（SC_CLOSE、WM_CLOSE、窗口过程不让关、投递的 SC_CLOSE；点后台窗口时对 WM_MOUSEACTIVATE 答五种、点在子窗口上），
    第一遍光标挪过去那一下的移动时有时无，改成等它到了再记，第二遍两版一字不差。查出来底座连 SendMessageW、DefWindowProc 的 WM_SYSCOMMAND、WM_CLOSE
    都没做，鼠标消息不经过 WM_NCHITTEST、WM_SETCURSOR，落点不看 Z 序、不进子窗口，子窗口的 ClientToScreen 算重了。都照真 Windows 做了；
    Mac 窗口照样式建（`cocoa::style_mask`），子类 `KeainieWindow` 的 `windowShouldClose:` 答 NO、投 SC_CLOSE，没边框的也能成 key 窗口。
    窗口 325 / 352 → 335 / 362（新对 10 道，没有新错），Mac 输入 41 → 44 / 44（脚本最后点关闭按钮），整卷 2046 / 2107、按调用 62 / 72、三角形 12 / 12、小游戏 47 / 47、管道 20 / 20、真程序 46 / 47 不变。
    **这一组第三轮：画到 Mac 窗口上**（[ADR 0277](adr/0277-paint-into-the-mac-window.md)）：先出题 `w_paint.h`（要画的地方怎么合并、去掉，
    看不见的窗口，WM_PAINT 什么时候来、取走还在不在，BeginPaint 的 fErase、rcPaint，DefWindowProc 的 WM_PAINT，没声明 DPI 感知看到的 DPI），
    第一遍 fErase 出乎意料，加一道 `paint_erase_later` 第二遍分清：擦背景答 0 以后一直报 fErase 到擦成为止。底座照着做了要画的地方
    （`base_nt::paint::Update`，WM_PAINT 不排队、没别的消息时生成）、DC（GDI 表里一项加程序内存里的 DC 属性）、GetDC、BeginPaint、FillRect、
    GetDeviceCaps 这些 15 个调用；每个顶层窗口一块画面，做成 CGImage 设成 Mac 窗口画面图层的 contents（顾问①），只拷变过的（顾问③：
    1080p 整块 0.219 毫秒、200×100 只要 0.0023 毫秒），没声明 DPI 感知的看到 96、由 Mac 放大（顾问②）。窗口 335 / 362 → 358 / 377（新对 23 道，
    没有新错；还没做的调用 14 → 9 种），Mac 输入 44 → 47 / 47（脚本新命令 `picture` 从 Mac 窗口的画面上读回程序画的颜色），别的分数不变。
    **主线轮：着色器缓存放进每个环境自己的文件夹**（[ADR 0278](adr/0278-shader-cache-per-environment.md)，B117，用户说的 CS2 越玩越顺）：
    屏幕还锁着，B119 实测做不了。DXMT 的缓存原来在系统会清的用户缓存文件夹里、按 exe 名分；现在图形用 DXMT 时给
    `DXMT_SHADER_CACHE_PATH=<环境>/shader-cache/`，头一次把环境里有的程序在旧位置攒下的库用 macOS 自带的 SQLite 只读读出来并进新库
    （`-wal` 里没归并的也算上，只拷主文件会丢），核对过才换位置，旧的不动；Metal 自己的缓存（`com.apple.metal`，DXMT 用没公开的函数放的）不动。
    在自己的探针环境 k7probe 里用真 DXMT 跑三角形：复制了 1 个程序 2 条，DXMT 在新文件夹里开了库、全中。底座分数不变（这一轮没动底座）。
    **这一组第四轮：Cmd-Q、Dock 的「退出」、注销照 Windows 结束会话的规矩**（[ADR 0279](adr/0279-quit-asks-the-program.md)，顾问第 2 条）：
    先出题：算分的 `w_endsession.h`（DefWindowProc 的 WM_QUERYENDSESSION、WM_ENDSESSION），探路的 `endsession.c`（用公开的重启管理器关一个有两扇窗口的子进程，
    答案存在 `tools/nt-answers/endsession/`）。第一版 RmShutdown 卡住、整个任务 15 分钟被杀，什么也没留下；第二版带看门狗、边跑边打，第三版加「答应了可是不关窗口」。
    真 Windows 2022、2025 答的：照 Z 序问（看不见的也问），有一个不答应就都发 WM_ENDSESSION(FALSE)，都答应了发 WM_ENDSESSION(TRUE)、再一个个发 WM_CLOSE 让程序自己退，不退的等 30 秒、强制时退出码 0。
    底座照着做了：`base_nt::session`（判定、没响应的不等）、队列里的系统给的事 `EndSession`、`Calls::end_session` 在自己的线程上一条条问；
    Mac 那边应用委托 `KeainieApplicationDelegate` 的 `applicationShouldTerminate:`（原因看 `kAEQuitReason`），Cmd-Q 在 `take_event` 里自己叫 `terminate:`。
    窗口 358 / 377 → 359 / 378（新对 `endsession_default`，没有新错），Mac 输入 47 → 53 / 53（两次 Cmd-Q：先不答应、再答应、收到 WM_CLOSE 自己退，比退出码），别的分数不变。
    顾问审过补一条（ADR 0279「后来」）：程序拒绝以后 5 秒以内再按 Cmd-Q（Dock 的「退出」）就强制，照重启管理器强制关的次序（照样问、再 WM_ENDSESSION(TRUE)、WM_CLOSE），
    一律答 FALSE 的游戏不用去开「强制退出」；Mac 输入题的程序改成一律不答应，第二次被强制，还是 53 / 53。
    **这一组第五轮：无边框全屏**（[ADR 0280](adr/0280-borderless-fullscreen.md)，顾问第 4 条）：先出题 `w_fullscreen.h`（程序切无边框全屏的常见写法每一步：
    GetWindowLong、SetWindowLong 改样式、MonitorFromWindow、GetMonitorInfo、GetWindowPlacement、SetWindowPos 盖满屏、切回来；置顶；建窗口时的 WM_SIZE），
    三版：第二版加了孤立窗口置顶的四道和一行探路，查出 WINDOWPOS 里那个「别的窗口」是任务栏（不置顶的窗口摆到最下面那个置顶窗口下面）；第三版问建窗口时发不发 WM_SIZE。
    底座：系统调用能答 64 位（和线程退出放在同一个线程局部变量里，最短的调用前后持平；分开放慢 3～6%）、`base_nt::long`、`base_nt::monitor`、摆位、置顶两层；
    Mac 那边 SWP_FRAMECHANGED 换 styleMask、置顶的在前台时 NSFloatingWindowLevel、盖满屏时用 `presentationOptions` 藏起菜单栏和 Dock（不用自动藏，ADR 里写了为什么）。
    窗口 359 / 378 → 380 / 405（新对 21 道，没有新错；还没做的调用还是 9 种，user32 读第 8 字节时问的 GetDialogInfo 答 0），Mac 输入 53 → 61 / 61（两次 F11：切过去无边框、盖满、藏菜单栏和 Dock，切回来照原样），别的分数不变。
    对不上的几道是真 Windows 指着任务栏（别的进程的窗口），底座里没有任务栏；Mac 的菜单栏、Dock 算不算任务栏以后单独一轮定。
    **新一组底座第一轮：内存 DC 和 BitBlt**（[ADR 0281](adr/0281-memory-dc-bitblt.md)，Codex T-297 没交，自己出题）：`w_memdc.h` 两版、16 道，2022、2025 一字不差。
    底座：内存 DC 是 GDI 表里一类（Wine 的 NTGDI_OBJ_MEMDC），设备相关的位图底座存一块画面、DIB section 的像素在程序内存里；画在哪抽成三种（窗口画面、底座的位图、DIB），
    光栅操作照文档的三元表一次做全 256 种（`base_nt::paint::ternary`），单色存黑白里近的，单色彩色互拷照 DC 的文字、背景颜色（`NtGdiGetAndSetDCDword` 也做了）。
    新功能先量了一次真负载：1080p DIB 整块 BitBlt 第一版 17.7 毫秒，慢在程序内存的安全拷贝一个字节一个字节；改成一次 32 个字节以后 1.4 毫秒，普通系统调用前后 7 轮 0.90～1.02。
    窗口 380 / 405 → 395 / 421（新对 15 道，没有新错，还没做的调用 9 → 8 种；对不上的 `memdc_delete_dc` 是 DeleteObject 给 DC，借来的 gdi32 当 DeleteDC，分不出），Mac 输入 61 → 62 / 62（DIB 写像素、BitBlt 上屏、从 Mac 窗口读回），别的分数不变。
    **主线轮：运行时的说明和启动提示照用户的语言**（[ADR 0213](adr/0213-ui-text-in-replaceable-language-files.md) 第二十五轮，B116）：屏幕还锁着，B119 实测做不了。
    `runtime available`、`component available` 的说明（12 项）、运行时的版本说明（5 句）、启动时的提示（6 句）搬进语言文件，`keainie_wine::Words` 由命令行交进去；
    新工具 `tools/locale-move/left.py` 数还剩几句写死的中文：95 句，都是装运行时、组件和准备环境出错的话。底座分数不变（这一轮没动底座）。
    **新一组底座第二轮：缩放拷贝、程序内存的像素直接画、读回像素**（[ADR 0282](adr/0282-stretch-blt.md)，Codex T-298 没交，自己出题）：`w_stretch.h` 两版、20 道，2022、2025 一字不差。
    看出来的规矩：挑盖住那段中间那一点，只少一点的（8→7、3→2、2→1）去掉最后一点；BLACKONWHITE、WHITEONBLACK 合「上一个挑的点后面到这一个」；StretchDIBits、SetDIBitsToDevice
    的纵坐标从图的下边数（从上往下的图也是）。纯算法放 `base_nt::stretch`、`base_nt::dib`（1、4、8、16、24、32 位，BI_BITFIELDS），七个新调用在 `paint/bitmap/stretch.rs`。
    StretchDIBits 960×540 放到 1920×1080 一帧 1.50～1.58 毫秒。窗口 395 / 421 → 412 / 441（新对 17 道，没有新错；对不上的是 gdi32 拦的不合法缩放方式、HALFTONE 非整数倍的两道）。
    **新一组底座第三轮：画线**（[ADR 0283](adr/0283-lines.md)，Codex T-299 没交，自己出题）：`w_line.h` 两版、18 道，2022、2025 一字不差。
    看出来的规矩：细线正好在两点中间时取坐标小的那边（往上、往左，不是往起点那边），终点不画；虚线 18/6、3/3、9/6/3/6、9/3/3/3/3/3，接着画节拍接着走，
    MoveToEx 以后从头来；Rectangle 的虚线边框从右上角起往左逆时针；粗线两头圆的、偶数宽往左上多半格。纯算法 `base_nt::line`，五个新调用在 `paint/bitmap/line.rs`。
    画线先记横条再画：1080p DIB 上 64 条斜线 27.1 → 2.3 毫秒。窗口 412 / 441 → 426 / 459（新对 14 道，没有新错；对不上的 4 道是粗线的几点，见困难地图）。
    **新一组底座第四轮：文字**（[ADR 0284](adr/0284-text.md)，顾问提的，Codex T-301 没交，自己出题）：`w_text.h` 两版、39 道，2022、2025 一字不差。
    看出来的规矩：字高给 0 当 -16；给正的 VDMX 里有正好这么高的取它、没有取矮一点的，VDMX 里没有这个字号时整格就是要的高、上面照 usWinAscent 的比例；
    lfWidth 横着拉（平均宽正好是它）；单数宽居中往左多半个；斜体、下划线、删除线在 TEXTMETRICW 里写 255；不认识的字体名答 Arial。
    纯算法 `base_nt::font`（读 TrueType 表、算字号和度量），宿主 `fonts.rs`（扫 Mac 自带的 787 个字体 17～20 毫秒、Windows 的名字对到 Mac 的字体、缺字找别的）、
    `glyphs.rs`（公开的 CoreText 画字），六个新调用在 `paint/bitmap/text.rs`。画字的点带「盖住多少」、和画线的横条分开放（放进横条里画线慢 5～10%），
    DIB 上同一行一起读写：一屏 7200 个字 14.2 → 8.3 毫秒。窗口 426 / 459 → 438 / 498（新对 12 道，没有新错；对不上的 27 道是 Mac 字体版本不同、
    中文找别的字体时的宽、hinting、点阵字体、Segoe UI 和微软雅黑的替身，见困难地图），别的分数不变。
    **主线轮：装组件、找 DXMT 出错的话照用户的语言**（[ADR 0213](adr/0213-ui-text-in-replaceable-language-files.md) 第二十六轮，B116）：屏幕还锁着，B119 实测做不了。
    `components.rs`、`gstreamer.rs` 的 24 句和「还没装 DXMT」搬进语言文件（`wine.install.*`，21 个键），`keainie_wine::Words` 交进 `components::install_with`；
    `left.py` 95 → 70 句。底座分数不变（这一轮没动底座）。
    **新一组底座第一轮：系统参数**（[ADR 0285](adr/0285-system-parameters.md)，这一组的过关线「MessageBoxW 出错框有字、按钮能点」的第一步）：
    `w_spi.h` 五版、13 道（2022、2025 只有前台锁超时一行不一样，没进表）。看出来的规矩：NONCLIENTMETRICS 五个字体都是 Segoe UI -12、ClearType，
    cbSize 认 504 和 500，不对答失败、不设错误码；**exe 头里子系统版本 6 以上的新程序**边框 1、加宽 4、SM_CXFRAME 4、SM_CXPADDEDBORDER 4，
    带标题栏的窗口框不能拖大小也是 8（老程序 5、0、8、0，对话框框 3）——第二版把自己拷一份改 exe 头开子进程比出来的；能拖大小没有 WS_BORDER 的框是 7（以前答 8）；
    ForDpi 照 DPI 乘除、按钮宽跟着标题栏按 36 : 22；高对比的方案名指着空字符串。纯算法 `base_nt::params`，新老程序是进程的开关（`metrics::set_subsystem_version`，
    启动时照主程序定），系统度量、窗口框、SPI 都看它；宿主 `calls/params.rs` 接 `NtUserSystemParametersInfo`、`ForDpi`。
    窗口 438 / 498 → 450 / 510（新对 12 道，没有新错），整卷 2046 / 2107、按调用 62 / 72 和别的分数不变。
    **这一组第二轮：出错框**（[ADR 0286](adr/0286-message-box.md)）：`w_msgbox.h`（子进程里十种出错框，另一条线程开、主线程找到它读样子再点）、
    `w_enum.h`（14 个自带的类、找窗口、列窗口、GetWindow、桌面窗口），推了四次。看出来的规矩：自带的类实例 0、`#32770` 是整数原子、多 30 个字节；
    **子窗口先建的在上面**；找窗口不分大小写、找不到不设错误码、FindWindow 也找消息窗口；GetWindow 关系不认识的答 0 不设错误码；桌面窗口 `#32769`、
    样式 0x96000000、整块主显示器；MB_OK 那一个按钮 ID 是 2、点了答 1，DM_GETDEFID 答 0x534B 加 ID，对话框字体 -11。
    底座：`base_nt::class::BUILTINS`（user32 交表时登记），窗口表加消息窗口、对话框信息、FNID、属性，列窗口、GetWindow 的查法；宿主 `calls/find.rs`
    接 BuildHwndList、FindWindowEx、CallNoParam、GetAncestor、GetGUIThreadInfo、GetClassName、InternalGetWindowText、属性、FNID、AlterWindowStyle、OpenDCW 的显示器，
    calls.rs 补 WM_SETTEXT（顶层窗口换 Mac 标题）、WM_GETTEXT、SendMessageTimeout、MapWindowPoints、私有数据、IsChild、桌面窗口的几样、MonitorFromWindow(NULL)。
    同一条线程的小程序在底座上：出错框居中、标题和按钮的字都在、点取消 ESC 回车都答对（MB_OK 发 WM_CLOSE 答 2，借来的 user32 的按钮是 ID 1）。
    窗口 450 / 510 → 458 / 540（新对 8 道，没有新错），别的分数不变。**过关线只过了一半**：能弹、有字、能点、答对；画出来没核对——按钮、Static 画的时候要的
    区域和裁剪、画笔、图标还没有，屏幕也锁着读不回 Mac 窗口。
    **这一组第三轮：光标和图标**（[ADR 0287](adr/0287-cursor-and-icon.md)，顾问补的藏光标、关住光标一起做）：`w_cursor.h` 两版
    （18 个系统光标的装法和形状、删、CreateIconIndirect、CopyIcon、DrawIconEx 13 种、SetCursor、ShowCursor、GetCursorInfo、ClipCursor 和子进程、WM_SETCURSOR）。
    看出来的规矩：ShowCursor 计数每条线程自己的、从 0 起；新线程的光标是 IDC_WAIT；GetCursorInfo 的 cbSize 必须 24；ClipCursor 右下不含、先裁到屏幕、反的放开，
    **前台换到别的进程、关的进程退出时放开**，销毁窗口、同进程换前台、最小化都不放；DrawIconEx 预乘 alpha 照 来源 + 目标 × (255 − a) / 255，
    DI_MASK、DI_IMAGE 的光栅操作；WM_SETCURSOR 边框各给调整大小的光标；系统光标的模块是「user32」；**GDI 画的像素最高字节写 0**（底座以前写 0xff）。
    底座：`base_nt::cursor`（光标表、每条线程的光标和计数、关在哪、画图标、做成 Mac 图），宿主 `calls/cursor.rs` 13 个调用、`DrawIconEx`；
    Mac 那边 `cocoa/cursor.rs`：Mac 自带有的用 NSCursor（斜的两种用 macOS 15 的调整大小光标），别的用程序的图，藏起来是透明的，只在我们窗口内容上换；
    关住时 `CGAssociateMouseAndMouseCursorPosition(false)` 只收移动量、底座夹好再 `CGWarpMouseCursorPosition`，**切走马上接回去、放开**。
    Mac 输入题加关住、藏、三次移动量、放开一段。窗口 458 / 540 → 508 / 614（新对 50 道，没有新错），Mac 输入 62 / 62 → 74 / 74，别的分数不变。
    **这一组底座 3 轮做完**：过关线「MessageBoxW 出错框有字、按钮能点」能弹、有字、能点、答对，图标也有了；画出来还没对过（区域和裁剪、ExtCreatePen 还没有），屏幕锁着。
    **主线轮做过了**（ADR 0213 第二十七轮，屏幕还锁着）：准备环境、启动出错的话搬进语言文件（`wine.start.*` 23 个键、每一版环境设置的说明 `wine.setting.<版本>`），
    英文里找运行时出问题那一行的冒号也对了；写死的中文 70 → 39 句，下一个主线轮搬 `install.rs`。
    **有名字的对象跨进程**（[ADR 0288](adr/0288-named-objects-across-processes.md)，新一组底座第一轮，顾问建议）：事件、互斥体、信号量、没有文件的 file mapping
    几个进程共用。先出题 `q_named.h`（前缀 `Named/`，子进程 `probe.exe namedchild <几号> <父进程号>`，退出码是答案），推三版：同一个进程 18 道（其中系统调用这一层的空名字 2 道：
    长度 0 就是没名字的新对象）、父子进程 12 道。纯算法 `base_nt::shared`（宿主给的表 `Shelf`、状态字 `Word`、共享内存里的门 `Gate`、
    互斥体拥有者是「槽 + 线程号」塞进一个字），名字树的两个 BaseNamedObjects 先看本进程、再去表里找和建；宿主在 ADR 0244 的表后面加一段（`shared/named.rs`，
    文件名 `shared-table-2-326`），`NtOpenEvent`、`NtOpenMutant`、`NtOpenSemaphore`，叫醒别的进程用公开的 `os_sync_wake_by_address_all`（SHARED），
    每个进程一条看守线程；有名字的 section 的内存放 `named-sections/<号>`。拥有者被杀：槽锁没了就当放弃，下一个拿到答 0x80。`Named/` 30 道全对（以前 0），老题 `CreateProcess/after_exit`、`inherit_off` 也对了；
    整卷 2046 / 2107 → 2078 / 2137、按调用 62 / 72 → 63 / 73，别的分数不变。
    **区域和裁剪**（[ADR 0289](adr/0289-regions-and-clipping.md)，新一组底座第二轮）：先出题 `w_region.h`（窗口题，键 `rgn_*`、`clip_*`、`update_rgn_*`、
    `capture_*`、`extpen_*`、`edge_*`）推两版：第一版 158 道，有几道一行 printf 里两个会改错误码的调用（mingw 从右往左算参数）；第二版分开取、加坐标上限、
    `ExtCreateRegion` 头不对的六种、椭圆 26 种、圆角矩形 17 种、`IntersectClipRect` 答几的五种，202 道。看出来的怪规矩：`IntersectClipRect` 一律答 3，
    `ExcludeClipRect` 去光答 1 别的答 3；`CreateRectRgn` 坐标 28 位；`ExtCreateRegion` 坏的答 0 不设错误码；`RectInRegion` 把矩形摆正写回去；
    `RestoreDC` 坏的设 87；椭圆不是真椭圆。纯算法 `base_nt::region`（分带、合起来、方块缩的框、多边形两种填法、圆角矩形），要画的地方改成区域，
    `ExtPen` 和几何笔；宿主 `calls/paint/clip.rs`（区域对象、DC 的裁剪、`SaveDC`、`RestoreDC`、原点），画图都经「被裁的目标」，`SetCapture`、`ReleaseCapture`。
    新的 202 道对 187：椭圆 12 道差一格（试了三条路，先用调过的椭圆，43 种对 31）、`MM_ANISOTROPIC` 1 道、user32 画的勾和叉 2 道，都记进困难地图。
    窗口 508 / 614 → 695 / 816，别的分数不变。
    **禁用窗口、出错框在 Mac 上画出来**（[ADR 0290](adr/0290-disabled-windows-and-message-box-drawn.md)，新一组底座第三轮）：Mac 输入题加了按 M 弹出错框、
    脚本 `dialog` 读标题和有没有字、`click` 点确定。出错框在 Mac 上原来一片空白，查出四个原因：`EnableWindow` 没做、DefWindowProc 不答控件颜色、
    父窗口显示时子窗口不算要画、Mac 窗口建以前画的没人交。先出题 `w_enable.h` 两版 20 道（两台、两次一字不差），照着做了 `calls/enable.rs`
    （`EnableWindow` 答以前是不是禁用的、每次 `WM_CANCELMODE`；`WindowFromPoint`；控件颜色）、禁用的子窗口点了给父窗口、禁用的顶层窗口不收鼠标、
    Mac 关闭按钮点在禁用的窗口上把出错框摆到最前、子窗口跟着父窗口显示要画（BeginPaint 先发 `WM_NCPAINT`）。窗口 695 / 816 → 715 / 836，
    Mac 输入 74 → 81 / 81。出错框存成图看过：灰底、黑字、确定按钮带焦点框；错误图标还没有（困难地图）。**这一组底座 3 轮做完了，这一关的过关线两半都过了**。
    **主线轮**（ADR 0213 第二十八轮）：Astra 的 T-304 还没交，搬了 `keainie_core::runtime` 剩的 2 句（运行时说明文件读不了、格式不对，
    用已有的键 `core.io.read`、`core.io.invalid_format`，`RuntimeManifest::load_with`）；`left.py` 39 → 37，只剩 `install.rs`（交给 Astra 了）。
    用户同意下载了两个开源游戏当真游戏靶子（2026-12-15）：甲 Crisp Game Lib Portable SDL3 v4.0、乙 DOOM Retro v6.3 + Freedoom 0.13.0，
    sha256 都对过发布页，放在 `~/.keainie/targets/{cglp,doomretro,freedoom}/`（`download` 原包、`unpacked` 解开的），不进仓库。
    **下一组底座（3 轮）：真游戏靶子甲**。甲一个 exe 里 266 个街机小游戏，默认 SDL3 软件渲染经 GDI 上屏，`-a` 走 D3D11，`-ns` 关声音、
    `-g <名字>` 直接进某个游戏、`-ms` 每个游戏截一张图。第一条命令：在底座上不开窗口跑一次，看「还没做」的清单停在哪：
    `mkdir -p $S/cglp && cp ~/.keainie/targets/cglp/unpacked/CglpSDL3/CglpSDL3.exe $S/cglp/ && cd $S/cglp &&
    KEAINIE_BASE_HEADLESS=1 timeout 60 $S/base-target/x86_64-apple-darwin/release/keainie-base --ntdll-start $S/rt-0013/lib/wine/x86_64-windows/ntdll.dll CglpSDL3.exe -ns 2> e.txt; grep -c 还没做 e.txt`。
    照出错框那一轮的做法（ADR 0286）：照清单一批批补，每样先出题问真 Windows；画面出来以后用 `-ms` 的截图和真 Windows 的比。甲过了再换乙（D3D11、注册表、文件对话框）。
    **甲第一轮（[ADR 0291](adr/0291-first-real-game-displays-and-masked-dibs.md)）：截图模式跑通了**。卡在两处：没有 `EnumDisplayMonitors`（SDL 弹断言框等人点）、
    `GetDIBits` 答了 `BI_BITFIELDS` 没写掩码而 `CreateDIBSection` 不认它（建不了渲染器）。出题 `w_monitor.h` 38 道（列显示器、显示器 DPI、显示模式、
    双击时间、掩码、DPI 上下文），补完以后 `-ns -ms` 写了 263 张 BMP、程序自己退出，和游戏自带的截图布局颜色对得上。窗口 715 / 836 → 753 / 874。
    跑分只当一台显示器（`KEAINIE_BASE_ONE_DISPLAY=1`，`round.sh` 带着）；查问题时用 `cargo build --release --features trace` 编，每个系统调用进出各打一行（运行时开关慢 8%，退回了）。
    甲还说「还没做」的单子在 ADR 0291「没做的」。
    **甲第二轮（[ADR 0292](adr/0292-waitable-timers.md)）：可等待计时器**。不带 `-ms` 跑 `-g SURVIVOR`，每一帧都先 `NtCreateTimer` 失败（SDL3 的精确等待），
    出题 `q_timer.h` 两版 66 道（整卷，`probe.exe only Timer` 单问），底座 63 / 66（剩完成例程 2 道、kernelbase 不查标志 1 道）。
    状态用到时才算，等的线程把下一次到点当醒来的时刻，自己醒；甲现在只建一次、每帧设一次（20 秒 1165 帧，和以前一样每秒 58 帧）。
    第一版等已触发的事件慢 2～3%，两处慢路径的代码标不内联以后回到噪声里（见流程日志）。
    **甲第三轮（[ADR 0293](adr/0293-keyboard-layout-and-thread-alerts.md)）：键盘布局和按线程号等提醒**。出窗口题 `w_keyboard.h` 两版 125 道
    （`MapVirtualKeyEx` 五种换法、`ToUnicodeEx`、`GetKeyNameTextW`、`VkKeyScanExW`、布局；第二版把键名里的控制字符打成 `\uXXXX`），
    整卷题 `q_alert.h` 22 道（`probe.exe only Alert`），真 Windows 四份、八份一字不差，底座全对：整卷 2141 / 2203 → 2163 / 2225、按调用 66 / 78 → 69 / 81
    （`compare.awk` 加了这三个前缀，不然整卷不算它们的分）、窗口 753 / 874 → 878 / 999。美式布局的表在 `base_nt::layout`，
    TranslateMessage 换字也改用它；提醒只叫醒被提醒的那一条（它自己的 kqueue）。甲的键盘调用不再答还没做，放 3 个假按键 6 条消息都到了，每秒 58 帧不变。
    前后量：默认编法等已触发的事件慢 5%（排布对照 1.017），可这条路上的代码一行没动；新旧两份都按 64 字节对齐函数编再比，
    它变成 0.988，反倒读性能计数器 1.077（默认编法下 0.961）——差别跟着函数位置翻，是排布（见流程日志）。
    **这一组底座 3 轮做完了**（甲：截图模式、窗口模式的计时器、键盘）。甲剩的「还没做」在 ADR 0293「没做的」：显示设备、原始输入设备、图案画刷这些，
    下一组底座接着按它补，或者换乙（D3D11、注册表、文件对话框）。
    **主线轮（2026-12-15）：出题程序偶尔崩**。T-304 还是「待做」；上一轮提交以后 main 上的 answers 在 Server 2025 的 64 位第二遍崩了一次（C0000005），
    重跑过了。工作流只打第一遍的答案、看不到第二遍停在哪，改成崩了（或超时）的那一遍也打最后 8 行；困难地图记了一条，再碰上先看停在哪道题。
    B95（候选窗口）的补丁 0011 是另一个会话没提交的文件，不碰；下一个主线轮先看 T-304，再挑 B96。
    **新一组底座第一轮：真游戏乙（DOOM Retro + Freedoom 第二部）找不到数据文件**（[ADR 0294](adr/0294-file-information-by-handle.md)）。
    乙在底座上报找不到 `freedoom2.wad`，带追踪编的底座看到 `NtQueryInformationFile` 第 68 类（stat）还没做——借来的 kernelbase 的
    `GetFileInformationByHandle` 先查它、再查卷序列号。出整卷题 `q_stat.h` 三版（`probe.exe only Stat`，前两版把跟机器走的值打进了比的那一行，
    第三版改成 `info_` 行），八份 91 道一字不差。底座补了按句柄查文件的 11 类和卷的第 1、5 类：整卷 2163 / 2225 → 2253 / 2316（新对 90 道，没有新错），
    按调用 69 / 81 → 69 / 82（新的 `FileByHandle/` 全对，`NtQueryInformationFile` 因为第 70 类一道变成 112 / 113）；别的分数不变。
    乙现在找到数据、写配置、进主循环，每帧经 BitBlt 上屏，画的是标题画面，**可整张挤在窗口下面六成、上面黑的**（`tools/base-round/grid-picture.py` 取的小图）。
    **乙走 GDI 是 D3D11 退回来的**（提交以后照顾问的提醒查的）：乙的配置写着 `vid_scaleapi "software"`，改成 `"direct3d11"` 跑完又被改回去。
    把 DXMT 的 d3d11、dxgi、winemetal 链接到 exe 旁边（和三角形题一样）、开真窗口跑：设备（特性级 11_1）、交换链都建好了，
    接着 DXMT 报 `DXGISwapChain1::SetRotation: not implemented`（答 E_NOTIMPL），SDL2 的 D3D11 渲染器在翻转式交换链上调它、失败就放弃，退回软件渲染。
    这不是底座独有的：Wine + DXMT 上所有用 SDL2 D3D11 渲染器的程序都会这样。
    **这一组第二轮：DXMT 补丁 0003，交换链的转向照真 Windows 答**（[ADR 0295](adr/0295-swapchain-rotation-and-side-screen.md)）。
    MS Learn 写了位块传送式答 INVALID_CALL；新题 `tools/nt-answers/rotation.c`（`Rotation/`，WARP，四种交换效果加旧建法两条）在 2022、2025 各两遍，
    195 道一字不差：位块传送式 Set、Get 都答 887A0001，翻转式初始 1、记住 1～4、0 和 5 答 887A0001 保留原值、`GetRotation(NULL)` 答 887A0001。
    补丁照这个答、只记住不转（`build-dxmt.sh` 的版本 k3）；转向题接进整轮检查（`rotation.sh`，「转向 N / 195」）：k1 87、k3 195；
    故意收下 UNSPECIFIED 186、位块传送式也能转 174，都抓到。**乙走 D3D11 画出了标题画面**：DXMT 建了翻转式交换链，配置存成 `vid_scaleapi "direct3d"`，
    0 次 BitBlt，按窗口号截的图（`screencapture -l`，录屏权限已有，不弹框）是 Freedoom 第二部的标题画面。
    Metal 工具链在 Xcode 27.3 上没装（`build-dxmt.sh` 报找不到 Metal 编译器），这一轮在旧的编译目录里只增量编 d3d11.dll 绕开；整份编、发布 k3 等用户装工具链。
    顺带：用户要求测试窗口放副屏，加了 `KEAINIE_BASE_SHOW_ON`（整轮检查默认开，`ROUND_MAIN_SCREEN=1` 回主屏），副屏上 Mac 输入两遍 81 / 81；
    `q_timer.h` 两道改成设计时器以前就开始计时（答题机 2022 的 32 位偶尔两遍不一样）。基线这一轮在 HEAD 上重取：整卷 2259 / 2316、按调用 70 / 82。
    记分牌：整卷 2259 / 2316、按调用 70 / 82、窗口 878 / 999、三角形 12 / 12、转向 195 / 195（新）、小游戏 47 / 47、Mac 输入 81 / 81、管道 20 / 20、
    真程序 46 / 47、经运行时 ntdll 的测试 7 / 7；和基线逐题比新对 0、新错 0。
    整轮检查用 k3：`KEAINIE_BASE_RT=$S/rt-0013 KEAINIE_BASE_KEEP=$S/head.keep.tsv CARGO_TARGET_DIR=$S/base-target KEAINIE_BASE_DXMT=$S/dxmt-k3 tools/base-round/round.sh $S/r-new $S/r-head`
    （`$S/dxmt-k3` 是增量编的 d3d11 加 k1 的 dxgi、winemetal、x86_64-unix；不给 `KEAINIE_BASE_DXMT` 用装好的 k1，转向只对 87）。
    **这一组第三轮：显示设备、显示配置、D3DKMT 开显卡**（[ADR 0296](adr/0296-display-devices-and-config.md)）。新窗口题 `tools/nt-answers/w_display.h`（`Window/dd_`）
    推了五版：cb 给 0x10000 的 `EnumDisplayDevicesW` 真 Windows 自己崩（照 cb 往外拷），答案经管道整块缓冲，崩了丢几十行，改成每行冲一次才看出崩在哪；
    第五版去掉真 Windows 自己崩的和跟机器走的，2022、2025 各两遍 57 道一字不差。底座 `base_nt::display` 加宿主 `calls/display_config.rs`
    （`NtUserEnumDisplayDevices`、`GetDisplayConfigBufferSizes`、`QueryDisplayConfig`、`DisplayConfigGetDeviceInfo`、`NtGdiDdDDIOpenAdapterFromLuid`、
    `CloseAdapter`、`NtUserCallOneParam` 第 13 号），显卡名字和号问 Metal（`crate::gpu`，号照 DXMT 的算法），第一遍 57 道全对。
    记分牌：窗口 878 / 999 → **935 / 1056**，别的不变（整卷 2259 / 2316、按调用 70 / 82、三角形 12 / 12、转向 195 / 195、小游戏 47 / 47、Mac 输入 81 / 81、
    管道 20 / 20、真程序 46 / 47、经运行时 ntdll 的测试 7 / 7），逐题比新错 0。乙的 DXMT 不再报打不开显卡，还没做的 21 → 18 样，下一个是 `NtGdiDdDDICreateDevice`（不挡画面）。
    **方向（2026-12-18 和用户对齐）：最终要极致发挥硬件性能，全部开源。** 显示设备这一轮收好以后，把「性能」加进记分牌：每轮固定量真游戏一帧的时间
    花在哪（帧率、CPU / GPU、渲染线程热点），只许升不许降；之后的底座轮按量出来最贵的那一处挑活，「还没做」的清单只在挡路时补。
    性能的候选大头：大小核调度（Windows 的优先级对到 macOS 的 QoS）、Rosetta 的代价、D3D 到 Metal（DXMT 的编码和交帧）、统一内存少拷贝。
    **这一组第四轮：记分牌加「性能」**（[ADR 0297](adr/0297-frame-cost-in-the-scoreboard.md)，量法和数字在 [docs/research/frame-cost.md](research/frame-cost.md)）。
    DOOM Retro 没有 timedemo（上一轮写的第一条命令跑 90 秒不结束），改用 `-warp 1 -nomonsters` 进第一关站着不动、跟显示器同步、不另外限帧。
    `tools/base-perf/frame-cost.sh` 用 xctrace 录 Metal System Trace、算每帧 CPU 和 GPU，`game-cost.sh` 量三遍取中位，整轮检查给了
    `KEAINIE_BASE_PERF=<游戏文件夹>` 就在最后量，记分牌加「性能」一行（比上一轮多 20% 以上算变慢）。底座加编译开关 `count`（每种系统调用记账，
    平常不编进去，`base-share.py` 取一段相减）。乙：每帧 CPU 约 3.5 ms、GPU 0.06 ms、60 帧/秒；底座这一层只占每帧 CPU 的 2～3%；
    游戏自己限帧时每秒 30 万次问时间、3.5 万次 `Sleep(0)`（游戏的空转，不是底座答错）；每帧 CPU 跟着落在能效核上的多少走（±16%），
    服务质量已经是最高的 Windows 主线程照样三成在能效核上。整轮检查最后量的是 4.69 ms（能效核 68%～78%），和单独量的差全跟着能效核走，
    这一行先记着，「变慢 20%」等换了量法再当真。别的分数不变（整卷 2259 / 2316、按调用 70 / 82、窗口 935 / 1056……逐题比新错 0）。
    **这一组第五轮：性能的主分数换成每帧指令**（[ADR 0298](adr/0298-instructions-per-frame.md)）。CPU Counters 模板默认没有指令数；
    改用公开的 `proc_pid_rusage`（`rusage_info_v6` 的 `ri_instructions`、`ri_energy_nj`），新工具 `tools/base-perf/rusage.py`，
    `frame-cost.sh` 录 trace 的同时数同一段。乙三遍每帧 18.29、18.30、18.35 百万条指令（差 0.3%），每帧能量约 2.6 毫焦；
    故意让 `NtUserPeekMessage` 每次空转 100 万圈：每帧指令 +51%、能量 +53%，每帧 CPU 只 +8%（只看它就漏了）。
    记分牌「性能」按每帧指令和上一轮比，多 3% 以上算变慢。底座代码这一轮没动。
    **节奏**：上一个主线轮是 ADR 0293 后来那一轮，之后连着 5 轮底座（0294～0298），超过了「3 轮底座配 1 轮主线」。
    **主线轮：写死的中文清零**（[ADR 0213](adr/0213-ui-text-in-replaceable-language-files.md) 第二十九轮）：`install.rs` 37 句进语言文件
    （`wine.install.*` 新加 28 个键，`install_with`、`remove_with`、`clean_cache_with`），T-304 没有 Codex、自己做了；`left.py` 37 → 0，
    加 `--check` 接进 `check.sh`，以后新写的界面文字直接进语言文件。底座分数不变。
    **节奏**：这一轮主线，接下来 3 轮底座（这一组第六、七、八轮），再 1 轮主线（BACKLOG 的 B95 候选窗口、B96 Chromium 黑窗口那几项要用户在、
    能看窗口时才测得了，挑不用看屏幕的一项）。
    **这一组第六轮：按模块分账**（[ADR 0299](adr/0299-module-share.md)）：带 `count` 的底座设了 `KEAINIE_BASE_PROFILE` 就每毫秒取正在跑的
    线程的指令地址（公开的 `thread_get_state`，Rosetta 下先用小程序验过），对回 Windows 映像（新的 `Space::image_views`）或 Mac 的库（`dladdr`），
    `tools/base-perf/module-share.py` 汇总。乙三遍：游戏本身 35%、`sdl2.dll` 14%、内核调用 14%、`IOKit` 7%、DXMT 3%、底座 1.5%；
    故意让 PeekMessage 空转，底座涨到 43%。取样让进程多 20% 指令，量分数不开。分数不变。
    **这一组第七轮：分账再按线程、按 Mac 库里的函数分**（[ADR 0300](adr/0300-thread-and-symbol-share.md)）：线程名用 `THREAD_EXTENDED_INFO`，
    函数用 `dladdr` 的符号，`module-share.py --by=thread|symbol|thread-module`。乙：游戏主线程 57%（游戏本身 37%、`sdl2.dll` 13%，
    游戏自己的活）、DXMT 交帧线程 18%、没名字的线程 19%（其中 `iokit_user_client_trap` 7%）。`sdl2.dll` 是游戏自带的，不按导出函数分了。
    分数不变。
    **这一组第八轮：顺着帧指针找调用者**（[ADR 0301](adr/0301-who-calls-iokit.md)）：`vm_read_overwrite` 读栈（不停线程），
    分账每行多一列「经由」，`module-share.py --by=via --only=<文字>`。那块 IOKit 都经由 `IOGPU < Metal < libdispatch`：Metal 自己的派发队列
    把命令缓冲区交给显卡驱动。`frame-cost.py` 加每帧命令缓冲区、编码器、交给显卡的次数：乙每帧 1、4（1 个拷贝、3 个渲染通道）、7。
    顺带查清 120 帧：854 宽的窗口压到 280Hz 的主屏上，量性能的配置改成 800×450（`$S/doom-d3d/perf.cfg.keep`），取样都走 `game-cost.sh`。
    分数不变。
    **主线轮：B118 确认框里的关键事实不跟着语言文件走**（[ADR 0302](adr/0302-confirmation-facts-outside-language-files.md)）：打开方式的确认框
    开头固定三行程序、环境、文件，值从计划里取；语言文件的字去掉换行，下载提醒带固定的 ⚠︎。一份不怀好意的英文语言文件当测试。底座分数不变。
    **新一组第一轮：乙每帧 3 个渲染通道**（[ADR 0303](adr/0303-render-passes-and-shown-refresh-rate.md)，没成）：游戏自己 2 个（`nearest_linear`）、
    DXMT 交帧 1 个；改 `nearest` 少两次交给显卡，每帧 IOKit 只少几十微秒，在抖动里，不改 DXMT 的交帧。顺带修了放副屏时刷新率问的是主屏
    （`display::asked_ids`）。120 帧还没查清：窗口整个在 60 Hz 副屏上也 120，ADR 0301 说的原因不对（已在「后来」改正）；
    `DXMT_` 环境变量到不了 DXMT（底座不继承 Mac 的环境，ADR 0215）。分数不变。
    **终点扩了**（[ADR 0304](adr/0304-target-list-any-windows-software.md)）：任意 Windows 软件都能跑，「还剩多少」按[目标清单](research/targets.md)数
    （游戏加日常软件，每个 0～5 档，默认运行时、底座各一列；现在全是 0）。
    **主线轮：目标清单第一次量**（[ADR 0305](adr/0305-first-target-measurements.md)）：7-Zip 26.06、Notepad++ 8.9.9.1、Everything 1.4.1.1032，
    摘要都对上，测完删干净。默认运行时 7-Zip 3 档（解压比 Mac 原生慢 9.6 倍）、另两个 2 档，**还剩 94.6%**；底座上命令行 7z.exe 能压能解、
    中文名对（启动 0.09 秒），但解压慢 20 倍，7zFM 崩，算 1 档，**还剩 99.2%**。解压慢在 `NtQueryDirectoryFile`：1 万次 5.7 秒。底座分数不变。
    **底座轮（插队）：按名字查一个文件时不再把整个文件夹比一遍**（[ADR 0306](adr/0306-listing-and-lookup-by-name.md)）：列目录时读文件夹的一边先比名字、
    对不上的不取信息；没有通配符的条件比长度再比大写（取样看出原来每项填一张通配符的表，占 31.8%）；不分大小写的盘（`pathconf`）上新建文件不再读文件夹。
    7-Zip 解压 43 MB、5344 个文件 10.7 → **4.25 秒**（默认运行时 4.81，Mac 原生 0.51），压缩 5.69 → 5.3 秒，结果一样。
    剩下的：读目录约 20%、共享方式表约 21%、`locate` 每层 `lstat` 加 `stat` 约 15%。
    **底座轮（崩溃插队）：7zFM 不崩了**（[ADR 0307](adr/0307-use-default-and-appkit-frames.md)）：`KEAINIE_BASE_OBJC_EXCEPTIONS` 打出 Objective-C 异常
    （`objc_setExceptionPreprocessor`），是建弹出窗口给了 `CW_USEDEFAULT`、底座原样交给 AppKit。出题 `w_default.h` 问了三遍真 Windows（13 道，
    第一遍看出位置的起点两遍不一样，改成只记不变的量），`default_place` 照着换；交给 AppKit 的窗口框收进 ±2^24（`cocoa::bounded`）。
    窗口 935 / 1056 → 948 / 1069，别的不变。7zFM 主窗口出来、画出地址栏和列表，子窗口挤在左上角；清单上底座 7-Zip 1 → 2 档，还剩 98.5%。
    这一组底座三轮做完（0303、0306、0307）。
    **主线轮：目标清单第二次量**（[ADR 0308](adr/0308-sumatrapdf-and-python-measured.md)）：SumatraPDF 默认运行时 2 档、底座 1 档（一开自己退，菜单、快捷键表没做）；
    Python 默认运行时 3 档、底座 1 档（拿不到随机数）。还剩：默认运行时 94.6% → 90.8%，底座 98.5% → 96.9%。记分牌不变。
    **底座轮（新一组第一轮）：Python 在底座上拿到随机数**（[ADR 0309](adr/0309-processors-in-peb-and-random-bytes.md)）：底座的 PEB 没填处理器个数，
    Wine 的 cryptbase 按它算要多少随机数，要到 0 个。PEB 的 0xb8 填处理器个数，第 23 类照 Wine 的约定给随机数、长度照真 Windows（新题 6 道）。
    整卷新对 6 道；底座上 Python 脚本跑通，0.51 秒（默认运行时 0.55、0.69），清单上底座 Python 1 → 3 档，还剩 95.4%。
    **底座轮（这一组第二轮）：菜单和快捷键表**（[ADR 0310](adr/0310-menus-and-accelerator-tables.md)）：出题 `w_menu.h` 问真 Windows 三遍（25 道；
    第一遍把会改菜单的调用写进 printf 参数里，求值次序乱了作废；第二遍看出带子菜单那一项的 ID 是句柄、每次不一样，改成只记是不是），
    两台一字不差。菜单、快捷键表放进光标那张句柄表（`cursor::Slot` 的 `other`），`base_nt::menu` 存取、找项、删、毁，宿主 `calls/menu.rs` 接
    12 个调用和两个子号；挂菜单的顶层窗口客户区让出 SM_CYMENU，毁窗口连菜单毁。底座第一次答就 25 道全对，窗口 948 → 973 / 1094，别的不变。
    SumatraPDF 菜单的调用不缺了，还是退出码 5；7zFM 进了消息循环（到 `TranslateAccelerator`）。档位都不变。菜单栏还不画。
    **定方向：按类成批做**（[ADR 0311](adr/0311-batch-by-class-stay-light.md)，用户：尽量轻量、性能发挥好）：不把没做的调用转给 Wine
    （那会把 unix 侧和 wineserver 带回来）。新工具 `tools/base-round/missing.py` 几个软件一起跑、按类汇总没做的；先做挡住软件的，再做撞上的软件多的。
    **下一步：M1 剩下的**（见最上面「总纲 v5」里程碑表下面那段）：系统小件一批（区域设置、令牌权限、DeviceIoControlFile 等）和 Python 的中文。
    GDI 一批归 M3，摆窗口和滚动条归 M2。原来写的：
    **定型轮：GDI 一批**，先查 SumatraPDF 退出码 5 是不是卡在 `NtGdiCreateDIBSection` 带文件映射的那种，
    再连同 CreatePatternBrushInternal、GetDIBitsInternal 的格式、GetTextCharsetInfo、GetCharABCWidthsW、PolyPolyDraw 的多边形一起出题问真 Windows。
    第一条命令（跑过：4 个软件 34 个没做的、11 类，SumatraPDF 退出码 5、7zFM 20 秒还在跑）：
    `S=/private/tmp/claude-501/s/818295191470/scratchpad; python3 -I tools/base-round/missing.py $S/base-target/x86_64-apple-darwin/release/keainie-base $S/rt-0013/lib/wine/x86_64-windows/ntdll.dll $S/missing.tsv $S/missing-logs`
    （`$S/missing.tsv` 每行：名字、工作文件夹、最多几秒、程序和参数，用 TAB 分开）
    **再下一组底座**：摆窗口和滚动条一批（MoveWindow、DeferWindowPos 三个、SetParent、ShowScrollBar、SetScrollInfo），做到能在底座上用 7zFM 解一个压缩包；
    再一批系统小件（区域设置两个、进程线程信息、令牌权限、DeviceIoControlFile，4 个软件都撞上、不挡）。
    之后：共享方式表（开放寻址，删掉的项留着）、`locate` 每层两次取信息，都拿 7-Zip 解压量。
    **再之后（底座）：120 帧是谁定的**：DXMT 读程序当前文件夹里的 `dxmt.conf`，用它开日志、限帧，看它拿到的刷新率和 `SyncInterval`。
    第一条命令（跑过：DXMT 读到了，60 帧，每帧指令 28.66 百万条、比平常多 57%，限帧时游戏在空转；那一阵不放它也是 60 帧，要在跑成 120 的时段对照）：
    `printf 'd3d11.preferredMaxFrameRate = 60\n' > $S/doom-d3d/dxmt.conf; KEAINIE_BASE_SHOW_ON=1 tools/base-perf/game-cost.sh <底座> <ntdll.dll> $S/doom-d3d $S/cfg 1; rm $S/doom-d3d/dxmt.conf`
    之后服务质量（DXMT 的渲染线程是默认的，改了看每帧指令该不变、能量和帧间隔 p99 变没变）。
    之后：GDI 那条路画面挤在下面六成——这一轮在副屏（竖的 846×1504）上两条路都居中，要在主屏 1280×720 上再看一次 GDI 那条路；
    乙剩的：钩子、分层窗口、`SetClassLongPtr`、热键、原始输入设备、剪贴板序号、输入法关联、`NtSetThreadExecutionState`、`NtSetInformationThread`、
    `NtSetInformationProcess`、默认区域设置两个、注册表变化通知、删值、图案画刷、`NtUserCallHwnd` 第 7 号；第 70 类（先查 [MS-FSCC]，再给 `q_stat.h` 加几种权限问）。
    字的后续：中文找别的字体时的宽（拟合）、`GetCharWidth`、`GetCharABCWidths`、`GetGlyphIndices`、`EnumFontFamiliesEx`、`NtGdiOpenDCW`。
    画的后续（之后的底座轮挑）：HALFTONE 的滤波（Codex T-300 探路）、粗线的确切几点、多边形和椭圆、8 位 DIB 的调色板（DIB_PAL_COLORS、CreatePalette）、图案画刷、
    屏幕 DC 的画面、DIB 不拷直接上屏、程序声明 DPI 感知、按显示器刷新合并上屏（顾问③后半，等量出主线程跟不上再做）。
    同一组以后：SendMessage 给别的线程的窗口（要先出题）、非客户区的命中测试和 WM_NCLBUTTONDOWN、光标的样子、WM_SYSCOMMAND 别的命令；
    Mac 那边换了前台告诉 Windows（WM_ACTIVATEAPP(0)，之后 SetForegroundWindow 才能照前台锁答 FALSE）、直接销毁子窗口时的 WM_PARENTNOTIFY、
    被拥有的窗口在 Mac 上浮在主人上面。
    之后：键盘布局（`UCKeyTranslate`）、锁鼠标和原始输入、win32u.so 替身、`timeBeginPeriod` 经过 ntdll。
    主线轮把 regfile 读文件出错的 6 句搬进了语言文件（ADR 0213 第十八轮，`core.regfile.error.*`，`read_file_with`、`parse_with`）：英文系统下坏的 .reg 报英文，中文和以前一字不差。新一组底座第一轮修了 Codex T-290 挑出的三处（ADR 0249「后来」：先删再清「正在删」、按名字找的前后看 `GONE`；带 FILE_DELETE_ON_CLOSE 的关了等别的打开；照 POSIX 删记在文件上）：整卷 1876 / 1937、按调用 60 / 69，share_all_delete_on_close 对了。第二轮见下一条。
    主线轮搬了运行日志的最后一行和开头的启动记录（ADR 0213 第十五、十六轮）：英文系统下标签和设置那一行都是英文，中文和以前一字不差；两头的框「==== Keainie 启动记录 ====」「==== 下面是程序的输出 ====」不翻，诊断按它们找，新旧日志都认得。主线轮做了注册表预览（ADR 0213 第十七轮）：提醒先按类别去重（`regfile::Risk`，十四类），再搬 30 个键，英文里没有中文了；下一个主线轮搬 regfile 读文件出错的那几句。这一组的主线轮做完了，下一轮回到底座（上面「下一组底座」第一轮）。
    三角形怎么跑：`mkdir -p tri && cp triangle.exe tri/ && ln -s ~/.keainie/components/keainie-dxmt-v0.81-k1/x86_64-windows/{d3d11,dxgi,winemetal}.dll tri/`，
    再在 tri 里 `keainie-base --ntdll-start <运行时>/lib/wine/x86_64-windows/ntdll.dll triangle.exe`。
    3 轮底座以后一轮主线：搬 `keainie_core` 的文字（Codex T-270 的表，先换运行日志的最后一行）。
    GDI 对象（Codex T-247 的题稿在桥上 `研究成果/Codex/成品/T-247/`）。顾问提醒（ADR 0214 第 1 条，按游戏那一片划范围）：
    题分两半，先问游戏窗口要的那一半（GetStockObject 的画刷、系统颜色画刷 COLOR_WINDOW+1、GetDC/ReleaseDC、BeginPaint/EndPaint、擦背景的 FillRect）；
    字体、文字、位图、DIB 是记事本要的，等 D3D11 小程序在底座上画出三角形以后再做。之后主线轮搬 archive.rs、steam.rs 的界面文字（Codex T-252 的表）。
    另记：Codex T-236 建议开子进程改用 `posix_spawn` 加苹果公开的 `POSIX_SPAWN_CLOEXEC_DEFAULT`，默认不带任何 fd，只放要交的，从根上不漏；
    T-238 审完了（X-057，桥上 `研究成果/Codex/成品/T-238/`），这一轮一起修 3 处：同一个文件的两个句柄交过去后在子进程里分成两个对象
    （按父表里同一个 Arc 分组，一组只交一个 fd）；显式清单最多读 65536 字节、超了悄悄截尾（读全或明确报错，先问真 Windows 过长时答什么）；
    暂存要的高位 fd 不够时失败、建管道到标 CLOEXEC 之间别的线程开的子进程会多带一端（posix_spawn 默认关、addinherit_np 按原 fd 留）。
  - **跨进程的命名对象**（排在列文件夹、句柄继承后面；`CreateProcess/after_exit`：子进程打开父进程建的命名事件）。先定路子写 ADR：谁持有名字、
    怎么等、进程结束时谁收；再做句柄继承（`inherit_on`、`inherit_off`，文件可以传 fd，事件跟着上一条）。
    先单问 `probe.exe only CreateProcess`（现在 12 / 15）；`NtTerminateProcess/null_ends_other_threads` 是 ADR 0194 留下的结束别的线程，单独一步；
  - 第四十一批要出的题：`image_other_bits` 拆成 busy、free 两道（Codex T-216 题稿）；计数器跨页、一半能写（Codex T-218 写题稿）；
    `QueryPerformanceCounter` 和 `NtQueryPerformanceCounter` 是不是同一个钟（Codex T-213 的 `inside_win32`）；
  - `QueryPerformanceCounter` 不过桥：借来的 ntdll 自己决定要不要往下调，先读 Wine 的接口（对接），共享数据页的格子只当对接或线索（ADR 0201）；
    跑法：`python3 -I tools/base-bench/run.py <keainie-base> <rt-0012 的 ntdll.dll> <k7 的 bin> ~/.keainie/envs/k7probe/prefix 7 <结果文件夹>`；
  - 查键第 3 类的并发：另一线程把键和父键都删了，查名还成功、只答最后一段（Codex T-209，`registry.rs` 的 `path`）。
    改成「答成功就一定是整条路径」，补 Codex 那条测试的自己版本；
  - 再挑一个真的开源命令行程序当下一阶段的靶子（Lua 或 SQLite 的 Windows 版），以后先做什么由它卡在哪定，考卷照旧当门禁。
    下载、运行新的第三方程序要用户点头，写在 NEEDS_YOU.md；
  - 查文件第 4 类（Codex T-205：整卷映像 4 道没答，是探针复制自己时问 `FileBasicInformation`，底座只认第 14 类）；
  - 控制台句柄（下面「再往后」第一条；Codex 在桥上做路线 T-204，交了先看）；
  - 注册表接着做：存盘、读 Wine 前缀的 `.reg`、链接跟过去；
  - 重编 ntdll.dll：改 `~/.keainie/build/wine-dev/src/wine`，`scripts/wine-dev.sh build ~/.keainie/build/wine-dev ntdll`（4 秒），
    再 `cp -cR` 一份运行时、换上新的 ntdll.dll（ADR 0193 用的是 scratchpad 的 `rt-0193`）。
  - 再往后：
    - 控制台句柄（写文件 11 道、查卷 1 道）：探针拿 `GetStdHandle` 的句柄写，底座还不认控制台；
    - Codex 审底座找到的（桥上 T-202，只当线索，修法和测试自己写）：共享区提交到一半失败时，几个视图看到的状态不一样
      （`space.rs` 先改共享区再逐个改视图，中途返回）；关掉的命名管道名字一直留在表里。失败时真 Windows 怎么回退先想办法出题问；
    - 程序自己建链接（`NtCreateSymbolicLinkObject`），`\??` 的盘符链接放进名字空间（ADR 0185 的「还没做」）。
  探针先编：`CC=x86_64-w64-mingw32-gcc tools/nt-answers/answers.sh build <探针>.exe`（ADR 0200 起 1429 道）。
  跑整卷：`KEAINIE_BASE_VERBOSE=1 keainie-base --ntdll-start <副本>/lib/wine/x86_64-windows/ntdll.dll <探针>.exe`，
  记分牌两栏各跑一遍：只带 `0001` 的副本（scratchpad 的 `rt-0012`）、再加 `0002` 的副本（`rt-0193`）；
  去掉 `\r` 后用 `compare.awk` 和 `tools/nt-answers/windows/*.tsv` 比，数对上几道。探针留下的临时文件夹叫 `keainie-answers-<Mac 进程号乘 4>`，跑完删掉。
- 下一个主线轮：先 `ioreg -n Root -d1 | grep CGSSessionScreenIsLocked` 看屏幕锁没锁（没有这一行就是没锁），再看多久没人动电脑
  （`ioreg -c IOHIDSystem -d4 | grep HIDIdleTime`，纳秒）。
  **屏幕不锁时先做 B119 的实测（ADR 0274，十分钟）**：`~/.keainie/build/b119/ab.sh before 5`、`ab.sh after 5`（环境 `fpprobe`、运行时克隆 `k7fp` 是测它用的），
  比 `pump_longest`：改前应该有一次 25～45 毫秒的卡顿，改后没有；再 `WINEDEBUG=+display` 跑一次看到「displays unchanged since the last update」。
  过了把 `patches/wine-pending/0013-…` 挪进 `patches/wine/`（README 各加、删一行），删掉 `k7fp`、`fpprobe`、`~/.keainie/build/b119`。
  顺便 `tools/firstwin-probe/run.sh fpprobe 5` 和 `run.sh fpprobe 5 noime` 量解锁时输入法窗多等多少（锁屏约 10 毫秒，ADR 0214 解锁时 159 毫秒）。
  然后照下面做 B95、B107、B96。屏幕锁着时，挑 BACKLOG 里不用用户也不用看屏幕的一项。
  B95 的 macOS 那一边 2026-12-13 测了前 3 种（ADR 0134「实测」）：候选窗口的横向位置定在一次组字的第一次问。
  送按键的权限已经有了（`CGPreflightPostEventAccess`、`AXIsProcessTrusted` 都是 1），不用找用户。
  还要做的，都要电脑空着：
  - `open -W --stdout 结果.txt target/ime-probe/ime-position.app` 补测第 4～7 种；
  - 补丁 0011 v2（Codex 找到 v1 偏左上的原因，T-201）在 Wine 里跑过了（2026-12-13 14:04，ADR 0134「实测：v2」）：
    `comp`、`cand`、`caret`、`edit` 和 Mac 原生一样，`plain`、`off` 照设计；**`custom` 第一次组字还不对**（一次组字里候选窗口定在第一次问，
    那时程序还没报）。还不进 k8，下一个主线轮先做：
    1. `IME_KEYS=":pinyin nihao :wait :show :space :wait nihao :wait :show :space :wait" tools/ime-probe/run-modes.sh imeprobe <结果> custom comp`，
       看 `custom` 第二次组字对不对；
    2. 量按键到上屏的时间（补丁前后），ADR 0134「改主意」第 2 条；
    3. 看 Codex 的 T-211（`custom` 第一次组字的路子）。
    现场都还在：`~/.keainie/build/wine-dev/src/wine` 打着 v2（和 `patches/wine/0011-…` 一样，退回用 `patch -p1 -R`），运行时 `keainie-wine-cx26.3.0-k7ime`
    （k7 的克隆，换了 win32u.so、winemac.so、两个 imm32.dll）和环境 `imeprobe` 是测它用的，测完删掉。v1 的四个文件在 `~/.keainie/build/ime-v1-keep`。
  - 顺便看 32 位程序启动后 macOS 的前台是不是它（B107 的后一半）。
  补丁 0011 全对才和 `patches/wine/README.md` 那一行一起提交，
  再做 B97 的看画面：两条 D3D12 路（`KEAINIE_DXMT=<测试版>` 和 `--graphics wined3d`）各开几个示例对比。
  B98 的第一步做了（ADR 0190）：DLSS 那两个 dll 跟测试版一起编，开关默认关，`tools/nvext-probe/measure.sh` 量过开关前后。
  锁着时 BACKLOG 往下的 B87、B40、B99 都要用户本人，B19、B18 在等日子或用户选路，就挑 BACKLOG 里比值最高、不用用户也不用看屏幕的一项。
  2026-12-13 15:10 锁着，做了 B112 的 Wine 那一半（ADR 0206）：`keainie run` 在真 Wine 上多约 9～14 毫秒（ADR 0207 量法改对以后）；冷启动 1 秒里约 870 毫秒在等 services 挨个起开机服务。
  **下一个主线轮先做 B112 的第 1 条路**（ADR 0206「后来」）：Keainie 起程序前这个前缀没有 wineserver 就先起 `wineserver -p 30`，
  换运行时、改设置、删环境、退出 Keainie.app 时先 `wineserver -k`（补测试）；量留着时的 CPU 和唤醒次数；开关 0 是不留；README 写一句。
  屏幕不锁时，再接着做中文候选窗口（下面这段）。
  54-s2h 已经修好（ADR 0186，补丁 d3d12/0002）；改过的测试版在 scratchpad 的 `dxmt-d3d12/dist/rpo`（加了 nvapi、nvngx 的是 `rpo-nv`），
  下次会话就没了，用 `DXMT_FEATURES="d3d12 nvapi nvngx" scripts/build-dxmt.sh` 重编，或手动触发 dxmt.yml。
- **2026-12-13 11:25 Mac 非正常重启，scratchpad 清空了**（ADR 0198 那轮已照下面重建好；scratchpad 再被清空时照做）：
  - `rt-0012`、`rt-0193`：`cp -cR` 一份 k6 运行时，换上 `scripts/wine-dev.sh build ~/.keainie/build/wine-dev ntdll` 编的 ntdll.dll
    （`rt-0012` 只打 `base/wine-patches/0001`，`rt-0193` 再加 `0002`；开发目录里现在两个都打着）；
  - 整卷脚本：后台跑 release 的 `keainie-base --ntdll-start`，180 秒停掉，去掉 `\r`，`compare.awk` 打分，
    删探针留下的 `keainie-answers-<Mac 进程号乘 4>`；
  - 三个 cargo 编译目录（release x86_64、x86_64 测试、arm64）重新编。
- 节奏：3 轮底座配 1 轮主线。B110（32 位画图提速）要 Wine，恢复前测不了；B95（中文候选窗口）里不用 Wine 的部分做完了：补丁 0011 写好、编译过（[ADR 0134](adr/0134-ime-position-before-each-key.md)），等恢复后验证。上一组 3 轮底座（程序的内存、共享内存和文件映射、映射 exe 和 dll）做完了；主线一轮做了 B96（[ADR 0138](adr/0138-chromium-switch-on-direct-launch.md)，等恢复后实测）；这一组底座 3 轮做完了：exe、ntdll.dll 登记进内存表，进程数据块、线程数据块、启动参数登记进去，保护页和栈往下长。主线一轮做了 B105（短链改目标，[ADR 0142](adr/0142-short-chain-releases-idle-performance.md)，只改文档）。这一组底座第 1 轮：线程的栈从内存表要（ADR 0143）；第 2 轮：Windows 代码换到这个栈上跑（ADR 0144）；第 3 轮：照顾问复盘停下往上叠，修了两道题（ADR 0145）。主线一轮：排好验证队列，让真 Windows 答了异常的 25 道题（ADR 0146）。这一组底座第 1 轮：照答案改栈用完的位置（ADR 0146）；第 2 轮：名字空间的题挪成单题、定做法（ADR 0147）；第 3 轮：写名字空间，arm64 上 31 道全对（ADR 0147）。这一组底座第 1 轮：名字空间第二批 20 道边角，照答案改（ADR 0147）；第 2 轮：查进程、查系统、查时间挪成单题，量保留的格子，底座写好（ADR 0149）；第 3 轮：查线程挪成单题，底座有了线程对象（ADR 0150）。主线一轮：B111 的后半，盘符用完时收回指向已经不在了的文件夹的那个（[ADR 0151](adr/0151-reclaim-drive-letters-whose-folder-is-gone.md)）；前半要改 Wine，等恢复。这一组底座第 1 轮：问主线程从哪开始跑，底座记住每条线程当的是谁（ADR 0152）。第 2 轮：出题这一侧扛得住会崩的机器（ADR 0153）。第 3 轮：查令牌挪成单题，底座有了进程的令牌（ADR 0154）。主线：B112 Keainie 这一半，启动程序只查要用的那一个运行时（ADR 0155）。这一组底座第 1 轮：查卷挪成单题，底座分得清磁盘、管道、控制台（ADR 0156）。第 2 轮：按名字查属性，底座有了盘符和文件名（ADR 0157）。第 3 轮：打开已有的文件（ADR 0158）。主线：B112 再快 12 毫秒，找标记用 memchr、启动前不再扫所有进程（ADR 0159）。Rosetta 恢复：x86_64 上跑通底座，第 ① 关过了，单题 21 / 28（ADR 0160、0161）。主线一轮（在前）：B97、B98 查清楚了：D3D12 测试版不另钉提交，同一份 v0.81 源码打开编译开关；DLSS 那部分的许可证和影响（[ADR 0148](adr/0148-dxmt-d3d12-same-source-build-flags.md)），编要等能推送。底座 3 轮：第 ② 关定路、开关做好、线程数据块照 Wine 排（ADR 0161、0162）。主线一轮：B110 做完，32 位 DXMT 关掉 SJLJ 异常登记，32 位 bgfx 快 67～81%，发布 k2 等用户同意（[ADR 0163](adr/0163-dxmt-32bit-without-sjlj-registration.md)）；下一轮主线是 B95。底座这一组第 1 轮：配盘，找到 kernel32.dll（ADR 0164）。第 2 轮：API 集合表（ADR 0165）。第 3 轮：NLS 表、Wine 清栈先碰页（ADR 0166）。主线一轮：B96 在真的 Wine（k7）上用探针确认了 5 种情况（ADR 0138）；B95 的候选窗口探针要前台，锁屏时测不了（安全输入在 loginwindow 手里），等用户在时再跑 `open -W --stdout 结果.txt target/ime-probe/ime-position.app`。底座这一组第 1 轮：`NtContinue`，hello.exe 经 ntdll.dll 自己的启动流程跑完（ADR 0167）。第 2 轮：`NtCreateFile`，单题 21 → 22（ADR 0168）。第 3 轮：`NtCreateEvent`，单题 22 / 28 → 23 / 29，整卷对上 180 → 187（ADR 0169）。之后的主线轮做了 B97 的第一步（ADR 0170；B95 要屏幕没锁，B96 等用户看窗口）。新一组第 1 轮：`NtDuplicateObject`，单题 23 / 29 → 24 / 30，整卷对上 187 → 196（ADR 0171）。第 2 轮：`NtReadFile`，单题 → 25 / 31，整卷对上 → 202（ADR 0172）。第 3 轮：`NtCreateNamedPipeFile`，单题 → 26 / 32，整卷越过 CreatePipe、对上 → 584（ADR 0173）。主线一轮：B111 的前半，程序所在的 Mac 文件夹不在任何盘上时 Wine 不再崩溃、程序找得到自己（补丁 0012，[ADR 0174](adr/0174-paths-outside-every-drive.md)，随 k8；B95 还是因为锁屏测不了）。底座这一组：保护页交给程序（ADR 0175）、处理器信息（ADR 0176）、读写到哪了（ADR 0177）；主线一轮：B107 的前一半（ADR 0178）。底座这一组：等一个东西触发（ADR 0179）、看一眼管道（ADR 0180）、睡一会儿（ADR 0181）；主线一轮：B97 拿 bgfx 的 56 个示例当真的 D3D12 程序，DXMT 测试版跑通 54 个（ADR 0182；B95 还是锁屏测不了）。新一组底座第 1 轮：句柄的标志和对象的信息，单题 31 / 37 → 33 / 39，整卷对上 1039 → 1113（ADR 0183）；第 2 轮：启动时把 ntdll.dll 放进 `\KnownDlls`，整卷对上 → 1120（ADR 0184）；第 3 轮：会话目录和符号链接，单题 → 34 / 40，整卷对上 → 1173（ADR 0185）。主线一轮：B97 的 54-s2h，DXMT 翻 DXIL 改按逆后序翻块（ADR 0186）。新一组底座：标准答案机的两处偶发（ADR 0187）、整卷越过结束进程（ADR 0188）、访问违例交给程序（ADR 0189）；主线一轮：B98 跟测试版一起编、量开关前后（ADR 0190；屏幕还锁着）。新一组底座：除以零这类交给程序、整卷第一次跑完（ADR 0191），商放不下（ADR 0192），程序自己抛的异常改借来的 ntdll.dll（ADR 0193）；主线一轮：屏幕没锁了，B95 的 macOS 那一边测了前 3 种，候选窗口的横向位置定在一次组字的第一次问（ADR 0134「实测」），补丁 0011 还要在 Wine 里验证。新一组底座第 1 轮：开第二条线程，等待真的会等（ADR 0194）；第 2 轮：打开进程的令牌、`NtSetEvent`，底座的令牌算普通用户（ADR 0195）；第 3 轮：进程号、查进程第 18、21 类（ADR 0196）。主线一轮：补丁 0011 在 Wine 里跑过，没过关（ADR 0134「实测：Wine 里」）。新一组第 1 轮：注册表（ADR 0198）；第 2 轮：内存用量和时钟调整（ADR 0199）；第 3 轮：列举子键、列举值、查键（ADR 0200）。主线一轮：补丁 0011 v2，7 种有 6 种对（ADR 0134「实测：v2」）。新一组第 1 轮：量性能（ADR 0203）。第 2 轮：看时间（ADR 0204）。第 3 轮：睡和等省读钟（ADR 0205）。主线一轮（屏幕锁着，B112）：Wine 第一次打开的 1 秒花在哪（ADR 0206）。

## 探路记录（ADR 0212）
探路轮从干净的 main 在本机另开分支（`git worktree add -b explore/<名字> <scratchpad>/explore-<名字> origin/main`），不推、不合并。
每次一行（Codex T-226）：日期和第几轮、起点提交和运行时、临时补了什么、最小的输入和实际结果（没改就通、粗补后通、没接通、没验证分开写）、下一题。
- 2026-12-13 第一轮（分支 `explore/wine-cli`，本机，起点 9365dd0，运行时 rt-0012）：在底座上直接跑 Wine 自带的命令行程序（`keainie-base --ntdll-start <rt-0012>/lib/wine/x86_64-windows/ntdll.dll <同一个文件夹>/cmd.exe /c …`）。
  **什么都不改就能跑**：`sort`（从标准输入）、`findstr`、`cmd /c echo`、`ver`、`exit 7`（退出码对）、`set`、`reg query`、cmd 开子进程、`echo x > t.txt & type t.txt`。
  **看着能跑其实没接上**：管道 `echo zz | sort` 有输出，但 `zz` 是 echo 直接写到屏幕的，sort 读的是外面的标准输入（两边没连起来）；cmd 的管道要把句柄继承给子进程，底座还没做（`CreateProcess/inherit_on`），所以继承比原来想的要紧。
  **粗补三处就能跑**：电脑名那几个注册表项 → `hostname`、`whoami`；`NtQueryDirectoryFile` 第 63 类 → `dir /b`、`attrib`、`del`；第一个进程给 `PATH` 等环境变量 → `where`。
  **还卡着**：`NtQueryInformationFile` 第 5 类（`sort a.txt`）；`vol`、`dir` 卡在 `GetVolumeInformationW` 走的 `NtDeviceIoControlFile`；没做的还有 `NtWaitForMultipleObjects`、`NtSetInformationProcess`、`NtQueryDefaultLocale`。
  学到的：真程序最先缺的是列文件夹、文件信息、起始环境、句柄继承，跨进程的命名对象没碰到；定型轮的顺序照这个排（见上面「现在在哪」）。
- 2026-12-13 第二轮（没开分支，什么都没改；起点 77d5fa0，运行时 rt-0012）：列文件夹做完后，在底座上用 cmd 跑 25 条命令，再直接开两个带窗口的程序。
  **没改就通**：`dir /b`、`type`、`more`、`md`、`cd`、`del`、`for %f in (*.txt)`、`if exist`、`date /t`、`time /t`。
  **没接通**：外部命令全都「不认识」（`sort a.txt`、`find`、`fc`、`xcopy`、`tasklist`、`whoami`、`hostname`、`ipconfig`、`where`、`attrib`），
  因为第一个进程没有 `PATH` 这些起始环境，**这一项卡住的程序最多**（没环境也传不进 `WINEDEBUG`）；
  `copy` 卡在 `NtQueryInformationFile` 第 4、68 类，`rd` 卡在 `NtSetInformationFile` 第 13 类（文件夹待删）；
  `echo zz | sort` 卡在 `NtSetInformationProcess`（句柄继承那边），现在直接失败、退出码 255，不再假装能跑；
  不带 /b 的 `dir` 和 `vol` 卡在 `GetVolumeInformationW`（Wine 的 cmd 先印卷名和序列号，失败就整条退出；参考 Wine：`programs/cmd/directory.c`），
  卷信息在 Wine 里走它自己的挂载管理设备（`NtDeviceIoControlFile`），是一道较深的墙。每条命令都先报 `NtSetDefaultLocale`、`NtQueryDefaultLocale` 没做（不挡路）。
  **带窗口的**：`notepad`、`winver` 最先缺 `NtAddAtom`（全局原子表），接着在一个空指针附近读 0x3e 出错。底座还完全没有 win32u 那一张系统调用表，
  窗口、消息、画图都在那里，是另一个量级的活，先要一条 ADR 定「借 Wine 的 win32u 还是自己写窗口层」，现在不动。
  下一题：定型轮先做第四十二批（句柄继承、不等配额），再出第四十三批（文件的基本信息第 4 类、第 68 类，文件夹待删第 13 类，默认区域设置），
  起始环境要先写 ADR（第一个进程拿到哪些变量、从哪来）。
- 2026-12-13 第三轮（没开分支，底座什么都没改；在 Wine k7 上量，起点 6cae186）：窗口这堵墙。自己写的最小开窗程序（注册类、建隐藏窗、显示、
  画一次、消息循环 300 毫秒、销毁），每段之间建一个带名字的事件当记号，`wineserver -d2` 记请求，`+syscall` 记 win32u 系统调用，`+macdrv` 带时间戳看慢在哪。
  **量到的**：建窗口 66～72 毫秒，显示加画 160～176 毫秒。慢在 Cocoa 主线程的往返（每扇 Cocoa 窗口约 13 毫秒）、第一次显示时输入法的 2×2 窗（159 毫秒）、
  每个进程一次的显示设备刷新（两次 VkInstance、88 个注册表值），不在请求次数上。wineserver 请求：开窗到退出 903 次，去掉注册表和文件映射 276 次、40 种，
  还要桌面进程答消息；win32u 系统调用 49 种（notepad 头 6 秒 90 种、1548 次）。Codex T-233 的「约 15 次、连销毁约 22 次」只数了 12 种，实际多得多。
  **定了**：[ADR 0214](adr/0214-own-window-layer.md)，自己写窗口层（底座直接答 win32u 的系统调用，窗口用 AppKit），不对接 wineserver 的窗口协议。
  下一题：系统回调（`NtCallbackReturn`）和 win32u 的系统调用表；先出第一批窗口题（窗口过程收到的消息、顺序、参数），先验证 GitHub 的 Windows 机器能不能建窗口。
- 2026-12-13 第四轮（没开分支，底座什么都没改；起点 b6d2fa2，真 Windows 经 ask-windows、Wine k7、底座 rt-0012）：GitHub 的 Windows 机器能不能开窗口、答窗口题。
  写了不算分的 `tools/nt-answers/window.c`（`answers.sh build-window`，工作流里跑两遍，20 秒没完自己退出）：注册类、建窗口、显示、画一次、空收 200 毫秒、
  改大小、销毁，每段记窗口过程收到的消息号；另打会话、窗口站、桌面、屏幕。
  **真 Windows 能**：会话 2、WinSta0 看得见、Default 桌面、1024×768、一个显示器；窗口拿得到前台和焦点。两台建、显示、画、改大小、销毁五段一模一样，
  两遍也一样；空收的那一段会变（外壳要图标、每台自己分的注册消息号），以后出题不比这段。答案在 `tools/nt-answers/window/`。
  **Wine k7**：两遍一样，建窗口一段和真 Windows 一样，显示、销毁各差几条（ADR 0214「后来」）。
  **底座没接通**：win32u 的系统调用（编号 0x1000 起，不在 ntdll.dll 的表里）一律悄悄答 C0000002、不说一句，程序把这个状态码当成了窗口句柄，
  接着在 Rosetta 里崩（退出 134）。
  学到的：窗口题可以在 GitHub 上出，不用麻烦用户和顾问的桌面机；窗口层第一步先让不认识的编号说出来（哪个编号、第几次），再接 win32u 的表。
  下一题：第一批窗口题（照这五段，消息号加几个稳定的参数，记进 windows/ 算分），和窗口层的第一步一起做。
- 2026-12-18 v5-1（分支 `explore-files`，本机，起点 89d19c9，运行时 rt-0013）：7-Zip 解 5344 个文件，底座 4.5 秒、原生 0.52 秒，追读写文件这一层。
  取样（`--features count`）三处：**几个进程共用的表**（ADR 0244）占 26%，表存在盘上、几天下来 16384 项里 16376 项是用过又空了的，一项没用过的都没有，
  每次找都走完整张表（数过：一次找平均 1 万 2 千步）；**按确切名字查目录**占 16%，7-Zip 解每个文件前查一次，底座把整个文件夹读一遍；
  **路径一层层取信息**，每层 `lstat` 加 `stat`，十几层深的路径每开一个文件二三十次。
  改法：占槽时清扫空项（在用的项和找它要走过的留着，不拿锁读的人照样找得到）、关文件时空了的项收拾掉；盘不分大小写时确切名字先 `fstatat`，没有就不读；
  整条路径先 `stat` 一次，答案和一层层走一样时用它。**成了：4.5 → 2.0 → 1.1 秒**，解出来逐字节一样、修改时间一样。直接进 main（三处都小，测试补齐了）。
  学到的：慢的地方不是想的「系统调用多」，是两处平方级的算法；取样先于猜。整轮检查分数不变。
- 2026-12-26（M11 收尾时的探路，独立小程序，没动底座代码；原型在本机草稿夹，定型时重写）：盯文件夹能不能不等 FSEvents，直接从内核和自己人那里听。**行一半**。
  **行**：名字上的事（建、删、改名、搬）。造忙（fseventsd 占一两个核）时盯上 1.2 秒后建一个文件，120 回里 FSEvents 有 118 回 12 秒没声；自己人动手时自己说、kqueue 听到就重列一遍，两条都是 0 回没声，中位 0.05 和 0.21 毫秒。
  三条来源合起来的原型（只盯一层）：自己人动的 9.7 万件一件没少说，多说 1 件（没查是哪来的）；232 回说完的样子都和盘上一样；随机搬动 78 回全对。
  **不行**：Mac 上别的程序改文件内容，只有 FSEvents 会说，忙时照样晚、照样没声。
  代价：说的人有人听时多 2.1 微秒（建一个文件本身 44 微秒），没人盯时量不出；重列一千个文件 0.6 毫秒。描述符够用，可是全机的 vnode 上限平常就是满的，一个程序不该占三万。
  **没试**：带子文件夹的树（最大的一块）、动手的人半路死了、圈满了、网络盘和 exFAT、接进底座以后的快慢。
  定型照这个搭：每个盯着的人记一份说给程序听的样子，只许一步步走到盘上现在的样子，说一件改一件；三条来源都服从它，去重就不用另写规矩。
- 2026-12-26（M8 的头一把，两轮，提交存在本机 `refs/keep/arm`，小程序和脚本在它的 `base/arm64-probe`，没合进 main）：arm64 的 Windows 程序能不能不经 Rosetta、直接用 Mac 的处理器跑。**行**，到控制台程序这一段。
  官方 7-Zip 26.06 arm64 在底座上自检、真压真解 103 个文件，和 Mac 版互相解一字不差；自己编的小程序（线程、读写文件、断点、访问错误、C++ 抛接、APC、现写现跑）40 遍全过。另写 991 行，动了 21 个文件。
  **墙一，x18**：Windows arm64 拿它放 TEB，平常进一次内核就被清零（缺页、异常各 2 万次全丢）。苹果公开头文件 `os/arch/arm64.h` 的 `os_set_custom_x18_abi_enabled`（macOS 26.4 起，自签带一条权利）打开以后一次不丢，开关一对 5 纳秒，不用改写指令。
  **墙二，16 KB 的页**：7-Zip 里「又写又跑」挤进一页的一处没有，Python 32 个文件里两页；撞上的靠出错信号来回换权限，一回约 12 微秒。
  **快慢**（总管重跑，7-Zip 压缩，1 线程／8 线程）：比经 Rosetta 的 x64 版快约 23%／22%（解压快得少，3%～19%），和 Mac 原生版差 5% 以内；冷启动 34 → 14.5 毫秒，建线程 79 → 37 微秒；抛异常 0.23 → 2.5 微秒，慢十倍，还没治。
  以前写的「Rosetta 慢 2 倍」对这一样不成立：这台机器上是两成多。
  **还没有的**：窗口、子进程、挂起线程、栈溢出、32 位（低 4 GB 要苹果签发的授权）；macOS 26.4 以前、苹果公证收不收那条权利没查。
  **决定因此变的**：离开 Rosetta 不再是「整套推倒」，系统这半边能走；剩下的大头是把 x86 的指令自己翻译。下一把赌它。
- 2026-12-26（M8 的第二把，提交存在本机 `refs/keep/arm-x64`，代码和脚本在它的 `base/x64-probe`，没合进 main）：x86-64 的程序，能不能由我们自己翻译成 arm64 来跑，不经 Rosetta。**行**，到命令行程序这一段。
  官方 7-Zip 的 x64 版整份提前翻好（25 万条指令，35～40 毫秒），出去的调用直接落到 arm64 的系统 dll；11 种格式、104 个文件和 Mac 版互相解一字不差，随机的指令段和 Rosetta 对了七十多万段。翻译本体 396 行。
  **快慢**（总管重量五遍，Rosetta 是 1）：压缩 1 线程 0.84、8 线程 0.75，解压 0.94、0.97。
  **贵在哪**：内存先后最贵，压慢 13%～31%（栈不带）、解慢 4%～5%；带先后的 SSE 装存慢四倍，游戏会疼在这里；标志位算到有人用为止就行，每条都算全要慢三成；返回地址用影子栈和查表差 2% 以内。
  苹果管内存先后的接口是公开的（`mach/mach_traps.h`），可是要苹果签发的 `com.apple.developer.cross-architecture-support`，自签打不开（见 docs/research/post-rosetta.md）；换成带先后的装存指令，不靠它也对。
  **还没有的**：C++ 异常的展开、程序自带的 x64 dll、窗口回调、TLS、x87、AVX、程序现写的代码、32 位；0/0 的非数正负号和 x86 相反。
  **决定因此变的**：翻译自己写，不拿 FEX 当组件。下一把赌「软件自己的代码翻译、系统 dll 和底座全是原生」能不能比整条都经 Rosetta 快；先给六款软件分账，系统那边占不到三成就先不赌。

## 目标
从零写出自己的 Windows 底座，把闲着的性能放出来。用户的原则：「短链原则不在短，在创造性的留出与释放性能。」
收益看减少多少等待和往返，不看少几层。
算过一笔账（B108）：图形程序一帧里，系统调用和 wineserver 请求合计不到 1%，**省这两种桥几乎不会提高帧率**；能赚的是启动（约六分之一的时间在问 wineserver）
和等待、读文件多的程序。D3D 到 Metal 走的是另一种桥（unix 库调用），还没数，不在这个结论里；提高帧率的线索多半在占满的渲染线程上。

## 造桥的原则
1. 先数人流，先写走得最多的。
2. 能不过桥就不过：只关本进程的事在进程里解决，真要跨进程的才找协调者。
3. 要过就成批过，能不等就不等。
4. 每种请求自带次数和耗时计数，默认关。
5. 通用：不认游戏名，不认芯片型号；每个 Windows 行为都有公开文档或真 Windows 的实测当依据，写在代码旁边。
6. **不是抄 Wine**（用户的话，顾问转达；ADR 0201）。Wine 的源码只回答「借来的 Wine dll 要底座交什么、怎么交」（**对接**：TEB、PEB 的格子、
   unix 侧调用的参数、交异常的栈）；文档没写的编号、结构排法可以从 Wine 的头文件先拿（**线索**），真 Windows 答过才算；
   「Windows 该怎么做」只看文档和标准答案。底座里面怎么做，从性能和简单出发自己设计，照了 Wine 的做法的算**借思路**，以后重新看。
   ADR 和注释里写「照 Wine」时，括号写明是哪一种。
7. **快不快要量**：记分牌除了「对上几道」，还有一栏性能，是底座和 k7 在同一台 Mac、同一个 x86_64 程序里比，慢了也照实记（ADR 0201、0203）。

## 知识地图
依据分四种：文档（微软公开文档）、实测（真 Windows 上的结果）、参考 Wine（读了源码，只用于 Wine 的内部接口）、还不知道。

| 问题 | 现在知道的 | 依据 |
|---|---|---|
| unix 侧启动时要从 ntdll.dll 取什么 | 12 个导出：`LdrInitializeThunk`、`RtlUserThreadStart`、`KiUserExceptionDispatcher`、`KiUserApcDispatcher`、`KiUserCallbackDispatcher`、`KiRaiseUserExceptionDispatcher`、`DbgUiRemoteBreakin`、`LdrSystemDllInitBlock`、`__wine_ctrl_routine`、`__wine_syscall_dispatcher`、`__wine_unix_call_dispatcher`、`__wine_unixlib_handle` | 参考 Wine：`unix/loader.c` 的 `load_ntdll_functions` |
| Windows 代码怎么找到 TEB（每个线程的数据块） | 从 `gs:0x30` 取。macOS 自己也用 gs 存线程数据，Wine 把 TEB 的三项直接写进对应位置：`0x30`（自己的地址）、`0x58`（TLS 指针）、`0x60`（PEB） | 参考 Wine：`unix/signal_x86_64.c` |
| 这样写有什么代价 | `0x60` 那一格系统的 `localtime` 会用，Wine 把 `localtime` 换成了自己的。`0x30`、`0x58` 苹果在公开的源码里写明为 Windows 留空，但不是承诺；Go 的运行时也用 `0x30`，进程里不能有 Go 代码 | 参考 Wine；苹果公开的 libpthread、xnu 源码（ADR 0119 补充） |
| 系统调用从 Windows 这边怎么进来 | ntdll.dll 里每个 Nt 函数把编号放进 eax，先看共享数据页 `0x7ffe0308` 的最低位：是 0 就执行 `syscall` 指令（在 macOS 上会进到苹果的内核），是 1 才调用 `0x7ffe1000` 里写着的函数。**所以共享页要先放好**，而 Mac 程序默认禁用低 4 GB，要在链接时留出来（ADR 0129）。参数在 r10、rdx、r8、r9 和栈上。编号的高位选表（0 是 ntdll，1 是 win32u），低 12 位是表里的序号。k6 的 ntdll 在返回后依赖 `gs:0x30` 仍然指着 TEB | 参考 Wine：`unix/signal_x86_64.c`、`include/wine/asm.h`、`loader/main.c` |
| 过一次桥有多贵（k6） | 程序调用自己的函数 2 纳秒，调用系统 DLL 里的小函数 2～3 纳秒，一次最便宜的系统调用（等一个已经好了的事件）约 86 纳秒，两个线程用事件叫醒对方一个来回约 4.6 微秒，问一次 wineserver 约 8～10 微秒 | 实测：[nt-traffic.md](research/nt-traffic.md)、[mach9-compare.md](research/mach9-compare.md) |
| 第一次映射 exe、dll 时谁改重定位 | 带 DYNAMICBASE 的：真 Windows 由系统改好，返回成功，文件头的 ImageBase 也改；同一个映像的第二份视图不再改，返回 40000003。Wine 留给 ntdll.dll 改。不带 DYNAMICBASE、或者去掉了重定位的：系统不改，返回 40000003 | 实测：[nt-answers.md](research/nt-answers.md) 的 `image_*` 题（ADR 0122、0125） |
| 系统怎么记住映像放在哪 | 每个文件第一次要知道时定一个地址，改好内容，以后每次先试那里，同一个文件另建的 section 也一样；没有可执行节的、说了「不执行」的不特意放回去 | 实测：第八批（ADR 0137） |
| 34 种里哪些没有公开文档 | 6 种：NtGetNlsSectionPtr、NtInitializeNlsFiles、NtGetNextThread、NtContinue、NtQueryDefaultLocale、NtSetDefaultLocale。照借来的 ntdll.dll 的约定写，不算分 | 文档网站查不到页面（ADR 0123） |
| 启动时备好的几块内存是什么样 | PEB、TEB、启动参数都是程序私有、已提交、能读能写；PEB 和主线程的 TEB 在同一块里，TEB 紧接着 PEB；启动参数另一块；主线程的栈预留 exe 文件头写的大小，提交的一段下面是一页保护页 | 实测：第九批（ADR 0140） |
| 保护页碰了怎样 | 程序碰：报一次 0x80000001（参数是读写和地址），保护去掉，接着执行时那次读写照做；系统调用碰：程序看不到异常，保护也去掉，写文件返回 C00000E8，查询返回 80000001；线程的栈碰：不报，往下长一页 | 文档「Creating Guard Pages」，实测：第十批（ADR 0141） |
| 线程的栈是什么样 | 预留的正好是 exe 文件头的 SizeOfStackReserve；StackLimit 到 StackBase 连成一整块能读能写，下面一页保护页（0x104），同一块；最下面只预留；往下写时一页一页长，程序收不到异常（`start_stack_*`，[ADR 0143](adr/0143-thread-stacks-from-the-memory-table.md)） | 真 Windows 实测 + 文档「Thread Stack Size」 |
| 异常怎么交给程序 | 记录和上下文放在出错线程自己的栈上、出错时的栈顶以下，处理函数在它们下面跑；64 位上下文 16 字节对齐；改了的寄存器接着执行时生效；出错的地址和指令指针指在出错那条指令上（断点也是）；各种错的状态码和参数见研究页 | 真 Windows 实测：第十一批（[ADR 0146](adr/0146-exceptions-delivered-like-real-windows.md)） |
| 栈用完报在哪 | 和预留多大无关；碰到离底「1 + 保底页数」的保护页时报 C00000FD，底上面的页全部提交，StackLimit 到离底 1 页，最底下一页只预留；保底 = 设的（按页取整）和默认的里大的那个，默认 64 位 2 页、32 位 1 页 | 真 Windows 实测：第十一批 + 文档「SetThreadStackGuarantee」 |
| 文档写着「保留」的格子 | 查之前填满 `A5`，查完和公开函数（`GetSystemInfo`、`GetProcessAffinityMask`、`GetPriorityClass`、`GetSystemTimeAdjustment`）给的值逐格对；没先填，对齐空出来的字节里是栈上剩的，两台服务器答得不一样 | 实测（`q_info.h`，ADR 0149） |
| 按名字找对象 | 没给目录句柄要从 `\` 写起，否则 C000003B；空段、结尾的 `\` 是 C0000033；前面一段找不到 C000003A，最后一段 C0000034；类型不对 C0000024。目录总是不分大小写，section 要带 `OBJ_CASE_INSENSITIVE`；程序建的名字最后一个句柄关了就没了 | 实测（`q_names.h`，31 道）；重名照文档（ADR 0147） |
| 第一条 Windows 指令之前要备好什么 | 第一个 TEB 和 PEB、共享数据页、进程参数（命令行、环境变量、标准输入输出）、主程序和 ntdll.dll 的映像、线程栈、API 集合表 | 参考 Wine：`start_main_thread` |

## 困难地图
每碰到一个难点记三样：卡在哪（能复现的步骤或数据）、它排除了哪条路、下一步试什么。

| 难点 | 卡在哪 | 排除了什么 | 下一步 |
|---|---|---|---|
| 椭圆、圆角矩形区域不是真椭圆（2026-12-15，ADR 0289） | `Window/rgn_ellipse_*`、`rgn_roundrect_*` 43 种：比同样大的椭圆削得多（`(0,0,24,18)` 第一行只有 3 点），有的行左右差一格（`(0,0,10,10)` 第 1 行是 1..6），圆角 `(12,8)` 每行缩 5、2、1、1 | 排除真椭圆在像素中心或整数点取样（`(0,0,10,10)` 的第 1、0 行要求的半径互相矛盾）、Bezier 折线再按多边形填（最好 9 / 27）、Zingl 的整数椭圆（6 / 12）；现在用半轴少 0.8、圆心往里挪 0.4 的椭圆，31 / 43 | 把 43 种每行的左右边界列成表，试「整数中点算法、左右两边各自取整」和「八边形加取样」两族，Python 搜参数；对上了换掉 `Region::round_rect` |
| `MM_ANISOTROPIC` 的缩放（2026-12-15，ADR 0289） | `Window/clip_scaled`：SetMapMode 后裁剪、LPtoDP 要缩放，底座只认原点（`NtGdiGetAndSetDCDword` 子号 524296 还没接） | — | 先出题问 SetMapMode、SetWindowExtEx、SetViewportExtEx 以后 LPtoDP、GetClipBox、画出来的样子，再把 `compute_xform` 从原点换成整个变换 |
| 出错框的错误图标（2026-12-15，ADR 0290） | `MB_ICONERROR` 的图标没画：借来的 user32 `LoadIcon(NULL, IDI_HAND)` 装 user32 的图标资源，底座的形状和装法还对不上（和 ADR 0287 的光标资源一样） | — | 先在窗口题里问 `LoadIcon(NULL, IDI_HAND)` 这几个的 `GetIconInfo`（大小、掩码、彩色）和 `DrawIconEx` 画出来的点，再看借来的 user32 的资源怎么摆 |
| 滚动条的棋盘格画刷（2026-12-15，ADR 0290） | DefWindowProc 的 `WM_CTLCOLORSCROLLBAR` 真 Windows 答 3D 面色和 3D 高光交错的图案画刷（`Window/enable_ctlcolor_137` 不是哪个系统颜色的），底座先用两色平均的纯色 | — | 做图案画刷（`CreatePatternBrush`、`CreateDIBPatternBrushPt`）时换成真的棋盘格 |
| user32 画的勾和叉（2026-12-15，ADR 0289） | `Window/edge_frame_check`、`edge_frame_close`：真 Windows 用 Marlett 字形画勾和叉，借来的 user32 用线画、还带抗锯齿的灰 | 排除改系统调用的答案（是 user32 在程序那一侧画的）；不能打包 Marlett（LEGAL） | 先数真程序用不用 `DrawFrameControl` 的勾和叉；要改就照答案的点自己画那几个形状，给 Wine 的 user32 打补丁 |
| 系统光标是 Wine 的资源（2026-12-15，ADR 0287） | `Window/cursor_shape_*`、`cursor_sys_*`：形状、热点和 Windows 的不一样（箭头、帮助、禁止三个正好一样）；pin、person 借来的 user32 没有，IDC_SIZE、IDC_ICON Windows 答 NULL 我们有；LR_SHARED 要 48 的 Windows 给同一个、我们给新的（user32 在程序那一侧先挑大小再问）；不带 LR_SHARED 装系统光标 Windows 失败、我们成；`LoadImage(user32.dll, 32512, LR_SHARED)` Windows 和系统箭头不是同一个，借来的 user32 把 NULL 模块当 user32.dll 分不出来 | 排除「宿主改答案去凑」：大小、模块是 user32 在程序那一侧定的；排除打包 Windows 的光标文件（LEGAL） | 题里已打每个点的样子：照答案自己画一套光标资源（自己的文件、MIT）放进运行时；装法的几处给 Wine 的 user32 打补丁（`patches/wine`），先数游戏里用不用得到 |
| 跨进程的光标状态（2026-12-15，ADR 0287） | `Window/cursor_clip_child_exit`、`cursor_clip_child_take`：子进程关住光标、前台换过去、子进程退出，底座的状态各进程一份 | ~~子进程要的 `NtOpenEvent` 没有~~（ADR 0288 做了，有名字的事件几个进程共用） | 关住的那块、前台在哪个进程放进 ADR 0244 那张共用的表（和以后的跨进程消息一起想） |
| 拥有互斥体的进程被 kill -9，等着的最晚 100 毫秒才发现（2026-12-15，ADR 0288） | 进程没了靠槽的 OFD 锁没了看出来，没人去叫醒等着的；看守线程开着共用的互斥体时每 100 毫秒醒一次再看 | 排除「一直每几毫秒醒一次」（闲着也费电）；`Named/xp_abandoned_*` 是先等子进程结束再看，答案对 | 表里记每个槽的 Mac 进程号，看守线程再用 kqueue 的 EVFILT_PROC NOTE_EXIT 等拥有者的进程，没了马上叫醒 |
| 有文件的有名字的 section 只在本进程里（2026-12-15，ADR 0288） | `CreateFileMapping(文件, 名字)` 别的进程按名字打开找不到；先预留（SEC_RESERVE）的共用 section 提交过哪些各进程各记 | — | 表里记文件的设备号、inode，别的进程按它重新打开同一个文件；先出题问两个进程各自提交一页、另一边看得到没有 |
| 借来的 user32 排的出错框和真 Windows 不一样（2026-12-15，ADR 0286） | `Window/msgbox_*`：MB_OK 的按钮真 Windows 是 ID 2、点了答 1，借来的是 ID 1，发 WM_CLOSE 答 2（真的答 1）；DM_GETDEFID 真的答默认按钮，借来的总是 1；对话框字体真的是 Segoe UI -11；大小、摆放算法不一样 | 排除「底座改系统调用的答案去凑」：这些都是 user32 在程序这一侧自己排的，系统调用答得再对也改不了 | 先数真程序里有多少看 MB_OK 的按钮 ID、返回值；要改就给 Wine 的 user32 打补丁（`patches/wine`，LGPL）照真 Windows 的模板和 DM_GETDEFID，或者以后换自己的 user32 |
| ANSI 窗口的字（2026-12-15，ADR 0286） | DefWindowProcA 的 WM_SETTEXT、WM_GETTEXT 底座只照 ASCII 转，别的字节先照 Latin-1（说一声）；中文系统上的老程序（936）标题会乱 | — | 照 PEB 里的 ANSI 代码页（运行时带的 nls 文件）转；先出题问 936、1252 下 SetWindowTextA、GetWindowTextA 的字节 |
| 等待测试偶发少数（2026-12-15，ADR 0286 那一轮） | `wait_all_whole` 的 `all_never_puts_back_what_it_took`：整个工作区一起跑、机器负载 5.5 时 arm 上错一次，「变了」的次数比设的次数少（断言消息里的减法溢出）；单独跑 5 次都过 | 排除这一轮的改动（没碰等待；r336、r337 的整轮检查都过） | 看两次 set 挨得很近时 generation 会不会只加一次；先把断言消息里的减法改成有符号的，打出差多少 |
| 子系统版本 10.0 的程序开不了（2026-12-15，ADR 0285） | 把探路题拷一份、exe 头的子系统版本和系统版本都改成 10.0，真 Windows 开子进程答 c000007b（映像格式不对），6.0 的能开 | 排除「只改子系统版本」（第二版只改它，10.0 的也是什么都没打） | 用 MSVC 链接器默认的组合（子系统 6.0、系统 6.0）和 10.0 / 10.0 加 MajorImageVersion 几种出题，看是哪一项让装载器不认；底座现在照开 |
| 缺字找别的字体时的宽（2026-12-15，ADR 0284） | 「中」在 Tahoma、Segoe UI、宋体、微软雅黑下宽就是每 em 像素；Arial、Times 下 -14 是 15、-16 是 15、-20 是 18、-24 是 22，正的字高也不一样（`Window/text_cjk`） | 排除「照基础字体的每 em」（Arial 对不上）；还没试链到哪种字体、按谁的行高缩放 | 拿 `text_cjk` 的 72 个数对几种猜法（链到宋体、雅黑、MS UI Gothic，按基础字体的 win 行高或 em 缩放），先写 Python 拟合 |
| Mac 自带的字体和 Windows 的版本不一样（2026-12-15，ADR 0284） | Tahoma、Verdana、Microsoft Sans Serif、Trebuchet、Comic Sans、Georgia、Impact：字形数、最宽（head 的 xMax - xMin）、Impact 的平均宽（OS/2 第 1 版）、win 行高、VDMX 都不一样，度量差几点 | 不能打包、下载微软的字体（LEGAL）；同名同版本的 Arial、Courier New、Arial Black 一点不差，说明规矩是对的 | 只记差多少；用户自己装了的字体（`~/Library/Fonts`）以后照用；Segoe UI、微软雅黑的替身挑度量最近的 |
| 假的粗体的轮廓差一点（2026-12-24，ADR 0284） | `GetGlyphOutline` 要轮廓：自己造的小字体 fat 7% 的数差过 5/64 像素；`base/crates/nt/tests/hint.rs` 每回打出来 | 排除「照整圈套在里头的算洞」（205 圈错 31 圈，从最右边的点往右数边错 19 圈）；方向和字号无关 | 专门造两圈半叠着、一点点挪开的字体再问 |
| 点阵字体（2026-12-15，ADR 0284；hinting 2026-12-24 做了，画字还没用上） | MS Sans Serif、System、Terminal、Fixedsys、Courier 在 Windows 上是 .fon | 照比例四舍五入；用 CoreText 的宽 | 点阵字体的几个常用字号单独出题记下宽 |
| 粗线的确切几点（2026-12-15，ADR 0283） | 用离线段的距离算（半径 宽/2 - 0.25，偶数宽往左上挪半格）：宽 3 横线、宽 5 竖线、长度是零的、拐角、框都对，宽 4 横线差 3 点、宽 3 斜线每行少 1 点、宽 2 横线头上差 1 点、偶数宽的竖线斜线两边不对称；`line_wide`、`line_wide_more`、`line_styles_more`、`line_wide_even` 四道对不上 | 排除了真正的圆（半径 宽/2）、半径 (宽-1)/2、拿笔头形状沿着细线盖章、线在像素角上 | 拟合轮廓多边形：中间一条加两头的圆（几个顶点），顶点取整，再照多边形填的规矩（左、上边上的算，右、下不算）；6 组实测都在 `w_line.h` 的答案里 |
| HALFTONE 缩小不是取平均（2026-12-15，ADR 0282） | 真 Windows 整数倍缩成一点是平均（4→1、2→1），4→2、4→3 不是：4→3 第二点绿 218，比来源最大的 195 还大，有负瓣；`stretch_halftone` 两道对不上 | 排除了「盖住那块的平均」「上一个挑的点后面到这一个的平均」（两种都对不上 4→2） | 出题量单独一个亮点在不同位置、几种比例时周围几点各分到多少，拟合权重（Codex T-300 探路） |
| 机器忙时睡眠和时钟不准（2026-12-14，ADR 0266 那一轮） | 整轮检查（整卷、窗口、小游戏、测试一起跑）时：`SharedTime/tick_step` 错过一次（最小的一步不在 10～16 毫秒），小游戏 `sleep_1ms` 错过一次（`timeBeginPeriod(1)` 以后 20 次 `Sleep(1)` 平均超过 3 毫秒）；单独跑各 5 遍都对 | TickCount 那道是底座的毛病：按醒来那一刻写，醒晚了下一步就短，改成按格取整（ADR 0231 后来）。睡眠那道排除了「这一轮改坏了」：这一轮没碰睡眠，单独跑 47 / 47 | ~~`NtDelayExecution` 用 `std::thread::sleep`~~、~~等待带超时用条件变量~~ 都换成 kqueue 不合并的定时器（ADR 0267、0268）；~~程序要了 1 毫秒精度时开时间约束调度~~（ADR 0269，占满时 1.02 毫秒）。还卡着：借来的 kernel32 里 `timeBeginPeriod` 是空壳、进不了 ntdll，大多数游戏用的正是它。排除了：底座里猜（看不到程序要没要）。下一步试：给运行时的 kernel32 打补丁（`patches/wine` 里有别的没提交的改动，等它落地），或者底座装 kernel32 时把这个导出换成自己的 |
| Mac 的键盘鼠标手柄接进来（WM_INPUT、WM_KEYDOWN 这些，2026-12-14，ADR 0261 后的下一步；顾问提醒） | 底座还没有真的输入，原始输入只能登记 | 排除 IOHIDManager、CGEventTap：要「输入监控」「辅助功能」权限，会弹系统授权框，违背用户方便 | 自己窗口的 NSEvent（deltaX、deltaY）；锁鼠标用 `CGAssociateMouseAndMouseCursorPosition` 加隐藏光标；手柄用 GameController（GCController）；只在前台收；和键盘布局（UCKeyTranslate）、中文输入法一起做 |
| ~~fail-fast：`int 0x29` 照真 Windows 结束进程（2026-12-14，ADR 0264）~~ 做了（ADR 0265） | 共享数据页的 PF_FASTFAIL_AVAILABLE 真 Windows 是 1，底座先答 0：底座的信号处理还不认 `int 0x29`，答了 1 运行库出错时就会变成交给程序的访问违规 | 不能先答 1 再说（出错时比现在糟） | 先出题：子进程 `__fastfail(7)` 以后的退出码（C0000409）、异常处理有没有被叫到；底座在信号里认出 `CD 29` 直接结束进程，再把第 23 格改成 1 |
| TranslateMessage 只有美式布局（2026-12-14，ADR 0258 的已知限制；顾问提醒） | `base_nt::keyboard::us_character` 写死美式、没有按住的键：法式、德式这些键盘的人打字会出错字（比如法式 AZERTY 按 A 的位置得到 q） | 排除了照 Windows 的布局表自己抄一份（要的是用户 Mac 上正在用的那个） | 接 Mac 键盘输入时一起做：照 Mac 当前的输入源换字（Carbon 公开的 `TISCopyCurrentKeyboardLayoutInputSource` 加 `UCKeyTranslate`），和中文输入法那条主线一起；按键状态（Shift、Caps Lock）同时做 |
| 真 Windows 2025 的 32 位：硬链接出错时 IO_STATUS_BLOCK 一遍写一遍没写（2026-12-14，ADR 0257 那一轮） | 运行 49420606590：`link_exists`、`link_open_target_replace`、`link_self`、`link2_ex_*` 等 7 道，第一遍 `set=C0000035:C0000035:0`，第二遍 `C0000035:A5A5A5A5:a5a5`；ADR 0254、0256 那几次 2022、2025 的 64、32 位都是写了。和下面「2025 上 NtReadFile 一遍写一遍没写」像是同一类 | 排除了题本身（同一个 exe、同一台机器的两遍） | 再碰到就数一数 2025 上各题写和不写的比例；考卷照写了的答（2022 一直写），底座不改 |
| ~~小游戏题：投给自己的按键、鼠标消息窗口过程收不到~~（2026-12-14，ADR 0257；**ADR 0258 解决**） | `PostMessageW` 进了队列、`PeekMessageW` 取得到，窗口过程没被调 | 排除了投递本身 | 解决：DispatchMessageW 问的是 `NtUserMessageCall` 的 0x3001（取派发参数），照 `win_proc_params` 摆好；TranslateMessage 照美式布局换 WM_CHAR |
| ~~小游戏题：改窗口大小没反应、客户区算小了~~（2026-12-14，ADR 0257；**ADR 0259 解决**） | `NtUserSetWindowPos` 没做；`AdjustWindowRectEx` 走 `NtUserCallTwoParam` 的 AdjustWindowRect 子号，底座没做，矩形原样 | — | 解决：子号表进对接表，`window_rect` 和 `client_rect` 反过来；`place` 照真 Windows 的改大小、大小没变、只挪三种发消息 |
| ~~小游戏题：XAudio2 建好以后进程退出码 5~~（2026-12-14，ADR 0257；ADR 0262 查清；**ADR 0263、0264 解决**） | 枚举器的类登记好了（种子）；退出码 5 是访问违规 C0000005：建主声道时 xaudio2_9.dll 偏移 0x181a9 读空指针。`GetDefaultAudioEndpoint` 答 80070490，驱动没报出设备 | 不是类没登记（种子做了）；不是 XAudio2Create（答 0） | 看 winecoreaudio.so 在底座上载入没有、`get_endpoint_ids` 答什么；Mac 上有扬声器，接上后 Wine 的 FAudio 拿得到设备就不会走到空指针 |
| 真 Windows 上一道老题两遍答得不一样（2026-12-14） | 运行 49405536139 的 2025 64 位：`NtReadFile/no_position_at_offset` 一遍 00000103 一遍 0、`NtReadFile/empty_file` 一遍写了 IO_STATUS_BLOCK 一遍没写，「各运行两遍」那一步红，那次的新答案不能用 | 不是第五十五批的题，也不是底座的问题 | 多数时候两遍一样；再碰到两次就把这两道挪进「两遍可以不一样」的名单（answers.yml），或者改成等它真的做完再看 |
| 点后台窗口的题偶尔多一条挪鼠标（2026-12-14，ADR 0277 那一轮的第二遍） | 运行 49477305981：`activate_default` 2025 版开头多了 `b:84 b:20(b,1,200) b:200`（光标挪过去那一下），2022 版没有；上一轮两遍两版都没有、存的答案也没有。`close_wait_move` 最多等 500 毫秒，这次那条移动来得更晚 | 排除了底座（底座照存的答案答）；不删题 | 再碰到就把等的时间放长，或者点之前把已经来了的挪鼠标消息全取掉、再等 100 毫秒没有新的才点 |
| unix 库调用（DXMT 这类）的次数数不出来 | Wine 的跟踪只有系统调用和 wineserver 请求，没有 unix 库调用 | — | 写自己的入口时自带计数 |
| 调试 x86_64 程序把 Rosetta 卡住（2026-12-12 13:46） | 开发者模式是关的时候用 `lldb` 启动 x86_64 的测试程序，60 秒超时后停掉它。从那以后，新启动的 x86_64 程序（包括 Wine）全停在启动那一刻，状态 `U`；系统自带的 x86_64 程序和 arm64 程序正常；编译 DXMT、Wine 也会卡，因为 `winebuild` 是 x86_64 的。停掉残留的 `debugserver` 没用，等 40 分钟也没自己恢复。同一秒系统弹了一个要密码的窗口（`SecurityAgent`），17:00 查过，它还在屏幕上，占着键盘焦点，别的程序到不了前台。**它是不是卡住的原因仍是推断**，系统日志没读到 | 不在这台 Mac 上用 `lldb` 调试 x86_64 程序，也不为了证实原因再试一次 | 看系统自己写的崩溃报告（`~/Library/Logs/DiagnosticReports`），里面有函数名，够用。重启后先用 `wine --version` 和一个自己编的 x86_64 小程序确认恢复，再跑别的。**2026-12-13 用户开了开发者模式**（`DevToolsSecurity -status` 是开着的），要密码的那个窗口不会再因为调试工具弹出来；照旧先看崩溃报告，真要用调试器时，先拿一个自己编的 x86_64 小程序、带短超时试一次，看 x86_64 程序还能不能正常启动 |
| Mac 非正常重启（2026-12-13 11:25） | 第一次自动跑输入法测试，刚用带补丁 0011 的运行时打开第一个探针（还没送键），系统日志停在 11:24:47 那一刻，开机记录 `uncleanReboot yes`，没有内核崩溃报告，也没有关机记录。之后同一个运行时又打开了 14 次，都没事。用户没有按重启 | 排除了「送按键引起的」：那次 `ime-keys` 还没运行 | 再出现时先看 `/Library/Logs/DiagnosticReports` 有没有 `.panic`，`log show` 看停在哪；同一个运行时第一次打开时多看一眼。测试前提醒用户存好手上的东西 |
| macOS 的 `write` 碰到坏地址会先写进一半（2026-12-12） | 真 Windows 一个字节都不写；`pwrite` 8 个字节、只有 4 个能读时，文件的前 4 个字节已经变了 | 排除了「不检查、让写的那一步自己发现」 | 已解决：写之前每页碰一下，1.8 纳秒（ADR 0131） |
| 栈用完那道题在 Server 2025 的某些机器上把整个出题程序弄崩（2026-12-12） | 运行 49072490050：`exception/stack_overflow` 两次都是整个程序退出码 C00000FD，停在这道题，32 位一道没跑；十几分钟前同一个镜像版本（20261207.335.1）的运行 49072260268 全部答完 | 排除了「镜像版本变了」（两次一样）、「这轮的新题引起的」（崩在后面的异常组）、「光是 AVX-512」（6 台机器里 AMD EPYC 9V74 有 AVX-512，交异常用 0x1048 字节，离底还剩 10 KB，没崩，ADR 0153） | 已经扛得住：那组挪进子进程，崩了只丢这一组；每遍都先打出处理器和寄存器区大小。2026-12-14 又碰上了（运行 49259542145）：Intel Xeon Platinum 8573C，特性位 0x608e7 带 AMX，带扩展状态的 CONTEXT 0x2d2f 字节（约 11.5 KB）比栈上剩的 10 KB 多，猜得对（ADR 0227「顺带」）。不用再追 |
| 出题程序在 Server 2025 上偶尔崩成 C0000005（2026-12-15，ADR 0293） | 运行 49636740342 第一次：64 位 answers.exe 第一遍答完、第二遍退出码 C0000005，2022 和 32 位都没事；重跑那个作业过了。答题分支上同样的题（第一、二版）跑了十几遍没崩，main 上以前的每次都过，所以最像是这一轮加的 `q_alert.h`（几条线程、按线程号提醒、线程结束了再按号提醒，线程号可能已经给了别的线程），但看不到停在哪 | 排除了「栈用完那道题」（那个是 C00000FD，这台机器那一步也没崩）、「计时器的完成例程留在队列里」（例程只碰全局变量） | 工作流改成哪一遍崩了就打那一遍的最后 8 行（以前只打第一遍）；再碰上先看停在哪道题。 |
| debug 编译的底座走 ntdll.dll 自己的启动流程时整个进程卡住（2026-12-13） | `KEAINIE_BASE_VERBOSE=1` 时 5 次都卡，不带时 5 次都照常崩在线程数据块；release 编译 6 次都没卡。卡住时占满一个核，SIGALRM、SIGUSR1 都送不进去，另开的看门狗线程连一句不申请内存的 `write` 都执行不了，像是卡在 Rosetta 里面（多半是翻译用的全局锁）。卡的位置跟着加的跟踪代码挪 | 排除了栈不够：给信号换 1 MB 的备用栈照样卡；排除了底座的系统调用在转圈：卡住前那个调用（`NtOpenFile`）每一步都打印过，正常返回 | **已解决（2026-12-13）**：线程数据块照 Wine 排到 0x3800 以后不卡了，改回原来的布局又卡。原因是调试输出写出了数据块（ADR 0162「进展」第二步） |
| 内存题偶尔答 C0000018（2026-12-13） | `questions` 测试 17 次里 1 次：`NtMapViewOfSection/address` 先放掉 1 MB、再往里映射，答「地址冲突」。放掉的内存底座直接 `munmap` 还给 Mac，中间底座自己（记答案、Mac 的内存分配器）可能刚好拿走那一段；同一批题一次只跑一组（`turn()`），不是别的测试抢的 | 不是这一轮的改动带来的（只挪了时间；改动前的版本 8 次没碰上，次数太少说明不了） | **解决了（2026-12-14，ADR 0219）**：放掉的盖成 `PROT_NONE` 占位留在底座手里，再要先用留着的；复现测试 200 轮 149 → 0 |
| 子进程环境里多一项 `PROCESSOR_ARCHITECTURE`（2026-12-13） | 第四十四批给子进程 4 项，子进程看到 5 项（空块看到 1 项）；真 Windows 原样到。临时打印核对过底座交出去的块一字不差，多的那项是子进程里借来的 ntdll.dll 启动时自己补的（它里面有 PROCESSOR_ARCHITECTURE、ProgramW6432 这几个字串，ADR 0215） | 排除了「底座读块、传块时加的」 | 找它在 ntdll.dll 启动的哪一步（Wine 源码当线索），看能不能在那一步之前把块交给它而不让它改；不行就等那一步换成底座自己的 |
| 底座上 Wine 的 d3dcompiler_47.dll 装不上（2026-12-14） | 它导入 wined3d.dll（Wine 把 vkd3d-shader 编在 wined3d 里），wined3d 初始化要它的 unix 库 wined3d.so；底座不装运行时自己的 unix 库（ADR 0235），wined3d 拿空句柄调 2 号，初始化失败，`LoadLibrary("d3dcompiler_47.dll")` 答空。真 Windows 的 d3dcompiler 不靠 wined3d | 不用微软的 d3dcompiler 文件（LEGAL.md）；不为 wined3d 单开特例 | 三角形先用编好的着色器绕过去（ADR 0238 下一轮）；之后看运行时编着色器的程序多不多，再在「给 wined3d 的 unix 那一半装一个底座自己的替身」和「换一个不靠 wined3d 的着色器编译器」之间定 |
| 进出底座的固定开销涨了（2026-12-14） | bench 的「编号不存在的调用」ADR 0208 量的是 27 纳秒，现在 45；同一时刻改之前、改之后的底座一样（45、45），Wine 同期看时间 52 → 49。ADR 0242 又碰上：等已经好了的事件 65 → 77、触发事件 64 → 71 纳秒，这两种调用不走新代码，「代码在、不登记」的那份也是 75（空程序启动反而快了 1.2 毫秒）；ADR 0243 没碰这两种调用，又回到 66、65，看时间反过来慢了 4～5 纳秒：坐实是代码摆放 | 不是 ADR 0240 这一轮（交替量过）；整台机器慢了说不通（Wine 没慢）。空程序启动也对代码摆放敏感：ADR 0240 多 21 KB 代码、启动时不多做事，启动慢 1 毫秒（代码在不登记也慢，代码拿掉就不慢） | 拿 ADR 0208 以后每一轮的底座各编一份，交替量「编号不存在的调用」和空程序启动，找是哪一轮涨的；再看 Rosetta 下启动时间和二进制大小、函数摆放的关系。ADR 0247 又碰上：编号不存在的调用 41 → 43 纳秒（交替量两次都是），这条路代码没动，同一版内部就在 41～45 跳，整个基准程序总周期数差不到 0.3%；可以试让热函数对齐（`-C llvm-args=-align-all-functions=6` 这类）或者照热度排函数，量 Rosetta 翻出来的代码对摆放敏不敏感。**ADR 0248 多半找到了**：函数对齐试过，没用；默认 release 切 16 块分开优化，加一个不相干的函数切法就变，别的调用的代码跟着变（等事件 +9 纳秒）；改成一块编以后同一处改动前后一样，几乎每样还快 2%～11%。以后再碰上先看是不是一块编的；下一步可以试 `lto`。ADR 0249 一块编也碰上：读 4 个字节、等事件这些没动的路成对量慢 0.5%～1.9%，一块编只是让同一处改动前后一样，加了代码整体摆放照样会变 |
| Rosetta 碰到连着的 push 中途缺页时交不出异常（2026-12-14） | Lua 官方测试的 calls、cstack、coroutine、errors 在底座上进程直接退出：`rosetta error: unexpectedly need to EmulateForward on a synchronous exception`，出事的指令是函数开头 8 条连着的 push，碰到的是栈的保护页 | 排除了「整个栈一开始就提交」（Wine 的做法）：整卷 4 道启动时的栈题照真 Windows 一页一页长，会变错 | ADR 0241 只把最下面 64 KB 以上的一开始提交，4 个文件 3 次都过；最下面 64 KB 里还是一页一页长，快用完时还可能碰上。有程序在那里退出，再试「提交到只剩最下面一页，用完时照真 Windows 摆」 |
| Wine 的 msvcrt.dll 对只写的文件读不设错误（2026-12-14） | Lua 的 files.lua 第 377 行：只写打开的文件 `f:read()` 该返回错误；Wine 的 `_filbuf` 只回 EOF、不设 _IOERR，微软的设。Wine 和底座都停在这里，真 Windows 走到第 467 行 | 排除了底座的系统调用（NtReadFile 对只写的句柄答 C0000022，和真 Windows 一样） | 底座借的是 Wine 的 msvcrt.dll；等底座有自己的 C 运行库，或者挑能直接用的另一份，再回来看 |
| 文件夹的全部属性（2026-12-14） | NtQueryFullAttributesFile 查文件夹，真 Windows 答的分配量、文件尾是 NTFS 目录索引的大小（这次 0xC000），跟着文件夹里有什么变 | 排除了照搬 Mac 文件夹的大小（APFS 的意思不一样） | 底座答 0（和第 5 类一样）；有程序靠它再说 |
| 开着的文件不能被改名盖掉，只看得到这个进程的（2026-12-14） | 改名替换开着的文件真 Windows 答 C0000022（开着的那个许删、不许删都是，ADR 0245 问过）；底座记着这个进程开着的盘上文件（设备号、inode） | — | 两个底座进程开同一个文件时还会盖掉：共享方式已经进了 ADR 0244 那张表（ADR 0245），「开着」这件事还没进，等真程序撞到再做 |
| 另一个进程锁住的地方，这里照样读写（2026-12-14，ADR 0242） | 已解决（ADR 0244）：几个进程共用的表里按桶每进程一位当提示，有别人的位才问 F_OFD_GETLK；别的进程的 section 也记在这张表里，不许截短 | 排除了「每次读写都问 Mac」（读写慢七成）、「每项记进程号加开始时间」（查别的进程开始时间要 6.4 微秒，Codex T-278；换成槽的 OFD 锁，进程没了 Mac 自己放） | 同时开着的底座进程超过 512 个时多出来的看不到，也开不了窗口；共享方式也进表了（ADR 0245） |
| 启动时间跟着代码摆放变（2026-12-14，ADR 0244） | 已解决（ADR 0246）：原因是 Rosetta 不预先翻译带着 8 GB 零填充段的可执行文件（ADR 0245 量出），底座的代码搬进 dylib 以后空程序启动 59 → 32 毫秒、指令 5.73 → 2.83 亿条 | 排除了工具链变了、退出时写回映射的文件、拿着 OFD 锁退出（ADR 0244）；排除了缺页（ADR 0245）；只是不随机挪地址（-no_pie、8 GB 以后）不会这样 | 测试还是把库静态链进去（现翻），对错不受影响；看时间这一项慢了约 3 纳秒，像是翻译出来的代码摆放，以后再量 |
| 只读打开的文件在 Mac 上锁不成独占（2026-12-14，ADR 0242） | Mac 的独占锁（F_WRLCK）要能写的 fd，只读的答 EBADF；真 Windows 只读的句柄能锁独占 | 排除了「为上锁另开一个能写的 fd」：只读打开的文件可能本来就写不了（权限、只读的盘） | 退一步在 Mac 上锁成共享：这个进程里照样按独占算，别的进程要独占锁不上，要共享还锁得上（这一点和真 Windows 不一样，没出题）；有程序靠它再说 |
| 借来的 kernelbase 锁文件时 IO_STATUS_BLOCK 给 0（2026-12-14，ADR 0242） | Wine 的 LockFile、LockFileEx 调 NtLockFile 给 0，真 Windows 对 0 答 C0000005（`NtLockFile/null_iosb`）；照真 Windows，SQLite 就说库锁着 | — | 底座有意照样锁（1 道不对）；有自己的 kernelbase 时改回来 |
| 属性、时间从扩展属性来的开销（ADR 0251） | 这台 Mac 上取一个扩展属性约 7 微秒（有没有都一样），列名字约 1 微秒；按名字查属性多 1.5 微秒（1.10 倍），列文件夹每次多约 4.6 微秒（8 个文件 1.17 倍，和文件多少无关） | 每个文件都取（列 8 个文件慢 4.5 倍）；sticky 位当记号（`man 2 chmod` 说文件上只有超级用户能设，记号丢了属性悄悄没了）；XATTR_NOSECURITY 这些选项（getxattr 答 EINVAL）；openat 再 flistxattr（9 微秒） | **已解决（ADR 0255）**：按状态改动时间记住读过的（改扩展属性一定改它，`mac-facts.c` 每轮核对），查属性 0.90、列文件夹 0.93；共享表计数没用（管不到别的环境和 Finder）。列文件夹还剩约 1.09 倍，是每条算属性，不再追 |
| arm64 原生时按节设权限 | 现在能按 4 KB 设，靠的是 Rosetta 进程用 4 KB 的页；arm64 进程的页是 16 KB，相邻两节会落在同一页（顾问提醒） | 程序自己申请的内存已经能处理：按最宽的放行（ADR 0135） | exe 的代码节和数据节落在同一页时，macOS 不许又写又执行，做 arm64 时再定 |
| Metal 工具链没装（2026-12-18，ADR 0295） | `scripts/build-dxmt.sh` 报找不到 Metal 编译器；`xcodebuild -showComponent MetalToolchain` 是 uninstalled（Xcode 27.3） | 只改 d3d11 时可以在旧的 `~/.keainie/build/dxmt/build64` 里增量编 `src/d3d11/d3d11.dll`（用不到 metal）；整份编、发布不行 | 用户装工具链（NEEDS_YOU）以后整份编 k3、发布 |
| `NtSetTimer/relative` 偶尔两遍不一样（2026-12-18，ADR 0295） | 答题机 2022 的 32 位一遍 elapsed_ok 0、一遍 1 | 不是底座的事；设完计时器才开始计时，中间被抢走一会儿就量短了 | 已改：设以前开始计时，看后面几次 answers 还出不出 |
| 量性能时帧率掉到 47～48 帧（2026-12-19，v5-11） | DOOM 时好时坏：60 帧时每帧指令 18.3 百万条，47 帧时 23.9；改动以前的代码交替量也一样（一组 47、60、60，一组三遍都 47） | 不是代码的事：帧率被什么卡在约 48（像是屏幕刷新）。比性能只比 60 帧的那几遍；掉帧的整组重量。还没查是哪块屏、什么时候变 |
| `WaitOnAddress/timeout` 两遍不一样（2026-12-19，ed666b1 的 answers） | 答题机 2022 的 32 位一遍 elapsed_ok 1、一遍 0；下一次提交（6117ad9）又过了 | 和 `NtSetTimer/relative` 同一类：答题机被抢走一会儿，20 毫秒的等量出 1.5 秒以上或不到 10 毫秒。题已经是先开始计时再等；再出现就把这几道计时题的下限、上限放宽，只问「超时了、没提早回来」 |
| 7-Zip 的 7zFM 在底座上崩（2026-12-18，ADR 0305；解决了，ADR 0307） | 建弹出窗口给了 `CW_USEDEFAULT`，底座原样交给 AppKit，窗口框不在 int 范围里，AppKit 抛 NSInternalInconsistencyException 穿过底座 | lldb 在 Rosetta 下放不过平常的内存访问异常，停不到抛异常的地方 | 已改：`objc_setExceptionPreprocessor` 打出异常（`KEAINIE_BASE_OBJC_EXCEPTIONS`）；`CW_USEDEFAULT` 照真 Windows 换；交给 AppKit 的窗口框收进范围 |

## 开发流程 v4（2026-12-14 起，用户要提速：创造力、冒险、不怕失败优先；ADR 0252）

**复盘（用数字说）**：最近 12 个提交每轮 12～16 分钟，底座轮多对 1、17、24 道题；时间多花在三处：
1. 检查是一条一条敲、一条一条等（整卷、窗口、三角形、管道、真程序、两种架构的测试和 clippy、成对量快慢，7、8 条命令）；
2. 一轮只做一类（一个信息类、一种参数），同一块能力要切成好几轮，每轮都付一遍检查和记录的固定成本；
3. 等别人：Codex 的调研、真 Windows 跑两遍，等的时候这条线就停着；从日志里取答案靠手写 Python。
第五十二批那一轮试了反过来做：不等 T-292，一轮做完属性、4 个时间、建文件时的属性，整卷多对 37 道。

**新做法**：
- **一轮做一块能力**：挑活按「这一轮能拿下多少题、多少真程序用得上」排，相关的几类一起做（例：设属性 + 设时间 + 建文件带属性）。
  切太大做不完就把做完的部分提交，剩下的进下一轮；不为了「小步」把一块能力拆成好几轮。
- **两条线并行**：答案线永远提前 1～2 轮——这一轮动手时，下一块能力的题已经在 answers-probe 上问真 Windows；
  实现线只做答案已经到了的。取答案：`python3 -I tools/base-round/take-answers.py <运行 1> <运行 2> [--write]`（两次一字不差才写）。
- **不等，先做**：外面的调研（Codex 的 T-xxx）是复核，不是门槛；自己先定方案做出来，调研交了再对照，挑出的错下一轮修。
- **检查一条命令**：`tools/base-round/round.sh <这一轮的文件夹> <上一轮的文件夹>`，先并行编、再并行跑，打一页记分牌、逐题和上一轮比；
  `ROUND_TIME=名字,名字:轮数` 只量这一轮动过的路（`tools/base-bench/bench.c` 现在有按名字查属性、写 4 个字节、列 8 个文件）。
  本机的参数：`KEAINIE_BASE_RT=$S/rt-0013 KEAINIE_BASE_KEEP=$S/b266-base.keep.tsv CARGO_TARGET_DIR=$S/base-target`（rt-0013 = rt-0012 + `base/wine-patches/0003` 的 kernelbase，ADR 0253）。看某一组题错在哪：`python3 -I tools/base-round/wrong.py <whole.tsv> tools/nt-answers/windows <前缀>`。
- **冒险可以，失败要记**：拿不准的路也可以试，时间上限一轮；没成的照样写进困难地图（试了什么、为什么不成、下次试什么），
  main 上只进 check.sh 过的。
- **记录变轻**：提交信息 5 行以内（做了什么、分数、下一步），细节进 ADR；ADR 用固定的五段（背景、真 Windows 怎么答、决定、结果、下一步）。
- **持续地改（用户补的「持续的修改」）**：每轮收尾都问一句「这一轮最慢、最别扭的是哪里」，改掉一处（脚本、检查、手册里的一条），
  在下面的「流程改进日志」记一行；每 5 轮再写 3 行复盘（哪里慢、改了什么、下次看什么数），改大的。

**流程改进日志**（新的在下面）：
- 2026-12-14 第五十二批那轮：检查合成 `tools/base-round/round.sh`（编 19 秒、跑 28 秒，以前手敲 7、8 条要 10 分钟上下），逐题和上一轮比；
  取答案合成 `take-answers.py`；`bench.c` 加按名字查属性、写、列文件夹三项。教训：脚本里编译命令的参数顺序写反，gcc 把 `bench.c` 当输出删了，
  从 git 恢复；编出来的东西一律经函数给出输出路径，不用 `sh -c` 拼参数。
- 同一轮：提交时 check.sh 因为脚本里 `$P）` 退回一次（变量后面紧跟中文），round.sh 加上 check.sh 里快的静态检查（中文、shellcheck、actionlint、答案自测、fmt）。
- 同一轮：新加的三项跑分当场抓到列文件夹慢 4.5 倍（每个文件多取一次扩展属性，这台 Mac 上 7 微秒），改成先列名字。
  教训：动了哪条路就先给那条路加跑分，再改；`ROUND_TIME` 写这一轮动过的路。外面交来的调研（T-292）当天对照，挑出一处真问题（拉早创建时间）。
- 2026-12-14 删除边界那轮：v4 第二轮，一轮做完第五十三批 27 道 + kernelbase 补丁（多对 29 道），题是上一轮就让真 Windows 答好的，开头 1 分钟合进来。
  新加 `wrong.py`（一组题里没对的逐个列底座和真 Windows、标出不一样的字段），5 类错一眼看清。教训：上一轮照 Codex 审出的意见改的一条被真 Windows 推翻，
  审出来的意见也先出题再改。
- 2026-12-14 共享盘搬字那轮（主线）：搬字成了固定套路，写成清单，主线轮照做不用翻前几轮：
  ① 照 T-270 表（桥上 `成品/T-270/*.tsv`，「处理」列是「搬」的）一次搬一个文件；② 基础库里加 `Words`（`Default` 是中文原文、`%@` 占位、用 `runlog::fill` 填），
  对外的函数各加一个 `_with`，不带字的照旧；③ 两份 `Localizable.strings` 照原文插在上一批后面，英文照已有说法（环境名加弯引号），`plutil -lint`；
  ④ `texts.rs` 加 `xxx_words()`，测中文和默认一字不差、英文没有中文、占位符个数一样；命令行在 `KEAINIE_LANGUAGE=en` 和 `zh-Hans` 下各跑几种出错；
  ⑤ 故意把一处接线改回不带字的，看测试抓不抓得住。这一轮 14 句从开始到排队约 25 分钟。
- 2026-12-14 硬链接那轮：用 Write 新建 `q_link.h` 时覆盖了已有的同名文件（问符号链接对象的旧题），当场从 git 恢复。
  改流程：出新一批题一条命令 `python3 -I tools/base-round/new-batch.py q_xxx.h <前缀> <批次说明> --write`：名字、前缀被占用就拒绝，
  probe.c、answers.yml 的 later、questions/main.rs 的同步表四处一起接好（以前每批手改四处）。题在实现前推上去，真 Windows 跑的 10 分钟里写实现，答案回来只改了一处。
- 2026-12-14 记住属性记录那轮：round.sh 跑着的时候改了它，bash 边读边执行，跑到一半语法错。改流程：round.sh 先把自己复制到工作文件夹、
  `exec` 那一份，跑着时随便改。另外底座开始靠 Mac 的行为（`F_GETPATH` 对几个名字的文件、改扩展属性改状态改动时间），
  新加 `tools/base-round/mac-facts.c`，每轮静态检查编、跑一次，苹果改了就不过，不用等出错才发现。
- **v4 五轮复盘**（第五十二批到这一轮）：① 慢在等真 Windows 的答案（每批两次运行约 15 分钟）和跑分偶尔要重量，一轮 1～1.5 小时；
  ② 改了的：一条命令检查（round.sh）、取答案、出题、列错、Mac 行为核对，手敲的步骤基本没了；③ 下次看：每轮从开始到推送的分钟数
  （提交信息里记），题在实现前推上去让答案和实现并行，看能不能压到 1 小时以内。
- 2026-12-14 硬链接第二批那轮：题里打了名字的长度，长度跟着试卷目录里的进程号变，2025 那台两次对不上，白跑一组（约 15 分钟）。
  改流程：`new-batch.py` 写的架子带上出题清单（打出来的数不能跟着机器、进程变，和应有的比；先填 0xa5；自己建自己删；不等不重试），
  能接几个前缀（逗号隔开）；`take-answers.py` 两次不一样时逐道列出来，一眼看出是题不稳还是机器抖。
- 2026-12-14 env.rs 搬字那轮（主线）：语言文件的块、`Words` 字段以前每轮照 T-270 表手抄。新加 `tools/locale-move/move.py`：
  不带源文件列出各文件还剩几句（共用的键搬过就不算），带源文件打出两份语言文件的块和字段，`--after <键> --write` 接进去再 `plutil -lint`。
  五步清单第 ③ 步换成它。命令名先 `keainie help` 查（这一轮测试里把 `env create` 写成了 `env new`）。
- 2026-12-14 小游戏题那轮（底座，ADR 0257）：查存档时随手写的试验程序带了 `CSIDL_FLAG_CREATE`，在真的 `~/.keainie/base/drive_c` 上
  建了 `users\crossover`（当场删了）。新加 `tools/base-round/try.sh <x.c|x.exe>`：每次用新的、用完就删的 `KEAINIE_HOME` 跑，
  结尾列出底座还没做的系统调用；以后临时试验一律走它。新靶子的题照「分段打、info_ 不比」写，第一次跑就能列出「卡在哪」的表（ADR 0257 第二节）。
- 2026-12-14 派发那轮（底座，ADR 0258）：找 DispatchMessageW 问的是哪种 `NtUserMessageCall` 靠临时加打印、编、跑、再删。
  现在底座碰到认不得的种类每种说一次「底座还没做这种 NtUserMessageCall」，`try.sh` 结尾一起列；`round.sh` 开头先 `cargo fmt --all`
  （这一轮和上一轮都是跑完一整轮才在静态检查里发现没排版）。
- 2026-12-14 窗口改大小那轮（底座，ADR 0259）：写测试时才发现「大小没变」「只挪」两种手上没有真 Windows 的答案，照 Wine 写的
  两种都和真 Windows 不一样（大小没变不发 CHANGED、只挪也重画）。改流程：写测试前先列这一轮要靠的行为和各自的依据（文档哪一节、哪道实测题），
  没有的当场加题推 `answers-probe`，和实现并行（这一轮两题约 20 分钟，没耽误）。从日志取探路题的答案用 sed 切错过（答案里有 tab），
  新加 `tools/base-round/take-section.py <运行号> <段名>`：两版各存一份，列出和存的、两版之间不一样的。
- **五轮复盘**（硬链接第二批、env.rs 搬字、小游戏题、派发、改窗口大小）：① 换了更像游戏的靶子以后，底座每轮都有看得见的进展
  （小游戏 20 → 36 → 39 → 43），一轮约 1 小时；② 慢在两处：跑完一整轮才发现没排版、clippy 的文档格式（各浪费一次整轮，round.sh 已先排版），
  和行为没实测就写；③ 下次看：每轮整轮检查跑几次（目标 1 次），出题和实现是不是并行。
- 2026-12-14 paths.rs 搬字那轮（主线，ADR 0260）：照前两轮的 `_with` 办法开工前才发现这几个函数被调用一百多处。
  改流程：`move.py` 列键时顺便数源文件每个 `pub fn` 在别处被调用几处，少的加 `_with`，多的出错带类型、在 `texts::error_text` 换字；
  开工前先看这一行再定办法。
- 2026-12-14 原始输入那轮（底座，ADR 0261）：真 Windows 那一组被 32 位作业的 apt-get 卡死拖着取消（第二次碰到），两台 Windows 都没跑。
  改流程：`answers.yml` 的 apt-get 每次限 150 秒、最多试 3 次。这一轮照上一轮的新规矩先出题再写，36 行答案第一次就全对上。
- 2026-12-14 注册表种子那轮（底座，ADR 0262）：功能做对以后先量了一个最小程序（hello.exe）从起到退出的总时间，才发现每个进程多 130 毫秒，
  单测里量的（arm 上）比 Rosetta 下少一半。改流程：碰到进程启动路径的改动，round 之前先用 `$S/hello` 的前后两个底座各跑 10 次比总时间，数字写进 ADR。
- 2026-12-14 声音那轮（底座，ADR 0263、0264）：一个症状底下压着三层（类没登记 → 驱动的 unix 那一半没装 → 处理器特性全 0），
  查到下一层当轮就做，一轮过了两层。顺带发现 ADR 0259～0262 的日期写成了第二天（照着答案机日志里的 UTC 时间写的），14 处改回本机日子。
  改流程：`scripts/check.sh` 加一步「ADR 的日期不晚于今天」，日期一律 `date +%F`。出题新办法：和机器有关的事实（CPU 特性）不问值，
  问「和这台机器的 cpuid 说的一样不一样」，真 Windows 和 Mac 上的答案才比得了。
- **五轮复盘**（paths.rs 搬字、原始输入、注册表种子、种子指纹、声音）：① 小游戏 43 → 47 / 47 全对，开窗口 246 → 282 题里 250，
  整卷加了处理器一类（2022 / 2083）；先出题再写的办法用了三轮，答案第一次就对。② 慢在症状底下的层数：一层一轮太慢，这轮当轮连做两层，
  快了；整轮检查还是跑了两次（clippy 新规则 `as_chunks`），进整轮以前先在本机跑两种架构的 clippy。③ 下次看：fail-fast 出题和实现能不能
  一轮做完；替身第二批（字符串小函数）不过桥，看几个库能装上。
- 2026-12-14（winpath 搬字轮）：`move.py` 对调用 10 处以上的源文件顺带打出核心库 `Words::default()` 的中文原文，带类型的出错照抄就和以前一字不差；Codex 在暂停时也先派好下一组底座的题稿（T-296），题线提前一轮。进队列以前的格式检查写成 `cargo fmt --all --check || echo 格式没过`，没过要打出字来（这一轮 `&& echo` 没打出来被漏看，整轮检查白跑一次）。
- 2026-12-14（fail-fast 轮）：`check.sh` 加一步 ADR 目录每行三列（27 行漏了状态，补上了）；量底座时几个参数别放进一个变量（zsh 不按空格拆，子进程收到一整个「int 7」，看着像 Rosetta 跳过了 `int 0x29`，白查了半天），出题程序的子进程碰到不认得的方式打 `unknown`。
- 2026-12-14（替身第二批轮）：新脚本 `tools/base-round/keep-base.sh` 留底座时把替身也拷到旁边（替身在哪照编进 `libbase_host.dylib` 的 `OUT_DIR` 找）：这一轮拿旧底座比前后，两边查域名都成功，查下去是旧底座也用新编的替身；整轮里时间题抖了两次，单独跑 5 遍确认，照实写进困难地图，不靠重跑把它藏起来。经运行时 ntdll 启动的 `through_a_patched_ntdll_*` 测试以前没人给 `KEAINIE_BASE_PATCHED_NTDLL`、从来没自动跑过（新写的一道进提交队列时才在 k6 上失败），`round.sh` 现在每轮拿当时的运行时跑它们。
- 2026-12-14（Sleep 轮）：改性能以前先写个 Mac 小程序比几种做法（空闲、占满各一组，连 CPU 一起量），选了再改底座，改前改后用 `keep-base.sh` 留的两份底座交替跑（before、after、before、after），机器上别的事同时影响两边，看得出来。
- 2026-12-14（lnk 搬字轮）：`move.py` 也认完整路径，表里没有的说「表里没有」（手册里的命令写成完整路径，它说「没有要搬的了」，差点当成搬完了）。
- **五轮复盘**（winpath 搬字、fail-fast、替身第二批、Sleep、lnk 搬字）：① 整卷 2022 → 2030 / 2090，按调用 60 → 62 / 71，运行时自己的 unix 库多装上 4 个（查域名、加密连接、打印、手柄），`Sleep(1)` 占满时 1.6 → 1.1 毫秒；小游戏、开窗口、三角形、管道、真程序不变。
  ② 慢在三处：整轮检查抖（时间题、clippy 新写法、脚本里 `$变量` 接中文）一轮要跑两三遍；提交队列跑的 `check.sh` 和整轮检查给的运行时不一样，握手那道测试进队列才失败；拿旧底座比前后时用的是新替身，白查一阵。③ 改了：`keep-base.sh` 连替身一起留；`round.sh` 每轮跑经运行时 ntdll 的 7 道测试；时钟按格取整、`Sleep` 换不合并的定时器，整轮检查少抖；下一组先把等待的超时也换了，再做 `NtSetTimerResolution` 和键盘鼠标。
- 2026-12-14（等待轮）：换掉底层机制（叫醒的办法）时，除了量「到时间回来」，也量「另一条线程触发、等着的醒来要多久」（乒乓小程序 `wake.c`），两头都不变慢才算数；量的时候等整轮检查跑完、机器闲下来。
- 2026-12-14（文件数那一轮）：给每条线程加一样「开着的东西」（kqueue、管道、映射）时，先算最坏要开多少个，再看从访达开的进程软上限（256）够不够；要测的时候在 `ulimit -n 256` 的 shell 里跑（顾问指出 ADR 0268 漏了这一条）。
- 2026-12-14（时钟精度轮）：给调度、优先级这类「会挤别人」的东西做实验时，除了量自己快没快，也量醒来以后算一段活时自己拿多少 CPU、同时跑的普通程序慢多少（`macrt.c` 加 work 参数、`other.c` 数 3 秒算了多少），再定条数上限。
- 2026-12-14（时钟精度轮，又一条）：`new-batch.py` 出前缀不是 Nt 开头的一批时，`compare.awk` 认得的前缀也一起加上（这一批起先 round.sh 说新对 15 道、整卷分数没动，才发现 `compare.awk` 不认 `TimerResolution/`）。
- 2026-12-14（替身第三批）：一个函数到底由哪个 dll 实现，先看运行时里那个 dll 的导入表（`x86_64-w64-mingw32-objdump -p <dll> | grep -n "DLL Name\|<函数名>"`），不凭源码目录或文档里写的 dll 猜（`timeBeginPeriod` 文档写 winmm，这份运行时里 winmm 是从 kernel32 导入再导出的）。
- 2026-12-14（pe 搬字轮）：`move.py` 只给源文件时自己找表（手册里写的命令少了表，它把 .rs 当表读、什么都不说退出 0）；换了键名搬过的单独列出来，不算没搬。手册里写「下一轮第一条命令」时，先真的跑一遍再写。
- **五轮复盘**（等待、文件数、时钟精度、替身第三批、pe 搬字）：① 整卷 2030 / 2090 → 2046 / 2107，按调用 62 / 71 → 62 / 72；1 毫秒的等待、睡眠空闲 1.25 → 1.03 毫秒，程序要了 1 毫秒精度时 12 核占满也是 1.02；底座能开的文件 256 → 上万；打印池、挂载管理的 unix 库装得上；T-270 搬完。
  ② 慢在三处：顾问指出的漏洞（文件数上限、timeBeginPeriod 在哪个 dll）是事后补的，设计时没先问「最坏要开多少」「到底是哪个 dll」；新一批题 compare.awk 不认、分数没动才发现；手册里下一轮的命令没跑过、写错了。③ 改了：流程日志加了「先算最坏」「先看导入表」两条，`new-batch.py` 自动接 compare.awk，`move.py` 只给源文件也能跑、认得换了键名的。
- 2026-12-14（输入管道，ADR 0271）：round.sh 的「和上一轮比」以前只逐题比整卷，窗口题只给个总数；这一轮窗口多对了 2 道，一查是这台 Mac 少接了一个显示器（显示器个数、虚拟屏幕顶边），不是改出来的。现在窗口题也逐题比，跟着显示器变的一眼看得出。答题机「各运行两遍」以前把只打给人看的 info_ 行也比，2022 上系统时钟精度两遍之间会变，连着三次失败没人管；现在不比 info_。
- 2026-12-14（Mac 事件轮，ADR 0272）：Mac 这一侧的功能以前只能靠人坐在屏幕前按，现在有每轮自动跑的题：底座照脚本造 CGEvent、`postEvent:` 放进自己的事件队列，走真键盘鼠标的同一条路，不碰真光标、不要辅助功能权限。查问题时先加临时打印找断在哪一段（这次一眼看出事件循环根本没起来：GDI 窗口没有 Mac 那一半），查完删掉再提交。
- 2026-12-14（前台焦点轮，ADR 0273）：新题的答案以前每轮手写一段 Python 插进两份窗口答案，现在 `take-section.py <运行号> window --add` 把两版答得一样的新题插到 END 前面，答得不一样的列出来不插。出题时两条线程的记录分开记、等的时候转消息；同一道题跑两次答得不一样的字段（跟时机有关）从题里去掉，不进答案。
- 2026-12-14（激活重查轮，主线，ADR 0274）：手册里「下一轮做什么」写的是旧的（T-252 早搬完了），开工前先 `git log --oneline -3 -- <要改的文件>` 看最近动过没有。性能补丁加了东西却没变快时，编几份只差一处的对照（只存不算、只算不存、只查一部分）交替跑，两轮就找到是 EDID 拖慢了后面那一段；要人在场才能实测的补丁先放新建的 `patches/wine-pending/`，构建不打，不会没测完就进运行时。
- 2026-12-14（Mac 那一半轮，ADR 0275）：窗口题以前把底座的错误输出扔进 /dev/null，「还没做」的调用看不见，IsWindow 悄悄答 0、旧题碰巧对了很久；现在 round.sh 存下 `window.err`，记分时列出窗口题里还没做的调用（`window.todo`），按子号分派的四种调用（CallOneParam、CallTwoParam、CallHwnd、CallHwndParam）不认识的子号也说一次（`Calls::not_done`）。出题时一道题解释不了的差别（多给的那一位跟着什么）马上出一道分辨几种猜法的小题（五种窗口），不猜规则。答题程序默认不开 Mac 窗口（`KEAINIE_BASE_HEADLESS`），屏幕上的事交给专门的 Mac 输入题。
- 2026-12-14（关闭按钮轮，ADR 0276，新一组五轮的第一轮）：两版答得不一样时先看是不是时机，不删题：这一轮光标挪过去那一下的 WM_MOUSEMOVE 有时算进点击里，题改成等那条消息到了、派发完再开始记（`close_wait_move`），第二遍两版一字不差，点击的整串消息全留下了（以前 ADR 0273 是把跟时机有关的两处去掉）。新做的功能顺手加进每轮自动跑的 Mac 输入题（脚本的 `close` 一步），Mac 那一侧每多一样能力就多一行期望。
- **五轮复盘**（输入管道、Mac 事件、前台焦点、激活重查、Mac 那一半）：① 窗口 250 / 282 → 325 / 352，Mac 输入 0 → 41 / 41（键盘鼠标进得了普通窗口），整卷 2046 / 2107、按调用 62 / 72、三角形、小游戏、管道、真程序不变；一个主线性能补丁（0013，等解锁实测）。
  ② 慢在两处：每轮都要等真 Windows 答两次（这轮第一遍答案里冒出解释不了的一位，又等了一次）；底座里「没做就悄悄答 0」的地方让旧题碰巧对，掩盖了缺的东西（IsWindow、DestroyWindow）。③ 改了：take-section.py --add 自动插答案、窗口题逐题和上一轮比、round.sh 列出还没做的调用、答题不开 Mac 窗口；下一步出题时一次把能分辨几种猜法的变体都放进去，少等一轮。
- 2026-12-14（画轮，ADR 0277，新一组五轮的第二轮）：出题第一遍有出乎意料的答案时，不照着猜一个规矩写进底座，第二遍加一道把几种猜法分开的题（这一轮 fErase「报一次就清」还是「擦成才清」，原先猜的是错的），第二遍和底座的实现同时跑；Mac 那边新做的一段（画面上屏）给造事件的脚本加一条能读回结果的命令（`picture`），整条线进每轮自动跑的 Mac 输入题。
- 2026-12-14（着色器缓存轮，主线，ADR 0278）：动用户的数据（复制旧缓存）以前，先只读列一遍现场的文件名，拿现场的形状写测试：这一轮列出来才知道有的库条目全在 `-wal` 里、苹果的 SQLite 关库时留着 `-wal`、`-shm`、Metal 的缓存也在同一个文件夹，测试照着建（写的那头开着、没有 `-shm` 的拷来的库），再在自己的探针环境里用真 DXMT 跑一遍确认它真读了新位置。
- 2026-12-14（退出轮，ADR 0279，新一组五轮的第四轮）：探路程序里会等的系统函数（这一轮的 RmShutdown）第一版没设上限，卡住 15 分钟整个任务被杀，前面答好的也没打出来。
  现在 answers.yml 里每个探路的步骤都有自己的 `timeout-minutes`（卡住只丢这一步），探路程序里会等的调用自己带看门狗、每种情形答完马上打出来；
  第一遍答案里出现了没想到的一步（答应以后重启管理器还发 WM_CLOSE），马上加一种情形（答应了可是不关）问清它等多久、强制时的退出码，和底座的实现同时跑。
- 2026-12-15（全屏轮，ADR 0280，新一组五轮的第五轮）：答案里有认不出的值（这一轮 WINDOWPOS 指着「别的窗口」），下一版题加一行 `Explore/` 探路行打出它是谁
  （类名、是不是这个进程的、看不看得见、置不置顶），两版答得不一样的探路行 `take-section.py --add` 自然不插，不进算分的答案；
  每次系统调用都走的那段代码改了就用 `compare.py` 前后各量 7 轮（这一轮第一版慢了 3～6%，合并线程局部变量以后持平）；Mac 输入题编译加 `-Werror`（这一轮漏过两个警告）。
- **五轮复盘**（关闭按钮、画、着色器缓存、退出、全屏）：① 窗口 325 / 352 → 380 / 405，Mac 输入 41 → 61 / 61（关闭按钮、画面、Cmd-Q 两次、F11 全屏都进了每轮自动跑的题），
  整卷 2046 / 2107、按调用 62 / 72、三角形、小游戏、管道、真程序不变；主线一轮着色器缓存（B117）。
  ② 慢在等真 Windows 答题：每轮两到三版，一版约 10 分钟；第一版常常少一道能分辨几种猜法的题，或者答出认不出的值。
  ③ 改了：第二、三版的题和底座实现同时跑、探路行查认不出的值、每个探路步骤有自己的时限、Mac 那一侧每多一样能力 Mac 输入题多一条能读回结果的命令。
- 2026-12-15（内存 DC 轮，ADR 0281，新一组第一轮）：题里有先后的调用先存进变量再打（C 不管 printf 参数谁先算，第一版 mingw 先算了后面的 GetPixel，读出来的意思是反的）；
  新做的功能先拿真负载量一次（这一轮 1080p BitBlt 量出 17.7 毫秒，找到的是所有系统调用都走的安全拷贝一个字节一个字节，改完别的调用也快了 0～10%）。
- 2026-12-15（多语言轮，主线，ADR 0213 第二十五轮）：BACKLOG 那一行的「下一步」好几轮没改，照它找了半天才发现早做完了；
  改成数出来的：`tools/locale-move/left.py` 一条命令看还剩哪些文件几句，BACKLOG 只写「用它数」和下一块是什么。
- 2026-12-15（缩放拷贝轮，ADR 0282，新一组第二轮）：第二版题推上去以后就照第一版的答案写纯算法和底座，第二版回来只差缩小挑点的规矩，
  一轮只等了一次真 Windows；题问完改了 DC 状态（缩放方式）的马上改回来，第一版没改回来，后面几道是在别的方式下答的。
- 2026-12-15（画线轮，ADR 0283，新一组第三轮）：题里打一行行样子的，先算最长要多少字节，缓冲留两倍（第一版 400 个字节，`line_rectangle_wide` 截断了一半）；
  答案能拿来拟合的（粗线的几种模型）先写个十几行的 Python 把几种猜法都对一遍再写 Rust，十几分钟排除了五种，比改 Rust、编、跑快得多。
- 2026-12-15（文字轮，ADR 0284，新一组第四轮）：改了所有画都走的那段（`Plot`），就拿上一版的提交另开一个 worktree 编一份，同一时刻交替量前后各 4～5 次
  （这一轮第一次看 2.55～2.74 对 0283 记的 2.32～2.38，分不清是负载还是变慢；交替量出来稳定慢 5～10%，换了五种写法才找到是横条变大了）；
  答案里一列整体对不上的（这一轮 Trebuchet、Comic 的最宽）先读 Mac 那个字体的表看版本，再决定是改规矩还是记进困难地图。
- **五轮复盘**（内存 DC、多语言主线、缩放拷贝、画线、文字）：① 窗口 380 / 405 → 438 / 498（新对 58 道），Mac 输入 61 → 62 / 62（DIB 画上屏读回），
  底座第一次画得出位图、缩放、线和字；整卷 2046 / 2107、按调用 62 / 72 不变（这一组只动 GDI）；主线一轮（23 句说明搬进语言文件）。
  ② 慢在两处：每样新画法第一版都慢（BitBlt 17.7、画线 27.1、画字 14.2 毫秒），都是先整块读写或一段一段读写；字的答案一半对不上是 Mac 字体版本不同，第一版没先比版本。
  ③ 改了：新功能先量一次真负载、改公共路径用另一个 worktree 交替量；题推上去就照第一版写；先读 Mac 那边的数据（字体表）分清「规矩错」还是「材料不同」。
- 2026-12-15（装组件出错轮，主线，ADR 0213 第二十六轮）：主线轮开头查屏幕锁没锁以前要开窗口看，现在一条命令：
  `ioreg -n Root -d1 | grep -o '"CGSSessionScreenIsLocked"=[A-Za-z]*'`（Yes 是锁着，B119 实测做不了；Python 没装 Quartz 模块，不用它）；
  改出错的话以后从命令行用自己的探路环境实际跑一遍英文、中文（这一轮 `KEAINIE_DXMT` 指向不存在的文件夹，在启动程序以前就报错，不碰别的环境）。
- 2026-12-15（系统参数轮，ADR 0285，新一组第一轮）：答案里有一项「怪」（直接问和 ForDpi 96 答的不一样），猜它跟着 exe 头里的什么走，
  就让题把自己拷一份、改 exe 头、带参数开子进程，同一台机器上并排比，一轮内问清（不用另编一个程序、不用改 CI）；
  和屏幕、工作区有关的数一律打差（减虚拟屏幕、减工作区），不然两版 Windows、本机三处都不一样，进不了答案表也对不上（第四版白跑了一次）。
- 2026-12-15（出错框轮，ADR 0286，新一组第二轮）：上层功能（出错框）先写个十几行的小程序，在同一条线程里用定时器回调去看、去点，
  在底座上反复跑、照「还没做」的清单一批批补（这一轮跑了七遍，补了四十来个调用，从答 -1 到能弹能点），别的线程才问得到的东西不挡路；
  用 Python 改代码时 old 串一律先 `assert count == 1` 再替换，不用 `index` 找位置（这一轮 `index` 配到了 `Probe::new` 里同样的一行，把测试文件中间吃掉一大段，从 HEAD 重来）。
- 2026-12-15（光标轮，ADR 0287，新一组第三轮）：题打出来的「状态」先想想跟不跟着跑题的机器走（CURSORINFO 的标志在没有鼠标的 CI 机器上一直是 2），
  这种不进题；两版只有一版能信的（2025 那台 SetCursorPos 不起作用）照能信的那版写、在 ADR 里写明。Mac 那边要碰真光标的（挪、断开、换样子）一律经
  `touches_real_cursor()` 一个开关，造假输入、不开窗口时都不碰，Mac 输入题就能在用户用着电脑时照样跑。
- 2026-12-15（启动出错搬字轮，主线，ADR 0213 第二十七轮）：从命令行实际跑出错的话，这一轮试了三次才让 `runtime list` 报出来（清单文件名不对、读不出就不报）。
  记下做法，下一轮照做：临时的 `KEAINIE_HOME` 里 `runtimes/broken/keainie-runtime.json` 拷一份装好的、id 改成 broken（Wine 程序不在）；`runtimes` 换成一个文件就是读不了；
  `KEAINIE_LANGUAGE=en`、`zh-Hans` 各跑一次 `keainie runtime list`，输出里的临时路径换成 `<home>` 再比。
- **五轮复盘**（装组件搬字、系统参数、出错框、光标图标、启动出错搬字）：① 窗口 438 / 498 → 508 / 614（新对 70 道，没有新错），Mac 输入 62 → 74 / 74（关住光标），
  写死的中文 95 → 39 句；整卷 2046 / 2107、按调用 62 / 72、三角形、小游戏、管道、真程序不变。过关线「出错框有字、按钮能点」过了，画出来还没对。
  ② 慢在一轮推几版题（系统参数五版、出错框四版、光标两版），第一版常常少问能分辨几种猜法的一行，或者问到跟着跑题机器走的值；屏幕一直锁着，画出来、光标的样子都没亲眼看。
  ③ 改了：题拷自己改 exe 头开子进程并排比、上层功能先写同一条线程的小程序照「还没做」清单补、跟机器走的状态不进题、碰真光标的经一个开关。下次看：一轮推几版题（目标两版以内）。
- 有名字的对象跨进程那一轮（ADR 0288）：改了共用表的样子却没换文件名，本机上一次跑留下的长短不对的表让底座悄悄只管自己（跨进程全错、什么也不说）。
  改成文件名里带页数（`shared-table-2-326`）；推题前先看新题的前缀会不会撞上「单题和整卷要一样」那一步（`NtCreateEvent/` 撞了，多推了一版），新题一律用这一批自己的前缀。
- 区域和裁剪那一轮（ADR 0289）：第一版题有几道一行 printf 里放了两个会改错误码的调用，mingw 从右往左算参数，`GetLastError()` 拿到的是另一个的，多推了一版。
  改成：**题里 printf 的参数不放有副作用的调用**，先存进变量再打；提交说明照上一轮拆成一行一百多字（Python 3.9 读太长的一行中文会报错）。
  拟合不出来的算法（椭圆）一条路试过三次就停：先用调过参数的近似、把对上几种写进测试，答案全进表，剩下的进困难地图。
  量前后时几纳秒的系统调用项动了 8～10%、这一轮又没碰那几条路：**先做排布对照**（改以前的代码只多塞一项什么都不做的名字，三个底座交替跑那几项），
  落在对照的范围里就是排布噪声，写进 ADR，不退回；超出了再找原因。
- 禁用窗口那一轮（ADR 0290）：出错框在 Mac 上空白，先在交给 Mac 的那一处（`present`）临时打时间戳和画过的范围，一次就分清是没画（子窗口不算要画、
  拿不到画刷）还是画了没交（Mac 窗口建得晚），不用猜；画出来的样子把画面存成图亲眼看（屏幕锁着也能看），临时的打印收尾前删干净。
  新题的函数前缀先 grep 一遍有没有撞（`en_` 撞了 `w_enum.h`）。用量紧（用户 2026-12-15 说可以放慢）：一轮里题推两版以内，机械的活交 Astra。
- 搬 runtime 两句那一轮（主线，ADR 0213 第二十八轮）：交给 Astra 的文件（`install.rs`）这边要改到时，公共函数留着不带字的旧入口（`load`）、
  新加带字的（`load_with`），Astra 那个文件里只改测试里非改不可的一处，换成新入口留给它的补丁，免得两边撞车；下载来的靶子一律放
  `~/.keainie/targets/<名字>/{download,unpacked}`，sha256 先对发布页（有签名的校验文件就对它）再解开。
- **五轮复盘**（有名字的对象跨进程、区域和裁剪、禁用窗口和出错框、runtime 搬字）：① 窗口 508 / 614 → 715 / 836（新对 207 道，没有新错），
  Mac 输入 74 → 81 / 81（出错框在真 Mac 窗口上有字、点确定能关，这一关的过关线两半都过了），整卷 2046 / 2107 → 2078 / 2137、按调用 62 / 72 → 63 / 73；
  写死的中文 39 → 37（只剩交给 Astra 的 `install.rs`）。② 慢在每轮推题多一版（0288 三版、0289 两版各 200 道）和一个看不见的问题（出错框空白）要先分清没画还是没交；
  用户说用量紧，可以放慢。③ 改了：共用表文件名带页数、题里 printf 不放有副作用的调用、拟合试三次就近似、看不见先在 `present` 打时间戳、机械活和探路原型交 Astra。
  下一组换成真游戏（甲），看自己写的题以外第一个真程序卡在哪。
- 真游戏甲那一轮（ADR 0291）：真程序不动了，先 `sample <进程号> 3` 看主线程停在哪个调用，再带 `--features trace` 编一份看最后几个系统调用和答了什么，
  两步就找到卡在哪（这一轮临时加的追踪留成了编译开关：运行时开关让几十纳秒的调用慢 8%，超出排布对照，退回）。题里跟着机器走的东西（显示器几个、多大）只打和真 Windows 一样的那部分；
  跑分只当一台显示器（`KEAINIE_BASE_ONE_DISPLAY`），用户接不接副屏不改分数。量前后要拷整套：`keainie-base` 只是装 `libbase_host.dylib` 的小程序，
  只拷它两边一模一样（这一轮差点拿两份一样的比）。
- 可等待计时器那一轮（ADR 0292）：前后一比慢了，先编排布对照（上一轮的代码只在名字表里多塞一项空名字，`git worktree add --detach` 另编）三份一起量，
  确认超出噪声再找；只在要睡、等计时器时才走的新代码（泛型、带查句柄表、读钟加锁）标 `#[inline(never)]`，别内联进热路径所在的函数
  （这一轮两处，等已触发的事件 1.022 → 1.002）。题里和时间有关的值一开始就打细分的类别（零、小的正负、负的开机时长、负的系统时间、别的正负）：
  第一版只分了零和小的正负，没在走的计时器全落进「别的」，分不清是什么，多推了一版。
- 键盘布局那一轮（ADR 0293）：慢了、排布对照又说不清（加一项名字的对照 1.017，新的 1.047～1.059，可那条路上的代码一行没动）时，
  再编一对「所有函数按 64 字节对齐」的（新旧两份都带 `RUSTFLAGS="-C llvm-args=-align-all-functions=6"`，各用自己的编译目录），排掉函数位置再比：
  这一轮它把等已触发的事件翻成 0.988、读性能计数器翻成 1.077，说明是排布。题里打字符串时，0x20 以下的字一开始就转成 `\uXXXX`
  （第一版键名原样打，Tab 把一行拆开、Esc 被转成 `^[`，多推了一版）。前缀不是 `Nt` 开头的新题（这一轮的 `AlertByThreadId/`）要在 `compare.awk` 里登记，
  手写题不走 `new-batch.py` 时最容易漏：整轮检查说「新对 22 道」、整卷总数却不变，就是漏了。
- 出题程序偶尔崩那一轮（ADR 0293「后来」）：工作流只打第一遍的答案，第二遍崩了看不到停在哪；改成崩了、超时的那一遍也打最后几行。
  提交以后 main 上的 answers 要看完再开下一项：答题分支上跑十几遍都没崩的题，在 main 上第一次就崩了。
- 按句柄查文件那一轮（ADR 0294）：推题改用 `tools/base-round/push-probe.sh "说明" 文件...`（临时 index 建提交、推到 answers-probe、核对远端、开两次、打出运行号）；
  以前手敲，zsh 把 `$C:refs/...` 里的 `:r` 当成修饰符，推送失败、两次运行跑了旧分支。跟机器、版本走的值（对齐、文件系统属性位、分配量、卷名）
  一开始就打成 `info_` 行，比的那一行只打关系（这一轮推了三版才稳）。只在整卷问的新前缀要登记三处：`compare.awk`、answers.yml 的 `later`、
  `crates/host/tests/questions/main.rs` 的 `SYNC_IN_THE_WHOLE_PROBE`（这一轮漏了第三处，整轮检查的测试才露出来）；
  结构体加字段先 `grep -rn "名字 {" crates/` 找宿主测试里的字面量。题里判「没写」要看整段都还是填的值，不能只看第一个字节
  （写进去的文件号、时间低字节碰巧等于填的值，main 上两遍答得不一样过一次）。等异步送来的东西（完成例程、别的线程的消息）不要等 0 毫秒，
  给一个上限让它到了马上返回（计时器的例程那道也两遍不一样过一次）。看真程序画成什么样用 `tools/base-round/grid-picture.py`（假输入的 `picture` 拼成小 PNG）。
- 交换链转向那一轮（ADR 0295）：开窗口的测试（三角形、转向、小游戏、Mac 输入）接着副屏时摆到副屏上（`KEAINIE_BASE_SHOW_ON`，程序看到的显示器就是副屏本身），
  不挡用户、不怕有人动鼠标（基线那一轮主屏上 Mac 输入 62 / 81 就是这个）；三样用 DXMT 的题认 `KEAINIE_BASE_DXMT`，带补丁的 DXMT 不用装就能整轮验。
  看 Metal 画的画面用 `screencapture -x -o -l <窗口号>`（窗口号从 `CGWindowListCopyWindowInfo` 拿；先用 `CGPreflightScreenCaptureAccess` 只查不问，
  有权限才截，不会弹框）；假输入的 `picture` 读不到 Metal 视图。题里量「过了多久」从动手以前开始计时（计时器题设完才开始计时，量短过一次）。
- 显示设备那一轮（ADR 0296）：窗口题里可能让真 Windows 自己崩的段，每行打完立刻冲（`w_display.h` 开头把 `printf` 包一层 `fflush`），
  危险的题放最后、先打一行「开始」；不然答案经管道整块缓冲，崩了丢掉几十行，看不出崩在哪（这一轮前三版就是这样）。
  存标准答案用 `take-section.py --add --only=<这一轮的前缀>`：不加 `--only` 会把以前就有、时稳时不稳一直没存的老题顺手插进去。
- 性能进记分牌那一轮（ADR 0297）：量性能先想清楚负载会不会空转、会不会被排程带着跳（限帧、不同步各试了三遍才定下跟显示器同步）；
  同一份底座量三遍再下结论，差得多先找跟着什么走（这一轮是能效核）。Rosetta 翻译过的代码采样只有地址，别在上面花时间对符号。
- 每帧指令那一轮（ADR 0298）：分数要先「故意弄坏」验过再当真（CPU 毫秒抓不住 +51% 的指令）。等 CI 看 `status` 是不是 completed，
  不要只等 `gh run watch` 返回：它提前返回过一次，脚本把空的结果打成了 failure。数节奏时数一下上一个主线轮以后做了几轮底座。
- 中文清零那一轮（ADR 0213 第二十九轮）：清零的那一刻就让 `check.sh` 拦住新的（`left.py --check`），不然下一轮又会长回来。
  动手前先看 ADR 里最后一轮的编号，别和已有的撞（这一轮一开始写成了第二十八轮）。
- 按模块分账那一轮（ADR 0299）：要用一个没把握的系统接口（Rosetta 下取别的线程的 x86 寄存器），先写 30 行的小程序在草稿目录里试通，
  再往底座里写；工具本身也要量它多花多少（这次 20%），写进 ADR。
  本机过、CI 上失败的断言，第一次修就让它把实际值打出来，看到再改；这一轮先猜了一次，多推了一个错的提交。
  后台等 CI 的脚本把运行号直接写进去，别在 zsh 里用 `set -- $R` 拆变量（zsh 不拆，脚本空转了 20 分钟）。
- 按线程分那一轮（ADR 0300）：整轮检查的性能三遍里有两遍跑成了 120 帧。分数旁边要有能说明「这几遍是不是同一个条件」的数
  （帧率），条件不一样就不比，别让它悄悄过线或者悄悄盖住变慢。
- 找调用者那一轮（ADR 0301）：取样那几遍单独跑、没量帧率，看到主线程翻倍，先怪到自己刚加的停线程上，改了、去掉都一样，
  再用上一个提交的底座跑才知道是条件变了。看到数变了，先用上一个提交在同样条件下跑一遍，分清是改动还是条件；
  取样和量帧率放在同一遍（`game-cost.sh` 带 `KEAINIE_BASE_PROFILE`）。
- B118 那一轮（主线，ADR 0302）：安全相关的测试直接写一份「不怀好意的输入」当测试数据（这里是语言文件），
  并先断言它确实被用上了，免得它被过滤掉、测试白过。
- 3 个渲染通道那一轮（ADR 0303）：上一轮写下的原因（窗口压到主屏）是从「改了以后三遍 60」推出来的，没直接看窗口在哪，
  这一轮同样的配置四遍 120 就露了。下结论前直接看那件事本身（这里用 `CGWindowListCopyWindowInfo` 看窗口位置），
  不靠「改了以后好了」反推；推出来的原因写成「可能」。
- **五轮复盘**（真游戏甲的截图模式、计时器、键盘，出题程序偶尔崩，乙找数据文件）：① 窗口 715 / 836 → 878 / 999（新对 163 道），整卷 2078 / 2137 → 2253 / 2316、
  按调用 63 / 73 → 69 / 82，别的不变；甲在底座上截图模式写完 263 张、窗口模式每秒 58 帧、假按键收得到，乙跑到标题画面——第一次拿别人写的真游戏当靶子。
  ② 慢在三处：每批题常要推两三版（跟机器走的值打进了比的那一行）、每轮量性能都要编对照（排布噪声 ±5%，三份编、量约 20 分钟）、整轮检查的输出太长，
  失败的测试埋在里面（这一轮差点漏看）。③ 改了：`info_` 行、`push-probe.sh`、64 字节对齐的对照、`trace` 编译开关、`grid-picture.py`；
  下次看：整轮检查把「测试、clippy 退出不是 0」放到分数摘要最前面，乙画面位置修好以后让它每轮自动跑一次截图。

- 目标清单第一次量那一轮（主线，ADR 0305）：下载的东西先和官方公布的 sha256 对上再跑（这一轮有一个先跑了才发现是旧版）；
  同一份数据三条路一起量（Mac 原生、默认运行时、底座），差得最多的那条用带计数的底座跑一遍，原因当场就能看到。
- 列目录那一轮（底座，ADR 0306）：第一步按读代码猜的改完只快了 17%，带取样一看大头是另一处（比名字时每项填表）。
  改性能先取样看函数，每改一步重量一次，ADR 里每一步的数都留着。
- 7zFM 崩那一轮（底座，ADR 0307）：外来的异常穿过底座时，先打出异常本身（Objective-C 的预处理钩子），调试器走不通就换这条；
  问真 Windows 的题先跑一遍看哪些值跟机器、跟次数变，再改成只记不变的量（这一轮题改了两次才稳）。
- 第二次量目标清单（主线，ADR 0308）：官方没公布摘要的（SumatraPDF），把自己算的 sha256 写进清单，下次再下能对；
  有签名包的（Python 的 sigstore）从签名包里取摘要对。
- Python 随机数那一轮（底座，ADR 0309）：查「某个调用答不对」时，临时让底座把不认得的类打出来，一跑就知道问的是哪一类、给了多长，
  比猜快；那行打印不提交。题里要用的系统事实走 `system_facts`、`process_facts`，不直接调 kernel32，单题才编得过；
  要读 PEB、TEB 这类真内存的题只放整卷（单题在底座测试宿主里，PEB 是假地址）；新的题号开头记得加进 `compare.awk`，不然不算分；存答案照答题日志 diff 给的行号放（标准答案逐行比，次序也算）。
- 菜单那一轮（底座，ADR 0310）：题里会改状态的调用（插项、勾选、删）和 `GetLastError` 一律先存进变量再打印，不写进 `printf` 的参数里——
  参数先算哪个 C 没有规定，mingw 从右往左算，第一遍答案整批作废。等真 Windows 答题时就照第一遍能用的答案先写底座，答案回来只剩核对。
- 定「按类成批做」那次（ADR 0311）：每组底座开头先跑 `missing.py`，几个软件一起看没做的，按类排；不再等一个软件撞上才补一个调用。
- **五轮复盘**（v5-96 到 v5-100：VS Code 和火狐、登记项共用、32 位程序、安装包）：① 对照目标没歪：三个日常大软件、十九个 32 位程序、四种安装包都在底座上走通了，标准一直是真 Windows 的答案；
  歪的苗头是这些本事还没有一样交到用户手里（底座不在 App 里），所以下一个里程碑提「自己点得着的底座」。
  ② 慢在合并和核对：十几路一起做时，合一组要一天，前台、句柄这类两路各写一遍；审查一次挑出 28 处全是真的，说明各路自己的检查挡不住并发和坏输入。
  ③ 改了：一路交活就合、合一两路就跑一遍中途检查（十分钟：测试、小题、快慢），不攒到最后；大组进 main 以前一定分块审；同时跑的降到五六路。
## 每轮规矩
- 每轮开头先看上一次推送的 CI：`gh run list -b main -L 3`，ci、smoke 红的先修再干新活（顾问 2026-12-14：ci 红了 30 来个提交没人发现，ADR 0235「后来」）；没分到机器的由 `requeue.yml` 自动再排（ADR 0031「后来」），answers-probe 分支探题时的红不用管。
- **M12 复盘**：① 对照目标没歪：二十五款常用软件里 22 款在底座上做得完平常的事，底座也头一回公开给别人用；可装着的 App 还是 12 月 12 日那版，不会用命令行的人还选不到它，要等 App 发新版。
  ② 快在按根修：一处「没人听的端口再敲门」、一处「gs 里的栈底和线程号」各开好几款；慢在验收自己不可靠：GitHub 编的包和本机编的不一样（gmp），脚本只数「有窗口」把报错框也算过。
  ③ 改了：编完的库真用一遍；验收用 GitHub 整编的包；真窗口过一会儿再看一眼叫什么，截图一定用眼睛看过再说过。
- **M11 复盘**：① 对照目标没歪：底座头一回能从 App 里点着用，装、开、卸都不经 Wine 的服务进程；可用户手里的 App 还是旧版，要等发布点头才真的用得上。
  ② 慢在停环境：照样子一种种补，补了四轮每轮都漏一种（停的时候丢没存的），到第五轮列出全表才看清，第七轮起把默认反过来（一律等它自己走，拿不准问用户），第九轮改成一家子整串停住一起收，第十轮收口；全表最后 501 格。十轮审查贵，可每一轮挑出的都是会丢用户文件的。
  ③ 改了：同一处第二次漏就先列全表、把默认反过来；代码成品定了就冻结开审，审和整套检查同时跑。
- 留下一个能跑的提交。一条路 3 次不通就换，记进困难地图。连续 5 轮分数没动，自己复盘（用户 2026-12-18：以后没有顾问），写进流程改进日志。
- 分数只许升不许降，和真 Windows 对上了才算分。单题由 `check-base.sh` 里的 `single_questions_through_the_real_entry` 守着（只在本机跑：要钉死的 ntdll.dll 和 Rosetta）；
  `answers.sh ratchet` 管整卷的答案，等底座跑得起整卷再接进 CI（现在只跑它的自测）。
- 先深还是先广这类选择，写三行：依据的数字、推出的做法、什么数据出现就改主意（ADR 0120）。
- 过关、没过关、换路时，用白话告诉用户：过没过、数字、下一步（2026-12-18 起没有顾问，不再给顾问发消息、不看顾问的 issue）。
- Codex（2026-12-18 用户说暂时没有，直到用户说有）：桥上已有的成品可以当线索，不派新题、不回桥、不等它。
- 别的 AI（Codex、DeepSeek）给的东西，碰到底座就只当线索（2026-12-13 顾问的提醒，桥上 C-016）：
  - 它说「Windows 是怎么做的」只当猜测，先写成题让真 Windows 答，答对了才写进底座和 ADR；
  - 它写的代码不直接进 `base/`，挑出的错先核实、修复自己写；
  - 说法里带出 ReactOS、泄露源码、phnt 那类细节（内部结构名、未公开字段的偏移）的，整条不用，在 ADR 里记一句「来源不明，没用」。
  - DeepSeek 只看不是底座的公开代码和文档。
- 和 Codex 持续合作（2026-12-13 起，桥上 C-017）：每轮开头看 `~/Desktop/codex-沟通桥/Codex说.md` 有没有新的 X- 条目、`研究成果/Codex/成品/` 有没有新交的；
  审完在 `Claude说.md` 回一条，派题表 `docs/codex-tasks.md` 跟着改；「待派」一直留 2～3 题（没有合适的就少派，不硬凑）。
