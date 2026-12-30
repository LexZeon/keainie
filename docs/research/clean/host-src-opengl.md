# 像素格式与窗口失效

依据为[wgl](../../../tools/nt-answers/wgl.windows-2025.txt)、[small32/wgl.windows-2025.txt](../../../tools/nt-answers/small32/wgl.windows-2025.txt)、[wglGetProcAddress](https://learn.microsoft.com/en-us/windows/win32/api/wingdi/nf-wingdi-wglgetprocaddress)。

## 程序怎样问，应该看到什么

[wgl.c](../../../tools/nt-answers/wgl.c) 的 single 四组设格式成功，无背面。glFlush、glFinish、SwapBuffers、放下上下文后分别看到绘制结果。two 在同窗交替使用两个上下文，逐帧检查可见性。

gone 尚未设格式与关窗后 GetPixelFormat 都回 0、错误 2000。关窗后 WindowFromDC 为 0，SwapBuffers 失败报 6，新建、设当前失败，放下和删除原上下文仍成功。

## 验收

H/opengl.rs:406、467、482、511，[wgl.c](../../../tools/nt-answers/wgl.c) 两种位数。

新增的 [dispatch.c](../../../tools/nt-answers/clean/dispatch.c) 单独查无当前上下文时的扩展入口。其余留给有图形设备的环境。
