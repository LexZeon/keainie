# 0067 GStreamer 的法律说明，和 libintl、glib 加载几份的实测

- 日期：2026-12-11
- 状态：已采纳（自主决定；B54，顾问 3d）

## 背景
GStreamer 组件（ADR 0027）在 LEGAL.md 里没有单独的说明。顾问提了三点：写明我们不分发、子包清单（不要 GPL 的）；
codecs-restricted、libav 里可能有受专利限制的解码器，只在明确安装时装，doctor 只提示；用 DYLD_PRINT_LIBRARIES
确认 libintl、glib 只加载一份。

## 实测（M2 Max，运行时 k5，GStreamer 1.28.9 组件）
- 方法：新建环境，`DYLD_PRINT_LIBRARIES=1 keainie run <环境> media-probe-x86_64.exe t.mp4 30`（H.264 + AAC），
  再用 32 位探针放 t.wmv（WMV2 + WMA2），都是 `RESULT ok`；日志里的 dyld 行按进程分开统计。
  注意不能在前面套 `/usr/bin/timeout`：它受 SIP 保护，会把 DYLD_ 开头的变量去掉（第一次就是这样什么都没打出来）。
- 加载了 GStreamer 的那个进程（64 位、32 位一样）：
  - glib、gobject、gstreamer 各一份，都来自组件。
  - libintl 两份：运行时 lib 里的（install name `libintl.dylib`，兼容版本 13，给 gnutls、idn2、p11-kit 用）和组件里的
    （`@rpath/libintl.8.dylib`，兼容版本 10，给 glib 用）。版本不同，本来就不能合成一份。
  - libz、libbz2 也是运行时、组件、系统各一份；libiconv 运行时和系统各一份。
- `otool -hv` 检查运行时 lib、Wine 的 x86_64-unix、组件的 lib 和插件，共 571 个文件，全部是 TWOLEVEL（两级命名空间），
  没有 flat namespace 的：每个库只绑定自己链接的那一份，几份同名库互不干扰。

## 决定
1. LEGAL.md 加「GStreamer 组件」一节：不分发；子包清单，不要 codecs-gpl 系列；可能受专利限制的解码器只在明确安装时装；
   加载方式和上面的实测结论。
2. 保持现状：`keainie open`、`env create` 不自动装 GStreamer，只有 `keainie component install gstreamer`（或 MCP 的 component_install）装。
3. doctor 的 `media` 项仍由 agent 修（下载官方包、不要密码、没有许可协议要点），但 `fix.note` 加一句「里面有 H.264、AAC、WMV
   这类在部分国家和地区可能受专利限制的解码器，装之前告诉用户」；AGENTS.md 同步。不改成 `fix.by: user`：那会让 agent 停下来等，
   而用户已经允许下载组件；告诉用户就够了。
4. 几份 libintl、libz 不去合并：版本不同，两级命名空间下没有冲突；合并要改运行时或组件的库，收益小、风险大。
   以后换 GStreamer 或运行时的依赖库时（B6），用上面的方法重测，并确认仍然没有 flat namespace 的库。
