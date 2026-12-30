// SPDX-License-Identifier: LGPL-2.1-or-later
// Server 2025 regshare.c 的 child_reads、child_writes 和微软 RegSetValueExW、RegQueryValueExW。
// ADR 0392。只在一次性底座家跑。父进程写超过压短门槛的一笔，子进程读后回写，父进程仍用原句柄。
#include <windows.h>
#include <stdio.h>
#include <wchar.h>

static const WCHAR path[] = L"Software\\KeainieSharedTreeTest";
static BYTE bytes[256 * 1024 + 3];

static BYTE pattern(DWORD i, BYTE round)
{
    return (BYTE)((i * 31) ^ (i >> 9) ^ round);
}

static BOOL put(HKEY key, BYTE round)
{
    for (DWORD i = 0; i < sizeof(bytes); ++i) bytes[i] = pattern(i, round);
    return RegSetValueExW(key, L"data", 0, REG_BINARY, bytes, sizeof(bytes)) == ERROR_SUCCESS;
}

static BOOL matches(HKEY key, BYTE round)
{
    DWORD type, size = sizeof(bytes);
    if (RegQueryValueExW(key, L"data", NULL, &type, bytes, &size) != ERROR_SUCCESS ||
        type != REG_BINARY || size != sizeof(bytes)) return FALSE;
    for (DWORD i = 0; i < size; ++i) if (bytes[i] != pattern(i, round)) return FALSE;
    return TRUE;
}

static BOOL reply(void)
{
    WCHAR self[MAX_PATH], line[] = L"ledger.exe --reply";
    STARTUPINFOW startup = {0};
    PROCESS_INFORMATION child;
    DWORD length = GetModuleFileNameW(NULL, self, MAX_PATH), code = 1;
    startup.cb = sizeof(startup);
    if (!length || length >= MAX_PATH ||
        !CreateProcessW(self, line, NULL, NULL, FALSE, 0, NULL, NULL, &startup, &child)) return FALSE;
    CloseHandle(child.hThread);
    BOOL ok = WaitForSingleObject(child.hProcess, 30000) == WAIT_OBJECT_0 &&
              GetExitCodeProcess(child.hProcess, &code) && code == 0;
    CloseHandle(child.hProcess);
    return ok;
}

int wmain(int argc, WCHAR **argv)
{
    HKEY key;
    DWORD made;
    BOOL ok;
    if (argc != 2) return 2;
    // ADR 0391：依次运行 --write、--reply、--check，每次关完再开，另验独占换账后的树。
    BOOL write_only = !wcscmp(argv[1], L"--write");
    if (write_only || !wcscmp(argv[1], L"--parent")) {
        if (RegCreateKeyExW(HKEY_CURRENT_USER, path, 0, NULL, 0, KEY_READ | KEY_WRITE, NULL, &key, &made)) return 3;
        ok = made == REG_CREATED_NEW_KEY && put(key, 1) && (write_only || (reply() && matches(key, 2)));
    } else if (!wcscmp(argv[1], L"--reply")) {
        if (RegOpenKeyExW(HKEY_CURRENT_USER, path, 0, KEY_READ | KEY_WRITE, &key)) return 4;
        ok = matches(key, 1) && put(key, 2);
    } else if (!wcscmp(argv[1], L"--check")) {
        if (RegOpenKeyExW(HKEY_CURRENT_USER, path, 0, KEY_READ, &key)) return 5;
        ok = matches(key, 2);
    } else return 2;
    RegCloseKey(key);
    printf("%ls %lu %d\n", argv[1], (unsigned long)sizeof(bytes), ok);
    return ok ? 0 : 1;
}
