/* SPDX-License-Identifier: MIT
 * Learn：Composition native interoperation、IGraphicsEffectD2D1Interop。
 * 用公开桌面 SDK 的 C 方法表量次序，和 WinRT 的表分开问。 */
#define CINTERFACE
#define COBJMACROS
#include <windows.h>
#include <windows.ui.composition.interop.h>
#include <windows.graphics.effects.interop.h>
#include <stddef.h>
#include <stdio.h>

#define SLOT(t,m) printf(#t "." #m " %zu\n",offsetof(t##Vtbl,m)/sizeof(void *))
int main(void)
{
    SLOT(ICompositionDrawingSurfaceInterop,BeginDraw);
    SLOT(ICompositionDrawingSurfaceInterop,EndDraw);
    SLOT(ICompositionDrawingSurfaceInterop,Resize);
    SLOT(ICompositionDrawingSurfaceInterop,Scroll);
    SLOT(ICompositionDrawingSurfaceInterop,ResumeDraw);
    SLOT(ICompositionDrawingSurfaceInterop,SuspendDraw);
    SLOT(ICompositionGraphicsDeviceInterop,GetRenderingDevice);
    SLOT(ICompositionGraphicsDeviceInterop,SetRenderingDevice);
    SLOT(IGraphicsEffectD2D1Interop,GetEffectId);
    SLOT(IGraphicsEffectD2D1Interop,GetNamedPropertyMapping);
    SLOT(IGraphicsEffectD2D1Interop,GetPropertyCount);
    SLOT(IGraphicsEffectD2D1Interop,GetProperty);
    SLOT(IGraphicsEffectD2D1Interop,GetSourceCount);
    SLOT(IGraphicsEffectD2D1Interop,GetSource);
    return 0;
}
