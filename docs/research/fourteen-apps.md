# 十四款没碰过的 Windows 软件在底座上（2026-12-30）

全部无窗口跑（`KEAINIE_BASE_HEADLESS=1`），运行时是自己拷的一份，去掉了 `winecoreaudio.so`，所以声音都没测。下面点到的重现小程序，修好哪个根，哪个就登进 `tools/nt-answers`。
真 Windows 的答案来自 Windows Server 2025，问了六次，其中两次题没编过，成了四次。

## 结果

「平常的事」一栏只写亲眼在截图里看到、或者拿存出来的文件核对过的。

| 软件 | 版本 | 栈 | 开得了吗 | 平常的事 | 卡在哪 |
|---|---|---|---|---|---|
| Readest | 0.12.26 便携版 | Tauri 2（WebView2） | 不能 | 没到 | 弹框说找不到 WebView2 运行时（根 2 丙） |
| Tiny RDM | 1.2.7 便携版 | Wails（WebView2），中文开源 | 不能 | 没到 | 弹框要下载 WebView2，没点（根 2 丙） |
| DevToys | 2.0.9.0 便携版 | .NET 8，WPF 外壳 + Blazor WebView2 | 不能 | 没到 | 三道：地区名（根 3）、设置项（根 2 甲）、子资源（根 2 乙） |
| ILSpy | 11.3.0.10298 自带运行时 | .NET，Avalonia 12.2.1 | 窗口空白 | 没到 | 合成器的虚拟表面（根 1） |
| SourceGit | 2026.26 | Avalonia（NativeAOT） | 窗口空白 | 没到 | 同上。旁边放查证用的垫片后，主窗口和菜单都画得出、点得动 |
| dnSpyEx | 6.6.0 net-win64 | .NET 10，纯 WPF | 能 | 点开自带的 dnlib，代码带颜色显示，菜单能开 | 没有 |
| KeePass | 2.62 便携版 | .NET Framework WinForms（走 Mono） | 能 | 新建库并存盘，文件头是 KDBX 4。没有重开那个文件 | 没有 |
| Trilium Notes | 0.109.0 | Electron | 能 | 写了一条中英文笔记，从它的数据库里读回来一致 | 没有 |
| Umi-OCR Rapid | 2.1.5 | Python + Qt 5.15 QML，中文离线识字 | 能 | 识别一张截图，存出文本，中文那行全对 | 表情符号画成方框（根 6） |
| Shotcut | 26.11.15 | Qt 6.12 QML + MLT | 能 | 开 AVI、导出 MP4，核对是 h264 加 aac、4.01 秒 | 没有 |
| Aegisub | 3.5.1 便携版 | wxWidgets + OpenGL | 能 | 打中英文字幕、存盘、开视频，字幕叠在画面上 | 没有。头一次开 12 秒时还没有窗口 |
| JabRef | 6.0 便携版 | JavaFX，自带 JDK | 能 | 建示例库，存成 .bib，8236 字节 | 能用，日志不停刷警告（根 5） |
| Luanti | 5.18.1 + minetest_game 5.8.0 | C++，SDL2，OpenGL | 能 | 建世界、进去走，每秒 60 帧，最长一停 22 毫秒 | 没有。连着快打字丢过字（见「小的」） |
| DDNet | 20.3 | SDL2，Vulkan 或 OpenGL | 能 | 进主菜单，每秒 118 帧。没连服务器 | 该走 Vulkan 却退到 OpenGL 2.1（根 4） |

十四款里九款开得了、做得成；五款不行，都落在下面前三个根上。

## 下载

| 软件 | 网址 | sha256 |
|---|---|---|
| Readest | https://github.com/readest/readest/releases/download/v0.12.26/Readest_0.12.26_x64-portable.exe | b8027d0f5bad087478f6839c4bf3fc82639b7ad5b101eaf219d396201f02c359 |
| Tiny RDM | https://github.com/tiny-craft/tiny-rdm/releases/download/v1.2.7/TinyRDM_Portable_1.2.7_windows_x64.zip | e4ec11abe5ffccb3277d60eba3980b9b23d254b5906c4980ee39562a8ea9beb3 |
| DevToys | https://github.com/DevToys-app/DevToys/releases/download/v2.0.9.0/devtoys_win_x64_portable.zip | 5e6e73813f0f8324b4a0835e481989c87e205db2463976eabaf8711e1fb51032 |
| ILSpy | https://github.com/icsharpcode/ILSpy/releases/download/v11.3/ILSpy_windows_selfcontained_11.3.0.10298-x64.zip | 9024b681d474f27fec90397d96d60ad466752f6f89be37be85ddb38f50431d90 |
| SourceGit | https://github.com/sourcegit-scm/sourcegit/releases/download/v2026.26/sourcegit_2026.26.win-x64.zip | 3323805241ae95bad2da6ff0e4a60f03e9d3b1aea8a7afa7142c05e294c2f766 |
| dnSpyEx | https://github.com/dnSpyEx/dnSpy/releases/download/v6.6.0/dnSpy-net-win64.zip | 8ed48f165dc355e869f3a0037ad4f9216147f995a5ae0258b296eeef1f73aab0 |
| KeePass | https://sourceforge.net/projects/keepass/files/KeePass%202.x/2.62/KeePass-2.62.zip/download | 49b008e4ca9e9db9cb22e1173ec0f7676235b5309d7b47213cf81010cd1bbeed |
| Trilium Notes | https://github.com/TriliumNext/Trilium/releases/download/v0.109.0/TriliumNotes-v0.109.0-windows-x64.zip | e50645e7cbe94db4976f5cefd9582ab43a9d6490686b1766f314763be9517b10 |
| Umi-OCR | https://github.com/hiroi-sora/Umi-OCR/releases/download/v2.1.5/Umi-OCR_Rapid_v2.1.5.7z.exe | 659c55896c32a5e019dc7bde1713d0e5c73186a2c653bed84c4480fa1795b722 |
| Shotcut | https://github.com/mltframework/shotcut/releases/download/v26.11.15/shotcut-win64-26.11.15.zip | d704c12a8ce6d1fbe1a13155578ee5cf36b749a26503500cce38d8e68f900b0d |
| Aegisub | https://github.com/TypesettingTools/Aegisub/releases/download/v3.5.1/Aegisub-3.5.1-x64-portable.zip | e8349f18e1bcd4d57e3361683a1289d8ce3f3baebad30228752a41414b444403 |
| JabRef | https://github.com/JabRef/jabref/releases/download/v6.0/JabRef-portable_windows.zip | 0f1b104759fdd6eca118fe9b5dd216fb7c8a74f481863431d27731dbbf269768 |
| Luanti | https://github.com/luanti-org/luanti/releases/download/5.18.1/luanti-5.18.1-win64.zip | f83e985f3cad0ea69bc121086a15f2fdb726f282ff5e429fe998df91fa33d2fc |
| minetest_game | https://github.com/luanti-org/minetest_game/archive/refs/tags/5.8.0.zip | f8ffdcb9cc385648fc30caf42f7f4249dc9ab284c9ca46e06c482133f7dbcf32（官方没给摘要，没核对） |
| DDNet | https://ddnet.org/downloads/DDNet-20.3-win64.zip | 31c3d361a237614fce1de9e1fb95d950a7ef046a5a1c82ba28c16fb564595b7c |

除 minetest_game 外都和官方公布的摘要核对过，一致。

## 没做对的，按根分

### 根 1：合成器的虚拟表面交不出 D3D11 纹理，Avalonia 的窗口整块空白

- **现象**：窗口有，里面什么都没画，透出桌面，一个核跑满。ILSpy、SourceGit 都这样。
- **怎么走到的**：Avalonia 先试 Windows.UI.Composition，底座没有 `ICompositor5.RequestCommitAsync`，退到 DirectComposition。它建设备时不给渲染设备，画的时候 `BeginDraw` 要的是 `ID3D11Texture2D`。
- **重现**：`dcomp-loop.cpp`，真答案 `dcomp-loop.windows-2025.txt`。

| | 真 Windows | 底座 |
|---|---|---|
| `BeginDraw(ID3D11Texture2D)` | 00000000，格式 87、绑定 0x20 | 80004002 |
| 提交后等一帧 | 00000000 | 80004001 |
| 三帧屏上的颜色 | 红、绿、蓝 | 一直是桌面色 |

- **两处要改**：
  1. `base/wine-patches/0294-dcomp-surface.patch` 的 `BeginDraw` 只认 `IDXGISurface` 和 `ID2D1DeviceContext`，别的一律答没有这个接口。应当对拿到的表面再问一次 `QueryInterface`。
  2. `0296-dcomp-render.patch`、`0297-dcomp-fill.patch`：设备建的时候没给渲染设备，提交就答没做。应当用表面工厂的那个 D3D11 设备。
- **查证**：`dcomp-shim.cpp` 是放在程序旁边的垫片，只补这两处，SourceGit 的主窗口和菜单就都画出来、点得动。ILSpy 没拿垫片试。
- **补完还剩的**：SourceGit 仍占满约 97% 一个核。推测是 DirectComposition 这条路没有新提交时不等帧（真 Windows 也是立刻回），要接上 `RequestCommitAsync` 那条才会停。没验证。
- **波及**：默认设置的 Avalonia 11、12 桌面软件应该都会碰到。估计是现在新写的跨平台 .NET 软件里很大一块。

### 根 2：WebView2 的软件一款都没开成，前后有三道坎

**甲、设置项。** `ICoreWebView2Settings` 的 `IsStatusBarEnabled`、`IsBuiltInErrorPageEnabled` 读写都答 80004001，`Settings2` 到 `Settings9` 问接口全答没有，可登记的版本号是 128，照理都该有。
- 碰到的：DevToys，两回都是异常没人接、直接退出（先是 `IsStatusBarEnabled`，补上后是 `Settings3`）。
- 重现：`wv2-settings.c`。
- 依据：微软 WebView2 Win32 参考的 `ICoreWebView2Settings` 到 `ICoreWebView2Settings9`。没问真 Windows。
- 改 `base/dlls/webview/abi.h` 和它的生成脚本：记下值、答成功，做得到的再真做。小。

**乙、子资源不问程序。** 程序用 `WebResourceRequested` 把整个站点交给网页时，底座只问主文档那一回，样式、脚本、图、`fetch` 都不问。
- 碰到的：DevToys，过了甲以后窗口里只有没有样式的 “Loading...”（`shots/devtoys-1.png`）。Tauri、Wails 的界面也是这么装的，所以光补上丙，它们大概率也会停在这里（没验证）。
- 重现：`wv2-subres.c`。底座上不管 `https://0.0.0.1/` 还是 `http://tauri.localhost/`，都只问了 1 回，外部脚本没跑，`fetch` 失败，`location.origin` 成了 `keainie-response://…`。照文档，命中过滤器的每个请求都该触发一次，来源该是原来的网址。
- 依据：微软 `ICoreWebView2::add_WebResourceRequested`、`AddWebResourceRequestedFilter`。没问真 Windows（那台机器上没有现成的加载器）。
- `docs/research/webmore.md` 已经写着「没有通用的 HTTPS 子资源拦截」。这里不需要通用的：主文档已经走了自己的私有方案，相对地址都落在同一个方案上，在 `cocoa/webview.m` 的方案处理里换回原网址、再问一回程序就行。绝对网址和 `location.origin` 要另想办法。中等。

**丙、静态链进程序的加载器。** Tauri 和 Wails 不装 `WebView2Loader.dll`，自己去找运行时，底座换 dll 那一招碰不到它们。
- 碰到的：Readest、Tiny RDM。
- 重现：`wv2-static.c`，步骤照 Wails 公开的 go-webview2 源码（MIT）：读 `EdgeUpdate\ClientState\{F3017226-…}` 的 `EBWebView`，装 `EBWebView\x64\EmbeddedBrowserWebView.dll`，调里面的 `CreateWebViewEnvironmentWithOptionsInternal`。底座只有 `Clients\…\pv`，这个键没有。
- ADR 0351 明写「不接静态链进去的加载器」。Tauri 和 Wails 的软件会一直开不了，要不要改这条由维护者定。做法可以是登记这个键、放一份同名 dll，把那个入口接到现有实现上。SDK 自带的静态加载器会不会多查签名或版本，没验证。

- **次序**：甲、乙、丙各挡一道，要都过了 Tauri 和 Wails 才开得了。DevToys 只差甲、乙和根 3。
- **顺带**：无窗口时 `MoveFocus` 答 80004005，DevToys 也会因此退出。这是测试模式自己定的答法，真窗口里会不会碰到没验证。我查证用的改动在 `wv2-trial.patch`。

### 根 3：合规但名单里没有的地区名，一律答无效

- **现象**：DevToys 一开就 `CultureNotFoundException`，它的语言表里有 `sr-SP`。
- **重现**：`culture.c`，真答案 `culture.windows-2025.txt`。`sr-SP`、`en-CN`、`zh-US`、`xx-YY` 都问了。

| 问 `sr-SP` | 真 Windows | 底座 |
|---|---|---|
| `IsValidLocaleName` | 1 | 0 |
| `LocaleNameToLCID` | 0x1000 | 0，错误 87 |
| 显示名 | Unknown Locale (sr-SP) | 空，87 |
| 小数点、短日期 | `,`、`d.M.yyyy.`（取自同语言的） | 空，87 |

- 完全没见过的 `xx-YY` 真 Windows 也认，格式用不分地区的那套。语言部分太长的 `abcdefghi-US` 才无效。
- **波及**：语言表里写了生僻组合的 .NET 软件，以及语言和地区不配套的用户设置，比如英文界面、地区中国的 `en-CN`。底座会不会把 Mac 的这种设置原样交给程序，没查。
- **改哪里**：借来的 kernelbase 的 locale 部分，名字合规就按语言找最近的数据，编号答 0x1000。改完 .NET 会不会就好没验证，我是把那个名字改掉绕过去的。
- **顺带**：`de-DE` 的短日期底座给 `d.M.yyyy`，真 Windows 给 `dd.MM.yyyy`。

### 根 4：Vulkan 驱动没登记，自带装载器的软件找不到它

- **现象**：DDNet 默认用 Vulkan，报没有 `VK_KHR_surface`，退到 OpenGL，最后落在苹果的 2.1。
- **根**：DDNet 旁边放着 Khronos 自己的 `vulkan-1.dll`，它到 `HKLM\SOFTWARE\Khronos\Vulkan\Drivers` 找驱动清单。借来的 `winevulkan.dll` 登记时要把清单写进 system32，底座的 system32 写不进去，它答 8000ffff，表里什么都没有。底座自己的日志里也有「登记不成：winevulkan.dll」。
- **重现**：`vkreg.c` 看登记，`vkext.c` 旁边放一份软件自带的装载器：只报 3 个扩展。带上清单路径登记后报 12 个，有 `VK_KHR_surface` 和 `VK_KHR_win32_surface`。
- **查证**：手工登记以后，DDNet 就用上 Vulkan 1.4，每秒 119 帧。
- **依据**：Khronos Vulkan-Loader 的 LoaderDriverInterface.md，Windows 上怎么找驱动。
- **波及**：自带 `vulkan-1.dll` 的游戏、模拟器和工具。有 OpenGL 后备的只是退下去，没有的开不了。
- **改哪里**：最省事，把清单文件随运行时带上，再在登记表里写一个值。两种位数各一份。

### 根 5：作业对象好些信息答「没有这个功能」

- **现象**：JabRef 的日志一直刷 `Attempt to query job object information failed`，不影响用。
- JDK 问的是第 14 类（处理器组）：先给零长度问要多长，再问。第一步两边一样（122，要 16 字节），第二步真 Windows 答得出一组，底座答错误 1。重现 `job14.c`，真答案 `job14.windows-2025.txt`。
- 另有 17 类真 Windows 答得出、底座答错误 1：5、10、12、13、16、17、18、20、26、28、29、30、32、44、46、48、49。重现 `job.c`，真答案 `job.windows-2025.txt`。
- **波及**：新版 JDK 的软件都会刷这行。JabRef 用着没看到坏处；JDK 拿不到时处理器数得准不准没核对。改 `NtQueryInformationJobObject`。

### 根 6：Qt 5 的界面里表情符号成了方框（没查到底）

- **现象**：Umi-OCR 首页和折叠按钮上的 U+1F448、U+1F53D 画成带叉的方框。
- 已经排除：`Segoe UI Emoji` 枚举得到，GDI 选得中，字表里有这几个字；DirectWrite 从 LOGFONT 换得到，认作彩色字体，字形号也对（`emoji.c`、`emoji-dw.cpp`）。剩下的在 Qt 换后备字体或 QML 画字那一段。真 Windows 上是否正常没有核对。

### 小的，没深查

- Luanti 的输入框里用台子连着快打字，两回都丢了第二个字母（`scan` 成了 `san`）；一个一个隔 0.7 秒打不丢，数字那次也不丢。是底座、台子还是游戏的缘故没查。
- DDNet 从窗口出来到菜单，两回都有约 8 秒停在开声音设备之前。我去掉了声音驱动，多半是这个缘故，没拿有声音的运行时对照。改用 Vulkan 后头一次开，显卡就绪前还多等了约 13 秒，没查。
- `DwmFlush` 连等 60 回，每回平均 3.6 毫秒，真 Windows 16 毫秒。只在无窗口模式量过。
- Trilium 日志有一条 `WSALookupServiceBegin failed with: 8`（查网络变动），不影响用。
- Umi-OCR 日志说 `EnableNonClientDpiScaling` 没实现、DXMT 建不了共享纹理，画面没看出问题。
- 提示「还没做」的系统调用：`NtGdiDdDDIEnumAdapters2`（Khronos 装载器问的）、`NtGdiDdDDICreateAllocation2`（Umi-OCR）。

## 最值得先修的三个

1. **根 1，合成器的虚拟表面。** 两处小改，已用垫片证明管用，换来整类 Avalonia 软件从空白到能用。
2. **根 2，WebView2。** 重点的一类，三款全军覆没。先做甲（小）和乙（中），DevToys 这类 Blazor 软件就有望；丙要先定改不改 ADR 0351，定了 Tauri 和 Wails 才有望。
3. **根 3，地区名。** 一碰到就开不了门，真答案已经齐了。

根 4 不在前三，但它最便宜：一份清单加一个登记值，可以顺手做掉。
