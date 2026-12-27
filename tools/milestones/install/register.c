// SPDX-License-Identifier: MIT
// 几个进程同时登记「重启以后再换」（MoveFileEx 带 MOVEFILE_DELAY_UNTIL_REBOOT）：给 M10-install.sh 用（ADR 0321）。
//
//   register.exe race <几件> <程序…>  开这几个程序（两种位数的自己），一起放开，各登记这么多个 dll：先删旧的，再把新的挪过去。
//                                     都完了说单子上几笔、答失败的几笔、一共该有几笔
//   register.exe one <号> <几件>      上面开的那几个
//   register.exe look <几个> <几件>   重启以后：几个 dll 是新的、还是旧的、没了
//   register.exe hold <几秒>          拿着登记用的那把锁不放
//
// 真的 Server 2025 上（2026-12-25 问的）：两个进程各二百个，八百笔一笔不少；四个、八个进程抢时有的答失败（ERROR_MORE_DATA），
// 答了成功的一笔不丢。
#include <stdio.h>
#include <stdlib.h>
#include <windows.h>

#define ROOT L"C:\\捏捏登记"

static void name(wchar_t *path, int who, int at, const wchar_t *kind) { swprintf(path, MAX_PATH, ROOT L"\\%d-%d.%ls", who, at, kind); }

static void put(const wchar_t *path, const char *text)
{
    DWORD done;
    HANDLE file = CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    WriteFile(file, text, 3, &done, NULL);
    CloseHandle(file);
}

/// 单子上几笔：一笔两个名字，第二个空着的是删
static int listed(void)
{
    HKEY key;
    DWORD size = 0;
    int names = 0;
    RegOpenKeyExW(HKEY_LOCAL_MACHINE, L"SYSTEM\\CurrentControlSet\\Control\\Session Manager", 0, KEY_READ | KEY_WOW64_64KEY, &key);
    if (RegQueryValueExW(key, L"PendingFileRenameOperations", NULL, NULL, NULL, &size)) return 0;
    wchar_t *list = calloc(size + 4, 1);
    RegQueryValueExW(key, L"PendingFileRenameOperations", NULL, NULL, (BYTE *)list, &size);
    for (DWORD i = 0; i + 1 < size / 2; i++) names += !list[i]; // 最后一个 0 是整张的结尾
    return names / 2;
}

int wmain(int argc, wchar_t **argv)
{
    if (argc < 3) return 1;
    if (!wcscmp(argv[1], L"race")) {
        HANDLE go = CreateEventW(NULL, TRUE, FALSE, L"nie-register"), child[32];
        int count = _wtoi(argv[2]), all = argc - 3, failed = 0;
        for (int i = 0; i < all; i++) {
            wchar_t line[MAX_PATH + 50], path[MAX_PATH];
            STARTUPINFOW start = { sizeof start };
            PROCESS_INFORMATION process;
            CreateDirectoryW(ROOT, NULL);
            for (int at = 0; at < count; at++) name(path, i, at, L"dll"), put(path, "old"), name(path, i, at, L"new"), put(path, "new");
            swprintf(line, MAX_PATH + 50, L"\"%ls\" one %d %d", argv[3 + i], i, count);
            if (!CreateProcessW(argv[3 + i], line, NULL, NULL, FALSE, 0, NULL, NULL, &start, &process)) return 2;
            child[i] = process.hProcess;
        }
        Sleep(500);
        SetEvent(go);
        for (int i = 0; i < all; i++) {
            DWORD code;
            WaitForSingleObject(child[i], INFINITE);
            GetExitCodeProcess(child[i], &code);
            failed += code;
        }
        printf("单子上 %d 笔，答失败 %d 笔，一共 %d 笔\n", listed(), failed, all * count * 2);
    } else if (!wcscmp(argv[1], L"one")) {
        int who = _wtoi(argv[2]), count = _wtoi(argv[3]), failed = 0;
        wchar_t old[MAX_PATH], new[MAX_PATH];
        HANDLE go = OpenEventW(SYNCHRONIZE, FALSE, L"nie-register");
        if (go) WaitForSingleObject(go, 10000);
        for (int at = 0; at < count; at++) {
            name(old, who, at, L"dll");
            name(new, who, at, L"new");
            failed += !MoveFileExW(old, NULL, MOVEFILE_DELAY_UNTIL_REBOOT);
            SetLastError(0);
            if (!MoveFileExW(new, old, MOVEFILE_DELAY_UNTIL_REBOOT)) failed++, printf("失败 %lu\n", GetLastError());
        }
        return failed;
    } else if (!wcscmp(argv[1], L"look")) {
        int all = _wtoi(argv[2]), count = _wtoi(argv[3]), new = 0, old = 0, gone = 0;
        for (int i = 0; i < all * count; i++) {
            wchar_t path[MAX_PATH];
            char text[4] = "";
            DWORD done;
            name(path, i / count, i % count, L"dll");
            HANDLE file = CreateFileW(path, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
            if (file != INVALID_HANDLE_VALUE) ReadFile(file, text, 3, &done, NULL), CloseHandle(file);
            *(!strcmp(text, "new") ? &new : !strcmp(text, "old") ? &old : &gone) += 1;
        }
        printf("新的 %d，旧的 %d，没了 %d\n", new, old, gone);
    } else if (!wcscmp(argv[1], L"hold")) {
        HANDLE lock = CreateMutexW(NULL, TRUE, L"Global\\__wine_boot_rename");
        printf("拿着 %d %lu\n", lock != NULL, GetLastError());
        fflush(stdout);
        Sleep(_wtoi(argv[2]) * 1000);
    }
    return 0;
}
