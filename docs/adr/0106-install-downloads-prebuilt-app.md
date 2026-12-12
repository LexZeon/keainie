# 0106：一句话安装下载预先构建好的 Keainie.app，不用装 Xcode 和 Rust（B77b，第二步）

- 状态：已采纳（自主决定）
- 日期：2026-12-11
- 关联：ADR 0105（打包、许可证、app.yml）、0099（install-app.sh）、0076（一句话安装）

## 决定
1. install.sh 顶上钉两行：`app_tag`（GitHub Releases 的标签）和 `app_sha256`。发新版时两行一起改；空着就没有预构建包。
2. 走哪条路：
   - 在源码目录里运行 scripts/install.sh（开发者）、设了 `KEAINIE_FROM_SOURCE=1`、或者没钉预构建包：和以前一样从源码构建
     （Xcode 命令行工具、源码、Rust、build-app.sh），这一段原样挪进 `build_from_source`。
   - 其他情况（`curl | sh`）：下载 `releases/download/<标签>/keainie-<标签>.tar.gz`（只走 https），按钉死的 sha256 核对，
     对不上就停、什么都不装；解开后用包里的 install-app.sh 装（先复制到临时位置、核对完整再换上，ADR 0099），
     装到哪和 build-app.sh 一样选。之后的步骤（更新启动器、装 Wine 运行时、提醒 Rosetta）两条路一样。
3. 包里的 install-app.sh 是从下载的包里运行的：它和 App 一起被钉死的 sha256 覆盖，信任程度和 install.sh 本身一样。
4. 预构建包会落后于 main：App 或命令行有用户看得见的改动、攒够了，就打新的 `app-v<版本>-<序号>` 标签、核对后改这两行。

## 实测
- `scripts/test-install.sh` 新加 10 项（共 24 项；第一次提交时数错写成 26）：钉一个假包、curl 换成从本地复制，包里的 install-app.sh 只记参数然后报失败，
  所以自测绝不会碰到「应用程序」和这台 Mac 上真装着的 Keainie。
  - sha256 对上：下载的是钉死的发布地址，交给包里的安装脚本，装到哪和 build-app.sh 一样，没问 Xcode 命令行工具；
  - sha256 对不上、下载失败：停下，没运行包里的安装脚本；
  - 没钉包、`KEAINIE_FROM_SOURCE=1`：照旧从源码构建（先要 Xcode 命令行工具）；
  - 截断的脚本照样什么都不做。
  实现前新加的 6 项失败（另外 4 项是「照旧」的回归检查），实现后全过。
- app.yml 手动试构建（run 48911578980）的包下载到本机：sha256 对、签名有效、两个程序都是 arm64、带 12 个第三方许可证、没有隔离标记。
- 还没钉：下一步打第一个 `app-v0.1.0-1` 标签发布，下载核对后再改 install.sh 顶上两行，README 同时改说明。

## 补充：第一次发布，钉上（同日）
- 推送标签 `app-v0.1.0-1`（c822d4f），app.yml 的构建、发布两个作业都成功，发布页有 `keainie-app-v0.1.0-1.tar.gz`（2078894 字节）和 `.sha256`。
- 用 install.sh 同样的 curl 参数从发布页下载：sha256 `5a72f7d4…dfb2e` 和发布页的 `.sha256` 一致；包里只有 Keainie.app 和 install-app.sh，
  没有 `._` 文件；签名有效、`keainie 0.1.0`、两个程序都是 arm64、bundle id 对、带 12 个第三方许可证、没有隔离标记。
  用包里的 install-app.sh 装到测试目录（假的 lsregister）：装上、签名仍有效、`--version` 正常。
  没有在本机跑整条 `curl | sh`：它会装进 /Applications，而用户的 Steam 正从那里的 Keainie 运行。
- install.sh 钉上 `app_tag="app-v0.1.0-1"` 和这个 sha256（加引号，shellcheck 要求）。README 的安装说明改成「不用装 Xcode 和 Rust」，
  并写清楚发布页的 App 只有本机自签、浏览器下载的会被系统拦下，想从源码构建怎么做。
- 自测加 1 项（共 25 项）：钉的标签和 sha256 要么都空着，要么格式对；故意改坏 sha256 时这一项失败。
  「放源码的地方被占了」那一项改为带 `KEAINIE_FROM_SOURCE=1`（钉上以后，`curl | sh` 默认走下载）。
