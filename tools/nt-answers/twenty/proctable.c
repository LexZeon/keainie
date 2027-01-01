/* SPDX-License-Identifier: MIT
 * 查系统的第 5、57 类（进程表）里一条进程各栏放在哪：任务管理器、.NET 的 Process、psutil 都读它。
 * 起一个自己的孩子（四条线程、二十兆内存、二十个句柄、读写过文件、烧过处理器），拿有文档的函数问到的数去对。
 * 线程后面、名字前面还有一段：次序号在 0x168；0x158、0x160 是共享内存的承诺量和作业号（procjob.c 问过，没收）。
 * 库：-lntdll -lpsapi */
#include <windows.h>
#include <winternl.h>
#include <psapi.h>
#include <tlhelp32.h>
#include <stdio.h>
#include <string.h>

typedef NTSTATUS (NTAPI *Q)(HANDLE, ULONG, void *, ULONG, ULONG *);
typedef NTSTATUS (NTAPI *S)(ULONG, void *, ULONG, ULONG *);
typedef BOOL (WINAPI *HCF)(HANDLE, DWORD *);
typedef BOOL (WINAPI *CYF)(HANDLE, ULONG64 *);
static Q q; static S s; static NTSTATUS (NTAPI *qt)(HANDLE, ULONG, void *, ULONG, ULONG *);
static BYTE *t; static ULONG size = 4 << 20;
#define WIDE (sizeof(void *) == 8)
#define ENTRY (WIDE ? 0x100 : 0xb8)
#define THREAD (WIDE ? 0x50 : 0x40)

struct known { const char *name; ULONG64 value; int bytes; };
static struct known k[64]; static int nk;
static void know(const char *name, ULONG64 value, int bytes) { k[nk].name = name; k[nk].value = value; k[nk++].bytes = bytes; }
static ULONG64 ft(FILETIME f) { return (ULONG64)f.dwHighDateTime << 32 | f.dwLowDateTime; }

/* 隔一会儿再问会变的（时间、内存）差一点不算错：时间半秒以内，别的四分之一以内 */
static BOOL near_enough(ULONG64 a, ULONG64 b, const char *name) {
    ULONG64 d = a > b ? a - b : b - a;
    if (strstr(name, "时间")) return d < 5000000;
    return d <= 16 || d <= max(a, b) / 4;
}

static void check(const BYTE *p, int at, const char *name) {
    for (int i = 0; i < nk; i++) if (!strcmp(k[i].name, name)) {
        ULONG64 v = k[i].bytes == 8 ? *(ULONG64 *)(p + at) : *(DWORD *)(p + at);
        printf("  %03x %s 对%d\n", at, name, near_enough(v, k[i].value, name)); return;
    }
}

static DWORD WINAPI waits(void *e) { WaitForSingleObject(e, 30000); return 0; }

static int kid(const char *name) {
    HANDLE ready = OpenEventA(EVENT_ALL_ACCESS, FALSE, name), never = CreateEventA(NULL, TRUE, FALSE, NULL); DWORD n, id; char path[MAX_PATH], buf[5000]; HANDLE f;
    BYTE *m = VirtualAlloc(NULL, 30 << 20, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE); memset(m, 1, 30 << 20); VirtualFree(m, 10 << 20, MEM_DECOMMIT);
    for (int i = 0; i < 20; i++) CreateEventA(NULL, TRUE, FALSE, NULL);
    for (int i = 0; i < 3; i++) SetThreadPriority(CreateThread(NULL, 0, waits, never, 0, &id), i ? 0 : THREAD_PRIORITY_ABOVE_NORMAL);
    GetTempPathA(sizeof path, path); strcat(path, "proctable.tmp"); memset(buf, 2, sizeof buf);
    f = CreateFileA(path, GENERIC_READ | GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, FILE_FLAG_DELETE_ON_CLOSE, NULL);
    WriteFile(f, buf, 5000, &n, NULL); WriteFile(f, buf, 1000, &n, NULL); SetFilePointer(f, 0, NULL, 0); ReadFile(f, buf, 3000, &n, NULL); FlushFileBuffers(f);
    for (DWORD t0 = GetTickCount(); GetTickCount() - t0 < 300;) GetCurrentDirectoryA(sizeof path, path);
    Sleep(50); SetEvent(ready); WaitForSingleObject(never, 30000); return 0;
}

static BYTE *find(ULONG class, DWORD id) {
    ULONG need = 0; NTSTATUS r = s(class, t, size, &need); BYTE *p = t;
    if (r) { printf("第 %lu 类 %08lx\n", class, r); return NULL; }
    for (;;) { if (*(ULONG_PTR *)(p + (WIDE ? 0x50 : 0x44)) == id) return p; if (!*(DWORD *)p) return NULL; p += *(DWORD *)p; }
}

static void learn(HANDLE h, DWORD id) {
    FILETIME c, e, ke, us; DWORD n = 0; PROCESS_MEMORY_COUNTERS_EX m = {sizeof m}; IO_COUNTERS io; ULONG64 x = 0; struct { SIZE_T v[12]; } vm; ULONG got; static DWORD sid;
    HMODULE k32 = GetModuleHandleA("kernel32");
    nk = 0; GetProcessTimes(h, &c, &e, &ke, &us); know("生时", ft(c), 8); know("内核时间", ft(ke), 8); know("自己的时间", ft(us), 8);
    ((HCF)(void *)GetProcAddress(k32, "GetProcessHandleCount"))(h, &n); know("句柄数", n, 4); ProcessIdToSessionId(id, &sid); know("会话", sid, 4);
    know("进程号", id, sizeof(void *)); know("上级", GetCurrentProcessId(), sizeof(void *));
    memset(&vm, 0, sizeof vm); q(h, 3, &vm, 11 * sizeof(SIZE_T), &got);
    GetProcessMemoryInfo(h, (void *)&m, sizeof m);
    know("PeakVirtualSize", vm.v[0], sizeof(SIZE_T)); know("VirtualSize", vm.v[1], sizeof(SIZE_T)); know("PageFaultCount", m.PageFaultCount, 4);
    know("WorkingSetSize", m.WorkingSetSize, sizeof(SIZE_T)); know("PeakWorkingSetSize", m.PeakWorkingSetSize, sizeof(SIZE_T));
    know("PagedPool", m.QuotaPagedPoolUsage, sizeof(SIZE_T)); know("PeakPagedPool", m.QuotaPeakPagedPoolUsage, sizeof(SIZE_T));
    know("NonPagedPool", m.QuotaNonPagedPoolUsage, sizeof(SIZE_T)); know("PeakNonPagedPool", m.QuotaPeakNonPagedPoolUsage, sizeof(SIZE_T));
    know("PagefileUsage", m.PagefileUsage, sizeof(SIZE_T)); know("PeakPagefileUsage", m.PeakPagefileUsage, sizeof(SIZE_T));
    GetProcessIoCounters(h, &io); know("读几回", io.ReadOperationCount, 8); know("写几回", io.WriteOperationCount, 8); know("别的几回", io.OtherOperationCount, 8);
    know("读多少", io.ReadTransferCount, 8); know("写多少", io.WriteTransferCount, 8); know("别的多少", io.OtherTransferCount, 8);
    ((CYF)(void *)GetProcAddress(k32, "QueryProcessCycleTime"))(h, &x); know("周期", x, 8);
    x = 0; q(h, 92, &x, 8, NULL); know("次序号", x, 8);
}

static void thread(const BYTE *p, int wide, const char *what) {
    DWORD id = *(ULONG_PTR *)(p + (WIDE ? 0x30 : 0x24)); HANDLE h = OpenThread(THREAD_QUERY_INFORMATION, FALSE, id); FILETIME c, e, ke, us; ULONG_PTR start = 0; BYTE basic[64] = {0}; ULONG got;
    nk = 0; GetThreadTimes(h, &c, &e, &ke, &us); know("内核时间", ft(ke), 8); know("自己的时间", ft(us), 8); know("生的时间", ft(c), 8);
    qt(h, 9, &start, sizeof start, NULL); know("Win32 起点", start, sizeof start); qt(h, 0, basic, WIDE ? 0x30 : 0x1c, &got); know("TEB", *(ULONG_PTR *)(basic + sizeof(void *)), sizeof(void *));
    printf("%s 开得到%d 优先级 %ld 底 %ld 状态 %ld\n", what, h != NULL, *(LONG *)(p + (WIDE ? 0x38 : 0x28)), *(LONG *)(p + (WIDE ? 0x3c : 0x2c)), *(LONG *)(p + (WIDE ? 0x44 : 0x34)));
    check(p, 0, "内核时间"); check(p, 8, "自己的时间"); check(p, 0x10, "生的时间");
    if (wide) { check(p, 0x60, "Win32 起点"); check(p, 0x68, "TEB"); }
    CloseHandle(h);
}

static const struct { short at64, at32; const char *name; } cells[] = {
    {0x18, 0x18, "周期"}, {0x20, 0x20, "生时"}, {0x28, 0x28, "自己的时间"}, {0x30, 0x30, "内核时间"}, {0x50, 0x44, "进程号"}, {0x58, 0x48, "上级"}, {0x60, 0x4c, "句柄数"}, {0x64, 0x10 + 0x40, "会话"},
    {0x70, 0x58, "PeakVirtualSize"}, {0x78, 0x5c, "VirtualSize"}, {0x80, 0x60, "PageFaultCount"}, {0x88, 0x64, "PeakWorkingSetSize"}, {0x90, 0x68, "WorkingSetSize"}, {0xb8, 0x7c, "PagefileUsage"}, {0xc0, 0x80, "PeakPagefileUsage"}, {0xc8, 0x84, "PagefileUsage"},
    {0xd0, 0x88, "读几回"}, {0xd8, 0x90, "写几回"}, {0xe8, 0xa0, "读多少"}, {0xf0, 0xa8, "写多少"}};

static void table(ULONG class, HANDLE h, DWORD id) {
    int each = class == 57 ? (WIDE ? 0x88 : 0x60) : THREAD; BYTE *p = find(class, id), *name; DWORD n; int ext;
    if (!p) { printf("第 %lu 类没找到\n", class); return; }
    n = *(DWORD *)(p + 4); name = *(BYTE **)(p + (WIDE ? 0x40 : 0x3c)); ext = (int)(name - p) - ENTRY - each * (int)n;
    printf("第 %lu 类 线程够%d 优先级 %ld 到下一条对齐%d\n", class, n >= 4, *(LONG *)(p + (WIDE ? 0x48 : 0x40)), *(DWORD *)p % 8 == 0);
    learn(h, id); for (int i = 0; i < sizeof cells / sizeof *cells; i++) check(p, WIDE ? cells[i].at64 : cells[i].at32, cells[i].name);
    if (WIDE) { printf("名字前还有 %x\n", ext); check(p + ENTRY + each * n, 0x168, "次序号"); printf("换过几回有%d\n", *(DWORD *)(p + ENTRY + each * n + 0x28) != 0); }
    thread(p + ENTRY, class == 57 && WIDE, "头一条线程");
}

static void plain(DWORD id, const char *who) {
    BYTE *p = find(5, id); if (!p) { printf("%s 没有\n", who); return; }
    printf("%s 线程有%d 优先级 %ld 名字 %u 会话 %lu 内核时间有%d 生时有%d\n", who, id || *(DWORD *)(p + 4), *(LONG *)(p + (WIDE ? 0x48 : 0x40)), *(USHORT *)(p + 0x38), *(DWORD *)(p + (WIDE ? 0x64 : 0x50)), id || *(ULONG64 *)(p + 0x30) != 0, *(ULONG64 *)(p + 0x20) != 0);
}

static void toolhelp(DWORD id) {
    HANDLE s = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS | TH32CS_SNAPTHREAD, 0); PROCESSENTRY32 e = {sizeof e}; THREADENTRY32 h = {sizeof h}; int six = 0, seven = 0;
    for (BOOL ok = Process32First(s, &e); ok; ok = Process32Next(s, &e)) if (e.th32ProcessID == id) printf("单子里 底 %ld 线程够%d 上级对%d\n", e.pcPriClassBase, e.cntThreads >= 4, e.th32ParentProcessID == GetCurrentProcessId());
    for (BOOL ok = Thread32First(s, &h); ok; ok = Thread32Next(s, &h)) if (h.th32OwnerProcessID == id) { six += h.tpBasePri == 6; seven += h.tpBasePri == 7; }
    printf("线程 底 6 有%d 底 7 %d 条\n", six >= 3, seven);
}

int main(int argc, char **argv) {
    const char *what = argc > 1 ? argv[1] : "five"; HMODULE nt = GetModuleHandleA("ntdll"); char name[64], cmd[MAX_PATH + 80], me[MAX_PATH]; STARTUPINFOA si = {sizeof si}; PROCESS_INFORMATION pi; HANDLE ready;
    setvbuf(stdout, NULL, _IONBF, 0);
    if (argc > 2 && !strcmp(what, "kid")) return kid(argv[2]);
    q = (Q)(void *)GetProcAddress(nt, "NtQueryInformationProcess"); s = (S)(void *)GetProcAddress(nt, "NtQuerySystemInformation"); qt = (void *)GetProcAddress(nt, "NtQueryInformationThread");
    t = VirtualAlloc(NULL, size, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    sprintf(name, "proctable-%lu", GetCurrentProcessId()); ready = CreateEventA(NULL, TRUE, FALSE, name); GetModuleFileNameA(NULL, me, sizeof me); sprintf(cmd, "\"%s\" kid %s", me, name);
    if (!CreateProcessA(NULL, cmd, NULL, NULL, FALSE, BELOW_NORMAL_PRIORITY_CLASS | CREATE_NO_WINDOW, NULL, NULL, &si, &pi)) return 1;
    WaitForSingleObject(ready, 10000); Sleep(200);
    if (!strcmp(what, "five")) table(5, pi.hProcess, pi.dwProcessId);
    else if (!strcmp(what, "extended")) table(57, pi.hProcess, pi.dwProcessId);
    else if (!strcmp(what, "system")) { plain(0, "空闲"); plain(4, "System"); }
    else if (!strcmp(what, "help")) toolhelp(pi.dwProcessId);
    TerminateProcess(pi.hProcess, 0); return 0;
}
