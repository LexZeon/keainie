# 0002 从 CrossOver 的 LGPL 源码自建 Wine 运行时

- 日期：2026-12-11
- 状态：已采纳（自主决定）

## 背景
- DXMT（D3D10/11 → Metal）要从 Wine 的 Mac 驱动拿到 `macdrv_functions` 等接口。官方 macOS 构建（Gcenx）的 `winemac.so`
  只导出 2 个符号，DXMT 画面出不来（本机实测）。
- 官方构建没有 msync；CrossOver 26（Wine 11.0）带 Mac 上的 msync。
- 官方构建上的 wined3d 在 macOS 只给 D3D 特性级别 9_3，最简单的 D3D11 程序都跑不起来（本机实测）。

## 决定
从 CodeWeavers 公开的 CrossOver 26.3.0 源码（钉死 sha256）加 `patches/wine/` 自建 Wine，脚本 `scripts/build-wine.sh`，
CI 流程 `.github/workflows/wine.yml`。只用源码包里的开源部分，不用 CrossOver 商标。

## 后果
- 本机实测：DXMT 特性级别 11_0，msync 工作，产物 654 MB。
- 发布预编译版时要同时给出完整对应源码（LGPL），已写进 docs/LEGAL.md。
- 依赖库暂借官方构建的 x86_64 dylib，以后改成从源码构建（见 BACKLOG）。
- 跟进 CrossOver 新版本是长期维护成本。
