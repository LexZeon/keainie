# 0027 音视频解码：GStreamer 官方 macOS 包做成组件，解开不安装

- 日期：2026-12-11
- 状态：已采纳（自主决定）；分几步实现（BACKLOG B9a～B9c）

## 背景
Wine 的 Media Foundation、DirectShow、WMV 解码都靠 winegstreamer + GStreamer。Keainie Wine 现在没有 winegstreamer；
官方构建有，但要用户用安装器把 GStreamer.framework 装进 /Library（要管理员密码）。没有它游戏的过场动画放不了。

## 决定
- 用 GStreamer 官方的 macOS 通用包（1.28.9，钉死版本和 sha256），作为 Keainie 组件：`pkgutil --expand-full` 解开，
  只取 Wine 要用的子包和 x86_64 部分，放进 `~/.keainie/components/`。不用安装器、不要密码，不进仓库。
- 不要 GPL 的子包（codecs-gpl 等）。
- 启动时用 `DYLD_FALLBACK_LIBRARY_PATH` 和 `GST_PLUGIN_SYSTEM_PATH_1_0` 让 winegstreamer 找到它，索引放在 Keainie 自己的缓存里。
- Keainie Wine 构建时带上 winegstreamer（用 devel 包的头文件），随 k3 发布。

## 后果
- 组件下载约 157 MB，解开后只留 x86_64 大约 180 MB。
- 可行性已用官方构建实测（docs/research/gstreamer-media.md）：H.264/AAC、WMV2/WMA2，64/32 位都能解出完整画面和声音；
  官方 Wine 11.0 的 32 位 WMV 偶发崩溃，要在 Keainie Wine 上复测。
- Keainie Wine 的 winegstreamer.so 按 `@rpath` 链接 GStreamer，不加 `/Library/Frameworks/GStreamer.framework` 的 rpath：
  用户自己装的另一个版本不会和组件里的插件混用。GStreamer 的库不打包进 Keainie Wine。本机构建实测 32 位 WMV 20/20 通过。
- k3（2026-12-11）发布并钉成默认运行时，发布包复测通过（docs/research/gstreamer-media.md）。
