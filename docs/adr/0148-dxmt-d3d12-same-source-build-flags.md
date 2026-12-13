# 0148：DXMT 的 D3D12 测试版不另钉提交：同一份 v0.81 源码打开编译开关；DLSS 那部分的许可证和影响查清了

- 状态：已采用（查清楚了；测试版要等能推送时用 dxmt.yml 编）
- 日期：2026-12-12
- 关联：ADR 0116（B97、B98 的顺序）、0042（D3D12 现在走 vkd3d）、0145（等 Rosetta 时只做不用 x86_64 验证的）

## 背景
B97 原计划「钉一个 DXMT 主分支的提交，编一个单独安装的测试版」，B98 要「先查清许可证、要不要对游戏报成 NVIDIA 显卡、会不会影响没有 DLSS 的游戏」。
这一轮只读 DXMT 的源码和 NVIDIA nvapi 仓库的许可证，没运行任何东西。

## 查到的
1. **v0.81 就是主分支现在的最新提交**：`refs/tags/v0.81` 指向 `ca4f7fb`（2026-12-08），`git fetch origin main` 拿到的也是它。
   我们 `scripts/build-dxmt.sh` 钉的正是这个提交，`src/d3d12`、`src/nvapi`、`src/nvngx` 早就在我们编的源码里，只是没编。
2. **三部分都由编译开关管着，默认关**：`meson.options` 里的 `enable_d3d12`、`enable_nvapi`、`enable_nvngx`。
   开关只决定编不编这三个目录（`src/meson.build`），不改别的代码，dxgi、d3d11 编出来一样。打开后多出 `d3d12.dll`、
   `nvapi64.dll`（装在 Windows 自带 dll 的位置）、`nvngx.dll`（装在 Wine 内建 dll 的位置）。上游自己的 CI（`.github/workflows/ci.yml`）
   里，gcc 编的 64 位版打开 nvapi、nvngx，clang 编的 64 位版三样都打开；32 位版都不开。
3. **许可证**：DXMT 整个仓库是 LGPL-2.1-or-later（`LICENSE`，文件里没有另写许可证）。nvapi64.dll 编译时用 NVIDIA 公开的 nvapi 头文件
   （子模块 `external/nvapi`，`NVIDIA/nvapi` 的 `d08488f`），`nvapi.h`、`NvApiDriverSettings.h`、`nvHLSLExtns.h` 的文件头都是 MIT，
   `License.txt` 说 `nvapi64.lib` 也是 MIT。nvngx 不用 NVIDIA 的头文件，也不装载 NVIDIA 的 dll，直接调 MetalFX 的时间放大。
   我们的源码包本来就带着这个子模块（MIT，文件头里有版权声明），不用加东西；不分发 NVIDIA 的任何二进制文件。
4. **对游戏报成 NVIDIA 显卡**：只在 `DXMT_ENABLE_NVEXT=1` 时。dxgi 装进来时（`DllMain`）在注册表 `HKLM` 下
   `SOFTWARE\NVIDIA Corporation\Global`、`SYSTEM\ControlSet001\Services\nvlddmkm`、`...\Global\NGXCore` 写上 NVIDIA 驱动的几个值，
   显卡的厂商号从苹果的 `0x106B` 报成 NVIDIA 的 `0x10DE`；nvapi64.dll、nvngx.dll 先问 dxgi 开没开，没开就什么都不做。
5. **开关不开也有一点影响，而且现在就有**：不开时 dxgi 照样建这三个键，只是把值删掉。用户已有的环境里查过（只读 `system.reg`）：
   用 DXMT 的 steam、fpab、kw 等环境都有这几个空键、没有值；不用 DXMT 的 gstoff 没有。这是 v0.81 本来的行为，和 D3D12 测试版无关。
   有没有程序因为这几个空键以为装了 NVIDIA 驱动，还没见到例子，记下来，遇到再查。

## 决定
1. B97 不另钉提交：还用 `ca4f7fb`，编测试版时给 meson 加 `-Denable_d3d12=true`（B98 再加 `-Denable_nvapi=true -Denable_nvngx=true`），
   打成单独的组件，名字里带 `d3d12-preview`，默认的 DXMT 不变。以后主分支往前走了，再决定要不要跟。
2. 具体改法（等能推送时做，现在只写下来）：`scripts/build-dxmt.sh` 读一个 `DXMT_FEATURES` 环境变量，原样传给两次 `meson setup`，
   包名加后缀；`.github/workflows/dxmt.yml` 的手动触发加一个选项；Keainie 这边能单独装、单独卸这个组件，只给指定的环境用。
3. 不改 DXMT 建空键的行为：没有证据说它坏事，改了要多一个补丁。

## 后果
- B97 的第一步从「挑一个主分支提交、看补丁打不打得上」变成「同一份源码多编一份」，补丁 0001 不用动。
- 开关不改 dxgi、d3d11 的代码，装了测试版的环境里 D3D11 程序的行为不变；不同的只是多了 d3d12.dll，D3D12 程序会用它而不是 Wine 的 vkd3d。
- 要等能推送（Rosetta 恢复、check.sh 能跑全）才能触发 dxmt.yml；实测还要 Wine。

## 核实
`git ls-remote --tags https://github.com/3Shain/dxmt.git`、`git fetch --depth 80 origin main`（只读源码），`gh api repos/NVIDIA/nvapi/contents/...`；
`grep` 了 `~/.keainie/envs/*/prefix/system.reg`（只读，只数键和值）。
