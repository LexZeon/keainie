// SPDX-License-Identifier: MIT
// 据 LVN_BEGINLABELEDIT、LVN_ENDLABELEDIT 和 LVM_GETEDITCONTROL。销毁编辑框或列表
// 可能中断调用，每个组合由命令文件单独启动。三位依次是动作、A/W、拒绝/接受。
#define main combined
#include "../labelagain.c"
#undef main

int main(int argc, char **argv)
{
    if (argc != 2 || strlen(argv[1]) != 3 || argv[1][0] < '0' || argv[1][0] > '3'
        || !strchr("01", argv[1][1]) || !strchr("01", argv[1][2])) return 1;
    action = (enum action)(argv[1][0] - '0');
    allow_edit = argv[1][2] - '0';
    INITCOMMONCONTROLSEX controls = { sizeof controls, ICC_LISTVIEW_CLASSES };
    WNDCLASSW cls = {0};
    cls.lpfnWndProc = host;
    cls.hInstance = GetModuleHandleW(NULL);
    cls.lpszClassName = L"LabelAgain";
    if (!InitCommonControlsEx(&controls) || !RegisterClassW(&cls)) return 2;
    HWND parent = CreateWindowW(cls.lpszClassName, L"", WS_POPUP | WS_VISIBLE, 0, 0, 320, 240,
                                NULL, NULL, cls.hInstance, NULL);
    if (!parent) return 2;
    int result = probe(parent, argv[1][1] - '0');
    DestroyWindow(parent);
    return result;
}
