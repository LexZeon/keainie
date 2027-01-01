/* SPDX-License-Identifier: MIT
 * 查进程的第 64、92 类，查系统的第 11、108 类：任务管理器一类的软件一开就问。没有公开文档，只记真机的样子：
 * 各栏放在哪、彼此对不对得上，不记跟着机器走的数。库：-lntdll -ladvapi32 */
#include <windows.h>
#include <winternl.h>
#include <sddl.h>
#include <stdio.h>
#include <string.h>

typedef NTSTATUS (NTAPI *Q)(HANDLE, ULONG, void *, ULONG, ULONG *);
typedef NTSTATUS (NTAPI *S)(ULONG, void *, ULONG, ULONG *);
static Q q; static S s;
static union { BYTE b[1 << 18]; ULONG64 align; } u, v;

static void hex(const BYTE *p, int n) { for (int i = 0; i < n; i += 4) printf(" %08lx", *(DWORD *)(p + i)); printf("\n"); }

static ULONG64 born(HANDLE p) { FILETIME c, e, k, t; GetProcessTimes(p, &c, &e, &k, &t); return (ULONG64)c.dwHighDateTime << 32 | c.dwLowDateTime; }

static HANDLE child(DWORD *id) {
    STARTUPINFOA si = {sizeof si}; PROCESS_INFORMATION pi; char cmd[] = "cmd.exe /c rem one two";
    if (!CreateProcessA(NULL, cmd, NULL, NULL, FALSE, CREATE_SUSPENDED | CREATE_NO_WINDOW, NULL, NULL, &si, &pi)) return NULL;
    *id = pi.dwProcessId; CloseHandle(pi.hThread); return pi.hProcess;
}

static void telemetry(const char *who, HANDLE h, DWORD id, BOOL dump) {
    ULONG need = 0x5555, got; NTSTATUS r = q(h, 64, u.b, 0, &need);
    DWORD *d = (DWORD *)u.b; ULONG64 seq = 0;
    printf("%s 长0 %08lx 要的比头长%d\n", who, r, need > 0x60);
    memset(u.b, 0xcc, 4096); got = 0x5555; r = q(h, 64, u.b, need, &got); printf("  正好 %08lx 回一样%d\n", r, got == need);
    if (r) return;
    q(h, 92, &seq, 8, NULL);
    printf("  头长 %lx 号对%d 起动钥低48对%d 高16非零%d 生时对%d\n", d[0], d[1] == id, (*(ULONG64 *)(u.b + 8) & 0xffffffffffffull) == seq, *(USHORT *)(u.b + 14) != 0, *(ULONG64 *)(u.b + 16) == born(h));
    memset(u.b, 0xcc, 4096); got = 0x5555; r = q(h, 64, u.b, need - 1, &got); printf("  少1 %08lx 回一样%d 动过%d\n", r, got == need, d[0] != 0xcccccccc);
    got = 0x5555; r = q(h, 64, u.b, need + 64, &got); printf("  多64 %08lx 回一样%d\n", r, got == need);
}

static void rights(const char *who, DWORD id, DWORD access) {
    HANDLE h = OpenProcess(access, FALSE, id); ULONG64 seq = 0; ULONG need = 0;
    NTSTATUS a = q(h, 92, &seq, 8, &need), b = q(h, 64, u.b, 4096, &need);
    printf("%s 权%lx：92 %08lx 64 %08lx\n", who, access, a, b); CloseHandle(h);
}

int main(int argc, char **argv) {
    const char *what = argc > 1 ? argv[1] : "tele"; HMODULE nt = GetModuleHandleA("ntdll"); DWORD id = 0, id2 = 0; HANDLE h, h2; ULONG need, got; NTSTATUS r;
    q = (Q)(void *)GetProcAddress(nt, "NtQueryInformationProcess"); s = (S)(void *)GetProcAddress(nt, "NtQuerySystemInformation");
    if (!strcmp(what, "tele")) {
        telemetry("自己", GetCurrentProcess(), GetCurrentProcessId(), FALSE);
        h = child(&id); telemetry("cmd", h, id, TRUE); TerminateProcess(h, 7); WaitForSingleObject(h, 5000);
        need = 0; r = q(h, 64, u.b, 4096, &need); printf("走了以后 64 %08lx", r); { ULONG64 x = 0; r = q(h, 92, &x, 8, NULL); printf(" 92 %08lx 非零%d\n", r, x != 0); }
    } else if (!strcmp(what, "seq")) {
        ULONG64 me = 0, a = 0, b = 0; HANDLE t;
        h = child(&id); h2 = child(&id2);
        r = q(GetCurrentProcess(), 92, &me, 8, &need); printf("自己 %08lx 回%lx\n", r, need); q(h, 92, &a, 8, NULL); q(h2, 92, &b, 8, NULL);
        printf("先后 %d %d 差一点%d 高位零%d\n", me < a, a < b, b - a < 64, !(b >> 40));
        r = q(GetCurrentProcess(), 92, &me, 8, NULL); printf("再问一样 %08lx\n", r);
        r = q(GetCurrentProcess(), 92, NULL, 8, NULL); printf("空指针 %08lx\n", r); r = q((HANDLE)0x1234, 92, &me, 8, NULL); printf("坏柄 %08lx\n", r);
        rights("cmd", id, PROCESS_QUERY_LIMITED_INFORMATION); rights("cmd", id, PROCESS_QUERY_INFORMATION); rights("cmd", id, SYNCHRONIZE); rights("cmd", id, PROCESS_VM_READ);
        t = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, 4); a = 9; r = q(t, 92, &a, 8, NULL); printf("4 号 %08lx %llx\n", r, a); CloseHandle(t);
        TerminateProcess(h, 0); TerminateProcess(h2, 0);
    } else if (!strcmp(what, "modules")) {
        ULONG n; BYTE *p; const int step = sizeof(void *) == 8 ? 296 : 284, head = sizeof(void *) == 8 ? 8 : 4, off = sizeof(void *) == 8 ? 24 : 12;
        need = 0x5555; r = s(11, u.b, 0, &need); printf("长0 %08lx\n", r); need = 0x5555; r = s(11, u.b, 4, &need); printf("长4 %08lx 头一格%lx\n", r, *(DWORD *)u.b == 0);
        r = s(11, u.b, sizeof u.b, &got); n = *(DWORD *)u.b; printf("全 %08lx 长对得上%d 多过20个%d\n", r, got == head + n * step, n > 20);
        for (ULONG i = 0; i < n && i < 2; i++) { p = u.b + head + i * step; printf("%lu 节%d 映射零%d 基零%d 长零%d 标志%lx 序%d 初序%d 名起%d 名 %s\n", i, *(SIZE_T *)p != 0, *(SIZE_T *)(p + sizeof(void *)) == 0, *(SIZE_T *)(p + 2 * sizeof(void *)) == 0, *(DWORD *)(p + off) == 0, *(DWORD *)(p + off + 4), *(USHORT *)(p + off + 8), *(USHORT *)(p + off + 10), *(USHORT *)(p + off + 14), (char *)p + off + 16); }
        printf("末尾 "); hex(u.b + got - 16, 16);
    }
    (void)v; fflush(stdout); TerminateProcess(GetCurrentProcess(), 0); return 0;
}
