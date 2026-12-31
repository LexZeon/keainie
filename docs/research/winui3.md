# WinUI 3 走到哪了（2026-12-30）

WinUI 3（Windows App SDK）是微软给新桌面软件的界面库，自己带着运行时，不靠系统里的 XAML。新写的 Windows 软件很多走它。
拿 DevWinUI Gallery 12.1.0（开源，GitHub 上发布的压缩包）当样子，在底座上从「一开就没」走到画面出来：菜单按钮、齿轮、转圈的动画都对。**主页的内容还出不来、点了没反应**，见下面「还差什么」。

做法：不看微软的源码（WinUI、Windows App SDK、Win2D、CsWinRT 都不看），不反汇编。只看公开文档、导入表，和它从外面叫了系统的哪些
函数、拿到什么答案（[tools/why](../../tools/why/README.md)）；每一样先写成小题问真 Windows Server 2025，再照答案写。

## 一路上挡住它的

一行一样，后面是题（在 `tools/nt-answers/twenty/`）。这些都不只是给 WinUI 3 用的。

| 挡在哪 | 以前怎样 | 题 |
|---|---|---|
| 进程间的端口（ALPC） | 一个函数都没有，头一叫就中止 | `alpc.c`～`alpc6.c` |
| 自由线程封送对象说自己是不是「敏捷对象」 | 答没有。C# 写的 WinRT 程序一层一层套着封送，直到栈用完 | `ftm.c` |
| WinRT 的错误信息 | 几乎是空壳 | `roerror.c` |
| 系统类 `CoreApplication`、`CoreWindow`、`Uri`、`UISettings`、`ApplicationLanguages` | 没有，或只有半壳 | `coreapp.c`、`winrtfew.c` |
| 系统的「盒子」`PropertyValue` | 数组取出来给的是盒子里头那块内存，程序照规矩释放就是重复释放 | `propval.c` |
| 合成目标放掉以后马上在同一个窗口再建 | 200 回里 175 回答「已经有了」 | `dcagain.cpp` |
| 替补字体的规则 `IDWriteFontFallbackBuilder` | 空壳 | `fallbuild.c` |
| 照粗细宽窄挑字体 `GetMatchingFonts` | 排好次序以后取错了字体 | `axispick.c` |
| 一段一段设字体轴的值 | 答「没做」；格式抄给排版时还会重复释放 | `layoutaxis.c` |
| **语言文件（`<语言>\<名字>.mui`）** | 从来不去那里找，字串、菜单、对话框一样也取不到。所有微软式的多语言程序都受影响 | `muifile.c` |
| 程序说自己要用哪几种语言 | 说了不算。很多安装程序靠它换语言 | `uilangs.c`、`reslang.c` |
| 窗口的「取完了告诉我一声」（user32 2582 号，没有名字） | 没有 | `dispatch.c` |

少的导入一次查齐的办法：`tools/why/imports.py` 把整个程序夹对着运行时比一遍。

## 画面那一段

界面线程和合成线程各有一台 DirectComposition 设备，隔着句柄交画面。从外面看到的样子：

1. 界面线程用 `dcomp.dll` 的 1040 号要两个合成句柄 H1、H2，在设备上各开成一个可视块 V(H1)、V(H2)。
2. 窗口的合成目标把根设成 V(H2)；又把 H2 开成一个**目标** T(H2)，根设成 V(H1)。
3. 合成线程把 H1 开成目标，挂上画好的表面。每一帧先收界面线程递来的贴图，等显卡说「前面都画完了」，再画、再提交。

也就是同一个句柄有两头：开成目标的那一头设根，开成可视块的那一头就显示那个根。规矩（`dcshare.cpp`，72 行）：

- 只有 1040 号给的句柄开得了，别的句柄答 80070006；只认目标、可视块、可视块 2 三种接口，别的答 80070057。
- 一个句柄两头各只能开一回，再开答 80070005，换一台设备也一样。两头可以在同一台设备上。
- 目标那头设根、提交，窗口里马上变，可视块那头不用跟着提交。没提交的不显示；根设成空就什么也没有。
- 可视块那头自己的位移照样算数；不收孩子（80070057），不收内容（80004005，设成空也是）。
- 开好以后把句柄关了，照样通。目标那头放掉了，最后那个画面还留着。可以一串接一串。

一路上挡住画面的，也都不只是给 WinUI 3 用的：

| 挡在哪 | 以前怎样 | 题 |
|---|---|---|
| 显卡「前面都画完了叫我」（`EnqueueSetEvent`、`Flush1`、栅栏的事件） | 一直答失败；合成线程等不到，整片白 | `enqueueset.cpp` |
| 着色器拼接器（`D3DCreateLinker`、`D3DCreateFunctionLinkingGraph`） | 建得出来，什么都不做。每一种画刷都是现拼的 | `dxlink.cpp` |
| 一张纹理的某一层当画布（`CreateSubresourceSurface`） | 答失败 | `subsurf.cpp` |
| 线程池和定时器两个系统类 | 异步动作是空壳，定时器没有 | `wintp.c` |
| 问一个句柄叫什么名字（`NtQueryObject`） | 几乎全答「没有这一类」 | `objnames.c` |
| 显卡是哪一代驱动模型、列显卡 | 没做 | `adapterinfo.c` |
| 窗口「被挡住了告诉我」 | 登记得上，从来不响 | `occluded.c` |
| 可视块的边缘、取点、背面、半透明、反色、取小、次序 | 多半不认；没说过的边缘当成软的，其实是硬的 | `dcmodes.cpp` |
| Direct2D 的五种叠法（`SetPrimitiveBlend`） | 只记着，不用 | `primblend.cpp` |

没有公开文档的接口，每一格只照外面看得到的答：

| 向谁要 | 号 | 弄清的 |
|---|---|---|
| DirectComposition 设备 | `d14b6158-c3fa-4bce-9c1f-b61d8665eab0` | 接在 `IDCompositionDesktopDevice` 后面，和它是同一个指针；第 29 格（句柄, 要哪个接口, 放哪）照句柄开成可视块或目标 |
| 同上 | `28d6ad3d-ee2a-4bcd-9419-7d54800435b1` | 同一个指针。第 45 格下一次提交是第几次，第 46 格到现在显示出来几次（`dccount.cpp`；两版的数法不同，照 Server 2022） |
| 同上 | `6b556968-2d25-11e2-99f6-8bc36088709b` | 另一个指针。第 3 格（第几号命令, 一个数）只送不答；第 8 格（事件）有提交显示出来就响，一台设备只收一个。照 Server 2022；2025 上第 8 格收两个参数，已经不是它 |
| 可视块 | `2c4eef28-1bc0-4736-b7dd-b62692f9bd67` | 接在 `IDCompositionVisual3` 后面；第 34 到 43 格都只有一个参数，没看出画面上有什么不同 |
| Direct2D 工厂 | `6f72c0a2-6db7-46e9-9b62-b58a23f4928b` | 第 4 格两个几何连变换一起合，第 5 格渐变画进内存，第 15 格照显卡设备建 Direct2D 设备（`d2dmore.cpp`） |
| Direct2D 绘图环境 | `2ea67ed7-d42e-4c07-9dd5-a91ea23e01d2` | 第 7 格换目标，第 9 格只许画哪一块，第 10 格罩在所有裁剪外面的一层裁剪，第 12 格同一张图再开一份（同上） |
| Direct3D 11 设备 | `f13ebcd1-672c-4f8b-a631-9539ca748d71`、`26c5dc23-e49c-4b0a-8f79-e7b1ac804d32` | 给显卡省事的提醒：接下来只画哪一块、旧内容不要了。答成功就行（`tiling.cpp`） |

每一格几个参数，64 位上看不准（多递少递都不出事，结构按值传也看不出来），32 位的真 Windows 上叫完看栈退了多少就一清二楚。

## 还差什么

- **主页的内容**：它从包里读文件，要系统类 `Windows.Storage.StorageFile` 一整类，我们没有；`Windows.System.Power.PowerManager` 也没有（B277）。
- **点击、键盘**：内核的输入口 `NtCreateCompositionInputSink`，系统类 `Windows.UI.Internal.Input.InputSite`、
  `ActivationConfigurationInputObject`，`coremessaging.dll` 的 `CoreUICreate`，鼠标当指针给（B285）。
- 右上角标题栏按钮那块是黑的，没查。

输入那几样在主线里都**没有**：上面说的画面是在工位里垫着替身开出来的（只记录、答成功），替身已经拿掉，
所以主线上的 DevWinUI Gallery 还停在 `CoreUICreate`，要等输入那一半写成真的才看得到画面。
