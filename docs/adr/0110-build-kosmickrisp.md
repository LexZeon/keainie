# 0110：从 Mesa 官方源码构建 KosmicKrisp，原生编 mesa_clc、再交叉编 x86_64 驱动（B92 第一步）

- 状态：已采用（自主决定）；结果见下面「实测」
- 日期：2026-12-11
- 关联：ADR 0100（MoltenVK 已被弃用，接班的是 KosmicKrisp）、0071（发布作业单独一个）、docs/LEGAL.md

## 背景
我们的 Wine 是 x86_64、在 Rosetta 下跑，Vulkan 驱动也得是 x86_64。KosmicKrisp 官方只写了苹果芯片原生的构建
（https://docs.mesa3d.org/drivers/kosmickrisp.html：Xcode、meson 1.9.1 起、LLVM 20.1.8 起、libclc、spirv-llvm-translator、
spirv-tools），没有 x86_64 的发布版可以钉。

## 决定
1. 源码：Mesa 26.3.1，从 archive.mesa3d.org 下载，钉发布说明里官方给的 SHA256（26.3.2 的发布说明里校验和还是 TBD，不用它）。
   Mesa 是 MIT 许可，产物里带 `docs/license.rst`（Actions 的构建产物也算分发）。
2. 读源码（meson.build）确认的做法：KosmicKrisp 里有 OpenCL C 写的部分（libpoly 等），要用 mesa_clc 编成 SPIR-V。
   `-Dmesa-clc=system` 时 mesa_clc、vtn_bindgen2 从 PATH 找、只在构建机上跑，目标库就不需要 LLVM、SPIRV-Tools。所以分两步：
   - native：苹果芯片原生构建，`-Dinstall-mesa-clc=true -Dinstall-precomp-compiler=true` 顺带装上这些构建工具；
   - x86_64：同一个 clang 加 `-arch x86_64` 交叉编译，`-Dmesa-clc=system -Dprecomp-compiler=system -Dllvm=disabled
     -Dspirv-tools=disabled`，pkg-config 只看一个空目录，免得找到 Homebrew 的 arm64 库。
3. Homebrew 的 llvm、libclc、spirv-llvm-translator、spirv-tools 只给构建机上的 mesa_clc 用，不进产物；Python 工具
   （meson 1.12.1、mako 1.4.3、packaging 26.4、pyyaml 6.0.4）钉版本、装在工作目录的虚拟环境里。
4. 脚本 `scripts/build-kosmickrisp.sh native|x86_64 <工作目录>`；CI `.github/workflows/kosmickrisp.yml` 只手动触发、
   用 macos-26（Xcode 26.6，有 Metal 4）、只上传构建产物，不发布、不进运行时。脚本最后检查产物不依赖 Homebrew 的库。
5. 下一步看结果：x86_64 编得出来，就在本机（M2 Max、macOS 27）用 Wine 里的 vulkaninfo、bgfx D3D12、vkd3d 探针和 MoltenVK 比；
   编不出来，记下卡在哪里再想办法（同一处失败 3 次写进 docs/stuck）。

## 实测
- 第一次 CI（run 48916230749）：原生构建成功，只因为原生那份驱动链了 Homebrew 的 libSPIRV-Tools（mesa_clc 要它）被脚本的检查拦下。
  原生那份只当构建工具用、不分发，改成只提醒；x86_64 那份照样不许依赖 Homebrew（提交 0033d90）。
- 第二次 CI（run 48917418292）：两步都成功，约 6 分钟。x86_64 驱动 15 MB，只依赖系统库和框架，最低 macOS 26.0，
  ICD 声明 Vulkan 1.4.363。
- 本机和 MoltenVK 比的结果和决定见 ADR 0111、docs/research/kosmickrisp.md：能用，但慢，功能级别没提高，先不换。
