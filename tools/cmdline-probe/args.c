/* 参数探针（MIT，Keainie）：只把自己收到的命令行和拆好的参数打印出来，什么都不改，任何环境里都能跑。
 * 用来比较 32 位、64 位程序经不同的路启动时收到的东西是不是一样（B107、ADR 0178）。
 * 用法：keainie run <环境> args-i686.exe [-- 参数…]，看日志里的 cmdline= 那一行。 */
#include <windows.h>
#include <stdio.h>

int wmain(int argc, WCHAR **argv)
{
    wprintf(L"cmdline=[%ls]\n", GetCommandLineW());
    wprintf(L"argc=%d\n", argc);
    for (int i = 0; i < argc; i++)
        wprintf(L"argv[%d]=[%ls]\n", i, argv[i]);
    return 0;
}
