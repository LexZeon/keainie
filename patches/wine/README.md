# Keainie 对 Wine 的补丁

`scripts/build-wine.sh` 在官方 CrossOver 源码上按文件名顺序应用这里的补丁。

- 这些补丁修改的是 LGPL 代码，所以按 **LGPL-2.1-or-later** 发布（不是仓库其他部分用的 MIT）。
- 每个补丁只做一件事，开头写清楚为什么需要它。Wine 不收 LLM 生成的代码，所以这里的补丁不提交上游；上游自己修了的，下次换源码时去掉我们的。

| 补丁 | 作用 |
|---|---|
| 0001-ntdll-add-WINEDLLPATH_PREPEND | 新增环境变量 `WINEDLLPATH_PREPEND`，列出的目录排在 Wine 自带目录前面。用来按环境选用 DXMT 这类以 builtin 方式构建的替代 DLL |
| 0002-ntdll-follow-wineserver-msync-mode | 进程的 `WINEMSYNC` 和正在运行的 wineserver 不一致时，跟随服务端，不再直接退出（原来退出码 1，默认日志里什么都没有） |
| 0003-kernelbase-in-process-gpu-for-chromium | Chromium 程序（按 exe 旁边的特征文件认：libcef.dll、chrome_elf.dll、resources\app.asar，或 resources.pak 加 icudtl.dat，ADR 0089；注册表 `HKCU\Software\Keainie\InProcessGpu` 按程序覆盖，1 加、0 不加），启动浏览器进程（命令行里没有 `--type=`）时在程序名后面加 `--in-process-gpu`（不加在末尾，免得落到 ` -- ` 后面，ADR 0068；`tools/cmdline-probe` 检查）：Mac 驱动不支持别的进程往窗口上画，不加的话 Steam 等程序的窗口是黑的（ADR 0035） |
| 0004-explorer-taskbar-on-host-desktop | 桌面名是 `shell`、没有尺寸时，在 Mac 桌面上显示完整的任务栏（主屏工作区底边），不建虚拟桌面；程序改分辨率后任务栏不再被藏起来（ADR 0037） |
| 0005-advapi32-shell32-user-name-from-keainie | Windows 用户名取环境变量 `KEAINIE_USERNAME`（不合法或没设时还是 CrossOver 写死的 crossover），shell32 的用户目录跟着它（ADR 0039） |
| 0006-vkd3d-emulate-pipeline-statistics-queries | Vulkan 不支持管线统计查询（MoltenVK）时，D3D12 的管线统计查询堆照样建出来，结果全是 0；原来建堆失败，不检查的程序（bgfx）拿空指针调 `BeginQuery` 崩溃（ADR 0042） |
| 0007-ntoskrnl-kernel-apis-from-upstream-wine | 从上游 Wine（12.0 开发版）移植 23 个内核接口的实现或桩：进程、线程查询（PsGetProcessImageFileName、PsGetThreadProcess、PsGetProcessPeb 等）、主令牌引用、MDL 映射、物理内存范围等，作者和上游提交号写在补丁开头；不带上游把物理地址当虚拟地址返回的 MmGetVirtualForPhysical 半桩（ADR 0090） |
| 0008-ntoskrnl-real-kernel-module-list | 驱动查内核模块列表（ZwQuerySystemInformation 的 SystemModuleInformation 和 Ex）时，报驱动宿主进程里真正加载的模块：先 ntoskrnl.exe，再 HAL，再其他驱动（包括 Wine 自己的），真实的基址、大小和 Windows 路径；原来是 ntdll 编的三个假模块（上游 bug 50208）。用户态程序不受影响；`tools/kmodlist-probe` 检查（ADR 0093） |
| 0009-neutral-runtime-labels | 用户看得见的 CrossOver、CodeWeavers 字样换成中性说法（B62）：Mac 上的默认进程名（Keainie Hosted Application）、内置浏览器标题、卸载列表、崩溃对话框的链接，以及六条调试消息；保留文件关联的兼容键名和旧环境的 Windows 用户名，作者署名不动（Codex 的 T-026，ADR 0091、0096） |
| 0010-server-token-kernel-objects | 补丁 0007 里 PsReferencePrimaryToken 的另一半，在 wineserver 里（上游提交 44ae0543）：记住令牌对应的内核对象。没有它时每次返回不同的指针，再按指针打开会失败（Wine 自带的测试发现的，ADR 0114） |
| 0012-ntdll-paths-outside-every-drive | 程序所在的 Mac 文件夹不在任何盘上时：直接 `wine /路径/程序.exe` 不再崩溃（原来退出码 139），程序的路径和当前目录是 `\\?\unix\…`，找得到自己和旁边的文件；带盘符的老路不变（B111 前半，ADR 0174） |
| 0023-gdi32-break-lines-where-windows-does | 折行的地方照真 Windows：两个字之间能不能断，查一张对子表（照 UAX #14 的类），括号后面隔着空格、数字、货币符号、斜杠旁边不再断错；控制符后面的空格有自己的宽；带重音的字母分宽不丢零头，光标停在字的两边；泰文元音、声调打头，或者希伯来、阿拉伯、叙利亚、它拿、泰、老挝文的附标叠得多时不再写坏堆（和 `base/wine-patches/0044` 是同一份） |
| 0024-user32-comctl32-edit-control-like-windows | 两版编辑框：多行折行照真 Windows，五万字一段放进去从 2.3 秒变 52 毫秒，在它开头打一个字从 17 毫秒变 3 毫秒；写字范围、左右边距、边框照真 Windows；放不下的字按真 Windows 的办法撤回，不丢字；撤回、滚动、断词函数同理；父窗口在通知、上色、断词函数里看句柄、改字、改选区、销毁窗口，回来以后不崩、不丢字（改动和 `base/wine-patches/0045` 一样，只有取控件自己的数据那几行照没动过的源码写） |
| 0025-user32-comctl32-combo-and-list-box-sizes | 下拉框、列表框的大小：自己当顶层窗口的下拉框建得出来，列表框的高凑整行时算上标题栏，`GetComboBoxInfo` 答的框去掉边（和 `base/wine-patches/0046` 是同一份） |
| 0026-comdlg32-the-find-dialog-is-unicode | 系统的「查找」对话框里打得进系统代码页以外的字（和 `base/wine-patches/0048` 是同一份） |

`patches/wine-tests/` 是对应的上游测试，只有 `scripts/wine-dev.sh test` 会用，不进运行时。
