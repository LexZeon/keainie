# 底座接 KosmicKrisp，再试 Zink（B149，2026-12-27）

## 合进来以后，在真显卡上（2026-12-27）

下面几节是在看不见显卡的沙盒里写的，这一节是在这台 M2 Max、macOS 27.2.1 上跑的，以这一节为准。

| 跑的 | 结果 |
|---|---|
| `vktri.exe` 两种位数 | 139 个扩展；三角形中间绿、角上黑，读回来和窗口里看到的都对；32 位映射的内存在低 4 GB；建实例到销毁约 0.4 毫秒 |
| PPSSPP 2.0.2，后端 Vulkan | 开到主菜单，画面对，关得掉 |
| `glnew.exe` 走 Zink，两种位数 | 3.3 带兼容配置；`#version 130`、`330`、老的 glBegin 都画对 |
| ImHex 1.38、WezTerm 20240203，走 Zink | 都开得了，画面对。WezTerm 要先拿掉自带的 conpty.dll（B152） |
| 小画面一千帧 | 苹果的 OpenGL 4.3 到 6.2 毫秒，Zink 12.0（32 位）、26.1（64 位） |

从沙盒里跑不出、到真显卡上才照出来的三处，都不是哪款软件的事：

- **调试扩展总要叫得到**：Zink 不查有没有就叫 `vkSetDebugUtilsObjectNameEXT`。Windows 上这两个调试扩展由装载器自己带着，
  驱动没有也叫得到。底座一律报有，名字、标签收下不用，回调收下不叫（没有校验层，没有话可说）。
- **客户区是 0 的窗口也拿来建交换链**：GLFW 问 OpenGL 有什么时开一扇 1×1 连标题栏的窗口。0 高的 Metal 贴图会让整个进程没了，撑到 1。
- **Zink 只报 2.1**：KosmicKrisp 没有变换反馈，Zink 就不肯报 3.0 以上。着色器这些它都做得到，让它照 3.3 报。真用变换反馈的软件会画错，还没碰到。

**两种位数都建成了 Vulkan 实例，沙盒里没有枚举到物理设备。** 这台机器上的 ImHex 已经走到 Zink 选设备，仍然打不开。
建议保留苹果 OpenGL 作为默认。还没有真显卡上的三角形、着色器、上屏、截图和旧程序性能数据。

## 这次跑到哪

全程 `KEAINIE_BASE_HEADLESS=1`，底座是 x86_64 的 dev 构建，运行时用给的 `cx-things/rt`。探针分别用
x86_64 和 i686 的 MinGW 编。两种位数用同一份 x86_64 的 `winevulkan.so` 和 KosmicKrisp（Mesa 26.3.3）。

| 路径 | 实测 |
|---|---|
| 缺驱动，两个 `vktri.exe` | 都只报一次不给表，枚举 0 个扩展，建实例返回 −3，进程退出 1 |
| 真实驱动，两个 `vktri.exe` | 都建成实例，11 个扩展里看得到 Win32，看不到 Metal。0 个设备，退出 1 |
| 两个 `glnew.exe`，程序旁放 Mesa | 都装到旁边的 DLL，走到 Zink 选设备，选不到，退出 1 |
| 64 位 `imhex-gui.exe`，临时副本旁放 Mesa | Zink 同样选不到设备。台子看到错误框，送回车后退出 1 |
| 临时测试驱动，两个 `vktri.exe device` | 都拿到设备和队列，空提交、等空闲、建缓冲、分配、绑定、映射、写入、解除映射、销毁成功，退出 0 |

### 真驱动和缺驱动

两种位数的 `vktri` 输出相同。没有驱动时，底座的提示里把运行时以前的路径省去。

```text
底座的 Vulkan：用不了 …/rt/lib/keainie/libvulkan_kosmickrisp.dylib，不给驱动表
instance extensions=0 win32=0 metal=0
CreateInstance(&ci, NULL, &instance) = -3
```

装上给的驱动后，两种位数都是

```text
instance extensions=11 win32=1 metal=0
instance ok
devices=0
```

`glnew` 里 `GetModuleFileNameA` 问到的结尾分别是 `x86_64\OPENGL32.dll`、`i686\OPENGL32.DLL`，
`getenv("GALLIUM_DRIVER")` 答 `zink`。两个探针都报

```text
pixel format error=203
MESA: error: ZINK: failed to choose pdev
```

ImHex 的标准错误和台子的 `windows` 节选

```text
MESA: error: ZINK: failed to choose pdev
window 60022 761 441 398 198 1 [#32770] Error
window 450020 0 0 136 39 0 [GLFW3 Helper] GLFW message window
```

### 没有显卡也能核对的接口

在这个工作目录的 `target-cx/b149` 里临时编了一个只答接口的 x86_64 动态库（`fake.c`），让同样的 PE、Wine 和底座走到设备和映射。
它给一个测试设备，故意报三种共享扩展。客户看到的三个都是 0。64 位的映射来自测试库自己的高地址，答 `map ok low=0`。
32 位给底座报能指定位置和保留地址，要求 65536 字节对齐。下面最后一行是地址除以 65536 的余数。

```text
gpu=test-only extensions=2 win32 memory=0 semaphore=0 fence=0
device queue ok
map ok low=1
fake device VK_EXT_map_memory_placed
fake device VK_KHR_map_memory2
fake placed alignment=0
```

换成不报这两个扩展、只给高地址的测试库（`high.c`），用带窗口扩展的普通题再跑。
测试库看到了换过的名字。32 位得到 `VK_ERROR_MEMORY_MAP_FAILED`，没有截断指针。

```text
fake instance VK_KHR_surface
fake instance VK_EXT_metal_surface
底座的 Vulkan：32 位缺 VK_EXT_map_memory_placed 或 VK_KHR_map_memory2，只能用驱动给的低地址
fake device VK_KHR_swapchain
底座的 Vulkan：映射超出低 4 GB，不能交给 32 位程序
MapMemory(device, memory, 0, VK_WHOLE_SIZE, 0, &data) = -5
```

测试库没画图。低地址测试查到传过去的地址、对齐和解除映射时的标志，没验证 Metal 的内存真的映到那里。
测完恢复 KosmicKrisp，和材料里的原件用 `cmp` 比过。

## 接口和边界

- 照 [LoaderDriverInterface.md](https://github.com/KhronosGroup/Vulkan-Loader/blob/main/docs/LoaderDriverInterface.md)
  和本仓库 `tools/kosmickrisp-shim/shim.c` 的入口约定，第一次要表才从 `lib/wine/x86_64-windows` 往上找
  `lib/keainie/libvulkan_kosmickrisp.dylib`。`dlopen` 用 `RTLD_NOW | RTLD_LOCAL | RTLD_FIRST`，
  用 `vk_icdNegotiateLoaderICDInterfaceVersion` 协商、`vk_icdGetInstanceProcAddr` 查函数。
  没给底座加 Metal 4 的链接依赖。缺库、缺符号、协商失败都答空。没有在 macOS 26 之前的系统上试过。
- 只按 CrossOver 26.3.0 `include/wine/vulkan_driver.h`、`include/wine/vulkan.h`、`dlls/winevulkan` 和
  `dlls/win32u/vulkan.c` 的接口排表。第 47 版共 55 项，实例、设备另有 78 和 606 项供 Wine 直接调。
  把名字和材料逐项比过，实例和设备的函数次序、22 和 358 个扩展位的次序一致。
  PE 分配客户对象，底座把宿主对象地址填进第二格。可派发句柄和内存、栅栏这类句柄的换法不同。调驱动、问窗口前先放锁。
  调试回调和跨进程 Win32 共享没有开放。跨进程六个入口答 `VK_ERROR_EXTENSION_NOT_PRESENT`。
- 按 Vulkan 的 `VK_KHR_win32_surface`、`VK_EXT_metal_surface` 和 `VK_KHR_swapchain`，给客户报 Win32，
  建实例时换成 Metal。`CAMetalLayer` 走 `macdrv`，顶层和子窗口的遮挡沿用 `childview.c` 那套。
  无窗口用 `cocoa/offscreen.rs` 的图层，设 `drawableSize` 和 `framebufferOnly=false`，台子读最后一次
  `nextDrawable` 给的贴图。交换链有可能提前拿下一张，台子是否正好读到已提交那张还要拿真图核对。
- 按 `VK_EXT_map_memory_placed`，32 位还要 `VK_KHR_map_memory2`、`memoryMapPlaced`、
  `memoryUnmapReserve` 和有效的对齐数。用底座的 `Space` 从低 4 GB 划地方，映射整个分配后再加偏移。
  不具备这些条件就查普通映射的整个范围。这里没量到真驱动报什么，也没做用外部宿主内存代替的办法。
- 真实设备创建、非空提交、交换链、上屏、遮挡、窗口改大小和销毁时序都待验证。没有覆盖所有扩展的 `pNext` 链、
  多设备组、调试对象反查和跨进程共享。没有把第三方库或安装步骤加进发布包。

## 初始化花了多久

直接调 x86_64 ICD 的小程序在本次工作目录 `target-cx/b149/native.c`。
Windows 端用 `vktri init`。都先跑一次，再量 100 次建实例、枚举物理设备数、销毁，除以 100。
每轮按表中从上往下的次序各开一次进程。单位是微秒，五轮都没有设备。

| 路径 | 五轮 | 中位数 |
|---|---|---:|
| 直接调 ICD | 10.31、10.03、10.27、10.32、10.83 | 10.31 |
| 底座 + Wine，64 位 | 23.41、24.42、25.44、25.24、25.16 | 25.16 |
| 底座 + Wine，32 位 | 24.67、23.64、24.60、24.00、24.76 | 24.60 |

两条 Windows 路径的中位数分别多 14.85 和 14.29 微秒。这里合计了装载器、Wine 的两半、底座填表和换句柄的开销，
分不开各层，也不含第一次加载动态库、建真实设备、Zink 编译着色器或画一帧的时间。

## 在能拿到显卡的 Mac 上复测

在仓库根目录运行。这个工作目录的 `cx-things/rt/bin` 已放入新编的底座，`lib/keainie` 已放入给的驱动。
`cx-things` 的材料不进仓库。换一份运行时再测时，用同样的两个底座文件和驱动，别把测试库当成驱动。

```sh
python3 tools/nt-answers/vulkan.py cx-things target-cx/b149-gpu
```

脚本需要两种位数的 MinGW。自动编两道题，给底座指定工作目录里的 `KEAINIE_HOME`，开无窗口模式。
每一项都打印自己的目录，里面 `log` 是标准错误，`out` 是台子答的，`screen.bmp` 是放上去以后的图。
有一项失败整批退出 1，其余项照跑。本次实跑脚本退出 1。真机要看以下几处。

- [vktri.c](../../tools/nt-answers/vktri.c) 先做 `init`，再查一帧。交换链要能当传输源。
  命令缓冲画一个绿三角，拷中间和角上的两个像素进主机可见的缓冲，等队列做完再核对。
  预期 `center=00ff00ff corner=000000ff ok` 和 `present ok`。32 位还要 `map ok low=1`。
  [复测脚本](../../tools/nt-answers/vulkan.py) 在收到上屏消息后叫台子截图，另查 `00ff00 000000`。
- [glnew.c](../../tools/nt-answers/glnew.c) 按 WGL_ARB_create_context_profile 明要 3.3 兼容版，打印实际版本、配置和渲染器。
  两套 GLSL 都编顶点、片元、链接、画、读回，要 `130` 和 `330` 两行都是绿心蓝角。
  关着色器以后用 `glBegin` 再画，红心蓝角，台子也要读到 `ff0000 0000ff`。
  3.3 兼容题通过仍要看实际 `context=` 才知道有没有 4.x。
- 如果设备正常但上屏失败，先看 `surface=` 一行的格式、大小和 `usage`，再比较读回和台子的值。
  只读回成功不能说明窗口画面正确。另要在带遮挡的子窗口里画，移动、缩放、隐藏、换父窗口，再和
  [childview.c](../../tools/nt-answers/childview.c) 的可见区域比。

需要从源码重建时，在这份测试用的 `rt` 上执行

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_HOME="$PWD/target-cx/b149-gpu/home"
mkdir -p "$KEAINIE_HOME" cx-things/rt/lib/keainie
(cd base && nice cargo build --locked -j 4 --target x86_64-apple-darwin -p base-host)
cp target-cx/x86_64-apple-darwin/debug/keainie-base target-cx/x86_64-apple-darwin/debug/libbase_host.dylib cx-things/rt/bin/
cp cx-things/kk/x86_64/lib/libvulkan_kosmickrisp.dylib cx-things/rt/lib/keainie/
```

## 选哪份 OpenGL

底座默认不给 Windows 程序 Mac 的环境变量。只在这次启动设 `KEAINIE_BASE_ZINK=1` 时，给 Windows 初始环境加
`WINEDLLOVERRIDES=opengl32=n` 和 `GALLIUM_DRIVER=zink`。不改登记项，不替换运行时里的 DLL。
按程序位数从 `gl-x86_64/bin` 或 `gl-i686/bin` 取 `opengl32.dll`、`libgallium_wgl.dll`、`libz-1.dll` 三个，
放在程序的测试副本旁。**只去掉开关不能保证退回来**。没设开关、DLL 还在旁边的对照，实际仍然加载旁边的 Mesa。
要回到原来的路径就用没放这三份文件的原目录。

下面在空的测试目录里试这份材料里的 64 位程序。问台子要图前可以按加载速度改等待时间。

```sh
rt="$PWD/cx-things/rt"
trial=$(mktemp -d "$PWD/target-cx/imhex.XXXXXX")
cp -cR cx-things/imhex "$trial/app"
cp -n cx-things/gl-x86_64/bin/*.dll "$trial/app/"
mkdir "$trial/home" "$trial/stage"
printf 'wait 6000\nwindows\nshot %s/imhex.bmp\nwait 1000\nquit\n' "$trial" > "$trial/stage/in"
KEAINIE_BASE_HEADLESS=1 KEAINIE_HOME="$trial/home" KEAINIE_BASE_STAGE="$trial/stage" \
  KEAINIE_BASE_ZINK=1 "$rt/bin/keainie-base" --ntdll-start \
  "$rt/lib/wine/x86_64-windows/ntdll.dll" "$trial/app/imhex-gui.exe"
cat "$trial/stage/out"
```

老程序的对照用 `glnew old`，脚本两种位数都做。不开 3.3，只用原来的上下文，固定 128×128，
先查颜色，再量连续清画面、`glBegin` 画三角 1000 次到 `glFinish` 的时间，不含换画面。
分别看 `renderer`、`1000 frames ms` 和台子的图。这里系统版两种位数都报
`initial context error=8341`、`底座的 OpenGL：建不了 Legacy 的上下文：CGL 错误 10017`，Mesa 选不到设备。
所以还不能判断老程序变快还是变慢。换默认以前还要在同一台机器交替测两条路径的首次启动和持续上屏，
跑过两种位数的 `wgl.c`，特别看单缓冲、上下文换线程、删掉以后留下的画面。没 Metal 4 的系统还需要原来的路。

## 检查

`base/` 里 `nice cargo fmt --all --check` 退出 0。`nice cargo clippy --locked -j 4 --all-targets --target <架构>-apple-darwin -- -D warnings`
两边都过。`--test unix_libraries` 两边都是 2 项通过。没放驱动时单跑 `vulkan:: opengl:: cocoa::offscreen:: cocoa::surfaces::`，
两个测试因为没有 Metal 设备提前返回，计入通过数。按 aarch64、x86_64 的次序摘录。

```text
没有显卡，跳过
没有显卡，跳过
test result: ok. 13 passed; 0 failed; 0 ignored; 0 measured; 509 filtered out; finished in 0.06s
test result: ok. 13 passed; 0 failed; 0 ignored; 0 measured; 561 filtered out; finished in 0.06s
```

无驱动全量库单测是在加最后一条提交测试前跑的。`base-nt` 两边各 946 过，`base-pe` 各 5 过。
`base-host` 没全过，原测试没删、没改底。两边失败的模块有 adapters 3、calls::system 1、
cocoa::pasteboard 2、net 27、times 1、watch 31，x86_64 另有 peer 14。
没有在沙盒外重试，也没有拿同一沙盒下旧版的全量结果对照，不能断定这些失败全部来自沙盒。
日志在这次工作目录 `target-cx/b149/tests-{aarch64,x86_64}`。

```text
test result: FAILED. 452 passed; 65 failed; 4 ignored; 0 measured; 0 filtered out; finished in 16.54s
test result: FAILED. 489 passed; 79 failed; 5 ignored; 0 measured; 0 filtered out; finished in 19.48s
called `Result::unwrap()` on an `Err` value: Os { code: 1, kind: PermissionDenied, message: "Operation not permitted" }
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
```

`nice` 调优先级被拦，后面的命令仍执行。没有提权。`small.txt` 里链接 `-lopengl32` 的两条都是 `wgl.c`。
按 `small.sh` 同样的编法和逐行计数办法单独跑完这两条，允许等没有画面的题自己做完，没跑别的小题。
旧底座用材料里原有的一对文件，新底座从这份源码编，两次都没放驱动，两个位数各输出 51 行，各有 13 行和真 Windows 一致，没达到有显卡时的 51 行底。
去掉回车后按原顺序比较新旧输出。

```text
x86_64 diff=0
i686 diff=0
```

## 要问真 Windows 的问题

1. 同一块显卡、同一份驱动下，`glnew` 默认上下文给什么版本，明要 3.3 兼容后给什么版本？两种位数的
   `130`、`330`、`glBegin` 各读到什么？用 Windows 自带的 OpenGL 装载器跑，旁边不放 Mesa。
2. `vktri` 在真 Windows 上的 `surface`、`usage`、两点读回和上屏结果是什么？同一张交换链建好后，
   把客户区变大、缩到零、恢复或销毁，下一次查询尺寸、取图和上屏分别答什么？后半题要另加改窗口的步骤。
3. Vulkan 画在子窗口上时，兄弟遮挡、带 `WS_CLIPCHILDREN` 的父窗口和换父窗口后各露出哪些像素？
   目前沿用已有的窗口裁剪答案，还没有 Vulkan 专门的实测。
