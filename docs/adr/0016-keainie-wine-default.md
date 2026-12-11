# 0016 预编译 Keainie Wine 发布并设为默认运行时

- 日期：2026-12-11
- 状态：已采纳（自主决定；执行 ADR 0013 里「B2 验证后设为默认」的决定）

## 背景
CI 推送 `wine-cx26.3.0-k1` 标签后构建并发布了 Keainie Wine：`keainie-wine-cx26.3.0-k1.tar.xz`，78,252,952 字节，
sha256 `8ab2d39666b0e71be6ec1b2ed023b117dc154d0b3ca104803485d51a39b2d410`（本机下载后重新计算，和 CI 给的一致）。
包里只有我们从 LGPL 源码编出来的部分：没有第三方依赖库、Mono、Gecko（ADR 0012、0015），同一个发布页附了 CrossOver 源码包。

## 本机验证（M2 Max，macOS 27.2.1）
- `runtime install keainie-wine-cx26.3.0-k1`：复制了 94 个依赖库和 Mono、Gecko；能力检测 msync、DXMT 接口、Mono、Gecko 全部为真；
  重复运行返回 `already-installed`。
- 全新主目录（`KEAINIE_HOME`）从零走新用户流程：`doctor` 只缺运行时 → `runtime install`（下载 251 MB，22.2 秒）→
  `component install dxmt`（1.2 秒）→ `doctor` 全部通过 → `env create g`（不带参数，用上 Keainie Wine，图形 `auto`）→
  D3D11 探针走 DXMT，特性级别 11_0，RESULT ok。
- 探针全部通过：D3D11 64/32 位（离屏 11981 / 11082 fps）、D3D9 64/32 位（3245 / 3141 fps）、崩溃探针 0.4 秒返回、
  .NET、网页控件 64/32 位；`tools/wine-checks/msync-mismatch.sh` 四种组合全部正常。
- CI 构建和本机构建交替各跑 3 次（平均）：

  | | CI 构建 | 本机构建 |
  |---|---|---|
  | 事件来回（次/秒） | 156438 | 163049 |
  | 互斥体 4 线程（次/秒） | 2459313 | 2250743 |
  | 等待已触发事件（次/秒） | 8703830 | 8830894 |
  | D3D11 离屏（fps） | 11919 | 11819 |

  差别在 ±10% 以内，方向不一致，两份构建性能相当。比 B8 记录的数字低，是两边一起低，属于会话之间的漂移（ADR 0010）。
- `env create` 交替各 2 次：CI 构建 14.3 / 15.2 秒，本机构建 15.1 / 14.1 秒；刚装好后的第一个环境约 22 秒。

## 决定
1. 钉进 `pins.rs`（`deps_from: wine-stable-11.0_1`），设为 `DEFAULT`。
2. `env create` 不给 `--runtime` 时优先用默认运行时（以前是拿发现的第一个，取决于目录顺序）。
3. `doctor` 的提示改成直接可执行的命令：缺运行时 → `keainie runtime install`（说明连同依赖共约 251 MB）；
   没有支持 DXMT 的运行时 → `keainie runtime install keainie-wine-cx26.3.0-k1`。

## 后果
- 新用户默认就有 DXMT 和 msync，比官方构建多下载约 75 MB。
- 官方构建仍然会装上（提供依赖库），也可以用 `--runtime wine-stable-11.0_1` 建环境。
- 以后升级 CrossOver 源码或补丁：推新的 `wine-cx*` 标签，验证通过后再改 `DEFAULT`。
