# 0022 最低系统版本定为 macOS 15

- 日期：2026-12-11
- 状态：已采纳（自主决定）

## 背景
`doctor` 一直写着最低 macOS 13（当初是暂定的），`scripts/build-wine.sh` 也写着 13.0。用 `otool -l` 看实际的二进制（LC_BUILD_VERSION 的 minos）：

| 二进制 | minos |
|---|---|
| Keainie Wine 发布版（wine-cx26.3.0-k1）的 wine、wineserver、ntdll.so、winemac.so、win32u.so | 15.0 |
| DXMT 官方 v0.81 的 winemetal.so | 15.0 |
| Keainie 版 DXMT（本仓库构建）的 winemetal.so | 15.0 |
| 官方 Wine 构建（Gcenx wine-stable-11.0_1） | 10.15 |

build-wine.sh 只在 configure 时设了 `MACOSX_DEPLOYMENT_TARGET=13.0`，make 时没设，CI 机器（macOS 15）就按自己的版本编了。
结果是 macOS 13、14 上 `doctor` 说能用，默认运行时却启动不了。

## 决定
1. 最低系统版本定为 macOS 15：`doctor` 的 `macos` 检查改成 15；README 写明。
2. build-wine.sh 改成在脚本开头 `export MACOSX_DEPLOYMENT_TARGET=15.0`，configure 和 make 都带上，不再取决于构建机器。
   build-dxmt.sh 早就是这样（ADR 0019）。现在的 Wine 发布版本来就是 15.0，不需要为此重新发布。

## 理由
- D3D10/11 要靠 DXMT，DXMT 本身要求 15；为 13、14 单独维护一套只能用 wined3d 的路线不值得。
- macOS 15 是苹果现在还在出安全更新的最旧版本（27、26、15）。

## 后果
- macOS 13、14 的用户 `doctor` 直接报不可用，`fix.by` 为 user（升级系统）。
- 以后升级 DXMT 或 Wine 时，用 otool 核对 minos，和 MIN_MACOS 保持一致。
