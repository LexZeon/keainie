# ADR 0220：系统颜色

- 状态：已采用（一个定型轮）
- 日期：2026-12-14
- 靠的是：微软 Learn 文档「GetSysColor」「GetSysColorBrush」「GetObject」「LOGBRUSH」；真 Windows 2022、2025 的实测
  （`tools/nt-answers/window/`，`Window/color_N`）；题单照 Codex T-249 的题稿（`q_color249.h`），题和代码自己写；
  Wine 私有子号的对接照 ADR 0218（`base_host::wine`）。

## 背景
- 程序画窗口、按钮、菜单时问系统颜色（GetSysColor）。user32 把它走 Wine 私有的 `NtUserCallOneParam` 子号 6，
  底座以前答「还没做」（0xC0000002），程序拿到的就是这个数当颜色。记事本在 `NtUserCallOneParam` 上只差这一种用法（ADR 0218）。

## 决定
1. `tools/nt-answers/window.c` 加 `Window/color_N`：0～30 号，再加超范围的 −1、31、32、255、65536、INT_MAX、INT_MIN。
   每行打颜色（COLORREF 原样）、有没有画刷、画刷是不是纯色、和颜色一不一样；不打句柄。
2. 真 Windows 两版：0～30 号的画刷都是纯色、颜色和 GetSysColor 一样（25 号文档里没有，也有画刷，颜色 0）；
   超范围的颜色 0、没有画刷。两版只有 13 号（COLOR_HIGHLIGHT）、29 号（COLOR_MENUHILIGHT）不一样：
   2022 是 `D77800`、2025 是 `D47800`，就是两版默认的强调色（RGB 0078D7、0078D4）。
3. 底座照答（`base_nt::metrics::system_color`）：两版一样的照答，13、29 号照新的那版（2025）。
   和系统指标里两版不一样的答 0 不同：这里答 0 就是黑色的选中条，看着不对；两个都是真 Windows 的默认值，取新的。
   1 号（桌面）是 GitHub 上那台的黑色。超出 0～30 的答 0。
4. 只在借来的 win32u.dll 核过时答（ADR 0218）；`base_host::wine::ONE_PARAM_GET_SYS_COLOR` 是 6。

## 结果
- 新测试 `crates/host/tests/metrics.rs` 的 `colors_match_windows` 先编译不过；改完 38 个号和真 Windows 一样，
  两版不一样的只有 13、29（测试里也查这一条）。
- 底座上跑 window.exe 答得出 38 个颜色；记事本缺的调用里 `NtUserCallOneParam` 整个没了。
- 顺带看到：93 号系统指标这次两版又答了别的数（6444、1752，上次 3060、6580），是会变的数，底座答 0 对。答案文件换成这次的。

## 没做的
- 画刷（GetSysColorBrush，子号 7）、画笔（子号 8）：要 GDI 对象（句柄、GetObject 读得回 LOGBRUSH），下一个 GDI 的轮再做。
  现在子号 7 照旧答 0xC0000002，程序拿它当句柄（window.exe 在底座上看到 `object=` 也是这个数）；以前就这样，这一轮没变。
- 改颜色（SetSysColors）、高对比度、深色模式、用户自己挑的强调色：照默认主题答，以后要的话从 Mac 的外观读。
