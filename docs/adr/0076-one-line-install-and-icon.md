# 0076：一句话安装，Keainie.app 装进「应用程序」并带原创图标

- 状态：已采纳
- 日期：2026-12-11
- 关联：B77（用户重点：「一句话安装要在 application 里有软件图标」）、ADR 0051（Keainie.app）、ADR 0055（Mac 启动器）

## 背景
以前要装 Keainie 得好几步：装 Rust、克隆、`cargo install`，再单独跑 `scripts/build-app.sh --install`。
Keainie.app 没有图标，而且装在 `~/Applications`：访达侧边栏的「应用程序」是 `/Applications`，里面看不到它。

## 决定
1. `scripts/install.sh`，README 第一屏放一行命令：
   `curl -fsSL https://raw.githubusercontent.com/LexZeon/keainie/main/scripts/install.sh | sh`。
   在源码目录里运行就用那份源码，不然下载（以后再运行就是更新）到 `~/.keainie/src`（`KEAINIE_SRC` 可以换）。
   - 先查：Apple 芯片（`hw.optional.arm64`，在 Rosetta 下的终端里也认得出）、macOS 15 起。
   - Xcode 命令行工具没有就运行 `xcode-select --install` 请系统打开苹果的安装窗口，然后停下，说清楚装好后再运行一次。
     点「安装」、同意苹果的许可协议由用户自己做。
   - Rust：有 rustup 就装 `rust-toolchain.toml` 钉死的版本；只有别的 Rust（比如 Homebrew）就核对不低于 `rust-version`；
     都没有就从终端问一句（`curl | sh` 时标准输入是脚本，所以从 `/dev/tty` 读），同意了才用官方 rustup 装到用户目录，
     没有终端可问就停下并给出命令。
   - 构建在源码目录里跑：rustup 按当前目录找 `rust-toolchain.toml`（`build-app.sh` 自己也先 `cd` 到源码根目录）。
   - 装好后装默认运行时（钉死版本、核对 sha256），失败只提醒；没有 Rosetta 2 就说明怎么装（要同意苹果的许可协议，用户自己做）。
   - 不用 sudo，不改系统设置。
2. `build-app.sh --install`：`/Applications` 能写就装那里，不然装 `~/Applications`；另一处的旧 Keainie.app
   （按 `CFBundleIdentifier` 认，只删自己的）先注销再删掉，免得「打开方式」里有两个。目标位置有个不是 Keainie 的同名应用就不动它。
   已经建好的启动器先找建它时的 keainie，找不到再依次找 `~/Applications`、`/Applications`（ADR 0055），所以挪位置后照样能用。
3. 图标原创、构建时用代码画（`apps/macos/icon.swift`，CoreGraphics）：粉紫渐变的圆角方块上一个捏捏团子，右上角一颗四角星，
   呼应「可爱捏」。不用 Windows 的四格窗户，也不用任何商标（LEGAL.md）。画成 iconset 再用 `iconutil` 打包成
   `Contents/Resources/AppIcon.icns`，`Info.plist` 加 `CFBundleIconFile`。仓库里只有画图的代码，没有图片文件。
4. `scripts/test-install.sh`（CI 里跑）：用假的系统命令走一遍各个「缺东西」的分支（不是 Apple 芯片、macOS 太旧、
   没有命令行工具、没有 Rust 也没有终端可问、Rust 太旧、放源码的地方被占），每种都要以错误退出并给出该有的提示。
   保险：下载、克隆是假的会失败，PATH 里没有真的 cargo，所以脚本万一越过该停的地方，也到不了「装到应用程序」。
5. `CARGO_TARGET_DIR` 设了 `build-app.sh` 就用它：别的程序正跑着 `target/release/keainie` 时（比如用户的 Steam）可以另找地方构建。

6. 装完接上开源社区（用户：「最好还有一句话接续，帮助，在 github 讨论，持续开发。比如适配 m3+ 芯片」）：
   最后打印哪里求助、一起开发（GitHub issues）；芯片不是 M1、M2 的，再请用户帮忙跑硬件测试、一起适配，
   给出「硬件测试报告」issue 模板的链接。README 加「帮助和参与」一节。仓库已经公开；讨论区（Discussions）没开，开不开由用户定。
7. 顾问审查 649f884 的三条：
   - `curl | sh` 是边下边跑的：整个脚本包进 `main() { … }`，最后一行才 `main "$@"`。下到一半断网时 sh 只读到没写完的函数，
     一步都不执行。自测把脚本截在 10%、25%、50%、75%、90%、99% 处，都没有开始安装（包进去之前 25% 起就开始执行了）。
   - Rosetta 2 检查挪到最前面，没有就先提醒（用户可以边等构建边装），最后再提醒一次。装运行时本身只调 curl、shasum、tar，
     不跑 x86 的 wine，不需要 Rosetta。
   - 替换正在运行的 Keainie.app：不强行退出，因为退出 Keainie.app 可能连带关掉它开着的游戏。先删再复制（2026-12-11 起改成先复制到临时位置、核对后把旧的改名换下再删，见 ADR 0099），文件都是新的（新 inode），
     正在跑的那份照常跑到退出，只打一句提醒。实测：从装好的 Helpers/keainie 起一个 `keainie mcp`，重装后文件换成了新的，
     那个进程还活着，`tools/list` 照常返回 12 个工具。

## 教训
第一次写自测时，故意删掉 Rust 版本检查做变异测试，脚本没在该停的地方停下，用假的 cargo「构建」成功，
把 `target/release` 里现成的 keainie 打包装进了 `/Applications`（家目录是临时的，`~/Applications` 和用户的运行时没被碰到）。
所以加了第 4 条的保险；加了以后再做两种变异测试，都失败、`/Applications` 没被改动。

## 没做（以后）
- 下载预先构建好的 Keainie.app，不用装 Xcode 命令行工具和 Rust：要在 CI 里构建、签名、发布，记成 B77b。
  没有开发者证书时从浏览器下载的应用会被 Gatekeeper 拦，用 `curl` 下载不会打上隔离标记。
- 把命令行 `keainie` 放进 PATH：现在在 `Keainie.app/Contents/Helpers/keainie`，安装完会打印完整路径。
