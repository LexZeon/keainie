# ADR 0218：系统指标，和「对接 Wine」的子号表

- 状态：已采用（一个探路轮）
- 日期：2026-12-13
- 靠的是：真 Windows 的窗口题（`tools/nt-answers/window.c` 新加 `Window/metric_00`～`99`，Server 2022、2025 各一份，在 `window/` 里）；
  文档「GetSystemMetrics」「The Virtual Screen」「Multiple Display Monitors」；苹果公开文档 CoreGraphics「CGGetActiveDisplayList」「CGDisplayBounds」「CGMainDisplayID」。
  user32 怎么问底座（`NtUserCallOneParam` 和它的子号）照 Wine 的 `include/ntuser.h`（CrossOver 26.3.0 源码包，LGPL，线索）。
  「对接 Wine」的三条规矩是顾问的提醒（ADR 0214「后来」记着）。

## 背景
- window.c 在底座上问屏幕多大，答的是 C0000002（「还没做」）当成的数；记事本也卡在这个调用上。
  user32 的 GetSystemMetrics 在 Wine 里走 `NtUserCallOneParam(第几号, 9)`：一个调用按第二个参数（子号）分十几种用法，
  子号是 Wine 自己定的（头文件写着 not compatible with Windows），Wine 换一版就可能变。
- 系统指标有两种：边框、标题栏、滚动条、图标的尺寸，和机器无关；屏幕多大、几台显示器，看 Mac。

## 决定
1. **对接 Wine 的东西集中在一张表**（`crates/host/src/wine.rs`）：`NtUserCallOneParam` 的 16 个子号 → 名字，注明来自 CrossOver 26.3.0；
   calls.rs 按子号分派只用这里的名字。以后 `NtUserCallTwoParam` 这些也放这里。
2. **启动时核借来的 win32u.dll**：把它的系统调用表（编号、名字，按编号排）算一个指纹，和表里记的比；
   对不上在终端里说清楚，Wine 私有的子号一律答「还没做」，不照旧的号悄悄答错。指纹只看编号和名字，不看文件字节：
   自己编的、补丁版 k7 的 win32u.dll 字节不一样，指纹一样（`0x092126b178b3e539`）。
3. **题从程序看得见的那一层问**：window.c 直接问 GetSystemMetrics 0～99 号，不问子号。
4. **和机器无关的照真 Windows**（`base_nt::metrics`）：100% 缩放（DPI 96，和底座答的系统 DPI 一样）、默认主题下，2022、2025 答得一样的放进一张表。
   93 号文档里没有、两版答的不一样（3060、6580），答 0；文档没列的、超出 0～99 的答 0（文档：失败答 0）。
5. **和屏幕有关的**照 GitHub 上那台 1024×768（任务栏 2022 高 40、2025 高 48）对出来的关系算：
   0、1 号主显示器多大；16、17 号工作区宽、工作区高减标题栏（23）；61、62 号工作区各加两个边框（16）；
   59、60 号虚拟屏幕加 20（文档说这两个「指整个桌面」）；76～79 号虚拟屏幕；80 号几台显示器。两版的 17、62 号不一样正好是任务栏差的 8。
6. **屏幕从 Mac 来**（`crates/host/src/display.rs`）：CoreGraphics 的全局坐标原点在主显示器左上、往下是正，和 Windows 的虚拟屏幕一样。
   单位用「点」，和 DPI 96 配套（Retina 屏 2560×1440 像素、按 1280×720 点显示的答 1280×720）。
   第一次要时才 dlopen CoreGraphics，不开窗口的程序不多花这份时间；问不到就当一台 1024×768。
   进程里第一次问过就一直用这个（`Calls::set_screen` 测试先定好）。

## 结果
- 新测试 `crates/host/tests/metrics.rs` 5 道先编译不过（没有 `set_screen`），改完全过：
  照 GitHub 那台的屏幕，0～99 号和真 Windows 2022、2025 一个不差（93 号除外）；屏幕换成两台、虚拟屏幕带负坐标的，跟着变。
- window.exe 在底座上：屏幕答这台 Mac 的（以前是 C0000002 当的数）。记事本的 `NtUserCallOneParam` 从「整个没做」变成只差 GetSysColor（子号 6）。
- window.c 顺手修了 `Window/pump`：注册的窗口消息（0xC000 以上，号是动态分的）打成 `reg`，真 Windows 两遍一样了（以前 c0fb、c0fc）。

## 没做的
- 工作区先当整个主显示器（底座没有任务栏）：Mac 的菜单栏、程序坞还没去掉（要用 AppKit 的 visibleFrame，以后和窗口一起做）。
- 显示器插拔、换分辨率后跟着变：要和 WM_DISPLAYCHANGE 一起做。按显示器的 DPI（GetSystemMetricsForDpi，`NtUserCallTwoParam`）没做。
- 看机器的几个先照真 Windows 英文版答：42 号 SM_DBCSENABLED（以后跟着系统代码页）、43 号鼠标几个键、63 号有没有网络。
- 100 号以上（SM_REMOTESESSION 0x1000 这些）没问过，答 0。
- 32 位的 win32u.dll 没核（底座还不跑 32 位的窗口程序）。

## 后来
- 2026-12-13（顾问审 a0f0648）：**核对还要比 Wine 的版本串**。子号是 `ntuser.h` 里的枚举，Wine 在中间加一项后面的号全挪，
  win32u.dll 系统调用的编号和名字可以一个不变，只看调用表的指纹抓不到。现在两样都要对上（`wine::matches`）：调用表指纹，
  加同一个运行时里 unix 侧 `ntdll.so` 的 `wine-<版本>`（就是 `wine_get_version` 答的那个；PE 这边的 ntdll.dll 是运行时才从 unix 侧取，
  win32u.dll、user32.dll 也没有版本资源，只能从 ntdll.so 读）。找不到、有两个不一样的都算对不上。
  - 新测试 2 道（版本串怎么找、两样都要对上）先编译不过，改完过。实测：自己编的、补丁版 k7 都是 `wine-11.0`、对上；
    把 x86_64-windows 单独拷出来（没有 ntdll.so）的，终端说「版本串（找不到）」，这些子号不答。
  - 普通的 Wine 11.0（`wine-stable-11.0_1`）调用表、版本串和 CrossOver 26.3.0 都一样，这一招分不出两者；
    两边的 `NtUserCallOneParam` 枚举没逐项对过（手上只有 CrossOver 的源码包）。Keainie 的运行时照固定的源码包编，
    换源码包时先拿新的 `include/ntuser.h` 对一遍子号表（写在 `wine.rs` 开头）。
