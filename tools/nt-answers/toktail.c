/* SPDX-License-Identifier: MIT
 * 接 chromium/toksec.c 的 removed_before。文档「AdjustTokenPrivileges」「TOKEN_PRIVILEGES」没写
 * 返回区里计数以外的字节。在哪些情况下保留原值，哪些清零？只动本进程令牌的新副本，不装到进程或线程。
 * 库 -ladvapi32 -lntdll。不启用任何特权。 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>

LONG NTAPI NtAdjustPrivilegesToken(HANDLE, BOOLEAN, PTOKEN_PRIVILEGES, ULONG, PTOKEN_PRIVILEGES, PULONG);

static int one(HANDLE source, const char *name, DWORD count, DWORD flags, DWORD next, ULONG size)
{
    HANDLE copy = NULL;
    union { TOKEN_PRIVILEGES privileges; DWORD words[10]; } input = {0}, out;
    ULONG need = 0xcccccccc;
    if (!DuplicateTokenEx(source, TOKEN_QUERY | TOKEN_ADJUST_PRIVILEGES, NULL,
                          SecurityImpersonation, TokenPrimary, &copy)) return 1;
    /* 23 同 toksec，0x9999 同 token.rs 的 privileges_change_like_real_windows。第二项只关掉。 */
    input.words[0] = count;
    input.words[1] = 23;
    input.words[3] = flags;
    input.words[4] = next;
    memset(&out, 0xcc, sizeof out);
    LONG s = NtAdjustPrivilegesToken(copy, FALSE, &input.privileges, size, &out.privileges, &need);
    printf("%s_%lu\t%08lx need=%lu", name, size, (ULONG)s, need);
    for (unsigned i = 0; i < sizeof out.words / sizeof out.words[0]; ++i) printf(" %08lx", out.words[i]);
    putchar('\n');
    CloseHandle(copy);
    return 0;
}

int main(void)
{
    HANDLE token = NULL;
    if (!OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY | TOKEN_DUPLICATE, &token)) return 1;
    int result = 0;
    static const ULONG sizes[] = {4, 16, 28, 40};
    for (unsigned i = 0; i < sizeof sizes / sizeof sizes[0]; ++i) {
        ULONG n = sizes[i];
        result |= one(token, "empty", 0, 0, 0, n);
        result |= one(token, "disable", 1, 0, 0, n);
        result |= one(token, "remove", 1, SE_PRIVILEGE_REMOVED, 0, n);
        result |= one(token, "remove_unknown", 2, SE_PRIVILEGE_REMOVED, 0x9999, n);
        result |= one(token, "disable_twice", 2, 0, 23, n);
    }
    CloseHandle(token);
    return result;
}
