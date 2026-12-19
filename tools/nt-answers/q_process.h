/* SPDX-License-Identifier: MIT
 * 打开进程、列进程、读进程的内存（v5-21，里程碑 M6：.NET 的 Process.MainModule 先打开自己的进程、列进程看它还在不在，
 * 再照 PEB 读模块链表）。probe.c 和 single.c 共用，单题和整卷问的一样。
 * 要跑它的人给：pNtOpenProcess、pNtReadVirtualMemory、pNtQueryInformationProcess、pNtQuerySystemInformation、
 * pNtAllocateVirtualMemory、pNtFreeVirtualMemory、pNtClose。
 * 依据：文档「NtOpenProcess」「OBJECT_ATTRIBUTES」「CLIENT_ID」「Process Security and Access Rights」、
 * 「NtQuerySystemInformation」（SystemProcessInformation 是 5，SYSTEM_PROCESS_INFORMATION 的字段照文档排）、
 * 「NtReadVirtualMemory」（ZwReadVirtualMemory 没有文档；用的是 ReadProcessMemory 文档说的行为：读不全时读了多少）、
 * 「PEB」「RTL_USER_PROCESS_PARAMETERS」（ImagePathName）。
 * 只问关系，不打会变的数：进程个数、进程号、别的进程的名字、线程个数都不打。 */

#ifndef PROCESS_VM_READ
#define PROCESS_VM_READ 0x10
#endif
#ifndef PROCESS_QUERY_INFORMATION
#define PROCESS_QUERY_INFORMATION 0x400
#endif
#ifndef PROCESS_QUERY_LIMITED_INFORMATION
#define PROCESS_QUERY_LIMITED_INFORMATION 0x1000
#endif

typedef struct { HANDLE UniqueProcess, UniqueThread; } PROC_CID;

/* 文档「NtQuerySystemInformation」里 SYSTEM_PROCESS_INFORMATION 的样子：64 位 0x100 字节，32 位 0xb8 */
typedef struct {
    ULONG NextEntryOffset, NumberOfThreads;
    BYTE Reserved1[48];
    USTR ImageName;
    LONG BasePriority;
    HANDLE UniqueProcessId;
    void *Reserved2;
    ULONG HandleCount, SessionId;
    void *Reserved3;
    SIZE_T PeakVirtualSize, VirtualSize;
    ULONG Reserved4;
    SIZE_T PeakWorkingSetSize, WorkingSetSize;
    void *Reserved5;
    SIZE_T QuotaPagedPoolUsage;
    void *Reserved6;
    SIZE_T QuotaNonPagedPoolUsage, PagefileUsage, PeakPagefileUsage, PrivatePageCount;
    LARGE_INTEGER Reserved7[6];
} PROC_ENTRY;

/* 跟在每条进程后面的线程（文档没写；照 Wine 的头文件当线索，64 位 0x50 字节、32 位 0x40，ClientId 在第 0x28、0x20 字节），
 * 题里核对每格的 ClientId.UniqueProcess 是不是这个进程 */
typedef struct {
    LARGE_INTEGER KernelTime, UserTime, CreateTime;
    ULONG WaitTime;
    void *StartAddress;
    PROC_CID ClientId;
    LONG Priority, BasePriority;
    ULONG ContextSwitches, ThreadState, WaitReason;
} PROC_THREAD;

/* 文档「PEB」「RTL_USER_PROCESS_PARAMETERS」 */
typedef struct { BYTE Reserved1[16]; void *Reserved2[10]; USTR ImagePathName; } PROC_PARAMS;
typedef struct { BYTE Reserved1[2], BeingDebugged, Reserved2[1]; void *Reserved3[2]; void *Ldr; PROC_PARAMS *ProcessParameters; } PROC_PEB;

/* 这个进程的进程号和 PEB（第 0 类：第 2 格 PEB，第 5 格进程号） */
static ULONG_PTR process_self(PROC_PEB **peb)
{
    ULONG_PTR basic[6] = { 0 }; ULONG need;
    pNtQueryInformationProcess(CUR, 0, basic, sizeof(basic), &need);
    if (peb) *peb = (PROC_PEB *)basic[1];
    return basic[4];
}

static HANDLE process_open(ULONG access, ULONG_PTR pid, NTS *s)
{
    OATTR oa = { sizeof(oa), 0, 0, 0, 0, 0 }; PROC_CID cid = { (HANDLE)pid, 0 }; HANDLE h = NULL;
    *s = pNtOpenProcess(&h, access, &oa, &cid);
    return *s ? NULL : h;
}

/* 句柄指的进程号（查不了答 0） */
static ULONG_PTR process_pid_of(HANDLE h)
{
    ULONG_PTR basic[6] = { 0 }; ULONG need;
    return pNtQueryInformationProcess(h, 0, basic, sizeof(basic), &need) ? 0 : basic[4];
}

static void q_process_open(void)
{
    OATTR oa = { sizeof(oa), 0, 0, 0, 0, 0 }; PROC_CID cid; USTR name; WCHAR text[] = { '\\', 'x', 0 };
    ULONG_PTR self = process_self(NULL); HANDLE h; NTS s;

    h = process_open(PROCESS_QUERY_LIMITED_INFORMATION, self, &s);
    SAY("NtOpenProcess/self_limited", "%08lX same_pid=%d", CODE(s), h && process_pid_of(h) == self);
    if (h) pNtClose(h);
    h = process_open(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, self, &s);
    SAY("NtOpenProcess/self_query_vm_read", "%08lX same_pid=%d", CODE(s), h && process_pid_of(h) == self);
    if (h) pNtClose(h);
    h = process_open(0x02000000, self, &s); /* MAXIMUM_ALLOWED */
    SAY("NtOpenProcess/self_maximum_allowed", "%08lX same_pid=%d", CODE(s), h && process_pid_of(h) == self);
    if (h) pNtClose(h);
    h = process_open(0, self, &s);
    SAY("NtOpenProcess/self_no_access", "%08lX", CODE(s));
    if (h) pNtClose(h);
    /* 只给了一点权限的句柄，查进程（第 0 类）答什么 */
    h = process_open(0x100000, self, &s); /* SYNCHRONIZE */
    SAY("NtOpenProcess/self_synchronize_then_query", "%08lX query=%08lX", CODE(s), h ? CODE(pNtQueryInformationProcess(h, 0, (ULONG_PTR[6]){ 0 }, 6 * sizeof(void *), NULL)) : 0);
    if (h) pNtClose(h);
    /* 不存在的进程号；进程号 0（空闲进程） */
    h = process_open(PROCESS_QUERY_LIMITED_INFORMATION, 0x7ffffff0, &s);
    st("NtOpenProcess/no_such_pid", s);
    if (h) pNtClose(h);
    h = process_open(PROCESS_QUERY_LIMITED_INFORMATION, 0, &s);
    st("NtOpenProcess/pid_zero", s);
    if (h) pNtClose(h);
    /* 进程号对、线程号不对 */
    h = NULL; cid.UniqueProcess = (HANDLE)self; cid.UniqueThread = (HANDLE)(ULONG_PTR)0x7ffffff0;
    st("NtOpenProcess/self_wrong_thread", pNtOpenProcess(&h, PROCESS_QUERY_LIMITED_INFORMATION, &oa, &cid));
    if (h) { pNtClose(h); h = NULL; }
    /* 不给 CLIENT_ID、也不给名字；两样都给 */
    st("NtOpenProcess/no_cid_no_name", pNtOpenProcess(&h, PROCESS_QUERY_LIMITED_INFORMATION, &oa, NULL));
    if (h) { pNtClose(h); h = NULL; }
    name.Buffer = text; name.Length = 4; name.MaximumLength = 6; oa.ObjectName = &name;
    cid.UniqueProcess = (HANDLE)self; cid.UniqueThread = 0;
    st("NtOpenProcess/cid_and_name", pNtOpenProcess(&h, PROCESS_QUERY_LIMITED_INFORMATION, &oa, &cid));
    if (h) { pNtClose(h); h = NULL; }
}

/* 第 5 类：列进程 */
static void q_process_list(void)
{
    BYTE small[16]; ULONG need = 0, ret = 0, offset, entries = 0; int own = 0, aligned = 1, gap_ok = 0, inside = 1, name_same = 0;
    void *buf = NULL; SIZE_T size = 8 << 20; NTS s; PROC_PEB *peb; ULONG_PTR self = process_self(&peb);
    const PROC_ENTRY *e, *first, *mine = NULL; const PROC_THREAD *threads; const WCHAR *file; WCHAR image[300]; ULONG image_chars = 0, i;
    PROC_PARAMS *params = NULL; USTR path = { 0, 0, NULL };

    s = pNtQuerySystemInformation(5, small, sizeof(small), &need);
    SAY("NtQuerySystemInformation/process_short", "%08lX need_bigger=%d", CODE(s), need > sizeof(small));
    need = 0; s = pNtQuerySystemInformation(5, NULL, 0, &need);
    SAY("NtQuerySystemInformation/process_null", "%08lX need_bigger=%d", CODE(s), need > sizeof(PROC_ENTRY));
    if (pNtAllocateVirtualMemory(CUR, &buf, 0, &size, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE)) { SAY("NtQuerySystemInformation/process_list", "no_memory"); return; }
    s = pNtQuerySystemInformation(5, buf, (ULONG)size, &ret);
    SAY("NtQuerySystemInformation/process_list", "%08lX ret_in_buffer=%d", CODE(s), ret > 0 && ret <= size);
    if (s) goto done;
    first = buf;
    for (offset = 0;; offset += e->NextEntryOffset) {
        e = (const PROC_ENTRY *)((const BYTE *)buf + offset);
        entries++;
        if (offset & 7) aligned = 0;
        if (e->ImageName.Length && ((const BYTE *)e->ImageName.Buffer < (const BYTE *)buf || (const BYTE *)e->ImageName.Buffer + e->ImageName.Length > (const BYTE *)buf + ret)) inside = 0;
        if ((ULONG_PTR)e->UniqueProcessId == self) { own++; mine = e; }
        if (!e->NextEntryOffset || entries > 100000) break;
    }
    SAY("NtQuerySystemInformation/process_walk", "aligned8=%d names_inside=%d own_entries=%d last_end_within_ret=%d", aligned, inside, own,
        offset + (ULONG)sizeof(PROC_ENTRY) <= ret);
    SAY("NtQuerySystemInformation/process_first", "pid_zero=%d name_empty=%d threads_ge1=%d", first->UniqueProcessId == 0, first->ImageName.Length == 0 && first->ImageName.Buffer == 0,
        first->NumberOfThreads >= 1);
    if (!mine) goto done;
    /* 自己那一条：名字是 ImagePathName 的最后一段；名字放在线程那几格的后面（每个线程多大一格） */
    /* PEB、启动参数经 NtReadVirtualMemory 读：没摆 PEB 的地方（底座的测试）读不到就当没有名字，不会读到坏地址 */
    if (!pNtReadVirtualMemory(CUR, &peb->ProcessParameters, &params, sizeof(params), NULL) &&
        !pNtReadVirtualMemory(CUR, &params->ImagePathName, &path, sizeof(path), NULL) && path.Length / 2 <= 300 &&
        !pNtReadVirtualMemory(CUR, path.Buffer, image, path.Length, NULL))
        image_chars = path.Length / 2;
    for (file = image, i = 0; i < image_chars; i++) if (image[i] == '\\') file = image + i + 1;
    if (mine->ImageName.Length == (image + image_chars - file) * 2) {
        for (name_same = 1, i = 0; i < mine->ImageName.Length / 2; i++) if (mine->ImageName.Buffer[i] != file[i]) name_same = 0;
    }
    /* 线程一格一格跟在后面，每格的 ClientId 进程号是自己；名字在线程那几格的后面 */
    threads = (const PROC_THREAD *)(mine + 1);
    for (gap_ok = 1, i = 0; i < mine->NumberOfThreads; i++) if ((ULONG_PTR)threads[i].ClientId.UniqueProcess != self || !threads[i].ClientId.UniqueThread) gap_ok = 0;
    offset = (ULONG)((const BYTE *)mine->ImageName.Buffer - (const BYTE *)mine);
    SAY("NtQuerySystemInformation/process_own", "threads_ge1=%d name_is_image_file=%d name_terminated=%d threads_follow=%d name_after_threads=%d",
        mine->NumberOfThreads >= 1, name_same, mine->ImageName.MaximumLength > mine->ImageName.Length && !mine->ImageName.Buffer[mine->ImageName.Length / 2],
        gap_ok, offset >= sizeof(PROC_ENTRY) + mine->NumberOfThreads * sizeof(PROC_THREAD));
done:
    size = 0; pNtFreeVirtualMemory(CUR, &buf, &size, MEM_RELEASE);
}

/* 读进程的内存 */
static void q_process_read(void)
{
    static const char known[] = "keainie-read-me";
    char got[32]; SIZE_T done; NTS s; HANDLE h, weak; ULONG_PTR self = process_self(NULL);
    void *pages = NULL; SIZE_T size = 0x2000; BYTE *at;

    done = 99; s = pNtReadVirtualMemory(CUR, (void *)known, got, sizeof(known), &done);
    SAY("NtReadVirtualMemory/self_pseudo", "%08lX done=%lx same=%d", CODE(s), (unsigned long)done, !s && got[0] == 'k' && got[sizeof(known) - 2] == 'e');
    h = process_open(PROCESS_VM_READ, self, &s);
    done = 99; got[0] = 0; s = h ? pNtReadVirtualMemory(h, (void *)known, got, sizeof(known), &done) : s;
    SAY("NtReadVirtualMemory/self_opened", "%08lX done=%lx same=%d", CODE(s), (unsigned long)done, !s && got[0] == 'k');
    if (h) pNtClose(h);
    weak = process_open(PROCESS_QUERY_LIMITED_INFORMATION, self, &s);
    done = 99; s = weak ? pNtReadVirtualMemory(weak, (void *)known, got, sizeof(known), &done) : s;
    SAY("NtReadVirtualMemory/no_vm_read", "%08lX done=%lx", CODE(s), (unsigned long)done);
    if (weak) pNtClose(weak);
    st("NtReadVirtualMemory/null_done", pNtReadVirtualMemory(CUR, (void *)known, got, sizeof(known), NULL));
    done = 99; s = pNtReadVirtualMemory(CUR, (void *)known, got, 0, &done);
    SAY("NtReadVirtualMemory/zero_bytes", "%08lX done=%lx", CODE(s), (unsigned long)done);
    done = 99; s = pNtReadVirtualMemory(CUR, (void *)(ULONG_PTR)0x1000, got, 16, &done);
    SAY("NtReadVirtualMemory/unmapped", "%08lX done=%lx", CODE(s), (unsigned long)done);
    /* 两页只交了第一页：从第一页的最后 0x10 字节读 0x20，读不全 */
    if (pNtAllocateVirtualMemory(CUR, &pages, 0, &size, MEM_RESERVE, PAGE_NOACCESS)) return;
    size = 0x1000;
    if (!pNtAllocateVirtualMemory(CUR, &pages, 0, &size, MEM_COMMIT, PAGE_READWRITE)) {
        at = (BYTE *)pages + 0x1000 - 0x10; at[0] = 'k';
        done = 99; got[0] = 0; s = pNtReadVirtualMemory(CUR, at, got, 0x20, &done);
        SAY("NtReadVirtualMemory/partial", "%08lX done=%lx first_copied=%d", CODE(s), (unsigned long)done, got[0] == 'k');
        done = 99; s = pNtReadVirtualMemory(CUR, (BYTE *)pages + 0x1000, got, 0x10, &done);
        SAY("NtReadVirtualMemory/reserved_only", "%08lX done=%lx", CODE(s), (unsigned long)done);
    }
    size = 0; pNtFreeVirtualMemory(CUR, &pages, &size, MEM_RELEASE);
}

/* 单题里列进程（第 5 类）跟着 NtQuerySystemInformation 那一组答（single.c 的 info_system），整卷在这里一起答 */
static void q_process(void)
{
    q_process_open();
    q_process_read();
}
