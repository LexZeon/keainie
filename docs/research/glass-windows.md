# 透明窗口：显卡画的画面怎么和底下混（2027-01-01）

**GTK 4、GLFW、SDL 的透明窗口（圆角、阴影、透明终端），OpenGL、老式 Direct3D 11、Direct3D 9 画的，现在都照真 Windows 透出底下。** 以前窗口外圈是黑的。
考题 [glasspaint.c](../../tools/nt-answers/twenty/glasspaint.c)（十段满分）、[glassframe.c](../../tools/nt-answers/twenty/glassframe.c)（58 行差 1 行）、窗口形状和尺寸 [whole.c](../../tools/nt-answers/twenty/whole.c)（九段满分）。

## 规矩
- `DwmEnableBlurBehindWindow` 开了以后，画面按像素透明度（预乘）混出**底下的窗口**，有没有边框都一样。
- 只用 `DwmExtendFrameIntoClientArea(-1)` 开整扇玻璃、又有边框的，混的是系统画的白底。只有几条边是玻璃的，显卡画面不透明。
- OpenGL、老式画布（DISCARD、SEQUENTIAL）、Direct3D 9 照像素透明度混；翻页型的画布（FLIP_*）永远不透明。
- 给了区域却说 `fEnable = FALSE`，答 `E_INVALIDARG`，什么都不变（补丁 1032）。
- 「先模糊再整扇」2022 和 2025 答得不同，照 2025。

## 做法
图层上用 CALayer 公开的键值编码记两样：窗口是不是玻璃（底座记），像素带不带透明度（OpenGL 由底座记，老式画布由 DXMT 记，DXMT 补丁 0031）。两样都有才把图层设成不是不透明的。
没有底座记的（默认运行时）照旧不透明。代码在 `host/src/cocoa/behind.rs`。

## 有意和题库的机器不同
- 题库的机器没有显卡，软件 OpenGL 从不写透明度，照搬就等于永远黑边。拿同一台机器的 Direct3D 两种画法定规矩，OpenGL 照有显卡的走。
- Direct3D 9 的 X8R8G8B8 后台画布真机也透，我们不透（B311）。真的毛玻璃模糊没做。
