// SPDX-License-Identifier: MIT
// 装、卸一份大文件各要多久。同卷删旧文件只该改名，不该随大小变慢。
// 只在一次性环境中运行。参数是兆数，默认 400，要三倍的空位。复用 M10 做包的代码。
// MinGW-w64 -O1 -static -lmsi -ladvapi32 -lcabinet -lole32
#define main original_keep_probe
#include "../milestones/install/keep.c"
#undef main
#define SOURCE ROOT L"\\包1"

static ULONGLONG now(void)
{
    LARGE_INTEGER count, second;
    QueryPerformanceCounter(&count);
    QueryPerformanceFrequency(&second);
    return count.QuadPart * 1000 / second.QuadPart;
}

static void big(const wchar_t *path, unsigned megabytes)
{
    static DWORD block[1 << 18];
    DWORD done, seed = 12345;
    HANDLE file = CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    for (unsigned i = 0; i < megabytes; i++) {
        for (unsigned j = 0; j < ARRAYSIZE(block); j++) block[j] = seed = seed * 1664525 + 1013904223;
        WriteFile(file, block, sizeof block, &done, NULL);
    }
    CloseHandle(file);
}

int main(int argc, char **argv)
{
    unsigned megabytes = argc > 1 ? atoi(argv[1]) : 400;
    MSIHANDLE edit;
    ULONGLONG start;
    if (there(APP) || MsiQueryProductStateW(PRODUCT_1) != INSTALLSTATE_UNKNOWN || !CreateDirectoryW(ROOT, NULL)) return 3;
    MsiSetInternalUI(INSTALLUILEVEL_NONE, NULL);
    package(1, NULL, FALSE);
    big(SOURCE L"\\a.txt", megabytes);
    if (MsiOpenDatabaseW(SOURCE L"\\keep.msi", (LPCWSTR)MSIDBOPEN_TRANSACT, &edit)) return 4;
    run(edit, L"UPDATE `File` SET `FileSize` = %u WHERE `File` = 'a.txt'", megabytes << 20);
    if (MsiDatabaseCommit(edit)) return 5;
    MsiCloseHandle(edit);
    start = now();
    CopyFileW(SOURCE L"\\a.txt", ROOT L"\\copy", TRUE);
    printf("copy %llu ms\n", now() - start);
    DeleteFileW(ROOT L"\\copy");
    static const wchar_t *const actions[] = {L"", L" REMOVE=ALL"};
    for (int i = 0; i < 2; i++) {
        wchar_t line[80];
        swprintf(line, ARRAYSIZE(line), L"REBOOT=ReallySuppress%ls", actions[i]);
        start = now();
        UINT code = MsiInstallProductW(SOURCE L"\\keep.msi", line);
        printf("%s code=%u %llu ms\n", i ? "remove" : "install", code, now() - start);
    }
    DeleteFileW(SOURCE L"\\a.txt");
    return 0;
}
