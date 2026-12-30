// SPDX-License-Identifier: MIT
// 文档「DuplicateHandle」「RegQueryValueExW」：把只读键交给自己启动的子进程，父进程随后改值，关原句柄。
// 用匿名管道传句柄的数，子进程不带参数。只碰本题新建的临时键。
#include <windows.h>
#include <stdio.h>
int main(void) {
    WCHAR path[96];
    if (GetEnvironmentVariableW(L"KEAINIE_DUPKEY_CHILD", path, 96)) {
        HKEY key = NULL;
        DWORD got, value = 0, size = sizeof value;
        if (!ReadFile(GetStdHandle(STD_INPUT_HANDLE), &key, sizeof key, &got, NULL) || got != sizeof key) return 2;
        LONG read = RegQueryValueExW(key, L"v", NULL, NULL, (BYTE *)&value, &size);
        LONG write = RegSetValueExW(key, L"v", 0, REG_DWORD, (BYTE *)&value, sizeof value);
        printf("DupKey/child\t%ld %lu %ld\n", read, value, write);
        RegCloseKey(key);
        return 0;
    }
    swprintf(path, 96, L"Software\\KeainieDupKey%lu", GetCurrentProcessId());
    HKEY root, key;
    DWORD how;
    if (RegCreateKeyExW(HKEY_CURRENT_USER, path, 0, NULL, REG_OPTION_VOLATILE, KEY_ALL_ACCESS, NULL, &root, &how)
        || how != REG_CREATED_NEW_KEY) return 1;
    SECURITY_ATTRIBUTES sa = {sizeof sa, NULL, TRUE};
    HANDLE in, out;
    if (!CreatePipe(&in, &out, &sa, 0)) goto cleanup;
    SetHandleInformation(out, HANDLE_FLAG_INHERIT, 0);
    STARTUPINFOW si = {0};
    PROCESS_INFORMATION pi = {0};
    WCHAR exe[MAX_PATH];
    GetModuleFileNameW(NULL, exe, MAX_PATH);
    si.cb = sizeof si;
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdInput = in;
    si.hStdOutput = GetStdHandle(STD_OUTPUT_HANDLE);
    si.hStdError = GetStdHandle(STD_ERROR_HANDLE);
    SetEnvironmentVariableW(L"KEAINIE_DUPKEY_CHILD", L"1");
    BOOL started = CreateProcessW(exe, NULL, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi);
    CloseHandle(in);
    // 文档「RegNotifyChangeKeyValue」：通知只盯子键名，改值不会触发。问哪一次关闭才响。
    HANDLE event = CreateEventW(NULL, TRUE, FALSE, NULL);
    if (started && !RegOpenKeyExW(root, L"", 0, KEY_READ, &key)) {
        LONG notice = RegNotifyChangeKeyValue(key, FALSE, REG_NOTIFY_CHANGE_NAME, event, TRUE);
        HANDLE remote = NULL;
        BOOL ok = DuplicateHandle(GetCurrentProcess(), key, pi.hProcess, &remote, 0, FALSE, DUPLICATE_SAME_ACCESS);
        printf("DupKey/duplicate\t%lu\n", ok ? 0UL : GetLastError());
        RegCloseKey(key);
        printf("DupKey/close_source\t%ld %lu\n", notice, WaitForSingleObject(event, 50));
        DWORD value = 42, wrote;
        RegSetValueExW(root, L"v", 0, REG_DWORD, (BYTE *)&value, sizeof value);
        if (ok) WriteFile(out, &remote, sizeof remote, &wrote, NULL);
    }
    CloseHandle(out);
    if (started) {
        printf("DupKey/wait\t%lu\n", WaitForSingleObject(pi.hProcess, 5000));
        printf("DupKey/close_target\t%lu\n", WaitForSingleObject(event, 100));
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
    }
    if (event) CloseHandle(event);
cleanup:
    RegCloseKey(root);
    RegDeleteKeyW(HKEY_CURRENT_USER, path);
    puts("END");
    return 0;
}
