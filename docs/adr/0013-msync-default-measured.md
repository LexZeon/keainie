# 0013 msync 保持默认开启；它是推荐 Keainie Wine 的主要理由之一

- 日期：2026-12-11
- 状态：已采纳（自主决定）

## 背景
环境的同步方式默认是 `auto`：运行时支持 msync 就用 msync。这个默认值之前没有实测数据支撑（BACKLOG B8）。

## 测量
`tools/sync-bench`（自写，MIT），Keainie Wine 开、关 msync 和官方 Wine 交替跑，64 位每种 3 次，32 位每种 2 次。
详细数字见 docs/research/graphics-m2.md 的「msync 收益实测」。

| | msync ÷ wineserver（64 位） | 32 位 |
|---|---|---|
| 两线程事件来回 | 4.5 倍（206k/s 对 46k/s） | 4.0 倍 |
| 4 线程抢互斥体 | 19.5 倍（2.11M/s 对 108k/s） | 13.9 倍 |
| 等一个有信号的事件 | 105 倍（11.5M/s 对 109k/s） | 77 倍 |

官方 Wine（没有 msync）和 Keainie Wine 关掉 msync 时差不多（略慢 6～7%）。

## 决定
- `auto` 继续优先用 msync，不改。
- 有了这组数据，B2 的预编译 Keainie Wine 在本机实际安装验证通过后，把它设为默认运行时
  （同时带来 DXMT 和 msync）。官方构建保留为可选，用来对照和排查问题。

## 后果
- 这是微基准，测的是同步原语本身；对真实游戏帧率的影响要靠 B5（真实 D3D 程序）测。
- msync 和 wineserver 混用时的问题已由补丁 0002 处理（ADR 0011）。
