# 0190：DLSS 转 MetalFX 进了 D3D12 测试版，开关默认关；关着和没装一样，开着不拖慢不用 DLSS 的程序

- 状态：已采用（只进测试版，不进默认；DLSS 本身还没有程序能测）
- 日期：2026-12-13
- 关联：ADR 0148（许可证、开关、注册表都查清了）、0170（D3D12 测试版）、0182、0186（测试版跑通 bgfx 的示例）

## 背景
B98：DXMT 自己的 `src/nvapi`、`src/nvngx` 把游戏的 DLSS 调用转成 MetalFX 的时间放大。ADR 0148 已经查清：
- 许可证：DXMT 是 LGPL，编 nvapi64.dll 用的 NVIDIA nvapi 头文件是 MIT；
- 开关：只在 `DXMT_ENABLE_NVEXT=1` 时把显卡报成 NVIDIA（0x10DE），两个 dll 先问 dxgi 开没开。

还差两件：真的编出来，量清楚开关关着、开着对程序有什么影响。这一轮在 B97 的测试版上做。

## 做了什么
1. **编**：B97 测试版的构建目录加 `-Denable_nvapi=true -Denable_nvngx=true`，多出 `nvapi64.dll`（1.9 MB）和 `nvngx.dll`（1.6 MB），只有 64 位。
   - `scripts/build-dxmt.sh` 的 `DXMT_FEATURES="d3d12 nvapi nvngx"`、dxmt.yml 的 `features` 输入早就支持（ADR 0170），这一轮没改。
   - 只编 DXMT 自己的源码，不带 NVIDIA 的任何 dll。
   - CI 照这样编了一份测试版：运行 49141965625。
2. **装**：两个 dll 和 DXMT 别的 dll 一起放在 `x86_64-windows`。`KEAINIE_DXMT=<测试版>` 经 `WINEDLLPATH_PREPEND` 换上后，
   程序 `LoadLibrary("nvapi64.dll")`、`LoadLibrary("nvngx.dll")` 都找得到，不用另往 C 盘放。
3. **探针**：`tools/nvext-probe/nvext.c` 问四件事：
   - dxgi 报的显卡厂商号；
   - 装 `nvapi64.dll`，按接口号 `0x0150E828` 取 `NvAPI_Initialize` 调一次；
   - 装 `nvngx.dll`；
   - 三个 NVIDIA 注册表键里各有几个值。

   k7 运行时、k7probe 环境的结果：

   | | 厂商号 | nvapi64.dll | NvAPI_Initialize | nvngx.dll | 注册表里的值 |
   |---|---|---|---|---|---|
   | 默认的 DXMT | 106B（苹果） | 没有 | — | 没有 | 0 / 0 / 0 |
   | 测试版，开关关 | 106B | 装得上 | −6（没找到 NVIDIA 显卡） | 装不上（`DllMain` 返回 FALSE） | 0 / 0 / 0 |
   | 测试版，开关开 | 10DE（NVIDIA） | 装得上 | 0（成功） | 装得上 | 1 / 1 / 1 |

   开关关着，程序看到的和默认版一样：没有 NVIDIA 显卡，DLSS 那个 dll 装不上，游戏就不走 DLSS。
   −6 是 nvapi 头文件里的 `NVAPI_NVIDIA_DEVICE_NOT_FOUND`。
4. **帧率**：`tools/nvext-probe/measure.sh` 跑 bgfx 离屏帧率测试（5 秒，1600 次绘制）。
   - 开关关、开交替，D3D11、D3D12 各 5 轮；
   - 换个顺序（先开后关）再跑一批，排除先后的影响；
   - 屏幕锁着，所以只量离屏。

   | 接口 | 顺序 | 关：fps | 开：fps | 关：每帧 CPU | 开：每帧 CPU |
   |---|---|---|---|---|---|
   | D3D11 | 先关后开 | 1726.9 | 1720.8（−0.4%） | 1.287 毫秒 | 1.286 毫秒 |
   | D3D11 | 先开后关 | 1635.6 | 1627.8（−0.5%） | 1.431 毫秒 | 1.432 毫秒 |
   | D3D12 | 先关后开 | 984.4 | 1030.7（+4.7%） | 1.174 毫秒 | 1.131 毫秒 |
   | D3D12 | 先开后关 | 964.7 | 994.7（+3.1%） | 1.216 毫秒 | 1.180 毫秒 |

   - 四种情况读回的画面数字完全一样（覆盖 0.1854，平均色 119.5,16.1,112.5，8×4 格也一样）。
   - D3D11 开着慢 0.4～0.5%，10 对里 9 对是开着的慢。原因是程序自己多做了事：
     bgfx 的 D3D11 渲染器每帧查一次显存，看到 NVIDIA 就改问 nvapi（`renderer_d3d11.cpp` 的 `getMemoryInfo`），
     开关开着这一问真的进了 DXMT 的 nvapi。
   - D3D12 开着快 3～5%，原因没找到。DXMT 这边开关只改了厂商号、注册表、两个 dll 的应答。bgfx 的 D3D12 渲染器
     看到 NVIDIA 只多留着 nvapi、启动时多交一次命令；每帧要走的 Reflex 只管交换链，离屏时不走。不能说开着就普遍更快。
   - 两批之间机器自己漂了约 5%（D3D11 1727 → 1636），所以只比同一批里交替的两边。
5. **多了两个 dll，开关关着慢不慢**：开关都关，原来的测试版（没有这两个 dll）和多了两个 dll 的测试版交替跑，
   每种接口 12 次（按「原、新、新、原」排 3 遍）：

   | 接口 | 原来的：fps | 多了两个 dll：fps | 原来的：每帧 CPU | 多了两个 dll：每帧 CPU |
   |---|---|---|---|---|
   | D3D11 | 1733.1 | 1728.6（−0.3%） | 1.283 毫秒 | 1.281 毫秒 |
   | D3D12 | 1000.6 | 994.7（−0.6%） | 1.162 毫秒 | 1.169 毫秒 |

   同一组里单次之间本来就差 1.4%～3.1%（D3D12 多了两个 dll 那组有一次 977.4，去掉它是 998.2，只差 0.2%），
   这点差在波动以内。程序在开关关着时只多做一件事：bgfx 启动时装上 nvapi64.dll，`NvAPI_Initialize` 答没找到，就卸掉，之后每帧走的和原来一样。

## 决定
- B98 的两个 dll 跟 D3D12 测试版一起编（`DXMT_FEATURES="d3d12 nvapi nvngx"`），开关默认关，默认的 DXMT 不变。
- 先不做成环境里的一个设置：DLSS 本身还没在真程序上看过。要试的人用测试版，在环境的配置里加 `DXMT_ENABLE_NVEXT=1`。
- 开关开过以后，DXMT 在环境的注册表里写了三个值（ADR 0148 说的三个键）。只要还用 DXMT 启动，关掉开关后的下一次启动它自己会删掉；
  换成别的图形后端就会留着。留着的话，程序会以为装了 NVIDIA 驱动，去找 nvngx，找不到就当没有 DLSS。
  以后做成设置时，关的时候由 Keainie 一起清掉。

## 数字
- 开关关着：多了两个 dll 的测试版和原来的一样快（D3D11 −0.3%、D3D12 −0.6%，都在单次波动以内）。
- 开关开着：D3D11 慢 0.4～0.5%（程序自己每帧多问一次显存），D3D12 快 3～5%（原因没找到）。
- 画面：所有情况读回的一帧完全一样。
- 原始数据：bgfx 离屏 5 秒、40×40 个立方体，k7 运行时，屏幕锁着，2026-12-13。

## 还没做
- DLSS 本身：手上没有用 DLSS 的程序。不下载新的第三方程序（要用户点头），等用户有用 DLSS 的游戏时再测画面、帧率、MetalFX 放大倍数。
- D3D12 开着快 3～5% 的原因。
- 32 位：DXMT 的 nvapi、nvngx 只有 64 位（上游的 CI 也一样），32 位游戏用不上 DLSS。

## 怎么复现
```
DXMT_FEATURES="d3d12 nvapi nvngx" scripts/build-dxmt.sh <工作目录>   # 或手动触发 dxmt.yml，features 填 d3d12 nvapi nvngx
tools/nvext-probe/measure.sh k7probe <测试版目录> 5            # 再加一个参数「开关」换成先开后关
```
