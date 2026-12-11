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

## 运行时

```bash
keainie runtime available --json   # 可以装的版本（钉死的官方构建），default 为 true 的是默认
keainie runtime install --json     # 装默认版本；也可以给 id，比如 wine-devel-11.23
keainie runtime list --json        # 已装好的
```

- `runtime install` 从 Gcenx/macOS_Wine_builds 的 GitHub 发布页下载（WineHQ 维基推荐的官方 macOS 构建，
  约 180–220 MB），核对大小和 sha256，不通过就删掉下载的文件并报错。重复运行是安全的。
- **成功的判定**：JSON 里 `state` 为 `installed` 或 `already-installed`，之后 `doctor` 的 `wine-runtime` 项为 `ok: true`。
- 这些构建是 x86_64 程序，没装 Rosetta 2 时 `wine-runtime` 会提示先装 Rosetta（用户本人做）。

## 环境和运行

```bash
keainie env create <名字> [--runtime <id>]   # 重复运行不会破坏已有环境
keainie env list --json
keainie run <名字> <程序路径> [参数…]          # 日志写到 ~/.keainie/logs/
```

- `env create` 约 15 秒，初始化输出写在 `~/.keainie/logs/<名字>-init.log`。运行时带着 Wine 要求的那个版本的
  .NET（Mono）和网页控件（Gecko）时就启用（官方构建和 Keainie Wine 都带），缺哪个禁用哪个；`runtime list --json` 的
  `features.mono`、`features.gecko` 说明有没有。旧环境第一次 `run` 时会自动补做设置（多 5～10 秒，只一次）。

## 图形（D3D10/11）

```bash
keainie component install dxmt --json        # DXMT v0.81（钉死版本，核对 sha256）
keainie env set <名字> --graphics auto        # auto：能用 DXMT 就用，否则 wined3d；也可以写 dxmt、wined3d
```

- 官方 Wine 构建只能用 wined3d，在 macOS 上 D3D11 程序基本跑不起来。DXMT 需要 Keainie 自建的 Wine
  （`runtime list` 里标着「支持 DXMT」的运行时）。预编译版还没发布，`doctor` 的 `graphics-dxmt` 项会说明现状。
- 从源码构建 Keainie Wine 是开发者步骤（`scripts/build-wine.sh`，要 Homebrew 的 bison、pkgconf、mingw-w64，约 30 分钟），
  不要替用户自动跑。
- `run` 会等程序结束；退出码不为 0 时报错并给出日志路径。程序的窗口会直接出现在 Mac 桌面上。
  程序崩溃时不弹对话框：崩溃信息和调用栈写在日志里，`run` 返回非零退出码。
- 出问题请如实报告，附上日志。

## 开发约定

- 每个子命令要能重复运行；给 agent 用的子命令要有 `--json`。
- 外部组件（Wine、DXMT 等）只从官方渠道下载，钉死版本和 sha256，不打包进仓库。
- 性能相关的改动必须附带改动前后的实测数字。
- 提交前：`cargo fmt --all`、`cargo clippy --all-targets -- -D warnings`、`cargo test --all`。
