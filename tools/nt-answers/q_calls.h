/* SPDX-License-Identifier: MIT
 * 没接住的系统调用第一批：写进程的内存、清指令缓存、让出处理器、脉冲事件、查事件、比两个句柄、打开线程、发不重复的号。
 * 只放整卷，只问 64 位。依据（文档名）：
 * - 「WriteProcessMemory」「FlushInstructionCache」「FlushProcessWriteBuffers」「SwitchToThread」「PulseEvent」「OpenThread」
 *   「CompareObjectHandles」「AllocateLocallyUniqueId」「GetCurrentProcessorNumber」「UuidCreateSequential」；
 * - 「ZwFlushInstructionCache」以外的 Nt 函数没有公开文档，参数次序参照 Wine 的 include/winternl.h（LGPL，只取接口）；
 *   怎么答以真 Windows 为准。 */
#define QC_FN(ret, name, args) static ret (NTAPI *qc_##name) args
QC_FN(NTS, NtWriteVirtualMemory, (HANDLE, void *, const void *, SIZE_T, SIZE_T *));
QC_FN(NTS, NtReadVirtualMemory, (HANDLE, const void *, void *, SIZE_T, SIZE_T *));
QC_FN(NTS, NtFlushInstructionCache, (HANDLE, const void *, SIZE_T));
QC_FN(void, NtFlushProcessWriteBuffers, (void));
QC_FN(NTS, NtYieldExecution, (void));
QC_FN(NTS, NtPulseEvent, (HANDLE, LONG *));
QC_FN(NTS, NtQueryEvent, (HANDLE, int, void *, ULONG, ULONG *));
QC_FN(NTS, NtCompareObjects, (HANDLE, HANDLE));
QC_FN(NTS, NtOpenThread, (HANDLE *, ACCESS_MASK, OATTR *, ULONG_PTR *));
QC_FN(NTS, NtAllocateLocallyUniqueId, (LUID *));
QC_FN(NTS, NtAllocateUuids, (ULARGE_INTEGER *, ULONG *, ULONG *, UCHAR *));
QC_FN(ULONG, NtGetCurrentProcessorNumber, (void));
QC_FN(NTS, NtQueryObject, (HANDLE, int, void *, ULONG, ULONG *));
QC_FN(NTS, NtClose, (HANDLE));
#undef QC_FN
static int qc_get(void)
{
    HMODULE nt = GetModuleHandleW(L"ntdll.dll"); int all = 1;
#define QC_GET(name) do { qc_##name = (void *)GetProcAddress(nt, #name); if (!qc_##name) { fprintf(stderr, "没有 %s\n", #name); all = 0; } } while (0)
    QC_GET(NtWriteVirtualMemory); QC_GET(NtReadVirtualMemory); QC_GET(NtFlushInstructionCache); QC_GET(NtFlushProcessWriteBuffers); QC_GET(NtYieldExecution);
    QC_GET(NtPulseEvent); QC_GET(NtQueryEvent); QC_GET(NtCompareObjects); QC_GET(NtOpenThread); QC_GET(NtAllocateLocallyUniqueId); QC_GET(NtAllocateUuids);
    QC_GET(NtGetCurrentProcessorNumber); QC_GET(NtQueryObject); QC_GET(NtClose);
#undef QC_GET
    return all;
}

/* 往 at 写 n 个 0x5a，说状态、写了多少、那里头一个字节变没变（读不了的说 x） */
static void qc_write(const char *id, HANDLE h, void *at, const void *from, SIZE_T n)
{
    SIZE_T done = 0xa5a5; NTS s = qc_NtWriteVirtualMemory(h, at, from, n, &done); BYTE now = 0; SIZE_T got = 0;
    if (qc_NtReadVirtualMemory(CUR, at, &now, 1, &got)) SAY(id, "%08lX done=%llx first=x", CODE(s), (unsigned long long)done);
    else SAY(id, "%08lX done=%llx first=%02x", CODE(s), (unsigned long long)done, now);
}
static void q_calls_memory(void)
{
    static BYTE from[0x2000]; ULONG old; DWORD pid = GetCurrentProcessId(); HANDLE h; NTS s;
    BYTE *p = VirtualAlloc(NULL, 0x4000, MEM_RESERVE, PAGE_READWRITE);
    memset(from, 0x5a, sizeof(from));
    VirtualAlloc(p, 0x2000, MEM_COMMIT, PAGE_READWRITE);
    qc_write("NtWriteVirtualMemory/ok", CUR, p, from, 16);
    p[0] = 0; s = qc_NtWriteVirtualMemory(CUR, p, from, 16, NULL); SAY("NtWriteVirtualMemory/null_done", "%08lX first=%02x", CODE(s), p[0]);
    p[0] = 0; qc_write("NtWriteVirtualMemory/zero", CUR, p, from, 0);
    qc_write("NtWriteVirtualMemory/zero_unmapped", CUR, p + 0x3000, from, 0);
    qc_write("NtWriteVirtualMemory/zero_bad_handle", (HANDLE)0x7ffc, p, from, 0);
    qc_write("NtWriteVirtualMemory/reserved", CUR, p + 0x3000, from, 16);
    qc_write("NtWriteVirtualMemory/low", CUR, (void *)0x10, from, 16);
    qc_write("NtWriteVirtualMemory/kernel", CUR, (void *)0xffff800000000000ull, from, 16);
    memset(p, 0, 0x2000); qc_write("NtWriteVirtualMemory/partial", CUR, p + 0x1f00, from, 0x200);
    SAY("NtWriteVirtualMemory/partial_tail", "%02x", p[0x1fff]);
    memset(p, 0, 0x2000); qc_write("NtWriteVirtualMemory/partial_pages", CUR, p, from, 0x3000 > sizeof(from) ? sizeof(from) : 0x3000);
    s = qc_NtWriteVirtualMemory(CUR, p, p + 0x3000, 16, NULL); SAY("NtWriteVirtualMemory/unreadable_source", "%08lX", CODE(s));
    memset(p, 0, 16); qc_write("NtWriteVirtualMemory/half_source", CUR, p, p + 0x1ff8, 16);
    struct { const char *id; ULONG protect; } kinds[] = { { "NtWriteVirtualMemory/readonly", PAGE_READONLY }, { "NtWriteVirtualMemory/execute_read", PAGE_EXECUTE_READ },
        { "NtWriteVirtualMemory/execute", PAGE_EXECUTE }, { "NtWriteVirtualMemory/noaccess", PAGE_NOACCESS }, { "NtWriteVirtualMemory/execute_readwrite", PAGE_EXECUTE_READWRITE },
        { "NtWriteVirtualMemory/guard", PAGE_READWRITE | PAGE_GUARD } };
    for (int i = 0; i < 6; i++) {
        VirtualProtect(p, 0x1000, PAGE_READWRITE, &old); p[0] = 0x11; VirtualProtect(p, 0x1000, kinds[i].protect, &old);
        SIZE_T done = 0xa5a5; s = qc_NtWriteVirtualMemory(CUR, p, from, 16, &done);
        MEMORY_BASIC_INFORMATION m; VirtualQuery(p, &m, sizeof(m)); VirtualProtect(p, 0x1000, PAGE_READWRITE, &old);
        SAY(kinds[i].id, "%08lX done=%llx first=%02x protect=%lx", CODE(s), (unsigned long long)done, p[0], (unsigned long)m.Protect);
    }
    p[0] = 0; h = OpenProcess(PROCESS_VM_WRITE, FALSE, pid); qc_write("NtWriteVirtualMemory/only_write", h, p, from, 16); CloseHandle(h);
    p[0] = 0; h = OpenProcess(PROCESS_VM_OPERATION | PROCESS_VM_READ, FALSE, pid); qc_write("NtWriteVirtualMemory/no_write_access", h, p, from, 16); CloseHandle(h);
    p[0] = 0; qc_write("NtWriteVirtualMemory/bad_handle", (HANDLE)0x7ffc, p, from, 16);
    qc_write("NtWriteVirtualMemory/thread_handle", CURT, p, from, 16);
    s = qc_NtWriteVirtualMemory(CUR, p, from, 16, (SIZE_T *)(p + 0x3000)); SAY("NtWriteVirtualMemory/done_unwritable", "%08lX", CODE(s));

    /* 清指令缓存 */
    SAY("NtFlushInstructionCache/all", "%08lX", CODE(qc_NtFlushInstructionCache(CUR, NULL, 0)));
    SAY("NtFlushInstructionCache/all_with_size", "%08lX", CODE(qc_NtFlushInstructionCache(CUR, NULL, 0x1000)));
    SAY("NtFlushInstructionCache/page", "%08lX", CODE(qc_NtFlushInstructionCache(CUR, p, 0x1000)));
    SAY("NtFlushInstructionCache/zero_size", "%08lX", CODE(qc_NtFlushInstructionCache(CUR, p, 0)));
    SAY("NtFlushInstructionCache/reserved", "%08lX", CODE(qc_NtFlushInstructionCache(CUR, p + 0x3000, 0x1000)));
    SAY("NtFlushInstructionCache/low", "%08lX", CODE(qc_NtFlushInstructionCache(CUR, (void *)0x10, 16)));
    SAY("NtFlushInstructionCache/kernel", "%08lX", CODE(qc_NtFlushInstructionCache(CUR, (void *)0xffff800000000000ull, 16)));
    SAY("NtFlushInstructionCache/wraps", "%08lX", CODE(qc_NtFlushInstructionCache(CUR, p, (SIZE_T)-1)));
    SAY("NtFlushInstructionCache/bad_handle", "%08lX", CODE(qc_NtFlushInstructionCache((HANDLE)0x7ffc, p, 16)));
    SAY("NtFlushInstructionCache/thread_handle", "%08lX", CODE(qc_NtFlushInstructionCache(CURT, p, 16)));
    h = OpenProcess(PROCESS_VM_WRITE, FALSE, pid); SAY("NtFlushInstructionCache/only_write", "%08lX", CODE(qc_NtFlushInstructionCache(h, p, 16))); CloseHandle(h);
    h = OpenProcess(PROCESS_VM_OPERATION | PROCESS_VM_READ | PROCESS_QUERY_INFORMATION, FALSE, pid); SAY("NtFlushInstructionCache/no_write_access", "%08lX", CODE(qc_NtFlushInstructionCache(h, p, 16))); CloseHandle(h);

    qc_NtFlushProcessWriteBuffers(); SAY("NtFlushProcessWriteBuffers/returns", "1");
    SYSTEM_INFO si; GetSystemInfo(&si); SAY("NtGetCurrentProcessorNumber/in_range", "%d", qc_NtGetCurrentProcessorNumber() < si.dwNumberOfProcessors);
    int fine = 1; for (int i = 0; i < 100; i++) { s = qc_NtYieldExecution(); if (s && s != 0x40000024) fine = 0; } SAY("NtYieldExecution/code", "0_or_40000024=%d", fine);
    VirtualFree(p, 0, MEM_RELEASE);
}

struct qc_waiter { HANDLE h, ready; volatile LONG *woke; };
static DWORD WINAPI qc_wait_thread(void *arg) { struct qc_waiter *w = arg; SetEvent(w->ready); if (!WaitForSingleObject(w->h, 1500)) InterlockedIncrement(w->woke); return 0; }
/* 两条线程等着，脉冲一下醒几条、之后还触发着没有 */
static void qc_pulse(const char *id, int manual)
{
    HANDLE e = CreateEventW(NULL, manual, FALSE, NULL), t[2]; volatile LONG woke = 0; struct qc_waiter w[2]; LONG was = 0x77;
    for (int i = 0; i < 2; i++) { w[i].h = e; w[i].ready = CreateEventW(NULL, FALSE, FALSE, NULL); w[i].woke = &woke; t[i] = CreateThread(NULL, 0, qc_wait_thread, &w[i], 0, NULL); WaitForSingleObject(w[i].ready, INFINITE); }
    Sleep(200);
    NTS s = qc_NtPulseEvent(e, &was); WaitForMultipleObjects(2, t, TRUE, INFINITE);
    SAY(id, "%08lX was=%ld woke=%ld after=%d", CODE(s), was, (long)woke, WaitForSingleObject(e, 0) == 0);
    for (int i = 0; i < 2; i++) { CloseHandle(t[i]); CloseHandle(w[i].ready); } CloseHandle(e);
}
static void q_calls_event(void)
{
    LONG was; NTS s; HANDLE h, e; ULONG b[4], r;
    e = CreateEventW(NULL, TRUE, TRUE, NULL); was = 0x77; s = qc_NtPulseEvent(e, &was); SAY("NtPulseEvent/set_manual", "%08lX was=%ld after=%d", CODE(s), was, WaitForSingleObject(e, 0) == 0);
    s = qc_NtPulseEvent(e, NULL); SAY("NtPulseEvent/null_previous", "%08lX", CODE(s));
    s = qc_NtPulseEvent(e, (LONG *)0x10); SAY("NtPulseEvent/bad_previous", "%08lX", CODE(s));
    DuplicateHandle(CUR, e, CUR, &h, SYNCHRONIZE | 1, FALSE, 0); was = 0x77; s = qc_NtPulseEvent(h, &was); SAY("NtPulseEvent/no_modify_access", "%08lX was=%lx", CODE(s), was); CloseHandle(h);
    CloseHandle(e); e = CreateEventW(NULL, FALSE, TRUE, NULL); was = 0x77; s = qc_NtPulseEvent(e, &was); SAY("NtPulseEvent/set_auto", "%08lX was=%ld after=%d", CODE(s), was, WaitForSingleObject(e, 0) == 0); CloseHandle(e);
    was = 0x77; s = qc_NtPulseEvent((HANDLE)0x7ffc, &was); SAY("NtPulseEvent/bad_handle", "%08lX was=%lx", CODE(s), was);
    s = qc_NtPulseEvent(CUR, &was); SAY("NtPulseEvent/process_handle", "%08lX", CODE(s));
    qc_pulse("NtPulseEvent/two_waiters_manual", TRUE); qc_pulse("NtPulseEvent/two_waiters_auto", FALSE);

    for (int k = 0; k < 4; k++) {
        const char *ids[] = { "NtQueryEvent/auto_clear", "NtQueryEvent/auto_set", "NtQueryEvent/manual_clear", "NtQueryEvent/manual_set" };
        e = CreateEventW(NULL, k >> 1, k & 1, NULL); memset(b, 0xa5, sizeof(b)); r = 0xa5; s = qc_NtQueryEvent(e, 0, b, 8, &r);
        SAY(ids[k], "%08lX ret=%lx type=%lx state=%lx", CODE(s), (unsigned long)r, (unsigned long)b[0], (unsigned long)b[1]); CloseHandle(e);
    }
    e = CreateEventW(NULL, TRUE, TRUE, NULL);
    r = 0xa5; s = qc_NtQueryEvent(e, 0, b, 4, &r); SAY("NtQueryEvent/short", "%08lX ret=%lx", CODE(s), (unsigned long)r);
    r = 0xa5; s = qc_NtQueryEvent(e, 0, b, 12, &r); SAY("NtQueryEvent/long", "%08lX ret=%lx", CODE(s), (unsigned long)r);
    r = 0xa5; s = qc_NtQueryEvent(e, 1, b, 8, &r); SAY("NtQueryEvent/bad_class", "%08lX ret=%lx", CODE(s), (unsigned long)r);
    s = qc_NtQueryEvent(e, 0, b, 8, NULL); SAY("NtQueryEvent/null_return", "%08lX", CODE(s));
    s = qc_NtQueryEvent(e, 0, NULL, 8, &r); SAY("NtQueryEvent/null_buffer", "%08lX", CODE(s));
    s = qc_NtQueryEvent(e, 0, (BYTE *)b + 1, 8, &r); SAY("NtQueryEvent/misaligned", "%08lX", CODE(s));
    DuplicateHandle(CUR, e, CUR, &h, EVENT_MODIFY_STATE, FALSE, 0); r = 0xa5; s = qc_NtQueryEvent(h, 0, b, 8, &r); SAY("NtQueryEvent/no_query_access", "%08lX ret=%lx", CODE(s), (unsigned long)r); CloseHandle(h);
    s = qc_NtQueryEvent((HANDLE)0x7ffc, 0, b, 8, &r); SAY("NtQueryEvent/bad_handle", "%08lX", CODE(s));
    s = qc_NtQueryEvent((HANDLE)0x7ffc, 0, b, 4, &r); SAY("NtQueryEvent/bad_handle_short", "%08lX", CODE(s));
    s = qc_NtQueryEvent(CUR, 0, b, 8, &r); SAY("NtQueryEvent/process_handle", "%08lX", CODE(s));

    /* 比两个句柄 */
    HANDLE e2 = CreateEventW(NULL, TRUE, TRUE, NULL), d; DuplicateHandle(CUR, e, CUR, &d, 0, FALSE, DUPLICATE_SAME_ACCESS);
    SAY("NtCompareObjects/itself", "%08lX", CODE(qc_NtCompareObjects(e, e)));
    SAY("NtCompareObjects/duplicate", "%08lX", CODE(qc_NtCompareObjects(e, d)));
    SAY("NtCompareObjects/two_events", "%08lX", CODE(qc_NtCompareObjects(e, e2)));
    HANDLE self = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, GetCurrentProcessId()), me = OpenThread(THREAD_QUERY_LIMITED_INFORMATION, FALSE, GetCurrentThreadId());
    SAY("NtCompareObjects/process_pseudo", "%08lX", CODE(qc_NtCompareObjects(CUR, self)));
    SAY("NtCompareObjects/thread_pseudo", "%08lX", CODE(qc_NtCompareObjects(CURT, me)));
    SAY("NtCompareObjects/two_pseudo", "%08lX", CODE(qc_NtCompareObjects(CURT, CURT)));
    SAY("NtCompareObjects/process_thread", "%08lX", CODE(qc_NtCompareObjects(CUR, CURT)));
    SAY("NtCompareObjects/bad_first", "%08lX", CODE(qc_NtCompareObjects((HANDLE)0x7ffc, e)));
    SAY("NtCompareObjects/bad_second", "%08lX", CODE(qc_NtCompareObjects(e, (HANDLE)0x7ffc)));
    SAY("NtCompareObjects/bad_both_same", "%08lX", CODE(qc_NtCompareObjects((HANDLE)0x7ffc, (HANDLE)0x7ffc)));
    SAY("NtCompareObjects/null", "%08lX", CODE(qc_NtCompareObjects(NULL, NULL)));
    CloseHandle(e); CloseHandle(e2); CloseHandle(d); CloseHandle(self); CloseHandle(me);
}

static DWORD WINAPI qc_rest_thread(void *arg) { WaitForSingleObject(arg, INFINITE); return 7; }
/* 打开线程：状态、句柄、权限（查对象第 0 类的第 4 个字节起） */
static void qc_open_thread(const char *id, ACCESS_MASK access, OATTR *oa, ULONG_PTR pid, ULONG_PTR tid)
{
    ULONG_PTR cid[2] = { pid, tid }; HANDLE h = (HANDLE)(LONG_PTR)0x5555; NTS s = qc_NtOpenThread(&h, access, oa, cid); ULONG b[14] = { 0 };
    if (s) { SAY(id, "%08lX handle=%s", CODE(s), h == (HANDLE)(LONG_PTR)0x5555 ? "untouched" : h ? "other" : "0"); return; }
    qc_NtQueryObject(h, 0, b, sizeof(b), NULL); SAY(id, "%08lX access=%lx attributes=%lx tid_same=%d", CODE(s), (unsigned long)b[1], (unsigned long)b[0], GetThreadId(h) == (tid & ~3ul)); qc_NtClose(h);
}
static void q_calls_thread(void)
{
    OATTR oa = { sizeof(oa), 0, 0, 0, 0, 0 }, inherit = { sizeof(oa), 0, 0, 2, 0, 0 }, badlen = { 8, 0, 0, 0, 0, 0 }; USTR us = { 8, 8, (WCHAR *)L"what" }; OATTR named = { sizeof(oa), 0, &us, 0, 0, 0 };
    ULONG_PTR pid = GetCurrentProcessId(), me = GetCurrentThreadId(); NTS s; HANDLE h;
    qc_open_thread("NtOpenThread/self", THREAD_QUERY_LIMITED_INFORMATION, &oa, pid, me);
    qc_open_thread("NtOpenThread/no_pid", THREAD_QUERY_LIMITED_INFORMATION, &oa, 0, me);
    qc_open_thread("NtOpenThread/wrong_pid", THREAD_QUERY_LIMITED_INFORMATION, &oa, 4, me);
    qc_open_thread("NtOpenThread/tid_plus_1", THREAD_QUERY_LIMITED_INFORMATION, &oa, pid, me + 1);
    qc_open_thread("NtOpenThread/tid_plus_3_no_pid", THREAD_QUERY_LIMITED_INFORMATION, &oa, 0, me + 3);
    qc_open_thread("NtOpenThread/no_such_tid", THREAD_QUERY_LIMITED_INFORMATION, &oa, 0, 0x7ffffffc);
    qc_open_thread("NtOpenThread/tid_zero", THREAD_QUERY_LIMITED_INFORMATION, &oa, pid, 0);
    qc_open_thread("NtOpenThread/tid_is_pid", THREAD_QUERY_LIMITED_INFORMATION, &oa, 0, pid);
    qc_open_thread("NtOpenThread/all", THREAD_ALL_ACCESS, &oa, 0, me);
    qc_open_thread("NtOpenThread/maximum", MAXIMUM_ALLOWED, &oa, 0, me);
    qc_open_thread("NtOpenThread/generic_all", GENERIC_ALL, &oa, 0, me);
    qc_open_thread("NtOpenThread/generic_read", GENERIC_READ, &oa, 0, me);
    qc_open_thread("NtOpenThread/generic_write", GENERIC_WRITE, &oa, 0, me);
    qc_open_thread("NtOpenThread/generic_execute", GENERIC_EXECUTE, &oa, 0, me);
    qc_open_thread("NtOpenThread/query", THREAD_QUERY_INFORMATION, &oa, 0, me);
    qc_open_thread("NtOpenThread/set", THREAD_SET_INFORMATION, &oa, 0, me);
    qc_open_thread("NtOpenThread/suspend", THREAD_SUSPEND_RESUME, &oa, 0, me);
    qc_open_thread("NtOpenThread/no_access", 0, &oa, 0, me);
    qc_open_thread("NtOpenThread/no_access_no_tid", 0, &oa, 0, 0x7ffffffc);
    qc_open_thread("NtOpenThread/inherit", THREAD_QUERY_LIMITED_INFORMATION, &inherit, 0, me);
    qc_open_thread("NtOpenThread/named", THREAD_QUERY_LIMITED_INFORMATION, &named, 0, me);
    qc_open_thread("NtOpenThread/bad_attributes_length", THREAD_QUERY_LIMITED_INFORMATION, &badlen, 0, me);
    qc_open_thread("NtOpenThread/null_attributes", THREAD_QUERY_LIMITED_INFORMATION, NULL, 0, me);
    h = (HANDLE)(LONG_PTR)0x5555; s = qc_NtOpenThread(&h, THREAD_QUERY_LIMITED_INFORMATION, &oa, NULL); SAY("NtOpenThread/no_cid", "%08lX", CODE(s));
    { ULONG_PTR cid[2] = { 0, me }; s = qc_NtOpenThread(NULL, THREAD_QUERY_LIMITED_INFORMATION, &oa, cid); SAY("NtOpenThread/null_handle", "%08lX", CODE(s)); }
    { HANDLE go = CreateEventW(NULL, TRUE, FALSE, NULL); DWORD tid; HANDLE t = CreateThread(NULL, 0, qc_rest_thread, go, 0, &tid);
      qc_open_thread("NtOpenThread/other_thread", THREAD_QUERY_LIMITED_INFORMATION, &oa, 0, tid);
      SetEvent(go); WaitForSingleObject(t, INFINITE); qc_open_thread("NtOpenThread/exited_still_held", THREAD_QUERY_LIMITED_INFORMATION, &oa, 0, tid);
      CloseHandle(t); Sleep(200); qc_open_thread("NtOpenThread/exited_closed", THREAD_QUERY_LIMITED_INFORMATION, &oa, 0, tid); CloseHandle(go); }

    LUID a = { 0, 0 }, b = { 0, 0 }; s = qc_NtAllocateLocallyUniqueId(&a); qc_NtAllocateLocallyUniqueId(&b);
    SAY("NtAllocateLocallyUniqueId/two", "%08lX nonzero=%d grows=%d", CODE(s), a.LowPart || a.HighPart, ((ULONGLONG)(ULONG)b.HighPart << 32 | b.LowPart) > ((ULONGLONG)(ULONG)a.HighPart << 32 | a.LowPart));
    SAY("NtAllocateLocallyUniqueId/above_well_known", "%d", a.HighPart > 0 || a.LowPart > 0x3e7);
    SAY("NtAllocateLocallyUniqueId/null", "%08lX", CODE(qc_NtAllocateLocallyUniqueId(NULL)));
    { ULARGE_INTEGER t1, t2; ULONG r1 = 0xa5, r2 = 0xa5, q1 = 0xa5, q2 = 0xa5; UCHAR seed[8]; memset(seed, 0xa5, 8); FILETIME now; ULARGE_INTEGER n;
      s = qc_NtAllocateUuids(&t1, &r1, &q1, seed); NTS s2 = qc_NtAllocateUuids(&t2, &r2, &q2, seed); GetSystemTimeAsFileTime(&now); n.LowPart = now.dwLowDateTime; n.HighPart = now.dwHighDateTime;
      LONGLONG gap = (LONGLONG)(n.QuadPart - t1.QuadPart);
      /* 答成了，还是「只在本机唯一」（40020056，没有真网卡地址的机器），跟着机器走，同一版的 CI 机器两种都答过 */
      SAY("info_uuids", "%08lX %08lX", CODE(s), CODE(s2));
      SAY("NtAllocateUuids/two", "ok=%d same=%d range_positive=%d seq_same=%d advances=%d", s == 0 || CODE(s) == 0x40020056, s == s2, r1 > 0 && r1 != 0xa5, q1 == q2, t2.QuadPart > t1.QuadPart);
      SAY("NtAllocateUuids/time", "near_now=%d", gap > -100000000 && gap < 100000000);
      printf("info_uuids\tgap=%lld r=%lx,%lx q=%lx seed=%02x%02x%02x%02x%02x%02x%02x%02x\n", (long long)gap, (unsigned long)r1, (unsigned long)r2, (unsigned long)q1, seed[0] & 1, 0, 0, 0, 0, 0, seed[6], seed[7]); }
}
static void q_calls(void)
{
    if (sizeof(void *) != 8 || !qc_get()) return;
    q_calls_memory(); q_calls_event(); q_calls_thread();
}
