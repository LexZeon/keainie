/* SPDX-License-Identifier: MIT
 * 对别的进程的内存做事（文档「VirtualAllocEx」「WriteProcessMemory」「ReadProcessMemory」「VirtualProtectEx」「VirtualQueryEx」
 * 「NtMapViewOfSection」「VirtualAlloc2」「MapViewOfFile3」）：对着挂起的子进程、跑着的、已经结束的，权限不够的。
 * 浏览器的沙箱、拦 DLL 的那一层开子进程以后就这么做。参数是 child 时是子进程自己。 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <string.h>
typedef LONG S;
#define CUR ((HANDLE)(LONG_PTR)-1)
#define NTFN(r, n, a) typedef r (NTAPI *n##_t) a; static n##_t p##n
NTFN(S, NtAllocateVirtualMemory, (HANDLE, void **, ULONG_PTR, SIZE_T *, ULONG, ULONG));
NTFN(S, NtFreeVirtualMemory, (HANDLE, void **, SIZE_T *, ULONG));
NTFN(S, NtProtectVirtualMemory, (HANDLE, void **, SIZE_T *, ULONG, ULONG *));
NTFN(S, NtQueryVirtualMemory, (HANDLE, void *, int, void *, SIZE_T, SIZE_T *));
NTFN(S, NtReadVirtualMemory, (HANDLE, void *, void *, SIZE_T, SIZE_T *));
NTFN(S, NtWriteVirtualMemory, (HANDLE, void *, const void *, SIZE_T, SIZE_T *));
NTFN(S, NtMapViewOfSection, (HANDLE, HANDLE, void **, ULONG_PTR, SIZE_T, LARGE_INTEGER *, SIZE_T *, int, ULONG, ULONG));
NTFN(S, NtUnmapViewOfSection, (HANDLE, void *));
NTFN(S, NtFlushInstructionCache, (HANDLE, void *, SIZE_T));
NTFN(S, NtFlushVirtualMemory, (HANDLE, void **, SIZE_T *, void *));
NTFN(S, NtQIP, (HANDLE, int, void *, ULONG, ULONG *));
NTFN(void *, VirtualAlloc2, (HANDLE, void *, SIZE_T, ULONG, ULONG, void *, ULONG));
NTFN(void *, MapViewOfFile3, (HANDLE, HANDLE, void *, ULONG64, SIZE_T, ULONG, ULONG, void *, ULONG));
#define SAY(name, ...) do { printf("答 XM/" name " "); printf(__VA_ARGS__); printf("\n"); fflush(stdout); } while (0)
#define C(s) ((unsigned long)(ULONG)(s))

static int child(void)
{
    /* 父进程把要看的地方写在名字固定的这个变量里 */
    extern volatile ULONG64 told[4];
    int bad = 0;
    char *text = (char *)told[0];
    if (!text || strcmp(text, "from the parent")) bad |= 1;
    int (*code)(void) = (int (*)(void))told[1];
    if (!code || code() != 1234) bad |= 2;
    volatile LONG *shared = (volatile LONG *)told[2];
    if (!shared || shared[0] != 77) bad |= 4;
    if (shared) shared[1] = 88;
    HANDLE go = OpenEventA(SYNCHRONIZE, FALSE, "xmem_go"), up = OpenEventA(EVENT_MODIFY_STATE, FALSE, "xmem_up");
    text[0] = 'F';
    SetEvent(up);
    WaitForSingleObject(go, 20000);
    return 100 + bad;
}
__declspec(dllexport) volatile ULONG64 told[4];

static const char *state(ULONG v) { return v == MEM_COMMIT ? "commit" : v == MEM_RESERVE ? "reserve" : v == MEM_FREE ? "free" : "?"; }
static void query(HANDLE p, void *at, const char *name)
{
    MEMORY_BASIC_INFORMATION m = { 0 }; SIZE_T r = 0;
    S s = pNtQueryVirtualMemory(p, at, 0, &m, sizeof(m), &r);
    if (s) { printf("答 XM/%s %08lx\n", name, C(s)); return; }
    printf("答 XM/%s 0 got=%d state=%s protect=%lx type=%lx size=%llx from_alloc=%llx\n", name, (int)r, state(m.State), m.State == MEM_FREE ? 1 : m.Protect, m.Type,
           m.State == MEM_FREE ? 0ull : (unsigned long long)m.RegionSize, m.State == MEM_FREE ? 0ull : (unsigned long long)((char *)m.BaseAddress - (char *)m.AllocationBase));
}

int main(int argc, char **argv)
{
    if (argc > 1 && !strcmp(argv[1], "child")) return child();
    HMODULE nt = GetModuleHandleA("ntdll"), kb = GetModuleHandleA("kernelbase");
#define G(n) p##n = (n##_t)(void *)GetProcAddress(nt, #n)
    G(NtAllocateVirtualMemory); G(NtFreeVirtualMemory); G(NtProtectVirtualMemory); G(NtQueryVirtualMemory); G(NtReadVirtualMemory); G(NtWriteVirtualMemory);
    G(NtMapViewOfSection); G(NtUnmapViewOfSection); G(NtFlushInstructionCache); G(NtFlushVirtualMemory);
    pNtQIP = (NtQIP_t)(void *)GetProcAddress(nt, "NtQueryInformationProcess");
    pVirtualAlloc2 = (VirtualAlloc2_t)(void *)GetProcAddress(kb, "VirtualAlloc2");
    pMapViewOfFile3 = (MapViewOfFile3_t)(void *)GetProcAddress(kb, "MapViewOfFile3");
    HANDLE go = CreateEventA(NULL, TRUE, FALSE, "xmem_go"), up = CreateEventA(NULL, TRUE, FALSE, "xmem_up");
    char me[MAX_PATH], line[MAX_PATH + 20];
    GetModuleFileNameA(NULL, me, MAX_PATH);
    snprintf(line, sizeof(line), "\"%s\" child", me);
    STARTUPINFOA si = { sizeof(si) }; PROCESS_INFORMATION pi;
    if (!CreateProcessA(NULL, line, NULL, NULL, FALSE, CREATE_SUSPENDED, NULL, NULL, &si, &pi)) { SAY("create", "%lu", GetLastError()); return 1; }
    HANDLE p = pi.hProcess;
    S s; SIZE_T n; ULONG old, got; void *at; SIZE_T size;

    /* 要、写、读回来、改保护、问 */
    at = NULL; size = 0x3000; s = pNtAllocateVirtualMemory(p, &at, 0, &size, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
    char *text = at; SAY("alloc", "%08lx size=%llx got=%d", C(s), (unsigned long long)size, at != NULL);
    n = 0xa5; s = pNtWriteVirtualMemory(p, text, "from the parent", 16, &n); SAY("write", "%08lx n=%llx", C(s), (unsigned long long)n);
    char back[0x40] = { 0 }; n = 0xa5; s = pNtReadVirtualMemory(p, text, back, 0x20, &n); SAY("read", "%08lx n=%llx %s tail=%d", C(s), (unsigned long long)n, back, back[0x1f]);
    query(p, text, "query"); query(p, text + 0x1000, "query_second"); query(p, text + 0x3000, "query_after");
    { MEMORY_BASIC_INFORMATION m; SAY("not_here", "%d", VirtualQuery(text, &m, sizeof(m)) && m.State == MEM_COMMIT && m.AllocationBase == text && m.RegionSize == 0x3000); }
    at = text + 0x1010; size = 0x10; old = 0; s = pNtProtectVirtualMemory(p, &at, &size, PAGE_READONLY, &old);
    SAY("protect", "%08lx at=%llx size=%llx old=%lx", C(s), (unsigned long long)((char *)at - text), (unsigned long long)size, old);
    query(p, text, "query_split"); query(p, text + 0x1000, "query_readonly");
    n = 0xa5; s = pNtWriteVirtualMemory(p, text + 0x1000, "x", 1, &n); SAY("write_readonly_nt", "%08lx n=%llx", C(s), (unsigned long long)n);
    SetLastError(0); n = 0xa5; { BOOL ok = WriteProcessMemory(p, text + 0x1000, "x", 1, &n); SAY("write_readonly_w32", "%d e=%lu n=%llx", ok, GetLastError(), (unsigned long long)n); }
    /* 跨到没有的地方 */
    { static char big[0x4000]; memset(big, 7, sizeof(big));
      n = 0xa5; s = pNtReadVirtualMemory(p, text + 0x2000, big, 0x2000, &n); SAY("read_past", "%08lx n=%llx first=%d after=%d", C(s), (unsigned long long)n, big[0], big[0x1000]);
      n = 0xa5; s = pNtReadVirtualMemory(p, text + 0x3000, big, 0x10, &n); SAY("read_free", "%08lx n=%llx", C(s), (unsigned long long)n);
      n = 0xa5; s = pNtWriteVirtualMemory(p, text + 0x2000, big, 0x2000, &n); SAY("write_past", "%08lx n=%llx", C(s), (unsigned long long)n);
      SetLastError(0); n = 0xa5; { BOOL ok = ReadProcessMemory(p, text + 0x2000, big, 0x2000, &n); SAY("read_past_w32", "%d e=%lu n=%llx", ok, GetLastError(), (unsigned long long)n); } }
    /* 自己这边的缓冲区坏了 */
    n = 0xa5; s = pNtReadVirtualMemory(p, text, (void *)8, 0x10, &n); SAY("read_bad_buffer", "%08lx n=%llx", C(s), (unsigned long long)n);
    n = 0xa5; s = pNtWriteVirtualMemory(p, text, (void *)8, 0x10, &n); SAY("write_bad_buffer", "%08lx n=%llx", C(s), (unsigned long long)n);
    s = pNtAllocateVirtualMemory(p, NULL, 0, &size, MEM_COMMIT, PAGE_READWRITE); SAY("alloc_null", "%08lx", C(s));
    s = pNtReadVirtualMemory(p, text, back, 0, NULL); SAY("read_nothing", "%08lx", C(s));
    /* 大块：一次 5 MB */
    { SIZE_T big = 0x500000; at = NULL; size = big; s = pNtAllocateVirtualMemory(p, &at, 0, &size, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE); SAY("alloc_big", "%08lx", C(s));
      unsigned *from = VirtualAlloc(NULL, big, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE), *to = VirtualAlloc(NULL, big, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
      for (SIZE_T i = 0; i < big / 4; i++) from[i] = (unsigned)i * 2654435761u;
      n = 0; s = pNtWriteVirtualMemory(p, at, from, big, &n); SAY("write_big", "%08lx n=%llx", C(s), (unsigned long long)n);
      n = 0; s = pNtReadVirtualMemory(p, at, to, big, &n); SAY("read_big", "%08lx n=%llx same=%d", C(s), (unsigned long long)n, !memcmp(from, to, big));
      size = 0; s = pNtFreeVirtualMemory(p, &at, &size, MEM_RELEASE); SAY("free_big", "%08lx size=%llx", C(s), (unsigned long long)size);
      size = 0; s = pNtFreeVirtualMemory(p, &at, &size, MEM_RELEASE); SAY("free_again", "%08lx", C(s)); }
    /* 代码：写进去，改成能跑的 */
    at = NULL; size = 0x1000; s = pNtAllocateVirtualMemory(p, &at, 0, &size, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE); char *code = at;
    s = pNtWriteVirtualMemory(p, code, "\xb8\xd2\x04\x00\x00\xc3", 6, NULL);
    size = 0x1000; s = pNtProtectVirtualMemory(p, &at, &size, PAGE_EXECUTE_READ, &old); SAY("protect_code", "%08lx old=%lx", C(s), old);
    s = pNtFlushInstructionCache(p, code, 6); SAY("flush_code", "%08lx", C(s));
    /* 共享内存：同一块两边都映射 */
    HANDLE m = CreateFileMappingA(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 0x20000, NULL);
    volatile LONG *mine = MapViewOfFile(m, FILE_MAP_ALL_ACCESS, 0, 0, 0); mine[0] = 77;
    at = NULL; size = 0; LARGE_INTEGER off = { .QuadPart = 0 };
    s = pNtMapViewOfSection(m, p, &at, 0, 0, &off, &size, 2, 0, PAGE_READWRITE); void *theirs = at; SAY("map", "%08lx size=%llx", C(s), (unsigned long long)size);
    query(p, theirs, "query_map");
    at = NULL; size = 0x1000; off.QuadPart = 0x10000; s = pNtMapViewOfSection(m, p, &at, 0, 0, &off, &size, 2, 0, PAGE_READONLY); SAY("map_part", "%08lx size=%llx", C(s), (unsigned long long)size);
    query(p, at, "query_map_part");
    { SIZE_T all = 0; IO_STATUS_BLOCK io; void *w = theirs; s = pNtFlushVirtualMemory(p, &w, &all, &io); SAY("flush_map", "%08lx size=%llx", C(s), (unsigned long long)all); }
    s = pNtUnmapViewOfSection(p, at); SAY("unmap_part", "%08lx", C(s)); s = pNtUnmapViewOfSection(p, at); SAY("unmap_again", "%08lx", C(s));
    { HANDLE ro; DuplicateHandle(CUR, m, CUR, &ro, SECTION_MAP_READ, FALSE, 0); at = NULL; size = 0; off.QuadPart = 0; s = pNtMapViewOfSection(ro, p, &at, 0, 0, &off, &size, 2, 0, PAGE_READWRITE); SAY("map_no_right", "%08lx", C(s)); CloseHandle(ro); }
    /* 带要求的：放在 4 GB 以下、64 KB 对齐 */
    { struct { void *low, *high; SIZE_T align; } want = { NULL, (void *)0x7fffffff, 0 }; struct { ULONG64 type; void *what; } ext = { 1, &want };
      SetLastError(0); void *a = pVirtualAlloc2(p, NULL, 0x2000, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE, &ext, 1); SAY("alloc2_low", "%d e=%lu", a && (ULONG64)a < 0x80000000u, GetLastError()); if (a) query(p, a, "query_low");
      SetLastError(0); a = pMapViewOfFile3(m, p, NULL, 0, 0, 0, PAGE_READONLY, &ext, 1); SAY("map3_low", "%d e=%lu", a && (ULONG64)a < 0x80000000u, GetLastError()); if (a) query(p, a, "query_map3"); }
    /* 映像在那边的哪里、叫什么 */
    { PROCESS_BASIC_INFORMATION b; s = pNtQIP(p, 0, &b, sizeof(b), &got); void *base = NULL; n = 0; s = pNtReadVirtualMemory(p, (char *)b.PebBaseAddress + 0x10, &base, 8, &n);
      SAY("peb_image", "%08lx n=%llx", C(s), (unsigned long long)n); short mz = 0; pNtReadVirtualMemory(p, base, &mz, 2, NULL); SAY("image_header", "%x same_base=%d", mz, base == (void *)GetModuleHandleA(NULL));
      ULONG64 to[4] = { (ULONG64)text, (ULONG64)code, (ULONG64)theirs, 0 };
      s = pNtWriteVirtualMemory(p, (char *)base + ((char *)told - (char *)GetModuleHandleA(NULL)), to, sizeof(to), &n); SAY("tell", "%08lx", C(s));
      query(p, base, "query_image");
      ULONG64 name[0x120]; SIZE_T room = 0; memset(name, 0, sizeof(name)); s = pNtQueryVirtualMemory(p, base, 2, name, sizeof(name), &room); UNICODE_STRING *u = (UNICODE_STRING *)name;
      SAY("mapped_name", "%08lx inside=%d exe=%d", C(s), (BYTE *)u->Buffer == (BYTE *)name + 16, !s && u->Length > 8 && !_wcsnicmp(u->Buffer + u->Length / 2 - 4, L".exe", 4));
      SAY("mapped_name_sizes", "ret=%d room=%d zero=%d", room == 16 + u->Length + 2, u->MaximumLength == u->Length + 2, u->Buffer[u->Length / 2] == 0);
      SIZE_T whole = room; room = 0; s = pNtQueryVirtualMemory(p, base, 2, name, 0x20, &room); SAY("mapped_name_short", "%08lx ret=%d", C(s), room == whole);
      room = 0; s = pNtQueryVirtualMemory(p, base, 2, name, 8, &room); SAY("mapped_name_tiny", "%08lx ret=%d", C(s), room == whole);
      room = 77; s = pNtQueryVirtualMemory(p, NULL, 2, name, sizeof(name), &room); SAY("mapped_name_nothing", "%08lx untouched=%d", C(s), room == 77);
      HANDLE me = GetCurrentProcess(), plain = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 0x3000, NULL); void *at = MapViewOfFile(plain, FILE_MAP_WRITE, 0, 0, 0); room = 77; s = pNtQueryVirtualMemory(me, at, 2, name, sizeof(name), &room); SAY("mapped_name_no_file", "%08lx untouched=%d", C(s), room == 77); UnmapViewOfFile(at); CloseHandle(plain);
      WCHAR own[MAX_PATH]; GetModuleFileNameW(NULL, own, MAX_PATH); HANDLE f = CreateFileW(own, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL), data = CreateFileMappingW(f, NULL, PAGE_READONLY, 0, 0, NULL); at = MapViewOfFile(data, FILE_MAP_READ, 0, 0, 0);
      memset(name, 0, sizeof(name)); s = pNtQueryVirtualMemory(me, (BYTE *)at + 0x1234, 2, name, sizeof(name), NULL); SAY("mapped_name_data", "%08lx device=%d exe=%d", C(s), !s && !wcsncmp(u->Buffer, L"\\Device\\HarddiskVolume", 22), !s && u->Length > 8 && !_wcsnicmp(u->Buffer + u->Length / 2 - 4, L".exe", 4)); UnmapViewOfFile(at); CloseHandle(data); CloseHandle(f); }
    { ULONG64 name[0x120]; memset(name, 0, sizeof(name)); s = pNtQIP(p, 27, name, sizeof(name), &got); UNICODE_STRING *u = (UNICODE_STRING *)name;
      SAY("image_name", "%08lx inside=%d exe=%d", C(s), (BYTE *)u->Buffer == (BYTE *)name + 16, !s && u->Length > 8 && !_wcsnicmp(u->Buffer + u->Length / 2 - 4, L".exe", 4)); }
    { WCHAR w[MAX_PATH]; DWORD len = MAX_PATH; BOOL ok = QueryFullProcessImageNameW(p, 0, w, &len); SAY("full_name", "%d exe=%d", ok, ok && len > 4 && !_wcsicmp(w + len - 4, L".exe")); }
    { ULONG64 v = 0xa5; s = pNtQIP(p, 26, &v, 8, &got); SAY("wow64", "%08lx %llx %lu", C(s), (unsigned long long)v, s ? 0 : got); }
    { ULONG v = 0xa5; s = pNtQIP(p, 24, &v, 4, &got); SAY("session", "%08lx", C(s)); s = pNtQIP(p, 7777, &v, 4, &got); SAY("class_unknown", "%08lx", C(s)); }
    { BOOL dep = 9; DWORD flags = 9; SetLastError(0); BOOL ok = GetProcessDEPPolicy(p, &flags, &dep); SAY("dep", "%d %lx %d e=%lu", ok, flags, dep, GetLastError()); }

    /* 权限不够的句柄 */
    { DWORD id = pi.dwProcessId; HANDLE q = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, id), r = OpenProcess(PROCESS_VM_READ, FALSE, id), w = OpenProcess(PROCESS_VM_WRITE, FALSE, id), o = OpenProcess(PROCESS_VM_OPERATION, FALSE, id);
      char b[4]; s = pNtReadVirtualMemory(q, text, b, 4, NULL); SAY("limited_read", "%08lx", C(s)); s = pNtReadVirtualMemory(r, text, b, 4, NULL); SAY("vmread_read", "%08lx", C(s));
      s = pNtWriteVirtualMemory(w, text + 0x20, b, 4, NULL); SAY("vmwrite_write", "%08lx", C(s)); s = pNtWriteVirtualMemory(o, text + 0x20, b, 4, NULL); SAY("vmoperation_write", "%08lx", C(s));
      SetLastError(0); { BOOL ok = WriteProcessMemory(w, text + 0x20, b, 4, NULL); SAY("vmwrite_write_w32", "%d e=%lu", ok, GetLastError()); }
      at = NULL; size = 0x1000; s = pNtAllocateVirtualMemory(w, &at, 0, &size, MEM_RESERVE, PAGE_READWRITE); SAY("vmwrite_alloc", "%08lx", C(s)); at = NULL; size = 0x1000; s = pNtAllocateVirtualMemory(o, &at, 0, &size, MEM_RESERVE, PAGE_READWRITE); SAY("vmoperation_alloc", "%08lx", C(s));
      query(q, text, "limited_query"); query(r, text, "vmread_query"); s = pNtFlushInstructionCache(q, text, 4); SAY("limited_flush_code", "%08lx", C(s)); s = pNtFlushInstructionCache(w, text, 4); SAY("vmwrite_flush_code", "%08lx", C(s));
      at = NULL; size = 0; off.QuadPart = 0; s = pNtMapViewOfSection(m, w, &at, 0, 0, &off, &size, 2, 0, PAGE_READONLY); SAY("vmwrite_map", "%08lx", C(s)); s = pNtUnmapViewOfSection(w, theirs); SAY("vmwrite_unmap", "%08lx", C(s));
      CloseHandle(q); CloseHandle(r); CloseHandle(w); CloseHandle(o); }

    /* 放开，它自己核对 */
    ResumeThread(pi.hThread); SAY("up", "%lu", WaitForSingleObject(up, 20000));
    SAY("shared_back", "%ld", mine[1]); memset(back, 0, sizeof(back)); s = pNtReadVirtualMemory(p, text, back, 0x10, &n); SAY("read_running", "%08lx %s", C(s), back);
    /* 它在跑的时候两边一起要、还，不乱 */
    { int bad = 0; for (int i = 0; i < 200; i++) { void *a = VirtualAllocEx(p, NULL, 0x10000, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE); int v = i, r = -1; if (!a || !WriteProcessMemory(p, a, &v, 4, NULL) || !ReadProcessMemory(p, a, &r, 4, NULL) || r != i || !VirtualFreeEx(p, a, 0, MEM_RELEASE)) bad++; } SAY("many", "bad=%d", bad); }
    SetEvent(go); WaitForSingleObject(p, 20000); DWORD code_out = 0; GetExitCodeProcess(p, &code_out); SAY("child", "%lu", code_out);

    /* 已经结束的 */
    at = NULL; size = 0x1000; s = pNtAllocateVirtualMemory(p, &at, 0, &size, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE); SAY("gone_alloc", "%08lx", C(s));
    n = 0xa5; s = pNtReadVirtualMemory(p, text, back, 4, &n); SAY("gone_read", "%08lx n=%llx", C(s), (unsigned long long)n); n = 0xa5; s = pNtWriteVirtualMemory(p, text, back, 4, &n); SAY("gone_write", "%08lx n=%llx", C(s), (unsigned long long)n);
    query(p, text, "gone_query"); at = text; size = 0x1000; s = pNtProtectVirtualMemory(p, &at, &size, PAGE_READONLY, &old); SAY("gone_protect", "%08lx", C(s));
    at = text; size = 0; s = pNtFreeVirtualMemory(p, &at, &size, MEM_RELEASE); SAY("gone_free", "%08lx", C(s));
    at = NULL; size = 0; off.QuadPart = 0; s = pNtMapViewOfSection(m, p, &at, 0, 0, &off, &size, 2, 0, PAGE_READONLY); SAY("gone_map", "%08lx", C(s)); s = pNtUnmapViewOfSection(p, theirs); SAY("gone_unmap", "%08lx", C(s));
    s = pNtFlushInstructionCache(p, code, 4); SAY("gone_flush_code", "%08lx", C(s));
    { ULONG64 v = 0xa5; s = pNtQIP(p, 26, &v, 8, &got); SAY("gone_wow64", "%08lx %llx", C(s), (unsigned long long)v); ULONG64 name[0x120]; s = pNtQIP(p, 27, name, sizeof(name), &got); SAY("gone_image_name", "%08lx", C(s)); }
    return 0;
}
