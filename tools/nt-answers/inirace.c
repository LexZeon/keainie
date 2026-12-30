// SPDX-License-Identifier: MIT
// 微软 WritePrivateProfileStringW：几个进程同时往同一份 ini 里存不同的键，一个都不能少；边存边读的也不该读到缺的。
#define UNICODE
#define _UNICODE
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>

enum { WRITERS = 3, KEYS = 60 };
static wchar_t path[MAX_PATH];

static HANDLE run(const wchar_t *what, int n)
{
    wchar_t exe[MAX_PATH], line[MAX_PATH + 40];
    STARTUPINFOW start = {sizeof start};
    PROCESS_INFORMATION made;
    GetModuleFileNameW(NULL, exe, MAX_PATH);
    swprintf(line, MAX_PATH + 40, L"\"%ls\" %ls %d", exe, what, n);
    if (!CreateProcessW(exe, line, NULL, NULL, FALSE, 0, NULL, NULL, &start, &made)) exit(3);
    CloseHandle(made.hThread);
    return made.hProcess;
}

int main(int argc, char **argv)
{
    GetTempPathW(MAX_PATH, path);
    wcscat(path, L"nn-inirace.ini");
    HANDLE go = CreateEventW(NULL, TRUE, FALSE, L"nn-inirace-go"), ready = CreateSemaphoreW(NULL, 0, 10, L"nn-inirace-ready");
    wchar_t key[20], value[60];
    if (argc > 2) {
        int who = atoi(argv[2]), bad = 0;
        ReleaseSemaphore(ready, 1, NULL);
        WaitForSingleObject(go, 20000);
        for (int i = 0; i < KEYS; i++) {
            swprintf(key, 20, L"w%dk%d", who, i);
            if (argv[1][0] == 'w') bad += !WritePrivateProfileStringW(L"S", key, L"a value that is not so short", path);
            else {
                GetPrivateProfileStringW(L"S", L"first", L"none", value, 60, path);
                bad += lstrcmpW(value, L"always here") != 0;
            }
        }
        return bad;
    }
    DeleteFileW(path);
    WritePrivateProfileStringW(L"S", L"first", L"always here", path);
    HANDLE all[WRITERS + 1];
    for (int i = 0; i < WRITERS; i++) all[i] = run(L"write", i);
    all[WRITERS] = run(L"read", 0);
    for (int i = 0; i <= WRITERS; i++) WaitForSingleObject(ready, 20000);
    SetEvent(go);
    WaitForMultipleObjects(WRITERS + 1, all, TRUE, 60000);
    DWORD failed = 0, missed, code;
    for (int i = 0; i < WRITERS; i++) failed += GetExitCodeProcess(all[i], &code) ? code : 1000;
    GetExitCodeProcess(all[WRITERS], &missed);
    int lost = 0;
    for (int who = 0; who < WRITERS; who++)
        for (int i = 0; i < KEYS; i++) {
            swprintf(key, 20, L"w%dk%d", who, i);
            GetPrivateProfileStringW(L"S", key, L"", value, 60, path);
            lost += lstrcmpW(value, L"a value that is not so short") != 0;
        }
    printf("writes that failed=%lu\nkeys lost=%d\nreads that missed=%lu\n", failed, lost, missed);
    DeleteFileW(path);
    return 0;
}
