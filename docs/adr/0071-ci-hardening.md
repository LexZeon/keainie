# 0071 CI 加固：默认只读、发布单独一个作业、action 钉提交哈希、钉 Rust 版本

- 日期：2026-12-11
- 状态：已采纳（自主决定；BACKLOG B58，顾问 4）

## 背景
四个 workflow 都没写 `permissions`，或者整个 workflow 都给了 `contents: write`（wine.yml、dxmt.yml），
构建脚本（会下载、编译大量第三方代码）运行时手里就有能改仓库、建发布页的令牌。action 用的是 `@v4` 这种会移动的标签。
cargo-deny 只查许可证和来源。没有钉 Rust 版本，新 Rust 加的 lint 会让 CI 突然失败。
Wine、DXMT 的 Actions 产物只有二进制包；公开仓库的 Actions 产物任何人都能下载，也算分发，应该带上对应源码。

## 决定
1. 四个 workflow 默认 `permissions: contents: read`。wine.yml、dxmt.yml 拆成两个作业：
   - `build`（macOS，只读）：构建、打包，把二进制包、sha256 和对应源码包一起上传成 Actions 产物（`if-no-files-found: error`）；
     Wine 的源码包是构建时下载、核对过 sha256 的 CrossOver 源码（硬链接到上传目录，不复制），DXMT 的是打过补丁的完整源码。
   - `release`（Ubuntu，只在推送标签时运行，只有它 `contents: write`）：下载 `build` 的产物，`sha256sum -c` 核对，
     再 `gh release create`。不运行任何构建脚本。
2. 所有 action 钉到提交哈希，注释写版本：checkout v4.4.0、cache v4.3.0、upload-artifact v4.6.2、download-artifact v4.3.0
   （就是现在 `@v4` 指向的提交，行为不变）。所有 checkout 加 `persist-credentials: false`（不把令牌留在 .git/config 里）。
3. `deny.toml` 加 `[advisories]`（RustSec 公告，被撤回的版本也不用）和 `[bans]`（不许 `*` 版本号；同一个库多个版本只提醒）。
   CI 跑 `cargo deny check` 全部四项，cargo-deny 钉到 0.22.3。三个 crate 标 `publish = false`（Keainie 是应用，
   本来就不发布到 crates.io；这样也防止误发布），cargo-deny 因此允许内部的 path 依赖不写版本号（`allow-wildcard-paths`）。
4. 新增 `rust-toolchain.toml`：钉 1.100.1（就是现在本机和 CI 的 stable），带 clippy、rustfmt。CI 先 `rustup toolchain install`。
   升级时改版本号，本机全部检查通过再提交。最低支持版本（MSRV 1.91）还是写在 Cargo.toml。

## 补充（顾问审查 50c2263）
5. Wine 的发布作业里，CrossOver 源码包除了核对两个作业之间传输没坏，还按 `scripts/build-wine.sh` 里钉死的 `CX_SHA256` 再核对一次，
   上传的就是核对过的那个文件（不再用通配符）：发布说明写了源码包「和构建时用的是同一个文件」，有校验兜底。
   本机演练：对得上才调用 `gh`；内容不对、文件缺失都在调用前失败。
6. wine.yml、build-wine.sh 里还把 Gcenx 构建叫「官方构建」（ADR 0064 漏改，其中一句会写进发布包的 SOURCE.txt 和发布说明），
   改成「Gcenx 构建（社区维护的上游 Wine）」。GStreamer 和 CodeWeavers 的确实是官方的，不改；ADR 和调研笔记按 ADR 0064 不改。

## 验证
- actionlint 1.7.12 检查四个 workflow：没有问题（顺带修了原来的 shellcheck 提示：`$(echo $src)` 改成 `paste -sd ' '`，
  smoke 里的 `ps | grep` 写明为什么不用 pgrep）。
- 两个发布脚本在本机演练（假的产物，`gh` 换成只打印参数的桩）：sha256 对得上时参数和发布说明都对；
  把源码包改掉一个字节，`sha256sum -c` 失败，不会调用 `gh`。
- `cargo deny check`：advisories、bans、licenses、sources 都通过。fmt、clippy、test 在钉死的 1.100.1 上通过。
- ci.yml、smoke.yml 推送后由 CI 自己验证；wine.yml、dxmt.yml 的新作业结构等下一次发布（B72 的 k6）或手动运行时验证。

## 没做的
- action 升到最新大版本（checkout v7、cache v6、upload-artifact v7、download-artifact v8，Node 24）：
  各自的变更说明要逐个看，记为 B73。
- Dependabot 自动提 PR 更新这些哈希：顾问建议只对 github-actions 开、每月一组、不自动合并。它会在公开仓库里定期自动开 PR，
  属于常设的自动化配置，等用户本人同意（NEEDS_YOU）。
