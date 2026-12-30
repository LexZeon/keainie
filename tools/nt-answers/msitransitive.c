// SPDX-License-Identifier: MIT
// 微软 Component Table、MsiQueryComponentStateW。复用 M10 的包，另问停用后登记怎样变化。
// 只在一次性测试环境里带 --isolated 跑。题目会安装、修复、卸载一个每机器的 x64 包。
#define main original_keep_probe
#include "../milestones/install/keep.c"
#undef main

static void observe(const wchar_t *when)
{
    INSTALLSTATE state = 99;
    UINT code = MsiQueryComponentStateW(PRODUCT_1, NULL, MSIINSTALLCONTEXT_MACHINE,
                                        L"{4E1E4E1E-0000-4D53-8000-000000000041}", &state);
    line(L"  B：答 %u，状态 %d", code, state);
    part(when);
    switched();
}

int main(int argc, char **argv)
{
    if (argc != 2 || strcmp(argv[1], "--isolated")) return 2;
    if (there(APP) || MsiQueryProductStateW(PRODUCT_1) != INSTALLSTATE_UNKNOWN ||
        MsiQueryProductStateW(PRODUCT_2) != INSTALLSTATE_UNKNOWN || !CreateDirectoryW(ROOT, NULL)) return 3;

    package(1, NULL, TRUE);
    MsiSetInternalUI(INSTALLUILEVEL_NONE, NULL);
    install(L"装", 1, L"EMPTY=1 REBOOT=ReallySuppress", NEVER);
    observe(L"装完");
    install(L"停用", 1, L"REINSTALL=ALL REINSTALLMODE=omus REBOOT=ReallySuppress", NEVER);
    observe(L"停用后");
    install(L"补装", 1, L"REINSTALL=ALL REINSTALLMODE=omus EMPTY=1 REBOOT=ReallySuppress", NEVER);
    observe(L"补装后");
    uninstall(L"卸", 1, L"REBOOT=ReallySuppress", NEVER);
    observe(L"卸完");
    remove_tree(ROOT);
    return 0;
}
