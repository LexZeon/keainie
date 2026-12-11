# 待办

每轮取「收益÷工作量」最高、而且没被别的项卡住的一项。收益和工作量都按 1～5 估。
做完的移到最下面「已完成」，附提交号。同一项失败 3 次，写进 `docs/stuck/` 再换下一项。

| 编号 | 项 | 收益 | 工作量 | 比值 | 状态 |
|---|---|---|---|---|---|
| B25 | bgfx 32 位在 k2（32 位 SSE）上平均低约 0.7%（40.88 → 40.59）：逐个 DLL 在 k1、k2 之间换着测，找出是哪个、为什么 | 1 | 2 | 0.5 | 待做 |
| B19 | macOS 28 测试版（预计 2027 年 6 月）出来后，实测 x86_64 Keainie Wine 还能不能跑，弄清「老游戏」例外怎么界定 | 5 | 1 | — | 等 2027 年 6 月 |
| B18 | 为原生 ARM64 做准备：跟踪上游 Wine ARM64 macOS 和 FEX，CrossOver 27 源码一发布就评估（运行时已经记录架构；DXMT 还没有 ARM64 版） | 4 | 3 | — | 等待（上游、CrossOver 27、entitlement，见 NEEDS_YOU） |
| B16 | 出图：轻负载时窗口模式被限在约 120 fps（主屏 280 Hz）。查全屏、游戏模式、CAMetalLayer 设置（重负载减半的原因已查明，见 B22） | 3 | 3 | 1.0 | 待做 |
| B9a | Keainie Wine 带上 winegstreamer：build-wine.sh 和 CI 用 GStreamer devel 包的头文件配置，发布 k3（ADR 0027） | 4 | 2 | 2.0 | 待做（可行性已验证） |
| B9b | `keainie component install gstreamer`：下载官方包（钉死 sha256），pkgutil 解开，合并要用的子包、只留 x86_64，建好插件索引 | 4 | 2 | 2.0 | 待做 |
| B9c | 启动时设 DYLD_FALLBACK_LIBRARY_PATH、GST_PLUGIN_SYSTEM_PATH_1_0、GST_REGISTRY_1_0；doctor 加检查；用 media-probe 复测，查 32 位 WMV 偶发崩溃 | 4 | 1 | 4.0 | 待做（要 B9b） |
| B20 | 查清 Keainie Wine 在会话收尾时 RpcSs 起不来的根本原因（初始化后马上运行要多等 40 秒；现在靠 env create 等 wineserver 退出绕开）。游戏启动器连着启动游戏时可能也会撞上 | 2 | 2 | 1.0 | 待做 |
| B11 | CI 冒烟：在 CI 上用 Keainie Wine 跑 `cmd` 和探针 | 2 | 2 | 1.0 | 待做 |
| B6 | 依赖库从源码构建，不再借用官方构建的 dylib | 3 | 4 | 0.8 | 待做 |
| B12 | M3 启动器 / Steam | — | — | — | 等顾问对 M3/M4/M5 推迟的意见 |

## 已完成

- 自建 Wine + DXMT，D3D11 本机跑通：3921e7a
- B3 D3D9 路线：探针实测，暂时留在 wined3d（ADR 0008）：51a16c4
- B1 CI 上复现 Keainie Wine 构建：wine.yml 运行 48713084411 通过（3921e7a）
- B13 程序崩溃时 `run` 不再卡住（ADR 0009）：ade771c
- B15 帧率稳定在约 120 的原因：macOS 出图上限，不是 DXMT；改用离屏吞吐量做性能对比（ADR 0010）：cd3b2ba
- B14 msync 和正在运行的 wineserver 不一致时不再直接失败（Wine 补丁 0002，ADR 0011）：851eba7
- B8 msync 收益实测：事件来回 4.5 倍、互斥体 19.5 倍、等待 105 倍（ADR 0013）：7001b6e
- B7 Rosetta 之后的路线调研（收益从 3 上调到 5：本机已是 macOS 27，苹果说这是最后一个支持 Rosetta 的版本）（ADR 0014）：8c2db7a
- B4 启用 Mono 和 Gecko：官方构建已带要求的版本，不用另外下载；.NET 和网页控件 64/32 位实测通过（ADR 0015）：b743432
- B2 预编译 Keainie Wine 发布（wine-cx26.3.0-k1，CI run 48722818997），钉进 pins 并设为默认；新用户流程从零实测通过（ADR 0016）：7d50868
- B5 真实引擎测试：bgfx（BSD-2）走 DXMT，64/32 位、窗口和离屏都通过；每秒约 260 万次绘制（ADR 0017）：9f42704
- B16（一部分）DXMT 窗口重负载吞吐量减半的原因查明：帧延迟 0 被当成 0 帧；补丁 patches/dxmt/0001，构建见 B22（ADR 0018）：4d1d7f5
- B22（一部分）本机构建 DXMT（scripts/build-dxmt.sh，280 秒）并实测：窗口重负载 50 → 94 fps，32 位 23.5 → 39.3，其他不变；KEAINIE_DXMT 开发开关（ADR 0019）：13a8b63
- B22 Keainie 版 DXMT 发布并设为默认：CI（dxmt.yml）用自己的 Wine 发布版加最小开发包构建（ADR 0020），dxmt-v0.81-k1；CI 包实测窗口 56 → 98 fps，32 位 25 → 41；已装官方版的继续能用（ADR 0021）：9b8532f
- 最低系统定为 macOS 15（Keainie Wine 和 DXMT 实际都要求 15.0，doctor 原来写 13）（ADR 0022）：9b8532f
- B10 `keainie env delete`：先停掉环境里的程序（wineserver -k），再移到废纸篓（/usr/bin/trash，能放回）；运行时不可用时要 --force；清理了 smoke、smoke2、dx、dxw、b13new（ADR 0024）：cbac4f3
- B21 Keainie Wine 的 32 位部分改用 SSE 浮点（ADR 0023）：32 位 d3dx9 矩阵运算快 200～380 倍，msvcrt 数学函数快 9～25 倍；k2 发布并设为默认，doctor 加 runtime-current，env set 换运行时前等旧 wineserver 退出：40df37d、c7c1ba4
- B23 k2 发布包 SOURCE.txt 的提交号正确，最低系统 15.0 编译链接都生效：c7c1ba4
- B26 实测 Rosetta 的 AVX：不声明也能执行，声明后 AVX 路径比 SSE 慢（x264 编码 1.19 → 1.94 秒）；env set --avx on/off，改之前等旧会话结束（ADR 0025）：6b653f0
- B27 用真实 JIT（.NET 10）测声明 AVX 的代价：标量浮点慢 44%，新环境默认不声明，env create 也能给 --avx（ADR 0026）：0a592ad
