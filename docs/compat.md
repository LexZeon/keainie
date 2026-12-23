# 兼容性表

Keainie 上实测过的程序，每一行是一次实测：在哪台 Mac、哪个系统、哪个运行时、哪个图形后端、哪天，走到了哪一步。
首页的摘要从这张表来。想查某个程序，在这页里搜它的名字。

## 走到哪一步

从前往后，走到后面的一步就包含前面的：

| 步骤 | 意思 |
|---|---|
| 装得上 | 安装器跑完，文件都在 |
| 启动器 | 程序或游戏的启动器、客户端窗口正常显示 |
| 首帧 | 游戏画面出来了 |
| 主菜单 | 进到游戏的主菜单 |
| 登录 | 账号登录成功（登录总是由用户本人做） |
| 能持续用 | 正常玩一局或者长时间用下来没出问题 |
| 只是探针 | 自己写的测试程序或开源引擎示例，只说明某条路通了，不等于游戏能玩 |

## 怎么记

- 只写亲眼看到或日志能证明的，后面的步骤没测就不写；没过的地方照实写。
- 运行时写当时实际用的版本（k1、k3……）。默认运行时升级以后，旧的行不改成新版本：重测了就加一行新的。
- 联网对战、带反作弊的游戏，只按正常流程测，不绕过反作弊（[docs/LEGAL.md](LEGAL.md)）。
- 你也可以补一行：在 [issue](https://github.com/LexZeon/keainie/issues) 里写程序名和走到哪一步，附上 `keainie diagnose` 生成的诊断文件。

## 实测记录

运行时 k1、k3、k4 是 Keainie 自建的 Wine（CrossOver 26.3.0 源码加补丁）的版本号；「auto」是新环境默认的图形设置
（D3D10/11 走 DXMT，D3D9 走 wined3d）。

| 程序 | 类型 | 芯片 | 系统 | 运行时 | 图形 | 日期 | 走到哪一步 | 没过的地方 | 记录 |
|---|---|---|---|---|---|---|---|---|---|
| Steam（Windows 版客户端） | 游戏平台，界面是 Chromium | M2 Max | macOS 27.2.1 | k4 | auto | 2026-12-11 | 能持续用：用户本人登录，装游戏、从 Mac 上的启动器开游戏 | 界面原来是黑的，要在浏览器进程里画（新环境已默认这样设） | [steam.md](research/steam.md)、[ADR 0035](adr/0035-chromium-in-process-gpu.md)、[ADR 0069](adr/0069-steam-game-launchers.md) |
| Counter-Strike 2（Steam，appid 730） | 游戏，Source 2 引擎 | M2 Max | macOS 27.2.1 | k4 | auto | 2026-12-11 | 主菜单：用户看到了菜单 | 「窗口」模式配屏幕大小的分辨率时底部按钮被挤出屏幕，改用游戏里的「全屏窗口化」；对局没有记录；联网对战带 VAC 反作弊，不测 | [ADR 0080](adr/0080-fullscreen-findings.md) |
| HoYoPlay（米哈游启动器） | 游戏启动器，Qt 加 Chromium | M2 Max | macOS 27.2.1 | k4 | auto | 2026-12-11 | 启动器：完整显示活动图和「Start Game」 | 原来白屏，ADR 0084 修好；没在启动器里登录 | [ADR 0084](adr/0084-hoyoplay-in-process-gpu.md) |
| 影之刃零（Steam，appid 4115450） | 游戏，虚幻引擎 5，D3D12 | M2 Max | macOS 27.2.1 | k4 | keainie-d3d12（自己写的 D3D12，可选） | 2026-12-22 | 主菜单：过了，第一关里能走、能转镜头、过检查点，最低画质 57 到 59 帧/秒（屏幕 60 赫兹）；边跑边快速转视角、同时左键攻击、空格跳，30 秒平均 58 帧，每秒 53 到 60；2026-12-22 早先那一版关卡里少画竹子、树干、木板路，v5-77 修好 | 主菜单的动画背景 2026-12-23 起放得出来（v5-81，自己写的 H.264 解码器）；和敌人真打起来的帧率没量 | [ADR 0315](adr/0315-own-d3d12-in-the-launcher.md)、[d3d12.md](research/d3d12.md) |
| 绝区零（Steam 版） | 游戏，Unity，带 HoYoKProtect 反作弊 | M2 Max | macOS 27.2.1 | k4 | auto（DXMT） | 2026-12-11 | 首帧：DXMT 出了画面，约 6 秒后闪退，没到登录界面 | 反作弊的内核驱动在 Wine 里加载失败（ERROR_DLL_INIT_FAILED），现在玩不了；不做绕过 | [ADR 0085](adr/0085-zzz-anti-cheat-driver-fails.md) |
| bgfx 示例（开源引擎，D3D11） | 开源引擎示例 | M2 Max | macOS 27.2.1 | k1 | DXMT v0.81 | 2026-12-11 | 只是探针：64 位、32 位都通过，每秒约 260 万次绘制；Keainie 版 DXMT 窗口里 98 fps（官方版 56） | 32 位程序用 x87 浮点时在 Rosetta 下慢很多 | [bgfx-d3d11.md](research/bgfx-d3d11.md) |
| bgfx 示例（开源引擎，D3D12） | 开源引擎示例 | M2 Max | macOS 27.2.1 | k3 加补丁 0006 | wined3d（vkd3d → MoltenVK） | 2026-12-11 | 只是探针：画面正确（40×40 个立方体） | 功能级别只到 11_0，要 12_0 的游戏建不出设备；用 DXMT 的环境里 D3D12 用不了（B48） | [d3d12.md](research/d3d12.md) |
| d3d11-probe（自写探针） | 测试程序 | M2 Max | macOS 27.2.1 | 自建 Wine 本地构建（补丁 0001） | DXMT v0.81 | 2026-12-11 | 只是探针：D3D11 特性级别 11_0，64 位、32 位都通过 | 只画一个三角形，不代表游戏 | [graphics-m2.md](research/graphics-m2.md) |
| D3D9 探针（自写） | 测试程序 | M2 Max | macOS 27.2.1 | 自建 Wine 本地构建（补丁 0001） | wined3d（OpenGL） | 2026-12-11 | 只是探针：64 位、32 位都通过，约 3000 fps | 只画简单画面，不代表游戏 | [graphics-m2.md](research/graphics-m2.md) |
| fullscreen-probe（自写探针） | 测试程序 | M2 Max | macOS 27.2.1 | k4 | auto | 2026-12-11 | 只是探针：无边框盖满屏幕是真全屏（271 fps） | 独占全屏能用，但显示模式被切成 1280×720、画面糊 | [ADR 0080](adr/0080-fullscreen-findings.md) |
| Mono（.NET）、Gecko（网页控件） | Wine 自带的组件 | M2 Max | macOS 27.2.1 | wine-stable 11.0 和自建 Wine 本地构建 | 不涉及 | 2026-12-11 | 只是探针：64 位、32 位都通过 | 只测了能加载，没拿真实的 .NET 程序测 | [mono-gecko.md](research/mono-gecko.md) |
| media-probe（自写探针，MP4、WMV） | 测试程序 | M2 Max | macOS 27.2.1 | k3 加 GStreamer 组件 | 不涉及 | 2026-12-11 | 只是探针：MP4（H.264/AAC）、WMV 在 64 位、32 位都能解码 | 没装 GStreamer 组件时视频打不开 | [gstreamer-media.md](research/gstreamer-media.md) |

## 还缺什么

- 只在一台 M2 Max 上测过。有 M3 以后芯片的话，请帮忙跑硬件测试（见首页「帮忙测别的芯片」）。
- 真实游戏里 CS2 进到了主菜单，影之刃零进到了第一关，还没有一局完整玩下来的记录。
