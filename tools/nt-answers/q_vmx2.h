/* SPDX-License-Identifier: MIT
 * 占位、地址要求、写监视再问一批：两路各写了一份实现，合成一份时写得不一样、又都没问过的地方（接着 q_vmx.h，用它的函数）。只问 64 位。
 * 依据同 q_vmx.h；映像的机器见「MapViewOfFile3」「MEM_EXTENDED_PARAMETER_TYPE」的 MemExtendedParameterImageMachine，recv 见「recv」。 */
#define VX_HOLD (MEM_RESERVE | VX_RESERVE_PLACEHOLDER)
#define VX_SWAP (MEM_RESERVE | VX_REPLACE_PLACEHOLDER)
/* 范围里能放在哪：成了说离最低处多远 */
static void vx_where(const char *id, ULONG64 low, ULONG64 high, ULONG64 align, SIZE_T size, ULONG more)
{
    VX_RANGE r = { low, high, align }; VX_PARAM p = { 1, (ULONG_PTR)&r }; void *at = NULL; SIZE_T n = size;
    NTS s = vx_NtAllocateVirtualMemoryEx(CUR, &at, &n, MEM_RESERVE | more, PAGE_READWRITE, &p, 1);
    if (s) { SAY(id, "%08lX", CODE(s)); return; }
    SAY(id, "%08lX at=%llx", CODE(s), (unsigned long long)((ULONG_PTR)at - low)); VirtualFree(at, 0, MEM_RELEASE);
}
static void vx_take(ULONG_PTR at, SIZE_T n) { void *b = (void *)at; NTS s = vx_NtAllocateVirtualMemoryEx(CUR, &b, &n, MEM_RESERVE, PAGE_NOACCESS, NULL, 0); if (s) fprintf(stderr, "占不下 %llx：%08lX\n", (unsigned long long)at, CODE(s)); }
/* 映射一次就放掉：成没成（映像放在哪都算成）、多大 */
static void vx_map_once(const char *id, HANDLE sec, void *base, SIZE_T size, ULONG kind, ULONG protect, VX_PARAM *p, ULONG count)
{
    void *at = base; SIZE_T n = size; LARGE_INTEGER o; o.QuadPart = 0; NTS s = vx_NtMapViewOfSectionEx(sec, CUR, &at, &o, &n, kind, protect, p, count);
    if (s < 0) { SAY(id, "%08lX", CODE(s)); return; }
    SAY(id, "ok size=%llx", (unsigned long long)n); vx_NtUnmapViewOfSectionEx(CUR, at, 0);
}
static void vx_map_in(const char *id, HANDLE sec, void *base, ULONG64 low, ULONG64 high, ULONG64 align) { VX_RANGE r = { low, high, align }; VX_PARAM p = { 1, (ULONG_PTR)&r }; vx_map_once(id, sec, base, 0, 0, PAGE_READWRITE, &p, 1); }
static void vx_map_old(const char *id, HANDLE sec, ULONG protect)
{
    void *at = NULL; SIZE_T n = 0; NTS s = pNtMapViewOfSection(sec, CUR, &at, 0, 0, NULL, &n, 2, 0, protect); SAY(id, "%08lX", CODE(s)); if (s >= 0) UnmapViewOfFile(at);
}
static void vx_swap(const char *id, ULONG kind, ULONG protect)
{
    BYTE *p = vx_holder(0x20000); void *list[8]; ULONG_PTR k = 8; ULONG g; NTS s = vx_put(p, 0x20000, kind, protect, NULL), w = -1;
    if (!s && kind & MEM_WRITE_WATCH && kind & MEM_COMMIT) { p[0x3000] = 1; w = vx_NtGetWriteWatch(CUR, 0, p, 0x20000, list, &k, &g); }
    if (w) SAY(id, "%08lX %s", CODE(s), vx_what(p, p)); else SAY(id, "%08lX watched=%d", CODE(s), k == 1 && list[0] == p + 0x3000);
    VirtualFree(p, 0, MEM_RELEASE);
}
static void vx_hold(const char *id, ULONG kind) { void *at = NULL; SIZE_T n = 0x20000; NTS s = vx_NtAllocateVirtualMemoryEx(CUR, &at, &n, kind, PAGE_NOACCESS, NULL, 0); SAY(id, "%08lX", CODE(s)); if (!s) VirtualFree(at, 0, MEM_RELEASE); }
static void q_vmx2_range(void)
{
    /* 最高到哪加 1 只要齐一页；对齐以后放不下是参数错 */
    vx_where("NtAllocateVirtualMemoryEx/high_odd", 0, 0x123457ff, 0, 0x1000, 0); vx_where("NtAllocateVirtualMemoryEx/high_page_exact", 0x360000000000, 0x360000002fff, 0, 0x3000, 0); vx_where("NtAllocateVirtualMemoryEx/high_page_small", 0x360000000000, 0x360000002fff, 0, 0x4000, 0);
    vx_where("NtAllocateVirtualMemoryEx/aligned_past_end", 0x370000010000, 0x3700000fffff, 0x100000, 0x10000, 0); vx_where("NtAllocateVirtualMemoryEx/aligned_too_long", 0x370000010000, 0x37000010ffff, 0x100000, 0x20000, 0);
    /* 占满了：没地方；正好只有一处的，和指定了地址一样答 */
    vx_take(0x360000000000, 0x40000);
    vx_where("NtAllocateVirtualMemoryEx/full_exact", 0x360000000000, 0x36000000ffff, 0, 0x10000, 0); vx_where("NtAllocateVirtualMemoryEx/full_exact_small", 0x360000000000, 0x36000000ffff, 0, 0x1000, 0); vx_where("NtAllocateVirtualMemoryEx/full_wide", 0x360000000000, 0x36000003ffff, 0, 0x10000, 0);
    vx_where("NtAllocateVirtualMemoryEx/full_wide_top_down", 0x360000000000, 0x36000003ffff, 0, 0x10000, MEM_TOP_DOWN); vx_where("NtAllocateVirtualMemoryEx/full_all", 0x360000000000, 0x36000003ffff, 0, 0x40000, 0); vx_where("NtAllocateVirtualMemoryEx/full_aligned", 0x360000000000, 0x36000003ffff, 0x20000, 0x10000, 0);
    vx_where("NtAllocateVirtualMemoryEx/half_no_room", 0x360000000000, 0x36000004ffff, 0, 0x20000, 0); vx_where("NtAllocateVirtualMemoryEx/half_room", 0x360000000000, 0x36000004ffff, 0, 0x10000, 0); vx_where("NtAllocateVirtualMemoryEx/half_room_aligned", 0x360000000000, 0x36000004ffff, 0x20000, 0x10000, 0);
    vx_where("NtAllocateVirtualMemoryEx/half_top_down", 0x360000000000, 0x36000005ffff, 0, 0x10000, MEM_TOP_DOWN);
    /* 头 64 KB 谁也占不了：不是参数错 */
    vx_where("NtAllocateVirtualMemoryEx/low_first_64k", 0, 0xffff, 0, 0x1000, 0); vx_where("NtAllocateVirtualMemoryEx/low_one_slot", 0, 0xffff, 0, 0x10000, 0); vx_where("NtAllocateVirtualMemoryEx/low_two_slots", 0, 0x1ffff, 0, 0x20000, 0); vx_where("NtAllocateVirtualMemoryEx/low_too_big", 0, 0xffff, 0, 0x20000, 0);
    VirtualFree((void *)0x360000000000, 0, MEM_RELEASE);
}
static void q_vmx2_swap(void)
{
    BYTE *p; char b[200];
    vx_swap("NtAllocateVirtualMemoryEx/swap_top_down", VX_SWAP | MEM_COMMIT | MEM_TOP_DOWN, PAGE_READWRITE); vx_swap("NtAllocateVirtualMemoryEx/swap_watch", VX_SWAP | MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE); vx_swap("NtAllocateVirtualMemoryEx/swap_watch_reserve", VX_SWAP | MEM_WRITE_WATCH, PAGE_READWRITE);
    vx_swap("NtAllocateVirtualMemoryEx/swap_large", VX_SWAP | MEM_COMMIT | MEM_LARGE_PAGES, PAGE_READWRITE); vx_swap("NtAllocateVirtualMemoryEx/swap_and_hold", VX_SWAP | VX_HOLD, PAGE_NOACCESS); vx_swap("NtAllocateVirtualMemoryEx/swap_writecopy", VX_SWAP | MEM_COMMIT, PAGE_WRITECOPY);
    vx_hold("NtAllocateVirtualMemoryEx/hold_watch", VX_HOLD | MEM_WRITE_WATCH); vx_hold("NtAllocateVirtualMemoryEx/hold_large", VX_HOLD | MEM_LARGE_PAGES); vx_hold("NtAllocateVirtualMemoryEx/hold_physical", VX_HOLD | MEM_PHYSICAL);
    p = vx_holder(0x20000); vx_put(p + 0x800, 0x1f800, VX_SWAP | MEM_COMMIT, PAGE_READWRITE, b); SAY("NtAllocateVirtualMemoryEx/swap_odd_base", "%s", b); vx_put(p, 0x1f800, VX_SWAP | MEM_COMMIT, PAGE_READWRITE, b); SAY("NtAllocateVirtualMemoryEx/swap_odd_size", "%s", b); VirtualFree(p, 0, MEM_RELEASE);
}
static void q_vmx2_map(void)
{
    HANDLE sec = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 0x40000, NULL), res = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE | SEC_RESERVE, 0, 0x40000, NULL), img, f; WCHAR self[MAX_PATH]; BYTE *p; char b[200];
    static const struct { const char *id; ULONG64 type, value; } t[] = { { "NtMapViewOfSectionEx/numa_0", 2, 0 }, { "NtMapViewOfSectionEx/numa_77", 2, 77 }, { "NtMapViewOfSectionEx/type_3", 3, 0 }, { "NtMapViewOfSectionEx/type_4", 4, 0 }, { "NtMapViewOfSectionEx/flags_0", 5, 0 }, { "NtMapViewOfSectionEx/flags_1", 5, 1 },
        { "NtMapViewOfSectionEx/flags_40", 5, 0x40 }, { "NtMapViewOfSectionEx/machine_0", 6, 0 }, { "NtMapViewOfSectionEx/machine_x64", 6, 0x8664 } };
    static const struct { const char *id; ULONG64 value; } m[] = { { "NtMapViewOfSectionEx/image_machine_0", 0 }, { "NtMapViewOfSectionEx/image_machine_x64", 0x8664 }, { "NtMapViewOfSectionEx/image_machine_x86", 0x14c }, { "NtMapViewOfSectionEx/image_machine_arm64", 0xaa64 } };
    static const struct { const char *id; ULONG kind, protect; } k[] = { { "NtMapViewOfSectionEx/kind_reserve", MEM_RESERVE, 4 }, { "NtMapViewOfSectionEx/kind_large", MEM_LARGE_PAGES, 4 }, { "NtMapViewOfSectionEx/kind_commit", MEM_COMMIT, 4 }, { "NtMapViewOfSectionEx/kind_top_down", MEM_TOP_DOWN, 4 },
        { "NtMapViewOfSectionEx/unknown_protect", 0, 0x1004 }, { "NtMapViewOfSectionEx/two_protects", 0, 6 }, { "NtMapViewOfSectionEx/no_protect", 0, 0 }, { "NtMapViewOfSectionEx/two_and_unknown", 0, 0x1006 } };
    for (unsigned i = 0; i < sizeof(t) / sizeof(t[0]); i++) { VX_PARAM e = { t[i].type, t[i].value }; vx_map_once(t[i].id, sec, NULL, 0, 0, PAGE_READWRITE, &e, 1); }
    for (unsigned i = 0; i < sizeof(k) / sizeof(k[0]); i++) vx_map_once(k[i].id, sec, NULL, 0, k[i].kind, k[i].protect, NULL, 0);
    vx_map_once("NtMapViewOfSectionEx/reserved_section", res, NULL, 0, 0, PAGE_READWRITE, NULL, 0); vx_map_once("NtMapViewOfSectionEx/reserved_section_reserve", res, NULL, 0, MEM_RESERVE, PAGE_READWRITE, NULL, 0);
    GetModuleFileNameW(NULL, self, MAX_PATH); f = CreateFileW(self, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL); img = CreateFileMappingW(f, NULL, PAGE_READONLY | SEC_IMAGE, 0, 0, NULL);
    for (unsigned i = 0; i < sizeof(m) / sizeof(m[0]); i++) { void *at = NULL; SIZE_T n = 0; VX_PARAM e = { 6, m[i].value }; NTS s = vx_NtMapViewOfSectionEx(img, CUR, &at, NULL, &n, 0, PAGE_READONLY, &e, 1); if (s < 0) SAY(m[i].id, "%08lX", CODE(s)); else { SAY(m[i].id, "ok"); vx_NtUnmapViewOfSectionEx(CUR, at, 0); } }
    CloseHandle(img); CloseHandle(f);
    /* 范围里放不下，占满了还是太小都是没地方；对齐写 64 KB 也不行 */
    vx_take(0x370000000000, 0x80000);
    vx_map_in("NtMapViewOfSectionEx/full_exact", sec, NULL, 0x370000000000, 0x37000003ffff, 0); vx_map_in("NtMapViewOfSectionEx/full_wide", sec, NULL, 0x370000000000, 0x37000007ffff, 0); vx_map_in("NtMapViewOfSectionEx/window_too_small", sec, NULL, 0x370000000000, 0x37000002ffff, 0); vx_map_in("NtMapViewOfSectionEx/low", sec, NULL, 0, 0x3ffff, 0);
    vx_map_in("NtMapViewOfSectionEx/align_64k", sec, NULL, 0, 0, 0x10000); vx_map_in("NtMapViewOfSectionEx/base_and_range", sec, (void *)0x380000000000, 0x380000000000, 0x38000fffffff, 0); vx_map_in("NtMapViewOfSectionEx/base_and_zero_range", sec, (void *)0x380000000000, 0, 0, 0);
    VirtualFree((void *)0x370000000000, 0, MEM_RELEASE);
    /* 盖在占位上：大小往上取到整页，从高处放、范围都不能一起要 */
    p = vx_holder(0x20000);
    vx_map(sec, p, 0x20000, 0, VX_REPLACE_PLACEHOLDER | MEM_TOP_DOWN, PAGE_READWRITE, b); SAY("NtMapViewOfSectionEx/replace_top_down", "%s", b); vx_map(sec, p + 0x800, 0x1f800, 0, VX_REPLACE_PLACEHOLDER, PAGE_READWRITE, b); SAY("NtMapViewOfSectionEx/replace_odd_base", "%s", b);
    { VX_RANGE r = { 0x300000000000, 0x30000fffffff, 0 }; VX_PARAM e = { 1, (ULONG_PTR)&r }; vx_map_once("NtMapViewOfSectionEx/replace_range", sec, p, 0x20000, VX_REPLACE_PLACEHOLDER, PAGE_READWRITE, &e, 1); }
    vx_map(sec, p, 0x1f800, 0, VX_REPLACE_PLACEHOLDER, PAGE_READWRITE, b); SAY("NtMapViewOfSectionEx/replace_odd_size", "%s", b); vx_NtUnmapViewOfSectionEx(CUR, p, 0);
    vx_map_old("NtMapViewOfSection/unknown_protect", sec, 0x1004); vx_map_old("NtMapViewOfSection/two_protects", sec, 6); vx_map_old("NtMapViewOfSection/two_and_unknown", sec, 0x1006);
    SAY("NtUnmapViewOfSectionEx/flag_4_bad_handle", "%08lX", CODE(vx_NtUnmapViewOfSectionEx((HANDLE)0x7ffc, NULL, 4)));
    CloseHandle(sec); CloseHandle(res);
}
/* 线程先卡在 recv 里等数据，这时把监视重置了，数据再到：要收得进来（真 Windows 不算写过） */
typedef struct { SOCKET s; BYTE *into; int got; int (WINAPI *recv)(SOCKET, char *, int, int); } VX_RECV;
static DWORD WINAPI vx_recv(void *arg) { VX_RECV *r = arg; r->got = r->recv(r->s, (char *)r->into, 0x3000, 0); return 0; }
static void vx_watched_recv(BYTE *p)
{
    HMODULE ws = LoadLibraryW(L"ws2_32.dll"); WSADATA data; struct sockaddr_in to = { 0 }; int len = sizeof(to); static char bytes[0x1800]; VX_RECV r = { 0 }; SOCKET listener, from; HANDLE t;
#define VX_WS(ret, name, args) ret (WINAPI *w_##name) args = (void *)GetProcAddress(ws, #name)
    VX_WS(int, WSAStartup, (WORD, WSADATA *)); VX_WS(SOCKET, socket, (int, int, int)); VX_WS(int, bind, (SOCKET, const struct sockaddr *, int)); VX_WS(int, listen, (SOCKET, int)); VX_WS(int, getsockname, (SOCKET, struct sockaddr *, int *));
    VX_WS(int, connect, (SOCKET, const struct sockaddr *, int)); VX_WS(SOCKET, accept, (SOCKET, struct sockaddr *, int *)); VX_WS(int, send, (SOCKET, const char *, int, int)); VX_WS(int, closesocket, (SOCKET)); VX_WS(int, recv, (SOCKET, char *, int, int));
#undef VX_WS
    if (!w_WSAStartup || !w_recv || w_WSAStartup(0x202, &data)) return;
    to.sin_family = AF_INET; to.sin_addr.s_addr = 0x0100007f; listener = w_socket(AF_INET, SOCK_STREAM, 0); from = w_socket(AF_INET, SOCK_STREAM, 0);
    w_bind(listener, (struct sockaddr *)&to, sizeof(to)); w_listen(listener, 1); w_getsockname(listener, (struct sockaddr *)&to, &len); w_connect(from, (struct sockaddr *)&to, sizeof(to));
    r.s = w_accept(listener, NULL, NULL); r.into = p + 0x5000; r.recv = w_recv; t = CreateThread(NULL, 0, vx_recv, &r, 0, NULL); Sleep(200); ResetWriteWatch(p, 0x10000);
    memset(bytes, 9, sizeof(bytes)); w_send(from, bytes, sizeof(bytes), 0); WaitForSingleObject(t, 5000);
    { void *list[16]; ULONG_PTR n = 16; DWORD page; GetWriteWatch(0, p, 0x10000, list, &n, &page); SAY("NtGetWriteWatch/recv_after_reset", "got=%x data=%d,%d", r.got, p[0x5000], p[0x67ff]); SAY("NtGetWriteWatch/recv_after_reset_count", "%d", (int)n); }
    CloseHandle(t); w_closesocket(r.s); w_closesocket(from); w_closesocket(listener);
}
static void q_vmx2_watch(void)
{
    BYTE *p = VirtualAlloc(NULL, 0x10000, MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE); DWORD old;
    if (!p) return;
    p[0x1000] = p[0x2000] = p[0x3000] = 1; VirtualAlloc(p + 0x1000, 0x1000, MEM_COMMIT, PAGE_READWRITE); vx_watch("NtGetWriteWatch/commit_over", p, 0, p, 0x10000, 32);
    VirtualProtect(p + 0x2000, 0x1000, PAGE_NOACCESS, &old); VirtualProtect(p + 0x2000, 0x1000, PAGE_READWRITE, &old); vx_watch("NtGetWriteWatch/protect_and_back", p, 0, p, 0x10000, 32);
    VirtualAlloc(p + 0x3000, 0x1000, MEM_RESET, PAGE_READWRITE); vx_watch("NtGetWriteWatch/mem_reset", p, 0, p, 0x10000, 32); p[0x3000] = 1; vx_watch("NtGetWriteWatch/mem_reset_then_write", p, 0, p, 0x10000, 32);
    { HANDLE rd, wr; BYTE data[0x1800]; DWORD got = 0, all = 0; memset(data, 9, sizeof(data)); CreatePipe(&rd, &wr, NULL, 0x10000); WriteFile(wr, data, sizeof(data), &got, NULL); ResetWriteWatch(p, 0x10000); got = 0;
      BOOL ok = PeekNamedPipe(rd, p + 0x8000, sizeof(data), &got, &all, NULL); SAY("NtGetWriteWatch/peek_pipe", "ok=%d got=%lx all=%lx data=%d,%d", ok, got, all, p[0x8000], p[0x97ff]); vx_watch("NtGetWriteWatch/peek_pipe_pages", p, 0, p, 0x10000, 32); CloseHandle(rd); CloseHandle(wr); }
    vx_watched_recv(p); VirtualFree(p, 0, MEM_RELEASE);
}
static void q_vmx2(void)
{
    if (sizeof(void *) != 8 || !vx_get()) return;
    q_vmx2_range(); q_vmx2_swap(); q_vmx2_map(); q_vmx2_watch();
}
