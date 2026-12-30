// SPDX-License-Identifier: MIT
// 据 Process Creation Flags、SetStdHandle 和 Console Handles。两个屏幕样本，
// 四种继承组合。两个原题都从自身起子进程，各自沿用原题协议。
#define main screen
#define run screen_run
#include "../conscreen.c"
#undef run
#undef main
#define main handles
#include "../conhiddenstd.c"
#undef main

int main(int argc, char **argv)
{
    if (argc > 1) {
        if (!strcmp(argv[1], "child")) return screen(argc, argv);
        return handles(argc, argv);
    }
    int a = screen(argc, argv);
    int b = handles(argc, argv);
    return a ? a : b;
}
