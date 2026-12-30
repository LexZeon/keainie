/* SPDX-License-Identifier: MIT
 * 依据 CreateFileW、Symbolic Link Effects on File Systems Functions。带 OPEN_REPARSE_POINT
 * 覆盖链接自己时，NORMAL 和 0 有何区别？两种入口各问一次。只用新建的目录。库：-lntdll */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <winternl.h>
#include <stdio.h>

static const WCHAR link_name[] = L"alias", target[] = L"data";

static BOOL ask(HANDLE root, BOOL native, BOOL broken, DWORD attr, DWORD given)
{
    HANDLE h;
    DWORD before, after, code, n = 0;
    BOOL ok = FALSE;
    if (!broken) {
        h = CreateFileW(target, GENERIC_WRITE, 7, NULL, CREATE_NEW, 0, NULL);
        if (h == INVALID_HANDLE_VALUE) return FALSE;
        BOOL wrote = WriteFile(h, "abc", 3, &n, NULL);
        CloseHandle(h);
        if (!wrote || n != 3) goto done;
    }
    if (!CreateSymbolicLinkW(link_name, target, SYMBOLIC_LINK_FLAG_ALLOW_UNPRIVILEGED_CREATE)) {
        printf("Linkattrs/setup\terror=%lu\n", GetLastError());
        goto done;
    }
    if (!SetFileAttributesW(link_name, attr)) goto unlink_alias;
    before = GetFileAttributesW(link_name);
    if (before == INVALID_FILE_ATTRIBUTES || !(before & FILE_ATTRIBUTE_REPARSE_POINT)) goto unlink_alias;

    if (native) {
        IO_STATUS_BLOCK io;
        UNICODE_STRING name;
        OBJECT_ATTRIBUTES oa;
        RtlInitUnicodeString(&name, link_name);
        InitializeObjectAttributes(&oa, &name, OBJ_CASE_INSENSITIVE, root, NULL);
        code = NtCreateFile(&h, GENERIC_READ | GENERIC_WRITE | SYNCHRONIZE, &oa, &io, NULL, given, 7,
                            FILE_OVERWRITE_IF, FILE_SYNCHRONOUS_IO_NONALERT | FILE_NON_DIRECTORY_FILE |
                            FILE_OPEN_REPARSE_POINT, NULL, 0);
        if (!code) CloseHandle(h);
    } else {
        h = CreateFileW(link_name, GENERIC_READ | GENERIC_WRITE, 7, NULL, CREATE_ALWAYS,
                        FILE_FLAG_OPEN_REPARSE_POINT | given, NULL);
        code = h == INVALID_HANDLE_VALUE ? GetLastError() : 0;
        if (h != INVALID_HANDLE_VALUE) CloseHandle(h);
    }
    after = GetFileAttributesW(link_name);
    WIN32_FILE_ATTRIBUTE_DATA data;
    long length = GetFileAttributesExW(target, GetFileExInfoStandard, &data)
                  ? (long)data.nFileSizeLow : -(long)GetLastError();
    printf("Linkattrs/%s_%s_%lx_%lx\t%08lx before=%lx after=%lx target=%ld\n",
           native ? "nt" : "win", broken ? "broken" : "live", attr, given, code, before, after, length);
    ok = TRUE;
unlink_alias:
    if (!DeleteFileW(link_name)) ok = FALSE;
done:
    if (!broken && !DeleteFileW(target)) ok = FALSE;
    return ok;
}

int main(void)
{
    const WCHAR folder[] = L"linkattrs_work";
    DWORD attrs[] = {FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_SYSTEM, 6};
    if (!CreateDirectoryW(folder, NULL)) return 1;
    if (!SetCurrentDirectoryW(folder)) { RemoveDirectoryW(folder); return 1; }
    HANDLE root = CreateFileW(L".", FILE_TRAVERSE, 7, NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, NULL);
    BOOL ok = root != INVALID_HANDLE_VALUE;
    for (int nt = 0; ok && nt < 2; nt++)
        for (int broken = 0; ok && broken < 2; broken++)
            for (int i = 0; ok && i < 4; i++)
                for (int normal = 0; ok && normal < 2; normal++)
                    ok = ask(root, nt, broken, attrs[i], normal ? FILE_ATTRIBUTE_NORMAL : 0);
    if (root != INVALID_HANDLE_VALUE) CloseHandle(root);
    if (!SetCurrentDirectoryW(L"..") || !RemoveDirectoryW(folder)) return 3;
    return ok ? 0 : 2;
}
