/* SPDX-License-Identifier: MIT
 * 盘符指着哪个磁盘设备：文档「QueryDosDevice」背后的两条路——打开 \??\C: 这条符号链接（文档「ZwOpenSymbolicLinkObject」
 * 「ZwQuerySymbolicLinkObject」），和问进程的盘符表（查进程的第 23 类：哪些盘符在、各是什么盘）。库：-lntdll */
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <string.h>

typedef NTSTATUS (NTAPI *O)(HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *);
typedef NTSTATUS (NTAPI *R)(HANDLE, UNICODE_STRING *, ULONG *);
typedef NTSTATUS (NTAPI *Q)(HANDLE, ULONG, void *, ULONG, ULONG *);
static O o; static R r; static Q q;

static void look(const WCHAR *path, ULONG attributes, ACCESS_MASK access, int room) {
    UNICODE_STRING name, target; OBJECT_ATTRIBUTES a; HANDLE h = NULL; WCHAR text[300]; NTSTATUS s; ULONG need = 0x5555;
    RtlInitUnicodeString(&name, path); InitializeObjectAttributes(&a, &name, attributes, NULL, NULL);
    s = o(&h, access, &a); printf("%ls 属性%lx 权%lx 开 %08lx", path, attributes, access, s);
    if (!s) {
        memset(text, 0, sizeof text); target.Buffer = text; target.Length = 0x77; target.MaximumLength = room; s = r(h, &target, &need);
        for (WCHAR *p = wcsstr(text, L"Volume"); p && *(p += 6);) { if (*p >= '0' && *p <= '9') *p = '#'; break; }
        printf(" 读 %08lx 长%x 要对%d 指着 %ls", s, target.Length, need == (ULONG)target.Length + 2, text); CloseHandle(h);
    }
    printf("\n");
}

int main(int argc, char **argv) {
    const char *what = argc > 1 ? argv[1] : "links"; HMODULE nt = GetModuleHandleA("ntdll");
    o = (O)(void *)GetProcAddress(nt, "NtOpenSymbolicLinkObject"); r = (R)(void *)GetProcAddress(nt, "NtQuerySymbolicLinkObject"); q = (Q)(void *)GetProcAddress(nt, "NtQueryInformationProcess");
    if (!strcmp(what, "links")) {
        static const WCHAR *const all[] = {L"\\??\\C:", L"\\??\\c:", L"\\DosDevices\\C:", L"\\GLOBAL??\\C:", L"\\??\\GLOBALROOT\\??\\C:", L"\\??\\Q:", L"\\??\\C:\\", L"\\??\\NUL", L"\\??\\PIPE", L"\\??\\UNC", L"\\??\\MountPointManager", L"\\??\\", L"\\??", L"\\DosDevices", L"\\SystemRoot", L"C:", L"\\??\\CON", L"\\??\\GLOBALROOT", L"\\??\\PhysicalDrive0", L"\\??\\AUX", L"\\??\\PRN", L"\\??\\MAILSLOT", L"\\??\\CONIN$", L"\\??\\CONOUT$"};
        for (int i = 0; i < (int)ARRAYSIZE(all); i++) look(all[i], OBJ_CASE_INSENSITIVE, 1, 600);
        look(L"\\??\\c:", 0, 1, 600); look(L"\\??\\C:", 0, 1, 600); look(L"\\??\\C:", OBJ_CASE_INSENSITIVE, 1, 4); look(L"\\??\\C:", OBJ_CASE_INSENSITIVE, GENERIC_READ, 600); look(L"\\??\\C:", OBJ_CASE_INSENSITIVE, 0xf0001, 600); look(L"\\??\\C:", OBJ_CASE_INSENSITIVE, 0, 600);
    } else if (!strcmp(what, "map")) {
        static union { BYTE b[256]; ULONG64 align; } u; DWORD have = GetLogicalDrives();
        for (int n = 0; n <= 56; n += 4) for (int f = 0; f < 4; f++) {
            NTSTATUS s; ULONG need = 0x5555; int at = sizeof(void *) == 8 ? 40 : 36;
            if (f > 1 && n < 36) continue;
            memset(u.b, f ? 0 : 0xcc, sizeof u.b); *(ULONG *)(u.b + 36) = f > 1 ? f - 1 : *(ULONG *)(u.b + 36); (void)at;
            s = q(GetCurrentProcess(), 23, u.b, n, &need); printf("长%d 填%d %08lx 回%lx", n, f, s, need);
            if (!s) { int bad = 0; for (int i = 0; i < 26; i++) { char root[] = "A:\\"; UINT t; root[0] += i; t = GetDriveTypeA(root); if (u.b[4 + i] != (have >> i & 1 ? (t == DRIVE_FIXED ? 3 : t) : 0)) { bad++; if (bad < 4) printf(" %c 说%d 实%u", root[0], u.b[4 + i], t); } } printf(" 盘对%d 类不对%d 尾 %08lx %08lx", *(DWORD *)u.b == have, bad, *(DWORD *)(u.b + 32), *(DWORD *)(u.b + 36)); }
            printf("\n");
        }
    } else if (!strcmp(what, "dos")) {
        static const char *const all[] = {"C:", "c:", "Q:", "NUL", "PIPE", "UNC", "C:\\", "", "PhysicalDrive0", "CON", "MAILSLOT"};
        for (int i = 0; i < (int)ARRAYSIZE(all); i++) { char text[600]; DWORD n, e; memset(text, 0, sizeof text); SetLastError(7); n = QueryDosDeviceA(all[i], text, 600); e = GetLastError(); for (char *p = strstr(text, "Volume"); p; p = NULL) p[6] = '#'; printf("[%s] %d 错%lu %s 双零%d\n", all[i], n != 0, n ? 0 : e, text, n > 1 && !text[n - 1] && !text[n - 2]); }
        { static char text[65536]; DWORD n = QueryDosDeviceA(NULL, text, sizeof text); int c = 0, count = 0; for (char *p = text; *p; p += strlen(p) + 1) { count++; c |= !strcmp(p, "C:"); } printf("全部 %d 有C%d 多过30个%d\n", n != 0, c, count > 30); }
    }
    fflush(stdout); TerminateProcess(GetCurrentProcess(), 0); return 0;
}
