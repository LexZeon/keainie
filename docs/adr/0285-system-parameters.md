# 0285 系统参数：SystemParametersInfo 照真 Windows，新老程序的窗口框

- 状态：已采纳
- 日期：2026-12-15
- 相关：[0284](0284-text.md)（文字，消息字体）、[0218](0218-system-metrics.md)（系统指标）、[0259](0259-window-rect-and-set-window-pos.md)（AdjustWindowRectEx）

## 背景

0284 有了字，下一步是出错框（MessageBoxW）、对话框有字。它们先问 `SystemParametersInfoW(SPI_GETNONCLIENTMETRICS)` 拿消息字体、标题栏多高，
问不到就没有字体可用；别的程序也常问滚轮一次几行、工作区、悬停多久、界面效果开没开。以前底座对 `NtUserSystemParametersInfo` 答「还没做」，
user32 拿到失败，各家程序的回退不一样。

## 先出题

`tools/nt-answers/w_spi.h`（`window.c` 里 `probe_text_more()` 以后调 `probe_spi()`）。推去真 Windows 2022、2025 五次：

- 第一版 10 行：NONCLIENTMETRICSW 504 个字节的每一项和五个字体；cbSize 和 uiParam 的五种组合、结构指针是 NULL；
  `SystemParametersInfoForDpi` 在 96、120、144、192 下；ICONTITLELOGFONT、ICONMETRICS；24 个整数参数；0x1000～0x104C 的界面效果开关；
  0x2000～0x2020 的 DWORD；鼠标三个数、ANIMATIONINFO、MINIMIZEDMETRICS、默认输入语言；高对比、粘滞键、切换键、筛选键（和 cbSize 小了的）；
  工作区和 `GetMonitorInfo` 的 rcWork 一样不一样、不认识的编号、放的地方是 NULL。
- 看出一件怪事：直接问时边框 5、加宽边框 0，`ForDpi` 96 时却是 1 和 4。猜是跟着 exe 头里的子系统版本（题 x64 是 5.2、x86 是 4.0）。
  第二版把自己拷一份、改 exe 头里的子系统版本、带 `--spi-child` 开出来比；第三版加上 14 种样式的 AdjustWindowRectEx 和和框有关的系统度量；
  第四、五版把自己、6.0 拆成两行，和屏幕有关的几项改成打差（最大能拖多大减虚拟屏幕、最大化和全屏客户区减工作区），换了机器也一样。

两版只有一处不一样：前台锁的超时（0x2000）2022 答 200000，2025 答 2147483647，照文档的默认和 2022 的答，这一行不进答案表。

## 真 Windows 答的

- **NONCLIENTMETRICSW**：滚动条 17×17，标题栏按钮 36×22，小标题栏 22×22，菜单 19×19，五个字体都是 Segoe UI 高 -12、粗 400、
  字符集 1（DEFAULT_CHARSET）、质量 5（ClearType）。cbSize 认 504 和老的 500（没有 iPaddedBorderWidth，只写 500 个字节）；
  0、508、100 和 NULL 都答失败、**不设错误码**。
- **新老程序**：exe 头里的子系统版本小于 6 的（老程序）边框 5、加宽边框 0；6.0 的 1 和 4。`ForDpi` 不管新老都是 1 和 4。
  系统度量也跟着变：老程序 SM_CXFRAME 8、SM_CXPADDEDBORDER 0，新程序 4 和 4；别的（SM_CXBORDER、SM_CXFIXEDFRAME、最小、最大……）一样。
- **窗口框**（AdjustWindowRectEx，客户区 0,0,100,100）：能拖大小的边框是 SM_CXFRAME 加 SM_CXPADDEDBORDER（新老都是 8），
  **没有 WS_BORDER 的少 1**（WS_POPUP | WS_THICKFRAME 是 7，以前底座答 8）；**新程序里带标题栏的窗口不能拖大小也是 8**
  （WS_POPUP | WS_CAPTION、加 WS_EX_DLGMODALFRAME、加 WS_EX_TOOLWINDOW 都是，老程序是对话框的 3）；不带标题栏的新老一样。
- **ForDpi**：尺寸照 DPI 乘除、四舍五入：120 是边框 1、滚动条 21、标题栏 28、按钮 46（照 36 : 22 跟着标题栏的高，不是 36 × 1.25 = 45）、菜单 24、
  加宽 5、字高 -15；144 是 2、26、33、54、29、6、-18；192 是 2、34、44、72、38、8、-24。只认 NONCLIENTMETRICS、ICONMETRICS、ICONTITLELOGFONT。
- **图标**：ICONMETRICS 108 个字节，间距 75×75、标题折行，字体同上。ICONTITLELOGFONT 不看 uiParam。
- **整数**：嘀声开、边框倍数 1、键盘速度 31、屏保超时 0 和关、键盘延迟 1、图标标题折行、菜单往左弹 0、拖动时显示内容 0（服务器版）、
  滚轮 3 行、横向滚 3 个字、悬停 4×4 点 400 毫秒、菜单延迟 400、鼠标速度 10、显示输入法界面 1，等等（见 `base_nt::params::INTS`）。
- **界面效果**：0x1000～0x104C 偶数号都答成功，开着的只有 8 个（渐变标题栏、热跟踪、菜单渐隐、提示渐隐、鼠标隐身、扁平菜单、界面效果、ClearType），
  文档没列的也答 0。
- **结构**：鼠标 6、10、1；ANIMATIONINFO 不动画；MINIMIZEDMETRICS 宽 154、排在左下往右、间距 0；默认输入语言 0x04090409；
  高对比 0x7E、**方案名指着一个空字符串**（不是 NULL）；粘滞键 0x1FE，切换键 0x3E，筛选键 0x7E、1000、1000、500、0；cbSize 小了答失败。
- **错误**：不认识的编号答失败、ERROR_INVALID_PARAMETER（0x57）；放的地方是 NULL 答 ERROR_NOACCESS（0x3E6）；成功的不动错误码。
- 改成 10.0（子系统版本、系统版本都改）的拷贝真 Windows 不让开（STATUS_INVALID_IMAGE_FORMAT，c000007b），规矩没看清，见「没做的」。

## 决定

- 纯算法 `base_nt::params`：照上面的答 GET 的那些；SET 的还没做（答「参数不对」）。带 cbSize 的先读程序给的大小（`needs_size`）。
- 新老程序是整个进程的一个开关（`base_nt::metrics::set_subsystem_version`）：启动时照主程序 exe 头里的子系统主版本定一次（一个进程一个主程序），
  系统度量（`metric_for`）、窗口框（`window::frame_for`）、NONCLIENTMETRICS 都看它；没定过的当老程序（以前的题都是老程序，分数不受影响）。
  用 MSVC 新版编的程序子系统版本都是 6.0 往上，所以这一条管的是大多数真程序。
- 宿主 `calls/params.rs` 接 `NtUserSystemParametersInfo`、`NtUserSystemParametersInfoForDpi`：读 cbSize、写回结构、设错误码；
  高对比的方案名第一次要时在程序内存里放一个空字符串。
- 窗口框（`window::frame_for`）：能拖大小的 = SM_CXFRAME + SM_CXPADDEDBORDER，没有 WS_BORDER 的减 SM_CXBORDER；新程序带标题栏的也这么宽。

## 排除的

- 照 Wine 的 sysparams 填数：只当接口线索（看 user32 把 SystemParametersInfoW 交给 win32u 的哪个调用、参数顺序），数全照真 Windows 的答案。
- 新老程序的开关按窗口存：一个进程只有一个主程序，真 Windows 的 SM_CXFRAME 也是整个进程一个数，按进程存就够；以后 dll 自己建窗口也照主程序。

## 结果

- 先写的测试：`base_nt::params` 3 个（NONCLIENTMETRICS 和 cbSize、ForDpi 四种 DPI、整数开关结构和错误码，都拿真 Windows 的答案当期望），
  `base_nt::window` 的新老程序窗口框（14 种样式两套答案）、宿主测试 `parameters_follow_windows`（两个调用、cbSize 不对、NULL、不认识的编号、144 DPI）。
- 窗口 438 / 498 → 450 / 510：新加的 12 道全对（`spi_ncm`、`spi_ncm_sizes`、`spi_ncm_dpi`、`spi_icon`、`spi_ints`、`spi_effects`、`spi_structs`、
  `spi_access`、`spi_misc`、`spi_scheme`、`spi_subsystem`、`spi_subsystem6`），没有新错；改成新程序的拷贝在底座上也开得出来、答的和真 Windows 一样。
- 整卷 2046 / 2107、按调用 62 / 72、三角形 12 / 12、小游戏 47 / 47、Mac 输入 62 / 62、管道 20 / 20、真程序 46 / 47、经运行时 ntdll 的测试 7 / 7 不变，棘轮过。
- 窗口题里还没做的调用 9 → 8 种（`NtUserSystemParametersInfo` 做了）。

## 没做的

- SET 的那些（SPI_SETNONCLIENTMETRICS、改滚轮行数……）：要存起来、发 WM_SETTINGCHANGE，等设置窗口要用时做。
- 子系统版本 10.0 的程序真 Windows 不让开（c000007b），哪些版本组合能开还没试；底座现在照开。
- 不同 DPI 下 `SystemParametersInfoW`（不带 ForDpi）跟着进程的 DPI 感知走，底座只有 96。
- 前台锁的超时两版不一样，照 2022 的答。
