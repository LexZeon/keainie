/* SPDX-License-Identifier: MIT
 * 据 DuplicateHandle、RegOpenKeyExW 和 wowmark.c，只读机器的 Classes。
 * 先从三种父句柄各查三次 CLSID，再把父句柄交给自己启动的同位数子进程，关原件后让它照样查。 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <string.h>

typedef NTSTATUS (NTAPI *Query)(HANDLE, int, void *, ULONG, ULONG *);
static const REGSAM views[] = {0, KEY_WOW64_32KEY, KEY_WOW64_64KEY};

static int report(const char *who, HKEY root, REGSAM view)
{
    Query query = (Query)(void *)GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "NtQueryKey");
    if (!query) return 1;
    for (int j = 0; j < 3; j++) {
        HKEY key = NULL;
        LONG err = RegOpenKeyExW(root, L"CLSID", 0, KEY_READ | views[j], &key);
        printf("%s %03lx/%03lx ", who, view, views[j]);
        if (err) {
            printf("open=%ld\n", err);
            continue;
        }
        struct { ULONG bytes; WCHAR text[256]; } name = {0};
        ULONG used = 0;
        NTSTATUS status = query(key, 3, &name, sizeof name, &used);
        RegCloseKey(key);
        if (status || name.bytes >= sizeof name.text || name.bytes % 2) name.bytes = 0;
        name.text[name.bytes / 2] = 0;
        printf("%08lx %ls\n", (ULONG)status, name.text);
    }
    return 0;
}

int main(int argc, char **argv)
{
    HANDLE copies[3] = {0};
    DWORD bytes = 0;
    if (argc == 2 && !strcmp(argv[1], "--child")) {
        if (!ReadFile(GetStdHandle(STD_INPUT_HANDLE), copies, sizeof copies, &bytes, NULL)
            || bytes != sizeof copies) return 2;
        for (int i = 0; i < 3; i++) {
            if (report("copy", (HKEY)copies[i], views[i])) return 3;
            RegCloseKey((HKEY)copies[i]);
        }
        return 0;
    }
    WCHAR exe[MAX_PATH], command[] = L"dupview.exe --child";
    DWORD n = GetModuleFileNameW(NULL, exe, MAX_PATH);
    if (argc != 1 || !n || n >= MAX_PATH) return 4;
    SECURITY_ATTRIBUTES sa = {sizeof sa, NULL, TRUE};
    HANDLE in, out;
    if (!CreatePipe(&in, &out, &sa, 0)) return 5;
    STARTUPINFOW si = {0};
    PROCESS_INFORMATION pi = {0};
    si.cb = sizeof si;
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdInput = in;
    si.hStdOutput = GetStdHandle(STD_OUTPUT_HANDLE);
    si.hStdError = GetStdHandle(STD_ERROR_HANDLE);
    BOOL started = SetHandleInformation(out, HANDLE_FLAG_INHERIT, 0)
        && CreateProcessW(exe, command, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi);
    CloseHandle(in);
    if (!started) {
        CloseHandle(out);
        return 6;
    }
    CloseHandle(pi.hThread);
    int result = 7;
    for (int i = 0; i < 3; i++) {
        HKEY key = NULL;
        LONG err = RegOpenKeyExW(HKEY_LOCAL_MACHINE, L"SOFTWARE\\Classes", 0, KEY_READ | views[i], &key);
        if (err) {
            printf("parent %03lx open=%ld\n", views[i], err);
            goto done;
        }
        BOOL ok = DuplicateHandle(GetCurrentProcess(), key, pi.hProcess, &copies[i], 0, FALSE, DUPLICATE_SAME_ACCESS);
        if (!ok) printf("duplicate %03lx error=%lu\n", views[i], GetLastError());
        int failed = report("source", key, views[i]);
        RegCloseKey(key);
        if (!ok || failed) goto done;
    }
    fflush(stdout);
    if (WriteFile(out, copies, sizeof copies, &bytes, NULL) && bytes == sizeof copies) result = 0;
done:
    CloseHandle(out);
    DWORD code = 0;
    if (WaitForSingleObject(pi.hProcess, 5000) != WAIT_OBJECT_0 || !GetExitCodeProcess(pi.hProcess, &code) || code)
        result = 8;
    CloseHandle(pi.hProcess);
    return result;
}
