# 0086：PlayStation 手柄默认映射成 XInput 手柄，按环境可以改回原样

- 状态：已采纳（自主决定；B86 第一步，用户重点）
- 日期：2026-12-11
- 关联：ADR 0045（优先级）、顾问对 9ebb9f9 的建议（默认 SDL，加按环境的原样开关）

## 背景
用户要求手柄和键盘都能用，而且在系统层面做，不按游戏逐个调。用户接了一个 DualSense（USB）供测试。
支持手柄的 Windows 游戏大多只认 XInput（Xbox 手柄的接口）。

## 实测（2026-12-11，运行时 k4，测试环境，`tools/gamepad-probe --hid`）
Wine 的 winebus 对索尼手柄（DualShock 4、DualSense，厂商号 054c）默认走原样（`prefer_hidraw`）：

| 模式 | XInput 槽 0 | DirectInput | HID 报文 | XInput 标记（IG_） |
|---|---|---|---|---|
| 默认（原样） | 没有 | Wireless Controller 054c:0ce6 | 64 字节（DualSense 自己的格式） | 没有 |
| `WineBus\Devices\054c` 写 `Hidraw=0`（改走 SDL） | 有（subtype 1） | Wireless Controller 054c:0ce6 | 15 字节（Wine 通用格式） | 有 |

所以默认情况下，只认 XInput 的游戏看不到 PlayStation 手柄。Xbox 手柄本来就走 SDL，不受影响。

## 决定
1. 环境配置加 `gamepad_raw`（默认关）。关：写 `HKLM\System\CurrentControlSet\Services\WineBus\Devices\054c`
   `Hidraw=0`，手柄经 SDL 映射成 XInput 手柄；开：写 `Hidraw=1`，照原样交给游戏，游戏自己支持 DualSense
   （自适应扳机、PS 按键图标）时用。`keainie env set <环境> --gamepad xinput|raw`。
2. 和 Retina、DPI、外壳一样记「已经写进环境的值」（`gamepad_raw_applied`），启动程序前写一次。
   旧配置没有这个字段，按 Wine 的默认（原样）算，所以旧环境下次启动时也会改成 XInput。新环境建的时候一起写。
3. winebus 只在会话开始时读这个设置：写设置时环境本来空着，写完就结束这个会话（约 0.2 秒），接着启动的程序直接用新设置；
   环境里本来有程序在运行就不打断，下次环境重启时生效。`env set` 改手柄模式时和改外壳一样，要先关掉环境里的程序。
4. 运行时没有 libSDL2 时一律写原样：winebus 会扔掉和设置不符的设备，SDL 不在的话手柄会整个消失。现有运行时（k1～k5、wine-stable 11.0）都带 SDL。
5. 只管索尼的厂商号。方向盘、踏板等 Wine 也优先原样，它们本来就该原样，不碰。
   Wine 的手柄类设备里，默认走原样的只有索尼的 DualShock 4 和 DualSense，别的手柄（Xbox、Switch Pro、第三方）本来就走 SDL，所以按厂商号覆盖已经是「所有手柄都映射成 XInput」。已知副作用：这个覆盖对索尼的所有 HID 设备生效，索尼的非手柄设备（例如耳机上的按键）在 xinput 模式下会被 winebus 丢掉；真遇到再改成在 Wine 里加一个只管手柄的通用选项。
6. `keainie diagnose` 的环境一行带上手柄模式。

## 没做、留给后面
- 按键还没逐个验证（要用户按）；Steam Input 开关对比、joy.cpl 还没看。
- SDL 模式下厂商号仍是 054c：自己按厂商号解析 DualSense 报文的游戏会拿到 15 字节的通用报文，可能读错。
  遇到这样的游戏就让用户改 `--gamepad raw`；以后放进 B78 的启动设置窗口，不用敲命令。
- 键盘：Option→Alt、Command→Ctrl（winemac.drv 的 `LeftOptionIsAlt` 等，默认都关）放进 B78 的设置窗口。
- 第一次在 Mac 上读手柄如果弹「输入监控」授权框，要用户自己点（NEEDS_YOU）。这次 USB 测试没有弹。

## 补充（2026-12-11）：手柄模式和键盘映射放进启动设置窗口
- 按住 Option 打开启动器时的设置窗口（ADR 0077）加了「手柄」下拉框（XInput 推荐 / 原样）和「键盘」两个勾选框
  （左右 Option 当 Alt、左右 Command 当 Ctrl），改了的项照旧用 `keainie env set` 写进环境，不用再敲命令。
- 比较「选了什么」和「环境现在是什么」的逻辑拆到 apps/macos/SettingsChoice.swift，测试 apps/macos/tests/settings-changes.swift
  （没有实现时编译不过，实现后通过；旧版 env list 缺这些键时按默认值比，不会误传参数）。
- 窗口外观还没人工看过（用户当时在玩游戏，没弹窗口打扰）。
