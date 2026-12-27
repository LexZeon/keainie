# 0329 底座按上下文选苹果 OpenGL 或 Mac 版 Mesa

- 日期：2026-12-27
- 状态：已采纳，取代 [0326](0326-vulkan-through-kosmickrisp.md) 的第 3 条
- 相关：[试验和复测](../research/mesagl.md)、B149

## 为什么

苹果的 CGL 给 2.1 兼容版和 4.1 核心版。一个进程可以先拿旧上下文查扩展，随后再要带旧接口的 3.3。
在 Mac 这边用无窗口 EGL，只需一份 x86_64 Mesa，两种位数仍走借来的 opengl32 和同一套窗口规则。

## 决定

1. 照 WGL_ARB_create_context、WGL_ARB_create_context_profile 解释请求，允许给更高的向后兼容版本。优先用 Mesa，只有 3.2～4.1 明写核心掩码的优先用苹果。共享先看源上下文，不能跨驱动共用。缺库时苹果能给的配置和错误码不变。详见下文的续记。
2. 底座专用补丁 0071 把宿主表记在每个上下文句柄里。切换时由借来的代码把表放进线程的 TEB。两张表各有自己的扩展入口，普通绘图不再选一次。
3. 运行时可以省略 Mesa。第一次用到才装入 `lib/keainie/mesa/libEGL.1.dylib`。Zink 直接接上一级的 KosmicKrisp。不给子进程加选项。两种实现共用窗口帧缓冲、图层和拆图层时的 GDI 留图办法。
4. 只手动编，先用真显卡量过再决定是否随正式包发。保留 `KEAINIE_BASE_GL=apple`、`mesa` 做同题对照。

## 代价

KosmicKrisp 要 macOS 26。它没有变换反馈，Mesa 自动探测只到 2.1。给这份构建指定 4.5 和 GLSL 450，
能让程序试较新的着色器，也可能让程序用到驱动没有的功能。不能据此声称通过了 OpenGL 4.5 一致性测试。
每次交帧要等 GPU 写完。实际代价、核心配置和两种位数的显示效果见复测记录。

## 续记（2026-12-27，B149）

维护者在真显卡上测了两种位数共 30 项。去掉随程序放的 GL 库后，有程序先用普通上下文查
GL_VERSION，苹果答 2.1 就不开了，强制 Mesa 可以开。按 Khronos 的
[WGL_ARB_create_context](https://registry.khronos.org/OpenGL/extensions/ARB/WGL_ARB_create_context.txt)，
旧请求不要求返回完全相同的版本。这里给本包能给的最高兼容版 4.5。版本选项用 `4.5`，
不加 `COMPAT`，让 EGL 的核心配置仍能生效。

- 1.x、2.x 和没指定版本的给兼容版。3.0、3.1 仍按原规则解释向前兼容和核心提示，优先用 Mesa。
  3.2 起省略掩码的规范默认值是核心，优先用 Mesa 核心。明写核心且版本在 3.2～4.1 的用 CGL。
  4.2～4.5 走 Mesa。4.6 仍报版本错误。
- 微软的 wglMakeCurrent、wglGetProcAddress、wglShareLists 与 WGL_ARB_make_current_read 把线程、
  DC、像素格式、入口和对象共享分开。补丁 0092 只推迟冷启动时没有属性、没有共享的普通上下文。
  创建先核对格式，绑定仍查占用、绘制和读取 DC，冲出旧上下文，留住 TEB 的当前句柄和两个 DC。
  此时只答驱动固定提供的 WGL 入口和扩展串，交换间隔按绘制窗口记。删除不用碰 EGL。
- 直接调 GL、问 GL 入口或 SwapBuffers 时，先建宿主、绑定、装默认 FBO，走原版的版本查询、
  扩展过滤和 32 位映射设置。共享和拷状态在比较驱动表前先建，首次真正使用仍由绑定线程完成。
  正在创建的当前上下文不能被别的线程删掉，另一线程要共用它就等创建结束。
  `base/gl-thunks.py` 同时处理两种位数的 Unix 入口，直调沿用原来的空槽检查，封装在读 FBO 前查探测表。
  旧 0071 直接给 DC 表，照旧立即建。缺库照旧。两份库都在但设备坏了时，宿主失败可能到首次 GL 才暴露。
- wined3d 的能力探测先用普通上下文查 WGL，再依次尝试 4.4、3.2、1.0。补丁 0093 单独把默认上限
  设为 3.2，从 3.2 起明写核心，苹果答 4.1。保留 MaxVersionGL 和原来的重试，不查调用程序的名字。
- 按苹果 [CAMetalLayer](https://developer.apple.com/documentation/quartzcore/cametallayer) 的
  nextDrawable 约定，空位耗尽仍可阻塞。间隔为零时每个图层由一条工作线程等空位，拿到以后才取最新的
  同尺寸画面，大小变了重取。只留一个待交位置。待交和正在编码的 IOSurface 不能覆盖，已提交的钉页仍等
  Metal 读完才复用。改回同步、拆图层先让线程退出。保留 `KEAINIE_BASE_GL_DIRECT=1` 量原来的同步调用。
  这不去掉 GL 栅栏，也不保证 GPU 过载时程序永不等待。

## 真显卡上（2026-12-27，M2 Max，macOS 27.2.1）

两种位数 40 项全过（`tools/nt-answers/glmesa.py`）。ImHex、WezTerm 去掉旁边自带的 OpenGL，默认规则下都开得了。

| 毫秒 | 苹果 | Mesa |
|---|---:|---:|
| 不等屏幕换一千次画面（以前两边都是 8332） | 85 | 703 |
| 头一个上下文 | 33 | 214 |
| 换矩阵画 20 万次 | 263 | 718 |
| 换 uniform 画 30 万次 | 409 | 979 |
| 10 万个三角形画 100 次 | 49 | 42 |
| D3D9 20 万笔（走 wined3d） | 297 | 418 |

所以 wined3d 留在苹果。Mesa 每画一笔的开销八成在 KosmicKrisp 的 `kk_upload_descriptor_root` 和
`kk_cmd_buffer_flush_push_descriptors`：每笔抄四五 KB 进新分的显存。
