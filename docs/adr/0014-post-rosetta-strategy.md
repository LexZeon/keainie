# 0014 Rosetta 之后的路线：近期留在 x86_64，同时为原生 ARM64 做准备

- 日期：2026-12-11
- 状态：已采纳（自主决定；路线 B 里需要用户本人决定的部分写进了 NEEDS_YOU）

> 2026-12-12 更正：这个 entitlement 不用向苹果申请，付费开发者账号里自助勾选就行，签出来的可以分发（第三方报告，见
> [post-rosetta.md](../research/post-rosetta.md)）。要不要买账号、什么时候开工，仍由用户决定。

## 背景
见 docs/research/post-rosetta.md。苹果说 macOS 27 是最后一个支持 Rosetta 的版本（只给不再维护的老游戏保留一部分），
macOS 28 预计 2027 年秋天发布。Keainie 的 Wine 现在全靠 Rosetta。
上游 Wine 11.23 已经能原生跑在 ARM64 macOS 上，但需要苹果签发的 `com.apple.developer.cross-architecture-support`，
没有它，「在未修改的 macOS 上一启动就崩溃」（Wine 源码里的原话）。

## 决定
1. **到 macOS 28 之前**，主线继续用 x86_64 的 Keainie Wine（DXMT + msync，已实测），B2 照常发布。
2. **为原生 ARM64 做准备**，不等到最后一刻：
   - 跟踪上游 Wine 的 ARM64 macOS 支持和 FEX；CrossOver 27 的 LGPL 源码一发布就评估（BACKLOG B18）。
   - 代码里不把 x86_64 写死：运行时的架构、DXMT 的 `aarch64-*` 目录都要能选（BACKLOG B18）。
3. **entitlement 是用户本人的决定**：要不要以项目名义加入 Apple Developer Program（付费），并向苹果申请可分发的授权。
   这涉及购买、登录、同意苹果的协议，必须由用户本人做，已写进 NEEDS_YOU.md（不急，2027 年中之前要决定）。
   在那之前不需要任何账号。
4. 2027 年 6 月 macOS 28 测试版出来后，第一时间实测 x86_64 Keainie Wine 还能不能跑，看「老游戏」例外是怎么界定的（BACKLOG B19）。
5. Linux 虚拟机这条路（C）暂时只作备选，不投入。

## 后果
- 近期的工作（DXMT、msync、Mono/Gecko、真实游戏测试）在 ARM64 上大多还用得上：DXMT 本来就支持 ARM64，补丁 0001/0002 改的是平台无关的代码。
- 如果苹果最后不给 entitlement，免费账号的版本 Wine 也一直用不了，就要重新评估路线 C。
