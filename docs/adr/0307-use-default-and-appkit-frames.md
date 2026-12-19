# 0307 7zFM 在底座上崩：CW_USEDEFAULT 照真 Windows 换，交给 AppKit 的窗口框收进它认的范围

- 状态：已采纳
- 日期：2026-12-18
- 相关：[0305](0305-first-target-measurements.md)（目标清单第一次量）、[0306](0306-listing-and-lookup-by-name.md)、[0295](0295-swapchain-rotation-and-side-screen.md)（放副屏）

## 背景

ADR 0305 量出 7-Zip 的图形界面 7zFM 在底座上一开就崩：`fatal runtime error: Rust cannot catch foreign exceptions`。
Rust 只说有个外来的异常穿过了它，不说是什么。崩溃可以插队，这一轮先查它。

## 怎么查到的

- lldb 走不通：Rosetta 下放不过平常的内存访问异常（Windows 代码碰保护页这些，底座自己接），每次都停在第一个。
- 改用 Objective-C 运行时公开的 `objc_setExceptionPreprocessor`（`objc/objc-exception.h`）：设了 `KEAINIE_BASE_OBJC_EXCEPTIONS`
  时，异常抛出以前打出名字、原因和调用栈（`cocoa::trace_exceptions`，留着查以后的崩溃）。一跑就看到：
  `NSInternalInconsistencyException`：窗口框要整个在 `(INT_MIN, INT_MIN, INT_MAX - INT_MIN, INT_MAX - INT_MIN)` 里，
  给的是 `{{-2147482360, 2147484689}, {120, 33}}`，从 `cocoa::Window::create` 来。
- 那是 `CW_USEDEFAULT`（0x80000000）：7zFM 建一个弹出窗口时位置给了它，底座原样当坐标交给 Mac。底座里完全没处理 `CW_USEDEFAULT`。

## 问真 Windows（`tools/nt-answers/w_default.h`，13 道）

文档「CreateWindowExW」只说弹出窗口、子窗口给了当 0，重叠窗口「系统挑」，没说挑多少。出题问了三遍（分支 `answers-default`）：

- 第一遍记坐标：两台的大小跟工作区有关（2022 工作区 1024×728 是 768×525，2025 1024×720 是 768×519），位置一个比一个往右下错 26，
  但**起点两遍不一样**（跟这台机器上之前建过的窗口有关）。第二版改成只记不随机器、不随遍数变的：大小换算到工作区
  （`size4` = 宽×4 − 工作区宽×3、高×4 − 工作区高×3）、在不在对角线上、离工作区左边是不是 26 的倍数。第二版里有一道自己给大小的也换算了，
  会跟着机器变，第三版改回照原样记。
- 第三遍两台 13 道一字不差：
  - 弹出窗口、子窗口：位置给了就 (0, 0)，宽给了就宽高都是 0，和文档一样。
  - 重叠窗口：大小是工作区宽的 3/4、高的 3/4 少 21（`size4=0,-84`）；位置在第 k 格（离工作区左上角 k 个 26），下一个往后一格；
    y、高跟着不管。位置自己给、宽给 `CW_USEDEFAULT` 的：左上角照给的，右下角是下一格加上系统挑的大小，这一格不占。
    高给 `CW_USEDEFAULT`、宽自己给的照原样（之后按最小拖动大小收成 39）。
- 第一遍最远看到第 6 格（156），2025 那台再往后回到第 1 格（26）；什么时候回去没问清，先按 6 格一圈做。

## 决定

- `base_nt::window::default_place`：照上面换，答这一格用掉没有；`create_window` 在算窗口位置以前换掉 CREATESTRUCT 里的
  `CW_USEDEFAULT`。第几格记在这个进程里（真 Windows 跨进程也接着排，没做）。
- `cocoa::bounded`：交给 AppKit 的窗口框收进 ±2^24 点（加上标题栏也远在 int 范围里），NaN 当 0、大小至少 1。Windows 那边记的位置不动，
  只是 Mac 的窗口不会摆到那么远。不管程序给多离谱的坐标，AppKit 都不会再因为这个抛异常。
- 测试先写：`use_default_places_like_real_windows`（数据是第一遍 2022 那台的真答案）、`frames_stay_where_appkit_accepts_them`；
  都先编不过，实现后过；故意把 `bounded` 改成原样返回，测试抓到。

## 结果

- 窗口题 935 / 1056 → 948 / 1069（新出的 13 道全对，底座以前答 `left=-2147483648` 这些）。
- 7zFM 在底座上不崩了：主窗口「7-Zip」出来（放副屏时 618×1100），画出地址栏的下拉框和「Computer、Documents、Network」带图标的列表。
  子窗口还挤在左上角：`NtUserMoveWindow`、`NtUserBeginDeferWindowPos`、`NtUserDeferWindowPosAndBand`、`NtUserEndDeferWindowPosEx`、
  菜单（`NtUserCreateMenu` 这些）、滚动条还没做。目标清单上底座的 7-Zip 1 → 2 档（主窗口出来、不崩）。

## 下一步

7zFM 剩下的：挪窗口、一批排窗口、菜单、滚动条，先出题再做，做到能在底座上用 7zFM 解一个压缩包（第 3 档）。
