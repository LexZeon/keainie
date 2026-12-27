# 0012 预编译 Keainie Wine 不带第三方依赖库；附上 CrossOver 源码包

- 日期：2026-12-11
- 状态：已采纳（自主决定）

## 背景
本机构建出的运行时里，`lib/` 下有 94 个 dylib（约 54 MB），是从钉死的官方 Wine 构建（Gcenx）借来的：
gnutls、gmp、nettle、libiconv、libunistring、libidn2、ICU、freetype、SDL2、MoltenVK 等，许可证各不相同，好几个是 LGPL。
我们如果重新分发，就要为每一个附上许可证文本和对应源码。漏一个就是版权问题，而项目的底线是没有版权冲突。

## 决定
- 发布包里只放我们从 CrossOver LGPL 源码编出来的 Wine，CI 打包时删掉 `lib/*.dylib`。
- 第三方库在用户机器上组装：`Pin::deps_from` 指定一个官方运行时，`runtime install` 先确保它装好（默认运行时本来就是它），
  再把它的 `lib/*.dylib` 原样复制过来（符号链接保持为链接）。这些库由官方构建的发布者分发，我们不重新分发。
- 满足 LGPL：发布页同时附上构建时用的 CrossOver 源码包（同一个文件，sha256 钉死）；运行时包里带
  `share/doc/keainie-wine/` 下的 COPYING.LIB、LICENSE、AUTHORS、全部补丁和 SOURCE.txt（源码出处和构建脚本所在的提交）。
- 标签命名 `wine-cx<CrossOver 版本>-k<序号>`，资源名 `keainie-wine-cx<版本>-k<序号>.tar.xz`；
  pin 的 id 和资源名一致，所以重新发布（新补丁）不会和缓存里的旧文件重名。

## 验证（发布前，本机模拟）
复制本机运行时并去掉 `lib/*.dylib`，再从官方运行时复制回来：94 个库复制完整，DXMT 的 D3D11 探针正常
（特性等级 11_0，msync 正常，离屏约 11200 fps，RESULT ok）。
`copy_dylibs` 有单元测试（普通文件、符号链接、跳过别的文件、重复运行结果一样）。

## 后果
- 装 Keainie Wine 一定要有对应的官方运行时（第一次装会多下载约 180 MB）。单独下载发布包不能直接运行，发布说明里写明了。
- 以后要摆脱借来的库，就是 BACKLOG B6（依赖库从源码构建），那时再分别处理各库的许可证。
- 后来（2026-12-26）：底座运行时的包自己从源码编依赖库、一包齐全，见 [ADR 0322](0322-publish-the-base-runtime.md)；默认运行时照旧。
