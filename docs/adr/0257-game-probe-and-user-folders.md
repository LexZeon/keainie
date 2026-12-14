# 0257 小游戏题当新靶子；用户名和游戏放存档的用户文件夹

- 状态：已采纳
- 日期：2026-12-14
- 相关：[0214](0214-own-window-layer.md)（自己的窗口层，第一关照游戏排）、[0239](0239-triangle-drawn-on-the-base.md)（三角形）、[0215](0215-first-process-environment.md)（起始环境）

## 背景

文件系统那几组（ADR 0245～0256）把整卷做到 1987 / 2047，剩下的边角没有程序在等。顾问 2026-12-14 建议换靶子：
「一个人只有一台 Mac，也能和朋友玩同一个 Windows 游戏」（第一性 1），下一步该问的是游戏开头那几秒要的东西，底座卡在哪补哪。
我同意：三角形已经画出来（ADR 0239），比再磨文件系统更接近第一个真游戏。

## 决定

### 一、小游戏题（`tools/nt-answers/game.c`）

照三角形题的做法，一段一段试，每一步打一行 `Game/…`，只打和机器无关的结果；和机器有关的（有没有声卡、插没插手柄）打成
`Game/info_…`，两边都不比。真 Windows 用 WARP 答（GitHub 的 Windows Server 2022、2025 没有显卡），底座经 DXMT 画。

1. 计时：`QueryPerformanceFrequency`、`QueryPerformanceCounter` 单调，`timeBeginPeriod(1)` 以后 `Sleep(1)` 平均分三档。
2. 存档：`SHGetFolderPathW(CSIDL_APPDATA)` 和 `%APPDATA%` 一样；写临时文件再改名，再写一份 `ReplaceFileW` 换上、旧的留成 .bak，
   读回、列文件夹、删干净。
3. 游戏放存档的用户文件夹：`SHGetKnownFolderPath` 不带建的标志问文档、Saved Games、`AppData\LocalLow`（Unity 默认的存档位置）、
   Local、Roaming、桌面、图片，在不在、是不是 `%USERPROFILE%` 下面那一层（文档「KNOWNFOLDERID」）。
4. 手柄：XInput 先找 `xinput1_4`、`1_3`、`9_1_0`，四个位子没插答 1167，第 5 个位子答 160。
5. 窗口和输入：`AdjustWindowRectEx` 算出客户区 320×240 的窗口；`RegisterRawInputDevices` 鼠标、键盘；自己投给自己的
   `WM_KEYDOWN`（空格）、`WM_MOUSEMOVE`，窗口过程收得到，`TranslateMessage` 出 `WM_CHAR` 32。
6. D3D11：交换链后备缓冲和客户区一样大，改窗口到 400×300 收到 `WM_SIZE`，`ResizeBuffers(0, 0, 0)` 跟着变；`--fullscreen` 才试全屏（会切屏）。
7. 固定帧率：60 帧每秒走 30 帧，到点前 `Sleep(1)` 让出去，总时间分三档。
8. 声音：WASAPI 的设备枚举器建得出来；XAudio2 2.9 建得出来，有声卡时放 0.25 秒音量 0 的正弦波。

真 Windows 两版一样，各跑两遍也一样。`tools/nt-answers/game.sh` 在底座上跑一次、和 2022 的逐行比；`round.sh` 每轮跑，记分牌多一行「小游戏」。

### 二、第一次在底座上跑：卡在哪

| 段 | 底座答的 | 真 Windows | 原因 |
|---|---|---|---|
| 存档 | `appdata_path 80070002` | 0 | 运行时问用户名的 `KEAINIE_USERNAME` 没设，见下 |
| 窗口 | 客户区 304×201 | 320×240 | 待查（`AdjustWindowRectEx` 和底座算客户区对不上） |
| 原始输入 | 注册失败，错误码 6 | 成功，注册了 2 个 | `NtUserRegisterRawInputDevices` 等三个没做 |
| 投的按键、鼠标 | 窗口过程没收到 | 收到，`WM_CHAR` 32 | 待查（`DispatchMessage` 要的那一种 `NtUserMessageCall` 底座答 0） |
| 改窗口大小 | 没有 `WM_SIZE`，缓冲不变 | 收到、跟着变 | `NtUserSetWindowPos` 没做 |
| WASAPI | 80040154 | 0 | 设备枚举器的类没注册 |
| 声音 | XAudio2 建好以后进程退出码 5 | 跑完 | 待查 |

### 三、这一轮补存档那一段

**用户名**：运行时（我们自己的 Wine 补丁 `patches/wine/0005`）的 advapi32 `GetUserNameW` 读 `KEAINIE_USERNAME`，没有就答 CrossOver
写死的 `crossover`；shell32 照用户名拼用户文件夹，所以 `SHGetFolderPathW(CSIDL_APPDATA)` 答 `C:\users\crossover\AppData\Roaming`，
文件夹不在答 0x80070002，游戏存不了档。主线每个环境都设这个变量，底座替了启动器就由底座设：起始环境加
`KEAINIE_USERNAME=Keainie`（和 `USERNAME` 一样）。它不是 Windows 的变量；q_env.h 的题只按名字查那 34 个、次序只看那 34 个，多一个不影响。

**用户文件夹**：底座的 C: 盘上先建好文档、Saved Games、`AppData\LocalLow`、桌面、图片（真 Windows 上本来就在；不带建的标志问，
不在答 0x80070002）。

## 验证

- 先写测试：起始环境里 `KEAINIE_USERNAME` 和 `USERNAME` 一样、要先建好的文件夹里有那 7 个，没改以前各失败一次。
- 小游戏题在底座上：存档、用户文件夹两段和真 Windows 一字不差（以前第一行就 0x80070002，后面全跳过）。
  都用新建的底座文件夹量：改之前 **20 / 47**，改之后 **36 / 47**。剩下 11 行：窗口客户区、原始输入、投的按键和鼠标、交换链大小、
  改大小的 `WM_SIZE`、WASAPI、声音那段没跑完（`done`）。
- 整卷 1987 / 2047、按调用 60 / 69、窗口题 208 / 241、三角形 12 / 12、管道 20 / 20、真程序 46 / 47 都不变，棘轮过；两种架构的测试、clippy 都过。
- 顺带看到：这一轮第三次跑真 Windows 时，2025 的 32 位老考卷两遍不一样（硬链接出错时 IO_STATUS_BLOCK 一遍写一遍没写），记进困难地图。

## 后来

- 2026-12-14 [ADR 0258](0258-dispatch-and-translate.md)：投的按键、鼠标送到窗口过程了（派发参数、TranslateMessage），小游戏 36 → 39 / 47。
