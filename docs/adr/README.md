# 架构决定记录（ADR）

每个技术决定一条，编号递增，写清楚背景、决定和后果。决定被推翻时不删旧记录，写一条新的并在旧的里标「已被 NNNN 取代」。

| 编号 | 决定 | 状态 |
|---|---|---|
| [0001](0001-compat-layer-main-line.md) | 兼容层（Wine）为主线，QEMU 虚拟机可选，自写 VMM 暂停 | 用户决定 |
| [0002](0002-self-built-wine-from-crossover-source.md) | 从 CrossOver 的 LGPL 源码自建 Wine 运行时 | 已采纳 |
| [0003](0003-dllpath-prepend-for-per-env-dxmt.md) | 用补丁 `WINEDLLPATH_PREPEND` 按环境启用 DXMT | 已采纳 |
| [0004](0004-auto-graphics-prefers-dxmt.md) | 图形后端 `auto`：能用 DXMT 就用，否则 wined3d | 已采纳 |
| [0005](0005-disable-mono-gecko-at-launch.md) | 启动程序时默认禁用 Mono/Gecko | 已采纳 |
| [0006](0006-advisor-channel-github.md) | 和顾问的往来改走 GitHub issue | 已采纳 |
| [0007](0007-loop-process-files.md) | 自主循环的工作文件：BACKLOG、STATUS、ADR、docs/stuck | 已采纳 |
| [0008](0008-d3d9-stays-on-wined3d.md) | D3D9 暂时留在 wined3d | 已采纳 |
| [0009](0009-versioned-prefix-settings-no-crash-dialog.md) | 环境设置按版本补齐；第一版关掉崩溃对话框 | 已采纳 |
| [0010](0010-offscreen-throughput-for-perf-comparisons.md) | 性能对比用离屏吞吐量，出图帧率只作参考 | 已采纳 |
| [0011](0011-msync-follows-running-wineserver.md) | msync 跟随正在运行的 wineserver（Wine 补丁 0002） | 已采纳 |
| [0012](0012-release-wine-without-third-party-libs.md) | 预编译 Keainie Wine 不带第三方依赖库；附上 CrossOver 源码包 | 已采纳 |
| [0013](0013-msync-default-measured.md) | msync 保持默认开启；它是推荐 Keainie Wine 的主要理由之一 | 已采纳 |
| [0014](0014-post-rosetta-strategy.md) | Rosetta 之后的路线：近期留在 x86_64，同时为原生 ARM64 做准备 | 已采纳 |
| [0015](0015-enable-mono-gecko.md) | 运行时带齐 Mono 和 Gecko 时就启用，不再一律禁用 | 已采纳 |
| [0016](0016-keainie-wine-default.md) | 预编译 Keainie Wine 发布并设为默认运行时 | 已采纳 |
| [0017](0017-bgfx-benchmark.md) | 用 bgfx 做真实引擎的标准测试；记下 32 位 x87 和 DXMT 窗口出图两个瓶颈 | 已采纳 |
| [0018](0018-build-dxmt-in-ci.md) | 在 CI 上从源码构建 DXMT，带 Keainie 的补丁（第一个修帧延迟 0） | 已采纳 |
| [0019](0019-local-dxmt-build.md) | 本机能构建 DXMT 了：开发在本机，发布仍走 CI；最低 macOS 15.0 | 已采纳 |
| [0020](0020-wine-devkit-for-dxmt.md) | CI 构建 DXMT 用自己的 Wine 发布版加最小开发包 | 已采纳 |
| [0021](0021-keainie-dxmt-default.md) | 默认 DXMT 组件换成 Keainie 版（官方源码加补丁，本仓库 CI 发布） | 已采纳 |
| [0022](0022-min-macos-15.md) | 最低系统版本定为 macOS 15（Keainie Wine 和 DXMT 的二进制都要求 15.0） | 已采纳 |
| [0023](0023-wine-i386-sse-math.md) | Keainie Wine 的 32 位部分用 SSE 做浮点运算（d3dx9 矩阵运算快几百倍） | 已采纳 |
| [0024](0024-env-delete-to-trash.md) | 删除环境：先停程序，再移到废纸篓（能放回） | 已采纳 |
| [0025](0025-rosetta-avx-switch.md) | 默认向程序声明 AVX，每个环境可以关（Rosetta 下 AVX 代码比 SSE 慢） | 默认值被 0026 取代 |
| [0026](0026-avx-off-by-default.md) | 新环境默认不声明 AVX（.NET 浮点在 Rosetta 下慢 44%）；要求 AVX 的程序用 --avx on | 已采纳 |
| [0027](0027-gstreamer-component.md) | 音视频解码：GStreamer 官方 macOS 包做成组件，解开不安装（不要密码） | 已采纳 |
| [0028](0028-download-cache.md) | 下载缓存：装好就删下载包，另加 cache clean | 已采纳 |
| [0029](0029-plain-wineboot-init.md) | 新环境用不带参数的 wineboot 初始化，不再等会话结束 | 已采纳 |
| [0030](0030-present-cap-is-macos.md) | 出图 120 fps 上限归为 macOS 的限制，Keainie 不做绕过 | 结论被 0118 更正 |
| [0031](0031-ci-smoke.md) | CI 冒烟测试：测用户实际拿到的默认运行时 | 已采纳 |
| [0032](0032-steam-feasibility.md) | M3 先从 Steam 开始，不等顾问；登录窗口全黑列为下一项 | 已采纳 |
| [0033](0033-retina-dpi.md) | 新环境的 DPI 跟着 Retina 设成 192；旧环境不自动改 | 已采纳 |
| [0034](0034-run-follows-restart.md) | `keainie run` 认出同名新进程接手（程序自己重启），等它结束 | 已采纳 |
| [0035](0035-chromium-in-process-gpu.md) | Chromium 程序的 GPU 放在浏览器进程里做（Steam 黑窗口），由 Keainie Wine 加 `--in-process-gpu` | 已采纳 |
| [0036](0036-retina-follows-main-display.md) | 新环境的 Retina 模式和 DPI 按主屏定；`env set --retina` | 已采纳 |
| [0037](0037-windows-shell-without-virtual-desktop.md) | Windows 外壳（任务栏、开始菜单）直接放在 Mac 桌面上，不建虚拟桌面；`env set --shell` | 已采纳 |
| [0038](0038-mcp-stdio-wraps-cli.md) | `keainie mcp`：本机 stdio 上的 MCP 服务端，每个工具调用 keainie 自己的子命令；不能删环境 | 已采纳 |
| [0039](0039-per-env-windows-user-name.md) | Windows 用户名按环境设：新环境用 user，旧环境保持 crossover | 已采纳 |
| [0040](0040-env-folders-stay-in-env.md) | 新环境的文稿、下载等文件夹留在环境里，不链到 Mac 上的真实文件夹 | 已采纳 |
| [0041](0041-runtime-switch-keeps-profile.md) | 换运行时不能换用户目录：CrossOver 系和官方 Wine 之间不让换 | 已采纳 |
| [0042](0042-d3d12-via-vkd3d-moltenvk.md) | D3D12 先走 Wine 自带的 vkd3d → MoltenVK；补上 MoltenVK 缺的管线统计查询 | 已采纳 |
| [0043](0043-m3-plus-compatible.md) | 兼容 M3 及以后的芯片、尽量用满性能；只能在真机上验证的专门优化推迟 | 已采纳 |
| [0044](0044-mcp-program-output-untrusted.md) | MCP 里程序的输出和日志标为不可信的数据 | 已采纳 |
| [0045](0045-user-priority-before-ratio.md) | 用户明确的重点需求排在比值更高的小项前面 | 已采纳 |
| [0046](0046-i386-stack-alignment-ok.md) | 32 位部分不加 -mstackrealign：栈对齐已经实测没问题 | 已采纳 |
| [0047](0047-keainie-open.md) | `keainie open`：给一个 exe 就能运行 | 已采纳 |
| [0048](0048-gpu-reverse-engineering-line.md) | 显卡逆向这条线：规矩先写下来，排在主线之后 | 已采纳 |
| [0049](0049-gpu-re-black-box-only.md) | 显卡逆向只做黑盒：Apple 的显卡相关程序一律不反汇编 | 已采纳 |
| [0050](0050-k5-default.md) | Keainie Wine k5 设为默认运行时 | 已采纳 |
| [0051](0051-keainie-app.md) | Keainie.app：在访达里双击 exe 就运行 | 已采纳 |
| [0052](0052-runtime-not-an-app.md) | 官方运行时不再留成 .app 包 | 已采纳 |
| [0053](0053-open-other-file-types.md) | keainie open 和 Keainie.app 打开其他类型的文件 | 已采纳 |
| [0054](0054-batch-files-through-wine.md) | 批处理直接交给 Wine 运行，不自己拼 cmd /c | 已采纳 |
| [0055](0055-mac-launchers.md) | 启动器：把环境里的程序做成 Mac 应用 | 已采纳 |
| [0056](0056-launcher-delete-via-trash.md) | 删启动器也用 /usr/bin/trash | 已采纳 |
| [0057](0057-open-iso.md) | 打开光盘映像：挂载，运行光盘的安装程序 | 已采纳 |
| [0058](0058-eject-after-preview.md) | 预览完推出这次挂上的光盘；CI 上真的挂载一次 | 已采纳 |
| [0059](0059-open-archives.md) | 打开压缩包：解压到旁边，运行里面的程序 | 已采纳 |
| [0060](0060-archive-quarantine-and-space.md) | 解压：带上「从网上下载」标记，先查空间，补代码页 | 已采纳 |
| [0061](0061-open-reg.md) | 打开注册表文件：先看会改什么，确认后导入 | 已采纳 |
| [0062](0062-reg-import-binding.md) | 导入 .reg：看不懂的行不导入，预览和导入绑定同一份内容 | 已采纳 |
| [0063](0063-runtime-downgrade.md) | 换到 Wine 版本更低的运行时要 --force | 已采纳 |
| [0064](0064-gcenx-not-official.md) | Gcenx 的 Wine 构建不叫「官方」 | 已采纳 |
| [0065](0065-doctor-gpu.md) | doctor 的 host 报显卡 | 已采纳 |
| [0066](0066-more-windows-file-types.md) | exe 之外更多的 Windows 文件：.vbs 能运行，其他说明原因 | 已采纳 |
| [0067](0067-gstreamer-legal-and-dylibs.md) | GStreamer 的法律说明，和 libintl、glib 加载几份的实测 | 已采纳 |
| [0068](0068-in-process-gpu-after-program.md) | 补丁 0003：--in-process-gpu 插在程序名后面，不加在命令行末尾 | 已采纳 |
| [0069](0069-steam-game-launchers.md) | Windows 版 Steam 装好的游戏，在 Mac 上各有一个启动器 | 已采纳（0070 修订） |
| [0070](0070-steam-sync-safety.md) | Steam 启动器同步：更新中、库没接上时不删，同步排队 | 已采纳 |
| [0071](0071-ci-hardening.md) | CI 加固：默认只读、发布单独一个作业、action 钉提交哈希、钉 Rust 版本 | 已采纳（action 版本见 0072） |
| [0072](0072-actions-node24.md) | GitHub action 升到 Node 24 的大版本 | 已采纳 |
| [0073](0073-bench-report.md) | 硬件测试报告：scripts/bench.sh 和「硬件测试报告」issue 模板 | 已采纳 |
| [0074](0074-disc-copy-protection-hint.md) | 认出光盘防拷贝时提示「游戏可能启动不了」 | 已采纳 |
| [0075](0075-no-whole-disk-z-drive.md) | 新环境不再把整个 Mac 磁盘映射成 Z: | 已采纳 |
| [0076](0076-one-line-install-and-icon.md) | 一句话安装，Keainie.app 装进「应用程序」并带原创图标 | 已采纳 |
| [0077](0077-launcher-settings-before-launch.md) | 启动器两种启动：双击直接启动，按住 Option 双击先看启动设置 | 已采纳 |
| [0078](0078-run-double-dash.md) | `keainie run` 用 `--` 隔开程序的参数 | 已采纳 |
| [0079](0079-machine-readable-launch-events.md) | 启动程序时输出机器可读的事件行，不再匹配中文提示 | 已采纳 |
| [0080](0080-fullscreen-findings.md) | 全屏：用游戏自己的「全屏窗口化」，Keainie 不改游戏设置、不给 Wine 打补丁 | 已采纳 |
| [0081](0081-wineserver-guard.md) | `keainie run` 看着 wineserver：它意外退出时结束环境里卡住的程序，显示器才能还原 | 已采纳 |
| [0082](0082-remind-only-anti-cheat.md) | HoYoKProtect 这类反作弊「只提醒」：照样建启动器，专门说清风险 | 已采纳 |
| [0083](0083-diagnose-report.md) | `keainie diagnose`：一个抹掉隐私的诊断文件，开 issue 时附上 | 已采纳 |
| [0084](0084-hoyoplay-in-process-gpu.md) | HoYoPlay 启动器登记进「浏览器进程里做 GPU」，修白屏 | 已采纳 |
| [0085](0085-zzz-anti-cheat-driver-fails.md) | 绝区零实测：反作弊驱动加载失败后闪退；提示改成「现在玩不了」，停在这里 | 已采纳 |
| [0086](0086-gamepad-mode.md) | PlayStation 手柄默认映射成 XInput 手柄，按环境可以改回原样（`--gamepad raw`） | 已采纳 |
| [0087](0087-anti-cheat-driver-kernel-apis.md) | B87 调查：上游 Wine 和 Proton 都没有 WDFLDR；不用社区「直接返回成功」的桩，分两步补通用内核接口 | 已采纳 |
| [0088](0088-run-log-header-and-errors.md) | 运行日志写明程序、参数、设置和退出码，默认打开 Wine 的 err；参数里的凭证写之前就抹掉 | 已采纳 |
| [0089](0089-chromium-by-files-and-local-pe-builds.md) | 补丁 0003 按特征文件认 Chromium 程序（名单只当例外）；`scripts/wine-dev.sh` 在本机重编 Windows 侧模块测补丁 | 已采纳 |
| [0090](0090-ntoskrnl-backport-from-upstream.md) | B87 第一步：从上游 Wine 移植 23 个内核接口（补丁 0007，逐条署名），不带把物理地址当虚拟地址的半桩 | 已采纳 |
| [0091](0091-b62-before-next-runtime.md) | B62（去掉 CrossOver 字样）改成下一次构建运行时之前必做，先如实写明残留；k6 定默认前照 ADR 0050 比性能 | 已采纳 |
| [0092](0092-b87-step2-first-observation.md) | B87 第二步第一次观察：驱动能加载、KMDF 1.9 绑定成功，没调任何框架函数，查完内核模块列表（Wine 给的是假的）后自己报版本检查失败；下一步评估真实的模块列表 | 已采纳 |
| [0093](0093-real-kernel-module-list.md) | B87：补丁 0008 让 ntoskrnl 按真实加载的模块回答模块列表（上游 bug 50208），附不依赖反作弊的探针；驱动单独加载能观察到的已经到头，下一步走正常流程 | 已采纳 |
| [0094](0094-codex-first-batch-merge.md) | Codex 成品的合并办法（只打测试应失败、整份应通过、读实现、一题一提交）；管理根目录本身可以是链接；诊断不再抹 -keyboard、--codepage | 已采纳 |
| [0095](0095-no-new-crates-for-prototypes.md) | 默认关着的原型不为它新加依赖（T-014 退回去掉 rustix）；成品先 rebase 到最新 main 再交（T-020 退回） | 已采纳 |
| [0096](0096-b62-neutral-runtime-labels.md) | B62：补丁 0009 去掉用户看得见的 CrossOver、CodeWeavers 字样（k7 起）；Mac 进程名不带「Windows」；更正 ADR 0091 的残留清单（`wine --version` 里其实没有） | 已采纳 |
| [0097](0097-b80b-whole-desktop-deferred.md) | B80b（整块 Windows 桌面放进一个 Mac 窗口）暂缓：Mac 驱动要跨进程画进同一窗口，估计改 1300～2800 行；T-016 的开关不合并 | 已采纳 |
| [0098](0098-advisor-release-review.md) | 顾问 issue #2 六点：三点已被 Codex 修好；诊断报告改成只显示名单里完整名字的变量值；App 更新、兼容性表记进 BACKLOG | 已采纳 |
| [0099](0099-recoverable-app-install.md) | 装 Keainie.app 先复制到临时位置、核对后再换，失败时原来那份留着；install.sh 用 build-app.sh 告诉它的安装位置 | 已采纳 |
| [0100](0100-moltenvk-deprecated-kosmickrisp.md) | MoltenVK 已被 Khronos 弃用、接班的是 KosmicKrisp（macOS 26 起、苹果芯片原生）；现在不换，x86_64 构建和对比排进 B92 | 已采纳 |
| [0101](0101-compat-table.md) | 兼容性表 docs/compat.md：一次实测一行，写清机器、运行时、日期、走到哪一步；首页摘要从它来 | 已采纳 |
| [0102](0102-app-diagnose-button.md) | Keainie.app 的说明窗口、错误提示和失败的输出窗口里都能「生成诊断报告…」，在访达里选中报告、说明怎么附到 issue | 已采纳 |
| [0103](0103-installer-launcher-from-app.md) | 在访达里双击安装包，装好后自动建 Mac 启动器并提示在哪；open 的计划多一个 installer 字段 | 已采纳 |
| [0104](0104-swift-tests-in-ci.md) | Keainie.app 的 Swift 测试由 scripts/test-swift.sh 跑、进 CI（没登记的测试文件报错）；B48 等 B92 | 已采纳 |
| [0105](0105-prebuilt-app-package.md) | 预先构建 Keainie.app 打成带许可证的包（package-app.sh、third-party-licenses.sh、app.yml），一句话安装以后不用装 Xcode 和 Rust（第一步） | 已采纳 |
| [0106](0106-install-downloads-prebuilt-app.md) | 一句话安装下载钉死 sha256 的预构建 Keainie.app，不用 Xcode 和 Rust；源码目录里、KEAINIE_FROM_SOURCE=1 时照旧构建 | 已采纳 |
| [0107](0107-open-file-with-program.md) | `keainie open <文件> --with <程序>`：用指定的 Windows 程序打开 Mac 上的文件，文件夹映射成盘符、和共享盘同样的检查 | 已采纳 |
| [0108](0108-mcp-open-with.md) | MCP 的 open 工具加 `with`：用指定的 Windows 程序打开文件；不能和导入 .reg 的参数一起用 | 已采纳 |
| [0109](0109-app-open-with.md) | Keainie.app 欢迎窗口加「用 Windows 程序打开文件…」：先选文件再选程序，预览、确认后运行；顺带修两个偶尔失败的锁测试 | 已采纳 |
| [0110](0110-build-kosmickrisp.md) | 从 Mesa 官方源码构建 KosmicKrisp：原生编 mesa_clc，再交叉编 Rosetta 下的 Wine 用的 x86_64 驱动（B92 第一步，CI 只出产物） | 已采用 |
| [0111](0111-kosmickrisp-not-yet.md) | KosmicKrisp 26.3.1 实测：比 MoltenVK 慢（D3D12 慢 31%～67%），功能级别还是 11_0，先不换，Mesa 新大版本再测（B92 第二步） | 已采用 |
| [0112](0112-moltenvk-settings-unchanged.md) | MoltenVK 的设置不改默认：关参数缓冲 D3D12 快约 6%，但描述符上限缩到 128，真实游戏会出问题（B49 第一步） | 已采用 |
| [0113](0113-handoff-docs-and-check-script.md) | 接手用的 llms.txt、docs/ai-loop.md、PR 模板和一键检查 scripts/check.sh（不用 justfile）（B65） | 已采用 |
| [0114](0114-run-wine-own-tests.md) | 本机编 Wine 自带的测试（wine-dev.sh test）；测试抓到补丁 0007 的缺口，补成 0010（B89） | 已采用 |
| [0115](0115-k6-default-runtime.md) | Keainie Wine k6 设为默认运行时：帧率和 k5 的差别在波动以内（B72） | 已采用 |
| [0116](0116-order-after-k6.md) | k6 之后的顺序：k7、中文输入和语音、Chromium 启动器，然后主攻 DXMT 的 D3D12 | 已采用 |
| [0117](0117-short-chain-long-line.md) | 新开「短链」长线：缩短游戏到硬件之间的路，第一阶段只测量，数据出来由用户决定 | 已采用 |
| [0118](0118-present-cap-only-in-background.md) | 出图 120 fps 上限只对不在前台的窗口有效，前台的游戏不受限，更正 ADR 0030 | 已采用 |
| [0119](0119-own-base.md) | 从零写自己的底座，定为主攻：先写下半截，上半截先用 Wine 的当脚手架；单独目录，LGPL | 已采用 |
| [0120](0120-base-breadth-then-depth.md) | 底座先把启动要用的 34 种系统调用铺开，再把常走的几种做深；记分牌只数和真 Windows 对上的 | 已采用 |
| [0121](0121-answers-from-real-windows.md) | 标准答案只从真 Windows 跑出来，和任意一个版本一样就算对；Wine 的结果不算 | 已采用 |
| [0122](0122-map-image-like-real-windows.md) | 第一次映射 exe、dll 时底座自己改好重定位，和真 Windows 一样；k6 是留给 ntdll 改 | 已采用；更正：只对带 DYNAMICBASE 的文件成立 |
| [0123](0123-scoring-undocumented-calls-and-ratchet.md) | 没有公开文档的 6 种调用不算分；记分牌的门禁按题比，以前对的不许变错，新题可以先错着 | 已采用 |
| [0124](0124-k7-default-runtime.md) | Keainie Wine k7 设为默认：看得见的 CrossOver 字样没有了，驱动测试从 9 项失败减到 7 项，速度和 k6 一样 | 已采用 |
| [0125](0125-only-dynamicbase-images-relocated.md) | 不带 DYNAMICBASE 的文件，底座映射时不改重定位，返回「不在首选地址」；补全 ADR 0122 | 已采用 |
| [0126](0126-bad-relocation-tables.md) | 重定位表不合格时整个文件都不改：先查完整张表再动手，规则照真 Windows 的答案 | 已采用 |
| [0127](0127-first-windows-code.md) | 底座在 x86_64 进程里直接映射、执行 Windows 代码：mmap 加 mprotect，两边调用用 `extern "win64"` | 已采用 |
