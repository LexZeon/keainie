# 0105：预先构建 Keainie.app、打成带许可证的包，一句话安装以后不用装 Xcode 和 Rust（B77b，第一步）

- 状态：已采纳（自主决定）；第一步：打包、许可证、发布流程。第二步：install.sh 下载这个包（下一轮）
- 日期：2026-12-11
- 关联：ADR 0076（一句话安装）、0099（install-app.sh）、0071（发布作业单独一个）、docs/LEGAL.md

## 背景
现在的一句话安装要先装苹果的 Xcode 命令行工具（约 1 GB，要同意许可协议）、再装 Rust、下载源码、编译几分钟。
对只想玩游戏的人，这是最大的门槛。Keainie.app 本身只有 1.8 MB（打包后），完全可以由 CI 构建好让用户直接下载。

## 决定
1. `scripts/package-app.sh <App> <输出目录> <名字>`：把 Keainie.app 和 install-app.sh 打成 `<名字>.tar.gz`，旁边写 `.sha256`（只写文件名）。
   - 只打 Keainie 自己的 App；名字只能是字母、数字、点、横线；输出目录里已有同名包不覆盖。
   - 去掉扩展属性和 `._` 文件（签过名的 App 里多出这些，签名校验会失败）。
   - App 里没有许可证文件就不打包。
2. 许可证：分发编好的命令行要附上它静态链接的第三方 crate 的许可证。新脚本 `scripts/third-party-licenses.sh` 按
   `cargo metadata` 找出命令行的正常依赖（现在 12 个外部 crate：MIT、Apache-2.0、Unlicense、Unicode-3.0），把每个 crate
   自带的许可证原文收进一个文件；哪个没带许可证文件就报错。build-app.sh 把它和 Keainie 的 LICENSE 放进
   `Contents/Resources`（本机构建的也带）。
3. 发布流程 `.github/workflows/app.yml`：手动触发只上传构建产物；推送 `app-v<版本>` 或 `app-v<版本>-<序号>` 标签
   （版本要和 Cargo.toml 一致，标签要在 main 的历史里）时，构建作业（只读）先跑 Swift、安装、打包三个自测，构建、核对签名、打包；
   发布作业（能写仓库，但不跑构建脚本）核对 sha256 后发到 GitHub Releases。
4. 签名：只有本机自签（ad-hoc），没有苹果开发者签名。用 curl 下载的文件没有「隔离」标记，自签的 App 能打开；
   用浏览器下载的会被系统拦下，发布说明里写清楚要用一句话安装。
5. 下一步（第二步）：install.sh 里钉死包的地址和 sha256，下载、核对、解开，用包里的 install-app.sh 装；
   在源码目录里运行、或者钉的版本下载不了时，照旧从源码构建。第一次发布等第二步写好、自测过再打标签。

## 实测
- `scripts/test-package-app.sh`（15 项，进 CI）：打包前脚本不存在时失败；之后全过，包括「解开后用包里的 install-app.sh 能装上」
  「别人的 App 不打包」「同名包不覆盖」「没许可证不打包」「名字带 ../ 不打包」。
- 用 build-app.sh 真的构建一份（测试目录，不安装）：Resources 里有 LICENSE（1 KB）和 THIRD-PARTY-LICENSES.txt（115 KB，
  两次生成一模一样），`codesign --verify --deep --strict` 通过；打包、解开后签名仍然有效，`--version` 正常，没有隔离标记。
- shellcheck、actionlint、ASCII 变量名检查通过。
