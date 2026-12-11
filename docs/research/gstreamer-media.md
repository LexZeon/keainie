# 音视频解码：GStreamer 官方 macOS 包

日期：2026-12-11。本机：M2 Max，macOS 27.2.1。探针：`tools/media-probe`（MIT，本仓库自写）。

## 为什么要
游戏的过场动画、视频播放（UE4/UE5 的 Media Framework、Unity 的 VideoPlayer）在 Windows 上走 Media Foundation，
老游戏走 DirectShow（quartz）或 WMV（wmvcore）；XAudio2 的 xWMA 音频也要解码器。Wine 把这些都交给 winegstreamer，
它在 macOS 上要用 GStreamer 的库和插件。没有的话视频打不开：探针在 Keainie Wine k2 上对 MP4 和 WMV 都报
`MFCreateSourceReaderFromURL hr=0xc00d36c4`（MF_E_UNSUPPORTED_BYTESTREAM_TYPE）。

## 现状
- Keainie Wine 构建时是 `--without-gstreamer`，没有 winegstreamer.so。
- 官方构建（Gcenx wine-stable-11.0_1）有 winegstreamer.so，链接 `@rpath/libgstreamer-1.0.0.dylib` 等，
  rpath 是 `/Library/Frameworks/GStreamer.framework/Libraries`：要用户自己用安装器装 GStreamer.framework（要管理员密码）。
  本机没装，所以官方构建现在也放不了视频。

## GStreamer 官方 macOS 包
https://gstreamer.freedesktop.org/data/pkg/osx/1.28.9/（1.28 是当前稳定版；1.29 是开发版）

| 文件 | 大小 | sha256 |
|---|---|---|
| gstreamer-1.0-1.28.9-universal.pkg | 157,001,006 | 05d27c8e9b4374bbcf1788cf1604bb4b1a4bdcbdc13bc37b67d3a225c8aa86a6 |
| gstreamer-1.0-devel-1.28.9-universal.pkg | 812,790,944 | 54e27ccc9af096f7f12cff32b6111b7f1b867d968cb8888e80719ad46a97c777 |

- 是 x86_64 + arm64 通用二进制，Rosetta 下的 Wine 用 x86_64 那一半。
- `pkgutil --expand-full` 可以直接解开，不用安装、不要管理员密码。解开后是 23 个子包，每个的 Payload 是框架里的一部分文件。
- winegstreamer 要用的：base-system（glib 等）、base-crypto（libcrypto，HLS 插件要）、core（gstreamer 本身、基础插件）、
  system（applemedia：VideoToolbox 硬件解码）、playback（decodebin）、codecs（isomp4 等）、codecs-restricted（asf 等）、
  libav（FFmpeg 解码器）、effects（deinterlace 等，winegstreamer 启动时就要，缺了报
  「failed to create deinterlace」）。合起来 355 MB（通用二进制）；只留 x86_64 大约减半。不要 codecs-gpl 系列（x264 等 GPL 编码器）。

## 可行性实测
用官方构建现成的 winegstreamer.so，加上解开的框架，通过环境变量找到它（不装到 /Library）：

```
DYLD_FALLBACK_LIBRARY_PATH=<框架>/lib
GST_PLUGIN_SYSTEM_PATH_1_0=<框架>/lib/gstreamer-1.0
GST_REGISTRY_1_0=<缓存目录>/registry-x86_64.bin
GST_REGISTRY_FORK=no
```

测试文件用 FFmpeg 生成（2 秒，320×240，30 fps，60 帧）：H.264 + AAC 的 MP4，WMV2 + WMA2 的 WMV。

| 文件 | 64 位 | 32 位 |
|---|---|---|
| H.264 + AAC（MP4） | 60 帧画面 + 音频，5/5 通过 | 5/5 通过 |
| WMV2 + WMA2 | 5/5 通过 | 4/5 通过：有一次在 ntdll 附近页错误崩溃（官方 Wine 11.0） |

- 第一次运行要 25 秒：GStreamer 扫描插件、建索引；之后每次 0.1～0.2 秒。装组件时就该先建好索引。
- MP4 会打印一条 `gst_video_info_from_caps: assertion 'gst_caps_is_fixed (caps)' failed`，不影响结果。

## 做成组件以后（B9b、B9c）
- `keainie component install gstreamer`：下载 157 MB（核对 sha256），`pkgutil --expand-full` 解开，
  `ditto --arch x86_64` 合并 9 个子包、只留 x86_64（不到 1 秒），装好后 177 MB；再用组件里的 gst-inspect
  （x86_64，在 Rosetta 下跑，在进程里扫）建插件索引。本机从下载到装完 60 秒，重复运行立即返回。
- 都是 macOS 自带的工具（pkgutil、ditto），不需要 Xcode 命令行工具。x86_64 的库本来就没签名，Rosetta 下不需要。
- 索引里记着插件的绝对路径，所以在组件的最终位置建。建好以后 Wine 直接用，不会重建：
  第一次放视频从 25 秒变成 1 秒。
- 运行时有 winegstreamer（`features.gstreamer`）又装了组件时，启动程序自动设 `DYLD_FALLBACK_LIBRARY_PATH`
  （组件的 lib，加上系统默认的 /usr/local/lib:/usr/lib）、`GST_PLUGIN_SYSTEM_PATH_1_0`、`GST_REGISTRY_1_0`、
  `GST_PLUGIN_SCANNER_1_0`。
- 用官方构建（wine-stable-11.0_1）复测，环境里不手动设任何变量：MP4、WMV，64/32 位各 3 次，12/12 通过，每次约 1 秒。

## Keainie Wine 带上 winegstreamer（B9a）
- `scripts/build-wine.sh` 下载钉死版本的 GStreamer 运行时包和 devel 包（devel 包的子包是 pbzx 压缩，只能用
  `pkgutil --expand-full` 整个解开，约 5 GB，8 秒，用完就删），只取 glib、gstreamer 的头文件和 x86_64 的库来链接；
  配置时 `--with-gstreamer`。winegstreamer.so 按 `@rpath/libgstreamer-1.0.0.dylib` 链接，rpath 只有
  `@loader_path/` 和 `@loader_path/../../`（不加 /Library/Frameworks/GStreamer.framework，免得用户自己装的另一个版本
  和组件里的插件混用），运行时靠 keainie 设的 `DYLD_FALLBACK_LIBRARY_PATH` 找到组件。GStreamer 的库不打包进 Keainie Wine。
- 构建脚本加了配置记号（CrossOver、GStreamer 版本、i386 SSE、最低系统），参数变了自动重新配置。
- 本机构建（winegstreamer 之外的部分沿用之前的构建）实测，环境里不手动设变量：

| 文件 | 64 位 | 32 位 |
|---|---|---|
| H.264 + AAC（MP4） | 5/5 | 5/5 |
| WMV2 + WMA2 | 5/5 | 20/20 |

  官方 Wine 11.0 上 32 位 WMV 的偶发崩溃，在 Keainie Wine 上 20 次都没有出现。D3D9、D3D11、网页控件、.NET、bgfx 照常。
- CI（wine.yml）缓存这两个安装包（约 970 MB），键是构建脚本里的 GST_ 那几行。

## k3 发布包复测（2026-12-11）

`wine-cx26.3.0-k3`（CI 构建，78,953,480 字节，sha256 `107dcd63…f958f5`，最低 macOS 15.0，包里没有 dylib）钉成默认：

- `runtime install`：6 秒；`features.gstreamer` 为 true；`doctor` 的 `media` 为 ok。下载包装好后删掉（缓存为空）。
- 冒烟测试（scripts/smoke.sh）全过；D3D11 离屏 64 位 11906、32 位 11403 fps（k2：11883、11579），没有变化。
- MP4、WMV × 64/32 位 × 3 次全过；32 位 WMV 再连跑 12 次也全过。
- 暂时移走 GStreamer 组件：`doctor` 的 `media` 变为建议安装；解码返回 0xc00d36bb（不支持的格式），1 秒内正常退出，之后运行别的程序照常。

## 方案（ADR 0027）
1. Keainie Wine 构建时带上 winegstreamer（本机已验证；CI 发布 k3）。
2. `keainie component install gstreamer`（已完成）。
3. 启动程序时自动设环境变量，`doctor` 加 `media` 检查（已完成，官方构建已经能用）。
4. 用 Keainie Wine 复测，32 位 WMV 的偶发崩溃要查清楚。
