# Avalonia 的窗口空白、占满一个核，和自带 Vulkan 装载器的程序（2026-12-30）

成了。SourceGit（Avalonia 11.3）、ILSpy（Avalonia 12.2）的主窗口画得完整，停着不动各占一个核的约 4.5% 和 1%；自带 `vulkan-1.dll` 的程序
两种位数都找得到驱动，DDNet 20.3 从退到 OpenGL 变成走 Vulkan。

**想验证什么**：这两类软件不是各自有毛病，而是我们缺了公开接口。补上以后不认软件名也能好；要是补完还得按名字特判就停。

**怎么测**：M2 Max，280 Hz 的屏，无窗口、真显卡，机器上另有编译在跑（负载 14 到 27）。软件从各自的发布页下，
对过摘要，测完删掉；LunarG 的装载器那一包没找到官方摘要，没对。真 Windows 是云上的 Windows Server 2025，题先要显卡，没有就用 WARP。

## 窗口空白（补丁 0810）

| 程序要的 | 以前 | 真 Windows（[dcompdraw](../../tools/nt-answers/dcompdraw.cpp)、[dcomp-loop](../../tools/nt-answers/dcomp-loop.cpp)） | 现在 |
|---|---|---|---|
| 表面 BeginDraw 要 ID3D11Texture2D | 只给 IDXGISurface | 给；要不到的接口答 80004002、偏移清零 | 一样 |
| 建设备时传 NULL，表面另给显卡 | 画不上屏，等待答 80004001 | 照画 | 用内容自己那台显卡合成 |
| 没有改动就提交、等待 | 等一帧，10.36 毫秒 | 立刻回，0.00 毫秒 | 0.01 毫秒 |

## 占满一个核（补丁 0811）

空转的是程序自己的画图线程：Avalonia 拿不到 ICompositor5 就退到 DirectComposition，拿 WaitForCommitCompletion 当节拍器。
没有新提交时真 Windows 也立刻回，所以改慢这个函数是错的。真 Windows 上它根本不走这条，走的是 Windows.UI.Composition，
等 RequestCommitAsync 完成再画下一轮。于是把那条路补到它肯走。[comprt](../../tools/nt-answers/comprt.cpp) 问清了节拍、
效果画刷、圆角裁剪和窗口底图。现在什么都没改时 14.6 毫秒完成一回，在重画时 8.3 毫秒。

带 WS_EX_NOREDIRECTIONBITMAP、没有边框的窗口自己没有底图，没画到的点透出后面的窗口，也照答案做了；子窗口、带「分层」的后来在 `twenty/barewin.cpp` 里补齐。

| 题（两种位数一样） | 真答案行数 | 对上 | 差的 |
|---|---|---|---|
| dcomp-loop 两种参数 | 38 | 35 | 贴图的绑定标志 28 对 20，有意 |
| dcompdraw ask、mixed、time | 150、14、19 | 147、14、10 | 合成时钟那几个导出没做 |
| comprt objects、window、beat | 37、38、31 | 33、31、30 | 见下 |
| [d2dblend](../../tools/nt-answers/d2dblend.cpp) | 53 | 14 | 26 种混合都在，每个通道最多差 1（中间按 8 位取整） |

合成器的 Color、Luminosity 和 Direct2D 里编号 22、23 的正好对调，两道题各自问过。

## 自带 Vulkan 装载器（补丁 0812、0813）

Khronos 的装载器照 `HKLM\SOFTWARE\Khronos\Vulkan\Drivers` 找清单
（[LoaderDriverInterface.md](https://github.com/KhronosGroup/Vulkan-Loader/blob/main/docs/LoaderDriverInterface.md)）。
Wine 的 winevulkan.dll 登记时现写清单，底座的 system32 写不进去，整个登记就算没成。清单改由运行时带着，
登记仍在拼包时做好随包带走，没有多一个步骤。LunarG 1.4.370 的官方装载器，实例扩展两种位数都从 4 个变 15 个。

登记通了以后，官方 `vulkaninfo` 的 32 位版照出两处原来就有的毛病：问 Vulkan 1.4 属性时程序备好的数组没交给驱动
（Wine 生成器漏的，它自己的 `vulkan-1.dll` 也一样会崩）；32 位程序的句柄只对齐到 4 字节，底座的调试版当场中止。都修了。
`HKLM\SOFTWARE\Khronos` 因此有了。[wowmark](../../tools/nt-answers/wowmark.c) 顺带问过它在不在，答题那台机器没有显卡驱动、
答没有，两种位数各少对一行；这是装没装驱动的差别，不是 WOW64 的行为。底没有动，留给收的人定。
小题 [vkdriver](../../tools/nt-answers/vkdriver.c)、[vkprops](../../tools/nt-answers/vkprops.c) 的答案照规范写，不是问来的。

## 还差的，从哪里接着做

- 背后画刷不取底下的内容，当透明；窗口背后和壁纸画刷给一片实色，不取桌面。真做要先读回已经合成的画面。
- 合成时钟没有：DCompositionWaitForCompositorClock、BoostCompositorClock、GetFrameId、GetStatistics、GetTargetStatistics。
- 两处有意比真 Windows 宽：效果工厂刚建就答编好了；提交完成以后才挂的回调当场叫。
- Direct2D 自己的高斯模糊（默认的均衡模式）只有标准差 2.5 和 3 画得出，别的让整个 EndDraw 答 80004001。
  合成器里拆成横竖两遍 DirectionalBlur 绕开了，直接用 Direct2D 的程序还会碰到，影响不小，该另开一条。
- D2D1CreateDevice 每回现编六个着色器，约 85 到 120 毫秒（机器忙时更久），编好放进库里就省掉了。wincomp 的 drawing、canvas
  头几个点时有时无也是它拖慢了头一帧，改之前就这样。
- 透明的底图只在无窗口时验过，真的 Mac 窗口上会变成不是整块不透明，影子和点按穿不穿透要开真窗口看。
