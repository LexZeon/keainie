// SPDX-License-Identifier: MIT
// 文档「NtNotifyChangeMultipleKeys」「ZwNotifyChangeKey」：从键先变、主键再变，一共排几次，事件和状态块怎样。
// 只改自己新建的临时键。等答案：关键时状态和第三个参数。
#include <windows.h>
#include <winternl.h>
#include <stdio.h>

typedef void (NTAPI *Done)(void *, IO_STATUS_BLOCK *, ULONG);
typedef NTSTATUS (NTAPI *Single)(HANDLE,HANDLE,Done,void *,IO_STATUS_BLOCK *,ULONG,BOOLEAN,void *,ULONG,BOOLEAN);
typedef NTSTATUS (NTAPI *Multi)(HANDLE,ULONG,OBJECT_ATTRIBUTES *,HANDLE,Done,void *,IO_STATUS_BLOCK *,ULONG,BOOLEAN,void *,ULONG,BOOLEAN);
static IO_STATUS_BLOCK ios;
static unsigned calls, same;
static ULONG extra;
static DWORD owner;
static void NTAPI done(void *ctx, IO_STATUS_BLOCK *b, ULONG arg) {
    ++calls;
    same = ctx == &calls && b == &ios && GetCurrentThreadId() == owner;
    extra = arg;
}

int main(void) {
    HMODULE dll = GetModuleHandleW(L"ntdll.dll");
    Single one = (Single)(void *)GetProcAddress(dll, "NtNotifyChangeKey");
    Multi many = (Multi)(void *)GetProcAddress(dll, "NtNotifyChangeMultipleKeys");
    WCHAR path[96], name[] = L"Side";
    swprintf(path, 96, L"Software\\KeainieKeyAPC%lu", GetCurrentProcessId());
    HKEY root, side;
    DWORD how;
    owner = GetCurrentThreadId();
    if (!one || !many || RegCreateKeyExW(HKEY_CURRENT_USER, path, 0, NULL, REG_OPTION_VOLATILE,
        KEY_ALL_ACCESS, NULL, &root, &how) || how != REG_CREATED_NEW_KEY) return 1;
    if (RegCreateKeyExW(root, name, 0, NULL, REG_OPTION_VOLATILE, KEY_ALL_ACCESS, NULL, &side, NULL)) {
        RegCloseKey(root);
        RegDeleteKeyW(HKEY_CURRENT_USER, path);
        return 1;
    }
    UNICODE_STRING text = {sizeof name - sizeof(WCHAR), sizeof name, name};
    OBJECT_ATTRIBUTES obj = {0};
    obj.Length = sizeof obj;
    obj.RootDirectory = root;
    obj.ObjectName = &text;
    obj.Attributes = OBJ_CASE_INSENSITIVE;
    HANDLE event = CreateEventW(NULL, TRUE, FALSE, NULL);
    // 文档要求两把键分属不同配置单元。第 0 题故意同一单元，第 3 题只读打开机器的键、改自己的键。
    WCHAR machine[] = L"\\Registry\\Machine\\Software";
    for (DWORD i = 0; i < 5; ++i) {
        if (i == 3) {
            text.Buffer = machine;
            text.Length = sizeof machine - sizeof(WCHAR);
            text.MaximumLength = sizeof machine;
            obj.RootDirectory = NULL;
        }
        HKEY key;
        if (RegOpenKeyExW(root, L"", 0, KEY_NOTIFY, &key)) break;
        calls = same = 0;
        extra = 99;
        memset(&ios, 0xaa, sizeof ios);
        OBJECT_ATTRIBUTES list[2] = {obj, obj};
        ResetEvent(event);
        NTSTATUS st = (i == 0 || i >= 3)
            ? many(key, i == 4 ? 2 : 1, list, event, done, &calls, &ios, REG_NOTIFY_CHANGE_LAST_SET, FALSE, NULL, 0, TRUE)
            : one(key, NULL, done, &calls, &ios, REG_NOTIFY_CHANGE_LAST_SET, FALSE, NULL, 0, TRUE);
        if (i == 0) RegSetValueExW(side, L"v", 0, REG_DWORD, (BYTE *)&i, sizeof i);
        if (i == 2) RegCloseKey(key);
        else RegSetValueExW(root, L"v", 0, REG_DWORD, (BYTE *)&i, sizeof i);
        DWORD wait = SleepEx(250, TRUE);
        if (i != 2) RegCloseKey(key);
        SleepEx(20, TRUE);
        printf("KeyApc/%lu\t%08lx %lu %u %u %lx %08lx %lu %lu\n", i, (DWORD)st, wait, calls,
               same, extra, (DWORD)ios.Status, (DWORD)ios.Information, WaitForSingleObject(event, 0));
    }
    CloseHandle(event);
    RegCloseKey(side);
    RegDeleteKeyW(root, name);
    RegCloseKey(root);
    RegDeleteKeyW(HKEY_CURRENT_USER, path);
    puts("END");
    return 0;
}
