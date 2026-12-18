# 0296 显示设备、显示配置、D3DKMT 开显卡照真 Windows 答（真游戏乙）

- 状态：已采纳
- 日期：2026-12-18
- 相关：[0291](0291-first-real-game-displays-and-masked-dibs.md)（显示器、只当有一台）、[0294](0294-file-information-by-handle.md)（乙）、
  [0295](0295-swapchain-rotation-and-side-screen.md)（乙走 D3D11）

## 背景

真游戏乙（DOOM Retro 加 Freedoom 第二部，SDL2，D3D11 经 DXMT）在底座上依次调 `GetDisplayConfigBufferSizes`、`QueryDisplayConfig`、
`EnumDisplayDevicesW`（SDL 给显示器起名字），之后 DXMT 的 dxgi 建适配器时调 `D3DKMTOpenAdapterFromLuid`。底座都还没做：
前两个不在答状态码的名单里，没做时答 0（ERROR_SUCCESS），是假成功；DXMT 打 `Failed to open D3DKMT adapter`。

## 依据

- 公开文档（MS Learn）：`EnumDisplayDevicesW`、`DISPLAY_DEVICEW`、`GetDisplayConfigBufferSizes`、`QueryDisplayConfig`、
  `DISPLAYCONFIG_PATH_INFO`、`DISPLAYCONFIG_MODE_INFO`、`DisplayConfigGetDeviceInfo`、`DISPLAYCONFIG_SOURCE_DEVICE_NAME`、
  `DISPLAYCONFIG_TARGET_DEVICE_NAME`、`DISPLAYCONFIG_ADAPTER_NAME`、`D3DKMTOpenAdapterFromLuid`、`D3DKMTOpenAdapterFromGdiDisplayName`、
  `D3DKMTCloseAdapter` 和它们的结构；`GUID_DEVINTERFACE_MONITOR`、显示器的设备类 GUID（System-Defined Device Setup Classes）。
- 真 Windows 实测：窗口题新加 `tools/nt-answers/w_display.h`（前缀 `Window/dd_`），GitHub 的 Server 2022、2025 各两遍一样，57 道。
  推了五版：第一到三版 `cb` 给 0x10000 的那道真 Windows 自己崩（栈上、堆上都崩，照 cb 从它自己 840 字节的结构往外拷），
  答案经管道整块缓冲，崩了丢掉几十行，第三版改成每行冲一次才看出崩在哪；第四版把危险的放最后、cb 改成 1024；
  第五版去掉真 Windows 自己崩的（个数指针给空的 `QueryDisplayConfig`）和跟机器走的（Hyper-V 的目标模式信号信息全是 0xFFFFFFFE、
  刷新率 64 Hz），这些只打到 stderr 给人看。

看出来的规矩：

- `EnumDisplayDevicesW(NULL, i)`：一个显示器一个源，`\\.\DISPLAYn` 从 1 数，状态 ATTACHED_TO_DESKTOP，第 0 个加 PRIMARY；越界答 0、
  不动错误码，各字段清 0。`cb` 盖得到哪个字段的开头就写哪个字段（cb 0、4 什么都不写照样答成功），cb 比 840 大的，后面也被写过。
  要接口名（标志 1）时显卡这一层的 DeviceID 答空，别的不变；不认得的标志不管。
- `EnumDisplayDevicesW("\\.\DISPLAYn", 0)`：显示器 `\\.\DISPLAYn\Monitor0`，状态 ACTIVE | ATTACHED，DeviceID `MONITOR\...`，
  要接口名时是 `\\?\DISPLAY#...#{e6f07b5f-...}`；键在 `...\Control\Class\{4d36e96e-...}\` 下。名字大小写不管；空串、不带 `\\.\`、
  号不对、显示器的名字都答没有。
- `GetDisplayConfigBufferSizes`：一条路径两个模式，要虚拟模式（0x10）的每条三个；标志的低三位必须正好一种，不然 87，路径数写 0、
  模式数不动；不认得的高位不管；两个指针有一个空的 87。
- `QueryDisplayConfig`：只要接着的、全部的给了拓扑答 87；路径数 0 或路径的地方空 87；路径数、模式数不够或模式的地方空 122；
  成了把两个数改成真写了几个（给多了也改回 1、2）。路径和模式互相指着：目标模式（种类 2）在前、源模式（种类 1）在后，
  源模式宽高就是屏幕、32 位、位置 0,0；路径不转、不缩放、逐行、可用、状态 1。要虚拟模式时也只写回 2 个。
- `DisplayConfigGetDeviceInfo`：种类 0、不认得的、大小不对的答 87；适配器号、源号不对答 31（STATUS_UNSUCCESSFUL 转来）；
  源名字是 `\\.\DISPLAYn`；目标名字的接口种类和路径里一样，monitorDevicePath 和 EnumDisplayDevices 要接口名时一样；
  适配器名字是显卡的设备接口 `\\?\...#{5b45201d-...}`。
- D3DKMT：三个 gdi32 都导出；按适配器号开，开两次句柄不一样，关了再关答 C000000D，关 0 也是；号不对 C000000D、不写句柄；
  按 `\\.\DISPLAYn` 开答同一个适配器号和源号，名字不对 C0000001。

## 决定

- `base_nt::display`（纯算法）：`enum_device`、`fill`（cb 的规矩，比结构大的后面写 0，最多写到 4 KB）、`buffer_sizes`、`query_check`、
  `query`、`device_info`、`Adapters`（D3DKMT 的句柄，从 0x40000000 起每次加 0x40，不重用）。
- 宿主 `calls/display_config.rs`：`NtUserEnumDisplayDevices`、`NtUserGetDisplayConfigBufferSizes`、`NtUserQueryDisplayConfig`、
  `NtUserDisplayConfigGetDeviceInfo`、`NtGdiDdDDIOpenAdapterFromLuid`、`NtGdiDdDDICloseAdapter`，和 `NtUserCallOneParam` 第 13 号
  （借来的 gdi32 把 `D3DKMTOpenAdapterFromGdiDisplayName` 交给它）。
- 显卡（`crate::gpu`）：问 Metal 的默认设备要名字和 `registryID`，适配器号照 DXMT 的算法（`registryID` 换字节序，低 32 位是 LowPart），
  这样 DXMT 拿 Metal 设备算出来的号和底座答的一样，`D3DKMTOpenAdapterFromLuid` 开得了。问不到用固定的名字和号。
- 跟 Windows 机器走的值（PnP 号、注册表 GUID、EDID 号、目标号）用我们定的、样子照 Windows：显卡 `PCI\VEN_106B&...`（Apple 的 PCI 厂商号）、
  显示器 `KEA0000`、目标号 0x10100 起。刷新率照 Mac 的，问不到当 60。

## 结果

- 底座上 57 道第一遍全对。窗口 878 / 999 → **935 / 1056**（新对 57、新错 0）；整卷 2259 / 2316、按调用 70 / 82、三角形 12 / 12、转向 195 / 195、
  小游戏 47 / 47、Mac 输入 81 / 81、管道 20 / 20、真程序 46 / 47、经运行时 ntdll 的测试 7 / 7 不变；和上一轮逐题比新对 0、新错 0，棘轮过。
- 故意弄坏五处（cb 等于字段开头也写、不查拓扑、不查模式数、关了不收回、虚拟模式不多算），`base_nt::display` 的测试都抓到。
- 乙（走 D3D11，副屏）：DXMT 的 `Failed to open D3DKMT adapter` 没了，底座还没做的 21 样 → 18 样，标题画面照旧。
  `tests/missing_window_calls.rs` 拿做了的四个当「还没做答 NOT_IMPLEMENTED」的例子，整轮检查的测试露出来，换成 `NtGdiDdDDIDestroyDevice`。
- 存标准答案时 `take-section.py --add` 顺手插了 10 道以前就有、两版时同时不同的 msgbox 大小题；加了 `--only=<前缀>`，只插这一轮的新题。

## 没做的

- `D3DKMTCreateDevice`（乙接着调，DXMT 打 `Failed to create D3DKMT device`，不挡画面）。
- `QueryDisplayConfig` 的拓扑只答 INTERNAL（一台）或 EXTEND（几台）；`DisplayConfigSetDeviceInfo`、`SetDisplayConfig` 没做。
- 目标名字里没有 EDID（flags 0）。
