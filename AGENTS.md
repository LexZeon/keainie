# 给 agent 的说明

Keainie（可爱捏）是在 Apple 芯片的 Mac 上运行 Windows 游戏和软件的开源兼容层管理器（Rust）。
现在能用什么、不能用什么，以 [README.md](README.md) 的「进度」为准，不要假设没列出的功能存在。
动手改代码前先读 [docs/LEGAL.md](docs/LEGAL.md)：这个项目的底线是没有版权冲突。

## 部署（当前阶段）

还没有一键安装脚本和预编译版本，从源码装：

```bash
git clone https://github.com/LexZeon/keainie.git ~/keainie
cd ~/keainie && cargo install --path crates/keainie --locked
keainie doctor --json
```

- **成功的判定**：`cargo install` 退出码为 0，`keainie --version` 有输出。
- **失败时**：没有 Rust 工具链就停下，告诉用户安装 rustup（https://rustup.rs），不要替用户装。

## 读自检结果

`keainie doctor --json` 输出 `{ "available": bool, "host": {...}, "checks": [...] }`。
`available` 为 `false` 时（退出码也是 1），逐个看 `ok: false` 的项：

- `fix.by == "agent"`：可以直接执行 `fix.command`（如果有），然后重跑 `doctor` 确认。
- `fix.by == "user"`：**停下来**，把 `fix.note` 和 `fix.command` 原样告诉用户，等用户说做完了再继续。

## 必须由用户本人做的事

遇到下面这些，不要想办法绕过，停下来交给用户：

- 安装 Rosetta 2：`softwareupdate --install-rosetta`（要接受苹果的许可协议）。
- 任何需要 sudo、管理员密码、系统弹窗确认或重启的步骤。
- 购买、登录游戏平台账号（如 Steam），输入任何密码。游戏必须是用户合法拥有的。
- 修改 Claude 的配置（以后的 `keainie connect`）：要先 ⌘Q 完全退出 Claude，再在「终端」里运行。

## 环境和运行

```bash
keainie env create <名字> [--runtime <id>]   # 重复运行不会破坏已有环境
keainie env list --json
keainie run <名字> <程序路径> [参数…]          # 日志写到 ~/.keainie/logs/
```

`env create` 和 `run` 还没在装好 Rosetta 和 Wine 的机器上实测过，出问题请如实报告，附上日志。

## 开发约定

- 每个子命令要能重复运行；给 agent 用的子命令要有 `--json`。
- 外部组件（Wine、DXMT 等）只从官方渠道下载，钉死版本和 sha256，不打包进仓库。
- 性能相关的改动必须附带改动前后的实测数字。
- 提交前：`cargo fmt --all`、`cargo clippy --all-targets -- -D warnings`、`cargo test --all`。
