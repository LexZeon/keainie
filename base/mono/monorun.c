// SPDX-License-Identifier: LGPL-2.1-or-later
/* 调 Mono 自己的命令行入口（mono_main）：monorun <Mono 的夹> <libmono 的文件名> <给 mono 的参数…>。编的时候带 -municode */
#include <stdio.h>
#include <stdlib.h>
#include <windows.h>

int wmain(int argc, WCHAR **argv)
{
    static WCHAR path[32768];
    static char root[32768], lib[sizeof(root) + 8], etc[sizeof(root) + 8];
    HMODULE mono;
    int (*mono_main)(int, char **);
    void (*set_dirs)(const char *, const char *);
    char **args = calloc(argc + 1, sizeof(*args));
    int i, result;

    if (argc < 4 || !args) return fputs("monorun <Mono 的夹> <libmono 的文件名> <参数…>\n", stderr), 2;
    _snwprintf(path, ARRAYSIZE(path) - 1, L"%ls\\bin\\%ls", argv[1], argv[2]);
    if (!(mono = LoadLibraryExW(path, 0, LOAD_WITH_ALTERED_SEARCH_PATH)))
        return fprintf(stderr, "装不进 %ls：%lu\n", path, GetLastError()), 1;
    mono_main = (void *)GetProcAddress(mono, "mono_main");
    set_dirs = (void *)GetProcAddress(mono, "mono_set_dirs");
    if (!mono_main || !set_dirs) return fputs("这份 libmono 没有要用的入口\n", stderr), 1;
    if (!WideCharToMultiByte(CP_UTF8, 0, argv[1], -1, root, sizeof(root), NULL, NULL)) return 1;
    snprintf(lib, sizeof(lib), "%s\\lib", root);
    snprintf(etc, sizeof(etc), "%s\\etc", root);
    set_dirs(lib, etc);
    args[0] = "mono";
    for (i = 3; i < argc; i++)
    {
        int size = WideCharToMultiByte(CP_UTF8, 0, argv[i], -1, NULL, 0, NULL, NULL);
        if (!size || !(args[i - 2] = malloc(size))) return 1;
        WideCharToMultiByte(CP_UTF8, 0, argv[i], -1, args[i - 2], size, NULL, NULL);
    }
    result = mono_main(argc - 2, args);
    fflush(NULL);
    return result;
}
