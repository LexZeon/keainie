# Keainie（可爱捏）

在 Apple 芯片的 Mac 上运行 Windows 游戏和软件的开源兼容层管理器。

- **不装微软的 Windows，没有版权冲突**：基于 Wine（LGPL，净室实现的 Windows 接口），图形直接翻译到 Mac 的 Metal。
  不需要 Windows 许可证。
- **每个游戏一个隔离环境**：互不影响，按游戏单独调性能参数。
- **用满硬件**：图形走 Metal、msync 同步、Retina 原生分辨率、性能核优先，每项优化都附实测数字。
- **给 Claude 用**：每个命令都有 `--json`，以后会提供 MCP 控制（见路线图）。

Keainie 只是管理器：Wine、图形翻译层等组件都由它从各自的官方渠道下载到你自己的机器上，仓库里不打包任何第三方二进制。
详见 [docs/LEGAL.md](docs/LEGAL.md)。

> 「Windows」「DirectX」是微软的商标，本项目只用它们描述用途，与微软无关。

## 进度

早期开发中。现在已经能装好 Wine、建隔离环境、运行 64 位和 32 位的 Windows 程序（有窗口），但**还没有 3D 图形加速，还不能玩游戏**。

| 功能 | 状态 |
|---|---|
| `keainie doctor [--json]`：本机自检，说明缺什么、该谁去补 | 可用，本机实测 |
| 环境配置、运行时发现（含 Mach-O 架构识别） | 可用，有单元测试 |
| `keainie runtime install`：从官方发布页下载钉死版本的 Wine，核对 sha256 | 可用，本机实测（17 秒装完） |
| `keainie env create` / `run`：建隔离环境、运行程序 | 可用，本机实测：64 位、32 位命令行程序和记事本窗口 |
| .NET（Mono）、网页控件（Gecko）、音视频解码（GStreamer） | 还没装：环境初始化时先禁用了，以后做成单独的组件安装 |
| 图形后端（DXMT 等）、Steam、界面、MCP | 未开始，见 [路线图](docs/ROADMAP.md) |

## 做不到的事（如实说明）

- **带内核级反作弊的网游不支持**，本项目也不会去绕过反作弊。
- **DirectX 12** 游戏：开源翻译方案在 macOS 上还很不成熟，不承诺能跑。
- **依赖 Rosetta 2**：x64 游戏靠它转译。苹果说 macOS 27 之后会收紧 Rosetta（[Apple 公告](https://developer.apple.com/news/?id=w5ngl9k2)），
  长期替代路线在研究中。
- 不是所有 Windows 软件都能在兼容层里运行。需要真正 Windows 的软件，以后可以用可选的虚拟机（需要你自己的 Windows 许可证）。

## 试用（开发者）

需要 Rust 工具链。

```bash
git clone https://github.com/LexZeon/keainie.git ~/keainie
cd ~/keainie && cargo install --path crates/keainie --locked
keainie doctor
```

给 agent 的部署说明见 [AGENTS.md](AGENTS.md)，架构见 [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)。

## 许可证

MIT。
