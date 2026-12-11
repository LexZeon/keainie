# 0019 本机能构建 DXMT 了：开发在本机，发布仍走 CI；最低 macOS 15.0

- 日期：2026-12-11
- 状态：已采纳（自主决定）

## 背景
ADR 0018 决定自建 DXMT，当时本机没有 Metal 工具链，只能在 CI 上构建。之后用户装好了 Xcode 27.2，
`xcodebuild -downloadComponent MetalToolchain` 下好了 Metal 工具链，本机 280 秒就能从零构建（scripts/build-dxmt.sh）。
实测补丁 0001 让受影响的程序在窗口里快 67%～89%，其他场景不变（docs/research/bgfx-d3d11.md）。

## 决定
1. `scripts/build-dxmt.sh` 是唯一的构建方法，本机和 CI 共用。LLVM 15.0.7、DXMT 都钉死提交号并核对
   （v0.81 的标签对象是 70e9c188，它指向的提交才是 ca4f7fb1；钉的是提交）。
2. 开发和测试在本机做，用 `KEAINIE_DXMT=<目录>` 让 `keainie run` 用自建的那份。
3. 发给用户的二进制仍由 CI 构建并发布到本仓库的发布页（附源码），和 Keainie Wine 一样，不上传本机构建的文件。这是 B22 剩下的部分。
4. 最低 macOS 和官方 v0.81、我们发布的 Keainie Wine 一样定为 15.0。顺带发现 build-wine.sh 写的 13.0 没有生效
   （发布版是 15.0，本机构建是 27.2），记为 B23。

## 后果
- 修 DXMT 的问题从「等 CI」变成本机几分钟一轮。
- 本机构建依赖用户装的 Xcode；CI 用 GitHub 机器自带的 Xcode，两边的 Metal 编译器版本可能不同，发布前要用 CI 的产物再测一遍。
