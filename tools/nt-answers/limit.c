/* SPDX-License-Identifier: MIT
 * 程序的地址到头的那一截：从上往下要、一块一块要到没有、带「地址要求」要、替孩子要，给的地址是不是都真能用
 * （查得到、改得了保护、写得进、放得掉）。文档「VirtualAlloc」「VirtualAlloc2」「MEM_ADDRESS_REQUIREMENTS」「Memory Limits for Windows」。
 * 每行一个答案：LM/<题>\t<答案>。带参数时多打地址，自己看用。
 * 自己先问一遍，再把自己抄一份、文件头里的 LARGE_ADDRESS_AWARE 翻过来，开起来再问一遍（flipped_）：2 GB 的、4 GB 的都问到。库：-lntdll */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <stddef.h>
typedef struct { DWORD64 type; ULONG64 value; } EXT;
typedef struct { void *low, *high; SIZE_T align; } REQ;
typedef NTSTATUS (NTAPI *ALLOC)(HANDLE, void **, ULONG_PTR, SIZE_T *, ULONG, ULONG);
typedef NTSTATUS (NTAPI *ALLOCEX)(HANDLE, void **, SIZE_T *, ULONG, ULONG, void *, ULONG);
typedef NTSTATUS (NTAPI *MAP)(HANDLE, HANDLE, void **, ULONG_PTR, SIZE_T, LARGE_INTEGER *, SIZE_T *, ULONG, ULONG, ULONG);
typedef NTSTATUS (NTAPI *MAPEX)(HANDLE, HANDLE, void **, LARGE_INTEGER *, SIZE_T *, ULONG, ULONG, void *, ULONG);
typedef NTSTATUS (NTAPI *UNMAP)(HANDLE, void *);
static ALLOC alloc; static ALLOCEX alloc_ex; static MAP map; static MAPEX map_ex; static UNMAP unmap;
static ULONG_PTR most; static int loud; static HANDLE section; static const char *mine = "own", *before = "";
/* 32 位的替 64 位的孩子要，没说上限：真 Windows 自己把高位砍掉，答一个用不了的地址，底座答用得了的，故意不一样。这几行只记答没答成功 */
static int cut;

static void usable(HANDLE p, void *at, SIZE_T size, ULONG_PTR limit, int view)
{
    MEMORY_BASIC_INFORMATION m; DWORD was; char c = 5, d = 0; SIZE_T n; int q, w, v;
    if (cut) { if (loud) { memset(&m, 0, sizeof m); VirtualQueryEx(p, at, &m, sizeof m); printf(" [%p %lx]", at, m.State); } if (view) unmap(p, at); else VirtualFreeEx(p, at, 0, MEM_RELEASE); return; }
    memset(&m, 0, sizeof m); q = VirtualQueryEx(p, at, &m, sizeof m) != 0;
    printf(" query=%d state=%lx base=%d size=%d", q, m.State, m.AllocationBase == at, m.RegionSize == size);
    v = VirtualProtectEx(p, at, 4096, PAGE_READONLY, &was) && VirtualProtectEx(p, at, 4096, PAGE_READWRITE, &was);
    w = WriteProcessMemory(p, (char *)at + size - 1, &c, 1, &n) && ReadProcessMemory(p, (char *)at + size - 1, &d, 1, &n) && d == 5;
    printf(" protect=%d write=%d below=%d", v, w, (ULONG_PTR)at + size - 1 <= limit);
    if (view) printf(" gone=%08lx", (ULONG)unmap(p, at)); else printf(" gone=%d", VirtualFreeEx(p, at, 0, MEM_RELEASE));
    memset(&m, 0, sizeof m); VirtualQueryEx(p, at, &m, sizeof m); printf(" then=%lx", m.State);
    if (loud) printf(" [%p]", at);
}
/* 一个进程里各种要法 */
static void every_way(const char *who, HANDLE p, ULONG_PTR limit)
{
    static const struct { const char *id; ULONG64 low, high, align; } reqs[] = {
        {"none", 0, 0, 0}, {"aligned", 0, 0, 0x400000}, {"low", 0x20000000, 0, 0}, {"high", 0, 0x5fffffff, 0}, {"past", 0, 0xffffffff, 0}, {"past_64k", 0, 0xfffeffff, 0}, {"past_2g", 0, 0x7fffffff, 0}, {"last", 0, 0x7ffeffff, 0} };
    static const SIZE_T sizes[] = {0x1000, 0x10000, 0x200000}; static const ULONG bits[] = {1, 0x7fffffff, 0x7ffeffff, 0xffffffff}; int i, j, down, far_away = sizeof(void *) == 4 && !strcmp(who, "other");
    for (i = 0; i < 3; i++) for (down = 0; down < 2; down++) {
        void *at = 0; SIZE_T n = sizes[i]; ULONG kind = MEM_RESERVE | MEM_COMMIT | (down ? MEM_TOP_DOWN : 0); NTSTATUS s;
        s = alloc(p, &at, 0, &n, kind, PAGE_READWRITE); printf("LM/%s_alloc_%lx%s\t%08lx", who, (ULONG)sizes[i], down ? "_down" : "", (ULONG)s); if (!s) usable(p, at, n, limit, 0); printf("\n");
        at = 0; n = sizes[i]; cut = far_away; s = alloc_ex(p, &at, &n, kind, PAGE_READWRITE, NULL, 0); printf("LM/%s_allocex_%lx%s\t%08lx", who, (ULONG)sizes[i], down ? "_down" : "", (ULONG)s); if (!s) usable(p, at, n, limit, 0); printf("\n"); cut = 0;
    }
    for (i = 0; i < 4; i++) {
        void *at = 0; SIZE_T n = 0x10000; NTSTATUS s = alloc(p, &at, bits[i], &n, MEM_RESERVE | MEM_COMMIT | MEM_TOP_DOWN, PAGE_READWRITE);
        printf("LM/%s_bits_%lx\t%08lx", who, bits[i], (ULONG)s); if (!s) usable(p, at, n, limit, 0); printf("\n");
    }
    for (down = 0; down < 2; down++) {
        void *at = 0; SIZE_T n = 0; LARGE_INTEGER o; NTSTATUS s; o.QuadPart = 0;
        s = map(section, p, &at, 0, 0, &o, &n, 1, down ? MEM_TOP_DOWN : 0, PAGE_READWRITE); printf("LM/%s_map%s\t%08lx", who, down ? "_down" : "", (ULONG)s); if (!s) usable(p, at, n, limit, 1); printf("\n");
        at = 0; n = 0; cut = far_away; s = map_ex(section, p, &at, &o, &n, down ? MEM_TOP_DOWN : 0, PAGE_READWRITE, NULL, 0); printf("LM/%s_mapex%s\t%08lx", who, down ? "_down" : "", (ULONG)s); if (!s) usable(p, at, n, limit, 1); printf("\n"); cut = 0;
    }
    for (i = 0; i < (int)(sizeof reqs / sizeof *reqs); i++) for (j = 0; j < 2; j++) {
        REQ r; EXT e; void *at = 0; SIZE_T n = 0x20000; LARGE_INTEGER o; NTSTATUS s; ULONG kind = j ? MEM_TOP_DOWN : 0; o.QuadPart = 0; cut = far_away && !reqs[i].high;
        r.low = (void *)(ULONG_PTR)reqs[i].low; r.high = (void *)(ULONG_PTR)reqs[i].high; r.align = (SIZE_T)reqs[i].align; e.type = 1; e.value = (ULONG_PTR)&r;
        s = alloc_ex(p, &at, &n, MEM_RESERVE | MEM_COMMIT | kind, PAGE_READWRITE, &e, 1); printf("LM/%s_allocex_req_%s%s\t%08lx", who, reqs[i].id, j ? "_down" : "", (ULONG)s);
        if (!s) { printf(" in=%d", (ULONG_PTR)at >= reqs[i].low && (!reqs[i].high || (ULONG_PTR)at + n - 1 <= reqs[i].high) && (!reqs[i].align || !((ULONG_PTR)at % reqs[i].align))); usable(p, at, n, limit, 0); } printf("\n");
        at = 0; n = 0; s = map_ex(section, p, &at, &o, &n, kind, PAGE_READWRITE, &e, 1); printf("LM/%s_mapex_req_%s%s\t%08lx", who, reqs[i].id, j ? "_down" : "", (ULONG)s);
        if (!s) { printf(" in=%d", (ULONG_PTR)at >= reqs[i].low && (!reqs[i].high || (ULONG_PTR)at + n - 1 <= reqs[i].high)); usable(p, at, n, limit, 1); } printf("\n");
    }
    cut = 0;
    /* 指定了地址又带一份空的要求 */
    { REQ r = {0}; EXT e; void *at = (void *)0x30000000; SIZE_T n = 0x10000; NTSTATUS s; e.type = 1; e.value = (ULONG_PTR)&r;
      s = alloc_ex(p, &at, &n, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE, &e, 1); printf("LM/%s_allocex_at_req_none\t%08lx", who, (ULONG)s); if (!s) usable(p, at, n, limit, 0); printf("\n"); }
    fflush(stdout);
}
/* 顶上那一截：一处一处问，指定地址要，从头走到问不到为止 */
static void the_top(const char *who, HANDLE p)
{
    typedef NTSTATUS (NTAPI *QUERY)(HANDLE, void *, ULONG, void *, SIZE_T, SIZE_T *); QUERY query = (QUERY)(void *)GetProcAddress(GetModuleHandleA("ntdll"), "NtQueryVirtualMemory");
    static const ULONG_PTR at[] = {0x7ffe0000, 0x7fff0000, 0x7fff0800, 0x7fff1000, 0x7fffffff, 0x80000000, 0xfffe0000, 0xfffeffff, 0xffff0000, 0xffffffff}; MEMORY_BASIC_INFORMATION m, last; char *walk = 0; void *u[8]; SIZE_T got; NTSTATUS s; int i;
    for (i = 0; i < 10; i++) {
        void *want = (void *)(at[i] & ~(ULONG_PTR)0xffff); SIZE_T n = 0x1000; memset(&m, 0, sizeof m); s = query(p, (void *)at[i], 0, &m, sizeof m, &got);
        printf("LM/%s_top_%lx\tquery=%08lx state=%lx protect=%lx type=%lx", who, (ULONG)at[i], (ULONG)s, m.State, m.Protect, m.Type);
        s = alloc(p, &want, 0, &n, MEM_RESERVE, PAGE_READWRITE); printf(" reserve=%08lx", (ULONG)s); if (!s) VirtualFreeEx(p, want, 0, MEM_RELEASE);
        /* 占着的那一段、映像的，两类也问一问 */
        s = query(p, (void *)at[i], 3, u, sizeof(void *) == 4 ? 28 : 48, &got); printf(" region=%08lx", (ULONG)s); if (loud) for (int j = 0; j < 6; j++) printf("[%p]", u[j]); printf(" image=%08lx\n", (ULONG)query(p, (void *)at[i], 6, u, 3 * sizeof(void *), &got));
        if (loud) printf("# base=%p allocation=%p/%lx size=%p\n", m.BaseAddress, m.AllocationBase, m.AllocationProtect, (void *)m.RegionSize);
    }
    if (sizeof(void *) == 4) {
        memset(&last, 0, sizeof last); while (!(s = query(p, walk, 0, &m, sizeof m, &got)) && m.RegionSize && (ULONG_PTR)walk + m.RegionSize > (ULONG_PTR)walk) { last = m; walk = (char *)m.BaseAddress + m.RegionSize; }
        /* 最后一段是什么不写进答案：共享数据页后面有没有别的页，一回一个样 */
        printf("LM/%s_walk\tends=%p status=%08lx\n", who, walk, (ULONG)s); if (loud) printf("# %p %lx %lx %lx\n", last.BaseAddress, last.State, last.Protect, last.Type);
    }
    fflush(stdout);
}
/* 一块一块要到没有，再全放掉：最高的到哪，有没有放不掉的 */
static void until_full(int down)
{
    ULONG count = 0, stuck = 0, bad = 0, i; ULONG_PTR top = 0; static void *all[70000]; void *p;
    while (count < 70000 && (p = VirtualAlloc(0, 0x10000, MEM_RESERVE | (down ? MEM_TOP_DOWN : 0), PAGE_READWRITE))) { all[count++] = p; if ((ULONG_PTR)p > top) top = (ULONG_PTR)p; }
    i = GetLastError();
    printf("LM/%sfull%s\terror=%lu many=%d past=%d", before, down ? "_down" : "", i, count > (most >> 16) / 2, top + 0xffff > most);
    for (i = 0; i < count; i++) { MEMORY_BASIC_INFORMATION m; if (!VirtualQuery(all[i], &m, sizeof m) || m.State != MEM_RESERVE) bad++; if (!VirtualFree(all[i], 0, MEM_RELEASE)) stuck++; }
    printf(" bad=%lu stuck=%lu\n", bad, stuck); if (loud) printf("# %lu 块，最高 %p\n", count, (void *)top); fflush(stdout);
}
static DWORD WINAPI where(void *out) { ((void **)out)[0] = &out; ((void **)out)[1] = NtCurrentTeb(); return 7; }
/* 2 GB 以下全占满：线程还开得了吗，栈在哪，dll 还装得进来吗 */
static void low_is_full(void)
{
    static void *all[40000]; ULONG count = 0, i, code = 0; void *out[2] = {0}; HANDLE t; REQ r; EXT e; SIZE_T n; NTSTATUS s; void *p;
    r.low = 0; r.high = (void *)0x7ffeffff; r.align = 0; e.type = 1; e.value = (ULONG_PTR)&r;
    do { p = 0; n = 0x10000; s = alloc_ex(GetCurrentProcess(), &p, &n, MEM_RESERVE, PAGE_READWRITE, &e, 1); if (!s) all[count++] = p; } while (!s && count < 40000);
    t = CreateThread(0, 0x10000, where, out, STACK_SIZE_PARAM_IS_A_RESERVATION, 0);
    if (t) { WaitForSingleObject(t, 10000); GetExitCodeThread(t, &code); CloseHandle(t); }
    printf("LM/%slow_is_full\t%08lx\nLM/%slow_is_full_thread\tmade=%d ran=%lu stack_high=%d teb_high=%d\n", before, (ULONG)s, before, t != 0, code, (ULONG_PTR)out[0] > 0x7fffffff, (ULONG_PTR)out[1] > 0x7fffffff);
    p = LoadLibraryA("winmm.dll"); printf("LM/%slow_is_full_dll\tmade=%d high=%d\n", before, p != 0, (ULONG_PTR)p > 0x7fffffff); if (p) FreeLibrary(p);
    p = HeapCreate(0, 0, 0); printf("LM/%slow_is_full_heap\tmade=%d", before, p != 0); if (p) { void *b = HeapAlloc(p, 0, 100); printf(" block=%d", b != 0); HeapDestroy(p); }
    for (i = 0; i < count; i++) VirtualFree(all[i], 0, MEM_RELEASE);
    printf("\n"); if (loud) printf("# %lu 块，栈 %p，TEB %p\n", count, out[0], out[1]); fflush(stdout);
}
static void child_of(const char *who, char *line)
{
    STARTUPINFOA si; PROCESS_INFORMATION p; BOOL narrow = FALSE; IMAGE_DOS_HEADER dos; IMAGE_FILE_HEADER file; PROCESS_BASIC_INFORMATION b; void *image = 0; SIZE_T n; ULONG_PTR limit;
    memset(&si, 0, sizeof si); si.cb = sizeof si;
    if (!CreateProcessA(0, line, 0, 0, FALSE, CREATE_SUSPENDED | CREATE_NO_WINDOW, 0, 0, &si, &p)) { printf("LM/%s\tno %lu\n", who, GetLastError()); return; }
    IsWow64Process(p.hProcess, &narrow); memset(&file, 0, sizeof file); memset(&b, 0, sizeof b);
    if (!NtQueryInformationProcess(p.hProcess, ProcessBasicInformation, &b, sizeof b, NULL) && b.PebBaseAddress
        && ReadProcessMemory(p.hProcess, (char *)b.PebBaseAddress + 2 * sizeof(void *), &image, sizeof image, &n)
        && ReadProcessMemory(p.hProcess, image, &dos, sizeof dos, &n)) ReadProcessMemory(p.hProcess, (char *)image + dos.e_lfanew + 4, &file, sizeof file, &n);
    /* 问不到头的（32 位问 64 位的孩子）当它要到 4 GB 以下 */
    limit = narrow && file.Machine && !(file.Characteristics & IMAGE_FILE_LARGE_ADDRESS_AWARE) ? 0x7ffeffff : narrow || sizeof(void *) == 4 ? 0xfffeffff : (ULONG_PTR)0x7ffffffeffffULL;
    printf("LM/%s\tnarrow=%d machine=%x large=%d\n", who, narrow, file.Machine, (file.Characteristics & IMAGE_FILE_LARGE_ADDRESS_AWARE) != 0);
    every_way(who, p.hProcess, limit); the_top(who, p.hProcess); TerminateProcess(p.hProcess, 0); CloseHandle(p.hThread); CloseHandle(p.hProcess);
}
/* 抄一份自己，LARGE_ADDRESS_AWARE 翻过来，开起来 */
static void flipped(const char *me)
{
    char dir[MAX_PATH], file[MAX_PATH + 40], line[MAX_PATH + 80]; HANDLE f; IMAGE_DOS_HEADER dos; DWORD n; WORD flags; STARTUPINFOA si; PROCESS_INFORMATION p; LONG at;
    GetTempPathA(sizeof dir, dir); sprintf(file, "%skeainie-limit-%lu.exe", dir, GetCurrentProcessId());
    if (!CopyFileA(me, file, FALSE)) { printf("LM/flipped\tno copy %lu\n", GetLastError()); return; }
    f = CreateFileA(file, GENERIC_READ | GENERIC_WRITE, 0, 0, OPEN_EXISTING, 0, 0); ReadFile(f, &dos, sizeof dos, &n, 0); at = dos.e_lfanew + 4 + offsetof(IMAGE_FILE_HEADER, Characteristics);
    SetFilePointer(f, at, 0, FILE_BEGIN); ReadFile(f, &flags, 2, &n, 0); flags ^= IMAGE_FILE_LARGE_ADDRESS_AWARE; SetFilePointer(f, at, 0, FILE_BEGIN); WriteFile(f, &flags, 2, &n, 0); CloseHandle(f);
    sprintf(line, "\"%s\"", file); child_of("unlike", line);
    memset(&si, 0, sizeof si); si.cb = sizeof si; sprintf(line, "\"%s\" flipped%s", file, loud ? " loud" : "");
    if (CreateProcessA(0, line, 0, 0, TRUE, 0, 0, 0, &si, &p)) { WaitForSingleObject(p.hProcess, INFINITE); GetExitCodeProcess(p.hProcess, &n); printf("LM/flipped\tended=%lx\n", n); CloseHandle(p.hThread); CloseHandle(p.hProcess); }
    else printf("LM/flipped\tno %lu\n", GetLastError());
    DeleteFileA(file); fflush(stdout);
}
int main(int argc, char **argv)
{
    HMODULE n = GetModuleHandleA("ntdll"); SYSTEM_INFO si; char me[MAX_PATH + 4]; int again = argc > 1 && !strcmp(argv[1], "flipped");
    loud = argc > 1 + again; GetSystemInfo(&si); most = (ULONG_PTR)si.lpMaximumApplicationAddress; if (again) { mine = "flipped_own"; before = "flipped_"; }
    alloc = (ALLOC)(void *)GetProcAddress(n, "NtAllocateVirtualMemory"); alloc_ex = (ALLOCEX)(void *)GetProcAddress(n, "NtAllocateVirtualMemoryEx");
    map = (MAP)(void *)GetProcAddress(n, "NtMapViewOfSection"); map_ex = (MAPEX)(void *)GetProcAddress(n, "NtMapViewOfSectionEx"); unmap = (UNMAP)(void *)GetProcAddress(n, "NtUnmapViewOfSection");
    section = CreateFileMappingA(INVALID_HANDLE_VALUE, 0, PAGE_READWRITE, 0, 0x30000, 0);
    printf("LM/%smost\t%p\n", before, (void *)most); fflush(stdout);
    every_way(mine, GetCurrentProcess(), most); the_top(mine, GetCurrentProcess());
    GetModuleFileNameA(0, me, MAX_PATH); child_of(again ? "flipped_same" : "same", me);
    if (!again) { char wide[] = "C:\\Windows\\Sysnative\\cmd.exe", narrow[] = "C:\\Windows\\SysWOW64\\cmd.exe"; child_of("other", sizeof(void *) == 4 ? wide : narrow); }
    if (most <= 0xffffffff) { until_full(1); until_full(0); }
    if (most > 0x7fffffff && most <= 0xffffffff) low_is_full();
    if (!again) flipped(me);
    return 0;
}
