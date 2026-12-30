# 又二十款没碰过的 Windows 软件在底座上（2026-12-30，第二批）

全部无窗口跑（`KEAINIE_BASE_HEADLESS=1`），运行时去掉了声音，所以声音都没测。没有动任何代码树，只写了这一个夹。
真 Windows 的答案来自 CI 上的 Windows Server 2025（没有显卡，画图走 WARP；装了 Visual Studio）。
结果那张表是第一遍看到的，修完以后的看「重开」那节。
重现和真答案在 [tools/nt-answers/twenty](../../tools/nt-answers/twenty)：`名.c` 是题，`名.windows-2025.txt` 是真 Windows 答的。还没登进题单，修哪条登哪条。

**量时间的先看这句**：测试用的底座是没开优化的编法，每次系统调用 600 到 1100 纳秒，正式编法是 80 左右。这不是退步。下面写了「正式编法」的才拿来下结论。

## 结果

「平常的事」只写在截图里看到、或拿存出来的文件核对过的。

| 软件 | 版本 | 框架或做法 | 开得了吗 | 平常的事 | 卡在哪、哪里不对 |
|---|---|---|---|---|---|
| ArcCreate | 1.2.68 | Unity（Mono 后端） | 能，中文界面，每秒 109 帧（测试编法） | 新建工程，`project.arcproj` 存出来了 | 不存在的文件它都当成有：谱面 `2.aff` 没建，封面、背景填了没有的图（根 1） |
| VNote | 4.22.0 | Qt 6 WebEngine，中文开源 | 不能，开起来就退 | 绕开显卡后中文界面、编辑、网页预览都对 | 共享贴图（根 2） |
| Butterfly | 2.6.5 | Flutter，新引擎 Impeller | 窗口空白 | 查证用的垫片绕过后，界面全对，建了笔记、画了一笔 | 着色器编译（根 3） |
| PowerShell | 7.7.1 | .NET 命令行 | 能 | 对象、JSON、并行、压缩、后台作业、自带模块都对 | 没有终端时跑外部命令报错（根 4）；`Get-CimInstance` 不行（没有 mi.dll） |
| PhotoDemon | 2025.12 | VB6，32 位 | 不能，一声不吭 | 没到 | 没有 msvbvm60.dll，也不说（根 5） |
| MusicPlayer2 | 2.78 x86 | MFC，32 位，中文开源 | 不能，一声不吭 | 没到 | 要另装微软 VC 运行库（要点同意，没装）；不说缺什么（根 5） |
| NAPS2 | 9.0b1（预发布） | 自带 .NET，Eto 加 WPF | 能，中文界面 | 导入图片、存成 `成品.pdf`，72712 字节，Mac 打得开 | 缩略图全是麻点（根 6） |
| 小熊猫 C++ | 3.5 | Qt 5 加 MinGW，中文开源 | 能 | 写中文程序、编译、运行、断点调试，结果对 | 断点调试以前不行（根 7），已修 |
| TuxGuitar | 2.1.1 | SWT，自带 Java | 能 | 记三个音，存出 883 字节的 .tg | 工具栏的底没人画，留着旧像素（根 8） |
| DevWinUI Gallery | 12.1.0 | WinUI 3，自带运行时，NativeAOT | 不能，一开就没 | 没到 | 等待包三个接口没有（根 9） |
| NanaZip | 7.0.1935.0 | MSIX，系统 XAML，国内开发者 | 不能 | 没到 | 弹 K7ModernInitialize Failed。系统 XAML 没有，已知的 B183 |
| QuickLook | 4.6.0 | .NET Framework 4 WPF，国内开发者 | 能，慢 | 看了 PNG、zip、txt | 开起来要 15 秒多处理器时间（根 11）；zip 里小图标带黑边，没查出原因 |
| Janice | 0.10.0 | Go 加 Fyne | 能 | 拖进中文 JSON，显示对 | 没有 |
| Thonny | 5.0.1 便携版 | Python 3.14 加 Tkinter | 能，简体中文 | 写中文脚本、按 F5 跑，写出的 `成品.txt` 内容对 | 表情单色，和引号略挤 |
| Gaphor | 3.4.0 便携版 | GTK 4 加 libadwaita | 能 | 画类图，加类「可爱捏类」，存出 73263 字节的 .gaphor | 没有挡路的（小毛病见后） |
| Pixelorama | 1.2.5 | Godot | 能 | 画一笔，存出 .pxo；每秒 98.6 帧，最长一停 27.6 毫秒 | 没有 |
| AutoHotkey 加 Ahk2Exe | 2.0.36、1.1.37 | 脚本打包成 exe | 能 | 把中文脚本编成 exe，界面、热键、定时器、写文件都对 | 没有 |
| Krokiet | 12.0.2 | Rust 加 Slint（Skia、OpenGL） | 能，中文界面 | 找出两份一样的中文名文件（没删） | 没有 |
| WinMerge | 2.16.60.2 | MFC，32 位 | 能，中文界面 | 对比两份中文文件，差异标得对 | 没有 |
| Double Commander | 1.2.13 | Lazarus | 能 | 建了「新夹」，复制框打得开。没有真复制 | 系统是中文时界面仍是英文，没追 |

另有 Pinta 3.1.2（GTK 4，Inno 安装包）：安装到第三步是许可页，要选「I accept」，停在那里没点，换成了 Gaphor。

二十款里十四款开得了，其中五款有明显做错的（ArcCreate、PowerShell、NAPS2、小熊猫 C++、TuxGuitar）；六款用不了。
没覆盖到的：Java Swing、Cygwin 或 MSYS 程序、ClickOnce、NSIS、Inno、WiX、Squirrel 之外的安装器、CudaText、PowerShell 的 Pester 模块。

## 重开（2026-12-30 下午，v5-115 的底座）

修完根以后，把照出它的那个软件原样重下、重开一遍（无窗口，看截图）。包的摘要和下面表里一致，看完删了。

| 软件 | 以前 | 现在 |
|---|---|---|
| Butterfly | 窗口空白 | 主界面、画布都对，不用垫片 |
| ArcCreate | 不存在的文件都当成有 | 用它自己那份 Mono 问，全答没有；新建工程的框对，封面是「没选图」 |
| PhotoDemon | 一声不吭 | 弹框写明缺 MSVBVM60.DLL，是 Visual Basic 6 的运行库。库本身还没有（B271） |
| NAPS2 | 缩略图全是麻点 | 导入两张，缩略图对 |
| 小熊猫 C++ | 断点调试不行 | 写、存、编译（1 秒）、运行都对；另存框以前不选中默认名，打的字插在旧名字前面，照真 Windows 改了（补丁 0962）。断点调试在 B274 合进来以后又修了一处才行：子进程主线程的线程块一直记成 0，gdb 算错装载地址（`dbg6.c`）。现在点断点、单步、看变量都对 |
| TuxGuitar | 工具栏底是旧像素 | 开了主题以后变成一片黑，图标看不清：擦底的通知里矩形是空的。照真 Windows 改了（补丁 0961），全对 |

教训：题全满不等于软件能用。TuxGuitar 那处，工具栏的题一行没错，因为题里没有一条是「照通知给的矩形涂底」的；重开一遍才照出来。

## 下载

全部来自官方 GitHub 发布页，sha256 都和发布页登记的摘要核对过，一致。包和解开的程序都删了。

| 软件 | 网址 | sha256 | 大小（MB） |
|---|---|---|---|
| AutoHotkey | https://github.com/AutoHotkey/AutoHotkey/releases/download/v2.0.36/AutoHotkey_2.0.36.zip | 1ee596f7ea09bef288de4576148b870ffc4a87927450efb0756e253d73fb545f | 3.0 |
| Ahk2Exe | https://github.com/AutoHotkey/Ahk2Exe/releases/download/Ahk2Exe1.1.37.02a2/Ahk2Exe1.1.37.02a2.zip | c29b8c3a5124850d79fc9e66e2ca79677c377d7f31631ad3022ba159c5d9e3be | 0.5 |
| Janice | https://github.com/ErikKalkoken/janice/releases/download/v0.10.0/janice-0.10.0-windows-x64.zip | 2cca9606cb06f18c96f25a7784b90f9a39364d28090bb65e48cc1b24d2c209af | 11.7 |
| Thonny | https://github.com/thonny/thonny/releases/download/v5.0.1/thonny-5.0.1-windows-portable-x64.zip | 031f2df02ca1e849cb677f5f2597e23e5826e8aab9bcaa96e05170667155ae9f | 46.2 |
| PhotoDemon | https://github.com/tannerhelland/PhotoDemon/releases/download/v2025.12/PhotoDemon-2025.12.zip | 269095087093575a975a66a9588cd8bcc18ff356d20fd4b2851f7e1088df75a1 | 22.6 |
| Butterfly | https://github.com/LinwoodDev/Butterfly/releases/download/v2.6.5/linwood-butterfly-windows-x86_64.zip | d2acdbdcc2bc4d078be55ae65b28965b46a755d9c2cb3c3cd00f6a710e49f5d1 | 30.2 |
| NanaZip（散文件） | https://github.com/M2Team/NanaZip/releases/download/7.0.1935.0/NanaZip_7.0.1935.0_Binaries.zip | f5c2604ebc8bd5eb44d6192513beae7b7a3bd6f5276c75b0844c4bb4bd9c857c | 8.8 |
| Pinta | https://github.com/PintaProject/Pinta/releases/download/3.1.2/Pinta-x86_64.exe | 6c5c9252716a0a6860a25b3184a171045e8d4fca7b15ff3beb635bbe48bb16f6 | 60.7 |
| DevWinUI Gallery | https://github.com/ghost1372/DevWinUI/releases/download/v12.1.0/DevWinUIGalleryNativeAOT-v12.1.0-x64.zip | 66d2b491c42abffa4a4abd9a7b2fd275e047f7484c068e67801d2719a5775ed1 | 160.5 |
| NanaZip（msixbundle） | https://github.com/M2Team/NanaZip/releases/download/7.0.1935.0/NanaZip_7.0.1935.0.msixbundle | 7b1944649655e0d1ca908d5793410afd56755ff702718b8f87142f1fad839ca1 | 12.6 |
| Gaphor | https://github.com/gaphor/gaphor/releases/download/3.4.0/gaphor-3.4.0-portable.exe | e8457730a0b1d5eecb633b6307018f58bb93fc953bbd7d3871b3d61165fbeb6a | 46.7 |
| QuickLook | https://github.com/QL-Win/QuickLook/releases/download/4.6.0/QuickLook-4.6.0.zip | a0f6cf0bb06252ae6dd499dedd0939e68751b9ff9e38399d78b08a530cd6f975 | 134.1 |
| 小熊猫 C++ | https://github.com/royqh1979/RedPanda-CPP/releases/download/v3.5/RedPanda.C++.3.5.0.win64.MinGW64_15.3.0.Portable.7z | 8ebab1e723d25f2f8eef122afdd9e50a7540d409fc9a282286a89504da5e3238 | 62.0 |
| TuxGuitar | https://github.com/helge17/tuxguitar/releases/download/2.1.1/tuxguitar-2.1.1-windows-swt-x86_64.zip | 365205c5a42e32ab05088f9451bcda5c2ab487d93d905cfa84b3934de63e6143 | 130.8 |
| VNote | https://github.com/vnotex/vnote/releases/download/v4.22.0/VNote-4.22.0-win64.zip | 3a7046648b3b4d9fc3c5d4299e841cf4a73d2d62eb9e2d28f1c4f8e5b731a2ae | 198.2 |
| Pixelorama | https://github.com/Orama-Interactive/Pixelorama/releases/download/v1.2.5/Pixelorama-Windows-64bit.zip | 23b7a783ebd51e3ff939ccebb6713dec2c649943493bb7650202e138d25285a6 | 41.5 |
| MusicPlayer2 | https://github.com/zhongyang219/MusicPlayer2/releases/download/V2.78/MusicPlayer2_V2.78_x86.zip | 9824d64246982604546e93eedc0143de648198ecb1d983bfd6ea2abb521bc789 | 6.1 |
| PowerShell | https://github.com/PowerShell/PowerShell/releases/download/v7.7.1/PowerShell-7.7.1-win-x64.zip | 8f4c3878c8da9a5a599c23294fd585ab3c4269a4ec140cf18b7904cdca132a48 | 115.5 |
| WinMerge | https://github.com/WinMerge/winmerge/releases/download/v2.16.60.2/winmerge-2.16.60.2-exe.zip | 926086492b708991a5404dd3348771839073611ec6e1c63466483e28a60feb2e | 24.9 |
| Double Commander | https://github.com/doublecmd/doublecmd/releases/download/v1.2.13/doublecmd-1.2.13.x86_64-win64.zip | 821734f192078c4cb0c65fc08bf2b40d5fa2dfc7d0ae256b6f127f1eada01be1 | 16.6 |
| Krokiet | https://github.com/qarmin/czkawka/releases/download/12.0.2/windows_krokiet_on_windows_skia_opengl.exe | 102d97dd4bd8ffe798136c45137a4986f0e31f355a593fc64dcfd415e705554f | 66.2 |
| NAPS2 | https://github.com/cyanfish/naps2/releases/download/v9.0b1/naps2-9.0b1-win-x64.zip | d8fa8bb585379e8c9b4edb2a537f1bb7d1ef0c299a0ab0d520f1572d484139b7 | 109.7 |
| ArcCreate | https://github.com/Arcthesia/ArcCreate/releases/download/1.2.68/StandaloneWindows64.zip | 51a8a65a63ce017c834ffd04d9d430433f37669591fc0c30ace66616f3c662bb | 91.1 |

## 没做对的，按根分

### 根 1：`gs:[0x68]` 没铺，Unity 里不存在的文件都答「有」

- **现象**：ArcCreate 新建工程时报找不到 `2.aff`。它的公开源码写着「`File.Exists` 答没有，就新建一份」，可它没去建。没选过的封面和背景图也自己填上了；一开始的 `keybind.yaml` 找不到、皮肤图 404 是同一类现象，那几处没有逐一核对源码。
- **怎么走到的**：Unity 自带的 Mono 调系统接口后，直接用 `gs:[0x68]` 读上一次的错误号（Mono 公开源码 `mini-amd64.c` 的 `emit_get_last_error`）。在 Mac 上 gs 指着系统自己的线程数据，底座铺了 08、10、20、30、40、48、58、60 和 TLS 那一片（ADR 0128、0323），**没有 68**。读到 0，Mono 就当成功，`File.Exists` 答有。
- **重现**：`monoexist.c` 借 Unity 自带的 mono 直接问 `File.Exists`，四个不存在的路径都答 1，错误号都是 0。先手工往 `gs:[0x68]` 写 2 再问，都答 0。因果坐实。
- **真答案**：`gsteb.c` 不靠 Unity，直接比 gs 里的和线程块里的。真 Windows 全一样，写进去 `GetLastError` 看得见；底座 `gs:[68]` 不一样、写了也看不见。`gs:[18]`、`gs:[38]` 也不一样，`gs:[28]` 写了看不见，还没碰到靠它们的程序。
- **怎么修**：照 ADR 0323 的路子，让 `SetLastError`、`RtlSetLastWin32Error` 和借来的库里直接写 `LastErrorValue` 的地方同时写 `gs:[0x68]`，`GetLastError` 从那里读；进出 Windows 时这一格要换（在 Mac 上它是 13 号格，系统自己可能用）。要留意每次系统调用多付的钱。
- **修好了**（2026-12-30，[ADR 0405](../adr/0405-last-error-in-gs.md)）：0x68、0x28、0x38 都铺了，0x18 不能换（Mac 靠它挂起线程）。题 `twenty/gserror.c`、`twenty/gsteb.c` 登进了题单。ArcCreate 的包已经删了，它自己还没重跑。
- **挡住多大一类**：所有 Mono 后端的 64 位 Unity 游戏和工具。不会开不了门，但凡「没有存档就新建」「有配置才读」都会走错，还有别的看错误号的接口。IL2CPP 后端的没测。底座自带的 wine-mono 没这个毛病（同一道题答对，`monoexist-winemono.base.txt`）。

### 根 2：Direct3D 11 的共享贴图一种都建不成

- **现象**：VNote 开起来就退（退出号 3）。
- **怎么走到的**：Qt 6 WebEngine 把网页画在一个设备上、交给另一个设备，用共享贴图。底座没做 `NtGdiDdDDICreateAllocation2`（0x10da）和 `NtGdiDdDDICreateKeyedMutex2`（0x10e3），`CreateTexture2D` 答 80004005。关掉显卡加速后 VNote 全对。
- **真答案**（`shtex.cpp`）：四种格式里 SHARED、SHARED_KEYEDMUTEX、NTHANDLE 加 SHARED、NTHANDLE 加 KEYEDMUTEX 都建得成，另一个设备打得开；BGRA 那种还读回了对的像素。没有显卡的 WARP 也行。只给 SHARED_NTHANDLE 答 80070057。底座前三种格式都答 80004005；NV12 连格式都不认，答 80070057。
- **怎么修**：先做同一进程里两个设备共享，用同一张 Metal 贴图；锁用一个带号的互斥量。跨进程的再走 Metal 可共享的贴图句柄。NV12 另算。
- **做到哪了**（2026-12-30，ADR 0404）：同一个进程、跨进程的二维贴图，两种句柄，键控互斥都通了，`shtex` 21 行对 17，差的 4 行是 NV12（DXMT 不认这种格式）。跨进程没走 Metal 的贴图句柄（它要一条 XPC 连接），走 IOSurface。VNote 用本机试编的 DXMT（带补丁 0019 到 0021）开得到主界面，中文、公式、代码块的预览，滚动、改大小、来回切、关掉重开都对；网页画面以前偶尔一直空白，是画的设备只叫 Flush、读的设备马上就用，没人排先后（`shflush`）。整编的 DXMT 还没试。
- **挡住多大一类**：Qt WebEngine，录屏和直播，用硬件解码的播放器，把 Direct3D 画面放进 WPF 的软件。只实测了 VNote，其余是按接口用途推的。

### 根 3：着色器编译器两处

- **现象**：Butterfly 窗口一直空白。
- **甲，不会做**：带 `[flatten]` 的 if 里有 `break` 或 `switch` 时，整份编译失败（E5017）。`hlslflat.c` 前十四种写法真 Windows 全编得过，底座有六种答 80004001。
- **乙，慢得离谱**：循环每多展开一轮，时间乘五到六倍。`hlslslow.c` 展开 7、8、9、10 轮，底座 16、82、501、2750 毫秒，真 Windows 都是 2 到 3 毫秒。绕过甲以后，Butterfly 的主着色器一份就要 8.9 秒，头一帧约 33 秒。
- **怎么修**：都在 vkd3d-shader 的 `hlsl_codegen.c`。甲：铺不平的退成普通分支，照样编过。乙：`evaluate_conditionals_recurse` 对同一个条件反复往下算，加一层记忆。
- **挡住多大一类**：新引擎的 Flutter 桌面软件，以及运行时现编 HLSL 的程序（经 ANGLE 的浏览器内核、一部分游戏）。实测的只有 Butterfly。

### 根 4：没有终端时，控制台只有半个

- **现象**：PowerShell 没有终端时跑一次外部命令，就报设置窗口标题失败（Invalid access 0xC）。
- **真答案**（`conless.c`，父进程用 `CREATE_NO_WINDOW` 开子进程）：真 Windows 给一个看不见但完整的控制台，标题、代码页、进程名单都答得出。底座 `CONOUT$`、`CONIN$` 打得开，可是读写标题、问和设代码页全答 0、错误 12。从 Mac 管道直接跑也一样。`mi.dll` 等六个库的有无也在这道题里。
- **怎么修**：`CREATE_NO_WINDOW` 或没有终端时，照样建一个不显示的控制台，标题、代码页记在里头；`DETACHED_PROCESS` 才是真没有，那一种底座大体已对。
- **挡住多大一类**：图形软件在背后跑的命令行工具：开发环境调编译器、.NET 的 `CreateNoWindow`、脚本里的 pwsh。多数工具不问标题，所以是零星报错，不是全倒。

### 根 5：缺运行库时一声不吭，系统自带的老库也少几个

- **现象**：PhotoDemon、MusicPlayer2 双击后什么都没有，退出号 53。
- **真答案**（`nodll.c`）：真 Windows 弹框，标题「程序名 - System Error」，写明缺哪个 dll；程序设了 `SEM_FAILCRITICALERRORS` 才不弹。底座两种都不弹。
- **老库**：干净的真 Windows 有、底座没有：`msvbvm60.dll`（VB6，只有 32 位）、`mfc42.dll`、`mfc42u.dll`、`asycfilt.dll`、`msjet40.dll`（Access 数据库，只有 32 位）。`mfc140u.dll` 真 Windows 也不带，要软件自己装。
- **怎么修**：先弹框，这一步小、马上有用，对 Mac 用户还可以多说一句去哪里装。微软的库不能放进我们的包，VB6 那份要维护者定：指路让用户装，还是自己写。
- **挡住多大一类**：所有 VB6 软件和 VC6 时代的 MFC 软件；不说话这一条波及任何少装运行库的软件。

### 根 6：缩小图片时只取点，不先平均

- **现象**：NAPS2 的缩略图全是麻点。它走的是哪条接口没追，下面两条都错。
- **真答案**（`shrink.cpp`，条纹和棋盘缩小七倍半，看剩多少麻点，0 是一片匀灰，128 是全麻）：GDI+ 除「最近点」外，真 Windows 0 到 8，底座 64 到 104。WIC 的 fant 真 2 到 13、高质量三次真 0，底座五种方式一律 128，等于全当最近点做；WIC 的 linear、cubic 真 Windows 自己也剩 32 到 88。`StretchBlt` 的 HALFTONE 底座是好的。
- **怎么修**：GDI+ 和 WIC 的缩放按比例取一片来平均；WIC 五种方式分开做。大图缩小本来就常见，写的时候顺手量快慢。
- **挡住多大一类**：看图、扫描、相册、文件管理器的缩略图，WinForms 里缩小显示的图标和照片。能用，但一眼就觉得糊、花。

### 根 7：调试别的程序、往别的程序里建线程都没有

- **现象**：小熊猫 C++ 下断点，gdb 说 `Error creating process ... (error 1): Invalid function`。
- **真答案**：`dbg.c`（最小的调试器）在真 Windows 上从开进程、断点、单步到脱开全走通；底座 `NtCreateDebugObject`（0xa6）没做，第一步就停。`rthread.c`：真 Windows `CreateRemoteThread` 建得成、代码跑了、能让对方载入 dll；底座 `NtCreateThreadEx`（0x85）跨进程没做，答错误 1。跨进程要内存、写内存是好的。
- **怎么修**：调试对象、等事件、继续、读写线程上下文是一整块，照公开的调试接口文档做。跨进程建线程单独做，小得多。
- **挡住多大一类**：gdb、lldb 和所有带调试的开发环境；跨进程建线程波及覆盖层、部分输入法、自动化工具（这一句是推的，没实测到软件）。

### 根 8：系统主题没开

- **现象**：TuxGuitar 的工具栏底留着别处的旧像素。
- **真答案**（`theme.c`）：真 Windows `IsThemeActive` 答 1，二十个控件类的主题都打得开；底座答 0，一个都打不开。父窗口不画底时，真 Windows 的扁平工具栏自己把底填满，底座不填。复选框、按钮角、标签页真 Windows 会请父窗口来画底，底座自己涂灰。
- **修了**（补丁 0950 到 0953）。根有两层：系统登记项由底座自己摆，漏了 ThemeManager 那五个值；样式文件也没有摆在 `GetCurrentThemeName` 该答的地方。
  样式就用 Wine 自己的 light（LGPL），图一张没加，缺的类、颜色、边距、尺寸、字体照问来的接口答案补在它的文本里。
  通用控件照旧分两种：清单里要了 comctl32 第 6 版的才带主题，没要的还是老样子，真 Windows 也是这样（`theme/who.c`）。
- **请父窗口画底**（`theme/brush.c` 七种父窗口乘十一种刷子，`theme/parentbg.c`）：父窗口自己处理了 WM_PRINTCLIENT，它画的就是底；落到 DefWindowProc 的不算画过，这时才轮到 WM_CTLCOLOR 的刷子。以前刷子总盖在上头，标签页上的复选框就一个灰块。透明的工具栏先画进一张黑图再贴，父窗口不画也不留旧像素。
- **反着审一遍又修的**（补丁 0954 到 0960）：样式里没有的部件和状态，编号 96 以内真 Windows 照类的样子画，不是答 E_FAIL（`theme/nopart.c`）；从右到左的窗口里勾和叉不反过来（`theme/mirror.c`），先画内存再贴的字也不反（`theme/dclayout.c`，根在底座：内存 DC 要带着窗口的布局）；父窗口在别的线程时也认得它画没画（`theme/edge.c`）；缓冲画图和 IP 控件每回漏一个 GDI 对象（`theme/more.c`）；两倍屏上留着的小图放不下、个个重拼（`theme/again.c`）。
- **快慢**：开着主题和以前的老样子比，窗口头一次显示 79.5 毫秒变 81.4，整窗重画 2.97 变 2.63，五十个控件的对话框 5.55 变 5.48，单个按钮 0.039 变 0.033（发行版底座，各 11 回取中位数）。样式头一次有人打开类才读，不开窗口、不用主题的程序不碰它。
- **还不一样的**：高对比度下真 Windows 换一份全用系统颜色的样式、仍答主题开着，我们没有那一份，关掉画老样子。边角的透明像素、控件自己的颜色是样式的事，不强求一样（按钮禁用时只有字变灰，底和边与平常一样，真的会淡一点）。外壳自己用的几类（开始菜单、任务栏、搜索框）没做，深色的滚动条还是浅的，缓冲动画直接到后一张。
- **挡住多大一类**：所有用系统控件的软件（SWT、WinForms、MFC、Lazarus）。能用，但看着是二十年前的灰样子，个别地方画脏。

### 根 9：自带运行时的 WinUI 3 一开就没

- **怎么走到的**：缺 `NtCreateWaitCompletionPacket`、`NtAssociateWaitCompletionPacket`、`NtCancelWaitCompletionPacket`。
- **真答案**：`waitpacket.c` 把行为问全了：事件响后送到完成端口、只送一次、自动事件被用掉；还在等时再关联答 c00000ef；取消时已经进队又不许拿掉答 00000103；目标是完成端口答 c00000f1。
- **怎么修**：这三个微软有公开页（https://learn.microsoft.com/en-us/windows/win32/devnotes/ntcreatewaitcompletionpacket ），能做。**后面还有第二道**：九个 ALPC 函数，没有公开文档，要维护者定。再后面缺的见 `winui3-imports.txt`。没走到出窗口，所以修完这一道还不能用。

### 根 10：常用的 WinRT 类缺六成

不是哪款软件撞出来的，是撒网问的（`winrtcls.c`）：桌面程序常用的 116 个类，真 Windows 114 个拿得到，底座 44 个。
缺的里头常用的：`Storage.StorageFile` 和 `StorageFolder`、三个文件选择器、`Clipboard` 和 `DataPackage`、`ToastNotificationManager`（通知）、`Imaging.BitmapDecoder` 和 `SoftwareBitmap`、`DataReader`、`InMemoryRandomAccessStream`、`Data.Pdf.PdfDocument`、`Media.Ocr.OcrEngine`、`Launcher`、`HttpClient`、`Globalization.Calendar`、`PasswordVault`。
真 Windows 系统夹里另有很多 dll 是底座没有的，名单在 `dlls.windows-2025.txt`（64 位多 3603 个，大半是系统内部的，不必追）。

### 根 11（慢）：边跑边编译的程序，改一次代码收 20 到 30 微秒

- **现象**：QuickLook 开到能用，正式编法处理器 15.3 到 15.7 秒，钟表 12 到 21 秒以上（机器忙闲不同）。主线程采样里 23% 花在 Mono 改调用点的那一条指令上，10% 在往代码页里抄。
- **真答案**（`smc.c`，往跑过的代码页里写）：新代码挨着跑过的 底座 20 微秒、真 Windows 0.1；改调用点 23 对 0.04。同样的机器码在 Mac 上不经底座直接跑也是 25 到 34（`smc.mac.txt`），所以**这是 Rosetta 收的钱，不是底座的**。
- **怎么修**：没验证出管用的修法。在内存里让 Mono 少改调用点，省下的没超过噪声。方向是改 wine-mono：调用点走数据格，不改代码；新代码别和跑过的放同一页。
- **挡住多大一类**：所有 .NET Framework 软件的启动。Unity 的 Mono 同样会改调用点，没量。

### 小的

- 图标（`icon.cpp`）：`.exe`、`.zip` 的图标和不认得的文件一样；文件框里文件夹有时画成纸页。真 Windows 都分得开。
- 字体名（`fontnames.cpp`）：没有 Segoe UI Light、Segoe UI Semibold（GDI 里问）、Cascadia Mono、Calibri、Cambria、Microsoft JhengHei；找不到时真 Windows 给 MS Sans Serif，底座给 Arial。
- 没有 `mi.dll`，PowerShell 的 `Get-CimInstance` 用不了；`Get-Service` 一个都列不出。
- 没做的用法，只在日志里见到、没追：`NtDeviceIoControlFile`（Thonny）、`NtCreateFile` 某种用法（小熊猫）、`NtQuerySystemInformation` 和 `NtQueryAttributesFile` 某种用法（Double Commander）。
- Gaphor 日志里：pango 说装不上「Segoe UI Bold」这类名字，触摸手势的设置答错误 120，存盘框里建快捷方式那一项失败。都没挡路，没追。
- `GetNamedPipeClientComputerNameW`、`IDCompositionDevice4` 没有，没走到。
- 命令行里真 Windows 有、底座没有的：nslookup、tracert、forfiles、calc、charmap、mspaint、route、getmac、cmdkey、compact 等，常用的里头缺二十四个。

## 最值得先修的三个

1. **根 1，`gs:[0x68]`**。改动最小，波及最大：所有 Mono 后端的 Unity 游戏都在答错「文件在不在」，而且不报错，用户只看到存档、配置不对。
2. **根 3，着色器编译器**。两处都在同一个文件，位置已找到，修完 Butterfly 从空白变成能用（垫片验证过）；乙那条对一切现编着色器的程序都省时间。
3. **根 2，共享贴图**。活大一些，但 Qt WebEngine 的软件默认就开不了，录屏、播放器多半也要它。

接着修的话：根 4、根 5 的弹框、根 6、跨进程建线程，都不大，每个都能让一片软件少一处毛病。

## 没做成的、没把握的

- 根 9 没走到出窗口；VB6 的程序一款都没跑起来。
- QuickLook 小图标的黑边试了三条路都和真 Windows 一样，没找到原因。
- ArcCreate 到界面出来 17 到 22 秒，当时机器负载 28，不作数。Gaphor 十五秒以上也只在测试编法、机器忙时看过，没细量。
- 声音全没测；没有一款测了两倍屏。
- 根 2、根 7 波及的面，写了「推的」的没有实测。
