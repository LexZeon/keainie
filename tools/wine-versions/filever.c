/* SPDX-License-Identifier: MIT
 * 文档「VS_FIXEDFILEINFO」「GetFileVersionInfo」「VerQueryValue」：系统自带的每个库，文件属性里写的是几版。
   程序常拿它判「系统够不够新」。只问版本号的头三格（第四格每月更新都变）、几种标志和几串固定的字。 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

static int order(const void *a, const void *b) { return lstrcmpiA(a, b); }

int main(int argc, char **argv) {
    static char names[6000][64]; static char block[65536]; int n = 0; WIN32_FIND_DATAA found; HANDLE h; char dir[MAX_PATH], path[MAX_PATH * 2];
    const char *kind = argc > 1 ? argv[1] : "dll"; char from = argc > 2 ? argv[2][0] : 'a', to = argc > 3 ? argv[3][0] : 'z';
    GetSystemDirectoryA(dir, MAX_PATH); snprintf(path, sizeof path, "%s\\*.%s", dir, kind);
    if ((h = FindFirstFileA(path, &found)) != INVALID_HANDLE_VALUE) do { if (strlen(found.cFileName) < 64 && n < 6000) strcpy(names[n++], CharLowerA(found.cFileName)); } while (FindNextFileA(h, &found));
    qsort(names, n, 64, order);
    for (int i = 0; i < n; i++) {
        DWORD zero, size; VS_FIXEDFILEINFO *v; UINT len;
        if (names[i][0] < from || names[i][0] > to) continue;
        snprintf(path, sizeof path, "%s\\%s", dir, names[i]);
        size = GetFileVersionInfoSizeA(path, &zero);
        if (!size || size > sizeof block || !GetFileVersionInfoA(path, 0, size, block) || !VerQueryValueA(block, "\\", (void **)&v, &len)) { printf("%s 没有\n", names[i]); continue; }
        printf("%s %d.%d.%d %d.%d.%d %lx %lx %lx\n", names[i], HIWORD(v->dwFileVersionMS), LOWORD(v->dwFileVersionMS), HIWORD(v->dwFileVersionLS),
               HIWORD(v->dwProductVersionMS), LOWORD(v->dwProductVersionMS), HIWORD(v->dwProductVersionLS), v->dwFileOS, v->dwFileType, v->dwFileFlags & v->dwFileFlagsMask);
    }
    fflush(stdout); TerminateProcess(GetCurrentProcess(), 0); return 0;
}
