# 状态

## 顾问消息

只留最近 3 条，更早的在 git 历史里（93eeb1e 的 STATUS.md）。

- 最后处理到的顾问事件：2026-12-12 13:38 左右：坏重定位表的线索，已出题、改好（ADR 0126）；32 位的答案要单独存，记进 nt-answers.md。
- 再之前：同一天 12:52 左右：ADR 0122 只对带 DYNAMICBASE 的文件成立，已出题、改好（ADR 0125）；
  13:15 左右建议 B110 提前，用户已在主会话里确认；13:24 左右让先查清 bgfx 为什么低两成：是取数脚本的错，已更正（ADR 0124）。
- 再之前：同一天 12:40 左右对 B109 的意见：桌面版 Windows 11 的答案和 2025 一样；没有公开文档的调用不算分、门禁按题比（ADR 0123）；
  探针不读标着「保留」的字段；没跑完、答案文件不在都要失败。都做了；「NtQuerySection 没公开」核实后不对，它有页面。
- 再之前：同一天 12:35 左右对 B108 的意见：Mach9「64 位慢在翻译后的代码」证据不够，已收回（ec4065a）；
  「省桥对帧率帮助小」限定在系统调用和 wineserver 请求；做深的顺序按次数 × 耗时排；真实软件的样本先用本机已有的。B110 要不要提前等用户点头。

## 等用户

- 不急：要不要加入 Apple Developer Program（2027 年中之前定；Keainie.app 要发给别人用时需要它签名和公证，B50b）；可选：去 DXMT 的 Discord 报告帧延迟 bug；可选：要不要把 Steam 游戏加进 Mac 版 Steam 的库（B50f，改 shortcuts.vdf）；可选：要不要开 Dependabot 自动提 PR 更新 action 版本（B74）。
- GitHub 往来：issue #1，最后读到的评论：无。

## 当前

- 主攻：从零写自己的底座（用户 2026-12-12 定），进度和下一条命令在 [攻坚手册](docs/base-handbook.md)。3 轮底座配 1 轮主线。
- 帮手：DeepSeek（用户同意使用，用量不限，密钥只在本机钥匙串里）。只发仓库里公开的东西，用来给已公开的代码挑错、整理日志、起草测试样例；
  底座的实现和「Windows 怎么做」不交给它，交回来的当没审过的草稿。第一次试：给 `base/crates/pe` 挑错，约 7 分钟，4 条都属实但只影响 32 位编译，已禁止 32 位编译。
- 主线轮下一项：B110（32 位画图提速），然后 B95（中文候选窗口）（用户 2026-12-12 确认）。默认运行时已是 k7（ADR 0124）。

## 决定和进展（每个决定一行，新的在下面）

| 日期 | 内容 | 记录 |
|---|---|---|
| 2026-12-11 | 兼容层为主线，虚拟机可选，自写 VMM 暂停 | [ADR 0001](docs/adr/0001-compat-layer-main-line.md) |
| 2026-12-11 | 从 CrossOver 26.3.0 LGPL 源码自建 Wine | [ADR 0002](docs/adr/0002-self-built-wine-from-crossover-source.md)，3921e7a |
| 2026-12-11 | `WINEDLLPATH_PREPEND` 补丁，按环境启用 DXMT | [ADR 0003](docs/adr/0003-dllpath-prepend-for-per-env-dxmt.md)，3921e7a |
| 2026-12-11 | 图形后端 `auto` 优先 DXMT | [ADR 0004](docs/adr/0004-auto-graphics-prefers-dxmt.md)，3921e7a |
| 2026-12-11 | 启动时默认禁用 Mono/Gecko，防止自动更新卡住 | [ADR 0005](docs/adr/0005-disable-mono-gecko-at-launch.md)，3921e7a |
| 2026-12-11 | 顾问往来改走 GitHub issue | [ADR 0006](docs/adr/0006-advisor-channel-github.md) |
| 2026-12-11 | 自主循环的工作文件 | [ADR 0007](docs/adr/0007-loop-process-files.md) |
| 2026-12-11 | D3D9 暂时留在 wined3d（实测 SM3.0，约 3000 fps；官方 Wine 32 位偶发启动崩溃） | [ADR 0008](docs/adr/0008-d3d9-stays-on-wined3d.md) |
| 2026-12-11 | 环境设置按版本补齐，第一版关掉崩溃对话框（崩溃后 1～2 秒返回，原来一直卡住） | [ADR 0009](docs/adr/0009-versioned-prefix-settings-no-crash-dialog.md) |
| 2026-12-11 | 性能对比用离屏吞吐量（DXMT 64 位约 11800、32 位约 11300 fps），出图帧率受 macOS 限在约 120，只作参考 | [ADR 0010](docs/adr/0010-offscreen-throughput-for-perf-comparisons.md) |
| 2026-12-11 | Wine 补丁 0002：msync 跟随正在运行的 wineserver（不一致时原来退出码 1，现在 4 种组合全部正常；A/B 无变慢） | [ADR 0011](docs/adr/0011-msync-follows-running-wineserver.md) |
| 2026-12-11 | 预编译 Keainie Wine 不带第三方依赖库，安装时从官方构建复制；发布页附 CrossOver 源码包 | [ADR 0012](docs/adr/0012-release-wine-without-third-party-libs.md) |
| 2026-12-11 | msync 保持默认（实测比 wineserver 快 4.5～105 倍）；B2 验证后 Keainie Wine 设为默认运行时 | [ADR 0013](docs/adr/0013-msync-default-measured.md) |
| 2026-12-11 | Rosetta 之后：macOS 28 之前留在 x86_64，同时为原生 ARM64 做准备；要不要申请苹果的 entitlement 交给用户决定 | [ADR 0014](docs/adr/0014-post-rosetta-strategy.md) |
| 2026-12-11 | 运行时带齐 Mono 和 Gecko 时就启用；旧环境补跑 wineboot -u；env create 等后台进程退出 | [ADR 0015](docs/adr/0015-enable-mono-gecko.md) |
| 2026-12-11 | 预编译 Keainie Wine（wine-cx26.3.0-k1）钉进 pins 并设为默认；env create 不指定时用默认运行时 | [ADR 0016](docs/adr/0016-keainie-wine-default.md) |
| 2026-12-11 | bgfx 作为真实引擎标准测试；32 位 x87 慢 8 倍记为 Rosetta 限制（B21）；DXMT 窗口出图重负载减半，B16 上调 | [ADR 0017](docs/adr/0017-bgfx-benchmark.md) |
| 2026-12-11 | DXMT 窗口吞吐量减半的根因是帧延迟 0 被当成 0 帧；补丁 patches/dxmt/0001，DXMT 改为在 CI 上自建（B22） | [ADR 0018](docs/adr/0018-build-dxmt-in-ci.md) |
| 2026-12-11 | 本机构建 DXMT（scripts/build-dxmt.sh），补丁实测窗口重负载 50 → 94 fps；发布仍走 CI；最低 macOS 15.0 | [ADR 0019](docs/adr/0019-local-dxmt-build.md) |
| 2026-12-11 | DXMT 的 CI（dxmt.yml）用自己的 Keainie Wine 发布版加 26 秒编出的最小开发包，不用别人的 Wine 二进制 | [ADR 0020](docs/adr/0020-wine-devkit-for-dxmt.md) |
| 2026-12-11 | 默认 DXMT 组件换成 Keainie 版（dxmt-v0.81-k1，CI 构建发布）；CI 包实测窗口 56 → 98 fps，32 位 25 → 41；已装官方版的继续能用 | [ADR 0021](docs/adr/0021-keainie-dxmt-default.md) |
| 2026-12-11 | 最低系统版本定为 macOS 15：Keainie Wine 和 DXMT 实际都要求 15.0，doctor 原来写 13；build-wine.sh 编译链接都带上 15.0 | [ADR 0022](docs/adr/0022-min-macos-15.md) |
| 2026-12-11 | Keainie Wine 的 32 位部分改用 SSE 做浮点运算：d3dx9 矩阵运算快 200～380 倍，msvcrt 数学函数快 9～25 倍，结果一致；随 k2 发布 | [ADR 0023](docs/adr/0023-wine-i386-sse-math.md) |
| 2026-12-11 | Keainie Wine k2 发布并设为默认（32 位 SSE 浮点、最低 macOS 15.0、SOURCE.txt 修好）；已有环境不自动换，doctor 的 runtime-current 列出来；env set 换运行时前先等旧 wineserver 退出 | [ADR 0023](docs/adr/0023-wine-i386-sse-math.md) |
| 2026-12-11 | 删除环境（env delete）先停掉里面的程序，再移到废纸篓，不直接删；运行时不可用时要 --force。env set 可以换运行时 | [ADR 0024](docs/adr/0024-env-delete-to-trash.md) |
| 2026-12-11 | 默认继续向程序声明 AVX（要求 AVX 的游戏才能启动）；新增 env set --avx on/off。实测 Rosetta 下 AVX 代码比 SSE 慢，FFmpeg x264 编码关掉声明快 38% | [ADR 0025](docs/adr/0025-rosetta-avx-switch.md) |
| 2026-12-11 | 新环境默认不向程序声明 AVX：.NET 10 实测声明后标量浮点慢 44%、Vector<T> 慢 48%，不声明时接近原生 arm64；要求 AVX 的程序用 --avx on；已有环境不改 | [ADR 0026](docs/adr/0026-avx-off-by-default.md) |
| 2026-12-11 | 音视频解码用 GStreamer 官方 macOS 包做组件（pkgutil 解开，不装进 /Library，不要密码）；可行性已实测：MP4(H.264/AAC)、WMV 在 64/32 位都能解码 | [ADR 0027](docs/adr/0027-gstreamer-component.md) |
| 2026-12-11 | GStreamer 组件做好：component install gstreamer（60 秒装完，预建插件索引）；启动时自动设环境变量；doctor 加 media 检查 | [ADR 0027](docs/adr/0027-gstreamer-component.md) |
| 2026-12-11 | Keainie Wine 带上 winegstreamer（链接 GStreamer 1.28.9 官方包，不打包它的库，不加系统框架的 rpath）；下载包装好后就删，加 cache clean | [ADR 0027](docs/adr/0027-gstreamer-component.md)、[0028](docs/adr/0028-download-cache.md) |
| 2026-12-11 | B20 查清：wineboot --init 在新环境上会再起一个 services.exe，两个服务管理器让 RPC 服务启动超时 40 秒；改用不带参数的 wineboot，env create 14～16 秒 → 约 7 秒 | [ADR 0029](docs/adr/0029-plain-wineboot-init.md) |
| 2026-12-11 | B16：原生 Metal 测速程序（tools/metal-present）在 280 Hz 主屏上也只有 120 fps，垂直同步、display link、盖满屏幕都一样；上限在 macOS 合成器，不改 DXMT；前台/原生全屏等手动验证 | [ADR 0030](docs/adr/0030-present-cap-is-macos.md) |
| 2026-12-11 | Keainie Wine k3 发布并设为默认（带 winegstreamer）：装好 6 秒，冒烟测试全过，MP4/WMV 64/32 位全过，32 位 WMV 15/15；已有环境不自动换 | [ADR 0027](docs/adr/0027-gstreamer-component.md) |
| 2026-12-11 | B30 Steam 可行性：Valve 官方安装器静默装 2 秒、自更新 30 秒正常；登录窗口（CEF）全黑，GPU 路径在 DXMT 上建不了交换链；记下 B31～B34 | [ADR 0032](docs/adr/0032-steam-feasibility.md) |
| 2026-12-11 | B34 新环境 DPI 跟着 Retina 设成 192：窗口和字和 Mac 上一样大（以前只有一半），D3D 帧率不变；旧环境不自动改，doctor 提示，`env set --dpi` | [ADR 0033](docs/adr/0033-retina-dpi.md) |
| 2026-12-11 | B11 CI 冒烟测试在 GitHub 的虚拟机上卡死（25 分钟步骤超时也没结束它，可能整台虚拟机卡住）：改成每个阶段一步、图形探针只在手动运行时跑 | [ADR 0031](docs/adr/0031-ci-smoke.md) |
| 2026-12-11 | B11 分阶段后 CI 冒烟测试通过（必过的探针，运行 48788257589，全程不到 4 分钟）；图形探针另记 B37 | [ADR 0031](docs/adr/0031-ci-smoke.md) |
| 2026-12-11 | B35 新建环境时 Retina、关崩溃对话框、DPI 三次注册表写入合成一次 `reg import`：`env create` 7.74～7.77 → 6.82～6.91 秒 | [ADR 0033](docs/adr/0033-retina-dpi.md) |
| 2026-12-11 | B32 `keainie run` 认出同名新进程接手（程序以非零退出码结束、同一环境里有同名新进程，比如 Steam 更新后重启），等它结束、返回成功；普通失败照样报错 | [ADR 0034](docs/adr/0034-run-follows-restart.md) |
| 2026-12-11 | B37 确认：CI 上跑图形探针会让 GitHub 的 macOS 运行器失联（“lost communication with the server”），CI 不跑图形探针；必过的探针（含重启探针）在 CI 上连续通过 | [ADR 0031](docs/adr/0031-ci-smoke.md) |
| 2026-12-11 | B31 Steam 黑窗口查明：Chromium 的 GPU 进程跨进程往浏览器进程的窗口上画（交换链、GetDC），Wine 的 Mac 驱动不支持；临时让 kernelbase 给 steamwebhelper 加 `--in-process-gpu`，GPU 和软件模式下登录窗口都正常显示。决定做成 Keainie Wine 补丁，名单放注册表，随 k4 发布（B39） | [ADR 0035](docs/adr/0035-chromium-in-process-gpu.md) |
| 2026-12-11 | B39 第一部分：Wine 补丁 0003（注册表 `HKCU\Software\Keainie\InProcessGpu` 列出的 Chromium 程序，浏览器进程加 `--in-process-gpu`）和环境设置第 3 版（默认名单 steamwebhelper.exe）。用补丁编译的 kernelbase 经 `keainie run` 实测：登录窗口正常显示，值改成 0 又不显示；新旧环境都带上名单。随 k4 发布 | [ADR 0035](docs/adr/0035-chromium-in-process-gpu.md) |
| 2026-12-11 | B33 重新估计：用户名 crossover 写死在 advapi32 和 shell32 两处，直接改名会让已有环境的存档找不到，要按环境设、还要防换运行时，工作量 1 → 3，不进 k4。k4 只带 Steam 的修复（补丁 0003），推标签在 CI 上构建发布 | [ADR 0035](docs/adr/0035-chromium-in-process-gpu.md) |
| 2026-12-11 | B36 Wine 的 Retina 模式不看屏幕、一律按 2 倍画（源码确认），普通显示器上白白多画 4 倍像素：新环境按主屏缩放系数定 Retina 和 DPI，加 `env set --retina on|off`，doctor 按主屏提示。顺带修好新环境建好后马上运行的程序拿到旧屏幕大小（1280x720 → 2560x1440）：建完结束初始化会话，`env create` 6.82～6.91 → 7.12～7.30 秒 | [ADR 0036](docs/adr/0036-retina-follows-main-display.md) |
| 2026-12-11 | B40 一般的 CEF 程序：官方示例浏览器 cefclient（Chromium 156）不加参数、只关 GPU 时网页区域都是黑的，加 `--in-process-gpu` 正常，和 Steam 一样；`keainie run` 直接启动的写进 AGENTS.md（参数里加），`runtime list` 新增 `features.in_process_gpu`。k4 第一次构建没拿到 GitHub 的 macOS 运行器（容量不足），已重跑 | [ADR 0035](docs/adr/0035-chromium-in-process-gpu.md) |
| 2026-12-11 | B41 README「进度」和路线图跟上现状（AGENTS.md 以它为准，之前还写着 Steam、D3D9 未开始）；按路线图补了 B43（M5 虚拟桌面窗口）、B42（M6 MCP） | — |
| 2026-12-11 | B43 Windows 任务栏和开始菜单：Wine 的外壳要虚拟桌面，而虚拟桌面会把显示器合成一个、让程序以为分辨率真的变了（实测），所以不用；补丁 0004 让任务栏直接放在 Mac 桌面上（Dock 上方），`env set --shell on`，运行时不支持就报错（ADR 0037）。随 k5 发布；k4 第三次重跑已开始构建 | — |
| 2026-12-11 | B42 `keainie mcp`：本机 stdio 上的 MCP 服务端，每个工具调用 keainie 自己的 `--json` 子命令（行为和命令行一样），不做删环境的工具；`run` 在后台启动、约 2 秒返回。管道实测和官方 MCP inspector 都通过（ADR 0038）。接到 Claude 由用户本人配 | — |
| 2026-12-11 | B33 Windows 用户名：补丁 0005 让 advapi32、shell32 取 `KEAINIE_USERNAME`，新环境（运行时支持时）是 user，旧环境保持 crossover，换到不支持的运行时拒绝（ADR 0039）。64/32 位实测路径都对，建环境不变慢。随 k5 发布。顺带发现环境里的文稿等文件夹链到 Mac 的真实文件夹，记为 B45 | — |
| 2026-12-11 | B45 新环境的文稿、下载、音乐、图片、视频和桌面里的「My Mac Desktop」不再链到 Mac 上的真实文件夹，存档跟着环境走；旧环境不动；`z:` 保留，README 写明不是安全沙盒（ADR 0040）。顺带发现换到官方 Wine 会另建用户目录，记为 B46 | — |
| 2026-12-11 | B46 `env set --runtime` 换之前比较环境现在的用户目录（`ProfileImagePath`）和换过去后的名字，不一样就拒绝（官方 Wine 和 CrossOver 系之间）；`features.crossover_user`；doctor 的 runtime-current 不再建议这种环境换（ADR 0041） | — |
| 2026-12-11 | B47 D3D12：k3 带的 vkd3d + MoltenVK 能建出设备（功能级别 11_0）；DXMT 的 dxgi 挡住 d3d12，MoltenVK 缺管线统计查询导致崩溃；补丁 0006 补上，bgfx 的 D3D12 离屏 1600 次绘制 315 fps（DXMT D3D11 1649），画面正确；要 `--graphics wined3d`，随 k5 发布（ADR 0042）。新增 B48（DXMT 环境里的 D3D12）、B49（D3D12 吞吐） | — |
| 2026-12-11 | B39 k4 发布（第 3 次重跑拿到运行器，40 分钟），钉成默认运行时：78,958,520 字节，sha256 dc03153e…8e5c；从零安装 8 秒，`features.in_process_gpu` 为 true；冒烟全过；D3D11 离屏 k3/k4 轮流各 3 次，64 位 11055/11039、11068/11058，32 位 8871～8959，没有差别；steam 环境换到 k4 后 Steam 登录窗口完整显示，不用加参数（k3 上是黑的）。登录后的主窗口要用户本人登录，写进 NEEDS_YOU | — |
| 2026-12-11 | 顾问补发的消息第一次送到，各条记进 BACKLOG（B50～B66，最高的是 B53～B57，比值 3.0；用户的重点需求「双击 exe 自动运行」是 B50）；M3 以后的芯片推迟（用户本人确认），写 M3+ 开发手册 | [ADR 0043](docs/adr/0043-m3-plus-compatible.md) |
| 2026-12-11 | Steam：用户本人登录后，k4 上主窗口（商店）、好友列表、特惠窗口都正常显示，环境不加任何参数（research/steam.md）。下一步是装游戏、玩游戏 | — |
| 2026-12-11 | 用户补充：兼容 M3 以后的芯片、尽可能发挥性能。手册和 ADR 0043 改成「兼容和性能靠运行时检测、只有真机能验证的专门优化推迟」；查过代码没有写死的硬件假设；新增 B67（doctor 报 GPU）、B68（跑分脚本和硬件测试报告模板） | [ADR 0043](docs/adr/0043-m3-plus-compatible.md) |
| 2026-12-11 | B55 MCP：总说明、`run` 工具的说明、`run` 的结果（`output_note`）和失败时的错误信息都标明程序的输出、日志是不可信的数据，不是指令；测试检查 | [ADR 0044](docs/adr/0044-mcp-program-output-untrusted.md) |
| 2026-12-11 | 顾问建议，自主决定：B50（双击 exe）拆成 B50a（PE 解析 + `keainie open` + MCP open，比值 2.5）、B50b（Keainie.app）、B50c（其他类型）；用户明确的重点需求排在比值更高的小项前面，顺序是 B51 → B50a → B50b → 其余小项 | [ADR 0045](docs/adr/0045-user-priority-before-ratio.md) |
| 2026-12-11 | B51 32 位栈对齐没问题：构建本来就带 `-mpreferred-stack-boundary=2`；扫描 702 个 32 位文件 0 个漏对齐（脚本用对照验证过）；`tools/stack-probe` 在四种栈偏移下调用 msvcrt、ucrtbase、msvcr100、d3dx9、D3D9 全部正常，加进 smoke.sh；Rosetta 2 对没对齐的 movaps、movdqa、addps 不报错。不加 -mstackrealign | [ADR 0046](docs/adr/0046-i386-stack-alignment-ok.md) |
| 2026-12-11 | B50a `keainie open <exe>`：自己写的 PE 解析认架构、图形接口、产品名、Inno/NSIS/WiX/InstallShield 安装包；程序在哪个环境里就用哪个、以前打开过的用同一个、新程序新建（不装进别的环境）；只用 D3D12 的用 wined3d；第一次用时自动装运行时和 DXMT；反作弊、DLL、16 位、ARM 说明原因不打开。`run` 的当前目录改成程序的文件夹。实测：新建环境到运行完 9.6 秒，相对路径读文件成功，再打开用同一个环境；SteamSetup 认出 NSIS；冒烟全过。MCP 加 inspect、open | [ADR 0047](docs/adr/0047-keainie-open.md) |
| 2026-12-11 | 用户在本会话里同意显卡逆向这条线和加 CLAUDE.md：规矩写进 docs/reverse-engineering-policy.md（净室、只为互操作、不碰安全和 DRM、只用开源工具、排在主线之后），LEGAL.md 指向它；CLAUDE.md 只有一句话指向 AGENTS.md | [ADR 0048](docs/adr/0048-gpu-reverse-engineering-line.md) |
| 2026-12-11 | 落实顾问对 B50a 和逆向规矩的审查：卸载程序（uninstall、uninst、unins000）不再当成安装程序；`tools/wine-checks/inspect-runtime.sh` 对 k4 里 1415 个 exe 和 dll 跑 inspect，全部能解析、架构和目录一致，加进冒烟测试；SteamSetup（NSIS、Steam）、cefclient（x86_64、D3D11）核对正确。读了 Asahi 和 Mesa 的原文，逆向规矩收紧成只做黑盒，写明两家对贡献的要求 | [ADR 0049](docs/adr/0049-gpu-re-black-box-only.md) |
| 2026-12-11 | k5 设为默认运行时：从零冒烟全过（装 24 秒、建环境 15 秒）；能力全 true；D3D11 离屏和 k4 交替各 3 次没差别（64 位 -0.4%、32 位 -0.1%）；`--username`、任务栏、D3D12（1600 次绘制 366 fps）实测正常；D3D12 窗口模式 120 fps 的原因待查（B49） | [ADR 0050](docs/adr/0050-k5-default.md) |
| 2026-12-11 | B50b Keainie.app（Swift 外壳，包里带 keainie）：本机装到 ~/Applications 后，双击 exe 的默认打开程序从运行时自带的 Wine Stable.app 变成 Keainie，系统没弹窗；实测新建环境运行、已有环境运行、DLL 拒绝弹窗、下载的程序先确认、程序结束后自己退出。CI 里构建一遍 | [ADR 0051](docs/adr/0051-keainie-app.md) |
| 2026-12-11 | B70 和顾问对 B50b 的意见：官方运行时装时去掉 .app 后缀（已装的 runtime install 顺带改名、取消登记），本机改完后 exe 的「打开方式」里只剩 Keainie；doctor 加 runtime-bundle；Keainie.app 最低系统改成 15；README 写明只能从源码装、Gatekeeper 的情况；`.metadata_never_index` 实测在普通文件夹里不管用，没加 | [ADR 0052](docs/adr/0052-runtime-not-an-app.md) |
| 2026-12-11 | B50c 第一批：open 认 .msi .msp .bat .cmd .chm .lnk（.lnk 按公开规范净室解析，只认环境里的）；不能运行的类型说明原因；Keainie.app 声明这些类型。实测：用户 Steam.lnk 只 dry-run 读出目标；带空格路径的批处理、wine-mono 的 msi、手写的快捷方式都运行正常，双击和 MCP 也正常 | [ADR 0053](docs/adr/0053-open-other-file-types.md) |
| 2026-12-11 | 顾问审查 6a2a85c：批处理不再自己拼 cmd /c（路径带 & ^ 会被拆开，本机复现），直接交给 Wine（源码核实它包成 cmd /s/c 带引号），三个特殊路径都运行正确；DOS .com 说明原因。cf07668 的 CI 和冒烟测试通过（冒烟从头装运行时，验证了去掉 .app） | [ADR 0054](docs/adr/0054-batch-files-through-wine.md) |
| 2026-12-11 | B50d 启动器：keainie launcher 把环境里的程序做成 ~/Applications/Keainie 下的 Mac 应用，图标从 exe 里取（pe::icon）。实测记事本启动器点开能运行、环境删了会弹窗说明；给用户的 steam 环境建了「Steam（Windows）」（没有打开），聚焦搜索找得到 | [ADR 0055](docs/adr/0055-mac-launchers.md) |
| 2026-12-11 | 顾问审查 52d28bd：launcher delete 先取消登记再移走，改用 /usr/bin/trash（和 env delete 一样，系统处理重名、能放回原处）。用系统启动的临时 App 实测：没有完全磁盘访问权限时 ls ~/.Trash 被挡，但 rename、trash、keainie launcher delete 都成功 | [ADR 0056](docs/adr/0056-launcher-delete-via-trash.md) |
| 2026-12-11 | B50c 第二批 .iso：keainie open 只读挂载光盘映像，运行 autorun.inf 的 open= 或 setup.exe。实测 Wine 自己把它接成 D: 光驱（GetDriveType 5、卷标对），带 /auto 参数、当前目录 D:\；程序开着时在访达里换盘接到同一个 D:；Keainie.app 只在「打开方式」里 | [ADR 0057](docs/adr/0057-open-iso.md) |
| 2026-12-11 | 顾问审查 b607a42：open --dry-run/--no-launch 结束时推出这次挂上的光盘（Keainie.app 确认框点取消不再留盘，实测确认框出来时盘已推出）；程序不能运行时也推出；测试 mounts_a_real_image 在 CI 的 macos-15 上实际挂载一次。防拷贝识别记成 B71 | [ADR 0058](docs/adr/0058-eject-after-preview.md) |
| 2026-12-11 | B50c 第三批压缩包：keainie open 解压 .zip .7z .rar 到旁边的同名文件夹再运行里面的程序（预览不解压，再打开不重复解压）。实测 7z、GBK 文件名的 zip（按 Mac 语言选 CP936，访达会乱码的这里对了）、有密码的 zip、有两个程序的 zip，以及经 Keainie.app 打开 zip | [ADR 0059](docs/adr/0059-open-archives.md) |
| 2026-12-11 | 顾问审查 9651f0b（安全）：解压后把压缩包的「从网上下载」标记原样写到解出来的每一项上，压缩包里的 Mac 程序不再绕过 Gatekeeper；解压前查空间（4 MB 内存盘实测拒绝 11 MB 的包）；zip 代码页补上俄语、西欧、中欧等 | [ADR 0060](docs/adr/0060-archive-quarantine-and-space.md) |
| 2026-12-11 | B50c 最后一批 .reg：keainie open 先列出会改什么、要注意的改动单独提醒，确认后用 Wine 的 reg import 导入已有的环境。实测 UTF-16 和 REGEDIT4 导入后 reg query 核对、三种选环境的方式、终端 y/N；Keainie.app 弹框截图看过（屏幕锁着，「导入」按钮没点过）。B50c 全部做完 | [ADR 0061](docs/adr/0061-open-reg.md) |
| 2026-12-11 | 顾问审查 403777d（.reg）：有看不懂的行就不导入（Wine 可能照样执行，预览看不到）；预览带 sha256，没有终端时 --yes 要配 --expect-sha256，导入的是核对过的副本，MCP 的 confirm 要带 sha256；补几处自启动位置的提醒。实测预览后换文件被拒；屏幕解锁后在 Keainie.app 里实际点了「导入」，reg query 核对成功 | [ADR 0062](docs/adr/0062-reg-import-binding.md) |
| 2026-12-11 | B56：env set --runtime 换到 Wine 版本更低的运行时要 --force。查证 wineboot 只看 wine.inf 时间戳是否相同、占位 DLL 不比版本直接覆盖；k1～k5、Gcenx 都是 wine-11.0，之间不拦。用报 wine-10.0 的假 wine 实测拦截和 --force | [ADR 0063](docs/adr/0063-runtime-downgrade.md) |
| 2026-12-11 | B57：Gcenx 的 Wine 构建不再叫「官方」。在 GitHub 上核实：仓库是 Gcenx 个人的（自称 WineHQ 的 macOS 包），Homebrew cask 写明是「新维护者」的包；WineHQ 维基这次被机器人检查挡住，没绕过，沿用早先的记录。代码、帮助、doctor、MCP、文档统一叫「Gcenx 构建」「上游 Wine」；runtime list 的 source 改成 pinned: | [ADR 0064](docs/adr/0064-gcenx-not-official.md) |
| 2026-12-11 | B67：doctor --json 的 host 加 gpu（型号、核数、Metal 版本、驱动代号），本机是 Apple M2 Max、30 核、Metal 4、G14X。system_profiler 要 0.45 秒，所以只在 doctor 里查，别的命令不变慢。顾问转达用户提醒，记 B50g | [ADR 0065](docs/adr/0065-doctor-gpu.md) |
| 2026-12-11 | B50g（用户重点）：双击 .vbs 用 Wine 的 wscript 运行；.vbe .jse .wsf 实测 wscript 不认，.hta 的 mshta 在 Wine 里是空壳，和 .pif .msu ClickOnce 一样双击时说明原因；.js 不登记；.reg 改 Default，.rar 留 Alternate；README 加了双击支持表 | [ADR 0066](docs/adr/0066-more-windows-file-types.md) |
| 2026-12-11 | B54：LEGAL.md 补 GStreamer 一节；doctor 的 media 提示写明 H.264、AAC、WMV 解码器在部分地区可能受专利限制，装之前告诉用户。DYLD_PRINT_LIBRARIES 实测放视频的进程里 glib 只有一份；libintl 运行时和组件各一份（版本不同），所有库都是两级命名空间，不冲突 | [ADR 0067](docs/adr/0067-gstreamer-legal-and-dylibs.md) |
| 2026-12-11 | B53：补丁 0003 的 --in-process-gpu 改插在程序名后面，命令行里有 ` -- ` 时也起作用。新探针 tools/cmdline-probe：k5 上 3 条失败，只重编 kernelbase 后 64/32 位 5 条全过。补丁要等 k6 发布才带上（B72） | [ADR 0068](docs/adr/0068-in-process-gpu-after-program.md) |
| 2026-12-11 | B50e：`keainie steam sync <环境>` 给 Windows 版 Steam 装好的游戏各建一个 Mac 启动器（运行 steam://rungameid，图标取游戏的，带反作弊的不建，卸载的移到废纸篓）；在 Keainie 里运行 Steam 时每 20 秒自动同步，用户删掉的不建回来。假 Steam 实测：装好后 16 秒出现启动器，没变化时同步 7 毫秒 | [ADR 0069](docs/adr/0069-steam-game-launchers.md) |
| 2026-12-11 | 顾问审查 d90031b 落实：Steam 更新、下载中的游戏不再当成卸载（只有 manifest 没了、或标着未安装/卸载中才移走启动器）；有库访问不了时只建不删并说明；installdir 只接受普通文件夹名；同步加 flock 排队、记录先写临时文件再改名。并发测试加锁前必坏、加锁后稳定通过。B50f 写进 NEEDS_YOU 等用户本人同意 | [ADR 0070](docs/adr/0070-steam-sync-safety.md) |
| 2026-12-11 | 顾问审查 da7ecfa：Steam 正在重写的 appmanifest 读到一半解析不了时，按文件名的 appid 当成「在忙」，启动器只留不删。截断、半截、非 UTF-8 三种测试改前失败、改后通过 | [ADR 0070](docs/adr/0070-steam-sync-safety.md) |
| 2026-12-11 | B58 CI 加固：四个 workflow 默认只读；Wine、DXMT 发布拆成单独的发布作业（只有它能写，先核对 sha256），Actions 产物带对应源码包；action 钉提交哈希、checkout 不留凭据；cargo-deny 查全部四项（加了安全公告、禁用规则），crate 标 publish = false；钉 Rust 1.100.1。actionlint 通过，发布脚本本机演练过（改一个字节就拒绝发布） | [ADR 0071](docs/adr/0071-ci-hardening.md) |
| 2026-12-11 | 顾问审查 50c2263：Wine 发布作业按构建脚本钉死的 CX_SHA256 再核对 CrossOver 源码包后才上传（本机演练：不对、缺失都拒绝）；wine.yml、build-wine.sh 里的「官方 Wine 构建」改成 Gcenx 构建（会写进发布说明和 SOURCE.txt）。B73 按顾问意见提前，Dependabot 等用户同意 | [ADR 0071](docs/adr/0071-ci-hardening.md) |
| 2026-12-11 | B73：CI 的注解确认 checkout、cache 的 v4 声明 Node 20、被强制在 Node 24 上运行；四个 action 升到 node24 的最新版本（checkout v7.0.1、cache v6.1.0、upload-artifact v7.0.2、download-artifact v8.0.2），逐个看过不兼容改动都碰不到我们的用法，哈希用 ls-remote 和 API 两边核对。Dependabot 改记 B74，等用户同意 | [ADR 0072](docs/adr/0072-actions-node24.md) |
| 2026-12-11 | steam sync 建了新启动器时提醒一次：VAC 这类认不出来的反作弊照常建启动器，在 Wine 里联网对战有风险、自己决定，不做绕过。B75 开始：用户同意用 CS2 测试，已让用户的 Windows 版 Steam 弹出 CS2 安装窗口（Wine 的窗口没有 bundle id，电脑控制点不了，请用户点「安装」），每 5 秒记 StateFlags | [ADR 0070](docs/adr/0070-steam-sync-safety.md) |
| 2026-12-11 | B68：`scripts/bench.sh <keainie>` 一条命令跑冒烟、图形探针和 bgfx-bench，写带芯片信息、不含用户名电脑名路径的 Markdown 报告（去隐私自测进 CI）；中英文「硬件测试报告」issue 模板，README 加「帮忙测别的芯片」。M2 Max 实测 4 分 22 秒，N=80 时 Vulkan 1868、D3D11 411、D3D12 116 帧/秒 | [ADR 0073](docs/adr/0073-bench-report.md) |
| 2026-12-11 | 顾问审查 7cf7828：bench.sh 不管用户名多长，Users 后面那一段（Mac、Windows、\\?\unix 写法）都换成 <隐藏>，最后的检查也查；自测加了两个字母用户名的样例，两种弄坏的副本都被抓到 | [ADR 0073](docs/adr/0073-bench-report.md) |
| 2026-12-11 | B71：`keainie open` 打开 .iso（看光盘根目录和下一层）或 exe（看旁边）时认出 SafeDisc、SecuROM、StarForce、LaserLock、TAGES 的标记文件，提示「要装 Windows 驱动，可能启动不了，Keainie 不做任何绕过」，建议找商店重新发行的版本；只提示不拒绝。文件名逐个对过维基百科和 BinaryObjectScanner（MIT）的源码。CI：ae0f3f9 的 ci 和 dxmt 手动构建是 GitHub 的 macOS arm64 机器排不上被取消，不是代码问题 | [ADR 0074](docs/adr/0074-disc-copy-protection-hint.md) |
| 2026-12-11 | B61：新环境不再把整个 Mac 磁盘映射成 Z:，运行环境外的程序时只把它所在的文件夹映射成 Y:、X:……；Z: 改指向运行时的 share/wine（只删 Z: 时网页控件卡在下载 Gecko 的窗口，查 Wine 源码：Gecko、Mono 都要盘符路径）。全新环境冒烟 required 9 项全过，光盘、.vbs、.reg 实测通过；旧环境不动。共享文件夹另做（B61b）。用户要求测绝区零（B76），已把安装请求转给 Windows 版 Steam，等用户点安装 | [ADR 0075](docs/adr/0075-no-whole-disk-z-drive.md) |
| 2026-12-11 | 顾问审查 e630e2d：运行时的 share/wine（新环境的 Z:，所有环境共用）在让 Z: 指向它之前设成只读，只锁这一个文件夹（整个锁上访达就移不到废纸篓）；实测 Wine 装好以后从不往运行时里写，k5 锁上后冒烟 9 项全过；doctor 加 runtime-data-readonly | [ADR 0075](docs/adr/0075-no-whole-disk-z-drive.md) |
| 2026-12-11 | B79（顾问审查 938a38e）：加 `keainie runtime remove <id>`：有环境在用不删、默认运行时要 --force，先解开只读再移到废纸篓；copy_addons 往锁过的 share/wine 写前解锁、写完锁回。实测锁过的测试运行时移到废纸篓后 rm -rf 干净。手动试命令时误把默认运行时 k5 移进了废纸篓（以为有环境在用会被拒绝），当即放回、重新锁上，所以加了默认运行时保护。另：Steam 同时在下 CS2 和绝区零，两个会占满磁盘，已推送通知请用户在 Steam 里暂停一个 | [ADR 0075](docs/adr/0075-no-whole-disk-z-drive.md) |
| 2026-12-11 | 顾问审查 52941c8：查清误删 k5——环境的 runtime 是必填的，当时确实没有环境用 k5，检查没算错；补上真漏洞：有读不了的环境配置时 runtime remove 不删（--force 才删），加测试。k5 移走那一分钟没有 Wine 进程在用它（Steam 用 k4）；重下发布包逐文件对比，1763 个文件全在且一致，新环境冒烟 9 项全过 | [ADR 0075](docs/adr/0075-no-whole-disk-z-drive.md) |
| 2026-12-11 | B77（用户重点）：一句话安装 `curl … install.sh | sh`：查芯片和系统、缺 Xcode 命令行工具就打开苹果的安装窗口、缺 Rust 先问再用官方 rustup 装；构建后装进 /Applications（旧的 ~/Applications 副本删掉），装默认运行时，打开说明窗口。原创图标（粉紫底上的捏捏团子）构建时用 CoreGraphics 画。scripts/test-install.sh 用假命令测 6 种缺东西的情况（CI 里跑）。本机实装 20 秒，exe 默认打开程序仍是 Keainie、只登记了一份 | [ADR 0076](docs/adr/0076-one-line-install-and-icon.md) |
| 2026-12-11 | B77 跟进（用户：装完要有一句话接续，求助、在 GitHub 讨论、一起适配 M3+）：安装脚本最后给出 issues 链接，M3 起的芯片再请用户帮忙跑硬件测试；README 加「帮助和参与」。仓库本来就是公开的；Discussions 没开，问用户 | [ADR 0076](docs/adr/0076-one-line-install-and-icon.md) |
| 2026-12-11 | B81（顾问审查 649f884）：install.sh 整个包进 main()，自测截在 6 个位置都不执行；Rosetta 提醒挪到最前；重装时不强行退出正在运行的 Keainie（退出可能连带关掉游戏），实测正在跑的 keainie mcp 重装后照常应答。另：顾问建议的「收起 Dock」「调大显示器档位」两个临时办法按实测数字核对：前者只能多露出 Dock 那 58 点，后者在这块 2560×1440 屏上没有更高的 2 倍档位，没写进说明 | [ADR 0076](docs/adr/0076-one-line-install-and-icon.md) |
| 2026-12-11 | B80 准备：新增 tools/fullscreen-probe（列出 DXGI 报给游戏的显示器和模式；三种开窗口的全屏方式；可选声明感知 DPI）。不开窗口的实测（k4、Retina 开）：感知 DPI 的程序看到 2560×1440，不感知的看到 1280×720；用户显示器 280Hz；工作区和 macOS 可用区域一致（排除了「Wine 不扣 Dock」的误判：当时 Dock 是自动隐藏的）。开窗口的实测等用户退出 CS2 | BACKLOG B80 |
| 2026-12-11 | B78（用户重点）：启动器双击直接启动，按住 Option 双击先打开 Keainie.app 的「启动设置」（清晰度、界面缩放、图形、Windows 任务栏，都是环境设置，窗口里写明会影响同一环境的其他程序），点「启动」再照常打开。Option 用 CoreGraphics 读，每次约 30 毫秒。新命令 launcher update 让已有启动器用上新脚本（用户的 Steam 启动器已更新）。窗口的图形界面实测等用户退出 CS2 | [ADR 0077](docs/adr/0077-launcher-settings-before-launch.md) |
| 2026-12-11 | B64（顾问 4）：`keainie run <环境> <程序> -- <参数…>`，-- 后面原样交给程序（--json 也能传）；只有 run 认 --。MCP 的 run 工具和启动器脚本都在程序参数前加 --。本机实测 cmd 收到 `got --json -- end` | [ADR 0078](docs/adr/0078-run-double-dash.md) |
| 2026-12-11 | B63 一部分（顾问审查 B50b）：run、open 加 --events，程序启动后输出一行 {"event":"launched",…}；Keainie.app、MCP 认这一行，不再匹配中文「已启动（」。本机 CLI、真 MCP 实测通过；app 进度窗口实测等用户退出 CS2 | [ADR 0079](docs/adr/0079-machine-readable-launch-events.md) |
| 2026-12-11 | B80（用户重点）全屏实测：带标题栏、和屏幕一样大的窗口底部被切掉（就是 CS2 的情况）；无边框盖满屏幕是真全屏（盖住菜单栏和 Dock）；独占全屏对声明 DPI 感知的程序是原生分辨率，对不声明的会把屏幕临时切成 1280×720。决定：游戏里选「全屏窗口化」，Keainie 不改游戏设置、不打补丁；启动设置窗口和 README 写明。B78 启动设置窗口界面实测通过，修了两处。顾问巡检：STATUS「当前」已更新 | [ADR 0080](docs/adr/0080-fullscreen-findings.md) |
| 2026-12-11 | 顾问审查 9e3b37b（独占全屏时程序崩了显示器能不能恢复）：程序被 kill -9 时 2 秒内恢复；只有 wineserver 死了时程序卡住、显示器一直停在 1 倍的 1280×720。keainie run 加看守：wineserver 没了而程序还在，就结束这个环境里剩下的进程，实测 5 秒恢复并说明原因；README 写了手动恢复办法 | [ADR 0081](docs/adr/0081-wineserver-guard.md) |
| 2026-12-11 | B76 准备：绝区零下载安装完（83 GB，StateFlags 4）。HoYoKProtect.sys 在 games/ZenlessZoneZero Game/ 下面，原来的检查认不出；加「只提醒」一类（inspect、open、steam sync 都提醒，照样能用），不提任何绕过 | [ADR 0082](docs/adr/0082-remind-only-anti-cheat.md) |
| 2026-12-11 | B76：steam sync 给 CS2 和绝区零建了启动器（绝区零带 HoYoKProtect 提醒）。用绝区零的启动器按正常流程启动：Steam 弹出「Grab a controller and kick back!」提示（只有 OK），还没有绝区零的进程。Windows 版 Steam 的窗口不在电脑操作能授权的 App 里，点不了，也不用脚本绕过；写进 NEEDS_YOU 4（附封号风险提醒），后台看着它的进程 | — |
| 2026-12-11 | B76：用户点掉提示后 HoYoPlay 启动器白屏（DXMT 不支持跨进程交换链）。把 HYP.exe 登记进 InProcessGpu（环境设置第 4 版），重开后启动器正常显示；按特征自动认记成 B85。用户要手柄和键盘都能用（系统层面），记成 B86（重点） | [ADR 0084](docs/adr/0084-hoyoplay-in-process-gpu.md) |
| 2026-12-11 | B76 收尾：用户点 Start Game，游戏出了画面（DXMT），约 6 秒后 HoYoKProtect 驱动加载失败（initDriver Failed 1114），MHYPBase.dll 崩溃，12 秒退出。按约定停下不重试；提示改成「现在玩不了」；让驱动在 Wine 里加载记成 B87，等用户决定 | [ADR 0085](docs/adr/0085-zzz-anti-cheat-driver-fails.md) |
| 2026-12-11 | B63 一部分：`keainie diagnose` 生成抹掉隐私的诊断文件（自检、运行时、环境、最新 5 个日志的最后 150 行），本机实测 1.8 秒、隐私词 0 命中。B86 初查：DualSense 默认只有 DirectInput，Hidraw=0 改走 SDL 后 XInput 认到，等用户按键验证。顾问补充的 1114 含义和 B87 边界写进 ADR 0085 | [ADR 0083](docs/adr/0083-diagnose-report.md) |
| 2026-12-11 | 顾问审 15bcf32：短用户名在 Windows 写法的路径里会漏。diagnose 加上和 bench.sh 一样的规则，Users 后面那一段不管多长都换掉，补了测试 | [ADR 0083](docs/adr/0083-diagnose-report.md) |
| 2026-12-11 | B86：探针加 HID 列表实测 DualSense，Wine 默认原样只有 DirectInput 认得到。环境加手柄模式，默认写 `WineBus\Devices\054c Hidraw=0` 映射成 XInput（实测槽 0 有了、报文 64→15 字节），`env set --gamepad raw` 改回原样；写设置时环境空着就重启会话立即生效；运行时没 SDL 写原样；diagnose 带上手柄模式 | [ADR 0086](docs/adr/0086-gamepad-mode.md) |
| 2026-12-11 | B87 开始（用户：「按照通用原则做」）。只读导入表：ntoskrnl 179、HAL 1、WDFLDR 4；Wine 缺 7 个、stub 29 个，没有 WDFLDR.SYS，上游 Wine 和 Valve 的 Proton 也都没有。社区两份 wdfldr（直接返回成功／空表只填一项）不用。分两步补通用接口，顾问提的第五条边界（不读微软 WDF 源码）补进 ADR 0085 | [ADR 0087](docs/adr/0087-anti-cheat-driver-kernel-apis.md) |
| 2026-12-11 | B88（通用原则）：运行日志开头写启动记录（程序、参数、设置、WINEDEBUG），结尾写退出码和时长；默认 WINEDEBUG 改成 -all,err+all，实测冷启动 1.69→1.70 秒、热启动 0.67→0.67 秒；参数里的凭证按顾问的规则写之前就抹掉，diagnose 再抹一遍，并把长日志的启动记录放在前面 | [ADR 0088](docs/adr/0088-run-log-header-and-errors.md) |
| 2026-12-11 | B85（通用原则）：补丁 0003 按 exe 旁边的特征文件认 Chromium 程序（libcef.dll、chrome_elf.dll、app.asar、resources.pak+icudtl.dat），名单只当例外（0 = 不加）。本机 k5 加重编的 kernelbase 测试 12 项全过（64、32 位），100 次创建进程 21.56→21.31 秒不变慢。新增 `scripts/wine-dev.sh`：不用 Rosetta 在本机重编 Windows 侧模块（kernelbase 约 6 秒），B87 也用它。随 k6 发布 | [ADR 0089](docs/adr/0089-chromium-by-files-and-local-pe-builds.md) |
| 2026-12-11 | B87 第一步：上游 Wine 12.0 开发版已实现驱动要用的 9 个接口（CrossOver 11.0 只有桩）。移植上游这一组 23 个内核接口提交成补丁 0007，逐条署名，不带物理地址当虚拟地址的半桩。本机编译通过，确认驱动宿主加载了新版，手柄冒烟正常。那 7 个上游也没有的函数等第二步看到调用再补 | [ADR 0090](docs/adr/0090-ntoskrnl-backport-from-upstream.md) |
| 2026-12-11 | 顾问同意 B87 第二步在单独的测试环境里用 sc 加载驱动来观察（不改驱动文件、桩只记序号返回失败、驱动文件和日志不进仓库、最后以正常流程为准），写进 ADR 0090 | [ADR 0090](docs/adr/0090-ntoskrnl-backport-from-upstream.md) |
| 2026-12-11 | k6 标签已推、CI 构建中。顾问提醒：B62（去掉 CrossOver 字样）改成下一次构建运行时之前必做，LEGAL.md 和发布说明先如实写明残留；k6 定默认前照 ADR 0050 比性能 | [ADR 0091](docs/adr/0091-b62-before-next-runtime.md) |
| 2026-12-11 | B87 第二步第一次观察（测试环境 b87probe，sc 单独加载）：驱动能加载，KMDF 1.9 绑定成功（396 项），没调任何框架函数；调了 61 次 ntoskrnl 接口，查完内核模块列表后自己报版本检查失败。Wine 的模块列表是编出来的，下一步评估返回真实列表 | [ADR 0092](docs/adr/0092-b87-step2-first-observation.md) |
| 2026-12-11 | B87 第二步：驱动宿主里改报真实的内核模块列表（补丁 0008，照顾问的五个条件：真实基址和路径、不藏 Wine 的驱动、每个驱动宿主进程各报各的），探针驱动 16 项从失败 8 项到全过；绝区零的驱动过了自己的版本检查，停在服务键里缺几项配置（正常流程由启动程序写，不编），单独加载观察到头，下一步走正常流程 | [ADR 0093](docs/adr/0093-real-kernel-module-list.md) |
| 2026-12-11 | 搭了和 Codex 沟通的桥（桌面上的 codex-沟通桥，不进仓库），派出第一批 26 题（12 题查丢数据、隐私、崩溃，6 个默认关的原型，4 题补测试，3 题审查，1 题查 CrossOver 字样）；登记在 docs/codex-tasks.md。第一份成品 T-004（PE 节表不完整时报错）复核后合并 | [登记表](docs/codex-tasks.md) |
| 2026-12-11 | 复核并合并 Codex 第一批 7 份成品（解压只留普通文件、删除前逐段检查不经过链接、日志和诊断补抹凭证、快捷方式和 Mach-O 边界、VDF 和 .reg 截断报错、看守只结束 Wine 进程、启动器注释不写参数），测试 136→168 项。T-002 改成根目录本身可以是链接；诊断不再抹键盘和代码页 | [ADR 0094](docs/adr/0094-codex-first-batch-merge.md) |
| 2026-12-11 | 复核并合并 Codex 第二批 6 份：Steam 库清单读不全时不删启动器、MCP 逐个参数校验、路径按实际位置选盘、自定义 WINEPREFIX 冲突时报错，两个默认关的原型（diagnose --explain、Option 当 Alt / Command 当 Ctrl）；测试 168→197 项。T-009、014、015、016 和已合入的改动冲突，退回 Codex 基于新 main 重做 | [登记表](docs/codex-tasks.md) |
| 2026-12-11 | 合并 Codex 的 T-024（启动设置不再把 110 这类 DPI 改成最近一档、窗口关了不再启动）和 T-017（`env share`/`env unshare` 共享文件夹原型，默认不共享）；测试 197→202 项。T-014 v2 新加 7 个依赖、T-020 和已合并的开关冲突，按 ADR 0095 退回 | [ADR 0095](docs/adr/0095-no-new-crates-for-prototypes.md) |
| 2026-12-11 | k6 钉进 pins.rs（不是默认）：本机装好、sha256 核对通过；新环境冒烟必过 9 项、图形 5 项全过（d3d11 64 位 416 fps），inspect 1415 个文件 0 个不对，命令行探针 64/32 位各 12 条全过（k5 有 3 条失败）。默认仍是 k5，按 ADR 0091 比完性能再定 | [ADR 0091](docs/adr/0091-b62-before-next-runtime.md) |
| 2026-12-11 | 合并 Codex 的 T-103（查运行时占用不再读每个进程的完整参数）、T-009（下载安装中断后能重试；Claude 把组件比对放宽为只比 id 和 sha256）、T-015（`open --create-launcher` 原型，默认关）；测试 202→210 项，用户真实目录里 3 个组件仍算已装。T-016 虚拟桌面暂不合并：Mac 驱动没有虚拟桌面窗口（ADR 0037），记进 B80b。另：几个克隆共用一个编译目录时 cargo 会拿错旧的 keainie-core，之后每个合并克隆用自己的编译目录，已推送的状态在主仓库重新全套验过 | [登记表](docs/codex-tasks.md) |
| 2026-12-11 | 合并 Codex 的 T-020（`env delete <环境> --dry-run` 原来照样移进废纸篓，现在先检查整组参数再动手；用户现有 3 个启动器和 Keainie.app 的调用在新版下都照常认得）和 T-026（B62：补丁 0009，k7 起去掉用户看得见的 CrossOver 字样，Mac 进程名不带「Windows」）。实测 k6：`wine --version` 只打印 wine-11.0，原来的残留清单写错了，ADR 0091、LEGAL.md、wine.yml、k6 发布页一并更正 | [ADR 0096](docs/adr/0096-b62-neutral-runtime-labels.md) |
| 2026-12-11 | 合并 Codex 的 T-101（测试改用合成进程记录，不再读本机进程）、T-105（光盘 AUTORUN.INF 是目录时照样找 Setup.exe，规划失败推出这次挂上的光盘）、T-107（Keainie.app 进度窗口不丢最后一条消息）；测试 214→216 项 | [登记表](docs/codex-tasks.md) |
| 2026-12-11 | 合并 Codex 的 10 份：T-025（只有推送到 main 历史上的标签才发布）、T-102（MCP 读日志有上限）、T-113（env list 分清空和读不了）、T-021（doctor 加两项）、T-111（认运行时能力峰值内存 18.8→9.8 MB，输出不变）、T-106（--explain 对照 Wine 原文改准）、T-014 v3（MCP 只读诊断，默认关，无新依赖）和 T-022、T-104、T-108 三份测试；测试 216→263 项。T-023（7 个问题，含配置写入竞争）和新 main 冲突，退回重做。B80b 暂缓（ADR 0097） | [ADR 0097](docs/adr/0097-b80b-whole-desktop-deferred.md) |
| 2026-12-11 | Codex 额度用完（用户告知）。T-023 由我接手合并：同名环境加锁（后写的配置不再盖掉先写的）、open 不借用别的程序的环境、改手柄设置后等会话自己退出不强停（实测那一次启动多等约 3 秒）；测试 268 项，真实目录上 4 个只读命令新旧输出逐字节相同。T-110、T-112、T-114 待审，T-115、T-117、T-118 未完成。用户确认 B80b「先按现在的排序」 | [docs/codex-tasks.md](docs/codex-tasks.md) |
| 2026-12-11 | 合并 Codex 没写完说明的两份：T-112（open 的程序所在环境配置坏了时报错，不再另建一个新环境）、T-114（Steam 移库时同一游戏只生成一个启动器）；测试 270 项，真实 Steam 环境上 steam sync 和 open 的预览新旧逐字节相同 | [docs/codex-tasks.md](docs/codex-tasks.md) |
| 2026-12-11 | 合并 Codex 的 T-110：Keainie.app 进度窗口只保留最近 64K 字符（按完整行、不切开 emoji），没换行的超长行只缓存 64 KiB；App 整体编译通过。已装的 Keainie.app 要重新装才生效（见 BACKLOG 重装一项） | [docs/codex-tasks.md](docs/codex-tasks.md) |
| 2026-12-11 | T-117：Steam 启动器记录读不了或内容不对时停下报错，不再当成空的（原来会把用户删掉的启动器自动建回来、覆盖记录）。Codex 的复现测试 + 我的修复；测试 272 项 | [docs/codex-tasks.md](docs/codex-tasks.md) |
| 2026-12-11 | T-118（Codex 没开始，我做）：两个 open 同时给不同文件夹映射盘符时，撞上同一个空盘符就换下一个，不再报「建不了盘符」、启动失败；并发测试旧代码 3/3 失败、新代码 5/5 通过；测试 273 项 | [docs/codex-tasks.md](docs/codex-tasks.md) |
| 2026-12-11 | B86：启动设置窗口（按住 Option 打开启动器）加上「手柄」（XInput／原样）和「键盘」（Option→Alt、Command→Ctrl），不用敲命令；Swift 测试先失败后通过，App 编译通过；窗口外观待人工看。k6 帧率对比改成只在机器空闲、用户没开 Steam 或游戏时跑 | [ADR 0086](docs/adr/0086-gamepad-mode.md) |
| 2026-12-11 | 顾问 issue #2（产品发布审阅，之前没处理过）六点逐条核对：压缩包并发解压、并发安装运行时、Finder 错误窗口收尾三点已被 Codex 的 T-001、T-009、T-107 修好；诊断报告和运行日志改成只显示名单里完整名字的变量值（用户自己加的变量不再公开）；App 更新中断（B90）、首页兼容性表（B91）记进 BACKLOG。没在 issue 里公开回复 | [ADR 0098](docs/adr/0098-advisor-release-review.md) |
| 2026-12-11 | B90（顾问 issue #2）：装 Keainie.app 先复制到临时位置、核对完整再换，复制或核对失败时原来那份留着；install.sh 用 build-app.sh 告诉它的实际位置。新自测 18 项进 CI（旧做法失败 4 项）。本机的 Keainie.app 等空闲再用新脚本重装 | [ADR 0099](docs/adr/0099-recoverable-app-install.md) |
| 2026-12-11 | B66 核实：Khronos 2026-11-25 弃用 MoltenVK（还能用、社区维护），推荐 KosmicKrisp（苹果芯片、macOS 26 起）。我们的 Wine 在 Rosetta 下要 x86_64 版，官方没有；现在不换，从 Mesa 源码编 x86_64 版并和 MoltenVK 对比排进 B92。DXMT（D3D10/11）不受影响 | [ADR 0100](docs/adr/0100-moltenvk-deprecated-kosmickrisp.md) |
| 2026-12-11 | B91（顾问 issue #2 P2）：新建兼容性表 docs/compat.md（11 行：Steam 能持续用、CS2 主菜单、HoYoPlay 启动器、绝区零首帧后被反作弊挡住，另有 7 个探针），首页「进度」从它摘要，不再说没测过真实游戏；新测试检查表格式 | [ADR 0101](docs/adr/0101-compat-table.md) |
| 2026-12-11 | B63：Keainie.app 的说明窗口、错误提示、失败的输出窗口里都能「生成诊断报告…」，在访达里选中报告并说明怎么附到 issue，不用开终端。新 Swift 测试 10 项；按钮外观等用户看。顺带：我测输出格式时误在 ~/.keainie/diagnose 生成了一份报告，已删 | [ADR 0102](docs/adr/0102-app-diagnose-button.md) |
| 2026-12-11 | B60：在访达里双击安装包，装好后自动在「应用程序/Keainie」里建启动器并提示在哪（以前只有命令行加 --create-launcher 才建）。核对 BACKLOG：.iso、压缩包、env share 都已做，B61b 只剩 open --with。真实安装包从访达走一遍等重装 Keainie.app | [ADR 0103](docs/adr/0103-installer-launcher-from-app.md) |
| 2026-12-11 | App 的 5 个 Swift 测试以前 CI 不跑，现在由 scripts/test-swift.sh 逐个编译运行并进了 CI（没登记的测试文件报错）。B48（DXMT 环境里的 D3D12）往后排：MoltenVK 只到功能级别 11_0，等 B92 | [ADR 0104](docs/adr/0104-swift-tests-in-ci.md) |
| 2026-12-11 | B77b 第一步：Keainie.app 能由 CI 构建并打成带许可证的包（1.8 MB，附 12 个第三方 crate 的许可证原文），发布流程 app.yml（手动只出产物，app-v 标签才发布）。下一步 install.sh 改成下载这个包，用户不用再装 Xcode 和 Rust | [ADR 0105](docs/adr/0105-prebuilt-app-package.md) |
| 2026-12-11 | B77b 第二步：install.sh 能下载钉死 sha256 的预构建 Keainie.app（不用 Xcode 和 Rust），源码目录里照旧构建；自测 26 项全过、绝不碰「应用程序」。CI 试构建的包在本机核对通过。下一步打 app-v0.1.0-1 发布后再钉 | [ADR 0106](docs/adr/0106-install-downloads-prebuilt-app.md) |
| 2026-12-11 | B77b 完成：发布了第一个预构建包 app-v0.1.0-1（下载核对：sha256、签名、arm64、许可证都对），钉进 install.sh。新用户的一句话安装不用再装 Xcode 命令行工具和 Rust；README 已改。更正：上一行的自测项数应为 24，现在 25 | [ADR 0106](docs/adr/0106-install-downloads-prebuilt-app.md) |
| 2026-12-11 | B61b：`keainie open <文件> --with <程序>` 用指定的 Windows 程序打开 Mac 上的文件；文件夹映射成盘符，和共享盘同样不许整个主目录、Keainie 数据目录。真机 attrib 收到 `Y:\a b & c.txt`。界面和 MCP 记成 B61c。另：B75（CS2 打一局机器人）还要用户改 Steam 启动选项、在游戏窗口里操作，B72 等机器空闲（用户的 Steam 开着），这一轮跳过 | [ADR 0107](docs/adr/0107-open-file-with-program.md) |
| 2026-12-11 | B61c 一半：MCP 的 open 工具加 `with`，Claude 也能用指定的 Windows 程序打开 Mac 上的文件；带 with 时 .reg 只是打开、不导入。剩 Keainie.app 的「用 Windows 程序打开…」 | [ADR 0108](docs/adr/0108-mcp-open-with.md) |
| 2026-12-11 | B61c 完成：Keainie.app 欢迎窗口加「用 Windows 程序打开文件…」（选文件、选程序、预览确认后运行），Swift 测试进 CI；界面等用户关 Steam、重装 App 时一起点（还有 B63、B60 的）。顺带修了两个偶尔失败的锁测试（并发 40 次失败 6 次 → 60 次 0 次） | [ADR 0109](docs/adr/0109-app-open-with.md) |
| 2026-12-11 | B92 第一步：从 Mesa 26.3.1 官方源码（钉 SHA256）构建 KosmicKrisp 的脚本和 CI（macos-26，只手动触发、只出产物）：原生编 mesa_clc，再交叉编 Rosetta 下的 Wine 要的 x86_64 驱动。第一次 CI 在跑（run 48916230749） | [ADR 0110](docs/adr/0110-build-kosmickrisp.md) |
| 2026-12-11 | B92 完成：CI 编出 x86_64 版 KosmicKrisp（第一次因原生那份依赖 Homebrew 被自己的检查拦下，改成只拦 x86_64）。本机接上 Wine（要补三个导出，`tools/kosmickrisp-shim`）后 Vulkan、D3D12 都能跑，但比 MoltenVK 慢：D3D12 1600 次绘制 130 对 392 fps，功能级别还是 11_0，先不换；Mesa 27.0 出来再测（B92b） | [ADR 0111](docs/adr/0111-kosmickrisp-not-yet.md) |
| 2026-12-11 | B49 第一步：MoltenVK 的 8 种设置在 D3D12（1600 次绘制）上轮流测两轮，只有关掉 Metal 参数缓冲快约 6%（392 → 415 fps），但描述符上限缩到每阶段 128，真实游戏会出问题，不改默认；关命令池慢 8%。剩下的开销分析等机器空闲 | [ADR 0112](docs/adr/0112-moltenvk-settings-unchanged.md) |
| 2026-12-11 | B65 完成：提交前一条命令 `scripts/check.sh`（CI 的全部检查加 shellcheck、actionlint，12 步约 15 秒，失败停在那一步）；接手用的 llms.txt、docs/ai-loop.md、PR 模板，链接有测试。不用 justfile（要多装 just）。顺手修了 build-wine.sh 原有的 shellcheck 警告 | [ADR 0113](docs/adr/0113-handoff-docs-and-check-script.md) |
| 2026-12-12 | B89 完成：`scripts/wine-dev.sh test` 在本机编 Wine 自带的测试（约 9 秒）。ntoskrnl 测试：k5 失败 17870 项，k6 失败 9 项；其中 2 项是补丁 0007 漏了 wineserver 那一半，补成补丁 0010（随 k7），剩 7 项网络失败和补丁无关，记成 B93 | [ADR 0114](docs/adr/0114-run-wine-own-tests.md) |
| 2026-12-12 | B72 完成：k6 设为默认运行时。和 k5 轮流测 24 次，差别 -1.8%～+0.3%，都在波动以内；bench.sh 各阶段 k5 90、89 秒，k6 90、88 秒 | [ADR 0115](docs/adr/0115-k6-default-runtime.md) |
| 2026-12-12 | 采纳顾问建议的顺序：k7 → 中文输入和语音 → 直接打开的 Chromium 程序（已证实不加开关）→ DXMT 的 D3D12 测试版 → MetalFX → 绝区零最后一测 → 启动器。核实到 Wine 不收 LLM 生成的代码，我们的 Wine 补丁不提交上游 | [ADR 0116](docs/adr/0116-order-after-k6.md) |
| 2026-12-12 | 推了 k7 标签（补丁 0008、0009、0010）：10 个补丁在 CrossOver 官方源码上按顺序都打得上；重装了 /Applications/Keainie.app（新的默认运行时、启动设置、诊断按钮生效） | BACKLOG B94 |
| 2026-12-12 | 用户定的长期方向：缩短游戏到硬件之间的路。开「短链」长线，第一阶段三个实验只测量，假设和停止条件先写好 | [ADR 0117](docs/adr/0117-short-chain-long-line.md) |
| 2026-12-12 | B16 关掉：出图 120 fps 上限只对不在前台的窗口有效（后台每次正好 120.0，前台窗口 255～577），用户正在玩的游戏不受限，ADR 0030 的结论更正 | [ADR 0118](docs/adr/0118-present-cap-only-in-background.md) |
| 2026-12-12 | B95 实测完成：系统拼音在 Windows 程序里能打中文，按键不漏；很多程序的候选窗口跑到屏幕左上角，五个原因查清，补丁待写。测试中有一次传错进程号，把 `nihao` 打进了 Claude 应用（没按回车），送按键的工具已改成只认探针 | [ime.md](docs/research/ime.md) |
| 2026-12-12 | 主攻改成从零写自己的 Windows 底座（用户在会话里亲自定）：放 `base/`，LGPL，先做 64 位，五关；单独放，不进默认 | [ADR 0119](docs/adr/0119-own-base.md)、[攻坚手册](docs/base-handbook.md) |
| 2026-12-12 | B103 测完：Mach9（原生 ARM64）图形平均是 k6 的 0.82 倍（64 位 0.57，32 位 1.19），x87 快约 44 倍，冷启动 0.43 秒对 1.02 秒；IE 控件、.NET、D3D9 读回三项没过。按先写好的标准：先查清 64 位慢在哪（B110），k6 继续当默认。顺带发现 k6 的一个启动崩溃（B111，走 Keainie 不受影响）和启动偏慢（B112） | [mach9-compare.md](docs/research/mach9-compare.md) |
| 2026-12-12 | B108 人流统计：启动要 34 种系统调用、上千次 wineserver 请求；跑起来以后前 4～5 种占 95%；图形程序一帧里系统调用不到 1%，省这两种桥对帧率帮助很小（D3D 到 Metal 的桥没数）。所以先铺开 34 种，再做深几种；记分牌只数和真 Windows 对上的 | [ADR 0120](docs/adr/0120-base-breadth-then-depth.md)、[nt-traffic.md](docs/research/nt-traffic.md) |
| 2026-12-12 | B109 标准答案机：同一个探针在真 Windows 和 k6 上跑，117 道题 k6 对 101 道；标准答案只从真 Windows 来，照 Wine 写会把差别抄进底座 | [ADR 0121](docs/adr/0121-answers-from-real-windows.md)、[nt-answers.md](docs/research/nt-answers.md) |
| 2026-12-12 | 底座第一块代码：`base/crates/pe` 读 exe、dll，摆好各节、改好重定位、查导出；和链接器的结果逐字节相同，真的 ntdll.dll 也对。真 Windows 第一次映射就改好重定位，k6 不改，底座照真 Windows 写。还没执行过 Windows 代码，分数 0 / 21 | [ADR 0122](docs/adr/0122-map-image-like-real-windows.md) |
| 2026-12-12 | 没有公开文档的 6 种调用不算分；记分牌的门禁按题比，以前对的题不许变错，新题可以先错着 | [ADR 0123](docs/adr/0123-scoring-undocumented-calls-and-ratchet.md) |
| 2026-12-12 | Keainie Wine k7 设为默认：用户看得见的 CrossOver 字样没有了（B62 做完），驱动测试失败从 9 项减到 7 项，图形和启动速度与 k6 的差别都在 1% 以内；已有环境不自动换 | [ADR 0124](docs/adr/0124-k7-default-runtime.md) |
| 2026-12-12 | 底座装载代码改成照真 Windows 分情况：带 DYNAMICBASE 的改好重定位，不带的一个字节都不改、返回 40000003；题加到 137 道，k6 对 114 道，两个 Server 版答案一致 | [ADR 0125](docs/adr/0125-only-dynamicbase-images-relocated.md) |
| 2026-12-12 | 重定位表不合格时整个文件都不改：先查完再动手；题加到 144 道，k6、k7 对 119 道 | [ADR 0126](docs/adr/0126-bad-relocation-tables.md) |
| 2026-12-12 | 底座第一次执行 Windows 代码：自己编的 dll 和借来的 ntdll.dll 里的纯计算函数，来回调用都对，权限按节设好；还没有线程数据块和系统调用，分数 0 / 21 | [ADR 0127](docs/adr/0127-first-windows-code.md) |
| 2026-12-12 | 标准答案扩到 817 道（32 位 815 道），28 种系统调用都有题；计分分「单题」「整卷」两栏 | [ADR 0130](docs/adr/0130-score-single-calls-and-whole-probe.md) |
| 2026-12-12 | 两道题改成和编译器、时机无关（Windows 11 桌面机上发现）；等 Rosetta 恢复时不再往上叠没验证的底座代码 | [ADR 0145](docs/adr/0145-stop-stacking-unverified-code.md) |
| 2026-12-12 | 查进程、查系统、查时间的题挪成单题（单题 736 道）；文档写着「保留」的格子装什么、哪几格系统不写，先填满再量出来；32 位的 TEB 和 PEB 隔多远两次运行不一样，只问在不在同一块里 | [ADR 0149](docs/adr/0149-query-calls-fill-reserved-fields-by-measurement.md) |
| 2026-12-12 | 查线程的题挪成单题（单题 754 道），补问权限、拿进程句柄当线程、几样一起错时先报哪个 | [ADR 0150](docs/adr/0150-thread-objects-and-thread-queries.md) |
| 2026-12-12 | 问了主线程从哪开始跑（单题 757 道）：exe 的入口；TEB 离 PEB 多远 64 位也不稳，那道题只问在不在同一块里 | [ADR 0152](docs/adr/0152-main-thread-starts-at-exe-entry.md) |
| 2026-12-12 | 出题这一侧扛得住会崩的机器：栈用完那组挪进子进程，答题前先打出处理器和寄存器区大小，失败分「只缺新题的答案」和「出题这一侧坏了」两类 | [ADR 0153](docs/adr/0153-answers-survive-a-machine-that-crashes.md) |
| 2026-12-12 | 查令牌的题挪成单题（单题 772 道），补问摆法、三个伪句柄、权限和先后顺序 | [ADR 0154](docs/adr/0154-process-token-and-token-queries.md) |
| 2026-12-12 | 查卷的题挪成单题（单题 790 道），补问磁盘、管道、控制台各是哪类设备，长度、权限和先后顺序 | [ADR 0156](docs/adr/0156-volume-device-information.md) |
| 2026-12-12 | 按名字查属性的题挪成单题（单题 816 道），补问文件夹、大小写、路径写法、盘的根、NUL；文件名后面带反斜杠 2022、2025 答得不一样 | [ADR 0157](docs/adr/0157-drive-letters-and-file-names.md) |
| 2026-12-12 | 打开文件的题挪成单题（单题 845 道），补问文件夹、权限、选项、NUL、打开以后写；一台 Windows 11 桌面机跟机器变的两格记成也算对 | [ADR 0158](docs/adr/0158-open-existing-files.md) |
| 2026-12-12 | 名字空间的 31 道题（NtOpenDirectoryObject、NtOpenSection）挪成单题，准备动作由跑它的人给；第十二批又问了 20 道边角（单数长度、空名字指针、重名、视图还在时名字还在不在等）；跑题改用 PowerShell 拿完整退出码 | [ADR 0147](docs/adr/0147-object-names-in-process-first.md) |
| 2026-12-12 | 第十一批 25 道问异常怎么交给程序，记分单算一项（整卷满分 29）：记录和上下文放在出错线程自己的栈上；栈用完在离底「1 + 保底」页处报，底座现在的规则要改 | [ADR 0146](docs/adr/0146-exceptions-delivered-like-real-windows.md) |
| 2026-12-12 | 底座能执行系统调用：进出时换 gs 的三格，编号从 ntdll.dll 读，低 8 GB 留给 Windows 代码，写文件、结束程序、启动参数照真 Windows | [ADR 0128](docs/adr/0128-swap-gs-slots-on-every-crossing.md)～[0133](docs/adr/0133-start-data-and-direct-imports.md) |
| 2026-12-12 | 程序的内存记在本进程的一张表里，共享内存、文件映射、写时复制照真 Windows | [ADR 0135](docs/adr/0135-own-page-table-for-program-memory.md)、[0136](docs/adr/0136-sections-and-first-write-copies.md) |
| 2026-12-12 | 底座能映射 exe、dll：每个文件摆一份、第一次要用时定地址；标准答案 800 道；k7 的 20 个 dll 多花约 3 毫秒 | [ADR 0137](docs/adr/0137-images-laid-out-once-placed-on-first-use.md) |
| 2026-12-12 | 底座自己放的 exe 和 ntdll.dll 也进了内存表，程序查得到 | [ADR 0139](docs/adr/0139-loader-places-images-through-the-memory-table.md) |
| 2026-12-12 | 底座的进程数据块、线程数据块和启动参数也进了内存表，和真 Windows 查到的一样（故意不照做的一道：启动参数从块的开头放） | [ADR 0140](docs/adr/0140-process-and-thread-blocks-in-the-memory-table.md) |
| 2026-12-12 | 底座的保护页照真 Windows：碰一次就去掉，系统调用碰到时照各自的答案回答 | [ADR 0141](docs/adr/0141-guard-pages-once-and-stack-growth.md) |
| 2026-12-12 | 底座的线程栈照真 Windows 摆，Windows 代码在自己的栈上跑，回 Mac 这边换回 Mac 线程的栈；栈碰到保护页往下长，程序收不到异常 | [ADR 0143](docs/adr/0143-thread-stacks-from-the-memory-table.md)、[0144](docs/adr/0144-windows-code-runs-on-its-own-stack.md) |
| 2026-12-12 | 底座能查进程、查系统、查时间（NtQueryInformationProcess、NtQuerySystemInformation、NtQuerySystemTime），保留的格子照量出来的填、系统不写的字节也不写，20 道题全对；故意改坏 30 处都抓住 | [ADR 0149](docs/adr/0149-query-calls-fill-reserved-fields-by-measurement.md) |
| 2026-12-12 | 底座有了线程对象，能查线程（NtQueryInformationThread）：先看类别、再看长度、再看句柄、最后看权限，18 道题全对 | [ADR 0150](docs/adr/0150-thread-objects-and-thread-queries.md) |
| 2026-12-12 | 底座记住每条线程当的是哪个 Windows 线程，主线程进 exe 入口前登记：查当前线程从哪开始跑答得出了 | [ADR 0152](docs/adr/0152-main-thread-starts-at-exe-entry.md) |
| 2026-12-12 | 底座有了进程的令牌，能查令牌（NtQueryInformationToken）：先看类别，再看句柄和权限，最后看长度，15 道题全对 | [ADR 0154](docs/adr/0154-process-token-and-token-queries.md) |
| 2026-12-12 | 底座能查卷：答是哪类设备，Mac 的文件、管道、终端各对应磁盘、管道、控制台，18 道题全对 | [ADR 0156](docs/adr/0156-volume-device-information.md) |
| 2026-12-12 | 底座有了盘符和文件名：\??\X:\… 先拆开查写法，再在 Mac 上不分大小写地找；能按名字查属性，26 道题全对 | [ADR 0157](docs/adr/0157-drive-letters-and-file-names.md) |
| 2026-12-12 | 底座能打开已有的文件和文件夹（NtOpenFile）：先查参数，再按名字找，Mac 上照要的权限打开，29 道题全对；共享方式还没管 | [ADR 0158](docs/adr/0158-open-existing-files.md) |
| 2026-12-12 | 底座有了名字空间：按名字打开目录和 section（NtOpenDirectoryObject、NtOpenSection）、带名字建 section，51 道题全对；名字跟着句柄活，视图还映射着也没；故意改坏 36 处都抓住 | [ADR 0147](docs/adr/0147-object-names-in-process-first.md) |
| 2026-12-12 | 底座的栈用完照真 Windows：离预留的底「1 + 保底」页处报，保底那几页提交，最底下一页只预留（64 位默认保底 2 页）；故意改坏 14 处都抓住 | [ADR 0146](docs/adr/0146-exceptions-delivered-like-real-windows.md) |
| 2026-12-12 | 底座第 ① 关过了：自己编的最小 exe 打印一行字、退出码 0，进程里没有 Wine 的 unix 侧代码和 wineserver；没走 ntdll.dll 自己的启动流程 | [ADR 0133](docs/adr/0133-start-data-and-direct-imports.md) |
| 2026-12-12 | 底座单题 21 / 28：写了的 21 种调用，题经钉死的 k6 ntdll.dll 的入口在 x86_64 上全对；check-base.sh 每次都跑 | [ADR 0130](docs/adr/0130-score-single-calls-and-whole-probe.md) |
| 2026-12-12 | 底座的共享内存改用删了名字的临时文件：macOS 不许 shm_open 的内存执行，映像在 x86_64 上映射不了；arm64 上映射 20 个 dll 多花约 3 毫秒 | [ADR 0160](docs/adr/0160-section-memory-in-unlinked-temp-files.md) |
| 2026-12-12 | 能挪的映像第一次放，躲开文件里写的地址（真 Windows 随机放） | [ADR 0161](docs/adr/0161-movable-images-avoid-their-preferred-base.md) |
| 2026-12-12 | DXMT 的 D3D12 测试版不用另钉提交：我们钉的 v0.81 就是主分支最新的，打开编译开关再编一份；DLSS 那部分的许可证（LGPL、nvapi 头文件 MIT）和对游戏的影响查清了 | [ADR 0148](docs/adr/0148-dxmt-d3d12-same-source-build-flags.md) |
| 2026-12-12 | 用户更正了短链的原则：不数层数，把闲着的性能放出来。草案每层问三句并用已有数字填了，性能地图提到最前，原跨进程原型变成候选之一 | [ADR 0142](docs/adr/0142-short-chain-releases-idle-performance.md) |
| 2026-12-12 | CI 上底座的 x86_64 测试拿不到低地址：照 Wine 补链接参数 -no_huge（Xcode 15.3 起要有），出错时报那一段实际在哪、程序被挪了多少 | [ADR 0132](docs/adr/0132-low-addresses-and-entry.md) |
| 2026-12-12 | 底座第 ② 关定路：整卷导入 12 个 dll，走 ntdll.dll 自己的启动流程（LdrInitializeThunk），不自己写装载器；还差 13 种系统调用、9 种 unix 调用 | [ADR 0162](docs/adr/0162-gate-2-through-ntdll-startup.md) |
| 2026-12-12 | 底座能走 ntdll.dll 自己的启动流程了（keainie-base --ntdll-start）：hello.exe 进去跑了 17 个系统调用、经 unix 调用打出 Wine 的提示，然后崩在线程数据块（Wine 要 0x3800 字节、要先填好几项），下一步照 Wine 排；debug 编译时某种内存布局下会卡在 Rosetta 里，记进困难地图 | [ADR 0162](docs/adr/0162-gate-2-through-ntdll-startup.md) |
| 2026-12-12 | 底座里映像问过「放在哪」，那个地方一直占着、第一次映射直接用，修好 CI 上偶尔答错的 NtQuerySection/image_info_entry；程序自己要那里照样给，映像没了就还回去 | [ADR 0161](docs/adr/0161-movable-images-avoid-their-preferred-base.md) |
| 2026-12-12 | 底座线程数据块照 Wine 排到 0x3800：hello.exe 走 ntdll.dll 自己的启动流程不崩了，ntdll.dll 初始化走完，停在找不到 kernel32.dll（还没配盘符）；debug 编译的卡死是同一个原因，也没了 | [ADR 0162](docs/adr/0162-gate-2-through-ntdll-startup.md) |
| 2026-12-13 | 32 位 DXMT 画图提速：编 32 位的 GCC 用 SJLJ 异常，带清理动作的函数每次进出都要登记；不用异常的文件关掉以后 32 位 bgfx 快 67～81%，64 位不变，版本 k2，发布等用户同意 | [ADR 0163](docs/adr/0163-dxmt-32bit-without-sjlj-registration.md) |
| 2026-12-13 | 底座配好盘：Z: 是 Mac 的根，C: 是底座自己的文件夹，C:\windows\system32 只读地挂运行时的 dll。hello.exe 找到了 kernel32.dll，停在 c0000022：Wine 的 ntdll 打开 dll 只要读权限，真 Windows 不给建能执行的映像 section；给 Wine 加 FILE_EXECUTE 的补丁试过，下一处是 API 集合表 | [ADR 0164](docs/adr/0164-drives-for-ntdll-start.md) |
| 2026-12-13 | 底座照 Wine 的 unix 侧放 API 集合表（只读映射 apisetschema.dll，.apiset 节填进 PEB）。用带补丁的 ntdll.dll 跑 hello.exe，kernel32、kernelbase、ucrtbase 都映射进来了，崩在 kernelbase 的 init_locale：下一处是 NLS 表的两个调用。check-base 198 个通过 | [ADR 0165](docs/adr/0165-api-set-table-in-the-peb.md) |
| 2026-12-13 | 底座照 Wine 的 unix 侧给 NLS 表（两个调用只读映射 share/wine/nls 里的表）。Wine 清新线程的栈从最低处写、越过了保护页，给 Wine 的补丁草稿先一页页往下碰（base/wine-patches，不进运行时）。hello.exe 走到还没做的 NtContinue。check-base 207 个通过 | [ADR 0166](docs/adr/0166-nls-tables-and-stack-probe.md) |
| 2026-12-12 | Keainie 直接启动的 Chromium 程序也自动加 --in-process-gpu，规则和补丁 0003 一样；每次启动多花 0.2～0.5 毫秒。在真的 Wine（k7）上用探针确认：开关紧跟程序名、只加一次，要打开的文件和 -- 后面的参数不动，没特征的、登记成 0 的不加 | [ADR 0138](docs/adr/0138-chromium-switch-on-direct-launch.md) |
| 2026-12-12 | 环境的盘符（G:～Y:）用完时，收回指向已经不在了的文件夹的那个，用户不用再自己删链接；外接盘没接上的、共享盘、还在用的不收 | [ADR 0151](docs/adr/0151-reclaim-drive-letters-whose-folder-is-gone.md) |
| 2026-12-12 | 启动程序只查要用的那一个运行时，不再把装着的都跑一遍 wine --version：arm64 上量，keainie run 自己多花的从约 143 毫秒降到约 19 毫秒 | [ADR 0155](docs/adr/0155-pick-one-runtime-without-running-it.md) |
| 2026-12-12 | 启动程序再快 12 毫秒：找标记用 memchr，启动前不再扫所有进程，非零退出时只认之后才开始的同名进程；arm64 上 keainie run 21.7 → 9.9 毫秒 | [ADR 0159](docs/adr/0159-faster-marker-search-and-no-scan-before-launch.md) |
| 2026-12-13 | 底座做了 NtContinue：照一份 CONTEXT 换掉寄存器接着执行。hello.exe 经 Wine 的 ntdll 自己的启动流程打出一行、退出码 0（要带补丁的 ntdll）；整卷探针也进了自己的 main，停在还没做的 NtCreateFile。check-base 216 个通过 | [ADR 0167](docs/adr/0167-nt-continue.md) |
| 2026-12-13 | 底座建文件（NtCreateFile）：单题 21 → 22。标准答案加第二十批 31 道（建文件夹、清空、关上时删掉；不是空的文件夹关上以后还在）。整卷探针建好了临时文件夹，答到第 208 道（180 道对上），卡在开管道 | [ADR 0168](docs/adr/0168-create-files.md) |
| 2026-12-13 | 底座建事件（NtCreateEvent）：先出第二十一批 20 道题让真 Windows 答，名字照 section 那一套。单题 22 / 28 → 23 / 29；整卷（带改动的 ntdll）对上 180 → 187 道，还差复制句柄、读文件、查对象、开管道 | [ADR 0169](docs/adr/0169-create-events.md) |
| 2026-12-13 | DXMT 的 D3D12 测试版能编、能跑：去掉 GetCachedBlob 的 abort 后，bgfx 的 D3D12 每帧 1600 次绘制约 958 fps，现在用的 vkd3d 约 391 fps，每帧 CPU 少约 65%，画面和 D3D11 一样，还能按 12_x 建设备；默认不变，还没做成可选组件 | [ADR 0170](docs/adr/0170-dxmt-d3d12-preview.md) |
| 2026-12-13 | 底座复制句柄（NtDuplicateObject）：先出第二十二批 25 道题让真 Windows 答，当前进程、线程的伪句柄也能复制成真句柄。单题 23 / 29 → 24 / 30；整卷（带改动的 ntdll）对上 187 → 196 道，还差读文件、查对象、开管道 | [ADR 0171](docs/adr/0171-duplicate-handles.md) |
| 2026-12-13 | 底座读文件（NtReadFile）：先出第二十三批 40 道题让真 Windows 答，读到末尾也写结果、触发事件。单题 24 / 30 → 25 / 31；整卷（带改动的 ntdll）对上 196 → 202 道，还差查对象、开管道 | [ADR 0172](docs/adr/0172-read-files.md) |
| 2026-12-13 | 底座开管道（NtCreateNamedPipeFile）：先出第二十四批 60 道题让真 Windows 答，一个实例是一对 Mac 套接字。单题 25 / 31 → 26 / 32；整卷（带改动的 ntdll）越过 CreatePipe，答到第 591 道、对上 584 道，停在程序碰保护页 | [ADR 0173](docs/adr/0173-named-pipes.md) |
| 2026-12-13 | B111 前半：程序所在的 Mac 文件夹不在任何盘上时，直接用 wine 启动不再崩溃（原来 64、32 位都是退出码 139），32 位用相对路径也能启动了；程序找得到自己和旁边的文件。带盘符的老路输出一字不差，Wine 自带的 path、env、module 测试失败数不变。补丁 0012，随 k8 | [ADR 0174](docs/adr/0174-paths-outside-every-drive.md) |
| 2026-12-13 | 底座把保护页异常交给程序：整卷越过保护页，答到第 902 道、对上 835 道（原来第 591 道、584 道）；单题 26 / 32 不变 | [ADR 0175](docs/adr/0175-guard-page-exceptions-to-the-program.md) |
| 2026-12-13 | 底座答处理器信息：先出第二十五批 7 道题让真 Windows 答，64、32 位和两个版本一字不差；整卷越过 GetSystemInfo，答到第 1014 道、对上 903 道（原来第 902 道、835 道）；单题 26 / 32 不变 | [ADR 0176](docs/adr/0176-processor-information.md) |
| 2026-12-13 | 底座答文件读写到哪了：先出第二十六批 38 道题让真 Windows 答；单题 26 / 32 → 28 / 34，整卷答到第 1052 道、对上 978 道（原来 903 道），读写文件对不上的从 56 道降到 19 道 | [ADR 0177](docs/adr/0177-file-position.md) |
| 2026-12-13 | 32 位程序不再经 start.exe 转一道：只能走 WoW64 的 Wine（k1～k7、上游 Wine 11）启动时设 WINEARCH=wow64，命令行和 64 位一样，启动 273 → 95 毫秒；前台那一半等屏幕解锁再看 | [ADR 0178](docs/adr/0178-32-bit-programs-without-start-exe.md) |
| 2026-12-13 | 底座等一个东西触发：先出第二十七批 32 道题让真 Windows 答；单题 28 / 34 → 29 / 35，整卷答到第 1085 道、对上 1021 道（原来 978 道），建事件对不上的从 8 道降到 1 道 | [ADR 0179](docs/adr/0179-wait-for-single-object.md) |
| 2026-12-13 | 底座给文件系统下命令，先做看一眼管道里的数据（不取走）：题挪成单题也能问，第二十八批 15 道让真 Windows 答；单题 29 / 35 → 30 / 36，整卷对上 1021 → 1026 道，管道里写的看得到了，写文件对不上的只剩控制台 | [ADR 0180](docs/adr/0180-fs-control-pipe-peek.md) |
| 2026-12-13 | 底座让线程睡一会儿（程序里的 Sleep）：先出第二十九批 13 道题让真 Windows 答；单题 30 / 36 → 31 / 37，整卷答到第 1097 道、对上 1039 道（原来 1026 道），新题全对 | [ADR 0181](docs/adr/0181-delay-execution.md) |
| 2026-12-13 | B97 下一步：拿 bgfx 自带的 56 个示例当真的 D3D12 程序逐个跑（示例用 DXIL 着色器）：DXMT 测试版跑通 54 个、现在用的 vkd3d 55 个，DXMT 那 37 处没写完的一处都没碰到，只差一个着色器翻不过去；屏幕锁着，画面还没看 | [ADR 0182](docs/adr/0182-dxmt-d3d12-bgfx-examples.md) |
| 2026-12-13 | 底座会查、设句柄的「继承」「保护不让关」两个标志和对象的基本信息（程序里的 GetHandleInformation、SetHandleInformation）：先出第三十批 56 道题让真 Windows 答；单题 31 / 37 → 33 / 39，整卷答到第 1153 道、对上 1113 道（原来 1039 道），复制句柄、关保护的句柄那 18 道对上了；顺手修了睡 0 那几道题在忙的机器上两遍答得不一样 | [ADR 0183](docs/adr/0183-handle-flags-and-object-info.md) |
| 2026-12-13 | 底座启动时把 ntdll.dll 放进 \KnownDlls，和真 Windows 一样程序打得开；整卷对上 1113 → 1120 道，名字空间那几道对上了；经 kernel32 带名字建东西还不行，下一轮先出题问会话目录 | [ADR 0184](docs/adr/0184-ntdll-in-known-dlls.md) |
| 2026-12-13 | 底座有了会话目录和 Local、Global 这些链接，程序在会话 1 里跑（和真 Windows 上的普通程序一样）：经 kernel32 带名字建事件、共享内存走得通了；单题 33 / 39 → 34 / 40，整卷对上 1120 → 1173 道 | [ADR 0185](docs/adr/0185-session-directory-and-symbolic-links.md) |
| 2026-12-13 | B97：DXMT 的 D3D12 测试版在 bgfx 的 54-s2h 上翻不过一个着色器，找到原因（翻块的顺序不对）并修好；56 个示例现在 55 个一直跑、1 个自己画完退出，和现在默认用的 vkd3d 一样。画面还没看（屏幕锁着） | [ADR 0186](docs/adr/0186-dxmt-dxil-block-order.md) |
| 2026-12-13 | 标准答案机上两处偶发修好了：栈溢出那组只在开着 AMX（Intel 新处理器上一块 8 KB 的寄存器）的机器上崩，是真 Windows 本来就这样，这种机器上跳过这组；32 位映像那道放不下就换个文件重来。底座分数不变（1173） | [ADR 0187](docs/adr/0187-answers-on-amx-machines.md) |
| 2026-12-13 | 整卷不再在「结束进程」那组把自己结束（底座还不会开子进程，原来拿到空句柄），往后多答 14 道、对上 1193 道（按调用算 27 / 41）；以前只拿 2022 一份比，少算了 5 道，改照官方比法 | [ADR 0188](docs/adr/0188-whole-probe-past-terminate.md) |
| 2026-12-13 | 底座会把「读写了坏地址」交给程序自己处理了（以前直接崩），很多程序靠它干活；整卷多对 6 道，对上 1199 道，停在除以零 | [ADR 0189](docs/adr/0189-access-violations-to-the-program.md) |
| 2026-12-13 | 测试版里带上了「DLSS 转苹果 MetalFX」那部分，默认关着；关着时程序看到的和没装一样，也不变慢；打开后程序会以为是 NVIDIA 显卡。DLSS 本身还没有游戏能测 | [ADR 0190](docs/adr/0190-dlss-to-metalfx-preview.md) |
| 2026-12-13 | 程序除以零、碰到断点和坏指令时，底座也交给程序自己处理了（以前直接崩）；整卷第一次经底座从头跑到尾，对上 1207 / 1325 道（同一份题现在的 Wine 中途就崩了） | [ADR 0191](docs/adr/0191-traps-to-the-program.md) |
| 2026-12-13 | 程序做除法时商太大放不下，底座会照真 Windows 报「整数溢出」了（以前当成除以零）；整卷对上 1208 / 1325 道 | [ADR 0192](docs/adr/0192-divide-overflow.md) |
| 2026-12-13 | 程序自己抛出的异常，交给处理函数时的标志和处理顺序改得和真 Windows 一样（改的是 Wine 那边，草稿，还没进默认运行时）；整卷对上 1214 / 1328 道 | [ADR 0193](docs/adr/0193-raised-exceptions-in-ntdll.md) |
| 2026-12-13 | 底座的成绩单分开记：只换底座对上 1208 道，再加给 Wine 打的补丁对上 1214 道，看得出哪些是底座自己做到的 | [ADR 0193](docs/adr/0193-raised-exceptions-in-ntdll.md) |
| 2026-12-13 | 中文候选窗口：查清了 Mac 输入法只在打第一个字时定候选窗口的左右位置，所以 Wine 那边要在第一个键之前就把位置算对；修正还要在 Wine 里实测 | [ADR 0134](docs/adr/0134-ime-position-before-each-key.md) |
| 2026-12-13 | 底座会开第二条线程了：程序开线程、等它结束、拿它的退出码都和真 Windows 一样，等的时候真的睡着不空转；整卷多对 22 道，只换底座对上 1230 道、再加 Wine 补丁 1236 道（共 1328） | [ADR 0194](docs/adr/0194-second-thread.md) |
| 2026-12-13 | 底座能打开程序自己的「令牌」（程序查自己是哪个用户、有什么权限时要用），也会触发事件；底座照普通用户、没提权的账号答题，因为游戏一般这样跑；出题这边也改了，普通用户和管理员答得一样；整卷多对 34 道，只换底座对上 1264 道、再加 Wine 补丁 1270 道（共 1347） | [ADR 0195](docs/adr/0195-open-process-token.md) |
| 2026-12-13 | 底座给程序的进程号不再是 0：用 Mac 的进程号乘 4，和真 Windows 一样是 4 的倍数，同时开几个程序也不撞号（程序常拿它起临时文件夹的名字）；程序查自己的优先级、能用哪些处理器也答得上了；整卷多对 15 道，只换底座对上 1279 道、再加 Wine 补丁 1285 道（共 1360） | [ADR 0196](docs/adr/0196-process-id.md) |
| 2026-12-13 | 诊断报告不再把「Mac」这种认不出是谁的电脑名当隐私抹掉（以前电脑名恰好叫 Mac 时，报告里每个 Mac 都被抹了）；带人名的电脑名照样抹 | [ADR 0197](docs/adr/0197-generic-host-names-are-not-private.md) |
| 2026-12-13 | 中文输入法的候选窗口补丁在 Wine 里真跑了一次：原来跑到屏幕角落的 4 种都回到了窗口附近，但还没对准光标（偏 36～130 点），有一种比原来还差，所以这次不放进运行时，接着查 | [ADR 0134](docs/adr/0134-ime-position-before-each-key.md) |
| 2026-12-13 | 底座有了注册表（先只放在内存里）：程序打开、新建、删除注册表的键，写值、读值，都和真 Windows 答得一样；考卷里注册表那 37 道全对，整卷对上的从 1285 道涨到 1322 道 | [ADR 0198](docs/adr/0198-registry-in-memory.md) |
| 2026-12-13 | 自动跑输入法测试的脚本更稳了：读不到「电脑多久没人动」时一律当成有人在用、停下，不会在你用电脑时乱打字；恢复和 Codex 合作，这次只派 3 题 | [docs/codex-tasks.md](docs/codex-tasks.md) |
| 2026-12-13 | 底座能回答「程序自己用了多少内存」「电脑还剩多少内存」「时钟多久跳一次」了：很多游戏启动时会问；考卷新加 18 道（先在两台真 Windows 上问了三轮），全对，整卷对上的从 1322 道涨到 1341 道（共 1382 道） | [ADR 0199](docs/adr/0199-memory-counters.md) |
| 2026-12-13 | 底座的注册表能列出一把键下面有哪些子键、哪些值，也能查键本身（程序启动时常用来找自己的设置、看装了哪些组件）；考卷新加 47 道（在两台真 Windows 上问了两轮），全对，整卷对上的从 1341 道涨到 1388 道（共 1429 道） | [ADR 0200](docs/adr/0200-registry-listing.md) |
| 2026-12-13 | 底座回答「电脑还剩多少内存」时不再多报：Mac 的「预读页」本来就算在空闲页里，原来又加了一遍（这台机器上多报约 42 MB）；Codex 审代码找到的 | [ADR 0199](docs/adr/0199-memory-counters.md) |
| 2026-12-13 | 考卷更稳了：32 位程序查注册表时，答案会因为编译器把缓冲区放在哪而不一样（顾问在一台 Windows 11 桌面机上发现的 7 道）；现在缓冲区固定对齐，换什么编译器答案都一样；别的题下一组底座一起查 | [ADR 0200](docs/adr/0200-registry-listing.md) |
| 2026-12-13 | 定下新底座和 Wine 的关系：不是抄 Wine，Wine 的代码只用来和借来的那几个 Wine 文件接上；Windows 该怎么做只看文档和真 Windows 的答案，底座里面按快和简单自己设计；下一组底座先量速度，和现在的 Keainie Wine 比 | [ADR 0201](docs/adr/0201-wine-source-only-for-the-interface.md) |
| 2026-12-13 | 写下这个项目的「第一性」：目的是一个人只有一台 Mac 也能和朋友玩同一个 Windows 游戏；唯一的标准是真 Windows 怎么回答；中间每多一层都要用测量数据说明为什么不能少；以后每个决定都要能从这三条推出来 | [ADR 0202](docs/adr/0202-first-principles.md) |
| 2026-12-13 | 中文输入法的候选窗口补丁第二版在 Wine 里测了：大多数程序里候选窗口已经准确地跟着光标（和 Mac 自己的程序一样）；浏览器、游戏聊天框那一种，第一次打字时还停在窗口左下角，接着查，还不放进运行时 | [ADR 0134](docs/adr/0134-ime-position-before-each-key.md) |
| 2026-12-13 | 第一次量了新底座的速度，和现在的 Keainie Wine 比：读注册表、复制句柄这类要问 Wine 后台进程的，新底座快 18～134 倍；程序启动到退出 53 毫秒（Wine 第一次打开要 4.6 秒）；但看时间这类最便宜的调用，新底座还慢 10～43%，下一轮先修 | [ADR 0203](docs/adr/0203-base-performance-column.md) |
| 2026-12-13 | 新底座会看时间了（游戏每帧都要用的那种，NtQueryPerformanceCounter）：和真 Windows 的 15 道题答得一样，速度和现在的 Keainie Wine 一样（66 对 65 纳秒）；还更正了上一次的测量：Wine 第一次打开程序约 1 秒，不是 4.6 秒，新底座和 Wine 启动差不多快 | [ADR 0204](docs/adr/0204-performance-counter.md) |
| 2026-12-13 | 新底座让程序「睡一下」「等一个已经好了的东西」更快了：睡 0 从 273 纳秒到 240，等从 96 到 59，现在都比 Keainie Wine 快（Wine 247、92）；考卷分数没变 | [ADR 0205](docs/adr/0205-read-the-clock-only-when-needed.md) |
| 2026-12-13 | 查清了 Keainie 第一次打开一个程序为什么要 1 秒：Keainie 自己几乎不花时间，是 Wine 在后台挨个起它的服务（约 0.9 秒），之后再打开只要 0.08 秒；怎么省还在选路子 | [ADR 0206](docs/adr/0206-where-the-first-second-goes.md) |
| 2026-12-13 | 修好了量启动时间的方法：以前每次多算约 30 毫秒（是量的脚本自己晚发现程序退出），改对后底座启动 52 毫秒、Wine 已在跑时 59、第一次打开 1005；失败的那次不再算进去 | [ADR 0207](docs/adr/0207-measure-the-exit-not-the-poll.md) |
| 2026-12-13 | 跑分结果里每一边都写失败了几次、一共跑了几次 | [ADR 0207](docs/adr/0207-measure-the-exit-not-the-poll.md) |
| 2026-12-13 | 新底座看一次时间从 73 纳秒降到 55 纳秒（Wine 52）：查出大半时间花在换算上，改成直接读系统时钟；考卷分数不变 | [ADR 0208](docs/adr/0208-where-a-cheap-call-spends-its-time.md) |
| 2026-12-13 | 问了真 Windows 开子进程的 15 道题（四台服务器、一台 Windows 11、Wine 答得一样），新底座下一步照着学会开子进程；考卷 1398 / 1459 | [ADR 0209](docs/adr/0209-ask-windows-about-child-processes.md) |
| 2026-12-13 | 关掉程序后 Wine 的后台进程再留 30 秒：这期间再打开同一个环境里的程序从约 1 秒变成约 0.1 秒；改设置时空着就先停，有程序就等；不想留用 env set --linger 0 | [ADR 0210](docs/adr/0210-keep-the-session-30-seconds.md) |
| 2026-12-13 | 新底座学会开子进程：程序开别的程序、等它结束、拿回完整的退出码都对了；开子进程的 15 道对了 12 道，结束进程的 15 道对了 14 道（以前都开不了）；考卷 1398 → 1424 / 1459 | [ADR 0211](docs/adr/0211-base-starts-child-processes.md) |
| 2026-12-13 | 关掉程序后留着的 Wine 会话，只在连续几次都确认空着时才停，读不全、安装程序还在装时都不停，不会误关正在运行的程序；以后分探路和定型两种轮，探路允许失败 | [ADR 0210](docs/adr/0210-keep-the-session-30-seconds.md)、[ADR 0212](docs/adr/0212-explore-rounds-and-lighter-records.md) |
| 2026-12-13 | 新底座开的子程序退出时，退出码不会再被晚到的结束请求改掉，结束请求也不会误伤别的进程；第一次试着在新底座上直接跑 Wine 自带的命令行程序，sort、findstr、cmd、reg 不改就能跑 | [ADR 0211](docs/adr/0211-base-starts-child-processes.md) |
| 2026-12-13 | 定下界面要能换语言：以后界面上的字放进单独的语言文件，先中文和英文，别的语言放个文件就能加；查清了 Wine 后台那 3% CPU 是手柄驱动在不停查手柄，下一版运行时再改 | [ADR 0213](docs/adr/0213-ui-text-in-replaceable-language-files.md) |
| 2026-12-13 | 给新底座出了 11 道「列文件夹」和「查文件大小」的题，真 Windows 答好了；顺带发现 Wine 列文件夹时缓冲区不够会漏掉一个文件，新底座会照真 Windows 做；考卷 1424 / 1470 | [攻坚手册](docs/base-handbook.md) |
| 2026-12-13 | 新底座会回答「这个文件多大、是不是文件夹」了；考卷 1426 / 1470 | [攻坚手册](docs/base-handbook.md) |
| 2026-12-13 | 新底座会列文件夹了：Windows 自带的 dir 命令能在新底座上列出文件；考卷 1434 / 1470，按调用 41 / 48 | [攻坚手册](docs/base-handbook.md) |
| 2026-12-13 | 新底座第二轮探路：命令行里列文件、看文件、建删文件夹能用了，外部命令还卡在起始环境；带窗口的程序还差整张窗口系统调用表 | [攻坚手册](docs/base-handbook.md) |
| 2026-12-13 | 新底座列文件夹修了两处：盘的根不再把环境外面的文件夹信息交给程序；dir *.* 能列出没扩展名的文件了 | [攻坚手册](docs/base-handbook.md) |
| 2026-12-13 | Keainie.app 的界面文字开始放进语言文件：先有中文和英文，用户自己放一个文件就能改字、加语言；系统设置里能给 Keainie 单独选语言 | [ADR 0213](docs/adr/0213-ui-text-in-replaceable-language-files.md) |
| 2026-12-13 | 新底座第四十二批题：问了真 Windows 子进程怎么拿到父进程给的标准输入输出、管道的分配量怎么算；考卷 1476 道，底座 1434 | [攻坚手册](docs/base-handbook.md) |
| 2026-12-13 | 新底座答对了管道的文件信息：考卷 1438 / 1476，按调用 42 / 48 | [攻坚手册](docs/base-handbook.md) |
| 2026-12-13 | 量了 Wine 开一扇窗要做什么（建窗口约 70 毫秒、显示约 170 毫秒，慢在输入法窗和 Cocoa 主线程），定了新底座的窗口层自己写（ADR 0214） | [ADR 0214](docs/adr/0214-own-window-layer.md) |
| 2026-12-13 | 语言文件更结实了（Codex 审出的 7 处都修了），App 主窗口、常用按钮、诊断报告这些字也能换语言了 | [ADR 0213](docs/adr/0213-ui-text-in-replaceable-language-files.md) |
| 2026-12-13 | 底座开的子进程能拿到父进程给的标准输入输出和文件、管道了，cmd 里的 echo zz | sort 能出结果 | [ADR 0211](docs/adr/0211-base-starts-child-processes.md) |
| 2026-12-13 | 考卷加了 39 道「同时等几个东西」的题，答案来自真 Windows；底座下一步照着做，cmd 的管道就不会丢输出了 | [攻坚手册](docs/base-handbook.md) |
| 2026-12-13 | 探路：GitHub 上的真 Windows 能开窗口，窗口收到的消息两台一模一样，以后的窗口题可以在那里出 | [ADR 0214](docs/adr/0214-own-window-layer.md) |
| 2026-12-13 | App 的界面文字全部能换语言了（启动设置、导入注册表、运行窗口都有英文） | [ADR 0213](docs/adr/0213-ui-text-in-replaceable-language-files.md) |
| 2026-12-13 | 底座能同时等几个东西了（39 道和真 Windows 一样，整卷 1480 / 1515），cmd 的管道不再丢输出 | [ADR 0179](docs/adr/0179-wait-for-single-object.md) |
| 2026-12-13 | 第四十四批题：程序一开始拿到的环境变量（真 Windows 给子进程的环境原样到、不添不删） | [攻坚手册](docs/base-handbook.md) |
| 2026-12-13 | 底座说得出程序调了哪个窗口调用（31 种，最先要接的 2 种每个进程都调） | [ADR 0214](docs/adr/0214-own-window-layer.md) |
| 2026-12-13 | 访达里文件类型的名字能换语言（中英各一份 InfoPlist.strings） | [ADR 0213](docs/adr/0213-ui-text-in-replaceable-language-files.md) |
| 2026-12-13 | 第一个进程照真 Windows 的默认环境起（33 个名字、按名字排，用户名电脑名用固定的），整卷 1486 / 1551 | [ADR 0215](docs/adr/0215-first-process-environment.md) |
| 2026-12-13 | 电脑名每个环境第一次起时生成 DESKTOP-XXXXXXX、之后不变，局域网里不撞名 | [ADR 0215](docs/adr/0215-first-process-environment.md) |
| 2026-12-13 | 「全都要」在锁里一起看一起拿，不再拿了又放回去（顾问审出的两处），整卷 1488 / 1553 | [ADR 0179](docs/adr/0179-wait-for-single-object.md) |
| 2026-12-13 | 窗口层第一步：接上每个进程都调的两个窗口调用（回调表、系统 DPI 96），记事本下一个缺全局原子 | [ADR 0214](docs/adr/0214-own-window-layer.md) |
| 2026-12-13 | CLI 的字也从语言文件里取（和 App 同一份、挑语言跟着 App），光盘这一块搬完 | [ADR 0213](docs/adr/0213-ui-text-in-replaceable-language-files.md) |
| 2026-12-13 | 底座的电脑名、C: 盘从会被系统清掉的临时文件夹挪到 ~/.keainie/base（顾问审出的） | [ADR 0215](docs/adr/0215-first-process-environment.md) |
| 2026-12-13 | 自动重置事件触发也上锁，全都要复原到一半时不会被看见、触发不会丢（Codex 审出的） | [ADR 0179](docs/adr/0179-wait-for-single-object.md) |
| 2026-12-13 | 底座有了信号量：建、放、查、等都和真 Windows 答得一样（放 0 个 Wine 都答错），整卷 1510 / 1603；互斥体下一轮 | [ADR 0216](docs/adr/0216-semaphores-and-mutexes.md) |
| 2026-12-13 | 底座有了互斥体：拥有、递归、线程结束时被放弃都和真 Windows 答得一样，第四十六批 50 道全对，整卷 1538 / 1603 | [ADR 0216](docs/adr/0216-semaphores-and-mutexes.md) |
| 2026-12-13 | 窗口层第七步：程序问得到自己在哪个窗口站、哪个桌面（WinSta0、Default，和真 Windows 一样），开窗口的小程序缺的调用 23 → 20 种 | [ADR 0214](docs/adr/0214-own-window-layer.md) |
| 2026-12-13 | 命令行和 App 挑界面语言的规矩对齐了：空设置当没设、用户的语言文件夹两边一样、CR 换行和转义 CLI 读对了（Codex T-245 找出的 20 组不一样） | [ADR 0213](docs/adr/0213-ui-text-in-replaceable-language-files.md) |
| 2026-12-13 | 底座有了全局原子：加、找、删、查都和真 Windows 答得一样（第四十八批 59 道全对），整卷 1597 / 1662，记事本不再卡在第一个缺的调用上 | [ADR 0217](docs/adr/0217-global-atoms.md) |
| 2026-12-13 | 一次等好几个信号量或互斥体时，别的线程查数量不会再看到只拿了一半的样子（Codex 审出的，和真 Windows 一样是一下子的事） | [ADR 0216](docs/adr/0216-semaphores-and-mutexes.md) |
| 2026-12-13 | 底座能告诉程序屏幕多大、边框多宽这些系统设置了：屏幕大小跟着这台 Mac 的显示器，别的照真 Windows 的数 | [ADR 0218](docs/adr/0218-system-metrics.md) |
| 2026-12-13 | 命令行在安装完建 Mac 启动器时说的话能换语言了（中文、英文都有，用户也能自己加） | [ADR 0213](docs/adr/0213-ui-text-in-replaceable-language-files.md) |
| 2026-12-13 | 底座核对借来的 Wine 时也看版本号，换了 Wine 版本就不按旧的约定答，免得答错（顾问审出来的） | [ADR 0218](docs/adr/0218-system-metrics.md) |
| 2026-12-14 | 程序放掉的内存地址底座自己留着，不再还给 Mac：程序再要同一个地址不会偶尔撞上（顾问的建议，专门的测试 200 轮从 149 轮失败到 0） | [ADR 0219](docs/adr/0219-freed-addresses-stay-with-the-base.md) |
| 2026-12-14 | 底座答得出系统颜色了（窗口、按钮、菜单该用什么颜色），照真 Windows 默认主题；记事本在这一类调用上不缺了 | [ADR 0220](docs/adr/0220-system-colors.md) |
| 2026-12-14 | 原子加到上限（同一个名字第 65,536 次）照真 Windows 钉住、删不掉，不再提前没了；整卷 1597 / 1662 → 1614 / 1679 | [ADR 0221](docs/adr/0221-atoms-pinned-at-the-limit.md) |
| 2026-12-14 | 探路 GDI 的前一半（游戏窗口要的画刷、画笔、画图的 DC、重画）：问清了真 Windows 的答案，底座缺的和先后定了，下一步先做 GDI 对象表 | [ADR 0222](docs/adr/0222-gdi-first-half-map.md) |
| 2026-12-14 | 压缩包、Steam 启动器的界面文字搬进语言文件（48 句，配了英文），漏扫的检查修好了，steam sync 的提示补上环境名 | [ADR 0213](docs/adr/0213-ui-text-in-replaceable-language-files.md) |
| 2026-12-14 | 程序要的地址一部分在底座手里时整段占下来、不再先还给 Mac（不会再撞上地址被占），要求高地址的从高往低挑；一道偶发的 32 位题改稳了 | [ADR 0223](docs/adr/0223-hold-partly-spare-ranges.md) |
| 2026-12-14 | 底座给 Wine 的绘图库放好 GDI 对象表：系统自带的画刷、画笔、字体、调色板和系统颜色画刷照真 Windows 答，窗口题对上 130 到 158 | [ADR 0224](docs/adr/0224-gdi-table-and-stock-objects.md) |
| 2026-12-14 | 探路建窗口：没做的窗口调用被当成了成功（两道题是假的对上），窗口过程要底座反过来调用程序，定下先后 | [ADR 0225](docs/adr/0225-window-chain-map.md) |
| 2026-12-14 | 启动器和诊断报告的界面文字搬进语言文件（62 句，配了英文），检查也能看到生成的启动脚本和说明里的中文了 | [ADR 0213](docs/adr/0213-ui-text-in-replaceable-language-files.md) |
| 2026-12-14 | 底座还没做的窗口调用如实答失败，程序不再把它当成建好的窗口、崩掉；窗口题去掉 2 道假的对上 | [ADR 0226](docs/adr/0226-missing-window-calls-answer-failure.md) |
| 2026-12-14 | 窗口类的 31 道题问了真 Windows，两版一样；底座下一步照这个做注册、查、注销窗口类 | [ADR 0227](docs/adr/0227-window-classes-map.md) |
| 2026-12-14 | 窗口类做好了：类的原子放在窗口系统自己的表里（和窗口消息、剪贴板格式共用），注册、查、注销照真 Windows；类的题 38 道对 37 道 | [ADR 0228](docs/adr/0228-window-classes.md) |
| 2026-12-14 | 体检报告（keainie doctor）的文字搬进语言文件，中文不变，换成英文时整份都是英文 | [ADR 0213](docs/adr/0213-ui-text-in-replaceable-language-files.md) |
| 2026-12-14 | 底座能在系统调用里回到程序那一侧执行一段代码再回来了（用户态回调），建窗口要靠它；分数不变 | [ADR 0229](docs/adr/0229-user-callbacks.md) |
| 2026-12-14 | 底座第一次建出了窗口（还看不见）：建窗口时程序收到的四个消息、客户区大小都和真 Windows 一样；窗口题 194 → 197 | [ADR 0230](docs/adr/0230-create-hidden-window.md) |
| 2026-12-14 | 底座里程序看到的时间会走了（以前一直停在 0）：每 15.6 毫秒一格，和真 Windows 一样；整卷 1619 / 1684，窗口探针跑完全程 | [ADR 0231](docs/adr/0231-shared-data-time.md) |
| 2026-12-14 | 给 AI 助手用的 MCP 服务端能说英文了；告诉助手怎么用工具的那些话只用 Keainie 自带审过的版本，外部语言文件改不了 | [ADR 0213](docs/adr/0213-ui-text-in-replaceable-language-files.md) |
| 2026-12-14 | 底座：程序在窗口过程里结束线程时，底座这一侧各层照常收尾、不留挂着的东西；系统调用的速度不变 | [ADR 0232](docs/adr/0232-ending-a-thread-inside-a-callback.md) |
| 2026-12-14 | 底座：程序的窗口能显示出来了，激活、键盘焦点、前台窗口和真 Windows 一样；窗口题 198 到 201 / 225 | [ADR 0233](docs/adr/0233-showing-a-window.md) |
| 2026-12-14 | 底座探路：定了怎么把窗口交给 DXMT 画（unix 库、Mac 驱动的表、主线程只跑界面），三角形小程序在 Wine 加 DXMT 上画对了 | [ADR 0234](docs/adr/0234-handing-windows-to-dxmt.md) |
| 2026-12-14 | 打开文件时的提示、错误和 open --dry-run 打出来的计划能说英文了（换语言文件就能换），中文和原来一字不差 | [ADR 0213](docs/adr/0213-ui-text-in-replaceable-language-files.md) |
| 2026-12-14 | 底座能装 Wine 式 dll 带的 Mac 那一侧的库（unix 库），DXMT 在底座里用 Metal 建起了 D3D11 设备，三角形程序走到建交换链 | [ADR 0235](docs/adr/0235-unix-libraries-of-other-dlls.md) |
| 2026-12-14 | 底座：程序能问出窗口是哪个线程、哪个进程建的，和真 Windows 一样；DXMT 的三角形程序过了建交换链那一关，下一步给它真的 Mac 窗口 | [ADR 0236](docs/adr/0236-whose-window.md) |
| 2026-12-14 | 底座：程序的主线程挪到另一条线程上跑，Mac 的主线程空出来给窗口用（下一步建真窗口）；启动速度、系统调用速度都没变 | [ADR 0237](docs/adr/0237-mac-main-thread-for-mac.md) |
| 2026-12-14 | 命令行 keainie 的帮助、提示和报错都搬进了语言文件（157 句），英文系统下命令行说英文，中文输出和以前一字不差；App 去掉报错开头时中英文都认 | [ADR 0213](docs/adr/0213-ui-text-in-replaceable-language-files.md) |
| 2026-12-14 | 底座：程序的窗口在 Mac 上有了真窗口，DXMT 能在上面挂画图的图层；三角形程序建好了 D3D11 设备和交换链，下一步卡在编着色器 | [ADR 0238](docs/adr/0238-real-mac-window-for-dxmt.md) |
| 2026-12-14 | 底座：第一个画图程序在底座上画出来了，三角形的颜色、每一步的答案和 Wine 一字不差；整个程序 0.39 秒跑完，Wine 要 0.56 秒 | [ADR 0239](docs/adr/0239-triangle-drawn-on-the-base.md) |
| 2026-12-14 | 底座：程序能收发自己的消息了（投递、取、退出消息），空的时候取一次 73 纳秒，Wine 要 299；三角形在真 Windows 上答的和底座一字不差 | [ADR 0240](docs/adr/0240-message-queue-and-real-windows-triangle.md) |
| 2026-12-14 | 底座：头一回跑别人写的程序：Lua 的 33 道对 32 道（差的那道是借来的 Wine 运行库的毛病），SQLite 打开了库、停在锁文件；修了递归深的程序在底座上直接退出 | [ADR 0241](docs/adr/0241-first-real-programs-lua-sqlite.md) |
| 2026-12-14 | 界面多语言：诊断报告里对 Wine 报错的解释、给助手的诊断回答也跟着语言走了，命令行这一块的文字全搬完 | [ADR 0213](docs/adr/0213-ui-text-in-replaceable-language-files.md) |
| 2026-12-14 | 底座：SQLite 跑起来了：做了文件锁和写到盘上（真 Windows 68 道对 64 道），真程序 32 到 39 / 47，SQLite 建表、两万行、改、删、完整性都对，停在 WAL 要改文件大小 | [ADR 0242](docs/adr/0242-file-locks-for-sqlite.md) |
| 2026-12-14 | 底座：SQLite 全对了：做了改文件大小（真 Windows 28 道全对），真程序 39 到 46 / 47，只差一道是借来的 Wine 运行库的毛病 | [ADR 0243](docs/adr/0243-file-end-and-allocation.md) |
| 2026-12-14 | 界面多语言：英文系统里运行日志的最后一行不再半中半英 | [ADR 0213](docs/adr/0213-ui-text-in-replaceable-language-files.md) |
| 2026-12-14 | 底座：几个底座进程之间看得见彼此的文件锁和映射了：别的程序锁住的地方不许读写、映射着的文件不许截短，程序被强行结束以后马上能用；真 Windows 15 道新题对 12 道 | [ADR 0244](docs/adr/0244-shared-table-between-base-processes.md) |
| 2026-12-14 | 底座：几个进程共用的表挪到底座自己的文件夹，开了好几天的程序也不会和新开的各看各的 | [ADR 0244](docs/adr/0244-shared-table-between-base-processes.md) |
| 2026-12-14 | 界面多语言：英文系统里运行日志开头的启动记录（时间、程序、设置这些）也是英文了 | [ADR 0213](docs/adr/0213-ui-text-in-replaceable-language-files.md) |
| 2026-12-14 | 底座：共享方式做了，一个程序不许别人写、不许别人开的文件，别的程序打不开了（真 Windows 26 道全对）；量出 Rosetta 在运行时翻译底座自己的代码，下一步改 | [ADR 0245](docs/adr/0245-share-modes.md) |
| 2026-12-14 | 底座：底座的代码搬进单独的动态库，空程序启动从 59 毫秒降到 32 毫秒（更新后第一次多 0.4 秒），分数不变 | [ADR 0246](docs/adr/0246-base-code-in-a-dylib.md) |
| 2026-12-14 | 主线：给 AI 看的安装说明（AGENTS.md）改成和一行命令安装一致，AI 照着装不会再去装 Rust | [AGENTS.md](AGENTS.md) |
| 2026-12-14 | 底座：程序的线程把栈用完时收到 Windows 的栈溢出异常（以前整个进程崩），事件能复位；整卷 1779 → 1788 / 1844，带上新问的 28 道 1816 / 1872 | [ADR 0247](docs/adr/0247-stack-overflow-and-event-reset.md) |
| 2026-12-14 | 主线：打开注册表文件时的提醒按类别只说一次，英文系统里预览不再是中文 | [ADR 0213](docs/adr/0213-ui-text-in-replaceable-language-files.md) |
| 2026-12-14 | 底座：修好 GitHub 上一直没过的 ci（路径里有符号链接时认不出运行时自己的 unix 库） | [ADR 0235](docs/adr/0235-unix-libraries-of-other-dlls.md) |
| 2026-12-14 | 底座：映射的文件能写回去（NtFlushVirtualMemory），底座整个库一起优化，几乎每样快 2%～11% | [ADR 0248](docs/adr/0248-flush-and-one-codegen-unit.md) |
| 2026-12-14 | CI：GitHub 的 Mac 机器不够、作业没分到机器时自动再排；每轮开头先看 CI | [ADR 0031](docs/adr/0031-ci-smoke.md) |
| 2026-12-14 | 底座：设成关掉时删除，程序能删文件夹了；整卷 1858 / 1937 | [ADR 0249](docs/adr/0249-dispose-on-close.md) |
| 2026-12-14 | 底座：查卷的容量，程序问盘还剩多少地方能答了；整卷 1875 / 1937 | [ADR 0250](docs/adr/0250-volume-capacity.md) |
| 2026-12-14 | 主线：坏的 .reg 文件出错的话也能换语言，英文系统下报英文 | [ADR 0213](docs/adr/0213-ui-text-in-replaceable-language-files.md) |
| 2026-12-14 | 底座：带关掉时删除的文件等别的打开都关了才删，删的前后按名字找不会拿到已经没了的文件；整卷 1876 / 1937、按调用 60 / 69 | [ADR 0249](docs/adr/0249-dispose-on-close.md) |
| 2026-12-14 | 底座：程序能设文件属性和 4 个时间，建文件时带的只读、隐藏留下；整卷 1915 / 1977（多对 37 道）。开发流程 v4：一轮做一块能力，检查合成一条命令 | [ADR 0251](docs/adr/0251-file-attributes-and-times.md)、[ADR 0252](docs/adr/0252-dev-process-v4.md) |
| 2026-12-14 | 底座：删除的边界照真 Windows 补齐（正在删的链接数、有映射的不能删、正在删的不能改名），借来的 SetFileAttributesW 能设属性了；整卷 1945 / 2009 | [ADR 0253](docs/adr/0253-delete-edges-and-set-attributes-access.md) |
| 2026-12-14 | 主线：共享盘出错的 14 句搬进语言文件，英文系统里报英文 | [ADR 0213](docs/adr/0213-ui-text-in-replaceable-language-files.md) |
| 2026-12-14 | 底座：硬链接能建、删除挂在名字上，修掉可能删错名字的隐患；第五十五批 13 道全对，整卷 1962 / 2022 | [ADR 0254](docs/adr/0254-hard-links-and-delete-per-name.md) |
| 2026-12-14 | 底座：记住读过的属性记录，Mac 上没改过不再问；按名字查属性 0.90、列文件夹 0.93，分数不变 | [ADR 0255](docs/adr/0255-remember-records-by-change-time.md) |
| 2026-12-14 | 底座：第 72 类建硬链接带 Flags、两个名字各设删除、查名字的边界；第五十六批 25 道全对，整卷 1987 / 2047 | [ADR 0256](docs/adr/0256-link-flags-and-names.md) |
| 2026-12-14 | 主线：环境配置出错的 14 句搬进语言文件（env::Words）；新工具 locale-move/move.py，T-270 还剩 35 个键 | [ADR 0213](docs/adr/0213-ui-text-in-replaceable-language-files.md) |
| 2026-12-14 | 底座：小游戏题当新靶子（game.c 八段）；设 KEAINIE_USERNAME、先建好游戏存档的用户文件夹，小游戏 20 → 36 / 47 | [ADR 0257](docs/adr/0257-game-probe-and-user-folders.md) |
| 2026-12-14 | 底座：投给自己的按键、鼠标送到窗口过程（取派发参数 0x3001、TranslateMessage 换 WM_CHAR），小游戏 36 → 39 / 47 | [ADR 0258](docs/adr/0258-dispatch-and-translate.md) |
| 2026-12-14 | 底座：窗口改大小、挪位置（AdjustWindowRectEx 走 NtUserCallTwoParam、SetWindowPos 照真 Windows 三种），小游戏 39 → 43 / 47 | [ADR 0259](docs/adr/0259-window-rect-and-set-window-pos.md) |
| 2026-12-14 | 主线：目录布局出错的 8 句搬进语言文件，出错带类型、命令行打印时照语言说（texts::error_text） | [ADR 0260](docs/adr/0260-typed-errors-translated-where-printed.md) |
| 2026-12-14 | 底座：原始输入的登记、读表、设备表照真 Windows 的三十几题，小游戏 43 → 45 / 47 | [ADR 0261](docs/adr/0261-raw-input-registration.md) |
| 2026-12-14 | 底座：注册表的种子，运行时 dll 的注册脚本每个环境跑一次、用到哪把键才展开，hello 不变慢，小游戏 45 → 46 / 47 | [ADR 0262](docs/adr/0262-registry-seed-from-runtime-scripts.md) |
| 2026-12-14 | 底座：注册表种子认运行时每个文件的指纹，原地换了 dll 也重跑（getattrlistbulk，每个进程多 0.8 毫秒） | [ADR 0262](docs/adr/0262-registry-seed-from-runtime-scripts.md) |
| 2026-12-14 | 底座：声音接通，运行时的 unix 库也装、替身成批过桥，共享数据页填上处理器特性，小游戏 46 → 47 / 47 | [ADR 0263](docs/adr/0263-runtime-unix-libraries-and-batched-stand-in.md)、[ADR 0264](docs/adr/0264-processor-features.md) |
| 2026-12-14 | 主线：盘符和数据文件夹出错的 8 句搬进语言文件，出错带类型（WinpathError），英文系统里说英文 | [ADR 0213](docs/adr/0213-ui-text-in-replaceable-language-files.md)、[ADR 0260](docs/adr/0260-typed-errors-translated-where-printed.md) |
| 2026-12-14 | 底座：fail-fast，int 0x29 照真 Windows 马上以 C0000409 结束进程，NtRaiseException 第二次机会以记录里的代码结束，整卷 2022 → 2030 / 2090 | [ADR 0265](docs/adr/0265-fail-fast.md) |
| 2026-12-14 | 底座：替身第二批，字符串小函数做在替身里，查域名、加密连接、打印、手柄的 unix 库装上了；TickCount 按格取整，整卷 2030 / 2090 | [ADR 0266](docs/adr/0266-stand-in-strings.md) |
| 2026-12-14 | 底座：Sleep 用 kqueue 不合并的定时器，Sleep(1) 空闲平均 1.46 → 1.03 毫秒、12 核占满 1.6 → 1.1，CPU 一样 | [ADR 0267](docs/adr/0267-precise-sleep.md) |
| 2026-12-14 | 主线：读快捷方式出错的 4 句搬进语言文件，出错带类型，英文系统报英文 | [ADR 0213](docs/adr/0213-ui-text-in-replaceable-language-files.md) |
| 2026-12-14 | 底座：带超时的等待也用 kqueue 不合并的定时器，WaitForSingleObject(…, 1) 空闲 1.25 → 1.03 毫秒、12 核占满 1.35 → 1.12，叫醒一样快 | [ADR 0268](docs/adr/0268-precise-timed-waits.md) |
| 2026-12-14 | 底座：启动时把能打开的文件数抬高（访达开的进程只有 256），睡和等共用一个 kqueue；软上限 256 时开 1000 个文件句柄从 234 个就失败到全开成 | [ADR 0268](docs/adr/0268-precise-timed-waits.md) |
| 2026-12-14 | 底座：系统时钟的精度照真 Windows 答（17 道对 16），程序要了 1 毫秒时等得短的线程开时间约束调度，12 核占满时 Sleep(1) 1.06～1.11 → 1.019 毫秒；timeBeginPeriod 还进不了 ntdll | [ADR 0269](docs/adr/0269-timer-resolution.md) |
| 2026-12-14 | 底座：替身第三批，换路径的 ntdll_get_unix_file_name 过桥，挂载管理、打印池的 unix 库不缺了，winspool.so 装得上 | [ADR 0270](docs/adr/0270-unix-file-name-bridge.md) |
| 2026-12-14 | 主线：读程序头出错的 8 句搬进语言文件，出错带类型，英文系统报英文，T-270 搬完了 | [ADR 0213](docs/adr/0213-ui-text-in-replaceable-language-files.md) |
| 2026-12-14 | 底座：键盘、鼠标输入走一条路，SendInput 进输入队列，键的状态、光标、消息里的时间和位置照真 Windows，33 道新输入题全对，窗口 285 / 315 | [ADR 0271](docs/adr/0271-input-pipeline.md) |
| 2026-12-14 | 底座：Mac 窗口里的键盘、鼠标进来了，主线程转 AppKit 的事件循环，一条输入线程交给输入管道，TranslateMessage 认 Shift、Caps Lock、Ctrl；新自动题 Mac 输入 42 / 42 | [ADR 0272](docs/adr/0272-mac-events-into-the-input-pipeline.md) |
| 2026-12-14 | 底座：前台、焦点、计时器照真 Windows，SetForegroundWindow、SetFocus、SetTimer，换前台时别的线程在自己取消息时收到，Mac 那边不硬抢；新题 29 道全对，窗口 314 / 344 | [ADR 0273](docs/adr/0273-foreground-focus-timers.md) |
| 2026-12-14 | 主线：程序每次被激活时显示器没变就不重查显示设备（每次省 24 到 46 毫秒），Wine 补丁 0013 先放 patches/wine-pending，激活那条路等屏幕解锁实测 | [ADR 0274](docs/adr/0274-skip-unchanged-display-resync.md) |
| 2026-12-14 | 底座：普通窗口也有 Mac 那一半（显示建、隐藏收、销毁关），DestroyWindow、SW_HIDE、IsWindow 照真 Windows，窗口 314 / 344 → 325 / 352，Mac 输入不用借 D3D 41 / 41 | [ADR 0275](docs/adr/0275-gdi-windows-mac-half-destroy-hide.md) |
| 2026-12-14 | 底座：Mac 窗口照 Windows 样式建，关闭按钮投 SC_CLOSE 交给程序，SendMessageW，取鼠标消息时先命中测试，点后台窗口照程序对 WM_MOUSEACTIVATE 的回答激活或吃掉，落点照 Z 序进子窗口；窗口 325 / 352 → 335 / 362，Mac 输入 44 / 44（点关闭按钮） | [ADR 0276](docs/adr/0276-window-style-close-button-first-click.md) |
| 2026-12-14 | 底座：要画的地方、DC、BeginPaint、FillRect 照真 Windows，WM_PAINT 不排队；每个顶层窗口一块画面，做成 CGImage 设成 Mac 窗口画面图层的 contents，只拷变过的；窗口 335 / 362 → 358 / 377，Mac 输入 47 / 47（读回画的颜色） | [ADR 0277](docs/adr/0277-paint-into-the-mac-window.md) |
| 2026-12-14 | 主线：DXMT 的着色器缓存放进环境自己的文件夹 shader-cache，头一次把环境里有的程序的旧缓存用 SQLite 只读读出来并进新库，核对过才换，旧的不动；k7probe 真 DXMT 实测读了新位置、全中 | [ADR 0278](docs/adr/0278-shader-cache-per-environment.md) |
| 2026-12-14 | 底座：Cmd-Q、Dock 的退出、注销照 Windows 结束会话的规矩先问程序（照 Z 序问、有一个不答应都发 WM_ENDSESSION(FALSE)、答应了再发 WM_CLOSE 让程序自己退、30 秒没退结束），应用委托 KeainieApplicationDelegate；窗口 359 / 378，Mac 输入 53 / 53 | [ADR 0279](docs/adr/0279-quit-asks-the-program.md) |
| 2026-12-14 | 底座：程序拒绝退出以后 5 秒内再按 Cmd-Q 就强制（照重启管理器强制关的次序：照样问、再 WM_ENDSESSION(TRUE)、WM_CLOSE），顾问的意见；Mac 输入 53 / 53 | [ADR 0279](docs/adr/0279-quit-asks-the-program.md) |
| 2026-12-15 | 底座：无边框全屏，GetWindowLong、SetWindowLong、显示器、摆位、置顶照真 Windows，系统调用能答 64 位；Mac 窗口跟着换样式、盖满屏时藏起菜单栏和 Dock；窗口 380 / 405，Mac 输入 61 / 61 | [ADR 0280](docs/adr/0280-borderless-fullscreen.md) |
| 2026-12-15 | 底座：内存 DC、位图、BitBlt、DIB section 照真 Windows（光栅操作 256 种一次做全，单色存黑白里近的），程序内存的安全拷贝一次 32 字节，1080p BitBlt 17.7 到 1.4 毫秒；窗口 395 / 421，Mac 输入 62 / 62 | [ADR 0281](docs/adr/0281-memory-dc-bitblt.md) |
| 2026-12-15 | 主线：运行时、组件的说明、运行时的版本说明、启动时的提示（23 句）搬进语言文件，英文系统里说英文；新工具 locale-move/left.py 数还剩几句（95 句，都是出错时的话） | [ADR 0213](docs/adr/0213-ui-text-in-replaceable-language-files.md) |
| 2026-12-15 | 底座：缩放拷贝、StretchDIBits、SetDIBitsToDevice、GetDIBits 照真 Windows（挑中间那一点、只少一点的去掉最后一点，DIB 的纵坐标从下边数），540p 放到 1080p 一帧 1.5 毫秒；窗口 412 / 441 | [ADR 0282](docs/adr/0282-stretch-blt.md) |
| 2026-12-15 | 底座：画线 CreatePen、MoveToEx、LineTo、Polyline、PolylineTo、Rectangle 照真 Windows（正好一半取小的、终点不画，虚线接着走，边框从右上角逆时针，粗线两头圆的），1080p DIB 上 64 条斜线 2.3 毫秒；窗口 426 / 459 | [ADR 0283](docs/adr/0283-lines.md) |
| 2026-12-15 | 底座：文字 建字体、选字体、GetTextMetrics、量宽、GetTextFace、ExtTextOut 照真 Windows（字号照 VDMX 和 win 行高、lfWidth 横着拉、单数宽居中往左），度量读 Mac 自带字体的表算、CoreText 画字，一屏 7200 个字 8.3 毫秒；窗口 438 / 498 | [ADR 0284](docs/adr/0284-text.md) |
| 2026-12-15 | 主线：装组件、找 DXMT 出错的 25 句照用户的语言说（wine.install.*，keainie_wine::Words 交进 components::install_with），写死的中文 95 到 70 句 | [ADR 0213](docs/adr/0213-ui-text-in-replaceable-language-files.md) |
| 2026-12-15 | 底座：系统参数 SystemParametersInfo、ForDpi 照真 Windows（消息字体 Segoe UI -12、ForDpi 照 DPI 乘除），子系统版本 6 以上的新程序窗口框和 SM_CXFRAME 照新的答；窗口 450 / 510 | [ADR 0285](docs/adr/0285-system-parameters.md) |
| 2026-12-15 | 底座：出错框 MessageBoxW 能弹、有字、按钮能点；自带的 14 个类、找窗口、列窗口、GetWindow、桌面窗口照真 Windows；窗口 458 / 540 | [ADR 0286](docs/adr/0286-message-box.md) |
| 2026-12-15 | 底座：光标和图标照真 Windows（系统光标、换光标、ShowCursor 计数、ClipCursor、DrawIconEx、WM_SETCURSOR），Mac 上换光标样子、关住时只收移动量、切走放开；窗口 508 / 614、Mac 输入 74 / 74 | [ADR 0287](docs/adr/0287-cursor-and-icon.md) |
| 2026-12-15 | 主线：准备环境、启动出错的 31 句照用户的语言说（wine.start.*、每一版环境设置的说明 wine.setting.*），写死的中文 70 到 39 句；五轮复盘 | [ADR 0213](docs/adr/0213-ui-text-in-replaceable-language-files.md) |
| 2026-12-15 | 底座：有名字的事件、互斥体、信号量、file mapping 几个进程共用（NtOpenEvent、NtOpenMutant、NtOpenSemaphore），拥有者没了答 WAIT_ABANDONED；Named/ 30 / 30，整卷 2078 / 2137、按调用 63 / 73 | [ADR 0288](docs/adr/0288-named-objects-across-processes.md) |
| 2026-12-15 | 底座：区域和裁剪（区域对象、IntersectClipRect、ExcludeClipRect、SaveDC、RestoreDC、要画的区域）、ExtCreatePen、SetCapture；窗口 508 / 614 到 695 / 816 | [ADR 0289](docs/adr/0289-regions-and-clipping.md) |
| 2026-12-15 | 底座：禁用窗口（EnableWindow、WindowFromPoint）、控件颜色、父窗口显示时子窗口跟着画；出错框在 Mac 上有字、点确定能关；窗口 695 / 816 到 715 / 836，Mac 输入 81 / 81 | [ADR 0290](docs/adr/0290-disabled-windows-and-message-box-drawn.md) |
| 2026-12-15 | 主线：运行时说明文件出错的话进语言文件（写死的中文 39 到 37）；五轮复盘；下一组底座拿开源游戏甲当真游戏靶子 | [ADR 0213](docs/adr/0213-ui-text-in-replaceable-language-files.md) |
| 2026-12-15 | 底座：第一个真游戏（SDL3 小游戏合集）截图模式在底座上跑通；列显示器、显示器 DPI、显示模式、DPI 上下文、双击时间、按掩码存的 DIB；窗口 753 / 874 | [ADR 0291](docs/adr/0291-first-real-game-displays-and-masked-dibs.md) |
| 2026-12-15 | 底座：可等待计时器（建、设、取消、查，到点等的线程自己醒）；甲的 SDL3 精确等待不再每帧失败；整卷 2141 / 2203、按调用 66 / 78 | [ADR 0292](docs/adr/0292-waitable-timers.md) |
| 2026-12-15 | 底座：计时器的宿主测试在 CI 上放宽周期的次数（修 CI） | [ADR 0292](docs/adr/0292-waitable-timers.md) |
| 2026-12-15 | 底座：键盘布局（美式，MapVirtualKeyEx、ToUnicodeEx、键名、VkKeyScan）和按线程号等提醒；甲的键盘调用不再答还没做；整卷 2163 / 2225、按调用 69 / 81、窗口 878 / 999 | [ADR 0293](docs/adr/0293-keyboard-layout-and-thread-alerts.md) |
| 2026-12-15 | 出题程序崩了时也打出崩的那一遍答到哪（answers 在 Server 2025 偶尔崩一次 C0000005，记进困难地图）；分数不变 | [ADR 0293](docs/adr/0293-keyboard-layout-and-thread-alerts.md) |
| 2026-12-15 | 底座：按句柄查文件的其余几类和卷的序列号、文件系统名字（真游戏乙 DOOM Retro 不再找不到数据文件，跑到标题画面，画面位置还不对）；整卷 2253 / 2316、按调用 69 / 82，别的不变 | [ADR 0294](docs/adr/0294-file-information-by-handle.md) |
| 2026-12-15 | 出题程序判没写看整段（修 answers 偶尔两遍不一样）；查到乙走 GDI 是 DXMT 的 SetRotation 没做、SDL2 退回软件渲染，下一轮补；分数不变 | [ADR 0294](docs/adr/0294-file-information-by-handle.md) |
| 2026-12-15 | 计时器完成例程那道题等的时候给个上限（修 answers 偶尔两遍不一样）；分数不变 | [ADR 0294](docs/adr/0294-file-information-by-handle.md) |
| 2026-12-18 | DXMT 补丁 0003：交换链的转向照真 Windows 答，真游戏乙走 D3D11 画出标题画面；转向题 195 / 195 接进整轮检查；测试窗口摆到副屏上；别的分数不变（基线重取：整卷 2259 / 2316、按调用 70 / 82） | [ADR 0295](docs/adr/0295-swapchain-rotation-and-side-screen.md) |
| 2026-12-18 | 显示设备、显示配置、D3DKMT 开显卡照真 Windows 答，新窗口题 57 道；窗口 878 / 999 → 935 / 1056，乙的 DXMT 开得了显卡；别的分数不变 | [ADR 0296](docs/adr/0296-display-devices-and-config.md) |
| 2026-12-18 | 记分牌加性能：真游戏一帧花多少（tools/base-perf，xctrace），底座编译开关 count 给系统调用记账；乙每帧 CPU 约 3.5 ms、GPU 0.06 ms，底座这一层占 2～3%，每帧 CPU 跟着能效核走；别的分数不变 | [ADR 0297](docs/adr/0297-frame-cost-in-the-scoreboard.md) |
| 2026-12-18 | 性能的主分数换成每帧指令（proc_pid_rusage，三遍差 0.3%；故意让 PeekMessage 空转 +51% 抓到，CPU 毫秒只 +8% 漏了）；乙每帧 18.2 百万条、3.0 毫焦；别的分数不变 | [ADR 0298](docs/adr/0298-instructions-per-frame.md) |
| 2026-12-18 | 主线：装运行时、下载出错的 37 句照用户的语言说（wine.install.* 新加 28 个键），代码里写死的中文清零，check.sh 拦新的 | [ADR 0213](docs/adr/0213-ui-text-in-replaceable-language-files.md) |
| 2026-12-18 | 底座：按模块分账（count 版底座每毫秒取正在跑的线程的指令地址，对回 Windows 映像或 Mac 的库）；乙：游戏本身 35%、sdl2.dll 14%、DXMT 3%、底座 1.5%；分数不变 | [ADR 0299](docs/adr/0299-module-share.md) |
| 2026-12-18 | 修 ci：映像列表的测试只核对起点和文件（CI 上列出来的长度和答的不一样），失败时打出两个范围 | [ADR 0299](docs/adr/0299-module-share.md) |
| 2026-12-18 | 再修 ci：映像列表的测试比起点和文件名（CI 上路径写法不同，范围一样） | [ADR 0299](docs/adr/0299-module-share.md) |
| 2026-12-18 | 底座：分账再按线程、按 Mac 库里的函数分；乙：游戏主线程 57%、DXMT 交帧线程 18%、系统线程池 19%（其中 IOKit 7%）；帧率不同的两轮不比每帧指令；分数不变 | [ADR 0300](docs/adr/0300-thread-and-symbol-share.md) |
| 2026-12-18 | 底座：顺着帧指针找调用者，IOKit 那块是 Metal 自己的派发队列交命令缓冲区；乙每帧 4 个编码器、7 次交给显卡；量性能的窗口整个放副屏，三遍 60 帧；分数不变 | [ADR 0301](docs/adr/0301-who-calls-iokit.md) |
| 2026-12-18 | 主线：B118 打开方式的确认框开头固定三行程序、环境、文件，值从计划里取，语言文件改不掉、伪造不出；下载提醒带固定标记 | [ADR 0302](docs/adr/0302-confirmation-facts-outside-language-files.md) |
| 2026-12-18 | 底座：乙每帧 3 个渲染通道里 2 个是游戏的，少两次交给显卡省不到 1%，不改（没成）；放副屏时刷新率改问副屏；120 帧还没查清；分数不变 | [ADR 0303](docs/adr/0303-render-passes-and-shown-refresh-rate.md) |
| 2026-12-18 | 终点扩成任意 Windows 软件都能跑；目标清单（游戏加日常软件，0～5 档，两条路各一列）数还剩多少，现在全是 0 | [ADR 0304](docs/adr/0304-target-list-any-windows-software.md) |
| 2026-12-18 | 主线：目标清单第一次量（7-Zip、Notepad++、Everything），默认运行时还剩 94.6%、底座 99.2%；底座解压慢 20 倍在列目录 | [ADR 0305](docs/adr/0305-first-target-measurements.md) |
| 2026-12-18 | 底座：按名字查一个文件不再把整个文件夹比一遍，7-Zip 解压 10.7 → 4.25 秒（默认运行时 4.81）；分数不变 | [ADR 0306](docs/adr/0306-listing-and-lookup-by-name.md) |
| 2026-12-18 | 底座：7zFM 不崩了，CW_USEDEFAULT 照真 Windows 换（13 道新题），交给 AppKit 的窗口框收进范围；窗口 935 → 948 / 1069 | [ADR 0307](docs/adr/0307-use-default-and-appkit-frames.md) |
| 2026-12-18 | 主线：目标清单第二次量 SumatraPDF、Python；默认运行时还剩 90.8%，底座 96.9% | [ADR 0308](docs/adr/0308-sumatrapdf-and-python-measured.md) |
| 2026-12-18 | 底座：PEB 填处理器个数、第 23 类照 Wine 的约定给随机数，Python 在底座上跑通；整卷 2259 → 2265 / 2322，按调用 70 → 71 / 83 | [ADR 0309](docs/adr/0309-processors-in-peb-and-random-bytes.md) |
| 2026-12-18 | 标准答案里 Peb/processors 放回真 Windows 答它的位置，main 上答题对上 | [ADR 0309](docs/adr/0309-processors-in-peb-and-random-bytes.md) |
| 2026-12-18 | 底座：菜单和快捷键表（25 道新题，底座一字不差），挂菜单的窗口客户区让出一行，毁窗口连菜单毁；窗口 948 → 973 / 1094 | [ADR 0310](docs/adr/0310-menus-and-accelerator-tables.md) |
| 2026-12-18 | 总纲 v5：按里程碑交成品（从 M1 命令行工具起步），流程照第一性删减，比快记分牌，循环 v4；按类成批、不转给 Wine，新工具 missing.py | [ADR 0312](docs/adr/0312-plan-v5-explore-first.md) |
| 2026-12-18 | 底座读写文件这一层：7-Zip 解压 4.5 → 1.1 秒（默认运行时 4.81），共用表清扫空项、确切名字不读目录、整条路径一次找 | 手册总纲 v5 的轮次账 v5-1 |
| 2026-12-18 | 底座把 Mac 终端当控制台、文件对象名、默认区域：Python 终端中文对、启动无提示，7-Zip 压缩 0.62 秒（默认运行时 2.06） | 手册总纲 v5 的轮次账 v5-2 |
| 2026-12-18 | 里程碑 M1 做完：进程线程令牌系统信息一批、终端 ^D 当 Ctrl+Z、验收脚本 M1.sh；解压 1.11 秒、压缩 0.65 秒、Python 0.75 秒，都快过默认运行时 | 手册总纲 v5 的轮次账 v5-3 |
| 2026-12-18 | keainie run 把参数里的 Mac 路径换成环境里的 Windows 路径，7-Zip 拿 Mac 路径不再找不到；v5-2 记的中文参数问题是误判 | 手册总纲 v5 的轮次账 v5-4 |
| 2026-12-18 | 底座摆窗口一批（MoveWindow、DeferWindowPos、SetParent），7zFM 的子窗口摆对了；窗口题新对 26 | 手册总纲 v5 的轮次账 v5-5 |
| 2026-12-19 | 底座滚动条和双击，7zFM 双击进得去文件夹；窗口题新对 51 | 手册总纲 v5 的轮次账 v5-6 |
| 2026-12-19 | 底座文字度量一批，7zFM 地址栏、输入框有字；M2 验收脚本走通前三步，只差菜单栏；窗口题新对 40 | 手册总纲 v5 的轮次账 v5-7 |
| 2026-12-19 | 底座菜单栏画出来、点得中，7zFM 菜单栏有了；M2 验收只差点开菜单；窗口题新对 5 | 手册总纲 v5 的轮次账 v5-8 |
| 2026-12-19 | 底座菜单循环，7zFM 菜单点得开；里程碑 M2 验收过了；窗口题新对 8 | 手册总纲 v5 的轮次账 v5-9、M2 复盘 |
| 2026-12-19 | VS Code 在默认运行时画出来了（Chromium 程序也看 exe 导出的 GetHandleVerifier）；VS Code 0 到 2 档 | 手册总纲 v5 的轮次账 v5-10、ADR 0138 后来 |
| 2026-12-19 | 底座 DIB section 认文件映射，SumatraPDF 打开中文 PDF 画对了；M3 开始，验收差翻页、搜字；窗口题新对 8 | 手册总纲 v5 的轮次账 v5-11 |
| 2026-12-19 | 底座快捷键表、按键归取消息时的焦点，SumatraPDF 翻页、搜字；M3 验收过了；窗口题新对 18 | 手册总纲 v5 的轮次账 v5-12 |
| 2026-12-19 | 底座原始输入 WM_INPUT、改大小时换 Mac 窗口样式，DOOM Retro 完整可玩；M4 验收过了；窗口题新对 10 | 手册总纲 v5 的轮次账 v5-13 |
| 2026-12-19 | 更正 v5-13 的并排：默认运行时的 DOOM 掉回 wined3d（DXMT k1 不认 SetRotation），换 k3 和底座打平；k3 由 CI 编好、核对过，等发布 | 手册总纲 v5 的轮次账 v5-14 |
| 2026-12-19 | 底座摆出 winsxs、补齐列文件夹的六类，Wine 补丁 0004 读清单的大小改用第 5 类：Notepad++ 拿到第 6 版公共控件，卡在钩子 |
| 2026-12-19 | 底座钩子：Notepad++ 开出主窗口，打开中文文件、打字、存盘都对，M5 验收的 Notepad++ 三项过了，还差 Everything |
| 2026-12-19 | Everything 按文件夹建索引搜到文件，M5 验收四项都过；DXMT k3 发布、默认装 k3 |
| 2026-12-19 | 默认运行时把 Mac 字体放进 C 盘 windows/Fonts，GIMP 不再满屏方块；VLC、GIMP、LibreOffice 到 3 档，Firefox 2 档 |
| 2026-12-19 | Wine 补丁 0005：格式化数字一个字都没写出来时写 0，底座窗口题新对 2 道 |
| 2026-12-19 | 定 M6：osu!lazer（.NET 8、SDL3、D3D11）在底座上能玩；.NET 运行时已跑进 Main |
| 2026-12-19 | 底座打开进程、读进程内存、列进程，osu! 过了 Velopack；IO 完成端口的标准答案先收进来 |
| 2026-12-19 | 底座的 IO 完成端口，osu! 的 .NET 线程池起来了，挡在挂起线程 |
| 2026-12-19 | osu! 在底座上画出界面、进主菜单、放着音乐，自制谱面导入成功；修了管道丢数据 |
| 2026-12-19 | osu! 在底座上打完一首：72 个全 GREAT、1,000,000 分、出声；M6 验收脚本四项过，只差帧率并排 |
| 2026-12-19 | M6 做完：osu! 在底座上能玩；等待只叫醒等那样东西的，osu! 主菜单 CPU 少 10 倍 |
| 2026-12-19 | 探路查清：底座交帧没被卡住，上一轮默认运行时 300～600 帧是窗口被挡着量的；同屏重量两边都跟着屏幕走 |
| 2026-12-19 | M7 第一轮：自己写的外壳（桌面、任务栏、开始菜单）在底座上开出来，从开始菜单起了 SumatraPDF；底座补弹出菜单。插队测影之刃零：卡在 D3D12 |
| 2026-12-19 | M7 做完：从自己写的外壳的开始菜单在底座上开出 7-Zip、DOOM Retro、Everything、Notepad++、SumatraPDF；下一个是自己写 D3D12 → Metal |
| 2026-12-19 | M7b 探路：D3D12 探针量清现有三条路都建不出虚幻 5 要的设备；定自己写 D3D12 → Metal 的六关和借来组件重写的先后；ADR 0313 |
| 2026-12-19 | M7b 第一关：自己写的 dxgi.dll、d3d12.dll（base/d3d12）在底座上经自己的 Metal 那一半建设备、清屏、上传、回读，和真 Windows 逐行一样；ADR 0314 |
| 2026-12-19 | 攻影之刃零的短期计划进手册：游戏卡在哪先做哪、按一类修；五级台阶 A 到 E；三角形的 DXIL 着色器存进仓库 |
| 2026-12-19 | M7b 台阶 A：影之刃零装上我们自己的 d3d12，建了设备、读了如实报的功能，列出还要 12_0、绑定 2 档、着色器模型 6.6、64 位原子、波前运算；d3d12 按真 Windows 的序号导出 |
| 2026-12-19 | M7b：DXIL 到 Metal 着色语言的翻译第一版，三角形的两个着色器 Metal 直接画，像素和真 Windows 一字不差；探针加画三角形 |
| 2026-12-19 | M7b：我们自己的 d3d12 在底座上画出三角形（根签名照真 Windows 的字节、DXBC 校验码、管线状态、画图命令），ours.sh 33 / 33 |
| 2026-12-19 | M7b：着色器能读资源（根常量、描述符表、纹理加采样器、计算着色器写缓冲）；探针加方块、计算两题，ours.sh 38 / 38 |
| 2026-12-19 | M7b：影之刃零过了设备检查、建了堆，停在 CreateCommandSignature；堆、放置资源、深度模板，ours.sh 49 / 49 |
| 2026-12-19 | M7b：影之刃零过了命令签名、显存预算、时钟，停在建 R8G8B8A8_TYPELESS 渲染目标；带索引绘制、ExecuteIndirect、显存预算、时钟，ours.sh 60 / 60 |
| 2026-12-19 | M7b：格式和纹理形状整类（共用格式表、拷贝摆法、无类型视图、三种拷纹理），影之刃零建过资源、停在 CreateQueryHeap，ours.sh 75 / 75 |
| 2026-12-20 | M7b：查询堆、围栏、私有数据、队列线程（交加推 53 到 9 毫秒），影之刃零过了驻留管理器、窗口开出来，停在着色器翻译，ours.sh 85 / 85 |
| 2026-12-20 | M7b：着色器翻译（流程控制、6.6 句柄、共享内存），影之刃零 15 个计算着色器都翻得出，过了建管线，停在交换链，ours.sh 91 / 91 |
| 2026-12-20 | M7b：交换链和显示器，影之刃零建了交换链、Present 了；不加载 Steam 覆盖层时建了 1250 多个管线，全卡在管线状态流（CreatePipelineState），ours.sh 101 / 101 |
| 2026-12-20 | M7b：管线状态流和混合，影之刃零过了建管线那一关、Present 好几次，1031 个管线卡在图形着色器翻译，ours.sh 105 / 105 |
| 2026-12-20 | M7b：图形着色器翻译，影之刃零画出第一帧（台阶 C 过），409 / 416 个着色器翻得出，ours.sh 120 / 120 |
| 2026-12-20 | M7b：全量着色器翻译 13416 / 13549，影之刃零过了编着色器那一关，ours.sh 133 / 133 |
| 2026-12-20 | M7b：无绑定资源接上、比较采样、着色器第一次用快 3 到 5 倍，ours.sh 146 / 146 |
| 2026-12-20 | M7b 插队：查 GPU、压力、看门狗进仓库（tools/gpu-health）；纯 Metal 进程不留编译服务，游戏一分钟留下 714 MB 的一个 |
| 2026-12-20 | M7b 插队：留下编译服务的原因查清并改掉（计算过程后跟带时间戳采样的计算过程，系统让命令缓冲失败）；采样改挂拷贝过程，探针加 compute_timed，ours.sh 147 / 147 |
| 2026-12-20 | M7b：量清挡住主菜单的是开头预编五万个着色器、系统缓存 4 GB 封顶；最近编过的 256 个留着、翻译器括号毛病、tools/shader-corpus 进仓库，ours.sh 147 / 147 |
| 2026-12-20 | M7b 台阶 D：管线放到后台建、交命令前才等，影之刃零 2 分钟过 Compiling Shaders、进了主菜单，ours.sh 147 / 147 |
| 2026-12-21 | M7b：没做的命令带原因进调用记录、没给的资源用全 0 替身、没有渲染目标也能画、一条没做成只跳过这一条，ours.sh 151 / 151；查清主菜单背景是视频、进一局卡在几何着色器 |
| 2026-12-21 | M7b：几何着色器用网格着色器做、按层画到哪里照真 Windows，ours.sh 162 / 162；进一局把 GPU 卡死，加交完记录和看门狗，查到是间接算读了没清的计数缓冲（ClearUnorderedAccessViewUint 是空桩） |
| 2026-12-21 | M7b：清可读写视图照真 Windows 做了，ours.sh 182 / 182；GPU 卡住的保险进库（hang.sh 4 / 4）；影之刃零进了关卡、能走动，约 31 帧每秒，画面还乱（设顶点缓冲九万多条没做成、光线查询没做） |
| 2026-12-21 | M7b：顶点缓冲视图落在边上照真 Windows 读 0，ours.sh 188 / 188；游戏关卡里九万多条设顶点缓冲不再算没做成（画面变没变下一轮看） |
| 2026-12-21 | M7b：着色器读到的顶点号照真 Windows 不算起始顶点和基础顶点，可读写纹理不再限 8 张，ours.sh 199 / 199（游戏画面变没变还没看到） |
| 2026-12-21 | M7b：影之刃零第一关满屏的大三角形没了、画面对了（着色器里的真当整数是 -1），叠着放的缓冲按堆认地址，ours.sh 240 / 240 |
| 2026-12-21 | M7b：影之刃零第一关地面、人物都画对了（换格式拷贝、读模板图），计算能并排就并排，每帧显卡忙 72.1 → 51.4 毫秒，放掉了的资源不再碰到，ours.sh 329 / 329 |
| 2026-12-21 | M7b：影之刃零第一关 38 → 57 到 59 帧/秒（最低画质，屏幕 60 赫兹），进关卡自己退出修了，切全屏不再冻住，VC 运行库先用原版，ours.sh 841 / 841 |
| 2026-12-22 | M7b：编好的着色器自己存盘，影之刃零关卡里 60 毫秒以上的停顿 3641 → 138 毫秒，第二次开不重编、一进关卡画面就齐，ours.sh 845 / 845 |
| 2026-12-22 | 手册 v5-71 更正一处数：第二次开重编 14 个，不是 0；提交的这一版第 60 局停顿 1 次 65 毫秒、重编 0 个 |
| 2026-12-22 | M7b：影之刃零每帧显卡 19.6 → 16.8 毫秒，第一关开场 49 到 50 → 57 到 59 帧（上限 60），一趟画里先写后读、时间戳几处旧毛病修好，ours.sh 890 / 890 |
| 2026-12-22 | M7b：第四遍审查挑出的三处改好（计算挪先后只认能证明的写法、旧系统的遮挡查询、诊断时的时间戳），走动量了一局 58 到 60 帧，整机死机一次记进手册，ours.sh 890 / 890 |
| 2026-12-22 | M7b：影之刃零过检查点最长停顿 1238 → 62 毫秒（开游戏的脚本里一个老开关盖掉了编完才答），平视走动 58 到 59 帧，四个草稿工具进仓库，ours.sh 890 / 890 |
| 2026-12-22 | 主线、M7b：自己写的 D3D12 接进启动器（图形后端 keainie-d3d12，自己选才用，ADR 0315），影之刃零照用户的路子进第一关 57 到 59 帧（Steam 覆盖层要先关）；Mac 字体登记被 Wine 清空修了，Steam 窗口出得来；ours.sh 900 / 900 |
| 2026-12-22 | 主线插队：启动设置窗口加宽 60 点，macOS 15 上最长的选项不再被截成省略号（main 的 ci 红在这里） |
| 2026-12-22 | M7b：自己写的 DirectX 12 学会老字节码（着色器模型 4、5）和两批常见用法（v5-75 到 77），Steam 覆盖层开着就能玩影之刃零；改正上一行：v5-74 那一局其实没进关卡，而且少报一样能力，关卡里竹子、树干、木板路没画，现在画对了，57 到 59 帧，边跑边快速转视角边打 53 到 60 帧（最低画质，上限 60）；译文不再成倍地长（内存 39 → 10 GB）；整套比对有了 Mac 原生版；ours.sh 1525 / 1525 |
| 2026-12-22 | M7b：自己写的 DirectX 12 每次绘制的开销少了三成（v5-78）：绑资源不再来回数引用，一帧 1600 次绘制 384 到 262 微秒，bgfx 离屏 927 到 972 帧；ours.sh 1525 / 1525 |
| 2026-12-22 | | 2026-12-22 | M7b：翻译器的先后又补一批（v5-79）：循环里等别的组写的数真等得到（以前会死循环），消得掉的不再当靠着，64 位的一次读完；影之刃零的 54949 个着色器只有 9 个译文变了；ours.sh 1531 / 1531 | |
| 2026-12-23 | M7b：像素着色器出的类型和画布对不上，照真 Windows 把位原样搬过去，管线建得成（v5-80）；影之刃零有两条管线就是这个缘故没建成，54949 个着色器译文不变；ours.sh 1586 / 1586 |
| 2026-12-23 | 自己写的 H.264 解码器，影之刃零主菜单的动画背景放出来了（v5-81）：msmpeg2vdec.dll 自己写，Mac 那边用系统公开的 VideoToolbox，随 App 发，不用另装 GStreamer（ADR 0316）；真 Windows 377 / 377，国际电联的一致性测试流 171 条逐字节一样、33 条知道不会，故意弄坏 32 处都抓到，macOS 15 的虚拟机上也过 |
| 2026-12-23 | M7b：索引条带断开值，bgfx 的 56 个 D3D12 示例全能开了（v5-82），逐个比画面是下一件；ours.sh 1678 / 1678，故意弄坏新加 5 处都抓到；影之刃零进关卡核对：v5-80 说的两条管线报错没了，边跑边快速转视角、攻击、跳 30 秒平均 59.2 帧 |
| 2026-12-23 | M7b：H.264 解码器第二批（v5-83），真 Windows 484 / 484，故意弄坏 52 处都抓到，一致性测试流 171 条一样、没有变差；坏码流卡 34 秒、吃光内存的两条堵上，宽高比、长度、排干以后、只有一场的照真 Windows 改；56 个 bgfx 示例逐个比过画面，我们画错的只有新建的贴图不是 0 这一处，修法在下一个提交 |
| 2026-12-23 | M7b：56 个 bgfx 示例逐个和 D3D11 比过画面，我们画错的只有一处，新建的贴图该是 0，补上了（v5-84）；ours.sh 1762 / 1762，故意弄坏新加 8 处都抓到，一张贴图多花不到 10 微秒；影之刃零第 101 局画的一样多，边跑边快速转视角、攻击、跳 30 秒平均 59.3 帧，来回跑 57 到 58 帧 |
| 2026-12-23 | M7b：间接画、间接算带着根常量、根地址、顶点和索引缓冲，带几何着色器的间接画（v5-85）；ours.sh 1791 / 1791，故意弄坏新加 12 处都抓到；一帧 1000 条带根常量的间接画 481 微秒，平常命令逐条设是 475 微秒 |
| 2026-12-23 | M7b：一次设 16 个视口、裁剪框，没设的什么也不画；顶点着色器自己说画到第几层、第几个视口，报上这一项能力（v5-86）；ours.sh 1854 / 1854，故意弄坏新加 9 处都抓到；影之刃零一局画面和画对的那局一样多，混着做 59.2 帧 |
| 2026-12-23 | M7b：曲面细分（外壳、域着色器），新老字节码都会，怎么切照真 Windows 倒出来的切点推、全量核对；没有像素着色器又不测深度模板的不光栅化（v5-87）；ours.sh 2164 / 2164，故意弄坏新加 20 处抓到 17 处、另外 3 处出不了题；1 万块面、580 万个三角形 7.1 毫秒；影之刃零一局画的和画对的那局一样多，混着做 59.2 帧 |
| 2026-12-23 | M7b：打半小时左右游戏无声无息没了，查到、修好：类型缓冲的 Metal 视图一个位置建一个、建了不放，攒到 73 万个，苹果的常驻集合装不下，系统当场停掉程序；现在一块缓冲一种格式一个视图，实战两局十来分钟常驻一直 7500 到 8000 个（v5-88）。顺带查出 Metal 排先后时贴图上的原子操作不算写，后面的拷贝、画不等它，明说以后都等了。索引多又开了断开值的画从平方变线性，4 万块面 187 变 3.2 毫秒。ours.sh 2225 / 2225，故意弄坏新加 23 处，抓到 21 处，另外 2 处看不出差别、写了缘由。更正：第 80 几局到第 103 局写的边跑边快速转视角，镜头其实没真转，只有跑、攻击、跳是真的；镜头真转以后，平地上 58.9 帧、最长间隔 50 毫秒，和左殇真打只有 45.7 到 46.8 帧，显卡每帧 19 到 21 毫秒，下一步就减这个 |
| 2026-12-23 | M7b：和左殇真打不卡了：同样的打法（边跑边快速转视角、同时攻击、跳）45.7 到 46.8 帧变 57 到 59 帧，显卡每帧 19 到 21 毫秒变 15 到 17（v5-90）。抄进局部数组的常量缓冲直接读原来那块；读多写少的锁拆开，命令列表跟得上就当场编；着色器按用得到的最低着色语言版本编，两份一起编，换着出招两遍的停顿 17 次共 4.2 秒变 7 次共 1.2 秒。存盘预建那批占满一半后永远不腾的老毛病也修了。ours.sh 2237 / 2237，Mac 原生 2233 / 2233，5.4 万个着色器重翻重编没有新的编不过，弄坏新加 15 处抓到 12 处、另外 3 处写了缘由，存盘 36 / 36。还差：显卡每帧再省 1 毫秒 |
| 2026-12-23 | M7b：引擎一开门常碰的几样都会了：管线库、管线自带的缓存、一次等几条围栏、把根签名读回来、交换链的几个问法（v5-89）。真 Windows 新题 68 行，改哪一格就不认是一格一格问出来的；程序交回来的字节乱改了重新盖章再喂，各 30 万回不越界。ours.sh 2301 / 2301，Mac 原生 2297 / 2297，弄坏新加 25 处抓到 24 处、另外 1 处写了缘由，保险 4 / 4，存盘 36 / 36。影之刃零照旧 58 帧上下。还差：重的场面会掉一两帧；头一回进关卡的停顿 |
| 2026-12-23 | M7b：第三批考题 Godot 画对了（v5-91）：20 步里 15 步和真 Windows 平均只差 0.02 以内（满分 255），其余 5 步不比它走 Vulkan 差，全局光照从差 0.33 到 0.07。它的着色器是 Mesa 编的，考出微软编译器从不生成的几条整数指令、一张的描述符给声明成数组的着色器用、多重采样的标准位置三样；还查出苹果的着色器编译器会丢常数表的后半截（先清零、再一格一格填常数，90 格起后面读出来是 0），翻译时绕开。每一样都先问的真 Windows，现在 CI 上的真 Windows 能直接跑整个 Godot 出图当标准。提交前请人只读审挑出 6 条，都改了，要紧的一条是几层的阴影贴图放掉以后内存不还；整套检查又抓到 Windows 程序的线程上没有苹果的自动释放池，程序放掉的缓冲内存一直不还，补上了。ours.sh 2396 / 2396。更正 v5-90 那条：故意弄坏是 16 处、抓到 13 处，写成了 15 处、12 处 |
| 2026-12-23 | 主线：Steam 顶上的菜单不闪黑了（B124，v5-92，用户报的）：毛病在 Wine 的 Mac 窗口层，第一张画面还没来就先给看黑底和灰底，补丁 0013 改成头一张真上了屏才算画过，标准是真 Windows。新检查 tools/first-frame 16 / 16，旧运行时 3 / 16；真 Steam 录屏来回划 12 次，闪黑 8 次变 2 次，剩下的是程序自己交的黑画面。故意弄坏 8 处抓到 6 处，另外 2 处看不出差别。要发布下一版运行时 k8 才到用户手上，等用户点头。更正 v5-91：说故意弄坏新加 26 处抓到 25 处，其中 3 处当时没跑，这回补跑了，都抓到，数是对的 |
| 2026-12-23 | 底座，M9 开工（v5-93）：清单上日常的大软件在底座上一个都还开不了，拿 VLC、VS Code、Firefox 三个去撞，先补 VLC 要的一批：给线程排队的调用、监看登记项、列字体和字体文件夹、字的轮廓、图案画刷、窗口菜单、闪任务栏、别睡、界面语言跟着 Mac。VLC 从开不了到放得出片子；窗口题 1182 变 1300 / 1473，整卷 2487 / 2544，没有退步，冷启动 39 毫秒和以前一样。请三组人只读审了两遍，挑出来的都改了。故意弄坏 25 处，头一遍抓到 22 处，另外 3 处补了题。还差：删 Mac 符号链接删到链接那头的文件，正在修（B131）。默认运行时 k8 的标签打了，GitHub 正在编；影之刃零从 Steam 开、边跑边快速转视角边打，58 帧 |
| 2026-12-23 | 主线：默认运行时换成 Wine k8（v5-93，用户同意发布）：带补丁 0012、0013，Steam 顶上的菜单不闪黑了（B124）。正式包核对过：和真 Windows 比第一张画面以前露出什么 16 / 16；和 k7 交替着跑，1614 对 1607 帧，没变慢；发布以前在同一份源码编的测试版上开过四种图形接口，画面都对 |
| 2026-12-24 | 底座，M9（v5-95）：能往别的进程的窗口上画了，VS Code 用默认开关（沙箱、多进程都开着）把界面整个画了出来，打开文件夹和文件、中文都对；火狐自己的启动进程走通，本地网页画得对，停在要人点同意条款的那一页；VLC 27 / 27。连同沙箱要的令牌、窗口站和桌面、共享内存。摆窗口重做一遍。上一版只读审挑出的修好四十几条，没修完的在 BACKLOG B132，修完以前别拿底座做正事。窗口题 2571 变 2802 / 3343，整卷 3228 / 3286，没有退步。空转取消息 232 变 100 纳秒，冷启动 40 毫秒没变。VS Code 打字、存盘还没过，等管道重写那一批 |
| 2026-12-24 | 底座（v5-96，M9）：VS Code 12 / 12（打字、中文、存盘一个字节不差、点叉退出），火狐 13 / 13（到要人点同意条款那一页为止，键盘鼠标灵了），VLC 27 / 27、真的在出声；另外试了十六个常见的开源程序，十三个能用、三个差一点。管道整个重写，网卡、令牌、键盘布局、字体微调、路径、滚画面、菜单、换前台各一批，都先问的真 Windows。整卷 3228 变 3717 / 3758，窗口题 2802 变 3821 / 4376，没有退步（有五道故意不一样：还跑不了 32 位程序，照实不报跑得了）；两种架构的测试各 61 组全过；常用的调用和上一版比在 3% 以内，冷启动 40.0 对 41.2 毫秒。合好以后补跑小题抓到一处全套都没看见的退步，修好了，六十一份小题从此进整轮检查。目标清单 22 变 30 / 135。没做完的：硬链接名删改会丢数据的那几条还在核对，修完以前别拿底座做正事 |
| 2026-12-24 | 底座（v5-97）：里程碑 M9 做完，三个日常大软件的验收都过了——VS Code 12 / 12，VLC 27 / 27，火狐 32 / 32（用户点头同意条款以后的那一段：中文表单、标签、菜单、设置页、下载、放 VP9 和 H.264 都对；带声音的 mp4 还放不了，要自己写 AAC 解码器）。火狐崩掉、卡死、忽然没了的三处根都修了。整卷 3717 变 3908 / 3948，窗口题 3821 / 4376 变 4430 / 5025，以前对的没有丢；两种架构的测试各 62 组全过，小题 54 份 4951 行、火狐要的 20 份都没退步。更轻了：VS Code 十个进程 7.8 变 3.1 GB，冷启动 40.1 变 36.1 毫秒，VS Code 开门到点开文件的处理器时间少 18%。管道上两处会丢数据的修了。目标清单底座这一栏头一次和默认运行时打平（都还剩 77.0%）。知道还差的：文件有几个硬链接名时可能删错、改错名字，修好了在合、还要核对，别拿底座做正事。下一个里程碑 M10：装得上普通的安装包、开得了 32 位程序，头一件是登记项几个进程共用、留到下一次。 |
| 2026-12-24 | 底座（v5-98）：M10「装得上、开得了 32 位的」做完头一样——程序写的登记项（注册表）几个进程共用、留到下一次开程序（ADR 0318），以前每个进程各一份、退了就没。问真 Windows 2025 的 48 行一字不差；攒了 10 万个值，开一个小程序还是 37.6 毫秒；两份只读审查挑出的十二处全改了。整卷 3908 / 3948、窗口题 4430 / 5025、两种架构的测试各 62 组、三个大软件（12 / 12、27 / 27、32 / 32）都没退步。离 M10 验收差：32 位程序合进来（探路成了，正在搬）、32 位那边看到的登记项和 COM 类登记，安装包停在许可页等用户点头，验收脚本。会丢数据的硬链接名那一批等换人核对再合，修完以前别拿底座做正事 |
| 2026-12-24 | 底座（v5-99）：M10「装得上、开得了 32 位的」做完第二样——32 位的 Windows 程序开得了了（ADR 0319），连它那一边看到的登记项、COM 类。二十二个开源的 32 位程序试了一遍，十九个能用；修好一类多线程的 32 位程序乱跳崩掉。同一批：自己写的 AAC 解码器，火狐放得了带声音的 mp4，验收 33 / 33。整卷 64 位 3913 / 3948、32 位 2452 / 2542，窗口题 4430 / 5025，VS Code 12 / 12、VLC 27 / 27，都没有退步，快慢与上一版持平。离 M10 验收还差：安装包的验收脚本（NSIS 点着装、静默装已经和真 Windows 一样，MSI、Inno、自解压在做）、32 位的 D3D 收尾 |
| 2026-12-25 | 底座（v5-100）：里程碑 M10「装得上、开得了 32 位的」做完——四种安装包静默装、点着装、从开始菜单开、卸载都过（M10-install.sh 48 / 48），半路取消照单子还原；32 位的 D3D、OpenGL 小游戏玩得了，Code::Blocks、OpenTTD 开得了。四轮审查挑出 99 处真毛病，要紧的都修了：几条线程同时建、删画图对象会崩，列举窗口过 127 扇写坏内存（早就在 main 上）。VS Code 12 / 12、VLC 27 / 27、火狐 33 / 33，整卷 64 位 3910 / 3948（少的三行有意）、32 位 2496 / 2542，窗口题 4450 / 5025，小题 218 份没有退步，两种架构测试各 63 组。 还差：Direct2D 画进窗口、窗口自己的 DC、全屏换分辨率、硬链接名那一批。 |
| 2026-12-25 | 默认运行时（v5-101）：下一版 k9 的八份补丁进仓库，测试包整套验过，等用户点头才发布——删文件夹、改名碰到 Mac 的链接不再动到链接那头的真文件，多线程用字体、查模块不再崩，全新环境头一次开火狐有反应、火狐里打得进字；全新环境装 Steam 开到登录页也走通。和 k8 比改名慢 7%、量字慢 6%，别的 5% 以内。会开真窗口的测试改成没人用电脑才跑；M11 的验收定成十条 |
| 2026-12-25 | 默认运行时（v5-101）：k9 发布，设成仓库里的默认。发布包和整套验过的测试包比，1561 个文件只差编译时间和编号，1 个是写着提交号的来历说明，别的一字不差；从发布页照用户的路装一遍、全新环境里字体三遍、查模块三遍、减灾都对。上一行写的「等用户点头才发布」，用户 2026-12-25 点了头。装着的 App 和已有环境不动；k8 留着，随时能改回去。 |
| 2026-12-26 | 底座（v5-101）：文件有几个硬链接名时删、改名、替换认准是哪个文件，几个进程抢着存盘 27 万回一回没丢（以前每 15000 回丢两三千回）。在 Keainie 里用底座的代码进来了（M11，ADR 0320）：双击安装包装、启动台里有它、点图标开、卸得掉，不经 Wine 的服务进程；程序走符号链接也出不了给它的文件夹。验收还没走完：停环境时有几种正在存的文件会断在半路的样子（B142 第 15 条），修好以前底座运行时不发布。运行时从源码编到成品一条龙，外面的库换成自己编的 6 个，GitHub 上从头编得出来，包 72 MB。VS Code 12 / 12、VLC 27 / 27、火狐 33 / 33、安装包 48 / 48，窗口题 4450 / 5025。慢了的：改名、存盘 5% 到 7%，按句柄删 49% 到 63% |
| 2026-12-26 | 底座（v5-101）：文件名正被别人来回改时设删除，不再偶尔答没有这个文件（GitHub 上 main 红的那一条，六千回里一回；不丢数据）。M11 的真窗口验收用 main 编的 App 配 GitHub 从源码拼的运行时从头跑了一整遍，59 / 59：双击安装包到看见窗口，底座中位 1.81 秒，默认运行时 10.49 秒；运行时的包 72 变 62 MB。离 M11 做完还差停环境第七轮 |
| 2026-12-26 | v5-101 第四笔：停环境不再断正在存的文件，也不会让批处理趁工具刚没了接着删原件：一个程序和它开的那一串都闲着才整串停住、一起收，拿不准就问用户；下载断了接着下，缺的附件头一次开以前补齐。流程加上按性价比排活、冒险单独留一份（头一把：arm64 的 Windows 程序不经 Rosetta 跑通到命令行，压缩快两成多，没进 main）。离 M11 验收：重拼运行时，从头再跑一遍 59 项 |
| 2026-12-26 | v5-102：五路的活并成一批：几个程序合用一块桌面，.NET 程序开得了（32 / 32），编辑框照真 Windows，按句柄做事不看路径。审查三块，没有挡的 |
| 2026-12-26 | v5-103：常用软件一批根，二十五款里 22 款从头做到尾（重扫脚本进仓库）：网页服务接口自己写，截屏、录屏看得见别的程序的窗口，自带 ICU，Git Bash、Chrome、OBS、HandBrake 能用了 |
| 2026-12-26 | v5-103：GitHub 编的底座包一生成 RSA 密钥就崩（gmp 链错了），修好；依赖库编完真用一遍，坏的包出不来。二十五款常用软件从头扫 22 款过 |
| 2026-12-26 | v5-104：M12 过了，二十五款常用软件 22 款做得完平常的事；底座运行时 keainie-base-0.1.0 公开发布，App 里能选（默认不变）；放在 bin 里的软件（GIMP、Inkscape）从 Mac 文件夹里双击开得起来了 |
| 2026-12-26 | v5-105：Steam 的 Windows 客户端在底座上从安装走到登录页（11 / 11），真窗口里 16 秒出登录表单，等用户登录；浏览器内核、录屏预览这类画在子窗口上的画面，真窗口里看得见了；用 Mono 的 Unity 游戏开得了；改名不再只说一半；双击开 mpv 这类两用的软件出界面，屏幕字、字幕画得出来；刚装好头一回用显卡不再白等 10 秒；列系统字体 121 毫秒变 48 |
| 2026-12-27 | v5-106：扫的二十四款软件从 16 款开得了到 20 款（多了 Alacritty、WezTerm、ImHex、PPSSPP）；伪控制台从头写，屏幕、转义、按键 165 行和真 Windows 一字不差；底座头一回有 Vulkan（KosmicKrisp），叠上 Zink 有 OpenGL 3.3；托盘图标到了 Mac 菜单栏；Cmd-Q 不再让 Unity 游戏崩；M13 还差用户本人登录 Steam、登录后量帧率 |
| 2026-12-27 | v5-107：同一个程序里跨线程的 COM 以前一次都没成过，修好了；程序之间拖放两种位数各 179 行和真 Windows 一字不差；全局热键、气泡通知、别的程序的窗口事件都有了；扫的软件加到 55 款，开得了 53 款；M13 还差用户本人登录 Steam、登录后量帧率 |
| 2026-12-27 | v5-108：双击命令行程序有自己的窗口了，真 Windows 49 行两种位数都对；装完要重启的安装包走得完，安装验收 92 项全过；Direct2D 特效从没有到能用，自定义特效 339 行一字不差；新 OpenGL 在真显卡上 40 项全过，不用给程序旁边放 dll；M13 还差用户本人登录 Steam |
| 2026-12-27 | 新 OpenGL 画 30 万次 979 毫秒变 209，初始化 203 变 20；老 Direct3D 换到它上面，20 万笔 119 毫秒（苹果 294）；Direct2D 图形运算 13483 题对 13392，虚线、渐变、Flush 照真 Windows；动画库 2536 行对 2535；像素格式 16 种加到 120 种；paint.net 主窗口开出来了；图片编解码 349 行从 178 到 317 |
| 2026-12-27 | Direct2D 的边照真 Windows 平滑，1522 行全对，一万方块 246 毫秒变 205；从 Mac 的终端直接跑 Windows 命令行程序，控制台转义 131 行全对；坏 XML 不再卡死，3253 行全对、二十兆 180 毫秒变 107；任务对话框不再空转；着色器反射 575 行全对；坏图片五种格式各三十万份不崩；paint.net 主窗口开出来了，里面也画得出，停在系统的合成器 |
| 2026-12-27 | 底座自己的 Steam 里自动登录、下载、装好、点开 Muck，联网进局边跑边打 114 帧；磁盘文件的完成回调照真 Windows 做；Rosetta 偶尔中止程序的根修好；新环境头一次开从两秒到不到半秒；Command 当 Ctrl，剪贴板双向实测过；DirectComposition 真显卡上 8124 行对 7600、7704；颜色管理、加密、着色器拆段各补一轮 |
| 2026-12-30 | 高清屏按真像素画、跨屏跟着换倍数；打印、打开存盘面板、废纸篓、输入法、键盘布局、声音、代理、网页控件都接到 Mac，界面 30 种语言；空程序 121 毫秒变 67，开窗口 173 变 116，.NET 554 变 489，八条线程来回发消息 48～53 微秒变 7～9；注册表和存盘在每个断点停下来都不丢；安装包装到一半失败退得干净，验收 92 项都过；审出二十五条毛病带测试修掉；真 Windows 新问四十题 1660 行对 775（上一版 470）；Muck 主菜单真窗口 143.8 帧，处理器多占八成的根已改、没重量 |
| 2026-12-30 | 正装载着的 exe、dll 不给写坏，符号链接和附加流是真的，窗口坐标给到 32 位尽头不再中止；大半径高斯模糊 164 毫秒变 2.9，列系统字体 90 变 5.5；SourceGit、ILSpy、Tiny RDM、Readest、DevToys 都开得到主界面，第二批没碰过的二十款 14 款开得了；睡眠小程序底座 1 个进程 6.4 兆，默认运行时 7 个约 76 兆；GitHub 编的正式包从头验，照出 D3D11 窗口画不出来，改成认 DXMT 的布局记号；真窗口里 Muck 的帧率和处理器占用还没重量 |
| 2026-12-30 | 装 MSI 装到一半没了、盘写满，下一次先退干净，用户改的留着，随机断四百多回没有一回半新半旧；几个程序同时存 ini 不再互相盖掉；着色器循环展开十轮 2735 毫秒变 1，几处画错改对；0.1.1 整包编不过的一行改对 |
| 2026-12-30 | Unity 游戏掉到 98 帧的根修好，回到 144（DXMT 流输出不再每笔等显卡）；控件照 Windows 的浅色主题画，不再是老灰样子；缺运行库会弹框说缺哪个；缩略图不再是麻点；Direct3D 11 贴图能跨进程共用；线程被挂起时不再偶尔拿错寄存器 |
| 2026-12-30 | 调试别的程序走通了，gdb 和小熊猫 C++ 的断点、单步、看变量都对；.NET Framework 窗体程序 1.96～2.41 秒变 1.27～1.53（附件待发布）；没开视觉样式的窗体程序放按钮不再崩；TuxGuitar 工具栏、另存框的名字、VNote 预览改好；系统库每个进程装在同一处；整卷 1195 行只剩忙时会晃的 7 行低，单测 3566、3345、476 全过 |
| 2026-12-30 | v5-117：WinUI 3 示例程序的页面内容全部建完（画面还白）；微软式多语言程序的字串、菜单、对话框读得到；ALPC、PropertyValue、替补字体这一整类空壳照真 Windows 写真，新题七十多行；复审照出的四条和换资源盖坏程序都修好 |
| 2026-12-31 | v5-118：WinUI 3 画面那一段写真（主线上还差输入那一半才开得到）；着色器拼接器从零写；放掉 D3D11 设备偶尔永远卡住、程序退不掉的老毛病找到根修了；Direct2D 的五种叠法、遮罩填色、录下来的清屏以前什么都不画；子进程能用继承来的注册表键；App 里自己取消安装不再被说成出错 |
| 2026-12-31 | v5-119：读写文件的系统类 StorageFile 一整类写真；着色器编译器会编库、补上平常写法的一大类；WinUI 3 示例程序主页的字、图标、卡片全画出来（主线上还差输入那一半才开得到）；上下文回调写真；system32 能写排下一版头一件 |
| 2026-12-31 | v5-120：C:/Windows/System32、SysWOW64 能写，老安装程序往里放控件、运行库装得完；鼠标当指针给、输入口、手势库写真，WinUI 3 示例程序点得动、滚得动、翻得了页（垫着两样替身，主线上还差这两样才开得到）；主题的动画三个函数 |
| 2026-12-31 | v5-121：WinUI 3 示例程序在主线上自己开得到画面，点得动、打得进字、改得了大小；没有自己底图的窗口一整类、CoreUICreate、两个输入的系统类、图改大小照真 Windows 写真；0.1.1 整包从头验完，等发布 |
| 2026-12-31 | v5-122：WinUI 3 的方块、字、底全画出来，标题栏、搜索框、弹出列表都看得见；映射、暂存资源、外人画的照真 Windows 写真，传错东西不再让程序整个退出；没人接的 WinRT 异常把原因打出来 |
| 2026-12-31 | v5-123：WinUI 3 示例页的内容出来了，带数字输入框的页不退了；数字格式、语言、显示器信息三个系统类照真 Windows 写真 |
| 2026-12-31 | v5-124：WinUI 3 带日历、时钟、日期的三页打得开了；日历和写日期两个系统类照真 Windows 写真，系统库里几种历法的月名、年号改对 |
| 2026-12-31 | v5-125：播放器放得出视频、按点放、时间会走；简体独有的字不再画成方框；先画好的子窗口不再被父窗口擦掉；列得出打开着的资源管理器窗口 |
| 2026-12-31 | v5-126：WinUI 3 示例以前退出的二十九页只剩一页退；动画页动得起来；几千个点的折线图不再卡；头一个 Direct2D 设备 100 毫秒变 7 |
| 2027-01-01 | v5-127：命令行整类照真 Windows，几个终端里看得到提示符、能在一行中间改字、翻历史；文件的缩略图和图标有了；图像、传感器类写真，示例程序二十九页一页都不退 |
| 2027-01-01 | v5-128：第四批没碰过的二十款软件头一次开得了十六款，按类修完十九款，每款做成一件平常的事；进程表、系统共享页、系统库版本、盯文件夹、淡入淡出照真机；手势识别库自己写 |
| 2027-01-01 | v5-129：自己写的 DirectX 12 进了底座成品，Godot、Neovide、Rio、Ruffle 开得了，第四批二十款全做成一件平常的事；着色器 5.1 版资源数组照真机写；加密下载一半机会停 30 秒修好 |
| 2027-01-01 | v5-130：第五批没碰过的二十款软件头一次开得到十六款，修后全开得到；新版 OpenGL 随包发；透明窗口、WinHTTP、日期、窗口的任务栏身份、全局原子表照真机写真 |
| 2027-01-01 | v5-131：第六批没碰过的二十款软件头一次开得到十八款，修后全开得到；设备当文件、播放控制、GDI+ 借画面、系统图标和文件类型、系统文件位置、编辑框、按 LOGFONT 挑字体照真机写真 |
| 2027-01-01 | v5-132：第七批没碰过的二十款软件头一次开得到十六款，修后十九款；性能计数器（PDH）、WMI 四十三个类照真机写真；网页控件的本地页哪个盘都认；文件位置记在底座这边（ADR 0408） |
| 2027-01-01 | v5-133：第八批没碰过的二十款软件头一次开得到十八款，修后十九款；控制台「终端字节」的输入方式整类；标题栏缩放、把画布交给控件画、类型图标照真机；把盘当设备打开整类（ADR 0409） |
| 2027-01-01 | v5-134：第九批没碰过的二十款软件头一次全开得到、15/20 做得完一件平常的事（验收看后一个，没到九成）；取消息时程序的内存办完一圈才写（TigerVNC 收得到鼠标）；没有声音设备、往回读窗口、标准句柄的权照真机 |
| 2027-01-01 | v5-135：第十批没碰过的二十款软件头一次 18/20 开得到、16/20 做得完一件平常的事，修后 19、18；开程序的命令行、常在的登记键、字体次序、热键和前台、建窗口时显示、窗口设置、云母底、汉字同一款照真机 |
| 2027-01-01 | v5-136：第十一批没碰过的二十款软件头一次 20/20 开得到、19/20 做得完一件平常的事，三批合 50/60；网页控件能用在 WinUI 3 软件里，没打包的程序问包身份照真机答，WebP、HEIC、AVIF、JPEG XL 能读 |
| 2027-01-02 | v5-137：第十二批没碰过的二十款软件头一次 16/20 开得到、13/20 做得完一件平常的事，修后 18/20；三批合 48/60，离九成差六款；集成登录整类、别的程序的窗口嵌进来整类、点别的程序的窗口到不了前面修好；上苹果商店怎么走研究完 |
| 2027-01-02 | v5-138：朗读整类照真机写好，嗓子用 Mac 自己的；PDF4QT 开得了，第十二批修后 19/20；离 M14 验收还是差六款（头一次 48/60） |
| 2027-01-02 | v5-139：第十三批头一次开得到 19/20、做得完 19/20，修后 20/20；读字打字整类照真机重写，拼写检查用 Mac 的词典；离 M14 验收还差三款（51/60） |
| 2027-01-02 | v5-140：第十四批头一次开得到 19/20、做得完 16/20，修后 20/20；任务栏、转采样率、网页控件取文件、.NET 传参数四类照真机；离 M14 验收还差六款（48/60），第十五批要 19/20 |
