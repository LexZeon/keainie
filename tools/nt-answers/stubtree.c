// SPDX-License-Identifier: MIT
// 微软 Retrieving Device Relations，CM_Get_Parent、CM_Get_Child、CM_Get_Sibling 及 Ex。
// 微软 CM_Get_DevNode_Status、CM_Get_Depth、CM_Enumerate_Classes 及 Ex。
// -lsetupapi -lcfgmgr32。默认只读。STUBTREE_FIXTURE 仅限底座临时 C 盘，布置一棵三节点树。
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <setupapi.h>
#include <cfgmgr32.h>
#include <initguid.h>
#include <devpkey.h>
#include <stdio.h>

int main(void)
{
    HDEVINFO set;
    DEVINST parent, first = 0, second = 0, check;
    SP_DEVINFO_DATA data = {sizeof(data)};
#ifdef STUBTREE_FIXTURE
    static const GUID cls = {0x328f3056,0xeaae,0x4efb,{0xa6,0x5a,0x22,0x19,0x53,0x3d,0x93,0x4b}};
    static const WCHAR root[] = L"ROOT\\TESTTREE\\0000";
    static const WCHAR children[] = L"ROOT\\TESTTREE\\0001\0ROOT\\TESTTREE\\0002\0";
    const WCHAR *names[] = {root, children, children + sizeof(L"ROOT\\TESTTREE\\0001") / sizeof(WCHAR)};
    typedef BOOL (WINAPI *set_prop_fn)(HDEVINFO, PSP_DEVINFO_DATA, const DEVPROPKEY *,
                                      DEVPROPTYPE, const BYTE *, DWORD, DWORD);
    set_prop_fn set_prop = (set_prop_fn)(void *)GetProcAddress(GetModuleHandleW(L"setupapi.dll"),
                                                               "SetupDiSetDevicePropertyW");
    DWORD i, started = DN_STARTED, failed = DN_HAS_PROBLEM, disabled = CM_PROB_DISABLED;
    if (!set_prop) return 6;
    set = SetupDiCreateDeviceInfoList(&cls, NULL);
    if (set == INVALID_HANDLE_VALUE) return 1;
    for (i = 0; i < 3; ++i)
    {
        if (!SetupDiCreateDeviceInfoW(set, names[i], &cls, NULL, NULL, 0, &data) ||
            !SetupDiRegisterDeviceInfo(set, &data, 0, NULL, NULL, NULL)) return 2;
        if (!set_prop(set, &data, &DEVPKEY_Device_DevNodeStatus, DEVPROP_TYPE_UINT32,
                      (BYTE *)(i == 2 ? &failed : &started), sizeof(DWORD), 0)) return 7;
        if (i == 2 && !set_prop(set, &data, &DEVPKEY_Device_ProblemCode, DEVPROP_TYPE_UINT32,
                               (BYTE *)&disabled, sizeof(DWORD), 0)) return 8;
        if (!set_prop(set, &data, i ? &DEVPKEY_Device_Parent : &DEVPKEY_Device_Children,
                i ? DEVPROP_TYPE_STRING : DEVPROP_TYPE_STRING_LIST, (BYTE *)(i ? root : children),
                i ? sizeof(root) : sizeof(children), 0)) return 3;
    }
    if (CM_Locate_DevNodeW(&parent, (WCHAR *)root, 0)) return 4;
#else
    set = SetupDiGetClassDevsW(NULL, NULL, NULL, DIGCF_PRESENT | DIGCF_ALLCLASSES);
    if (set == INVALID_HANDLE_VALUE) return 1;
    for (DWORD i = 0; ; ++i)
    {
        if (!SetupDiEnumDeviceInfo(set, i, &data)) return 2;
        parent = data.DevInst;
        if (!CM_Get_Child(&first, parent, 0) && !CM_Get_Sibling(&second, first, 0)) break;
    }
#endif
    if (CM_Get_Child(&first, parent, 0) || CM_Get_Sibling(&second, first, 0)) return 5;
    printf("tree/distinct %d\n", first != second && parent != first && parent != second);
    printf("tree/parent %d\n", !CM_Get_Parent(&check, first, 0) && check == parent);
    printf("tree/parentEx %d\n", !CM_Get_Parent_Ex(&check, second, 0, NULL) && check == parent);
    printf("tree/childEx %d\n", !CM_Get_Child_Ex(&check, parent, 0, NULL) && check == first);
    printf("tree/siblingEx %d\n", !CM_Get_Sibling_Ex(&check, first, 0, NULL) && check == second);
#ifdef STUBTREE_FIXTURE
    printf("tree/end %d\n", CM_Get_Sibling(&check, second, 0) != CR_SUCCESS);
    printf("tree/leaf %d\n", CM_Get_Child(&check, first, 0) != CR_SUCCESS);
    printf("tree/root %d\n", CM_Get_Parent(&check, parent, 0) != CR_SUCCESS);
    ULONG state = 0, problem = 0;
    printf("tree/started %d\n", !CM_Get_DevNode_Status(&state, &problem, first, 0) && state == DN_STARTED);
    printf("tree/disabled %d\n", !CM_Get_DevNode_Status_Ex(&state, &problem, second, 0, NULL) &&
           (state & DN_HAS_PROBLEM) && problem == CM_PROB_DISABLED);
    printf("tree/missing %d\n", CM_Get_DevNode_Status(&state, &problem, ~0u, 0) != CR_SUCCESS);
    ULONG depth = ~0u;
    printf("tree/depth %d\n", !CM_Get_Depth(&depth, parent, 0) && depth == 0);
    printf("tree/depthEx %d\n", !CM_Get_Depth_Ex(&depth, second, 0, NULL) && depth == 1);
    printf("tree/bad %d\n", CM_Get_Depth(&depth, ~0u, 0) != CR_SUCCESS);
    if (!SetupDiEnumDeviceInfo(set, 0, &data) ||
        !set_prop(set, &data, &DEVPKEY_Device_Parent, DEVPROP_TYPE_STRING,
                  (BYTE *)children, sizeof(L"ROOT\\TESTTREE\\0001"), 0)) return 9;
    printf("tree/cycle %d\n", CM_Get_Depth(&depth, first, 0) != CR_SUCCESS);
#endif
    SetupDiDestroyDeviceInfoList(set);
    return 0;
}
