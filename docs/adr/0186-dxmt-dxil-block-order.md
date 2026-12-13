# 0186：DXMT 翻 DXIL 着色器改按逆后序翻块：bgfx 的 54-s2h 也跑起来了

- 状态：已采用（只进 D3D12 测试版，2026-12-13）
- 日期：2026-12-13
- 关联：ADR 0170（D3D12 测试版）、ADR 0182（bgfx 的 56 个示例）

## 背景
ADR 0182 拿 bgfx 的 56 个示例当真的 D3D12 程序跑。DXMT 测试版只有 54-s2h 出错：
- 建图形管线时，像素着色器从 DXIL 翻成 Metal 失败；
- 报 `dxil: reference to untranslated Value`，4 秒后退出码 1。

ADR 0182 定的下一步，是编 DXMT 自带的 `airconv` 命令行工具，把 `fs_s2h_*.bin` 一个个喂给它。这次照做了，这条路走不通：
- 本机已经编着 Mac 版的 `airconv`（`build64/src/airconv/darwin/airconv`）。它读到带 DXIL 的容器，也会走 DXIL 那条路。
- 但 D3D12 的资源绑定来自建管线时给的根签名，命令行工具不给。
- 所以 20 个着色器里，凡是用到常量缓冲区的，都停在 `dxil: no constant buffer descriptor for resource`，到不了出错的那一步。
- bgfx 的着色器文件前面多一个自己的头，要先找到 `DXBC` 再按容器头里的长度切出来。

所以改读出错的那段代码：`src/airconv/nt/dxil_converter_base.cpp` 的 `Converter::Run`。它分两步：
1. 先给每个块建好空的 PHI；
2. 再按块在函数里的**排列顺序**，一块块翻里面的指令。块的最后一条指令顺手把值填进后继块的 PHI。

`Converter::Get` 找不到一个非常量值的译文时，就报这条错。排列顺序不保证「支配者在前」：一个块可以排在支配它的块前面。
这时翻到它，它用到的值（或者它要填进后继 PHI 的值）定义在后面的块里，还没翻。

## 决定
1. 加补丁 `patches/dxmt/d3d12/0002-airconv-translate-dxil-blocks-in-dominance-order.patch`：
   - 翻块改按逆后序（LLVM 的 `ReversePostOrderTraversal`），每个能走到的块都排在支配它的块后面；
   - 走不到的块照原来的顺序排在最后；
   - PHI 照旧先建好，循环的回边和以前一样；
   - 主函数和 patch-constant 函数都这样。
2. 只有 D3D12 用 DXIL，所以这个补丁和别的 d3d12 补丁一起，只在 `DXMT_FEATURES=d3d12` 的测试版里打。默认的 DXMT（k2）不变。
3. 照 DXMT 的规矩不提交上游，发现写进 `docs/upstream/dxmt-dxil-block-order.md`，要不要报由用户本人决定。
4. 顺手修 `tools/bgfx-bench/examples.sh`：
   - 原来用 `ls -t … | head -1` 找最新的启动记录。k7probe 的记录攒到 297 个时，`ls` 的输出超过管道缓冲，`head` 先关管道，`ls` 收到 SIGPIPE；
   - 脚本开着 `pipefail` 和 `set -e`，跑到第 18 个就以退出码 141 退出了；
   - 改用 zsh 的 `(N.om[1])` 按修改时间取最新的，不走管道。

## 验证
- 在 ADR 0182 的测试版上单跑 54-s2h（k7probe，`--d3d12`，最多 15 秒），只换 `x86_64-unix/winemetal.so` 这一个文件：
  - 原来：4 秒退出，退出码 1，日志里是 `Failed to compile ps shader: dxil: reference to untranslated Value`；
  - 改后：撑满 15 秒，日志里没有着色器错误。
- 四个补丁（0001、0002，d3d12/0001、d3d12/0002）在钉死的提交 `ca4f7fb` 上按顺序都打得上，打出来的文件和测的那份一样。
- 56 个示例全跑一遍（`tools/bgfx-bench/examples.sh run k7probe … --d3d12`，屏幕锁着），和 ADR 0182 比：

  | | ADR 0182 的测试版 | 加了这个补丁 | vkd3d（ADR 0182） |
  |---|---|---|---|
  | 撑满 15 秒 | 54 | **55** | 55 |
  | 自己画完一帧正常退出（50-headless） | 1 | 1 | 1 |
  | 出错退出 | 1（54-s2h） | **0** | 0 |
  | 碰到「没写完就退出」的 37 处 | 0 | 0 | — |

  除了 ADR 0182 就有的 `CheckFeatureSupport` 不认得的功能，日志里没有别的 `err:`。

## 后果
- DXMT 测试版在这 56 个程序上和 vkd3d 那条路一样，都能跑：55 个撑满，50-headless 照旧自己退出。
- 画面对不对还没看（屏幕锁着），B97 的下一步照旧是屏幕没锁时两条路对比画面。
- DXIL 翻译只修了这一处。别的 DXIL 写法还认不认，要看更多程序。

## 还没做
- 正式的 D3D12 测试版产物（CI 的 `dxmt.yml -f features=d3d12`）要等这次提交以后重编才带这个补丁。
- 没找出 54-s2h 具体是哪个像素着色器：命令行工具给不了根签名，真程序里 DXMT 也不报着色器名字。修法不依赖它。
