// SPDX-License-Identifier: MIT
// 载入的文件不是 dll：空的、几个字、只有 MZ、头是坏的、截断的，还有根本没有的。照常载入、当数据载入，各答成没成、GetLastError。
#include <windows.h>
#include <stdio.h>

static void put(const char *name, const void *bytes, DWORD size)
{
    HANDLE file = CreateFileA(name, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    DWORD wrote;
    WriteFile(file, bytes, size, &wrote, NULL);
    CloseHandle(file);
}

int main(void)
{
    static BYTE some[0x1000];
    char folder[MAX_PATH], path[MAX_PATH + 20];
    static const char *const names[] = {"empty", "text", "mz", "far", "cut", "badsig", "missing"};
    static const DWORD how[] = {0, DONT_RESOLVE_DLL_REFERENCES, LOAD_LIBRARY_AS_DATAFILE, LOAD_LIBRARY_AS_IMAGE_RESOURCE};
    SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOOPENFILEERRORBOX);
    GetTempPathA(MAX_PATH, folder);
    HANDLE self = CreateFileA(__argv[0], GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
    DWORD got = 0;
    ReadFile(self, some, sizeof(some), &got, NULL);
    CloseHandle(self);
    for (int i = 0; i < 7; i++) {
        BYTE one[0x1000];
        DWORD size = 0;
        memcpy(one, some, sizeof(one));
        switch (i) {
        case 1: memcpy(one, "hello, not a dll\r\n", 18); size = 18; break;
        case 2: size = 2; break;
        case 3: *(DWORD *)(one + 0x3c) = 0x7ffffff0; size = sizeof(one); break;
        case 4: size = 0x180; break;
        case 5: one[*(DWORD *)(one + 0x3c)] = 'X'; size = sizeof(one); break;
        }
        snprintf(path, sizeof(path), "%skeainie-%s.dll", folder, names[i]);
        if (i < 6) put(path, one, size);
        for (int h = 0; h < 4; h++) {
            SetLastError(0);
            HMODULE module = LoadLibraryExA(path, NULL, how[h]);
            printf("NotDll/%s_%lx\t%d %lu\n", names[i], how[h], module != NULL, module ? 0 : GetLastError());
            if (module) FreeLibrary(module);
        }
        DeleteFileA(path);
    }
    return 0;
}
