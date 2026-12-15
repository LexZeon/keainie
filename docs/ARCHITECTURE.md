# 架构

## 分层

```text
┌──────────────────────────────────────────────────────────────┐
│ 入口：keainie 命令行 │ MCP（给 Claude，规划中） │ Mac 界面（规划中） │
├──────────────────────────────────────────────────────────────┤
│ keainie-core：目录、本机信息、环境配置、自检报告、Runtime 接口      │
├───────────────────────────────┬──────────────────────────────┤
│ keainie-wine（主线）            │ keainie-vm（可选，规划中）      │
│ Wine + 图形后端 + 同步 + Rosetta │ QEMU + HVF，跑用户自己的 Windows │
└───────────────────────────────┴──────────────────────────────┘
        ↓ 都在用户机器上从官方渠道安装，钉死版本和校验和
   Wine（LGPL） · DXMT / DXVK / MoltenVK · Rosetta 2（系统组件）
```

## 两个核心概念

**运行时**（`runtimes/<id>/`）：怎么在 Mac 上执行 Windows 程序。每个运行时都带一份 `keainie-runtime.json`，
记录官方下载地址、sha256、版本和入口程序。上层只通过 `keainie_core::Runtime` 接口使用它：

```rust
pub trait Runtime {
    fn info(&self) -> &RuntimeInfo;                       // id、版本、架构、是否需要 Rosetta、来源
    fn init_env(&self, home: &Home, cfg: &EnvConfig) -> Result<()>;   // 建环境，可重复调用
    fn launch(&self, home: &Home, cfg: &EnvConfig, req: &LaunchRequest) -> Result<Child>;
}
```

主线实现是 `keainie-wine::WineRuntime`；可选的虚拟机以后实现同一个接口，命令行和 MCP 不用改。

**环境**（`envs/<名字>/`）：一个隔离的「虚拟 Windows」，一般一个游戏或启动器一份，互不影响。
`keainie.json` 是配置（带 `schema` 版本号），`prefix/` 是运行时自己的数据（Wine 的 C 盘和注册表）。
图形用 DXMT 时，`shader-cache/` 是这个环境的着色器缓存（DXMT 的 `shaders_<版本>.db`，系统清缓存时不会被清；[ADR 0278](adr/0278-shader-cache-per-environment.md)）。
配置里决定性能相关的选项：图形后端、同步方式（msync/esync/server）、Retina、AVX 声明、按游戏的环境变量。

## 目录

默认 `~/.keainie`，可以用 `KEAINIE_HOME` 换。不放在 `~/Documents`、`~/Downloads` 下：
launchd 拉起的进程读不了那两个目录（TCC 限制）。

## 沿用的原则（来自安卓项目）

- **只有一份**：环境只在这台 Mac 上跑。Mac 和 Windows 电脑上的 Claude 控制的是同一份，两边没有锁，同一时间只让一边操作。
- **自启自愈**：需要常驻的服务（MCP 共享）交给 launchd，`RunAtLoad`，`KeepAlive` 设为 `SuccessfulExit=false`：
  崩溃自动重启，主动关掉就不再拉起。共享期间用 `caffeinate -i` 防止 Mac 闲置睡眠。
- **共享给 Windows 上的 Claude**：局域网 HTTP 版 MCP，必须带 `Authorization: Bearer <密钥>`。
  开启时自检：不带密钥、带错密钥都必须返回 401，否则自动关掉共享。密钥单独打印一行，不进命令行参数，`share rotate` 换新。
  只在可信的家庭网络里用，端口不映射到公网。
- **改 Claude 配置由用户本人做**：`connect` 子命令要求先 ⌘Q 完全退出 Claude 再在「终端」里运行；
  默认配置目录里有 `.user-data-left.*` 标记时停下，让用户用 `DESKTOP_CONFIG=` 指定；改之前先备份。
- **Claude Code 默认不配用户级**，只接桌面聊天；项目要用时打印 `claude mcp add ... -s local` 给用户自己运行。
- **固定版本**：所有外部组件钉死版本和校验和，不自动跟着升级；没测过的组合写清楚。

## 命令行约定

- 每个子命令都能重复运行（幂等）。
- 给 agent 用的子命令都有 `--json`；`doctor` 不可用时退出码为 1。
- 自检里每个没通过的项都写明该谁处理：`agent` 可以直接做，`user` 必须停下来交给用户本人。
