# 架构决定记录（ADR）

方向、架构、做了就难改的决定一条（小步骤写进提交说明或原 ADR 的「后来」，ADR 0212），编号递增，写清楚背景、决定和后果。决定被推翻时不删旧记录，写一条新的并在旧的里标「已被 NNNN 取代」。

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
| [0069](0069-steam-game-launchers.md) | Windows 版 Steam 装好的游戏，在 Mac 上各有一个启动器 | 已采纳 |
| [0070](0070-steam-sync-safety.md) | Steam 启动器同步：更新中、库没接上时不删，同步排队 | 已采纳 |
| [0071](0071-ci-hardening.md) | CI 加固：默认只读、发布单独一个作业、action 钉提交哈希、钉 Rust 版本 | 已采纳 |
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
| [0128](0128-swap-gs-slots-on-every-crossing.md) | 每次进出 Windows 代码都把 gs 里的三格换过去、换回来：留着不换，线程退出时整个进程会被终止 | 草稿 |
| [0129](0129-syscall-numbers-and-shared-page.md) | 系统调用的编号从 ntdll.dll 里读；共享数据页要先于任何系统调用放好，底座要有自己的、留出低地址的可执行文件 | 草稿 |
| [0130](0130-score-single-calls-and-whole-probe.md) | 记分牌分两栏：「单题」看一种调用对不对（要经过 ntdll.dll 的入口），「整卷」看整个探针；分开写，不相加 | 草稿 |
| [0131](0131-check-data-first-and-mac-keeps-position.md) | 写文件之前先确认数据都能读（macOS 会写进一半才报错），当前位置交给 macOS 记；管道、控制台的规则 | 草稿 |
| [0132](0132-low-addresses-and-entry.md) | 低 8 GB 在链接时就划给 Windows 代码，放好共享数据页；系统调用的入口只搬参数、换 gs、分派 | 草稿 |
| [0133](0133-start-data-and-direct-imports.md) | 命令行、环境变量、标准输入输出照真 Windows 的样子造；第 ① 关先由底座自己接上导入的函数 | 草稿 |
| [0134](0134-ime-position-before-each-key.md) | 送每个按键给 Mac 输入法之前，先按程序最后说的重新算候选窗口的位置 | 草稿 |
| [0135](0135-own-page-table-for-program-memory.md) | 程序的内存状态记在本进程的一张表里；Windows 的 4 KB 页和 Mac 的页分开算 | 草稿 |
| [0136](0136-sections-and-first-write-copies.md) | 共享内存用 macOS 的共享内存做；写时复制由底座在第一次写的时候复制 | 草稿 |
| [0137](0137-images-laid-out-once-placed-on-first-use.md) | exe、dll 摆好一份放在共享内存里，第一次要用地址时才定下放在哪 | 草稿 |
| [0138](0138-chromium-switch-on-direct-launch.md) | Keainie 直接启动的 Chromium 程序，在 Mac 这一侧照补丁 0003 的规则加 `--in-process-gpu` | 已采用 |
| [0139](0139-loader-places-images-through-the-memory-table.md) | 底座自己放 exe 和 ntdll.dll 也走内存表 | 草稿 |
| [0140](0140-process-and-thread-blocks-in-the-memory-table.md) | 进程、线程的数据块和启动参数从内存表里要 | 草稿 |
| [0141](0141-guard-pages-once-and-stack-growth.md) | 保护页碰一次就去掉；栈一页一页往下长 | 草稿 |
| [0142](0142-short-chain-releases-idle-performance.md) | 短链改目标：不数层数，把闲着的性能放出来 | 已采用 |
| [0143](0143-thread-stacks-from-the-memory-table.md) | 线程的栈从内存表要，照 exe 文件头预留，碰到保护页往下长 | 草稿 |
| [0144](0144-windows-code-runs-on-its-own-stack.md) | Windows 代码在自己的栈上跑，回 Mac 这边换回 Mac 线程的栈 | 草稿 |
| [0145](0145-stop-stacking-unverified-code.md) | 等 Rosetta 恢复时不再往上叠没验证的代码；两道题改成和编译器、时机无关 | 已采用 |
| [0146](0146-exceptions-delivered-like-real-windows.md) | 异常照真 Windows 交给程序：先有第十一批的答案；栈用完的位置要改 | 已采用 |
| [0147](0147-object-names-in-process-first.md) | 有名字的对象：名字空间先放在本进程里，查名字的规则照真 Windows | 已采用 |
| [0148](0148-dxmt-d3d12-same-source-build-flags.md) | DXMT 的 D3D12 测试版不另钉提交，同一份 v0.81 源码打开编译开关；DLSS 那部分的许可证和影响查清了 | 已采用 |
| [0149](0149-query-calls-fill-reserved-fields-by-measurement.md) | 查进程、查系统、查时间：文档写着「保留」的格子，照真 Windows 上量出来的填，系统不写的字节底座也不写 | 已采用 |
| [0150](0150-thread-objects-and-thread-queries.md) | 底座有了线程对象；查线程照真 Windows 的先后顺序：类别、长度、句柄、权限 | 已采用 |
| [0151](0151-reclaim-drive-letters-whose-folder-is-gone.md) | 盘符用完时，收回指向已经不在了的文件夹的那个；外接盘没接上的、共享盘、还在用的不收 | 已采用 |
| [0152](0152-main-thread-starts-at-exe-entry.md) | 主线程从 exe 的入口开始跑；每条 Mac 线程记住自己当的是哪个 Windows 线程 | 已采用 |
| [0153](0153-answers-survive-a-machine-that-crashes.md) | 出题这一侧扛得住会崩的机器：栈用完那组挪进子进程，答题前先打出机器，失败分两类 | 已采用 |
| [0154](0154-process-token-and-token-queries.md) | 底座有了进程的令牌；查令牌先看类别、再看句柄和权限、最后看长度 | 已采用 |
| [0155](0155-pick-one-runtime-without-running-it.md) | 启动程序只查要用的那一个运行时，不跑 `wine --version`：`keainie run` 自己多花的从约 143 毫秒降到约 19 毫秒 | 已采用 |
| [0156](0156-volume-device-information.md) | 查卷只答是哪类设备；Mac 的文件、管道、终端各对应磁盘、管道、控制台 | 已采用 |
| [0157](0157-drive-letters-and-file-names.md) | 底座的盘符和文件名：`\??\X:\…` 先拆开查写法，再在 Mac 上一段一段、不分大小写地找 | 已采用 |
| [0158](0158-open-existing-files.md) | 底座打开已有的文件：先查参数，再按 ADR 0157 的找法找，Mac 上照要的权限打开 | 已采用 |
| [0159](0159-faster-marker-search-and-no-scan-before-launch.md) | 启动程序再快 12 毫秒：找标记用 memchr，启动前不再扫所有进程 | 已采用 |
| [0160](0160-section-memory-in-unlinked-temp-files.md) | 底座的共享内存改用删了名字的临时文件：macOS 不许 shm_open 的内存执行 | 已采用 |
| [0161](0161-movable-images-avoid-their-preferred-base.md) | 能挪的映像第一次放，躲开文件里写的地址（真 Windows 随机放） | 已采用 |
| [0162](0162-gate-2-through-ntdll-startup.md) | 第 ② 关先走通 ntdll.dll 自己的启动流程，不自己写装载器 | 已采用 |
| [0163](0163-dxmt-32bit-without-sjlj-registration.md) | 32 位 DXMT 里不用异常的源文件关掉 SJLJ 异常登记：32 位 bgfx 快 67～81%，64 位不变 | 已采用 |
| [0164](0164-drives-for-ntdll-start.md) | 底座的盘：Z: 是 Mac 的根，C: 是底座自己的文件夹，`C:\windows\system32` 只读地挂运行时的 dll | 已采用 |
| [0165](0165-api-set-table-in-the-peb.md) | 底座照 Wine 的 unix 侧放 API 集合表：只读映射 `apisetschema.dll`，`.apiset` 节填进 PEB | 已采用 |
| [0166](0166-nls-tables-and-stack-probe.md) | 底座照 Wine 的 unix 侧给 NLS 表；Wine 清新线程的栈以前先一页页往下碰（补丁草稿） | 已采用 |
| [0167](0167-nt-continue.md) | 底座做 NtContinue：在 Mac 那一侧查好，回到 Windows 那一侧再换寄存器、跳过去 | 已采用 |
| [0168](0168-create-files.md) | 底座建文件：先查参数，找到了按 disposition 打开或清空，没有就建；关上时删掉跟着最后一个句柄走 | 已采用 |
| [0169](0169-create-events.md) | 底座建事件（NtCreateEvent）：先出题让真 Windows 答，名字照 section 那一套 | 已采用 |
| [0170](0170-dxmt-d3d12-preview.md) | DXMT 的 D3D12 测试版：构建脚本能多编 D3D12；去掉 GetCachedBlob 的 abort 后 bgfx 比 vkd3d 快约 2.45 倍 | 已采用 |
| [0171](0171-duplicate-handles.md) | 底座复制句柄（NtDuplicateObject）：先出题让真 Windows 答，关掉源句柄时新句柄落在同一个号码上 | 已采用 |
| [0172](0172-read-files.md) | 底座读文件（NtReadFile）：先出题让真 Windows 答，读到末尾也写结果、触发事件 | 已采用 |
| [0173](0173-named-pipes.md) | 底座开管道（NtCreateNamedPipeFile）：一个实例是一对 Mac 套接字，整卷越过 CreatePipe | 已采用 |
| [0174](0174-paths-outside-every-drive.md) | 程序所在的 Mac 文件夹不在任何盘上时 Wine 不再崩溃、程序找得到自己（补丁 0012，随 k8） | 已采用 |
| [0175](0175-guard-page-exceptions-to-the-program.md) | 程序自己碰保护页时，底座照 Wine 的摆法把异常交给程序：整卷越过保护页，对上 584 → 835 道 | 已采用 |
| [0176](0176-processor-information.md) | 底座答处理器信息（NtQuerySystemInformation 第 1 类）：先出题让真 Windows 答，整卷越过 GetSystemInfo，对上 835 → 903 道 | 已采用 |
| [0177](0177-file-position.md) | 底座答文件读写到哪了（NtQueryInformationFile、NtSetInformationFile 的第 14 类）：先出题让真 Windows 答，单题 26 / 32 → 28 / 34，整卷对上 903 → 978 道 | 已采用 |
| [0178](0178-32-bit-programs-without-start-exe.md) | 32 位程序不再经 start.exe 转一道：只能走 WoW64 的 Wine 设 WINEARCH=wow64，命令行和 64 位一样，启动 273 → 95 毫秒 | 已采用 |
| [0179](0179-wait-for-single-object.md) | 底座等一个东西触发（NtWaitForSingleObject）：先出题让真 Windows 答，单题 28 / 34 → 29 / 35，整卷对上 978 → 1021 道 | 已采用 |
| [0180](0180-fs-control-pipe-peek.md) | 底座给文件系统下命令（NtFsControlFile），先做看一眼管道：题挪成单题也能问，单题 29 / 35 → 30 / 36，整卷对上 1021 → 1026 道 | 已采用 |
| [0181](0181-delay-execution.md) | 底座让线程睡一会儿（NtDelayExecution，程序里的 Sleep）：睡 0 答没让出去、地址不是 4 的倍数答没对齐；单题 30 / 36 → 31 / 37，整卷对上 1026 → 1039 道 | 已采用 |
| [0182](0182-dxmt-d3d12-bgfx-examples.md) | 拿 bgfx 的 56 个示例当真的 D3D12 程序：DXMT 测试版跑通 54 个（vkd3d 55 个），37 处没写完的一处都没碰到，只差 54-s2h 一个 DXIL 着色器 | 已采用 |
| [0183](0183-handle-flags-and-object-info.md) | 底座查、设句柄的标志和对象的信息（NtQueryObject、NtSetInformationObject，程序里的 GetHandleInformation、SetHandleInformation）：先看放的地方再看句柄，设的时候句柄最后看、坏了答 C0000022；顺手把睡 0 那 4 道改成两种答法都算对；单题 31 / 37 → 33 / 39，整卷对上 1039 → 1113 道 | 已采用 |
| [0184](0184-ntdll-in-known-dlls.md) | 底座启动时把 ntdll.dll 的映像 section 放进 `\KnownDlls`（程序打得开，Wine 的装载器装哪个文件不变）；整卷对上 1113 → 1120 道，名字空间剩下的卡在会话目录和 `Local` 链接 | 已采用 |
| [0185](0185-session-directory-and-symbolic-links.md) | 底座有了会话目录和符号链接（`Local`、`Global`、`Session`，会话号 1 写进 PEB）：标准答案第三十一批 40 道，单题 33 / 39 → 34 / 40，整卷对上 1120 → 1173 道 | 已采用 |
| [0186](0186-dxmt-dxil-block-order.md) | DXMT 把 DXIL 着色器翻成 Metal 时改按逆后序翻块（补丁 d3d12/0002，只进 D3D12 测试版）：原来按块的排列顺序翻，被支配的块排在前面就说「引用了还没翻的值」，bgfx 的 54-s2h 建不出管线；改后也撑满 15 秒。顺手修 examples.sh 启动记录一多就被 SIGPIPE 打断 | 已采用 |
| [0187](0187-answers-on-amx-machines.md) | 标准答案机的两处偶发：栈溢出那组只在开着 AMX 的机器上崩（5 次 5 台），是真 Windows 本来就这样；这种机器答一行「这台答不了」，比答案时跳过这组。32 位映射 64 位映像放不到系统挑的地方就换个新文件重来 | 已采用 |
| [0188](0188-whole-probe-past-terminate.md) | 整卷开不了子进程时跳过结束进程那组（原来拿到 NULL，把出题程序自己结束了），`NtFsControlFile` 15 道全对；整卷照官方比法（和任意一个版本一样就算对）算分，旧的 1173 改正为 1178，现在 1193 | 已采用 |
| [0189](0189-access-violations-to-the-program.md) | 程序读写坏地址、跳进不能执行的页，底座把访问违例 C0000005 交给程序（和保护页同一条路，读 0、写 1、执行 8 加地址）；详细模式里照旧说一句在哪。整卷答到 1214 道、对上 1199 道，停在除以零（SIGFPE） | 已采用 |
| [0190](0190-dlss-to-metalfx-preview.md) | DLSS 转 MetalFX 的两个 dll（DXMT 自己的 nvapi64.dll、nvngx.dll）进了 D3D12 测试版，开关默认关：关着和没装一样，开着报成 NVIDIA；bgfx 离屏帧率 D3D11 开着慢 0.4%（程序自己每帧多问一次 nvapi），D3D12 快 3～5%（原因没找到），画面一样。DLSS 本身等有程序再测 | 已采用 |
| [0191](0191-traps-to-the-program.md) | 除以零、断点、坏指令、特权指令，底座也交给程序（SIGFPE、SIGTRAP、SIGILL，hlt 这类是陷阱号 13 的 SIGSEGV；Rosetta 把读控制寄存器报成坏指令，也认成特权指令）；标准答案第三十二批 3 道。整卷第一次经底座跑完，记分牌「整卷」0 → 27 / 41，对上 1207 / 1325 | 已采用 |
| [0192](0192-divide-overflow.md) | 除法的商放不下，底座答整数溢出 C0000095：Rosetta 给的和除以零一模一样，解码那条 div/idiv（寄存器、内存、相对 rip、SIB）看除数是不是 0。整卷对上 1208 / 1325 | 已采用 |
| [0193](0193-raised-exceptions-in-ntdll.md) | 程序自己抛的异常照真 Windows 带标志 0x80、叫「继续」处理函数：Wine 在程序这一侧就交完了，改的是借来的 ntdll.dll（`base/wine-patches/0002`，草稿）；先问了真 Windows 3 道。整卷对上 1214 / 1328 | 已采用 |
| [0194](0194-second-thread.md) | 底座能开第二条线程：`NtCreateThreadEx` 开一条 Mac 线程、从内存表要 TEB 和栈，挂起着等 `NtResumeThread`，再照主线程从 `LdrInitializeThunk` 进去；`NtTerminateThread` 结束自己时跳回这条 Mac 线程的最外层；查线程第 0、12 类；等待真的会等（事件触发、线程结束叫醒在等的）。整卷对上 1230 / 1328（只换底座）、1236 / 1328（再加 Wine 补丁），按调用算 28 / 41 | 已采用 |
| [0195](0195-open-process-token.md) | 底座能打开进程的令牌（`NtOpenProcessToken`、`Ex`，第三十四批 18 道）、会触发事件（`NtSetEvent`）；底座的令牌算普通用户、没提权：答案取决于权限的题，出题时想好普通用户答什么，链接题改用只要查询打开（顾问在桌面机上以普通用户跑出来的）。单题 35 / 41，整卷对上 1264 / 1347（只换底座）、1270 / 1347（再加 Wine 补丁），按调用 30 / 42 | 已采用 |
| [0196](0196-process-id.md) | 底座给程序的进程号是 Mac 的进程号乘 4（不是 0、是 4 的倍数，同时跑的几个不撞，线程号跳过它），线程数据块、查进程和查线程的第 0 类都写它；查进程补上第 18 类（优先级类别）、第 21 类（处理器掩码，64 位认 8 和 16 两种长度），第三十五批 13 道。整卷对上 1279 / 1360（只换底座）、1285 / 1360（再加 Wine 补丁），按调用 31 / 42 | 已采用 |
| [0197](0197-generic-host-names-are-not-private.md) | 主机名、电脑名只由苹果的通用名字组成的（`Mac`、`MacBook-Pro-2`、`Mac mini (3)`）不当隐私抹：重启后 `hostname -s` 变成 `Mac`，照抹的话诊断报告里每个「Mac」都没了，`bench.sh` 的自测也过不了；带人名的照抹 | 已采用 |
| [0198](0198-registry-in-memory.md) | 底座有了注册表，先只在内存里：开、建、写值、读值、删键 6 个调用照真 Windows 的答案，读值三种摆法（第 1 类数据对齐到 8，第三十六批问的）；整卷两栏 1316 / 1364、1322 / 1364，按调用 36 / 42 | 已采用 |
| [0199](0199-memory-counters.md) | 底座答得出内存用量和时钟调整：查进程第 3 类（64 位只认 0x58、0x60）、查系统第 2 类（性能信息，给少了也行、至少 0x138）、第 28 类（长度正好 12）；Mac 的数用 `task_info`、`host_statistics64`，Rosetta 里页要用 `host_page_size`（16 KB）；第三十七批 18 道，`basic_layout` 也对上了。整卷两栏 1335 / 1382、1341 / 1382，按调用 37 / 42 | 已采用 |
| [0200](0200-registry-listing.md) | 底座的注册表能列举子键（按名字排、不分大小写）、列举值（写的先后）、查键第 0～8 类；键记下类名、最后写的时间；类名对齐和整条路径里 `SOFTWARE` 的大小写两版 Windows 不一样，照 2025；第三十八批 47 道（问了两轮）。整卷两栏 1382 / 1429、1388 / 1429，按调用 40 / 45 | 已采用 |
| [0201](0201-wine-source-only-for-the-interface.md) | 底座不是抄 Wine：Wine 的源码只用来对接（借来的 dll 要底座交什么）、当线索（真 Windows 答过才算）、借思路（以后按性能重新看）；已有的 38 处逐条分好；记分牌加一栏性能 | 已采用 |
| [0202](0202-first-principles.md) | 第一性（用户定的）：目的（一台 Mac 也能和朋友玩同一个 Windows 游戏）、事实（唯一的标准是真 Windows 的回答）、代价（每一层都要拿测量数据说明凭什么不能少）；写在攻坚手册最前面，以后的 ADR 注明靠哪一条 | 已采用 |
| [0203](0203-base-performance-column.md) | 底座的性能一栏（第一性 3）：同一个程序交替经底座和 k7 各跑 7 轮，要问 wineserver 的底座快 18～134 倍；冷启动那张表量得不对（等了管道），改量后两边差不多、Wine 第一次打开约 1 秒（「后来」）；便宜的调用底座慢 10～43%，每帧最多的 `NtQueryPerformanceCounter` 底座还没有 | 已采用 |
| [0204](0204-performance-counter.md) | 看时间 `NtQueryPerformanceCounter`（第三十九批 15 道，四台答一样）：频率 10 MHz；两个指针先查 4 对齐（不对答 80000002）、再查能不能写（不能答 C0000005），有一个不行就什么都不写；底座用 Mac 的 `CLOCK_MONOTONIC_RAW`；整卷 1397 / 1403（共 1444）、按调用 41 / 46 | 已采用 |
| [0205](0205-read-the-clock-only-when-needed.md) | 睡和等只在要「到哪个时刻」时才读钟（Codex T-212 的线索，自己量）：睡 0 273 → 240 纳秒、等已经好了的事件 96 → 59，比 Wine 快了；新加 `tools/base-bench/compare.py` 比前后；没改到的路会随代码挪位置动 4%～11%，三个对照写清楚 | 已采用 |
| [0206](0206-where-the-first-second-goes.md) | Wine 第一次打开的 1 秒花在哪（B112）：`keainie run` 在真 Wine 上几乎不多花（冷 1033 对 1023、热 78 对 81 毫秒）；约 870 毫秒在等 wineboot 和 services 挨个起开机服务；热着的后台进程约 97 MB；选了第 1 条：退出后留 30 秒，换运行时、改设置、删环境、退出 Keainie 时先停，开关 0 不留（下一个主线轮做） | 已采用 |
| [0207](0207-measure-the-exit-not-the-poll.md) | 量启动时间要等到程序真退出那一刻（Codex T-214、T-215）：多的 30 毫秒是 Python 3.9 限时等退出时分级睡；`tools/base-bench/timing.py` 改成线程里阻塞等，失败的那次不进中位数，辅助命令有时限；重量：底座 52、Wine 在跑 59、没在跑 1005 毫秒，`keainie run` 比直接 wine 多约 9～14 毫秒 | 已采用 |
| [0208](0208-where-a-cheap-call-spends-its-time.md) | 一次便宜调用的时间花在哪：进出底座约 27 纳秒（新加「编号不存在」的空调用），`NtQuerySystemTime` 自己约 46，大半在把 `SystemTime` 换成格数；改成直接读 `CLOCK_REALTIME`、u64 换算，73 → 55 纳秒（Wine 52）；`counter()`、进出的 27 纳秒、一字节一字节抄是下一步 | 已采用 |
| [0209](0209-ask-windows-about-child-processes.md) | 先问真 Windows 开子进程（第四十批，`CreateProcess/` 15 道，经公开的 CreateProcessW 开探针自己）：四台服务器、Windows 11 桌面机、k7 答得一样，旧答案一道没变；`compare.awk` 把这组单算一项；整卷 1398 / 1404（共 1459）、41 / 47 | 已采用 |
| [0210](0210-keep-the-session-30-seconds.md) | 程序都退出后会话再留 30 秒（B112 第 1 条）：`wineserver -p30`；照 Wine 的规矩认「空着」，认不出来的算程序；改设置、换运行时、手柄重启时空着就先停，有程序就等；`--linger 0` 不留；退出 5 秒后再打开 1051 → 105 毫秒，冷启动 1028 → 1006，留着时 97 MB、CPU 2% | 已采用 |
| [0211](0211-base-starts-child-processes.md) | 底座开子进程：每个子进程另起一个 `keainie-base`（`--child`），父子之间私有的套接字：开始、装好、放行、完整的 32 位退出码；`CreateProcess` 1 → 12 / 15、`NtTerminateProcess` 0 → 14 / 15，整卷 1424 / 1430（共 1459）、41 / 47 | 已采用 |
| [0212](0212-explore-rounds-and-lighter-records.md) | 分探路轮和定型轮（每 4 轮：2 轮底座定型、1 轮探路、1 轮主线；探路在本机分支上做，不推不合并、不走门禁，没成写一行）；只有方向、架构、难改的决定才写新 ADR，小步骤写提交说明或原 ADR 的「后来」；没证据的风险先记 BACKLOG，误关游戏、丢数据照旧插队 | 已采用 |
| [0213](0213-ui-text-in-replaceable-language-files.md) | 界面文字放进可替换的语言文件（用户 2026-12-13 要的）：给用户看的字和代码分开，每种语言一个纯文本文件，中文是原文和退路、先加英文；App 用苹果的本地化，另认用户自己的语言文件夹；App 读 CLI 只走 `--json`；新字走语言文件，旧字先搬 App 再搬 CLI | 已采用 |
| [0214](0214-own-window-layer.md) | 窗口层自己写：底座直接答 win32u 的系统调用，窗口用 AppKit 建，不对接 wineserver 的窗口协议、不借 winemac.drv（第三轮探路实测：最小窗口 49 种系统调用、去掉注册表 276 次请求；慢在 Cocoa 主线程、输入法窗、显示设备刷新，不在请求次数上） | 已采用 |
| [0215](0215-first-process-environment.md) | 第一个进程的起始环境由底座照真 Windows 的默认环境造（第四十四批和补题），按名字排；用户名固定是 Keainie，电脑名每个环境第一次起时生成 DESKTOP-XXXXXXX，都不用 Mac 的 | 已采用 |
| [0216](0216-semaphores-and-mutexes.md) | 信号量和互斥体（第四十六批）：一套「拿走」的规矩不分类型（按地址排锁、一起拿）；信号量的计数、上限、放、查，互斥体的拥有者、递归、被放弃（线程结束时）照真 Windows | 已采用 |
| [0217](0217-global-atoms.md) | 全局原子（第四十八批）：一张不分大小写、计引用的表，"#十进制" 是整数原子，查要按 4 个字节对齐、名字截短也留 0，照真 Windows；先放在进程里 | 已采用 |
| [0218](0218-system-metrics.md) | 系统指标（GetSystemMetrics）：和机器无关的照真 Windows 0～99 号，屏幕有关的照 Mac 的显示器（点，配 DPI 96）；Wine 私有的子号集中进「对接 Wine」的表，启动时核 win32u 的指纹，对不上就不答 | 已采用 |
| [0219](0219-freed-addresses-stay-with-the-base.md) | 程序放掉的地址（低 8 GB 以外的）不还给 Mac，盖成不许碰的占位留在底座手里；程序再要同一个地址、不指定地址的再要，都先用留着的。修掉放掉再要同一个地址偶发撞上（C0000018） | 已采用 |
| [0220](0220-system-colors.md) | 系统颜色（GetSysColor，Wine 私有子号 6）照真 Windows 2022、2025 默认主题答；两版只有强调色（13、29 号）不一样，照新的那版。画刷、画笔等 GDI | 已采用 |
| [0221](0221-atoms-pinned-at-the-limit.md) | 原子的引用数到头（同一个名字加到第 65,536 次）就钉住：引用数停在 ffff、标志 1，之后删都答 40000019、一直都在（真 Windows 四卷一样）。截短时取双数字节、截断处写 0，底座本来就对 | 已采用 |
| [0222](0222-gdi-first-half-map.md) | 探路 GDI 的前一半（游戏窗口要的）：问了真 Windows 库存对象、系统颜色画刷、屏幕和窗口的 DC、BeginPaint、FillRect；底座卡在建窗口之前，GetStockObject 就崩（没给 PEB 里的 GDI 对象表）。先后：GDI 对象表和库存对象 → 建窗口那一串 → DC 和画 | 已采用 |
| [0223](0223-hold-partly-spare-ranges.md) | 程序要的地址只有一部分是底座留着的：留着的直接拿、只向 Mac 要缺的几段，整段占好再盖，不再先还再要（中间 Mac 能拿走）；MEM_TOP_DOWN 从留着的里挑最高的；32 位 image_other_bits 的题改成不带 DYNAMICBASE、放在空着的地方 | 已采用 |
| [0224](0224-gdi-table-and-stock-objects.md) | 底座给借来的 gdi32 放 GDI 对象表（布局是 Wine 的，进对接表、受版本核对管）：库存对象 0～19、默认位图、系统颜色画刷照真 Windows 答，删了照样在；GetStockObject(20)、(21) 是 gdi32 自己答的，改不了 | 已采用 |
| [0225](0225-window-chain-map.md) | 探路建窗口那一串：没做的窗口调用答 C0000002 被当成了类和窗口句柄（2 道假的对上），先改成答失败的值；窗口过程要底座反过来调用程序（用户态回调），底座还没有，排第二；之后窗口类、看不见的窗口、显示和消息 | 已采用 |
| [0226](0226-missing-window-calls-answer-failure.md) | 底座还没做的窗口调用（NtUser、NtGdi，原型不答 NTSTATUS 的）答 0、失败的值，不再被当成原子和窗口句柄；答状态码的 56 个照旧（名单进对接表）。window.exe 不崩了，假的 2 道去掉 | 已采用 |
| [0227](0227-window-classes-map.md) | 探路窗口类：31 道题问真 Windows（两版一样、Wine 也一样）——原子在 0xC000 以上、名字不分大小写、按（实例、名字）分、全局类、名字长度、注销；窗口类排到用户态回调前面先做 | 已采用 |
| [0228](0228-window-classes.md) | 窗口类：补问 7 道（顾问提醒），类的原子在窗口系统自己那张表里、和注册的窗口消息、剪贴板格式共用，不在全局原子表；照 ADR 0227 做类表和注册、查、注销，错误码写进 TEB；类的题 38 道对 37 道 | 已采用 |
| [0229](0229-user-callbacks.md) | 用户态回调：照 Wine 的 ntdll 在程序的栈上摆头、从 KiUserCallbackDispatcher 开始执行，回调里能再进系统调用、能套着开，NtCallbackReturn 带着数据跳回开它的那一层；顺带改掉类题里 3 处恒假的比较 | 已采用 |
| [0230](0230-create-hidden-window.md) | 建一个看不见的窗口：窗口表和 32 位句柄，照真 Windows 先后发 WM_GETMINMAXINFO、WM_NCCREATE、WM_NCCALCSIZE、WM_CREATE（4 号回调），DefWindowProc 照文档的边框指标算客户区；建窗口的三道题和真 Windows 一样 | 已采用 |
| [0231](0231-shared-data-time.md) | 共享数据页里的时间走起来：TickCount、中断时间、系统时间同一块内存放两处，先写 High2、再 Low、最后 High1；kqueue 周期定时器加 NOTE_CRITICAL 每 15.625 毫秒写一次（实测每步 15.4～15.9 毫秒，闲着时约 0.2% 一个核）；整卷加 5 道 SharedTime，1619 / 1684 | 已采用 |
| [0232](0232-ending-a-thread-inside-a-callback.md) | 线程在用户态回调里结束时不直接跳出口：开回调的各层收到 STATUS_THREAD_IS_TERMINATING 照常回来、放掉拿着的东西，最外面那次系统调用回答完再结束（Codex T-260 B、C）；给程序看的机器帧 rip 照 Wine 填入口里 0x14；普通系统调用照旧回到 0x1f，改了每次慢 4～5 纳秒 | 已采用 |
| [0233](0233-showing-a-window.md) | ShowWindow 照真 Windows 的 17 条消息：WM_SHOWWINDOW、两次 WM_WINDOWPOSCHANGING、激活（WM_ACTIVATEAPP、WM_NCACTIVATE 里问三次图标、WM_ACTIVATE 里给焦点和输入法的两条）、边框和背景、WM_WINDOWPOSCHANGED，再补发 WM_SIZE、WM_MOVE（CHANGED 的标志说客户区没变，所以是 ShowWindow 补的）；前台、活动窗口、焦点；UpdateWindow 发 WM_PAINT。先给 window.c 加每段的细节行、问过真 Windows 两版。窗口题 198 / 225 → 201 / 225 | 已采用 |
| [0234](0234-handing-windows-to-dxmt.md) | 探路：DXMT 要底座给三样——Wine 的 unix 库（NtQueryVirtualMemory 1000 类、按句柄调 .so 的函数表，winemetal.so 装时要的 ntdll.so、winemac.so 由底座先装替身）、Mac 驱动的 `macdrv_functions` 表（keainie-base 自己导出）、窗口客户区的 NSView。Mac 主线程只跑 AppKit、Windows 主线程另开（量过：空取 Cocoa 事件每次 5.5 µs，来回主线程 9.4 µs）。三角形题 triangle.c 在 Wine k7 + DXMT 上画对了 | 已采用 |
| [0235](0235-unix-libraries-of-other-dlls.md) | 底座能装别的 dll 的 unix 库：NtQueryVirtualMemory 的 1000 类照 Wine 答（映像记得自己的 Mac 路径，`<处理器>-windows/a.dll` 对 `<处理器>-unix/a.so`），unix 调用照表调（表长装的时候数，空的项、超出的不调）；装以前看它要的库，只许系统库和底座的替身 ntdll.so、winemac.so（build.rs 编），运行时自己的 unix 库不装。三角形题从进 main 以前就退，走到 DXMT 用 Metal 建好设备、建交换链时停（GetWindowThreadProcessId 还没做）。整卷、窗口题不变，不变慢 | 已采用 |
| [0236](0236-whose-window.md) | 窗口是谁的：窗口题加 GetWindowThreadProcessId 两问（活着的、销毁了的），真 Windows 两版一样；底座照答 NtUserCallHwndParam 的 GetWindowThread（线程号，进程号写进第二个参数，窗口不在答 0、错误码 1400、不写）。三角形过了交换链的进程检查，停在 DXMT 要 Mac 的视图（还没有真窗口）。窗口题 204 / 232 到 205 / 234（销毁那问等做 DestroyWindow），整卷不变 | 已采用 |
| [0237](0237-mac-main-thread-for-mac.md) | Mac 的主线程留给 Mac 的框架：Windows 的主线程另开一条 Mac 线程（8 MB 栈，QoS 照主线程的给，不然从 user-interactive 降成 default）；主线程等着做交给它的事，头一回有事才装 CoreFoundation、转 run loop（一开始就装，空程序启动慢 3 毫秒），经挂在通用模式上的源做，GCD 主队列也有人清。启动 55.5 对 55.2 毫秒，7 种系统调用加起来 1192.7 对 1187.0 纳秒，窗口题、整卷不变 | 已采用 |
| [0238](0238-real-mac-window-for-dxmt.md) | 真的 Mac 窗口和给 DXMT 的窗口表：顶层窗口在主线程上建 NSWindow 加客户区视图（有人要时才建，头一回连装 AppKit 约 100–120 毫秒，不开窗口的程序不付）；可执行文件导出 `macdrv_functions`，只填 DXMT 用的 5 项；先认 winemetal.so 的 LC_UUID，对过布局的两版 v0.81 才给表，不认得的明说、不崩。三角形题过了建 Metal 视图，D3D11 设备和交换链都建好，停在编着色器（Wine 的 d3dcompiler 要 wined3d 的 unix 那一半） | 已采用 |
| [0239](0239-triangle-drawn-on-the-base.md) | 三角形在底座上画出来了：三角形题有编好的着色器就直接用（Wine k7 上写出来、进了仓库，运行时编要的 d3dcompiler 靠 wined3d，单独定），底座上经 DXMT 画进真的 Mac 窗口，12 行答案和读回的像素和 Wine k7 + DXMT 一字不差，连跑 5 次一样；整个程序 390 毫秒，Wine k7 557 毫秒。`tools/nt-answers/triangle.sh` 每轮手动跑 | 已采用 |
| [0240](0240-message-queue-and-real-windows-triangle.md) | 消息队列的投递那一半、三角形对上真 Windows：底座做了 PostMessage、PeekMessage、GetMessage、PostQuitMessage、GetQueueStatus（base_nt::queue，单测 7 道）；窗口题加消息队列九行（Codex T-269 题稿，真 Windows 两版全对），底座对 3 行，窗口题 208 / 241；三角形加 WARP 跑法，真 Windows 两版、Wine k7、底座 12 行一字不差；空队列 PeekMessage 底座 73 纳秒、Wine k7 299；bench 在 Wine 上又能整套跑完 | 已采用 |
| [0241](0241-first-real-programs-lua-sqlite.md) | 头一回跑别人写的程序：Lua、SQLite 从官网下载编好上底座；栈最下面 64 KB 以上一开始就提交（Rosetta 中途缺页交不出异常），补了按名字查全部属性、按句柄查基本信息、改名，在 C 盘里跑的写成 C:；Lua 全过（files.lua 和 Wine 一样停住），SQLite 停在锁文件 | 已采用 |
| [0242](0242-file-locks-for-sqlite.md) | SQLite 在底座上跑起来了：文件锁（NtLockFile、NtUnlockFile）、写到盘上（NtFlushBuffersFile），先问真 Windows 68 道（两版、64 和 32 位一字不差），底座对 64 道；两个进程之间用 Mac 的 OFD 锁，读写只查这个进程的表（另一个进程锁住的 3 道没做）；整卷 1709 / 1775、按调用 58 / 65，真程序 32 → 39 / 47，SQLite 停在 WAL 要改文件尾 | 已采用 |
| [0243](0243-file-end-and-allocation.md) | 改文件尾（第 20 类）和分配量（第 19 类）：先问真 Windows 28 道（两版、64 和 32 位一字不差），底座全对；有 section 的文件不许截短（这个进程里的），分配量按盘的块大小取整；SQLite 14 行全对，真程序 39 → 46 / 47，整卷 1737 / 1803 | 已采用 |
| [0244](0244-shared-table-between-base-processes.md) | 几个底座进程共用一张表（临时文件夹里一个文件，mmap 共享）：进程槽用 OFD 锁占（进程没了 Mac 自己放，被 kill -9 的不用谁收尾），锁的提示按桶每进程一位，section 按文件记；别的进程锁住的地方不许读写（3 道对了），映射着的文件别的进程不许截短。先问真 Windows 15 道（映射文件共享 9 道是 Codex T-277 写的），底座对 12 道；整卷 1752 / 1818；启动多约 0.5 毫秒，另有代码摆放的影响 | 已采用 |
| [0245](0245-share-modes.md) | 共享方式：已经开着的文件再开一次让不让（C0000043）。先问真 Windows 26 道（`q_share.h`，题自己出的），底座全对；规矩在 `base_nt::share`，几个进程之间记在 ADR 0244 那张表里，被结束的进程不会一直占着；覆盖、取代先查再清空。整卷 1779 / 1844；开、关一次多约 1.4 微秒。量出 Rosetta 在运行时翻译底座自己的代码（占住前面 8 GB 的段引起的），下一轮把宿主搬进 dylib | 已采用 |
| [0246](0246-base-code-in-a-dylib.md) | 底座的代码搬进 `libbase_host.dylib`，可执行文件只占住低地址、打开它：带着 8 GB 空段的可执行文件 Rosetta 不预先翻译。空程序启动 59 → 32 毫秒、指令 5.73 → 2.83 亿条，多数调用快 1%～9%，看时间慢约 3 纳秒；更新后第一次多 0.4 秒。占地址的段单独编成目标文件，开始用以前照段表核对；跑程序代码的线程自己装备用信号栈（以前靠标准库顺手装的）；测试用不拆开的 `keainie-base-static`，check-base.sh 编一次这一对、跑一次。整卷 1779 / 1844 不变 | 已采用 |
| [0247](0247-stack-overflow-and-event-reset.md) | 线程把栈用完时把 STATUS_STACK_OVERFLOW 交给程序（以前整个进程崩），程序设的保底（TEB+0x1748，量出来的）也照着留；底座会复位、清掉事件（`NtResetEvent`、`NtClearEvent`，第五十批 28 道，真 Windows 四份一字不差）。栈用完那组 9 道全对，整卷 1788 / 1844，带上新题 1816 / 1872、按调用 60 / 69 | 已采用 |
| [0248](0248-flush-and-one-codegen-unit.md) | 映射的文件能写回去（`NtFlushVirtualMemory`，两版不一样照 2025：地址取整到页，长度不动，Information 0；盘上的文件 `msync`）；Codex T-280～T-282 和第五十一批（关掉时删除）共 65 道新题问过真 Windows；底座 release 整个库一起优化（`codegen-units = 1`）：切 16 块时加不相干的函数别的调用就忽快忽慢，一块的几乎每样快 2%～11% | 已采纳 |
| [0249](0249-dispose-on-close.md) | 设成关掉时删除（`NtSetInformationFile` 第 13、64 类）：删除记在文件上，最后一个打开关了才删，照 POSIX 删的那个一关就删；按名字找到的答 C0000056；只读的、不空的文件夹不给删。程序能删文件夹了（`RemoveDirectoryW`），第五十一批 17 / 18，整卷 1834 → 1858 | 已采纳 |
| [0250](0250-volume-capacity.md) | 查卷的容量（`NtQueryVolumeInformationFile` 第 3、7 类，24、32 个字节）：Mac 那边 `fstatfs`，一个簇是盘上的一块，按 512 字节一个扇区；`GetDiskFreeSpaceW`、`GetDiskFreeSpaceExW` 在底座上能用了，T-281 的 17 道全对，整卷 1858 → 1875 | 已采纳 |
| [0251](0251-file-attributes-and-times.md) | 设属性、设时间、建文件时带属性（`NtSetInformationFile` 第 4 类，第五十二批）：只读用 Mac 的写权限、隐藏用 `UF_HIDDEN`、创建和写入用 Mac 的时间，系统和存档这些位、访问和变更时间记在扩展属性 `io.github.lexzeon.keainie.ntbasic`，带文件指纹，指纹对不上就照 Mac 的答 | 已采纳 |
| [0252](0252-dev-process-v4.md) | 开发流程 v4：一轮做一块能力、答案线提前 1～2 轮、不等调研；检查合成一条命令 `tools/base-round/round.sh`（并行、记分牌、逐题比），取答案用 `take-answers.py`；每轮收尾改一处流程、记进攻坚手册的流程改进日志 | 已采纳 |
| [0253](0253-delete-edges-and-set-attributes-access.md) | 删除的边界（第五十三批）：正在删的链接数少一个、有 section 的不能普通删、正在删的不能改名、第 64 类的 4 和 8；照 POSIX 删记回打开上（真 Windows 推翻了 ADR 0249 后来第 3 条）；借来的 `SetFileAttributesW` 先要写属性的权限、被拒再照原来（`base/wine-patches/0003`） | 已采纳 |
| [0254](0254-hard-links-and-delete-per-name.md) | 硬链接（第 11 类，第五十五批）；删除挂在名字上（经 x 设的删除 y 看不到）；删和改名不再信 F_GETPATH（几个名字时答的是最近查过的那个，以前可能删错名字） | 已采纳 |
| [0255](0255-remember-records-by-change-time.md) | 记住读过的属性记录：Mac 上状态改动时间没变（改扩展属性一定改它）就不再问；只记 APFS 上、100 毫秒以前改的；底座依赖的 Mac 行为做成每轮重跑的检查（mac-facts.c） | 已采纳 |
| [0256](0256-link-flags-and-names.md) | 硬链接第二批（第五十六批 25 道）：第 72 类 FileLinkInformationEx 的 Flags（POSIX 换开着的、忽略只读、文档没列的位 C00000BB）；两个名字各设删除互不取消；第 9 类的边界 | 已采纳 |
| [0257](0257-game-probe-and-user-folders.md) | 新靶子小游戏题（`game.c`：计时、存档、用户文件夹、手柄、窗口和输入、D3D11 改大小、固定帧率、声音），真 Windows 两版一样；底座设 `KEAINIE_USERNAME`、先建好游戏放存档的用户文件夹，存档那段全对 | 已采纳 |
| [0258](0258-dispatch-and-translate.md) | 投给自己的按键、鼠标消息送到窗口过程：`NtUserMessageCall` 的取派发参数（0x3001）照 `win_proc_params` 摆好；`TranslateMessage` 照美式布局把按下的键换成 WM_CHAR 投进队列。小游戏 36 → 39 / 47 | 已采纳 |
| [0259](0259-window-rect-and-set-window-pos.md) | 窗口改大小、挪位置：`NtUserCallTwoParam` 的 AdjustWindowRect（和客户区换算正好反过来）；`NtUserSetWindowPos` 照真 Windows 的改大小、大小没变、只挪三种发消息，Mac 窗口跟着走。小游戏 39 → 43 / 47 | 已采纳 |
| [0260](0260-typed-errors-translated-where-printed.md) | 到处都在用的核心函数出错带类型（`paths::PathError`），命令行打印的地方用 `texts::error_text` 照用户的语言说，不再一个个加 `_with`；目录布局的 8 句先这样搬 | 已采纳 |
| [0261](0261-raw-input-registration.md) | 原始输入的登记、读表、设备表照真 Windows 的三十几题：按用途排、一个不对全不登记、87 和 1004 的边界；设备表一个鼠标一个键盘。小游戏 43 → 45 / 47 | 已采纳 |
| [0262](0262-registry-seed-from-runtime-scripts.md) | 注册表的种子：运行时 dll 的注册脚本（COM 类、时区）每个环境跑一次存成文件，用到哪把键才展开；子键按大写名字排好、二分查找。hello 不变慢，小游戏 45 → 46 / 47 | 已采纳 |
| [0263](0263-runtime-unix-libraries-and-batched-stand-in.md) | 运行时的 unix 库也装（底座顶替的 ntdll、win32u、winemac 除外），装以前读符号表、替身缺函数就不装并一次说全；替身 ntdll.so 成批过桥：一份名单两边 include!，按编号调底座的系统调用。声音驱动报出 Mac 的扬声器，运行时装得上的 unix 库 0 → 14 个 | 已采纳 |
| [0264](0264-processor-features.md) | 共享数据页里的处理器特性：和 CPU 有关的照 cpuid、XCR0 填，和 CPU 无关的照真 Windows 实测（DAZ 答 0），fail-fast 等会处理 int 0x29 再开。FAudio 不再调空指针，小游戏 46 → 47 / 47 | 已采纳 |
| [0265](0265-fail-fast.md) | fail-fast：`int 0x29` 照真 Windows 马上以 C0000409 结束进程，`NtRaiseException` 第二次机会以记录里的代码结束，共享数据页第 23 格开了 | 已采纳 |
| [0266](0266-stand-in-strings.md) | 替身第二批：Mac 和 Windows 的字互换、不分大小写比的 4 个小函数做在替身里（不过桥，Mac 的分解字合成 NFC），查域名、加密连接、打印、手柄的 unix 库装得上了；替身先在底座旁边找 | 已采纳 |
| [0267](0267-precise-sleep.md) | `Sleep` 用 kqueue 不合并的定时器（NOTE_CRITICAL）：1 毫秒的睡空闲时平均 1.46 → 1.03 毫秒，12 核占满时 1.6 → 1.1，CPU 一样；时间约束调度等底座认得程序要 1 毫秒精度再开 | 已采纳 |
| [0268](0268-precise-timed-waits.md) | 带超时的等待也用不合并的定时器：`base_nt::wait` 定 `Sleeper` 接口，底座给每条线程一个 kqueue（定时器 NOTE_CRITICAL、叫醒 EVFILT_USER）；`WaitForSingleObject(…, 1)` 空闲 1.25 → 1.03 毫秒、占满 1.35 → 1.12，CPU 一样；后来：启动时把能打开的文件数抬高（访达开的进程只有 256），睡和等共用一个 kqueue | 已采纳 |
| [0269](0269-timer-resolution.md) | 系统时钟的精度：照真 Windows 答 NtQueryTimerResolution、NtSetTimerResolution（17 道对 16）；程序要了 1 毫秒时，等得短的线程开 Mach 的时间约束调度（最多 4 条），12 核占满时 `Sleep(1)` 1.06～1.11 → 1.019 毫秒、最慢 1% 1.56～1.93 → 1.03，CPU 一样；`timeBeginPeriod` 还进不了 ntdll | 已采纳 |
| [0270](0270-unix-file-name-bridge.md) | 替身第三批：换路径的 `ntdll_get_unix_file_name` 过桥（底座在 unix.rs 单独接，用打开文件的同一套找法，名字 malloc 交回），挂载管理、打印池的 unix 库不缺了，winspool.so 装得上 | 已采纳 |
| [0271](0271-input-pipeline.md) | 键盘、鼠标输入走一条路：SendInput 进输入队列，此刻的和线程看到的两份键的状态、光标、合并移动和滚轮、消息里的时间和位置照真 Windows（33 道新题全对）；Mac 窗口的事件下一轮接上 | 已采纳 |
| [0272](0272-mac-events-into-the-input-pipeline.md) | Mac 窗口里的键盘、鼠标进来：主线程转 AppKit 的事件循环，键码按美式键盘的位置换成虚拟键和扫描码，一条输入线程交给 ADR 0271 那条路；TranslateMessage 认 Shift、Caps Lock、Ctrl；造事件的自动题「Mac 输入」42 / 42 | 已采纳 |
| [0273](0273-foreground-focus-timers.md) | 前台、焦点、计时器照真 Windows：SetForegroundWindow、SetFocus 的消息次序、Z 序，换前台时别的线程在自己取消息时激活、失去激活；SetTimer 到点取的时候才生成 WM_TIMER；Mac 那边不硬抢前台 | 已采纳 |
| [0274](0274-skip-unchanged-display-resync.md) | 程序每次被激活时 Mac 驱动都强制重查显示设备（程序自己的线程上 24～46 毫秒）：改成先比显示器指纹，没变就不重查（约 2 毫秒）；Wine 补丁 0013 先放 patches/wine-pending，激活那条路屏幕解锁时实测 | 已采用 |
| [0275](0275-gdi-windows-mac-half-destroy-hide.md) | 普通窗口也有 Mac 那一半：顶层窗口显示时建、隐藏时收、销毁时关，键盘鼠标不用借 D3D；DestroyWindow、ShowWindow(SW_HIDE) 照真 Windows（先隐藏、销毁拥有的、激活下一个、WM_DESTROY 先父后子）；答题时不开 Mac 窗口 | 已采纳 |
| [0276](0276-window-style-close-button-first-click.md) | Mac 窗口照 Windows 样式建（标题栏、关闭和最小化按钮、能不能拖大小，没标题栏的无边框）；关闭按钮投 WM_SYSCOMMAND(SC_CLOSE) 交给程序，DefWindowProc 变成 WM_CLOSE 再销毁；取鼠标消息时先 WM_NCHITTEST、WM_MOUSEACTIVATE、WM_SETCURSOR，点后台窗口照程序的回答激活、吃掉；SendMessageW；鼠标落点照 Z 序进子窗口 | 已采纳 |
| [0277](0277-paint-into-the-mac-window.md) | 要画的地方照真 Windows（包住的矩形、看不见的不记、WM_PAINT 不排队、fErase 记到擦成）；DC 是 GDI 表里一项加程序内存里的 DC 属性，GetDC、BeginPaint、FillRect、GetDeviceCaps 这些；每个顶层窗口一块画面，做成 CGImage 设成 Mac 窗口画面图层的 contents，只拷变过的；没声明 DPI 感知的看到 96 | 已采纳 |
| [0278](0278-shader-cache-per-environment.md) | 图形用 DXMT 时着色器缓存放进环境自己的文件夹 `shader-cache/`（系统清缓存时不会被清、环境之间不共用）；头一次用时把这个环境里有的程序在旧位置攒下的缓存用 SQLite 只读读出来并进新库，核对过才换位置，旧的不动；用户自己的位置、关了缓存的照用户的 | 已采纳 |
| [0279](0279-quit-asks-the-program.md) | Cmd-Q、Dock 的「退出」、注销照 Windows 结束会话的规矩：照 Z 序问顶层窗口 WM_QUERYENDSESSION（看不见的也问），有一个不答应就都发 WM_ENDSESSION(FALSE)；都答应了发 WM_ENDSESSION(TRUE)，只关这个程序的再发 WM_CLOSE、30 秒没退结束进程（退出码 0，照重启管理器强制关的实测）；没响应的不等；拒绝以后 5 秒内再按一次 Cmd-Q 就强制；DefWindowProc 对 WM_QUERYENDSESSION 答 TRUE | 已采纳 |
| [0280](0280-borderless-fullscreen.md) | 无边框全屏：GetWindowLong、SetWindowLong（先 WM_STYLECHANGING 再 WM_STYLECHANGED，置顶那一位不让改）、MonitorFromWindow、GetMonitorInfo、GetWindowPlacement、SetWindowPlacement、HWND_TOPMOST 照真 Windows；系统调用能答 64 位；Mac 窗口在 SWP_FRAMECHANGED 时换 styleMask，置顶的在前台时浮起来，盖满屏时藏起菜单栏和 Dock（presentationOptions，不用自动藏） | 已采纳 |
| [0281](0281-memory-dc-bitblt.md) | 内存 DC、位图、BitBlt：CreateCompatibleDC、CreateCompatibleBitmap、CreateBitmap、CreateDIBSection、SelectObject（一张位图只进一个 DC）、GetPixel、SetPixel、BitBlt 照真 Windows；设备相关的位图底座存、DIB section 的像素在程序内存里；光栅操作照文档的三元表一次做全 256 种；单色存黑白里近的、单色彩色互拷照 DC 的文字和背景颜色；程序内存的安全拷贝一次 32 字节，1080p BitBlt 17.7 → 1.4 毫秒 | 已采纳 |
| [0282](0282-stretch-blt.md) | 缩放拷贝、程序内存的像素直接画、读回像素：StretchBlt、StretchDIBits、SetDIBitsToDevice、SetDIBits、GetDIBits、Get/SetBitmapBits、CreateDIBitmap 照真 Windows；挑中间那一点、只少一点的去掉最后一点，BLACKONWHITE、WHITEONBLACK 合上一个挑的点后面到这一个；DIB 的纵坐标从图的下边数；`base_nt::stretch`、`base_nt::dib`；540p 放到 1080p 一帧 1.5 毫秒 | 已采纳 |
| [0283](0283-lines.md) | 画线：CreatePen、MoveToEx、LineTo、Polyline、PolylineTo、Rectangle 照真 Windows；正好一半取坐标小的那边、终点不画，虚线 18/6 这几种、接着画节拍接着走、MoveToEx 从头来，Rectangle 虚线边框从右上角逆时针，粗线两头圆的；`base_nt::line`；画线先记横条再画，1080p DIB 上 64 条斜线 27.1 → 2.3 毫秒 | 已采纳 |
| [0284](0284-text.md) | 文字：建字体、选字体、GetTextMetrics、量宽、GetTextFace、ExtTextOut 照真 Windows；字高给正的 VDMX 里没有时整格就是要的高、上面照 usWinAscent 的比例，lfWidth 横着拉，单数宽居中往左多半个；度量自己读 Mac 自带字体的表算，Windows 的字体名对到 Mac 的字体，CoreText 画字；`base_nt::font`；画字的点和画线的横条分开放，一屏 7200 个字 14.2 → 8.3 毫秒 | 已采纳 |
| [0285](0285-system-parameters.md) | 系统参数：SystemParametersInfo、ForDpi 照真 Windows（消息字体 Segoe UI -12，cbSize 不对答失败不设错误码，ForDpi 照 DPI 乘除）；exe 头里子系统版本 6 以上的新程序 SM_CXFRAME 4、加宽边框 4、带标题栏的窗口框都是 8，老程序照旧；能拖大小没有 WS_BORDER 的框是 7；`base_nt::params` | 已采纳 |
| [0286](0286-message-box.md) | 出错框：MessageBoxW 在底座上能弹、有字、按钮能点、答对的值；系统自带的 14 个类照真 Windows 登记，子窗口先建的在上面，列窗口（BuildHwndList）、找窗口（不分大小写、找不到不设错误码）、GetWindow、GetAncestor、桌面窗口、属性、WM_SETTEXT 和 WM_GETTEXT；窗口 458 / 540 | 已采纳 |
| [0287](0287-cursor-and-icon.md) | 光标和图标：系统光标、LoadCursor、SetCursor、ShowCursor 的计数、GetCursorInfo、ClipCursor（右下不含、换到别的进程放开）、DrawIconEx、WM_SETCURSOR 照真 Windows，像素最高字节照真 Windows；Mac 上跟着换 NSCursor、藏起来，关住时只收移动量、切走马上放开；窗口 508 / 614、Mac 输入 74 / 74。补记 [B186](../research/cursor.md) 系统光标热点、共享与 ANI 逐步计时 | 已采纳 |
| [0288](0288-named-objects-across-processes.md) | 有名字的对象跨进程：两个 BaseNamedObjects 里的事件、互斥体、信号量、没有文件的 file mapping 几个进程共用（ADR 0244 的表加一段，`NtOpenEvent`、`NtOpenMutant`、`NtOpenSemaphore`），拥有互斥体的进程没了答 WAIT_ABANDONED，最后一个句柄关了名字没了，名字长度 0 是没名字；叫醒别的进程用公开的 `os_sync_wake_by_address_all`；`Named/` 30 / 30 | 已采纳 |
| [0289](0289-regions-and-clipping.md) | 区域和裁剪：区域对象（分带、合起来、多边形、`ExtCreateRegion`、坐标 28 位）、DC 的裁剪（`IntersectClipRect` 一律答 3、`ExcludeClipRect` 去光答 1 别的答 3）、`SaveDC`、`RestoreDC`、要画的地方改成区域、`ExtCreatePen`、鼠标捕获；椭圆不是真椭圆，先用调过的椭圆 43 种对 31；窗口新题 187 / 202 | 已采纳 |
| [0290](0290-disabled-windows-and-message-box-drawn.md) | 禁用窗口（`EnableWindow` 答以前是不是禁用的、每次 `WM_CANCELMODE`、点禁用的子窗口给父窗口、禁用的顶层窗口什么也不发）、DefWindowProc 的控件颜色、父窗口显示时子窗口跟着画、Mac 窗口建好时交之前画的；出错框在 Mac 上有字、点确定能关；窗口新题 20 / 20，Mac 输入 81 / 81 | 已采纳 |
| [0291](0291-first-real-game-displays-and-masked-dibs.md) | 第一个真游戏（SDL3 软件渲染的小游戏合集）在底座上跑通截图模式：`EnumDisplayMonitors`（给了 DC 回调拿另一个 DC、内存 DC 答 0）、`GetDpiForMonitor` 的错误码、`EnumDisplaySettings`（`dmSize` 188、字段照答案）、DPI 上下文只能设一次、双击时间、`BI_BITFIELDS` 的 DIB section 按掩码存（16 位 5-6-5）；跑分只当一台显示器；追踪留成编译开关 `trace`（运行时开关慢 8%，退回）；窗口新题 38 / 38 | 已采纳 |
| [0292](0292-waitable-timers.md) | 可等待计时器：`NtCreateTimer`、`NtOpenTimer`、`NtSetTimer`、`NtCancelTimer`、`NtQueryTimer`（只写 9 个字节，没在走的剩下的时间是负的开机时长），状态用到时才算，等的线程把下一次到点当醒来的时刻、自己醒；甲的 SDL3 精确等待不再每帧失败；两处慢路径标不内联，等已触发的事件 1.022 → 1.002；整卷新题 63 / 66（完成例程、kernelbase 的标志没做） | 已采纳 |
| [0293](0293-keyboard-layout-and-thread-alerts.md) | 键盘布局（美式）：`GetKeyboardLayout`、`MapVirtualKeyEx` 五种换法、`ToUnicodeEx`、`GetKeyNameTextW`、`VkKeyScanExW`，表照真 Windows 两版 125 道，TranslateMessage 改用同一张表；按线程号等提醒（`NtWaitForAlertByThreadId`、`NtAlertThreadByThreadId`），只叫醒被提醒的那一条；甲的键盘调用不再答还没做 | 已采纳 |
| [0294](0294-file-information-by-handle.md) | 按句柄查文件的其余几类（内部号、扩展属性大小、权限、打开方式、对齐、全部、网络打开、属性标签、文件号、stat、分不分大小写）和卷的第 1、5 类（序列号、卷名、NTFS），规矩照真 Windows 三版 `q_stat.h`；文件号是 Mac 的 inode，卷序列号由设备号算；真游戏乙（DOOM Retro）因此找得到数据文件、跑到标题画面 | 已采纳 |
| [0295](0295-swapchain-rotation-and-side-screen.md) | DXMT 补丁 0003：`SetRotation`、`GetRotation` 照真 Windows 答（位块传送式 INVALID_CALL，翻转式记住 1～4），真游戏乙因此走 D3D11 画出标题画面；新题 `rotation.c` 195 道接进整轮检查；`KEAINIE_BASE_SHOW_ON` 把测试窗口摆到副屏上；计时器题从设以前开始计时 | 已采纳 |
| [0296](0296-display-devices-and-config.md) | 显示设备、显示配置、D3DKMT 开显卡照真 Windows 答：新窗口题 `w_display.h` 57 道（推五版，真 Windows 自己会崩的、跟机器走的去掉），`base_nt::display` 加宿主 `calls/display_config.rs`，显卡名字和号问 Metal（号照 DXMT 的算法）；窗口 935 / 1056，乙的 DXMT 开得了显卡 | 已采纳 |
| [0297](0297-frame-cost-in-the-scoreboard.md) | 记分牌加「性能」：真游戏一帧花多少（`tools/base-perf/`，xctrace 录 Metal System Trace，三遍取中位，多 20% 以上算变慢）；底座编译开关 `count` 给每种系统调用记账；乙每帧 CPU 约 3.5 ms、GPU 0.06 ms，底座这一层占 2～3%，每帧 CPU 跟着落在能效核上的多少走 | 已采纳 |
| [0298](0298-instructions-per-frame.md) | 性能的主分数换成每帧指令数（公开的 `proc_pid_rusage`，`tools/base-perf/rusage.py`）：同一份底座三遍差 0.3%（每帧 CPU 跟着能效核差 ±16%），多 3% 以上算变慢；故意让 PeekMessage 空转，每帧指令 +51%，CPU 毫秒只 +8% 漏了 | 已采纳 |
| [0299](0299-module-share.md) | 按模块分账：带 `count` 的底座设了 `KEAINIE_BASE_PROFILE` 就每毫秒用公开的 `thread_get_state` 取正在跑的线程的指令地址，对回 Windows 映像或 Mac 的库（`module-share.py`）；乙：游戏本身 35%、sdl2.dll 14%、内核调用 14%、IOKit 7%、DXMT 3%、底座 1.5% | 已采纳 |
| [0300](0300-thread-and-symbol-share.md) | 分账再按线程（`THREAD_EXTENDED_INFO` 给名字）、按 Mac 库里的函数（`dladdr` 的符号）分，`module-share.py --by=`；乙：游戏主线程 57%、DXMT 交帧线程 18%、没名字的线程 19%，其中 `iokit_user_client_trap` 7% | 已采纳 |
| [0301](0301-who-calls-iokit.md) | 顺着帧指针找调用者（`vm_read_overwrite` 读栈，不停线程）：IOKit 那块是 Metal 自己的派发队列交命令缓冲区；乙每帧 1 个命令缓冲区、4 个编码器、7 次交给显卡；量性能的窗口改成整个落在副屏里 | 已采纳 |
| [0302](0302-confirmation-facts-outside-language-files.md) | 打开方式的确认框开头固定三行：程序、环境、文件，值从计划里取，语言文件只管标签、伪造不出一行；下载提醒带固定的 ⚠︎（B118） | 已采纳 |
| [0303](0303-render-passes-and-shown-refresh-rate.md) | 乙每帧 3 个渲染通道是游戏的 2 个加 DXMT 交帧 1 个；少两次交给显卡省不到 1%，不改（没成）；放副屏时刷新率改问副屏；120 帧还没查清 | 已采纳 |
| [0304](0304-target-list-any-windows-software.md) | 终点扩成任意 Windows 软件都能跑；第一性 1 跟着改；「还剩多少」按目标清单（游戏加日常软件，0～5 档，两条路各一列）数 | 已采纳 |
| [0305](0305-first-target-measurements.md) | 目标清单第一次量：7-Zip、Notepad++、Everything；默认运行时还剩 94.6%、底座 99.2%；底座解压慢 20 倍在列目录，下一轮插队修 | 已采纳 |
| [0306](0306-listing-and-lookup-by-name.md) | 按名字查一个文件不再把整个文件夹比一遍：列目录先比名字、宿主筛过的不再复筛、没通配符的快路、不分大小写的盘新建文件不读文件夹；7-Zip 解压 10.7 → 4.25 秒 | 已采纳 |
| [0307](0307-use-default-and-appkit-frames.md) | 7zFM 在底座上崩：CW_USEDEFAULT 照真 Windows 换（13 道新题），交给 AppKit 的窗口框收进范围；7zFM 不崩了 | 已采纳 |
| [0308](0308-sumatrapdf-and-python-measured.md) | 目标清单第二次量：SumatraPDF、Python；默认运行时还剩 90.8%，底座 96.9% | 已采纳 |
| [0309](0309-processors-in-peb-and-random-bytes.md) | Python 在底座上拿不到随机数：PEB 填处理器个数，第 23 类照 Wine 的约定给随机数（6 道新题）；底座上 Python 跑通 | 已采纳 |
| [0310](0310-menus-and-accelerator-tables.md) | 菜单和快捷键表：和光标同一张句柄表，挂菜单的窗口客户区让出一行，毁窗口连菜单毁（25 道新题，底座一字不差）；菜单栏还不画 | 已采纳 |
| [0311](0311-batch-by-class-stay-light.md) | 按类成批做，不把没做的调用转给 Wine（底座要轻）；新工具 missing.py 几个软件一起跑、按类汇总没做的，先做挡住软件的 | 已采纳 |
| [0312](0312-plan-v5-explore-first.md) | 总纲 v5：朝着目标按里程碑交成品（从 M1 命令行工具起步）；定死的只有目标、第一性、底线，怎么走由当时的 agent 定；流程照第一性删减；比快记分牌；循环 v4 | 已采纳 |
| [0313](0313-own-shell-documented-win32-only.md) | 外壳自己写（base/shell）：只用文档里的 Win32，同一个 exe 真 Windows 上也能跑；不借 Wine 的 explorer（靠 Wine 私有的桌面标志）；M7 验收过 | 已采纳 |
| [0314](0314-own-d3d12-to-metal.md) | D3D12 自己写（base/d3d12）：Windows 那一半录命令串、Mac 那一半直接用 Metal，交的时候整串过桥一次；功能如实报；探针在真 Windows 上的答案当标准；第 ① 关（建设备、清屏、上传、回读）做完 | 已采纳 |
| [0315](0315-own-d3d12-in-the-launcher.md) | 自己写的 D3D12 随 App 发，图形后端 `keainie-d3d12`，自己选才用；两份 dxgi 并存；能力只报到程序肯开的最低线；编好的着色器全机一份 | 已采纳 |
| [0316](0316-own-h264-decoder.md) | 视频解码器自己写：先写 H.264（`base/media`，`msmpeg2vdec.dll`），Mac 那边用系统的 VideoToolbox，和自己写的 D3D12 一起随 App 发，不用另装 GStreamer | 已采纳 |
| [0317](0317-other-processes-run-the-whole-call.md) | 底座碰别的进程的内存、句柄、窗口：整个调用打成一包交到那边，用同一个处理函数跑，不加常驻的服务进程；一次来回 20 到 100 微秒 | 已采纳 |
| [0318](0318-one-registry-as-a-ledger.md) | 底座的注册表几个进程共用、留到下一次：每笔写全再改本地，按同一次序回放。压短保留已写或已删的值名、同名重建的键和暂缺路径上的删除，易失键不覆盖新版常驻设置，已改名的常驻键和新版默认项合并，旧程序新建后删掉或改走的键不带走新版默认项，旧写入不跟新链接走，自建链接不混入新默认值，用到哪把键读到哪把，不加常驻的服务进程 | 已采纳 |
| [0319](0319-32-bit-programs.md) | 底座跑 32 位程序：代码段用公开接口装，参数由借来的 wow64.dll 换成 64 位的，底座只认 64 位调用；两边的登记项是同一棵树的两种看法 | 已采纳 |
| [0320](0320-one-home-per-environment.md) | App 直接叫底座，不装成 Wine：环境的 prefix 就是底座的家，盘符照里面的 dosdevices 给，经符号链接也走不出去；停、等、列一个环境的程序是底座自己的开关 | 已采纳 |
| [0321](0321-restart-when-nothing-is-running.md) | 底座上什么算重启：环境里一个程序都没有了、再开头一个。这时照单子换说好重启再换的文件（做到一半断电、被杀接得上），[接手时核对两端](../research/reboot-edits.md)，先跑 RunOnce 再开用户的程序，Run 不跑；程序自己要重启时先问每个程序，重来的是环境，不碰 Mac | 已采纳 |
| [0322](0322-publish-the-base-runtime.md) | 底座运行时公开发布：一包齐全（依赖库自己从源码编），附件另放、用到才下，对应源码放同一页；能选、不默认 | 用户点头 |
| [0323](0323-tls-slots-live-at-gs.md) | 线程本地存储的格子直接放在 gs 里，对着的 pthread 键先占住：用 Mono 的 Unity 游戏、Go 的程序直接从那里读写 | 已采纳 |
| [0324](0324-quit-closes-windows-first.md) | Cmd-Q、程序坞的「退出」先关任务栏上的窗口，留在后台、卡住或没有任务栏窗口的再照重启管理器问 | 已采纳 |
| [0325](0325-tray-in-menu-bar.md) | 托盘图标由程序自己那个进程放到 Mac 的菜单栏，点击照 Windows 的消息送回去 | 已采纳 |
| [0326](0326-vulkan-through-kosmickrisp.md) | 底座的 Vulkan 直接接 Mesa 的 KosmicKrisp；OpenGL 的选择后来见 0329 | 已采纳 |
| [0327](0327-file-drop.md) | 从访达拖入文件，窗口线程先问 OLE，没登记再投文件消息，松手才给新盘符 | 已采纳 |
| [0328](0328-resident.md) | 后台热键和气泡归登记的进程，窗口事件在同一桌面排队 | 已采纳 |
| [0329](0329-mesa-gl.md) | 底座按上下文选苹果 OpenGL 或随运行时带的 Mac 版 Mesa | 已采纳 |
| [0330](0330-console-window.md) | 底座的控制台窗口和控制台服务同进程，借已有的 Win32 窗口表和 AppKit 输入法 | 已采纳 |
| [0331](0331-base-hidpi.md) | 底座用主屏倍数，感知 DPI 的程序按像素画，未声明的仍用 96 | 试做 |
| [0332](0332-mac-places.md) | 共享过的 Mac 文件夹，盘名就是它在访达里的名字 | 接受 |
| [0333](0333-wake-one.md) | 底座按能放行的条数叫醒，没用上的点名转给下一条，等完成端口的从最后来的叫起；消息只叫醒收信的那条线程 | 定了 |
| [0334](0334-base-print.md) | 底座沿用 gdi32 的 EMF 假脱机，按页出 PDF，实体队列和 RAW 交 CUPS | 试做 |
| [0335](0335-timer-apcs.md) | 可等待计时器的完成例程由设它的线程等 | 试做 |
| [0336](0336-ending-threads.md) | 结束别的线程：它自己醒来收尾；退出进程先把别的线程都结束，再告诉各个模块 | 定了 |
| [0337](0337-base-ime.md) | 底座把 Mac 输入法的组字交给焦点窗口，活动文本库接下的字不再交给 IMM 插入 | 试做 |
| [0338](0338-mac-keyboard-layouts.md) | 底座按 Mac 的键盘布局翻键，扫描码保留位置，死键跟着消息队列，六种布局有实测后备 | 试做 |
| [0339](0339-per-monitor-dpi.md) | 底座按窗口落在哪块屏选 DPI，拖动和换屏走同一条通知路径，唤醒时重查布局 | 试做 |
| [0340](0340-daily-names.md) | 访达粘贴和拖放共用文件名检查，首选语言的地区只从地区段取 | 试做 |
| [0341](0341-clock-and-power.md) | 建 Mac 窗口后订阅改钟和电源变化，等待者重看时间，窗口线程收通知 | 试做 |
| [0342](0342-caption-buttons.md) | 底座分开处理系统标题栏的鼠标输入和程序直接问命中，松开捕获后才发按钮命令 | 试做 |
| [0344](0344-base-trash.md) | 底座回收交给 Mac，失败必须另问是否永久删除，静默就取消，禁止清空 | 试做 |
| [0345](0345-daily-placement.md) | 底座只在还原普通位置时收回整扇出界的窗口，核对桌面权限、命名请求队列和缓存 | 试做 |
| [0346](0346-audio-routing.md) | 底座跟随默认输入输出，端点失效时通知程序重开，换设备不改系统音量 | 试做 |
| [0347](0347-system-proxy.md) | 底座按需读取 Mac 代理，Windows 写过的设置优先，PAC 沿用现有解释器并限时 | 试做 |
| [0348](0348-dwrite-catalog.md) | 底座按环境记住系统字体的名字和度量，DirectWrite 要用字体面时才开文件 | 试做 |
| [0349](0349-base-open.md) | 底座优先用环境内的文件关联，未登记的常用文档交 Mac，定位交访达 | 试做 |
| [0350](0350-file-panels.md) | 底座的普通文件选择交 Mac，用户选定后按拖入规则给盘符 | 试做 |
| [0351](0351-webview2.md) | 底座按名字换 WebView2Loader.dll，网页和 AppKit 委托按需装入，先用隔离的内存存储 | 试做 |
| [0352](0352-farchild.md) | 跨进程子窗口共用桌面的窗口树，真窗口用 IOSurface 把画面交给顶层窗口的进程 | 试做 |
| [0353](0353-first-hour.md) | 头一小时：拖来的稿子改过就留（核正文到 1 MiB），交文件前核对盘符，窗口跟着拖边改大小，装完能找到用户程序并滤掉卸载命令 | 试做 |
| [0354](0354-hands.md) | 底座区分最小化和保留活动窗口，跟随整窗拖动开关，按真机次序给滚动条发消息 | 试做 |
| [0355](0355-hangs.md) | 底座限制内部窗口通知的等待，忙窗口由自己的线程收尾，红点可选等待或结束程序 | 试做 |
| [0356](0356-saving-helper.md) | 连续停环境时仍等正在存盘的无窗口帮手，按打开文件描述锁认出它 | 试做 |
| [0357](0357-prepared-seed.md) | 本机预备把目录单和登记项一起校验、一次换名，避免中断后两批混用 | 试做 |
| [0358](0358-memory.md) | 注册表种子的写入进程也只读映射刚发布的文件，交接前释放运行时文件副本 | 试做 |
| [0359](0359-xaml-helpers.md) | XAML 的时长、边距、圆角和坐标静态类由运行时登记，建宿主和控件另验 | 试做 |
| [0360](0360-font-name-index.md) | 横排和竖排的家族名、合并家族名、全名分别在第一次查询时建索引 | 试做 |
| [0366](0366-webview2-decisions.md) | WebView2 主导航等宿主答复，下载与 PDF 分块交回 Windows 线程落盘 | 试做 |
| [0367](0367-file-streams.md) | 文件默认流和 Mac 上带冒号的文件名分开，未实现的流操作不动旁边的文件 | 已采用 |
| [0368](0368-local-tasks.md) | 任务计划用底座环境内的当前用户注册表，写入互斥，登记触发和按需运行只在环境里执行 | 试做 |
| [0369](0369-registry-create-security.md) | 注册表建键和随附的安全描述符一起写、一起恢复，旧读法仍认得完整的两条 | 已采用 |
| [0370](0370-reboot-root.md) | 续装按路径、卷自己的号、目录号和建立时间认盘，Mac 重启后也认得，删除和改名前再核对。[追加时盘根记录被改](../research/reboot-rows.md)则拒绝新登记，给旧单标明改指的盘。[别名登记](../research/reboot-aliases.md)也认同一盘根 | 已采用 |
| [0371](0371-cover-parent.md) | 覆盖改名时固定两头父目录，登记新名字沿用目标目录句柄 | 已采用 |
| [0372](0372-first-hour-four.md) | 从访达粘贴前顺查文件，拖入按盘内名称检查，松手保留滚动目标，TIFF 可按 PNG 取 | 试做 |
| [0373](0373-coldstart.md) | 底座启动时并行查全年时区，短时复用，按加载命令装替身，空程序少装两份库 | 试做 |
| [0374](0374-lang.md) | 底座 30 份语言文件齐全，阿拉伯语和希伯来语按前缘排版，日期、数字、货币按地区核对 CLDR 49 | 试做 |
| [0375](0375-rename-parent.md) | 只给新名字也要留住父目录，按句柄改名和建硬链接在开着的目录里核对两头 | 已采用 |
| [0376](0376-reboot-root.md) | 续装前同时核对路径和盘根目录身份，只有旧路径的登记单和进度本分别留底 | 已采用 |
| [0377](0377-section-length.md) | 按文件号协调映射和改尾，迟到的小映射不能截短已扩大的文件 | 已采用 |
| [0390](0390-restart-file-users.md) | 安装器按登记文件查打开名和映像，用进程号和起时核对占用者，放锁后再填名单 | 试做 |
| [0391](0391-ledger-start.md) | 共用注册表接不上就停止启动，初读和压短都要读完已公布的整段账，按需展开用已核过的树，接入前比对已核尾账，树位置要对上记录起点，独占修账先记原件再找断处 | 试做 |
| [0392](0392-ledger-shared-tree.md) | 共用注册表压短，核对前账和新树后才补长度，换次开机也不收未核过的树 | 试做 |
| [0393](0393-ledger-append.md) | 注册表追加先核对整笔，账尾后留零，短值重试后不再接上长值里的旧记录，独占核账后不再接回已舍弃的记录 | 试做 |
| [0394](0394-ledger-follow.md) | 注册表追账时分块核对改动树，读不到整笔就停，防止跳过改名后仍在旧路径写 | 试做 |
| [0395](0395-appux.md) | 出错按类型给下一步，安装警告等到结束再判断，短诊断只复制固定字段 | 试做 |
| [0396](0396-map-write.md) | 普通写、追加和映射扩容按文件号排队，写入后不能再按旧长度截尾 | 已采用 |
| [0397](0397-record-room.md) | 文件映射和共享方式须登记完整，满表时先查已退出的进程，失败撤回本次新增位 | 已采用 |
| [0398](0398-open-room.md) | 打开名续表满时先交接退出者的待删名，仍放不下就拒绝打开，替换链接先登记 | 已采用 |
| [0399](0399-child-arrival.md) | 停环境和等待退出时连同正在启动的子进程一起查，报到前由单独的共享表读锁接续 | 试做 |
| [0400](0400-direct-handoff.md) | 自动事件、信号量、互斥体触发的那一下当场归排着的头一条，不再叫醒了自己抢 | 已采用 |
| [0401](0401-real-links.md) | 程序建的符号链接、目录联接就是 Mac 的符号链接，原样的重解析数据记在它自己身上，一步对换 | 已采用 |
| [0402](0402-streams-on-the-file.md) | 文件的附加流（`f.txt:notes`）存在文件自己的扩展属性里，整条一步替换，跟着文件走，FAT32、exFAT 答不支持 | 已采用 |
| [0403](0403-webview2-sites.md) | WebView2 的接口按 128 版补齐，网页要的每一样都先问程序，靠一个只听本机、带口令的代理；加载器静态链在程序里的也接 | 已采用 |
| [0404](0404-shared-textures-live-in-the-host.md) | 几个设备、几个进程共用的贴图：账和内存都归底座管，内存是 IOSurface；DXMT 用 D3DKMTEscape 和底座说话，不碰 Metal 的私有接口 | 已采用 |
| [0405](0405-last-error-in-gs.md) | 上一次的错误号 gs 和 TEB 两处都放，第三格记着上次写成一样时是几，凭它认谁后写的；`gs:0x18` 不换 | 已采用 |
| [0406](0406-system32-is-a-layer.md) | `C:\Windows\System32` 是真的、能写的文件夹，运行时带的文件叠在下面看得见、改不了；168 个运行库许程序用自己的盖上去 | 已采用 |
| [0407](0407-own-d3d12-in-the-base.md) | 底座的 DirectX 12 用自己写的 `base/d3d12`（64 位），工厂和 D3D11 仍用 DXMT 的；合成画布里头另开一张 DXMT 的 | 已采用 |
| [0408](0408-file-position-in-the-host.md) | 文件的当前位置记在底座这边，读写带着位置叫 Mac；交给别的进程时才放回 Mac 的文件上 | 已采用 |
| [0409](0409-the-disk-as-a-device.md) | 把盘、卷、挂载点当设备打开都在底座里答：大小、样子、读写了多少是真的，名字序号自己写，裸盘内容不给读 | 已采用 |
