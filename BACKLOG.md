# 待办

每轮取「收益÷工作量」最高、而且没被别的项卡住的一项。收益和工作量都按 1～5 估。
例外（ADR 0045）：用户明确说是「重点」的需求（现在是 B50a～B50c、B50g，都已做完：双击 exe 和类似的文件自动运行）排在比值更高的小项前面；关系到程序崩溃的风险项再排在它前面。
**主攻（ADR 0119，用户 2026-12-12 定）：从零写自己的底座**，每轮先读 docs/base-handbook.md。3 轮底座配 1 轮主线：B104 → 后面的关。
主线轮的顺序（用户 2026-12-12 确认）：B110（32 位画图提速，做完）→ B95（中文候选窗口）→ B96（Chromium 黑窗口）→ B97 → B98 → B87 → B40 → B99 → B19、B18；比值只用来排没列进去的项。
长线（ADR 0117，0142 改过）：原则已改成「把闲着的性能放出来」（B105 做完）；B101（性能地图）→ B100（收益上限）→ 候选（B102 是其中之一），没有单独的轮，在主线轮里做。
做完的移到最下面「已完成」，附提交号。同一项失败 3 次，写进 `docs/stuck/` 再换下一项。

| 编号 | 项 | 收益 | 工作量 | 比值 | 状态 |
|---|---|---|---|---|---|
| B69 | 显卡逆向这条线（给 KosmicKrisp、Asahi 贡献）：按 docs/reverse-engineering-policy.md，只做黑盒（公开的 Metal API 测行为，Apple 的显卡相关程序一律不反汇编，ADR 0049），每开始一项先写 ADR；排在主线之后（用户同意，ADR 0048） | 3 | 5 | 0.6 | 等主线 |
| B75 | **用户重点**：用 Counter-Strike 2（CS:GO 的后继，appid 730，免费，用户同意用它测试）在用户的 Windows 版 Steam 里实测：装的过程中每隔几秒记 appmanifest 的 StateFlags（核对顾问说的 1026，ADR 0070），装好后 `keainie steam sync` 建启动器、点启动器能否进到主菜单；不进 VAC 服务器、不改账号设置、不买东西，遇到许可协议停下问用户。顾问建议：启动选项加 `-insecure`（不加载 VAC，只能进本地服务器；要用户同意，测完删不删也问用户），测「练习 / 和机器人对战」；每 5 秒带时间记 StateFlags，首次安装不一定有 1026，以后 Steam 推更新时再记；VAC 没有单独的文件、认不出，照常建启动器，在 steam sync 的提示里加一句「在线对战有风险，自己决定」（只提示，不绕过） | 5 | 2 | 2.5 | 下一项 |
| B74 | Dependabot 只对 github-actions 开版本更新（每月一组 PR，不自动合并，CI 过了审完再合）：等用户本人同意（NEEDS_YOU 4）（ADR 0072） | 2 | 1 | 2.0 | 等用户同意 |
| B50f | （可选，用户打开开关才做）用 Mac 版 Steam 官方的「添加非 Steam 游戏」把这些启动图标加进 Mac 版 Steam 的库，显示「开始游戏」按钮，点了由 Keainie 运行。直接写 userdata/*/config/shortcuts.vdf 只能在 Mac 版 Steam 退出时写、先备份，并且先在「等用户」里请用户同意；不写文件就教用户手动添加。依赖 B50e | 3 | 2 | 1.5 | 等用户同意（NEEDS_YOU 3）；不同意就只写手动添加的说明 |
| B60 | 安装包装完以后（按产品名建环境、按导入表选图形后端已在 B50a 做了），在 ~/Applications/Keainie/ 下生成 Mac 应用入口（图标从 exe 里取）；.iso 用 hdiutil 挂载找 setup，压缩包里的 exe「解压并运行」。在 `keainie open` 上做。2026-12-11 核对：.iso 挂载（disc.rs）、压缩包解压运行（archive.rs）、`open --create-launcher`（post_install.rs）都已有；双击安装包走 Keainie.app 时也自动建启动器（ADR 0103）。图标从 exe 里取已在 launcher create 里 | 4 | 3 | 1.3 | 已做（ADR 0103），从访达走一遍等重装 Keainie.app |
| B80b | 用户重点（B80 的后半）：像虚拟机那样整块 Windows 桌面全屏（Wine 的虚拟桌面 explorer /desktop，配 B70 的 Windows 外壳更像「有界面的 Windows」）。2026-12-11：Codex 的 T-016 交了 `env set --desktop on\|off`，但 Mac 驱动没有实现 `CreateDesktop`（ADR 0037 实测），开了只会让程序看到 1280×720 的屏幕，不会有装着整块桌面的窗口，没合并。T-109（读源码推的）：Cocoa 窗口只在本进程有效，要设计跨进程画进同一窗口，最小可交互版估计改 1300～2800 行，测试和 GPU 另算 | 4 | 8 | 0.5 | 暂缓（ADR 0097）；等短链第一阶段的结果再决定怎么做（ADR 0117） |
| B86 | **用户重点**：手柄和键盘都能用，系统层面做（不按游戏逐个调）。已做（ADR 0086）：PlayStation 手柄默认经 SDL 映射成 XInput 手柄（实测 XInput 槽 0 有了），`env set --gamepad raw` 改回原样；运行时没 SDL 时写原样；手柄模式和键盘的 Option→Alt、Command→Ctrl 已放进启动设置窗口（ADR 0086 补充，外观待人工看）。还要做：按键逐个验证（等用户按）；对比 Steam Input 开关、看 joy.cpl；SDL 模式下厂商号仍是 054c，自己解析 DualSense 报文的游戏会不会读错要找游戏实测；Steam「Grab a controller」提示怎么不打扰用户；弹「输入监控」授权框要用户点（NEEDS_YOU） | 5 | 2 | 2.5 | 待做（进行中） |
| B89 | 本机或 CI 编 Wine 自带的测试（构建时关掉了），先编 ntoskrnl 的驱动测试（tests/driver.c）验证补丁 0007 和以后的 wdfldr；要么给 wine-dev.sh 加「只编某个模块的测试」，要么在 CI 里单独开测试构建 | 3 | 3 | 1.0 | 已做（ADR 0114）：`scripts/wine-dev.sh test`；抓到补丁 0007 的令牌缺口，补成补丁 0010，随 k7 发布 |
| B93 | 同一个套接字上连接失败后再 `connect`：Wine 自带的 ntoskrnl 测试在 Mac 上得到 10056（已经连接），Windows 上应该能一直重试到连上（ADR 0114，k5、k6 都一样）。先写一个只用 Winsock 的小探针，确认普通程序会不会碰到（启动器、联机游戏常常这样重试），会的话再查 wineserver 的 sock.c 和上游 | 3 | 2 | 1.5 | 待做 |
| B95 | 中文输入：候选窗口的位置。实测能打中文、按键不漏（docs/research/ime.md），但只调 `ImmSetCandidateWindow`、光标没显示、什么都不说的程序，候选窗口在屏幕左上角；不声明 DPI 的程序在 Retina 下偏移只算一半。写补丁 0011 按一类修：偏移按 DPI 放大、候选窗口和隐藏光标也算数、都没说时放在焦点窗口里、位置变了通知 macOS、窗口移动后重算 | 4 | 2 | 2.0 | 补丁 0011 写好、编译过（ADR 0134），还没在 Wine 里跑过，全对才提交、进 k8。2026-12-13 macOS 那一边测了：候选窗口的横向位置定在一次组字的第一次问，所以第一个键之前就得答对 |
| B106 | 输入法剩下的实测：官方 Electron（和 B96 一起）、游戏聊天框、其他输入法；麦克风（授权弹窗要用户本人点，看归到哪个程序名下） | 3 | 2 | — | 待做 |
| B107 | 32 位程序从 keainie run 启动后，Windows 里以为自己在前台，macOS 的前台却不是它（输入法实测时发现，64 位没有）。先复现，再查是不是 `start.exe /exec` 那一步丢了激活。另：32 位 exe 直接用 `wine` 启动时（在盘上也一样，k7 也一样）程序说收到了参数，多半是经 `start.exe /exec` 转一道时多带了东西（ADR 0174 顺带看到），一起查 | 4 | 2 | 2.0 | 命令行那一半已做：只能走 WoW64 的 Wine 设 `WINEARCH=wow64`，32 位不再经 start.exe 转一道，命令行和 64 位一样，启动 273 → 95 毫秒（[ADR 0178](docs/adr/0178-32-bit-programs-without-start-exe.md)）；前台那一半等屏幕解锁，和 B95 实测一起看 |
| B96 | 直接用 Keainie 打开的 Chromium 程序（CEF、Electron，很多游戏启动器都是）不会自动加 `--in-process-gpu`，窗口会是黑的：补丁 0003 只管「由别的程序启动」的。2026-12-12 用探针证实（ADR 0115）。照 ADR 0089 的同一套特征在 `run`、`open`、启动器里补上（注册表登记成 0 的不加）。2026-12-12 写好、测试都过（ADR 0138）。2026-12-13 在真的 Wine（k7）上用探针确认：5 种情况（libcef、app.asar 带文件、` -- `、没特征、登记成 0）都对，只加一次；真游戏、真 Electron 程序的窗口等用户在时看。2026-12-19（v5-10）：官方 VS Code 1.151.1 白窗口，文件都在带提交号的子文件夹里、旁边认不出；加了「exe 自己导出 `GetHandleVerifier`」这一条，VS Code 画对了（ADR 0138「后来」）。还差：补丁 0003 同样认导出（随 k8）、VS Code 打开文件夹编辑存盘、带 libcef 的游戏 | 4 | 2 | 2.0 | VS Code 窗口对了；补丁 0003 等 k8 |
| B97 | DXMT 主分支的 D3D12（`src/d3d12`）：不用另钉提交，我们钉的 v0.81 就是主分支最新的 `ca4f7fb`，meson 加 `-Denable_d3d12=true` 再编一份（ADR 0148）；用现有的 dxmt.yml 编一个单独安装的测试版组件，不动默认；用 bgfx 的 D3D12 和 DXMT 的 D3D11、Wine 的 vkd3d 比画面、帧率、功能级别，再决定要不要继续（现在 vkd3d 那条路 1600 次绘制约 390 fps）；画面正确才测用户已有的真实游戏，稳定后先做成可选项。上游 v0.81 说它「大致能用但很早期」，没说想不想要反馈，先不去上游发言。LGPL-2.1 或更新版，保留署名 | 5 | 3 | 1.7 | 第一步做了（ADR 0170）：`DXMT_FEATURES=d3d12` 编测试版，补丁 d3d12/0001 去掉 GetCachedBlob 的 abort 后 bgfx D3D12 离屏 1600 次绘制约 958 fps（vkd3d 约 391），画面和 D3D11 一样，能按 12_x 建设备；下一步在真的 D3D12 程序上看碰到哪些没实现的，再定要不要做成可选组件；2026-12-13 拿 bgfx 的 56 个示例当真的 D3D12 程序跑（ADR 0182，`tools/bgfx-bench/examples.sh`，示例用 DXIL 着色器）：DXMT 测试版跑通 54 个、vkd3d 55 个，37 处没写完的一处都没碰到，只有 54-s2h 一个像素着色器 DXIL 翻不过去；2026-12-13 找到原因、修好（ADR 0186，补丁 d3d12/0002）：DXMT 按块在函数里的排列顺序翻 DXIL，被支配的块排在前面时用到的值还没翻，改成按逆后序翻后 54-s2h 也撑满 15 秒，56 个示例 55 个撑满、50-headless 自己退出，和 vkd3d 一样；airconv 命令行工具不给根签名，查不到这一步。下一步屏幕没锁时看画面 |
| B98 | DLSS 转 MetalFX（DXMT 的 `src/nvngx`、`src/nvapi`）：和 B97 一起编，默认关（`DXMT_ENABLE_NVEXT=1` 才开）。只编 DXMT 自己的 nvapi64.dll、nvngx.dll，不分发 NVIDIA 的任何文件；附开关前后的帧率。许可证、报成 NVIDIA 显卡、对没有 DLSS 的游戏的影响已查清（ADR 0148：DXMT 是 LGPL，nvapi 头文件是 MIT；开关开了才报 0x10DE；开关不开 dxgi 也建三个空的 NVIDIA 注册表键，v0.81 本来就这样）；meson 加 `-Denable_nvapi=true -Denable_nvngx=true` | 3 | 2 | 1.5 | 第一步做了（ADR 0190）：跟 D3D12 测试版一起编（`DXMT_FEATURES="d3d12 nvapi nvngx"`），`tools/nvext-probe` 确认开关关着和没装一样（报苹果显卡、nvngx 装不上）、开着报 NVIDIA；bgfx 离屏帧率 D3D11 开着慢 0.4%、D3D12 快 3～5%，画面一样。下一步等用户有用 DLSS 的游戏时测 DLSS 本身（不下载新程序） |
| B99 | Wallpaper Engine 摸底：能不能在 Steam 环境里启动、壁纸能不能显示在 Mac 桌面图标后面；收费软件，用户自己买、自己装、自己登录才测；场景格式不逆向，不参考 linux-wallpaperengine（GPL-3） | 2 | 2 | 1.0 | 待做 |
| B100 | 短链实验 2，收益上限：同一份 Metal 画图源码编 x86_64 和 arm64，比 1600、6400 次绘制的每帧 CPU 时间，加记功耗（docs/research/short-chain.md，假设和停止条件在里面） | 4 | 2 | 长线 | 等 B101（ADR 0142 换了顺序） |
| B101 | 短链实验 1，性能地图：从提交到上屏按线程分开记谁忙谁等（调用 D3D 的线程、编码线程、等待、显卡、上屏），启动也分段；加每帧拷贝的字节、着色器卡顿、抖动、功耗；用修过帧延迟的 DXMT 重测编码线程空不空；先 bgfx 64、32 位，CS2 练习模式由用户本人操作（docs/research/short-chain.md） | 5 | 3 | 长线 | 待做（要 Wine，Rosetta 恢复后） |
| B102 | 短链候选 A 的原型：x86_64 写共享内存、arm64 编码提交，测吞吐、延迟和「要马上等结果的往返」 | 4 | 4 | 长线 | B101、B100 的数字支持候选 A 才做 |
| B104 | 底座第 ① 关：从零写 Wine 的下半截（Rust，`base/`，LGPL），让自己编的最小 exe 打印一行字、退出码 0，进程里没有 Wine 的 unix 侧代码，没有 wineserver（ADR 0119，每轮先读 docs/base-handbook.md） | 5 | 5 | 主攻 | 在做：PE 装载写好了（ADR 0122），下一步第一次执行 Windows 代码 |
| B110 | 32 位 D3D11 画图提速。**查清了**（ADR 0163）：编 32 位用的 Homebrew i686 GCC 用 SJLJ 异常，带清理动作的函数每次进出都登记、注销，Rosetta 下一次调用多约 45 纳秒；官方 v0.81 和 k1 的 32 位 d3d11.dll 都有 2816 处，64 位 0 处。**做了**：补丁 0002 把 3 个头文件里的 `throw` 挪进 .cpp，`build-dxmt.sh` 给 32 位不用异常的源文件加 `-fno-exceptions`（由编译器判断，只剩 8 个文件带异常），版本 k2。k1 对 k2 轮流 3 轮：`VSSetConstantBuffers` 56.3 → 8.1 纳秒，32 位 bgfx 1600 次绘制 633 → 1060 帧、6400 次 166 → 300 帧，64 位不变，d3d11-probe 两种位数都对。第一次测「没差别」是因为 Wine 用的是 `WINEDLLPATH_PREPEND` 里的 k1（模块名照样显示程序旁边那份），测法写在 ADR 里。**剩下**：推 `dxmt-v0.81-k2` 标签发布、改 `components.rs` 的钉子，等用户同意（NEEDS_YOU 5）；发现报告 `docs/upstream/dxmt-i686-sjlj.md` 由用户本人决定发不发。（Mach9 64 位为什么慢还没查清，见 docs/research/mach9-compare.md，不急） | 4 | 2 | 2.0 | 做完，发布等用户同意 |
| B111 | Wine 在程序所在的 Mac 文件夹不属于任何盘时启动就崩（退出码 139，100% 复现：`find_drive_nt_root` 返回成功但路径是空的，`get_full_path` 没检查）。经过 Keainie 启动不受影响（先映射盘符）。修法：没有盘符时退回 `\\?\unix\` 路径，和 `unix_to_nt_file_name` 一样；进 k8。**顺带**的盘符用完已做（ADR 0151）：只收回指向已经不在了的文件夹的，外接盘没接上的、共享盘、还在用的不收，不按最久没用收（程序把盘符写进了注册表） | 3 | 2 | 1.5 | 前半已做：补丁 0012（[ADR 0174](docs/adr/0174-paths-outside-every-drive.md)），不崩了，程序在 `\\?\unix\` 路径下也找得到自己、读得到旁边的文件，在盘上的老路不变，随 k8；盘符用完已做（ADR 0151） |
| B112 | 启动更快：k6 冷启动 1.0 秒（Mach9 0.43 秒），热启动时 `keainie run` 比直接调用 Wine 多约 180 毫秒。先量时间花在哪（Keainie 自己的检查、wineserver、wineboot、services），再改。**Keainie 自己这一半已做**（ADR 0155）：选运行时以前把装着的 8 个都跑一遍 `wine --version`、查一遍能力，占了 130 毫秒；改成只查要用的那一个，arm64 上量 `keainie run` 多花的从约 143 毫秒降到约 19 毫秒；再把找标记换成 memchr、启动前不再扫所有进程（ADR 0159），降到约 7 毫秒。真 Wine 上的数字等 Rosetta。已知：最小的程序启动问 wineserver 1056 次，约 10 毫秒，大半在读注册表（nt-traffic.md） | 3 | 2 | 1.5 | Keainie 这一半已做（ADR 0155、0159），真 Wine 上多约 9～14 毫秒（热 68 对 59，ADR 0207 量法改对以后）；Wine 那一半量完（[ADR 0206](docs/adr/0206-where-the-first-second-goes.md)）：冷启动 1 秒里约 870 毫秒在等 services 挨个起开机服务；第 1 条做了（[ADR 0210](docs/adr/0210-keep-the-session-30-seconds.md)）：程序都退出后会话再留 30 秒，退出 5 秒后再打开 1051 → 105 毫秒，冷启动 1028 → 1006；留着时 97 MB、CPU 2%；`--linger 0` 不留 |
| B113 | 底座：映像放不回自己的地址（40000003）时由加载程序自己改重定位。老的 32 位 dll 很多没有 DYNAMICBASE，撞了地址就得搬（顾问提醒）。第 ① 关的近路先拒绝并说明（ADR 0139）。**从第 ② 关开始需要**：要装 kernel32 这类别的 dll 时，两个映像的地址可能撞上。到时先看是不是改走 ntdll.dll 自己的启动流程：走的话由它的加载程序改，底座只要答对 40000003（已经答对）；还走近路的话，近路要自己改，照 `Relocations::apply` 和 `Calls::patch` 写 | 3 | 2 | 1.5 | 第 ② 关前做 |
| B114 | Wine 的会话里第二个 `winedevice.exe` 一直占约 3% CPU（程序运行时、关掉后留着的 30 秒里都在）。**查清了**（2026-12-13，k7probe，连着 2 个手柄类设备、没人按）：WineBus 的 `Enable SDL` 开（默认）4 轮这个进程 2.55～3.55%、会话合计 2.6～3.75%，关掉 3 轮都是 0.0%、合计 0.15%，线程 16 → 11。`sample` 看到的是 SDL 线程：`SDL_WaitEventTimeout` 里一直「`SDL_PumpEvents` → `SDL_JoystickUpdate`（`HIDAPI_JoystickDetect`、`DARWIN_JoystickDetect`）→ `SDL_Delay`」地转圈，运行时带的是 sdl2-compat（底下是 SDL3）；推断：没有视频子系统时 SDL 的等待是短间隔轮询，winebus 给的 10 毫秒只是总时限。关 SDL 会让 PlayStation 手柄在 XInput 模式下接不上（ADR 0086），**产品默认不动**。改法（都要重编运行时，和 IME 的 0011 一起进下一版 k8）：winebus 自己掌握醒的频率（没有程序在读手柄时 100 毫秒查一次插拔，有程序在读时照旧），前后测 CPU 和手柄延迟，延迟变大就不合；Codex T-227 先读 SDL3 公开源码确认轮询间隔、出补丁草图 | 2 | 2 | 1 | 查清了，等 k8 |
| B115 | 32 位答案的缓冲区对齐（ADR 0200「后来」，ADR 0212 挪来）：`grep -n "BYTE [a-z_]*\[" tools/nt-answers/q_*.h` 找栈上放结构的缓冲区都加 `ALIGN8`，再出几道故意给 8n+4 缓冲区的 32 位题；底座要跑 32 位程序时再做 | 2 | 2 | 1 | 待做 |
| B116 | 界面多语言、语言文件可替换（ADR 0213，用户 2026-12-13 要的）。**第一轮做了**（2026-12-13）：格式、App 这一层（`Texts.swift`）、用户自己的 `~/.keainie/languages/`、挑语言、测试，搬了 3 个小文件 7 个键加英文；**第二轮做了**（2026-12-13）：收了 Codex T-235 审出来的 7 处，`main.swift` 搬了 24 个键、剩 52 处（启动设置窗口、导入注册表、跑程序的输出）。**第三轮做了**（2026-12-13）：`main.swift` 搬完，54 个键配英文，测试管住它。**第四轮做了**（2026-12-13）：访达里 8 个文件类型名进了 `InfoPlist.strings`（中英各一份），Info.plist 里的类型名改英文当键，测试管住对得上。**第五轮做了**（2026-12-13）：CLI 这一层（`crates/keainie/src/texts.rs`，和 App 同一份语言文件、同一套规矩，挑语言跟着 App 走），`disc.rs` 15 处搬成 14 个键配英文，Rust 测试管住搬过的文件。之后第六到第二十六轮（ADR 0213）：CLI、keainie_core 搬完，keainie_wine 的说明、启动提示、装组件出错的话搬了；还剩多少用 `python3 -I tools/locale-move/left.py` 数（2026-12-15 第二十七轮以后还剩 39 句；第二十八轮搬了 `keainie_core::runtime` 2 句；**2026-12-18 第二十九轮搬完 `install.rs` 37 句，清零**，`check.sh` 用 `left.py --check` 拦新的）。原计划：先在 Mac App 里把语言文件这一层建好、定格式（苹果的 `.lproj` 加用户自己的语言文件夹），App 的约 94 处字搬过去、加英文；再按命令搬 CLI 的字；搬完一块就让 check.sh 拦写死的中文句子 | 3 | 3 | 1 | Rust 这一层搬完（2026-12-18，ADR 0213 第二十九轮）；剩 App 那边有没有漏的，下次碰到再查 |
| B117 | 着色器缓存放在会被系统清掉的地方（2026-12-13，用户说 CS2「第一次非常卡、第二次不稳定、第三次流畅多了」）：DXMT 的缓存默认在 `$(getconf DARWIN_USER_CACHE_DIR)dxmt/<exe 名>/`（参考 DXMT 0.81 `src/dxmt/dxmt_shader_cache.cpp`），CS2 已经攒了 698 个着色器、16 MB，苹果自己的 Metal 编译缓存也在旁边（15 MB），这一次玩的时候两份都还在写。越玩越顺就是要现编的着色器越来越少。这个文件夹磁盘紧时系统可能清掉，清了就要重新卡一轮；按 exe 名放，不同环境里同名的程序还会共用。改法：Keainie 启动时给 `DXMT_SHADER_CACHE_PATH` 指到每个环境自己的文件夹，旧位置已有的先搬过去，不让用户再卡一轮；苹果那份能不能跟着走要先查公开文档（不用私有接口）。Codex T-234：先用 SQLite 的 backup 做一致快照（直接拷主文件实测会丢行）、比过键值再改下次启动的路径，苹果的 Metal 缓存没有公开接口换位置，不动。同样的坑底座也踩过：电脑名、C: 盘原来在临时文件夹，2026-12-13 挪到 `~/.keainie/base`（ADR 0215「后来」，顾问审 f36997b）；定「环境自己的东西放哪」时两边一起定 | 2 | 3 | 1 | **做了**（[ADR 0278](docs/adr/0278-shader-cache-per-environment.md)，2026-12-14）：DXMT 的缓存放进 `<环境>/shader-cache/`，头一次把环境里有的程序的旧缓存用 SQLite 只读读出来并进新库，核对过才换；Metal 自己的那份不动。剩用户下次玩 CS2 时的前后对比 |
| B118 | 确认框里的关键事实不跟着语言文件走（2026-12-13，Codex T-235 审语言文件时提的）：用户的语言文件可以合法地把「用哪个环境开哪个程序」的说明改成别的意思，占位符检查拦不住文意。打开方式这类要用户确认的框，程序名、环境名、来源这几样从结构化的计划里取、单独显示，语言文件只管说明文字 | 1 | 2 | 1 | **做了**（[ADR 0302](docs/adr/0302-confirmation-facts-outside-language-files.md)，2026-12-18）：打开方式的确认框开头固定三行程序、环境、文件，值从计划里取，语言文件只管标签、去掉换行，下载提醒带固定的 ⚠︎；导入注册表、双击下载的确认框以后照做 |
| B119 | 程序第一次显示窗口慢（2026-12-13，第三轮探路在 k7 上量的，ADR 0214）：一扇最简单的窗口，建窗口 66～72 毫秒、显示 160～176 毫秒。其中第一次显示时输入法启动，装 ole32 等 5 个库、建一扇 2×2 的「Wine IME」窗，光这扇的 Cocoa 窗口就 159 毫秒；每个进程还会刷新一次显示设备缓存，建两次 MoltenVK 的 VkInstance 只为列显卡、写 88 个注册表值。每个程序开窗都要多等这么久。先量用户常用的程序开窗多等多少，再看补丁能不能让输入法窗等到要打字时再建、显示设备缓存没变就不重写（参考 Wine：`dlls/win32u/imm.c`、`dlls/win32u/sysparams.c`） | 2 | 2 | 2 | 显示设备那一半查清、补丁写好（[ADR 0274](docs/adr/0274-skip-unchanged-display-resync.md)）：根源是程序每次被激活都强制重查（24～46 毫秒），补丁 0013 显示器指纹没变就不重查（约 2 毫秒），在 `patches/wine-pending/`；2026-12-20 解锁时实测过了（激活时卡顿 38.5～42.5 → 3.4～7.0 毫秒），等 `patches/wine/README.md` 别的会话的改动提交了再挪进去；输入法窗解锁时让第一次显示多约 73 毫秒（以前 159）；第一次建窗口多出的约 60 毫秒还没拆 |
| B120 | smoke 的 crash-probe-i686 偶发答 0（2026-12-19，main 4ab9d36 的 smoke）：故意写空指针，winedbg 记下调用栈，进程却以退出码 0 结束（应是 1）；重跑失败项就过，前 11 次都过。和 DXMT 无关（探针不碰图形）。再出现时看 winedbg 结束进程用的退出码从哪来 | 1 | 1 | 1 | 记下，没动 |
| B121 | Firefox 第一次启动盖着「继续就是同意使用条款」的对话框（2026-12-19，v5-18 量目标清单）：接受条款要用户本人点头，Keainie 不替用户点、也不用策略文件跳过；目标清单 Firefox 默认运行时停在 2 档。用户点过以后量填表单（3 档） | 2 | 1 | 2 | 等用户（NEEDS_YOU） |
| B123 | 系统的着色器缓存按程序标识分文件夹、每个约 4 GB 封顶，满了不再收（2026-12-20，手册 v5-61 量的）。运行时里所有 Windows 程序用同一个加载器、同一个标识，等于共用一个 4 GB：一个大游戏装满以后，别的程序编的着色器再也进不去，每次开都重编。旧的 k4 运行时的标识还是 CrossOver 的（`com.codeweavers.CrossOver.wineloader`），和真的 CrossOver 共用一个文件夹；k7 已经是自己的（`io.github.lexzeon.keainie.wineloader`）。要做：查清公开的办法里能不能让每个环境或每个程序用自己的缓存文件夹；满了怎么办（提示、清掉最旧的）要用户看得见。先量默认图形路（DXMT）下一个大游戏占多少。 | 3 | 2 | 1.5 | 没开始 |
| B124 | Steam 窗口顶上一排标签（商店、库之间），鼠标划过时闪黑（2026-12-21，用户报的，附了截图）：那一份 Steam 跑在默认运行时上，开的时候带着测试用的 DXMT 设置（KEAINIE_DXMT 指向草稿里的一份），不经我们自己写的 D3D12。先分清是不是这个设置引起的：不带它重开 Steam 看还闪不闪；还闪就是默认运行时本身的毛病，按主线的问题插队查（Steam 的界面是网页画的，看它交画面那一路）。 |
| B125 | D3D12 → Metal 这一层照公开规范审出来、还没修的（2026-12-21，v5-68；四路审加反着查，每条都还没问真 Windows，**先出题再改**）。读写过界：原始、结构缓冲和常量缓冲不查界（该读 0、写丢掉），类型缓冲负下标绕回来，索引过界，步长不为 0 的顶点缓冲。视图：96 位类型缓冲、三维可读写视图的起止片、ResourceMinLODClamp。采样器：MipLODBias 丢了，取最小最大的过滤，边框颜色只有三种。光栅化：双源混合、SampleMask、多重采样、条带切断值、多个视口、步进率 0 的起始实例、十几种顶点格式、点的大小。命令：同一趟渲染里的屏障、清除带矩形、深度模板两个平面、命令签名带根参数、ExecuteBundle 和 BeginRenderPass。空的可读写替身写完不再是 0。v5-69 做掉了：换格式拷贝（深度和单精度互拷）、earlydepthstencil、位置和精确运算不变、看模板的格式和分量映射（纹理的；缓冲视图的分量映射还没做）、放掉了的资源在描述符里留着旧格子就访问越界、视图和它的纹理互相拉着漏内存（实测漏了，已断开）。v5-70 审查格式表看到、还没做的：191、115 这两种格式配不透明黑的边框答错（苹果格式表 2026-10-23 版第 15 页脚注 5）；67 号格式的过滤没真考到；39 转成单通道整数以后和别的格式互拷要绕中间缓冲，慢一倍；gather、compare（41、56）没有逐格式考过。v5-70 做掉了：每种格式能怎么用（没做的列在 `tools/d3d12-probe/answers/format-gaps.tsv`：视频格式、一格 12 字节的纹理、两个像素合一格的、多重采样、流输出、按块分配的资源这些）、并排的计算读间接参数、资源从描述符堆里取的跨命令列表排先后（现在是在 CPU 上等前一条做完，用得多的程序会慢，可以改成在显卡上等）。v5-72 看到、还没做的：在显卡上解析刚采的时间戳到默认堆（CPU 写不了的）读到 0 或格子里的旧数（压测 3.6 万回里倒退 1.3 万次；解析到回读缓冲的没这毛病），解析到回读缓冲以后马上在同一条列表里拿显卡拷走的也是旧数；没写过的纹理在 macOS 27 上是洋红色，真 Windows 一般是 0；采时间戳的小过程有三分之一紧跟着画或拷贝，可以挂到那个过程的开头（估计再省 0.15 毫秒）；多线程压时间戳的小程序（草稿 v72/jing）和压管线的（v70/rev9/xiancheng）去掉本机路径进仓库。v5-71 审查和量的时候看到、还没做的：着色器存盘：头一次用到一格要当场读完整格算摘要再打开（约 55 毫秒，可以在后台先开好这个程序用过的），开过的格子到退出才放（一格约 1.7 MB 内存）；从描述符堆里取的纹理上的 64 位原子没做（会报缺）；直接拿 21、22、46、47 号格式建资源再和缓冲互拷内容不对（会报没做）。v5-70 新看到、还没做的：空的可读写纹理写进 (0,0) 的留得住，后面读得到（真 Windows 读到 0；`info_cas_null_texture`，想法是用没铺内存的稀疏纹理当替身）。v5-69 新看到、还没做的：可读写纹理写完在同一个着色器里再读，没加 fence（游戏里有一个，0cf439ef5858659f）；增强屏障 Barrier() 是空桩；间接参数一次一次整理，可以两道屏障之间一批整理完。现在的题考不到、故意弄坏也抓不到的：清资源前后不等、屏障的范围只算缓冲、乘加不管精确、深度比较的 less 和 greater 对调、顶点着色器的普通输出不锁 |
| B127 | 自己写的 D3D12 接进启动器以后还差的（2026-12-22，v5-74，三路调查加反查；别的 D3D12 程序多半先撞这几样）。提交前审查补的：装了 d3d12.dll 又选 D3D11 的游戏在 HDR 屏上报不出 HDR，DXMT 报成别家显卡的设置（`DXMT_ENABLE_NVEXT`、`DXMT_CONFIG` 的 `dxgi.customVendorId`）从工厂列出来的那头看不到；导入表里没写、半路自己装 d3d12.dll 的程序（Unity 可能是），装以前列的显示器还是 DXMT 的；D3D12 独占全屏的亮度曲线没做；环境里 Steam 开着时改图形，启动器不提醒要先退 Steam（设置窗口底下写了） | 先做：CheckFeatureSupport 的 FORMAT_INFO（答失败，程序会把平面数当 0、上传整个跳过）、MULTISAMPLE_QUALITY_LEVELS；多重采样纹理其实建成了单采样，做之前要老实答不成；MakeResident/Evict、ResolveSubresource、ExecuteBundle、SetPredication、BeginRenderPass；GetCustomHeapProperties；ID3D12Device4/8/10 的新方法转给老方法；ExpandedComputeResourceStates 该答 TRUE；SampleMask 收了没用也没说。着色器：资源数组、可读写缓冲的计数器、SampleCmp/GatherCmp、CalculateLevelOfDetail、按样本插值、64 位的数位运算和常量缓冲、计算着色器里按邻居选细节层（现在悄悄读第 0 层）和二维线程组的四格读；凡是会让 Metal 编不过的都要当场报缺，后台编的那条路已经先答成功了。取最小、最大的过滤现在当平均的用（日志里说一行；macOS 26 起 Metal 有 reductionMode，放大、缩小、细节层有一样取最近的就不生效，要另想办法）；`[WaveSize]` 没看，要别的道数的照显卡自己的跑、没说。直接绑的缓冲超过 16 个没查。再往后：HDR、共享纹理、RegisterAdaptersChangedEvent、环境开着时换 DXMT 版本会新旧各一半、选了这个后端又没装 DXMT 时从启动器开只报错不会顺手装 |
| B126 | 底座里和 Wine 源码有关的文件重写干净（用户 2026-12-21：重写完再定换不换协议）。① 写明照着 Wine 写的 3 个，要重写：`base/crates/host` 的 `link/low_segment.rs`、`src/low.rs`、`src/thread.rs`。② 提到 Wine 源码文件的 27 个（含上面的 `thread.rs`；`git grep -l -i 'dlls/.*\.[ch]\|server/.*\.[ch]\|include/wine' -- base/crates`），逐个查是只用了接口还是照着写的，照着写的重写。③ `patches/wine`、`patches/dxmt` 改的是别人的代码，等不再需要它们时删掉。④ 收别人的代码之前，先写好贡献说明，让对方同意以后能改协议。不单独开一轮，轮到换系统库（手册「借来的东西排队重写」第 4 样）时一起做 |
| B87 | 绝区零的 HoYoKProtect 驱动在 Wine 里加载失败（1114，ADR 0085）。目标是「Wine 能加载 KMDF 驱动」这类通用能力。第一步已做（ADR 0090，补丁 0007）。第二步第一次观察（ADR 0092，tools/wdfldr-observe）：驱动能加载、绑定成功，没调任何框架函数，查完内核模块列表后自己报版本检查失败（0xC0000355）。第二步第三次观察（ADR 0093，补丁 0008、tools/kmodlist-probe）：驱动宿主里改报真实的内核模块列表后，探针 16 项从失败 8 项到全过，驱动过了自己的版本检查，停在自己服务键里缺几项配置（0xC000014D）；这些值正常流程里由游戏启动程序写，不编，单独加载到头。下一步：测试运行时带上 0007、0008 和观察模块，走正常流程（用户点开始游戏，先提醒封号风险）；还是失败又没有新的接口调用，就写 docs/stuck，告诉用户现在玩不了 | 3 | 5 | 0.6 | 进行中（第二步） |
| B61b | 共享文件夹（B61 后续，ADR 0075）：新环境没有整盘 Z: 以后，把 Mac 上的文件交给 Windows 程序要放到程序旁边或 C 盘。做一个固定的共享文件夹映射成盘符（放哪、叫什么要定），或者 `keainie open <文件> --with <程序>` 把文件所在的文件夹映射好再交给程序。2026-12-11 核对：固定共享文件夹已有 `env share`、`env unshare`（T-017，默认不共享）；只剩 `open <文件> --with <程序>`。2026-12-11 已做（ADR 0107）：`open <文件> --with <程序>`，文件夹映射成盘符、和共享盘同样的检查，真机 attrib 收到 `Y:\a b & c.txt` | 3 | 2 | 1.5 | 已做 |
| B61c | B61b 的界面：Keainie.app 里「用 Windows 程序打开…」（选一个文件、再选环境里的程序，或者把文件拖到启动器上），MCP 的 open 工具加 `with` 参数（2026-12-11 已做，ADR 0108）；Keainie.app 欢迎窗口的「用 Windows 程序打开文件…」也已做（ADR 0109，界面等重装时点一遍）；拖到启动器上不做；命令行已有 `open <文件> --with <程序>`（ADR 0107） | 3 | 2 | 1.5 | 已做 |
| B63 | 出错时用人话说明原因；Keainie.app 菜单里「生成诊断报告」、MCP 加 diagnose 工具（顾问 1）。`--events` 已做（ADR 0079），`keainie diagnose` 已做（ADR 0083） | 3 | 2 | 1.5 | 已做（ADR 0102）；按钮外观等用户看 |
| B65 | 方便接手：llms.txt、docs/ai-loop.md、justfile、PR 模板；STATUS.md 的「等用户」小节已加。CLAUDE.md 已加（用户同意，ADR 0048）（顾问 6）。`scripts/test-swift.sh` 跑 App 的 Swift 测试、进了 CI（ADR 0104） | 2 | 2 | 1.0 | 已做（ADR 0113）：llms.txt、docs/ai-loop.md、PR 模板、一键检查 scripts/check.sh（不用 justfile），链接有测试 |
| B66 | 顾问调研（待核实）：Khronos 2026-11-25 宣布 MoltenVK 只维护、不再加新功能，接班的是 Mesa 的 KosmicKrisp（Vulkan 1.4，基于 Metal 4，要 macOS 26 起）。核实后 Vulkan 路线（D3D9 的 DXVK、D3D12 的 vkd3d，B48、B49）按 KosmicKrisp 评估；DXVK 候选 Sikarugir-App/dxvk v3.2.1（Zlib）（顾问 5）。2026-12-11 已核实（ADR 0100）：Khronos 博客 11-25 弃用 MoltenVK、推荐 KosmicKrisp；KosmicKrisp 官方只面向苹果芯片原生，我们的 Wine 在 Rosetta 下要 x86_64 版，后续见 B92 | 4 | 2 | 2.0 | 已核实（ADR 0100） |
| B25 | bgfx 32 位在 k2（32 位 SSE）上平均低约 0.7%（40.88 → 40.59）：逐个 DLL 在 k1、k2 之间换着测，找出是哪个、为什么 | 1 | 2 | 0.5 | 待做 |
| B19 | macOS 28 测试版（预计 2027 年 6 月）出来后，实测 x86_64 Keainie Wine 还能不能跑，弄清「老游戏」例外怎么界定 | 5 | 1 | — | 等 2027 年 6 月 |
| B18 | 为原生 ARM64 做准备：跟踪上游 Wine ARM64 macOS 和 FEX，CrossOver 27 源码一发布就评估（运行时已经记录架构；DXMT v0.81 已带 ARM64 版） | 4 | 3 | — | 等用户选路线（付费开发者账号，见 NEEDS_YOU）；签名授权已查清是自助勾选、可以分发（post-rosetta.md） |
| B6 | 依赖库从源码构建，不再借用官方构建的 dylib | 3 | 4 | 0.8 | 待做 |
| B38 | 在没有可用 GPU 的 macOS 虚拟机里跑 D3D 探针，整台虚拟机失联（GitHub 运行器，ADR 0031）：用本机 Virtualization.framework 的 macOS 虚拟机复现，分清是 wined3d 还是 DXMT，能的话让它报错退出而不是拖死系统 | 1 | 3 | 0.3 | 待做 |
| B40 | 真实的 Chromium 界面启动器（Epic、EA app、Ubisoft Connect、Battle.net）实测，通过的加进默认名单。一般的 CEF 程序已经用 cefclient 验证（同样的问题，同样的修法）；启动器安装时多半要接受许可协议，等用户要用时由用户装 | 3 | 3 | 1.0 | 等用户要用某个启动器 |
| B48 | 用 DXMT 的环境（新环境默认 auto）里 D3D12 也能用：DXMT 的 dxgi 没有 Wine 的私有接口，Wine 的 d3d12 拿不到显卡（research/d3d12.md）。办法待查：d3d12 自己加载 Wine 的 dxgi 取显卡和建交换链，或者 DXMT 的 dxgi 把 D3D12 的请求转给 Wine 的 dxgi。2026-12-11 往后排（ADR 0104）：MoltenVK 上只到功能级别 11_0，大多数 D3D12 游戏要 12_0；能退回 D3D11 的游戏现在走 DXMT 更快。等 B92。B92 实测（ADR 0111）：KosmicKrisp 26.3.1 也只到 11_0 | 2 | 3 | 0.7 | 等 B92b |
| B49 | D3D12 绘制吞吐只有 DXMT D3D11 的 1/4～1/5（1600 次绘制 315 对 1649 fps）：分析 vkd3d + MoltenVK 每次绘制的开销在哪里，能不能用 MoltenVK 的设置或者 vkd3d 的选项改善；窗口模式 120.0 和 254 的差别：多半是前一次窗口不在前台，被 macOS 限住了（ADR 0118；当时没记前后台，是推断）。另一条路：MoltenVK 已被弃用，换 KosmicKrisp 再测（B92，ADR 0100）。B92 实测（ADR 0111）：KosmicKrisp 26.3.1 的 D3D12 更慢（1600 次绘制 130 对 392 fps），这一项继续按 MoltenVK 做。2026-12-11 第一步（ADR 0112）：MoltenVK 的 8 种设置都没有能默认打开的（关参数缓冲快 6% 但描述符上限缩到 128）；剩下找每次绘制的开销在哪一层，用 sample 时找不到测试程序的进程，等机器空闲换办法 | 4 | 3 | 1.3 | 第一步已做，剩下等机器空闲 |
| B12 | M3 启动器 / Steam | — | — | — | 顾问一直没回复；按授权自主推进，先做 B30 |
| B90 | 顾问 issue #2 P1：App 更新中断时新旧都打不开。build-app.sh --install 先复制到同一卷的临时位置（Keainie.app.new-进程号），核对 Info.plist、签名和 Helpers/keainie 能运行，再把旧的挪开、新的换上，成功后才删旧的；失败时把旧的放回。装在哪由 build-app.sh 写出来给 install.sh 用，不再各猜各的（/Applications 有删不掉的旧副本时会用错）。验收：模拟复制中途失败、两处都有副本，至少一份能启动、后续命令用新装的那份 | 4 | 2 | 2.0 | 已做（ADR 0099），等空闲时用新脚本重装本机 Keainie.app |
| B91 | 顾问 issue #2 P2：首页兼容性表。一份可检索的表（芯片、系统、运行时、图形后端、日期、走到哪一步：启动器／首帧／登录／能持续玩），首页摘要从它来；合成探针成功、商用游戏首帧、完整可玩分开写；新版本继承旧记录时保留原版本。现在首页还写着「还没有拿真实游戏测过」，ADR 0085 已有绝区零走到首帧后退出的记录 | 3 | 2 | 1.5 | 已做（ADR 0101） |
| B92 | KosmicKrisp（ADR 0100）：在 CI 上从 Mesa 官方源码（钉版本和 sha256）编 x86_64 版，作为可选组件单独装（只在苹果芯片、macOS 26 起提供，不打进运行时）；用 bgfx 的 D3D12 测试、vkd3d 探针、vulkaninfo 和 MoltenVK 比，快了、没少功能才考虑设为默认，MoltenVK 留作退路。和 B49（D3D12 吞吐）、B6（依赖从源码构建）一起看 | 4 | 4 | 1.0 | 已做（ADR 0110、0111）：CI 编得出 x86_64 版；本机实测比 MoltenVK 慢（D3D12 慢 31%～67%），功能级别还是 11_0，先不换 |
| B92b | Mesa 出新的大版本（27.0 起）时重测 KosmicKrisp：改 `scripts/build-kosmickrisp.sh` 的版本和 sha256、手动跑 kosmickrisp.yml，用 `tools/kosmickrisp-shim` 和 docs/research/kosmickrisp.md 的方法比 bgfx 的 Vulkan、D3D12 和 vkd3d 报的功能，补上截图核对画面。有了几何着色器、流输出（功能级别到 12_0）或者速度追上 MoltenVK，再做成组件、改 Wine 认 ICD 入口（ADR 0111） | 4 | 1 | 4.0 | 等 Mesa 27.0 |
| B77b | 一句话安装下载预先构建好的 Keainie.app，不用装 Xcode 命令行工具（约 1 GB、要同意许可协议）和 Rust。第一步已做（ADR 0105）：package-app.sh 打包（带 install-app.sh）、third-party-licenses.sh 收第三方许可证、app.yml 发布流程。第二步：install.sh 钉包的地址和 sha256、下载核对后用包里的 install-app.sh 装，源码目录里照旧构建；test-install.sh 加情况；第一次打 app-v 标签发布、钉 sha256。第二步已做（ADR 0106）：install.sh 下载、核对、用包里的 install-app.sh 装，自测 25 项。已发布 app-v0.1.0-1 并钉进 install.sh、README 已改 | 5 | 3 | 1.7 | 已做 |

## 已完成

- B105 改短链草案：目标改成「把闲着的性能放出来」，每层问三句（闲在哪、谁挡住了、怎么放出来）并用已有数字填了一遍；性能地图提到最前，指标加最慢 1%、抖动、功耗、输入延迟；跨进程原型变成候选之一（ADR 0142）：待提交（Rosetta 恢复后和别的改动分开提交）
- B16 出图 120 fps 上限：只对不在前台的窗口有效，前台窗口、盖满屏幕都不受限，更正 ADR 0030（ADR 0118）：本轮提交
- B72 k6 发布、设为默认运行时：帧率和 k5 的差别在波动以内，各阶段时间一样；README、AGENTS.md 写的默认版本由测试盯住（ADR 0115）：0fd008e
- B85：补丁 0003 按特征文件认 Chromium 程序，名单只当例外；本机测试 12 项全过、创建进程不变慢；`scripts/wine-dev.sh` 本机重编 Windows 侧模块（ADR 0089）。随 k6 发布（B72）
- B88：运行日志开头写启动记录、结尾写退出码，默认打开 Wine 的 err（启动时间不变），参数里的凭证写之前就抹掉，diagnose 再抹一遍（ADR 0088）
- B63 的一部分：`keainie diagnose`，抹掉隐私的诊断文件（ADR 0083）
- B76（用户重点，测绝区零）：下载安装 83 GB；HoYoKProtect 只提醒（ADR 0082，70188ae）；HoYoPlay 白屏修好（ADR 0084，6024acd）；游戏出画面后反作弊驱动加载失败、闪退，按约定停下，提示改成「现在玩不了」（ADR 0085）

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
- B22 Keainie 版 DXMT 发布并设为默认：CI（dxmt.yml）用自己的 Wine 发布版加最小开发包构建（ADR 0020），dxmt-v0.81-k1（2026-12-19 起默认 k3：再加 32 位提速、转向照真 Windows 答）；CI 包实测窗口 56 → 98 fps，32 位 25 → 41；已装官方版的继续能用（ADR 0021）：9b8532f
- 最低系统定为 macOS 15（Keainie Wine 和 DXMT 实际都要求 15.0，doctor 原来写 13）（ADR 0022）：9b8532f
- B10 `keainie env delete`：先停掉环境里的程序（wineserver -k），再移到废纸篓（/usr/bin/trash，能放回）；运行时不可用时要 --force；清理了 smoke、smoke2、dx、dxw、b13new（ADR 0024）：cbac4f3
- B21 Keainie Wine 的 32 位部分改用 SSE 浮点（ADR 0023）：32 位 d3dx9 矩阵运算快 200～380 倍，msvcrt 数学函数快 9～25 倍；k2 发布并设为默认，doctor 加 runtime-current，env set 换运行时前等旧 wineserver 退出：40df37d、c7c1ba4
- B23 k2 发布包 SOURCE.txt 的提交号正确，最低系统 15.0 编译链接都生效：c7c1ba4
- B26 实测 Rosetta 的 AVX：不声明也能执行，声明后 AVX 路径比 SSE 慢（x264 编码 1.19 → 1.94 秒）；env set --avx on/off，改之前等旧会话结束（ADR 0025）：6b653f0
- B27 用真实 JIT（.NET 10）测声明 AVX 的代价：标量浮点慢 44%，新环境默认不声明，env create 也能给 --avx（ADR 0026）：0a592ad
- B9b、B9c GStreamer 组件：component install gstreamer（pkgutil 解开、ditto 只留 x86_64、预建插件索引），启动时自动设环境变量，doctor 加 media 检查：41679a5
- B28 下载缓存：运行时和组件装好后删掉下载包；加 `keainie cache clean`（本机清出 680 MB）：48b75a4
- B20 RpcSs 40 秒：根本原因是两个 services.exe；env create 改用不带参数的 wineboot，14～16 秒 → 约 7 秒（ADR 0029）：fe07a18
- B9a Keainie Wine k3 带 winegstreamer，钉成默认，发布包复测通过：db669e5
- B30 Steam 可行性：装、自更新正常，登录窗口全黑（docs/research/steam.md，ADR 0032）：26fc45b
- B34 Retina 下窗口只有一半大：新环境 DPI 192，`env set --dpi`，doctor 提示（docs/research/dpi.md，ADR 0033）：97acb9d
- B11 CI 冒烟：分阶段，必过的探针在 GitHub 的 macOS 虚拟机上通过（运行 48788257589，全程不到 4 分钟；ADR 0031）：9cdd59e
- B35 新建环境时注册表写入合成一次 `reg import`：`env create` 7.74～7.77 → 6.82～6.91 秒：33e5340
- B32 `keainie run` 认出同名新进程接手（Steam 重启，退出码 42），等它结束、返回成功；冒烟测试加 restart-probe（ADR 0034）：34a0d87
- B37 CI 上的图形探针：会让 GitHub 的 macOS 运行器失联（“lost communication”），CI 不跑，图形回归靠本机（ADR 0031）：2cf1b96
- B31 Steam 登录窗口全黑：原因是 Chromium 的 GPU 进程跨进程往浏览器进程的窗口上画，Wine Mac 驱动不支持；加 `--in-process-gpu` 验证通过（ADR 0035，实现见 B39）：cc76050
- B36 普通显示器上 Wine 的 Retina 模式一律按 2 倍画（源码确认）：新环境按主屏缩放系数定 Retina 和 DPI，加 `env set --retina`，doctor 提示对不上的环境；顺带修好新环境建好后马上运行的程序拿到旧屏幕大小（ADR 0036）：341c6a0
- B41 README 的「进度」和路线图跟上现状（D3D9、Retina/DPI、程序重启、Steam、Chromium 程序；M2 完成、M3 进行中、M4 部分完成）：本轮提交
- B42 `keainie mcp`（本机 stdio，10 个工具，调用自己的 `--json` 子命令，不能删环境；ADR 0038）：本轮提交。后续：`keainie connect`（写 Claude 的配置，用户本人运行）、局域网 Bearer
- B33 Windows 用户名按环境设（补丁 0005、`env create --username`、换运行时防护；ADR 0039）：本轮提交，随 k5 发布
- B45 新环境的文稿、下载等文件夹留在环境里，不链到 Mac 上的真实文件夹；README 写明不是安全沙盒（ADR 0040）：本轮提交
- B46 换运行时会换用户目录的（官方 Wine 和 CrossOver 系之间）`env set` 拒绝，doctor 单独列出（ADR 0041）：本轮提交
- B47 D3D12 实测：k3 上跑不起来的两个原因查清；补丁 0006 补上 MoltenVK 缺的管线统计查询，bgfx 的 D3D12 能跑（ADR 0042，research/d3d12.md）：本轮提交，随 k5 发布
- B39 Keainie Wine k4 发布并钉成默认运行时：冒烟全过，D3D11 离屏和 k3 一样，Steam 登录窗口正常显示（以前是黑的）：本轮提交
- B55 MCP 的总说明、`run` 的说明和结果里标明程序的输出、日志是不可信的数据（ADR 0044）：本轮提交
- B51 32 位栈对齐：Wine 本来就用 `-mpreferred-stack-boundary=2`，702 个文件扫描 0 个漏对齐，歪着栈调用 msvcrt、ucrtbase、msvcr100、d3dx9、D3D9 全部正常，Rosetta 对没对齐的 SSE 访问不报错；不加 -mstackrealign；探针进 smoke.sh（ADR 0046）：本轮提交
- B50a `keainie open <exe>` 和 `keainie inspect`：自己写的 PE 解析（架构、导入表、版本信息、安装包标记），自动选环境（程序在哪个环境里、以前打开过、新建）、按导入表选图形后端、第一次用时自动装运行时和 DXMT，反作弊、DLL、16 位、ARM 程序说明原因不打开；`run` 的当前目录改成程序的文件夹；MCP 加 inspect、open（ADR 0047）：本轮提交
- 顾问审查 B50a：uninstall.exe 不再当成安装程序（加 uninstaller）；冒烟测试加「inspect 解析默认运行时里所有 exe 和 dll」（1415 个，0 个不对）；逆向规矩收紧成只做黑盒（ADR 0049）：本轮提交
- B44 k5 发布、钉进默认（任务栏、按环境设用户名、D3D12 管线统计查询）；B43 任务栏随 k5 实测正常；D3D11 性能和 k4 一样（ADR 0050）：本轮提交
- B50b Keainie.app：在访达里双击 exe 就用 keainie open 运行；进度窗口、出错弹窗、下载的程序第一次打开前确认；LSHandlerRank Owner，装好就是 exe 的默认打开程序（ADR 0051）：本轮提交
- B70 官方运行时不再留成 .app 包：装时把 Wine Stable.app 改名成 Wine Stable，已装的用 runtime install 顺带改名并取消登记，doctor 查 runtime-bundle（ADR 0052）；Keainie.app 最低系统改成 macOS 15，README 写明只能从源码装：本轮提交
- B50c 第一批：keainie open 和 Keainie.app 打开 .msi .msp .bat .cmd .chm 和环境里的 .lnk（MS-SHLLINK 净室解析），驱动、商店应用包、屏幕保护程序说明原因；MCP open 改成用 keainie open 启动（ADR 0053）：本轮提交
- 顾问审查 B50c：批处理改成直接交给 Wine（cmd /c 拆错带 & ^ 的路径），DOS 的 .com 说明原因（ADR 0054）：本轮提交
- B50d 启动器：keainie launcher create/list/delete，把环境里的程序做成 ~/Applications/Keainie/<名字>.app（程序的图标、后台启动、失败弹窗），给用户的 steam 环境建了「Steam（Windows）」（ADR 0055）：本轮提交
- 顾问审查 B50d：launcher delete 改用 /usr/bin/trash、先取消登记；实测没有完全磁盘访问权限时也能移进废纸篓（ADR 0056）：本轮提交
- B50c 第二批 .iso：keainie open 挂载光盘映像（已挂着的直接用），运行 autorun.inf 指定的程序或 setup.exe，Wine 自己接成光驱盘；Keainie.app 在「打开方式」里认 .iso（ADR 0057）：本轮提交
- 顾问审查 b607a42：预览和 --no-launch 结束时推出这次挂上的光盘、程序不能运行时也推出；加了在 CI（macos-15）上真的挂载映像的测试（ADR 0058）：本轮提交
- B50c 第三批压缩包：keainie open 用系统 tar 解压 .zip .7z .rar 到旁边的文件夹（只有一个顶层文件夹时拿出来、记号防重复解压），挑里面的程序运行；中文 zip 按 Mac 的语言选代码页；Keainie.app 认 zip、7z（Alternate）和 rar（ADR 0059）：本轮提交
- 顾问审查 9651f0b：解出来的文件带上压缩包的 quarantine（xattr -w -r -s）；解压前按 tar -tv 的大小查剩余空间；zip 代码页补上 866/852/850 等（ADR 0060）：本轮提交
- B50c 最后一批 .reg：keainie open 先列出会改什么（开机自动运行、调试器、服务、Wine 设置等单独提醒），只导入已有的环境（--env、所在环境、旁边程序的环境），终端里问 y/N、没有终端要 --yes；MCP 先预览、confirm 后导入；Keainie.app 弹框确认，环境不预选（ADR 0061）：本轮提交。B50c 全部做完
- 顾问审查 403777d：.reg 有看不懂的行就不导入；预览带 sha256，--yes 要 --expect-sha256，导入核对过的副本；MCP confirm 要带 sha256；补 Active Setup、ShellExecuteHooks、BHO、KnownDLLs 等提醒；Keainie.app 的「导入」实际点过（ADR 0062）：本轮提交
- B56：env set --runtime 换到 Wine 版本更低的运行时要 --force（wineboot 发现 wine.inf 不一样就重跑，旧版会覆盖占位 DLL、留下新版才有的 DLL 的占位文件）；同版本的构建之间不拦；MCP 不传 --force（ADR 0063）：本轮提交
- B57：Gcenx 的 Wine 构建不叫「官方」，统一叫「Gcenx 构建」（社区维护的上游 Wine），对比时叫「上游 Wine」；runtime list 的 source 从 official: 改成 pinned:（ADR 0064）：本轮提交
- B67：doctor --json 的 host.gpu 报显卡型号、核数、Metal 版本、驱动代号（只有 doctor 查，0.45 秒），解析加测试（ADR 0065）：7cf8996
- B50g：.vbs 用 wscript 运行；.vbe .jse .wsf .hta .pif .msu ClickOnce 说明原因（实测和源码确认 Wine 运行不了），.js 不登记；.reg 改 Default，.rar 留 Alternate；README 加双击支持表（ADR 0066）：11c25c3
- B54：LEGAL.md 加 GStreamer 一节（不分发、子包清单、可能受专利限制的解码器只在明确安装时装）；doctor 提示里写明专利；DYLD_PRINT_LIBRARIES 实测 glib 只有一份，libintl 两份版本不同、571 个库全是两级命名空间（ADR 0067）：93f4a60
- B53：补丁 0003 把 --in-process-gpu 插在程序名后面（带 ` -- ` 的命令行原来会失效），新探针 tools/cmdline-probe 改前 3 条失败、改后 64/32 位 5 条全过（ADR 0068），随 k6 发布（B72）：4117cf2
- B50e：`keainie steam sync` 给 Windows 版 Steam 装好的游戏建启动器（steam://rungameid，图标取游戏的，反作弊不建，卸载移走），运行 Steam 时每 20 秒自动同步，用户删掉的不重建；新的 VDF 解析器（ADR 0069）：d90031b
- B50e 审查修订：更新中、库没接上时不删启动器，installdir 只接受普通文件夹名，同步加锁（ADR 0070）：da7ecfa；读到写了一半的 manifest 只留不删：a01e1a4
- B58：CI 默认只读，Wine、DXMT 的发布拆成单独有写权限的作业（先核对 sha256），Actions 产物带源码包；action 钉提交哈希、不留凭据；cargo-deny 加 advisories、bans；钉 Rust 1.100.1（ADR 0071）：50c2263；发布前按 CX_SHA256 核对源码包、Gcenx 说法补改：ae0f3f9
- B73：四个 action 升到 node24 的最新版本（checkout v7.0.1、cache v6.1.0、upload-artifact v7.0.2、download-artifact v8.0.2），哈希用 ls-remote 和 API 核对（ADR 0072）：19c7628
- B68：`scripts/bench.sh` 跑冒烟、图形探针和 bgfx-bench，写不含隐私的报告（去隐私有自测，CI 跑）；中英文「硬件测试报告」issue 模板；本机完整跑 4 分 22 秒（ADR 0073）：7cf7828；Windows 写法的短用户名路径也去掉：a1c45ce
- B71：`keainie open` 认出 SafeDisc、SecuROM、StarForce、LaserLock、TAGES 的标记文件（光盘根目录和下一层、exe 旁边），提示可能启动不了，只提示不拒绝、不提绕过；文件名按维基百科和 BinaryObjectScanner 的公开源码核实（ADR 0074）：713e857
- B61：新环境删掉整盘的 Z:，环境外的程序只映射它所在的文件夹（Y: 往前），Z: 改指向运行时的 share/wine（Gecko、Mono 要盘符路径）；冒烟 required 全过，光盘、.vbs、.reg 实测（ADR 0075）：e630e2d；运行时的 share/wine 设成只读（顾问审查）：938a38e；`runtime remove` 先解锁再移到废纸篓、copy_addons 先解锁写完锁回（B79）：52941c8、8f7ceda
- B77 一句话安装＋「应用程序」里的原创图标（ADR 0076）：649f884、48eaf7b；B81 顾问审查的三条收尾（main 包裹防截断、Rosetta 提前提醒、不强行退出正在运行的 Keainie）：52ff3ee。
- B64 `run` 用 `--` 隔开程序的参数（ADR 0078）：3b23d1c。
- B63 的一部分：run、open 的 `--events` 事件行，Keainie.app 和 MCP 不再匹配中文「已启动」（ADR 0079）：5a7e172；用户退出 CS2 后实测：Keainie.app 启动、进度窗口收起、程序结束后自己退出都对。
- B80 全屏（ADR 0080）：9e3b37b。
- 顾问审查 9e3b37b：wineserver 意外退出时独占全屏的游戏卡住、显示器卡在 1 倍；`keainie run` 加看守（ADR 0081）：本轮提交。三种模式实测完；结论是游戏里选「全屏窗口化」，Keainie 不改游戏设置、不打补丁；整块桌面全屏记成 B80b。
- B78 启动设置窗口界面实测（本轮）：窗口显示正常；取消不改设置；改清晰度后点启动，设置写进环境、启动器照常启动，程序看到一半分辨率。修了两处：换清晰度时界面缩放跟着换默认值，「Windows 任务栏」那行字太长被截断。
- B122 盘符用完以后开不了 Mac 路径的程序：源码里早就修好了（B111，2026-12-13，收回指向已删文件夹的盘符），撞上时用的是 12 月 12 日装的旧 Keainie.app。2026-12-21 用现在的源码在测试环境 k7probe 实测：19 个盘符全占着，自动收回一个、说清是哪个，程序照常开。
- B78 启动器两种启动（ADR 0077）：b13cccd；启动设置窗口的图形界面实测、显示帧率（Metal HUD）等用户退出 CS2 后做。以后：B77b 下载预先构建好的 Keainie.app，不用装 Xcode 命令行工具和 Rust
- B103 整套对比 k6 和 Mach9 v0.7.0（用户本人同意下载）：图形平均 0.82 倍，64 位慢、32 位快；结果和没跑的项目在 docs/research/mach9-compare.md，后续是 B110～B112。
- B108 人流统计：11 次运行用到 64 种系统调用，启动要 34 种；跑起来以后前几种占 95%；bgfx 一帧里系统调用不到 1%。docs/research/nt-traffic.md，ADR 0120。
- B109 标准答案机：117 道题、21 种系统调用，标准答案来自 GitHub 的真 Windows（Server 2022、2025）；k6 对 101 道。docs/research/nt-answers.md，ADR 0121。另外 13 种启动要用的调用还没出题：7 种有公开文档，写到哪种补哪种；6 种没有，不算分（ADR 0123）。
- B94 k7 验证并设为默认，B62 去掉用户看得见的 CrossOver 字样：用正式包核对过，速度和 k6 的差别在 1% 以内（ADR 0124）。
