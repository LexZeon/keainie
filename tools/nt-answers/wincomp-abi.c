/* SPDX-License-Identifier: MIT
 * Learn：CompositorController、DesktopWindowTarget。
 * Wine IDL 缺的方法次序用公开 Windows SDK 的 C 类型量，编号由 wincomp-controller.cpp 另问。
 * 在 Windows 上用 cl /nologo wincomp-abi.c runtimeobject.lib ole32.lib 编。 */
#define COBJMACROS
#define CINTERFACE
#include <windows.h>
#include <windows.ui.composition.core.h>
#include <windows.ui.composition.desktop.h>
#include <stddef.h>
#include <stdio.h>

#define SLOT(type,method) printf(#method " %u\n",(unsigned)(offsetof(type,method)/sizeof(void *)))

int main(void)
{
    typedef __x_ABI_CWindows_CUI_CComposition_CCore_CICompositorControllerVtbl Controller;
    SLOT(Controller,get_Compositor);
    SLOT(Controller,Commit);
    SLOT(Controller,EnsurePreviousCommitCompletedAsync);
    SLOT(Controller,add_CommitNeeded);
    SLOT(Controller,remove_CommitNeeded);
    SLOT(__x_ABI_CWindows_CUI_CComposition_CDesktop_CIDesktopWindowTargetVtbl,get_IsTopmost);
    return 0;
}
