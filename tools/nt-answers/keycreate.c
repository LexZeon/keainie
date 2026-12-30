// SPDX-License-Identifier: MIT
/* 文档「ZwCreateKey」「OBJECT_ATTRIBUTES」「RegGetKeySecurity」。
 * 不要 Disposition，带保护的 DACL 建键。再给另一份打开，另外起的进程也要读到第一份。
 * 只在 HKCU\Software 下新建自己的临时键，已有同名就退出。-municode -ladvapi32 */
#include <windows.h>
#include <winternl.h>
#include <sddl.h>
#include <stdio.h>
#include <wchar.h>

typedef NTSTATUS (NTAPI *Create)(HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *, ULONG, UNICODE_STRING *, ULONG, ULONG *);

static int show(HKEY k, const char *where)
{
    DWORD buf[1024], size = sizeof buf;
    WCHAR *text = NULL;
    LONG r = RegGetKeySecurity(k, DACL_SECURITY_INFORMATION, buf, &size);
    if (r || !ConvertSecurityDescriptorToStringSecurityDescriptorW(buf, 1, DACL_SECURITY_INFORMATION, &text, NULL))
        return 1;
    printf("Create/%s\t%ls\n", where, text);
    fflush(stdout);
    LocalFree(text);
    return 0;
}

static int check(HKEY parent, const WCHAR *path)
{
    Create create = (Create)(void *)GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "NtCreateKey");
    WCHAR part[] = L"Child";
    UNICODE_STRING name = { sizeof part - sizeof(WCHAR), sizeof part, part };
    if (!create) return 2;
    for (int i = 0; i < 2; ++i) {
        OBJECT_ATTRIBUTES attr;
        PSECURITY_DESCRIPTOR sd = NULL;
        HANDLE key = NULL;
        ULONG how = 0;
        const WCHAR *dacl = i ? L"D:P(A;;KR;;;WD)" : L"D:P(A;;KA;;;SY)(A;;KA;;;WD)";
        if (!ConvertStringSecurityDescriptorToSecurityDescriptorW(dacl, 1, &sd, NULL)) return 3;
        InitializeObjectAttributes(&attr, &name, OBJ_CASE_INSENSITIVE, parent, sd);
        NTSTATUS status = create(&key, READ_CONTROL, &attr, 0, NULL, 0, i ? &how : NULL);
        LocalFree(sd);
        printf("Create/%d\t%08lx %lu\n", i, (ULONG)status, how);
        if (status) return 4;
        int failed = show(key, i ? "again" : "first");
        RegCloseKey(key);
        if (failed || (i && how != REG_OPENED_EXISTING_KEY)) return 5;
    }
    WCHAR exe[MAX_PATH], line[512];
    STARTUPINFOW si = { 0 };
    PROCESS_INFORMATION pi;
    DWORD n = GetModuleFileNameW(NULL, exe, MAX_PATH), code = 6;
    si.cb = sizeof si;
    if (!n || n >= MAX_PATH || swprintf(line, 512, L"\"%ls\" %ls\\Child", exe, path) < 0) return 7;
    if (!CreateProcessW(exe, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) return 8;
    CloseHandle(pi.hThread);
    if (WaitForSingleObject(pi.hProcess, 20000) == WAIT_OBJECT_0) GetExitCodeProcess(pi.hProcess, &code);
    CloseHandle(pi.hProcess);
    return code ? 9 : 0;
}

int wmain(int argc, WCHAR **argv)
{
    HKEY key;
    if (argc == 2) {
        if (RegOpenKeyExW(HKEY_CURRENT_USER, argv[1], 0, READ_CONTROL, &key)) return 10;
        int failed = show(key, "child");
        RegCloseKey(key);
        return failed;
    }
    WCHAR path[96];
    DWORD how = 0;
    swprintf(path, 96, L"Software\\KeainieCreateSecurity-%lu", GetCurrentProcessId());
    if (RegCreateKeyExW(HKEY_CURRENT_USER, path, 0, NULL, 0, KEY_ALL_ACCESS, NULL, &key, &how)) return 11;
    if (how != REG_CREATED_NEW_KEY) { RegCloseKey(key); return 12; }
    int result = check(key, path);
    LONG child = RegDeleteKeyW(key, L"Child");
    RegCloseKey(key);
    LONG parent = RegDeleteKeyW(HKEY_CURRENT_USER, path);
    printf("Create/end\t%d %ld %ld\n", result, child, parent);
    return result || child || parent;
}
