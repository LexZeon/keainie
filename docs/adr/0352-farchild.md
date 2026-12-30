# 0352 子窗口可以由另一个进程创建

- 日期：2026-12-27
- 状态：试做（B176）。已有 Windows Server 2025 答案，底座双进程、真窗口和完整 DXMT 待验，见[记录](../research/farchild.md)。

## 依据

微软 [Window Features](https://learn.microsoft.com/windows/win32/winmsg/window-features)、
[SetParent](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-setparent)、
[GetWindow](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getwindow)、
[EnumChildWindows](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-enumchildwindows)、
[WM_PARENTNOTIFY](https://learn.microsoft.com/windows/win32/inputmsg/wm-parentnotify)、
[DestroyWindow](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-destroywindow)。
窗口过程归创建它的线程，子窗口的位置、可见区域和次序要看父窗口和兄弟。
同进程的先后见 Window/enum_child、Window/layout_parent_moved 和 childview.c（B147）。
跨进程的消息顺序和输入队列见 [farchild](../../tools/nt-answers/farchild/windows-2025.txt)。

微软 [IDXGIFactory::CreateSwapChain](https://learn.microsoft.com/windows/win32/api/dxgi/nf-dxgi-idxgifactory-createswapchain)
接收窗口句柄。[farswap](../../tools/nt-answers/farswap/windows-2025.txt) 的四种 SwapEffect 都建成了，改大小后后备缓冲跟着变。
苹果公开的 IOSurfaceCreateMachPort、IOSurfaceLookupFromMachPort 和 Metal 允许另一个进程拿到同一张图。

## 决定

1. 每个进程仍只改自己的窗口。共享桌面上已有父句柄、矩形、样式、次序和线程。
   在记句柄代数的同一个字里记外进程直接孩子数。挂上时核对代数再加，拆下时减，槽位换代时清。
   本地父窗口这个数为零就只看本地的子窗口表。有外来的孩子才把这一层各进程的牌按 Z 序合起来。
   这只是查询提示，能否使用一扇窗口还要看整只句柄和进程是否在。
2. 读树用共享牌。改位置、销毁子树和转交鼠标用 peer，收件时重新核对关系。
   父窗口通知走现有的跨进程 SendMessage。不能把窗口过程、NSView 或贴图的地址传过去。
3. farchild 的三行 pixels 要按落笔的先后裁剪。同一比例的 GDI 把改过的可见部分写进父画布，台子不再盖第二遍。
   不同比例仍走原来的合成。farswap 里画图的进程在对方的窗口上取色，取到对方的画布后还要叠上自己已经呈现的贴图。
4. 真窗口由顶层窗口的进程在原 Mac 窗口内建 Panel，沿用 B147 的摆放和遮罩。
   画图一边从 GDI 画布或 Metal 的呈现回调拷出一张新的 BGRA8 IOSurface。
   双方通过环境里的 peer 连接约定随机名字，用 NSMachBootstrapServer 和 NSMachPort 接头，
   只交这张图的 Mach 发送权。收件方核对尺寸、行宽、平面、像素格式、分配大小再建贴图。
   队列满了丢帧。连接断了、窗口没了或顶层换了进程，收件端撤掉 Panel。
5. 底座 user32 的 0470 给 DXMT 0014 一个只在这套底座上有的导出。它复用 IsWindow 核对句柄。
   DXMT 保留目标 HWND，由 macdrv 找顶层的进程。缺导出时仍拒绝外进程 HWND。
   取得视图失败就返回错误，避免结束整个进程。
6. farchild 的 focus、detach-input 和 attach-input 在两个进程间只核对焦点和活动窗口。
   两边各记父子句柄、线程、连接次数。取出记录就放锁，随后才向对方发送，窗口过程留在窗口所属线程。
   两边断开后各留自己窗口的状态。孩子挂到不同感知的父窗口时，按 dpi/hang 重设进程默认感知和孩子的感知。
7. close 有 DESTROY、NCDESTROY 两步，kill-parent 只有 NCDESTROY。只在有跨进程父子时，取消息检查对方的牌，
   阻塞取消息每次至多睡 20 毫秒，进程退出由这边的窗口线程收尾。这个间隔是检查策略，Windows 没有规定。

## 代价和边界

没有外来孩子时不启动收图线程、不注册端口、不为建窗发新请求。普通建窗的测量范围见记录。
第一次实现按帧拷贝，接收端空闲时至多等 100 毫秒再看位置和连接。还没量过真机的延迟和显存。
画图进程异常退出可能留下非零计数，查询会跳过死进程，直到父窗口换代都可能多查共享表。
两边都要用新版底座。多进程串接、捕获、混合比例、特殊形状和突然退出时的真实调度还要验。
