# 版权与法律边界

Keainie 的目标是「能跑 Windows 游戏，但没有版权冲突」。做法是**兼容层**：不装微软的 Windows，
用开源、净室实现的 Windows 接口（Wine）在 Mac 上直接运行 Windows 程序。下面是所有贡献者
（包括 agent）必须遵守的规则。

## 仓库里能放什么

- 只放本项目自己写的代码和文档，统一用 MIT 许可证。
- 例外：`patches/wine/` 里对 Wine 源码的补丁、`patches/dxmt/` 里对 DXMT 源码（v0.81 起为 LGPL）的补丁，改的都是 LGPL 代码，按 **LGPL-2.1-or-later** 发布。`tools/wdfldr-observe/` 是照 Wine 模块写的开发工具（准备以后提交给 Wine），`tools/kmodlist-probe/` 是配合补丁 0008 的探针驱动，都按 LGPL-2.1-or-later 发布。
- 例外：`base/`（自己写的底座，[ADR 0119](adr/0119-own-base.md)）按 **LGPL-2.1-or-later** 发布：它要对上 Wine 的内部接口，
  写的时候读了 Wine 的源码。它有自己的 Cargo 工作区，和 MIT 的 `crates/` 不互相引用代码。
  里面的 `base/d3d12/`（自己写的 D3D12 → Metal）照公开文档和真 Windows 的实测写，每个文件头标着 MIT，编好以后随 Keainie.app 发（ADR 0315），也随底座的包发（ADR 0407）；和别人的组件接头的地方照它们开源的接口：
  DXMT 的两个接口编号（显卡的、NVIDIA 扩展开关的）和显示器后面那一格（为了和它的 D3D11 并存）、Wine 装「另一半在 Mac 上」的库的办法，只用了接口，没抄实现；
  静态带进去的 mingw-w64、winpthreads、GCC 运行库的许可证原文在 `base/d3d12/licenses/`，进 App 的第三方许可证清单。没做的接口的桩从 mingw-w64 的头文件生成，不进仓库。
  老字节码（着色器模型 4、5）每条指令的意思照微软公开的 D3D11.3 功能规格，编码从 fxc 官方选项（`/Fc /No`）打出来的对照表量出来，没看微软不公开发布的字节码头文件，也没看任何翻译器的源码；
  曲面细分怎么切照同一份规格的文字说明，和真 Windows 上倒出来的切点逐个推，没看微软公开的参考代码（`tessellator.hpp`、`tessellator.cpp`）；
  控制流的写法用了论文 Ramsey, *Beyond Relooper*（ICFP 2022）里的支配树，代码自己写。鸣谢 mingw-w64 和这篇论文的作者。
- 自建 DXMT 的发布包（`scripts/build-dxmt.sh`）里除了 DXMT（LGPL），还有静态链接的 LLVM（Apache-2.0 WITH LLVM-exception）和
  DXMT 源码自带的 DXBCParser（微软以 MIT 许可开源的代码，不是 Windows 的系统文件）。许可证全文随包附上，发布页附带对应的源码包。
- Rust 依赖只允许 MIT、Apache-2.0、BSD、ISC、Zlib、Unicode-3.0 许可证，由 `cargo deny check` 在 CI 里强制检查（见 `deny.toml`；同时查来源、RustSec 安全公告和被撤回的版本，ADR 0071）。
- 公开仓库的 Actions 产物也算分发：Wine、DXMT 的构建产物里带着对应源码包，和发布页一样（ADR 0071）。

## 仓库里绝对不能放什么

- 微软的任何文件：ISO、DLL、驱动、字体、图标、安装程序、运行库（vcredist、DirectX 运行库等）。
- 任何产品密钥，包括微软公开的通用安装密钥。
- 第三方项目的代码（UTM、Whisky、CrossOver、dockur 等）。可以读公开文档学思路，代码自己写。
- Wine、DXMT、DXVK、MoltenVK 等第三方组件的二进制。它们由安装命令在用户机器上从各自官方渠道下载，钉死版本和校验和。
- 第三方源码包（包括 CrossOver 源码）。构建脚本在构建时从官方地址下载，核对 sha256。

## Keainie 自建的 Wine

上游 Wine 和它的 macOS 构建（比如社区维护的 Gcenx 构建）缺 DXMT 需要的接口和 msync，所以 Keainie 用 CodeWeavers 公开发布的 CrossOver LGPL 源码
（`media.codeweavers.com/pub/crossover/source/`）加上 `patches/wine/` 的补丁，自己构建 Wine 运行时（`scripts/build-wine.sh`）。

- 只用源码包里的开源部分（Wine 和它的开源依赖），不碰 CrossOver 应用本身和它的闭源部分，也不使用 CrossOver 商标。
  现状（如实写明，2026-12-11 对 k6 实测）：k6 及以前发布的运行时里，用户看得见的地方还残留上游的 CrossOver、CodeWeavers 字样：
  内置浏览器的标题、Windows 卸载列表里的「CrossOver HTML engine」、崩溃对话框里指向 CodeWeavers 的链接，以及 Mac 上程序名没覆盖时的进程名
  「CrossOver-Hosted Application」。`wine --version`（打印 `wine-11.0`）和 DLL 的版本资源里没有。补丁 0009（B62，ADR 0096）把这些换成中性说法，
  从 k7（2026-12-12 用正式包核对过，ADR 0124）起生效，现在的默认运行时 k9 也一样；源码和字体作者的署名、文件关联的兼容键名（CrossOverFallback）照原样保留。
- 发布构建好的运行时时，同时提供完整的对应源码：钉死的源码包地址和 sha256、全部补丁、构建脚本、依赖库的版本和源码出处，
  满足 LGPL 的要求。构建在公开的 CI 里完成，可以复现。发布页同时附上构建用的那个源码包。
- 发布包里不带第三方依赖库（gnutls、freetype、MoltenVK 等），安装时从钉死的 Gcenx 构建复制到用户本机，
  我们不重新分发它们（[ADR 0012](adr/0012-release-wine-without-third-party-libs.md)）。

## 底座运行时的发布包（`keainie-base-*`）

- 和上面的 Wine 运行时不同，这个包一包齐全：借来的 Wine 从 CrossOver 的 LGPL 源码编，gnutls、gmp、nettle、libtasn1（LGPL）、freetype、libpng、SDL2 从官方源码编（`base/deps.sh`，没有改过），
  DXMT 是我们打过补丁的那份。新版 OpenGL 是 Mesa（MIT 为主，含 kosmickrisp 驱动）打过 `patches/mesa/` 的那份，许可证是包里的 `MESA-LICENSE.rst`（ADR 0329）。许可证在包里的 `share/doc/keainie-base/`，每样从哪来写在 `SOURCE.txt`。
- 对应源码全放在同一个发布页上：CrossOver 源码包、七个依赖库的源码包、DXMT 的源码；补丁和构建脚本在 `SOURCE.txt` 写的那个提交里，发布页的标签就指着它。
- 附件（发布页 `wine-addons-1`）是 WineHQ 官方的 Wine Mono（MIT、LGPL、少量带例外的 GPL）和 Wine Gecko（MPL），一个字节不改，源码包放在同一页。
- 都由 `.github/workflows/base-release.yml` 从官方地址取来、核对摘要、建成草稿，再由维护者公开。

## 底座的 WebView2 接口试验（[ADR 0351](adr/0351-webview2.md)）

微软公开的 WebView2 SDK 接口采用 BSD 三条款许可。只从提供的 WebView2.idl 提取用到的接口号和方法声明，
用 WebView2.h 对次序。[版权声明和许可全文](../base/dlls/webview/LICENSE.txt)随接口定义保留，打包时另放进
`share/doc/keainie-base/licenses/WebView2-SDK.txt`。不放 SDK 原件、微软的加载器、浏览器或运行时。
DLL 的实现由项目自己写，网页用系统的 WebKit 公开接口。

## 自己写的 H.264 解码器（`base/media`，[ADR 0316](adr/0316-own-h264-decoder.md)）

- 里面没有解码算法：码流怎么切、哪一幅先放是我们照公开的 H.264 规范写的，解画面调用 macOS 自带的 VideoToolbox（公开接口），用的是系统里的解码器。
  所以它随 App 发，不像下面的 GStreamer 要用户另装。
- Windows 那一侧的接口照微软公开的文档和真 Windows 的实测写（`tools/media-probe/h264.cpp`），不看微软的实现。Wine 的那一份（LGPL）只在找「背景为什么是黑的」时读过、改过一份来试，
  那份没留，这里的代码是另写的，行为以真 Windows 的答案为准。
- `msmpeg2vdec.dll` 和 D3D12 的两个 dll 一样，静态带了 mingw-w64、GCC 的运行库，许可证原文随 App 附着（`scripts/third-party-licenses.sh`）。
- 底座运行时里的 `icu.dll`、`icuin.dll` 和它们的数据（`base/icu/build.sh`）从 ICU 的官方源码编，没有改过，许可证是 Unicode-3.0（上面 Rust 依赖也允许的那一种），
  原文随包放着；静态带了 mingw-w64、GCC 的运行库，同上。导出哪些名字是问真 Windows 有没有问来的（`tools/nt-answers/icunames.c`），不看 Windows 的文件里面。
- 语言标签里旧号换新号的几张表（补丁 1008 的 `language.c`）从 IANA 的语言子标签登记表（Language Subtag Registry，RFC 5646，公开的事实数据）机械取出，
  只留真 Windows 也照办的那些（`tools/nt-answers/twenty/langs.cpp`）。鸣谢 IANA 和 IETF 的编者。
- 底座放进 C 盘的 hosts、services、protocol、networks 四份文本（`base/crates/nt/src/etc/`）是自己写的，端口号和协议号照 IANA 公开的登记表
  （Service Name and Transport Protocol Port Number Registry、Protocol Numbers），没有抄 Windows 里那几份的说明文字。
- NTLM 和 Negotiate（补丁 1062）照微软公开的规格 [MS-NLMP]、[MS-SPNG] 和 IETF 的 RFC 4178、RFC 2744 写，回声（补丁 1063、`base/crates/host/src/echo.rs`）照 RFC 792、1071、4443 写；
  没写死的照真 Windows 的答案。鸣谢这几份规格的编者。
- 性能计数器的名字（补丁 1044）、WMI 的类名和属性名（补丁 1046）是程序照着要的标识，名单和类型问的是公开接口在真 Windows 上的答案；
  微软写的说明文字不收，给空的。
- 终端里看不到提示符那几件，读过 Clink（GPL-3.0）和 ConEmu（BSD-3-Clause）公开的源码，只用来弄清它们等的是哪个系统函数，没有抄一行；
  cmd、`dir`、打字编辑的规矩全从真 Windows 的答案来（`docs/research/cmdline.md`）。不看微软公开的终端源码。鸣谢 Martin Ridgers、Christopher Antos、Maximus5。
- 日历和写日期两个系统类（补丁 1009）的时区名字，运行时从自带的 ICU 问（Unicode-3.0，数据来自 CLDR 和 IANA 时区库）；乌姆古拉历哪个月二十九天、哪个月三十天
  是沙特官方颁布的公开事实，拿自己写的考题在真 Windows 上一天一天问来核对（`tools/nt-answers/twenty/cal.cpp`）。
- 仓库里的小视频是自己用 ffmpeg 的测试图编的。国际电联的一致性测试流只在开发的机器上下载、测完就删，不进仓库、不分发。
- 同一个文件夹里的 AAC 解码器（`msauddecmft.dll`，64 位、32 位各一份）也一样：里面没有解码算法，帧头和配置串照公开的 ISO/IEC 14496-3、13818-7 拆，
  声音交给 macOS 自带的 AudioToolbox（公开接口）解。接口照微软公开的文档和真 Windows 的实测写（`tools/media-probe/aac.cpp`）。小声音是自己算出来的正弦波、扫频这些，拿 ffmpeg 和 macOS 的 afconvert 编的。

## 表情和系统图标字体（底座）

- 顶「Segoe UI Emoji」的是这台 Mac 自己的 Apple Color Emoji，「Segoe UI Symbol」用 Apple Symbols：只在本机读，新建环境时在字体文件夹里摆一个链接，
  不拷进仓库、不随 App 分发。
- 程序照名字开 `msyh.ttc`、`segoeui.ttf` 这些文件时，底座在用户自己的 Mac 上现拼一份：字形是这台 Mac 自己的字体，名字和行高写成 Windows 那个字体的，
  原字体的版权和许可说明留着。只放在这台 Mac 的环境文件夹里，不进仓库、不随包发，也没有微软字体的任何字形（[报告](research/font-files.md)）。
- 「Segoe MDL2 Assets」「Segoe Fluent Icons」由自己画的「Keainie Icons」（`base/crates/host/src/fonts/icons.ttf`，LGPL-2.1-or-later）顶。码点是什么意思照微软公开的图标列表，
  图自己画，没描、没转换微软的字形；还没画的先放一个小圆点。源文件和生成脚本在 `tools/icon-font/`，生成要用 fonttools（MIT）和 skia-pathops（BSD-3-Clause），只在重做字体时要，不分发。

## GStreamer 组件（视频和音频解码）

游戏的过场动画、视频要靠 Wine 的 winegstreamer 和 GStreamer（[ADR 0027](adr/0027-gstreamer-component.md)）。

- 我们不分发 GStreamer：仓库和 Keainie Wine 的发布包里都没有它。用户运行 `keainie component install gstreamer` 时，
  在用户机器上从 GStreamer 官网下载钉死版本的 macOS 安装包，核对 sha256，用系统的 `pkgutil` 解开到 `~/.keainie/components/`。
- 只取这些子包（`crates/keainie-wine/src/gstreamer.rs` 的 `SUBPACKAGES`）：base-system、base-crypto、core、system、playback、
  codecs、codecs-restricted、libav、effects。不要 GPL 的 codecs-gpl、codecs-gpl-restricted。
- codecs-restricted 和 libav（FFmpeg 的解码器，LGPL）里有 H.264、AAC、WMV 这类在部分国家和地区可能受专利限制的解码器。
  所以只在明确安装时才装：`keainie open`、`env create` 都不会自动装；`doctor` 只提示可以装，提示里写明这一点，
  agent 装之前要告诉用户。
- Keainie Wine 的 winegstreamer 按 `@rpath` 找 GStreamer 的库（不指向 `/Library` 里用户自己装的 GStreamer），
  启动时用 `DYLD_FALLBACK_LIBRARY_PATH` 指向组件。运行时（gnutls 用）和 GStreamer（glib 用）各带一份版本不同的 libintl，
  所有库都用两级命名空间，各用各的；glib 只有 GStreamer 那一份（实测见 [ADR 0067](adr/0067-gstreamer-legal-and-dylibs.md)）。

## 净室规则

- 只依据公开文档（微软官方文档、规范）和程序可观察的外部行为来实现。
- 不看、不引用微软泄露的源码；不把反编译、反汇编得到的代码搬进仓库。
- 只用于互操作：让用户合法拥有的软件能在 Mac 上运行。
- 显卡逆向（给开源驱动贡献）和底座各有更细的规矩：[reverse-engineering-policy.md](reverse-engineering-policy.md)。

## 不做的事

- **不做反作弊绕过**。它违反美国 DMCA 第 1201 条的反规避条款，也违反游戏的用户协议。带内核级反作弊的网游明确标为「不支持」。
- 不碰破解、盗版。游戏必须是用户自己合法拥有的。
- 不做光盘防拷贝（SafeDisc、SecuROM……）和 DRM 的绕过，不提供、不推荐免 CD 补丁。认出防拷贝时只提示「可能启动不了」（ADR 0074）。
- 不打包、不自动下载 Apple 的 D3DMetal（Game Porting Toolkit）。它不开源，许可证有限制，只能使用用户自己指定的、已经装好的那一份。

## 名字和商标

- 产品名是 Keainie（可爱捏），不使用「Windows」。
- 「Windows」「DirectX」「Direct3D」是微软的商标，只在描述用途时出现（例如「运行 Windows 游戏」）。

## 可选的虚拟机

可选的 QEMU 虚拟机运行的是微软的 Windows 本身，需要用户自己有合法的 Windows 许可证。
Keainie 只提供管理工具，不提供 Windows、密钥或激活手段。
