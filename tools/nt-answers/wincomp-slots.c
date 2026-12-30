/* SPDX-License-Identifier: MIT
 * Learn：Windows.UI.Composition。用公开 Windows SDK 的 C 类型量槽位，配合 wincomp-more.cpp。 */
#define CINTERFACE
#define COBJMACROS
#include <windows.h>
#include <windows.ui.composition.h>
#include <stdio.h>
#include <stddef.h>
#define TABLE(t) __x_ABI_CWindows_CUI_CComposition_C##t##Vtbl
#define SLOT(t,m) printf(#t "." #m " %zu\n",offsetof(TABLE(t),m)/sizeof(void *))
#define COUNT(t) printf(#t " slots %zu\n",sizeof(TABLE(t))/sizeof(void *))
int main(void)
{
    COUNT(ICompositionDrawingSurface2);
    SLOT(ICompositionDrawingSurface2,get_SizeInt32);
    SLOT(ICompositionDrawingSurface2,Resize);
    COUNT(ICompositionGraphicsDevice2);
    SLOT(ICompositionGraphicsDevice2,CreateDrawingSurface2);
    SLOT(ICompositionGraphicsDevice2,CreateVirtualDrawingSurface);
    COUNT(ICompositor2);
    SLOT(ICompositor2,CreateImplicitAnimationCollection);
    COUNT(ICompositionObject2);
    SLOT(ICompositionObject2,get_ImplicitAnimations);
    SLOT(ICompositionObject2,put_ImplicitAnimations);
    COUNT(ICompositionAnimation2);
    SLOT(ICompositionAnimation2,get_Target);
    SLOT(ICompositionAnimation2,put_Target);
    COUNT(IKeyFrameAnimation);
    SLOT(IKeyFrameAnimation,get_DelayTime); SLOT(IKeyFrameAnimation,put_DelayTime);
    SLOT(IKeyFrameAnimation,get_Duration); SLOT(IKeyFrameAnimation,put_Duration);
    SLOT(IKeyFrameAnimation,get_IterationBehavior); SLOT(IKeyFrameAnimation,put_IterationBehavior);
    SLOT(IKeyFrameAnimation,get_IterationCount); SLOT(IKeyFrameAnimation,put_IterationCount);
    SLOT(IKeyFrameAnimation,get_KeyFrameCount);
    SLOT(IKeyFrameAnimation,get_StopBehavior); SLOT(IKeyFrameAnimation,put_StopBehavior);
    SLOT(IKeyFrameAnimation,InsertExpressionKeyFrame);
    return 0;
}
