# 0331 底座用主屏倍数，窗口和画面留在 Windows 的坐标里

- 日期：2026-12-27
- 状态：试做。固定主屏的部分由 [ADR 0339](0339-per-monitor-dpi.md) 取代。

## 依据

微软「High DPI Desktop Application Development on Windows」「Setting the default DPI awareness for a process」
规定了未声明、系统感知和每显示器感知的区别。「GetDpiForWindow」按创建窗口时的感知回答。
「Mixed-Mode DPI Scaling and DPI-aware APIs」「SetThreadDpiAwarenessContext」说明窗口过程用自己的上下文。
「DPI_AWARENESS_CONTEXT」「DPI_HOSTING_BEHAVIOR」区分感知和能否托管其他感知的子窗口。
真 Windows 2025 的 [HiDpi/4_view0～6_view0](../../tools/nt-answers/hidpi/windows-2025.tsv)
还说明未专门切过线程时，早开的窗口和它的窗口过程会跟着进程第一次成功的声明变。
苹果「NSScreen.screens」把有菜单栏的主屏放在第一项，「backingScaleFactor」给每点几个像素。
[ADR 0033](0033-retina-dpi.md) 的实测里，主屏两倍、DPI 192 时同样大小的文字能用四倍的像素画。
[ADR 0277](0277-paint-into-the-mac-window.md) 的窗口画面已经能一对一地交给 CGImage。

## 决定

- 进程第一次问系统 DPI 时照主屏定倍数，默认就开（2026-12-27 起：真窗口里 Steam、VS Code 核对过），
  问的是 CoreGraphics 的显示模式，不为一个数装 AppKit。无窗口时是一倍。测试用 `KEAINIE_BASE_SCALE` 指定 `1` 或 `2`。
  副屏沿用主屏，一倍副屏由系统缩小。
- 借来的 user32 已经读清单并处理三种入口，底座只接一次声明。系统 DPI 是 96 乘主屏倍数。
  不感知的程序继续用原来的 96 和一倍画面。屏幕缓存保留点数，声明前查过也不会用错。
- 每扇窗口在建窗时取线程的感知。未切过线程、进程也未声明的窗口另记「跟进程默认」。
  晚声明时一并改窗口表和共享牌，保留屏幕上的位置和大小。倍数变了就换算还原矩形和形状，
  丢掉旧画面、要整扇重画。其他窗口切线程后也继续用原来的感知。
- 子窗口默认跟父窗口。只有父窗口建在允许混合托管的线程上，子窗口才可用另一种感知。
  两者倍数不同时各留自己的画面，合成时再把变动的部分贴到父画面。
  同进程 SetParent 不能把不同感知的窗口换到默认托管的父窗口。
- 窗口矩形、更新区、窗口区域、DC 的原点和裁剪、窗口消息、图像都用这扇窗口自己的像素。
  进入 AppKit 时按这扇窗口的倍数换成点。鼠标先存后备像素，按接收窗口换消息坐标，
  查询按调用线程换。副屏偏移用点。交换链用像素，程序明确给的尺寸不再乘。
- 窗口过程调用和共享窗口牌都带上窗口创建时的上下文。共享表复用空位，宽度不变。
  查看窗口时区分创建者和调用者，传递显式 DPI 的接口直接用指定值。
- 固定主屏的模型里窗口的有效 DPI 不随移动改变。按「WM_DPICHANGED」，单单切线程上下文或拖过屏幕不发这个消息。

边界、验证过的范围和待真机回答的问题见[高清屏记录](../research/hidpi.md)。

## 取舍

「DPI virtualization」要求同一扇窗口给两种读者不同答案。共享表留创建者的矩形和倍数，
只换读出的副本。同进程也遵守这条。旧方案进程只有一个倍数，800×500 的窗口在
WM_WINDOWPOSCHANGED、GetClipBox 和 BeginPaint 里只剩 400×250。奇数宽度进表就丢了半点，
出口补乘也拿不回来。现在同倍数直接读写，不同倍数只在跨窗口、跨调用者、合成和显示时换。
没有窗口的内存 DC 和进程级指标仍用进程默认值。

按「SetParent」，跨进程父子关系还牵涉 DPI 感知重置、输入队列和不同进程托管的视图。
目前只让远程调用方在被调进程内换父窗口。没有实现跨进程嵌入。
