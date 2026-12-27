# 底座按上下文选 Mac 版 Mesa（B149，2026-12-27）

**切表和映射已经走通，显卡上的结果还空着。** 本轮只有给定的未打补丁的 EGL 和 Gallium。
`cx-things/rt/lib` 里没有 KosmicKrisp。没有联网，没有在沙盒外重试。
[ADR 0329](../adr/0329-mesa-gl.md) 记录选择，[上一轮](vulkan.md) 的真机数字只作历史参考。

## 真机怎么跑

手动触发本次代码的 `kosmickrisp` 作业，取构建产物里的 `mesa.tar.gz`。作业没有发布步骤。
在这份工作目录的根目录执行，假定已经把这个压缩包放在根目录。

```sh
tar -xzf mesa.tar.gz -C target-cx
cp -R target-cx/mesa/lib/keainie cx-things/rt/lib/
python3 tools/nt-answers/glmesa.py cx-things/rt target-cx/gpu
```

这里的 `rt/bin` 已经放了新编的 x86_64 底座和 libbase_host.dylib，
`rt/lib/wine/x86_64-unix/opengl32.so` 也换了。原件在 `target-cx/gl/original`。
两种位数的 PE 最后都换回材料里的原件，0071 只改共用的 Unix 那一半。
换个克隆要先用带 0071 的底座 Wine 和本版底座重新拼运行时。

脚本需要两种位数的 MinGW。它设置无窗口模式，在工作夹里建家目录。每项留 `stdout`、`log` 和进程号，
要图的另有 `screen.bmp`。非零退出表示有题没过。建议看这几处。

- 3.3 兼容、4.5 兼容、4.5 核心的实际 `context=`、`profile=` 和 GLSL。130、330、450 画绿心蓝角，glBegin 画红心蓝角。
  台子另查三角形上窄下宽和 197×151 新增区域。只有读回正确仍可能上屏颠倒或行距不对。
- 单线程来回切 32 轮，两条线程用各自的窗口、上下文和同一组缓存的扩展跳板。工作线程不解绑就退出，主线程再接手。
  共享要真的调用另一个上下文编的列表。另查先销毁窗口、先删上下文后 GDI 写读。
- 交换间隔设 0，128×128 先暖一帧，计清屏、glBegin 三角形、SwapBuffers 一千次和结尾 glFinish。
  计时不含首次打开和台子截图，末尾没有等显示器刷新。苹果和 Mesa 要在同一台机器上比较。
  这和上一轮只画不交换的数不能直接比。脚本还核对实际版本，避免缺 Mesa 退回苹果也算过。

## 选择和表

依据 Khronos 的 [WGL_ARB_create_context](https://registry.khronos.org/OpenGL/extensions/ARB/WGL_ARB_create_context.txt)
与 WGL_ARB_create_context_profile、微软的 wglMakeCurrent、wglGetProcAddress 以及苹果的 CGL。
版本与掩码在 `opengl.rs::request` 单测。下面的「试 Mesa」只发生在库随包、且装得起来时。

| 要的 | 默认 | 没有 Mesa |
|---|---|---|
| 普通、1.x 或 2.x | 苹果 2.1 | 同左 |
| 3.0 向前兼容、3.1 向前兼容或明要核心 | 苹果 4.1 核心 | 同左 |
| 3.0 保留旧接口 | 试 Mesa 兼容 | 版本错误 |
| 3.1 其余 | 试 Mesa 兼容 | 苹果 4.1 核心 |
| 3.2 至 4.1 默认或核心 | 苹果 4.1 核心 | 同左 |
| 3.2 至 4.1 兼容 | 试 Mesa 兼容 | 配置错误 |
| 4.2 至 4.5 | 试 Mesa，对应配置 | 版本错误 |

3.2 才有正式的配置掩码。3.1 把显式核心当选择提示，是本项目的偏好。没有按可执行文件、硬件名字分流。
`KEAINIE_BASE_GL=apple|mesa` 供对照，普通创建也受这个开关影响。共享优先级最高，不能满足时答
`ERROR_INVALID_OPERATION`。不声称支持 4.6、变换反馈或全部上下文标志。

CrossOver 26.3.0 的 `opengl_funcs` 第 37 版和 TEB 布局都没改。0071 在创建时用底座空着的
`internal_context` 传入 DC 表，底座换成所选驱动的表。没有这个约定的旧 Unix 库继续用苹果。
句柄各自记表，同一驱动的上下文复用一张。Wine 原有的两种 MakeCurrent 都把句柄的表写进本线程的
`glTable`。查过的扩展在第二张表出现时补一次，后来在查地址时给另一张表补同名入口。
客户得到的是 PE 跳板。普通 gl 调用的 `thunks.c`、`unix_thunks.c` 都没改，仍从 TEB 取一次表，调原来那个槽。
Rust 里另记的当前宿主只供管理上下文、临时借用和帧缓冲操作，没把选驱动的判断插进客户绘图跳板。

照 Wine 的 `wow64_map_buffer`，普通 glMapBuffer 给出高地址时，先在低地址分配空间，
用 mach_vm_remap 把原页映到那里，保留页内偏移。持久映射还另有 Wine 的钉页和 Vulkan 分支，本轮只测普通映射。
没有另写指针截断或搬运。线程退出沿用 0029 的 DLL_THREAD_DETACH。

## 交帧

照 EGL 1.5、EGL_MESA_platform_surfaceless 和 EGL_KHR_no_config_context，两个后端都不给宿主上下文挂窗口。
共用默认 FBO、换大小、单缓冲冲出、跨线程换帧、窗口销毁后的清理和 GDI 留图。仍有原来的限制，
例如两个上下文在同一扇窗口上各有自己的背面。没有另做一种 GDI 叠加。

按 GL_AMD_pinned_memory 把 IOSurface 的页交给缓冲，行距按 IOSurfaceGetBytesPerRow，
用 GL_PIXEL_PACK_BUFFER 做 glReadPixels。支持 GL_MESA_pack_invert 时直接倒行写，否则先由 GPU 翻到另一张 FBO。
重设并恢复行长、跳行、跳像素、对齐和客户的打包缓冲。正常路径没有 CPU 逐行复制。

按 ARB_sync，在写后插栅栏，glClientWaitSync 带冲出位，只有已经完成或等到完成才交给 Metal。
这一步仍同步等待。栅栏失败才用 glFinish 保住页的寿命、放弃该帧。
反过来，Metal 读这些页不会自动通知 Zink。三张轮用，每张留着上一次读取的 MTLCommandBuffer，
写回同一张前等 waitUntilCompleted。销毁后的 GDI 留图仍需 CPU 读。
这些顺序已写进代码，还没在真显卡上验过，也没有测 GPU 等待的代价。

## 构建和体积

按给定构建脚本把 Mesa 钉到 26.3.3。另解源码打 MIT 补丁，找不到 DRM 节点时直接试 Zink，
不把显卡谎报为 CPU。按 Vulkan 的 LoaderDriverInterface 协商 ICD，通过
`@loader_path/../libvulkan_kosmickrisp.dylib` 直接查入口。层数为零，缺的 DebugUtils 入口用对应签名收下。
`patches/mesa/version.h` 仅供这份 Mesa 的 C 编译，给 Mesa 的两个版本选项固定值 4.5COMPAT、450。
没有在宿主进程调用 setenv。KosmicKrisp 缺少变换反馈，版本说法不能补上这项能力。

`base/pack.sh` 第六项是解出来的 `mesa`，第五项没有编好的底座时传空串。
来源进 `share/doc/keainie-base/SOURCE.txt`，许可证进同目录的 `licenses/MESA-LICENSE.rst`。
给定 libEGL.1.dylib 1,112,256 字节、libgallium-26.3.3.dylib 21,436,800 字节，
合计 **22.55 MB**。加上 ADR 0326 记的驱动约 15 MB，估计共增加 **约 38 MB**，均未压缩。
脚本另印实际 MiB。未执行完整打包，未编补丁后的 Mesa，未测旧系统。

## 这次跑到哪

本地只在工作目录中操作。编译带 nice，make 和 Cargo 用四路，Cargo 关增量、dev/test 调试信息，
输出放 `target-cx`。nice 调整优先级被拒绝，命令仍执行，没提权。该目录开始已有约 1.2 GiB，
全量测试链接时一度量到 2,201,776 KiB（含原有缓存，超过 2 GiB），随后按测试日志回收本轮跑完的测试程序。
没有拿别的进程号，也没有动用户的应用或系统安装。

### 编译和映射

在 `target-cx/gl` 里给 `cx-things/wine` 的源码副本打 0071，直接用给的头文件。最初链接缺少
`__wine_init_unix_call` 等符号。材料没有 winebuild、winegcc 和完整构建树，测试用 `support.c` 照
`base/media` 的 MemoryWineUnixFuncs 接起调用，调试信息走标准错误。导出名从 opengl32.spec 取，
NtGdiGetDCDword 用 dlltool 建导入库。没有跳过未解析符号。Mac 侧链接给定的 ntdll.so、win32u.so。
这是本地链接和执行验证，正式包仍要用 scripts/build-wine.sh。

```text
patching file 'dlls/opengl32/unix_wgl.c'
i686.dll:    PE32 executable (DLL) (console) Intel 80386, for MS Windows
x86_64.dll:  PE32+ executable (DLL) (console) x86-64, for MS Windows
opengl32.so: Mach-O 64-bit dynamically linked shared library x86_64
两张表、两个 TEB、两种绑定和缓存的扩展入口都对
```

最后一行来自 [gl-tables.c](../../base/tests/gl-tables.c)，直接编入改过的 unix_wgl.c，连同 unix_thunks.c 和两个替身库一起跑。
Mac 版 Mesa 源码只有一部分，`patch --dry-run -d cx-things/mesa -p1` 输出如下。

```text
patching file 'src/egl/drivers/dri2/platform_surfaceless.c'
patching file 'src/gallium/drivers/zink/zink_screen.c'
```

没有 GPU 时，临时在 EGL 的位置放本地测试库 `target-cx/gl/fake.c` 的产物，只答测试用的接口。
强制 Mesa 后先用材料的两份 PE，再用刚链接的两份 PE 跑 `glnew map`，四次都退出 0。用完移走测试库，恢复原 PE。
两次映射都由测试库返回高地址，写、解映射、再映射后读首尾两处。两种位数的输出节选相同。

```text
fixture profile=2
initial=4.5 (Compatibility Profile) test renderer=fixture
fixture profile=2
context=4.5 (Compatibility Profile) test profile=2 GLSL=fixture
fixture high=1
fixture first=7 last=12345678
fixture high=1
fixture first=7 last=12345678
底座的 OpenGL：Mesa 建不了上屏用的钉住缓冲（128x128）
done
```

### 调用开销

临时题 `target-cx/gl/bench.c` 交替调从原始和打补丁后源码同样编出的 Unix 库。
从 `__wine_unix_call_funcs` 调 glIsTexture，假驱动只答编号的最低位，每轮一千万次，和都是 5000000。
含第一次在内各六轮，中位数为 **39.122 毫秒、39.149 毫秒**。只测跳板，不能据此推断换帧速度。

```text
./before.so 39.357 ms 5000000
./opengl32.so 39.171 ms 5000000
./opengl32.so 39.305 ms 5000000
./before.so 39.211 ms 5000000
./before.so 39.316 ms 5000000
./opengl32.so 39.127 ms 5000000
./opengl32.so 38.870 ms 5000000
./before.so 39.024 ms 5000000
./before.so 38.892 ms 5000000
./opengl32.so 39.288 ms 5000000
./opengl32.so 38.938 ms 5000000
./before.so 39.033 ms 5000000
```

### 检查和没有过的

根目录和 base 的 fmt 通过。根目录、base 的 aarch64 和 x86_64 三份 clippy 都带
`--locked --all-targets -- -D warnings`，通过。shellcheck、actionlint、git diff --check 通过。
两个工作区均跑了 `cargo test -j 4 --all --locked --no-fail-fast`，底座分别指定两种架构。
完整日志在本工作目录的 `target-cx/gl/test-{app,aarch64,x86_64}`。

- 根目录有光盘挂载 1 个、download 9 个、用户缓存路径 1 个失败。
- 底座两边 base-nt 库各 949 个过，base-pe 各 5 个过。base-host 库两边都有 watch 31、net 27、
  adapters 3、cocoa::pasteboard 2、calls::system 1、times 1 个失败。x86_64 另有 peer 14 个。
  集成测试两边各有 adapters、mac_window 失败。有权限拒绝，也有断言失败，没认定全是沙盒造成的。
- 全量以后加了直接倒行和解绑出错处理，重跑了两边的 clippy 和 OpenGL、surfaces、offscreen 单测。
  无设备会提前返回的测试也计入通过数。

```text
nice: setpriority: Operation not permitted
test result: FAILED. 156 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.54s
test result: FAILED. 162 passed; 10 failed; 3 ignored; 0 measured; 0 filtered out; finished in 1.67s
test result: FAILED. 463 passed; 65 failed; 4 ignored; 0 measured; 0 filtered out; finished in 18.16s
test result: FAILED. 515 passed; 79 failed; 5 ignored; 0 measured; 0 filtered out; finished in 20.95s
called `Result::unwrap()` on an `Err` value: Os { code: 1, kind: PermissionDenied, message: "Operation not permitted" }
assertion `left == right` failed: 建不了 Cocoa 窗口
test result: ok. 10 passed; 0 failed; 0 ignored; 0 measured; 522 filtered out; finished in 0.06s
test result: ok. 10 passed; 0 failed; 0 ignored; 0 measured; 589 filtered out; finished in 0.06s
```

最后没有放测试库，实际跑 `python3 tools/nt-answers/glmesa.py cx-things/rt target-cx/g`，退出 1。
两种位数都没建成初始上下文，所有绘图项均标没过，没有帧时间。日志节选如下。

```text
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
底座的 OpenGL：建不了 Legacy 的上下文：CGL 错误 10017
initial error=8341
x86_64 130 没过
i686 mesa 连换一千次 没过
```

## 留给真 Windows

同一像素格式下，先建普通上下文，分别要 3.0、3.1 不带配置、3.1 显式核心、3.2 默认和 4.5 兼容，
各自报的版本、配置和扩展是什么？两种位数里，跨不相容实现调用 wglShareLists 和创建时给共享句柄，
各自失败后立刻读 GetLastError 得到什么？尤其是单独的 wglShareLists 错误码还缺真 Windows 对照。
