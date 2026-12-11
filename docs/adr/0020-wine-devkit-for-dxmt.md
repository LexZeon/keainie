# 0020 CI 构建 DXMT 用自己的 Wine 发布版加最小开发包

- 日期：2026-12-11
- 状态：已采纳（自主决定）

## 背景
DXMT 构建时要一份 Wine：`winebuild`、`libwinecrt0.a`、`libntdll.a`、`libdbghelp.a`（64 位和 32 位），以及 winemetal.so 要链接的
`ntdll.so`、`winemac.so`。DXMT 自己的 CI 用的是作者另外发布的 Wine 8.16 构建包。我们发布的 Keainie Wine 只装了运行要用的
文件（`make install-lib`），没有 winebuild 和导入库；在 CI 上为此整个重编 Wine 要约一小时。

## 决定
1. `scripts/build-wine-devkit.sh`：用和发布版同一份 CrossOver 源码（版本和 sha256 直接取自 build-wine.sh），按最少的选项配置，
   只编 winebuild 和 6 个导入库，再从我们的 Keainie Wine 发布版复制 `ntdll.so`、`winemac.so`，拼成 DXMT 的
   `-Dwine_install_path` 要的结构。本机 26 秒。
2. `scripts/build-dxmt.sh` 两种 Wine 都接受（完整构建目录或开发包）。本机实测两种方式编出的 DLL 只差 6 个字节
   （PE 时间戳和校验和），winemetal.so 逐字节相同。
3. `.github/workflows/dxmt.yml`：下载钉死的 Keainie Wine 发布版（核对 sha256），编开发包，编 DXMT（LLVM 按提交和最低系统版本缓存），
   打包；推送 `dxmt-*` 标签时发布，附打过补丁的完整源码包。
4. 发布包附上 LLVM（Apache-2.0 WITH LLVM-exception）和 DXBCParser（微软，MIT）的许可证全文。

## 后果
- 不依赖别人的 Wine 二进制；Keainie Wine 升级时，DXMT 跟着换钉死的发布版就行。
- 开发包和发布版来自同一份源码，但导入库是重新编的；如果以后 Wine 的补丁改了导出表，要连 Keainie Wine 一起重新发布。
