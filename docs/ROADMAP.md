# 路线图

长期目标：在 Apple 芯片的 Mac 上，用一个有界面的「虚拟 Windows 环境」流畅运行 Windows 游戏和软件，
最大程度用上硬件，并且没有版权冲突（见 [LEGAL.md](LEGAL.md)）。每个里程碑都要在真机上跑通，
性能相关的改动必须附带前后对比数字。

| 里程碑 | 内容 | 状态 |
|---|---|---|
| M0 骨架 | Rust 工作区、Runtime 接口、环境配置、`doctor --json`、版权规则、CI | 完成 |
| M1 运行时 | 从官方渠道安装 Wine（钉死版本和 sha256，见 research/wine-macos-builds.md）；`env create` / `run` 实测跑通一个 x64 程序 | 完成（2026-12-11 实测）。遗留：Mono/Gecko/GStreamer 组件、msync |
| M2 图形 | P0：从 CrossOver 26 的 LGPL 源码构建 Keainie 自己的 Wine（带 msync 和 DXMT 需要的接口）；P1：DXMT（D3D10/11 → Metal）；P2：DXVK-macOS 兜底。见 research/graphics-m2.md | P0、P1 完成：CI 构建并发布 Keainie Wine（k1～k3，k4 构建中）和 Keainie 版 DXMT，D3D11 特性级别 11_0，bgfx 真实引擎测过；D3D9 走 wined3d。下一步：用户的真实游戏 |
| M3 启动器 | 一键装 Windows 版 Steam（从 Valve 官方下载）、按游戏的配置档、手柄 | 进行中：Steam 能装能更新，登录窗口的黑屏查明并修好（k4）；登录要用户本人，之后测主窗口和游戏 |
| M4 性能 | msync、AVX 声明、性能核优先、帧时间监控、可复现的跑分（与 CrossOver、Whisky 等对比，如实公布） | 部分完成：msync、AVX 默认不声明、32 位 SSE 浮点、DXMT 帧延迟修复、Retina 按主屏；还没有帧时间监控和对比跑分 |
| M5 界面 | 「虚拟系统」窗口（Wine 虚拟桌面）→ 原生 Mac 界面：环境列表、游戏库、设置 | 未开始 |
| M6 Claude 控制 | MCP（stdio + 局域网 Bearer）、`share`、`connect`、launchd 自启自愈 | 进行中：本机 stdio 的 `keainie mcp` 可用（ADR 0038） |
| M7 可选虚拟机 | QEMU + HVF 运行时，给有 Windows 许可证或兼容层跑不了的软件用（见 research/qemu-hvf-m2.md） | 未开始 |

## 已知的硬限制（如实写在 README）

- **带内核级反作弊的网游不支持**，也不会去绕过。
- **D3D12**：Wine 自带的 vkd3d → MoltenVK 能跑简单的 D3D12 程序（补丁 0006，k5 起，k5 是现在的默认，要 `--graphics wined3d`），
  但功能级别只到 11_0，要求 12_0 以上的游戏建不出设备；绘制吞吐约是 DXMT D3D11 的 1/4～1/5（research/d3d12.md）。不承诺。
- **Rosetta 2**：苹果说 macOS 27 是最后一个完整支持它的版本，macOS 28（预计 2027 年）只给部分老游戏留一个精简版。
  长期要准备不依赖 Rosetta 的 x86 转译路线（例如 Wine 的 WoW64 加开源转译器），这是 M4 之后的研究课题。

## 暂停的方向

- M3 及以后芯片的专门优化（硬件光线追踪、网格着色、嵌套虚拟化等）：用户决定推迟（ADR 0043）。但要兼容这些芯片、
  尽量用满性能：代码按运行时检测能力写，有新芯片的人能跑分、交回结果。状态、测试清单和开始的条件见 [M3+ 开发手册](m3-plus.md)。

- 用 Rust 自研虚拟机内核：用户决定暂停。它最终跑的还是微软的 Windows，解决不了版权问题。
  如果以后要做，和用户的 peregrine 项目（已有 HVF、硬件 vGIC 绑定和 virtio 设备）共用底层，不从零写。
