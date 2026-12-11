# 待办

每轮取「收益÷工作量」最高、而且没被别的项卡住的一项。收益和工作量都按 1～5 估。
做完的移到最下面「已完成」，附提交号。同一项失败 3 次，写进 `docs/stuck/` 再换下一项。

| 编号 | 项 | 收益 | 工作量 | 比值 | 状态 |
|---|---|---|---|---|---|
| B22 | 发布自建 DXMT：GitHub Actions 上跑 scripts/build-dxmt.sh（LLVM 缓存；Wine 构建目录复用 wine.yml 的产物），发布 keainie-dxmt-v0.81-k1 到本仓库并钉进 components 设为默认；用 CI 的产物再跑一遍 bgfx 和探针 | 5 | 2 | 2.5 | 待做（本机构建和实测已完成） |
| B23 | 下次重新发布 Keainie Wine 时一起修：① 最低系统版本没生效（build-wine.sh 写 13.0，只在 configure 时设了 MACOSX_DEPLOYMENT_TARGET；发布版实际 15.0、本机构建 27.2），统一定为 15.0 并让编译、链接都带上；② 发布包 SOURCE.txt 里的提交号是乱码（wine.yml 的 `$GITHUB_SHA）` 被 bash 3.2 当成变量名，已改成 `${GITHUB_SHA}`） | 2 | 2 | 1.0 | 待做 |
| B21 | 32 位 x87 浮点在 Rosetta 下慢 8 倍（bgfx N=40：x87 79.8 对 SSE 623.5 fps）：查有没有缓解办法（Rosetta 的设置；以后 FEX 的 x87 降精度模式，和 B18 一起看），在文档里告诉用户 | 4 | 3 | 1.3 | 待做 |
| B19 | macOS 28 测试版（预计 2027 年 6 月）出来后，实测 x86_64 Keainie Wine 还能不能跑，弄清「老游戏」例外怎么界定 | 5 | 1 | — | 等 2027 年 6 月 |
| B18 | 为原生 ARM64 做准备：运行时记录架构，DXMT 按架构选 `aarch64-*` 目录；跟踪上游 Wine ARM64 macOS 和 FEX，CrossOver 27 源码一发布就评估 | 4 | 3 | 1.3 | 待做（真机运行要等 entitlement，见 NEEDS_YOU） |
| B16 | 出图：轻负载时窗口模式被限在约 120 fps（主屏 280 Hz）。查全屏、游戏模式、CAMetalLayer 设置（重负载减半的原因已查明，见 B22） | 3 | 3 | 1.0 | 待做 |
| B9 | GStreamer 音视频组件 | 3 | 3 | 1.0 | 待做 |
| B20 | 查清 Keainie Wine 在会话收尾时 RpcSs 起不来的根本原因（初始化后马上运行要多等 40 秒；现在靠 env create 等 wineserver 退出绕开）。游戏启动器连着启动游戏时可能也会撞上 | 2 | 2 | 1.0 | 待做 |
| B10 | `keainie env delete`，清理测试环境（现有测试环境：smoke、smoke2、dx、dxw、b13new、kw） | 1 | 1 | 1.0 | 待做 |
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
- B22（一部分）本机构建 DXMT（scripts/build-dxmt.sh，280 秒）并实测：窗口重负载 50 → 94 fps，32 位 23.5 → 39.3，其他不变；KEAINIE_DXMT 开发开关（ADR 0019）：本轮提交
