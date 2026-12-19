/* SPDX-License-Identifier: MIT
 * 里程碑 M1（7-Zip、Python 命令行）撞上的进程、线程、令牌、系统信息一批（手册轮次账 v5-3）。只放整卷（读真内存、看自己进程的状态）。
 * 依据（文档名）：
 * - 「NtQueryInformationProcess」「ZwQueryInformationProcess」：5 个参数；ProcessDebugPort（7，一个 DWORD_PTR，0 是没有调试器）、
 *   ProcessWow64Information（26，一个 ULONG_PTR，0 是不在 WOW64 里）有文档；ProcessTimes（4）的四个时刻照「GetProcessTimes」
 *   （建、退出、内核、用户，100 纳秒为单位）；12（出错时弹不弹框，「SetErrorMode」用它）、37（映像信息）没有公开文档，
 *   编号和排法参照 Wine 的 include/winternl.h（LGPL，只取接口），怎么答以真 Windows 为准。
 * - 「NtSetInformationThread」「SetThreadDescription」「GetThreadDescription」：线程名是第 38 类，一个 UNICODE_STRING
 *   （编号参照 Wine 的 ThreadNameInformation）；「GetThreadTimes」：查线程第 1 类，四个时刻。
 * - 「NtGetNextThread」没有公开文档：参数照 Wine 的 ntdll（进程、上一条线程、权限、属性、标志、新句柄放在哪），答没有了是
 *   STATUS_NO_MORE_ENTRIES（[MS-ERREF] 8000001A）。
 * - 「AdjustTokenPrivileges」「NtAdjustPrivilegesToken」（ntifs.h 的 ZwAdjustPrivilegesToken 也有）：令牌要 TOKEN_ADJUST_PRIVILEGES，
 *   没有的特权答 STATUS_NOT_ALL_ASSIGNED（106），旧状态放不下答 STATUS_BUFFER_TOO_SMALL 并写要多大。只问管理员和普通用户都一样的：
 *   SeChangeNotifyPrivilege（23，谁都有、默认开着）、SeCreateTokenPrivilege（2，谁都没有）、不存在的特权。
 * - 「NtAreMappedFilesTheSame」没有公开文档：两个地址，是不是同一个文件映射出来的（参照 Wine 的 ntdll）。
 * - 「GetLogicalProcessorInformationEx」「SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX」「LOGICAL_PROCESSOR_RELATIONSHIP」：
 *   NtQuerySystemInformationEx 第 107 类，输入是关系（4 字节）。跟机器走的数（几个核、多大缓存）不进比的那一行，只问形状。 */

typedef struct {
    void *TransferAddress; ULONG ZeroBits; SIZE_T MaximumStackSize; SIZE_T CommittedStackSize; ULONG SubSystemType;
    USHORT SubSystemMinorVersion, SubSystemMajorVersion, MajorOperatingSystemVersion, MinorOperatingSystemVersion;
    USHORT ImageCharacteristics, DllCharacteristics, Machine; BOOLEAN ImageContainsCode; UCHAR ImageFlags;
    ULONG LoaderFlags, ImageFileSize, CheckSum;
} PI_IMAGE;

static NTS (NTAPI *pi_set_process)(HANDLE, int, void *, ULONG);
static NTS (NTAPI *pi_set_thread)(HANDLE, int, void *, ULONG);
static NTS (NTAPI *pi_next_thread)(HANDLE, HANDLE, ACCESS_MASK, ULONG, ULONG, HANDLE *);
static NTS (NTAPI *pi_adjust)(HANDLE, BOOLEAN, void *, ULONG, void *, ULONG *);
static NTS (NTAPI *pi_same)(void *, void *);
static NTS (NTAPI *pi_system_ex)(int, void *, ULONG, void *, ULONG, ULONG *);
static BYTE pi_buf[0x10000];
static ULONG pi_ret;

#define CURT ((HANDLE)(LONG_PTR)-2)
static void *pi_ntdll(const char *name) { return (void *)GetProcAddress(GetModuleHandleW(L"ntdll.dll"), name); }

/* 查进程一类：放回答的地方先填 a5，实际多大先填 a5a5a5a5 */
static NTS pi_query(HANDLE h, int class, ULONG len)
{
    memset(pi_buf, 0xa5, 256); pi_ret = 0xa5a5a5a5;
    return pNtQueryInformationProcess(h, class, pi_buf, len, &pi_ret);
}
static NTS pi_query_thread(HANDLE h, int class, ULONG len)
{
    memset(pi_buf, 0xa5, 256); pi_ret = 0xa5a5a5a5;
    return pNtQueryInformationThread(h, class, pi_buf, len, &pi_ret);
}

static volatile ULONG pi_sink;
/* 自己算一会儿（约 50 毫秒），让用户时间不是 0 */
static void pi_spin(void)
{
    DWORD start = GetTickCount();
    while (GetTickCount() - start < 50) for (int i = 0; i < 100000; i++) pi_sink += i;
}

/* 四个时刻：建的时刻在开机以后、不晚于现在，退出是 0，内核加用户比 0 大 */
static void pi_times_say(const char *id, NTS s)
{
    LONGLONG *t = (LONGLONG *)pi_buf; LARGE_INTEGER now; pNtQuerySystemTime(&now);
    LONGLONG boot = now.QuadPart - (LONGLONG)GetTickCount64() * 10000 - 600000000LL;
    if (s) { SAY(id, "%08lX ret=%lx", CODE(s), (unsigned long)pi_ret); return; }
    SAY(id, "%08lX ret=%lx created_since_boot=%d exit=%llx busy=%d", CODE(s), (unsigned long)pi_ret,
        t[0] > boot && t[0] <= now.QuadPart, (unsigned long long)t[1], t[2] + t[3] > 0);
}

static void q_procinfo_process(void)
{
    NTS s; ULONG mode0 = 0, v;
    pi_spin();
    s = pi_query(CUR, 4, 32); pi_times_say("NtQueryInformationProcess/times", s);
    s = pi_query(CUR, 4, 31); SAY("NtQueryInformationProcess/times_short", "%08lX ret=%lx", CODE(s), (unsigned long)pi_ret);
    s = pi_query(CUR, 4, 40); SAY("NtQueryInformationProcess/times_long", "%08lX ret=%lx", CODE(s), (unsigned long)pi_ret);
    s = pNtQueryInformationProcess(CUR, 4, pi_buf, 32, NULL); SAY("NtQueryInformationProcess/times_null_return", "%08lX", CODE(s));
    s = pi_query_thread(CURT, 1, 32); pi_times_say("NtQueryInformationThread/times", s);
    s = pi_query_thread(CURT, 1, 31); SAY("NtQueryInformationThread/times_short", "%08lX ret=%lx", CODE(s), (unsigned long)pi_ret);

    s = pi_query(CUR, 7, sizeof(ULONG_PTR)); SAY("NtQueryInformationProcess/debug_port", "%08lX ret=%lx port=%llx", CODE(s), (unsigned long)pi_ret, (unsigned long long)*(ULONG_PTR *)pi_buf);
    s = pi_query(CUR, 7, sizeof(ULONG_PTR) - 1); SAY("NtQueryInformationProcess/debug_port_short", "%08lX ret=%lx", CODE(s), (unsigned long)pi_ret);
    s = pi_query(CUR, 26, sizeof(ULONG_PTR)); SAY("NtQueryInformationProcess/wow64", "%08lX ret=%lx nonzero=%d", CODE(s), (unsigned long)pi_ret, *(ULONG_PTR *)pi_buf != 0);
    s = pi_query(CUR, 26, sizeof(ULONG_PTR) + 4); SAY("NtQueryInformationProcess/wow64_long", "%08lX ret=%lx", CODE(s), (unsigned long)pi_ret);

    /* 第 12 类：先记下原来的，问完改回去 */
    s = pi_query(CUR, 12, 4); mode0 = *(ULONG *)pi_buf;
    /* 起来时的值跟着父进程走（真 Windows 两遍一遍 0、一遍 8000），不打 */
    SAY("NtQueryInformationProcess/hard_error_mode", "%08lX ret=%lx", CODE(s), (unsigned long)pi_ret);
    s = pi_query(CUR, 12, 8); SAY("NtQueryInformationProcess/hard_error_mode_long", "%08lX ret=%lx", CODE(s), (unsigned long)pi_ret);
    if (pi_set_process) {
        ULONG tries[] = { 0, 1, 0x8003, 0x8007, 0xffffffff };
        const char *names[] = { "0", "1", "8003", "8007", "all" };
        for (int i = 0; i < 5; i++) {
            char id[96]; v = tries[i];
            s = pi_set_process(CUR, 12, &v, 4);
            pi_query(CUR, 12, 4);
            snprintf(id, sizeof(id), "NtSetInformationProcess/hard_error_mode_%s", names[i]);
            SAY(id, "%08lX read_back=%lx", CODE(s), (unsigned long)*(ULONG *)pi_buf);
        }
        v = 0; s = pi_set_process(CUR, 12, &v, 8); SAY("NtSetInformationProcess/hard_error_mode_long", "%08lX", CODE(s));
        v = 0; s = pi_set_process(CUR, 12, &v, 2); SAY("NtSetInformationProcess/hard_error_mode_short", "%08lX", CODE(s));
        s = pi_set_process(CUR, 12, NULL, 4); SAY("NtSetInformationProcess/hard_error_mode_null", "%08lX", CODE(s));
        s = pi_set_process(CUR, 0x7777, &v, 4); SAY("NtSetInformationProcess/unknown_class", "%08lX", CODE(s));
        v = mode0; pi_set_process(CUR, 12, &v, 4);
    }

    /* 第 37 类：每个字段和自己的 PE 头对得上没有（exe 在各台机器上分别编，头里的值不进比的那一行） */
    {
        BYTE *base = (BYTE *)GetModuleHandleW(NULL);
        IMAGE_NT_HEADERS *nt = (IMAGE_NT_HEADERS *)(base + ((IMAGE_DOS_HEADER *)base)->e_lfanew);
        IMAGE_OPTIONAL_HEADER *o = &nt->OptionalHeader;
        PI_IMAGE *im = (PI_IMAGE *)pi_buf;
        WCHAR self[MAX_PATH]; WIN32_FILE_ATTRIBUTE_DATA fa; ULONG file_size = 0;
        if (GetModuleFileNameW(NULL, self, MAX_PATH) && GetFileAttributesExW(self, GetFileExInfoStandard, &fa)) file_size = fa.nFileSizeLow;
        s = pi_query(CUR, 37, sizeof(PI_IMAGE));
        SAY("NtQueryInformationProcess/image", "%08lX ret=%lx size_is_struct=%d", CODE(s), (unsigned long)pi_ret, pi_ret == sizeof(PI_IMAGE));
        if (!s) {
            ULONG_PTR entry = (ULONG_PTR)im->TransferAddress;
            SAY("NtQueryInformationProcess/image_entry", "%s", entry == (ULONG_PTR)base + o->AddressOfEntryPoint ? "loaded" : entry == (ULONG_PTR)o->ImageBase + o->AddressOfEntryPoint ? "preferred" : "other");
            SAY("NtQueryInformationProcess/image_fields", "zero_bits=%lx stack=%d,%d subsystem=%d,%d,%d os=%d,%d chars=%d,%d machine=%d code=%d flags=%x loader=%d file_size=%d checksum=%d",
                (unsigned long)im->ZeroBits, im->MaximumStackSize == o->SizeOfStackReserve, im->CommittedStackSize == o->SizeOfStackCommit,
                im->SubSystemType == o->Subsystem, im->SubSystemMajorVersion == o->MajorSubsystemVersion, im->SubSystemMinorVersion == o->MinorSubsystemVersion,
                im->MajorOperatingSystemVersion == o->MajorOperatingSystemVersion, im->MinorOperatingSystemVersion == o->MinorOperatingSystemVersion,
                im->ImageCharacteristics == nt->FileHeader.Characteristics, im->DllCharacteristics == o->DllCharacteristics,
                im->Machine == nt->FileHeader.Machine, im->ImageContainsCode, im->ImageFlags, im->LoaderFlags == o->LoaderFlags,
                im->ImageFileSize == file_size, im->CheckSum == o->CheckSum);
        }
        s = pi_query(CUR, 37, sizeof(PI_IMAGE) - 1); SAY("NtQueryInformationProcess/image_short", "%08lX ret=%lx", CODE(s), (unsigned long)pi_ret);
        s = pi_query(CUR, 37, sizeof(PI_IMAGE) + 8); SAY("NtQueryInformationProcess/image_long", "%08lX ret=%lx", CODE(s), (unsigned long)pi_ret);
    }
}

/* 线程名：设、查、设空的、长度不对的 */
typedef struct { USHORT Length, MaximumLength; WCHAR *Buffer; } PI_STRING;
static DWORD WINAPI pi_wait_thread(void *event) { WaitForSingleObject((HANDLE)event, 10000); return 0; }

static void pi_name_say(const char *id, NTS s)
{
    PI_STRING *u = (PI_STRING *)pi_buf;
    if (s) { SAY(id, "%08lX ret=%lx", CODE(s), (unsigned long)pi_ret); return; }
    SAY(id, "%08lX ret=%lx length=%u max=%u right_after=%d text=%d", CODE(s), (unsigned long)pi_ret, u->Length, u->MaximumLength,
        u->Length == 0 || (BYTE *)u->Buffer == pi_buf + sizeof(PI_STRING),
        u->Length == 14 && !memcmp(u->Buffer, L"keainie", 14));
}

static void q_procinfo_thread(void)
{
    NTS s; PI_STRING name = { 14, 16, L"keainie" }, empty = { 0, 0, NULL };
    HANDLE event = CreateEventW(NULL, TRUE, FALSE, NULL), fresh = CreateThread(NULL, 0, pi_wait_thread, event, 0, NULL);
    if (!pi_set_thread) { SAY("NtSetInformationThread/name", "missing"); return; }
    s = pi_query_thread(fresh, 38, sizeof(pi_buf)); pi_name_say("NtQueryInformationThread/name_fresh", s);
    s = pi_set_thread(fresh, 38, &name, sizeof(name)); SAY("NtSetInformationThread/name", "%08lX", CODE(s));
    s = pi_query_thread(fresh, 38, sizeof(pi_buf)); pi_name_say("NtQueryInformationThread/name", s);
    s = pi_query_thread(fresh, 38, sizeof(PI_STRING)); pi_name_say("NtQueryInformationThread/name_room_for_head_only", s);
    s = pi_query_thread(fresh, 38, 4); pi_name_say("NtQueryInformationThread/name_short", s);
    s = pi_set_thread(fresh, 38, &name, sizeof(name) - 1); SAY("NtSetInformationThread/name_short", "%08lX", CODE(s));
    s = pi_set_thread(fresh, 38, &name, sizeof(name) + 8); SAY("NtSetInformationThread/name_long", "%08lX", CODE(s));
    s = pi_set_thread(fresh, 38, &empty, sizeof(empty)); SAY("NtSetInformationThread/name_empty", "%08lX", CODE(s));
    s = pi_query_thread(fresh, 38, sizeof(pi_buf)); pi_name_say("NtQueryInformationThread/name_after_empty", s);
    { PI_STRING odd = { 3, 4, L"ab" }; s = pi_set_thread(fresh, 38, &odd, sizeof(odd)); SAY("NtSetInformationThread/name_odd_length", "%08lX", CODE(s)); }
    s = pi_set_thread(CURT, 38, &name, sizeof(name)); SAY("NtSetInformationThread/name_current", "%08lX", CODE(s));
    s = pi_query_thread(CURT, 38, sizeof(pi_buf)); pi_name_say("NtQueryInformationThread/name_current", s);
    pi_set_thread(CURT, 38, &empty, sizeof(empty));
    s = pi_set_thread(CUR, 38, &name, sizeof(name)); SAY("NtSetInformationThread/name_on_process", "%08lX", CODE(s));
    SetEvent(event); WaitForSingleObject(fresh, 10000); CloseHandle(fresh); CloseHandle(event);
}

/* 第 10 类（参照 Wine 的 ThreadZeroTlsCell，TlsFree 用它）：把每条线程里这个 TLS 槽清零。
 * 槽在 TEB 里：前 64 个是 TlsSlots，后面的在 TlsExpansionSlots 指着的地方（文档「TEB structure」「Thread Local Storage」） */
static DWORD pi_tls_index;
static volatile LONG pi_tls_seen = -1;
static HANDLE pi_tls_go, pi_tls_set;
static DWORD WINAPI pi_tls_thread(void *unused)
{
    (void)unused;
    TlsSetValue(pi_tls_index, (void *)0x5678); SetEvent(pi_tls_set);
    WaitForSingleObject(pi_tls_go, 10000);
    pi_tls_seen = TlsGetValue(pi_tls_index) == NULL;
    return 0;
}
static void pi_tls_ask(const char *id, DWORD index)
{
    NTS s; HANDLE t;
    pi_tls_index = index; pi_tls_seen = -1;
    pi_tls_go = CreateEventW(NULL, TRUE, FALSE, NULL); pi_tls_set = CreateEventW(NULL, TRUE, FALSE, NULL);
    t = CreateThread(NULL, 0, pi_tls_thread, NULL, 0, NULL);
    WaitForSingleObject(pi_tls_set, 10000);
    TlsSetValue(index, (void *)0x1234);
    s = pi_set_thread(CURT, 10, &index, 4);
    { BOOL mine = TlsGetValue(index) == NULL;
      SetEvent(pi_tls_go); WaitForSingleObject(t, 10000);
      SAY(id, "%08lX mine_zeroed=%d other_zeroed=%ld", CODE(s), mine, (long)pi_tls_seen); }
    CloseHandle(t); CloseHandle(pi_tls_go); CloseHandle(pi_tls_set);
}
static void q_procinfo_tls(void)
{
    NTS s; DWORD index, many[80], n = 0, big = TLS_OUT_OF_INDEXES, fresh_id; HANDLE event, fresh;
    if (!pi_set_thread) return;
    index = TlsAlloc();
    pi_tls_ask("NtSetInformationThread/zero_tls", index);
    s = pi_set_thread(CURT, 10, &index, 8); SAY("NtSetInformationThread/zero_tls_long", "%08lX", CODE(s));
    s = pi_set_thread(CURT, 10, &index, 2); SAY("NtSetInformationThread/zero_tls_short", "%08lX", CODE(s));
    { DWORD distant = 0x10000; s = pi_set_thread(CURT, 10, &distant, 4); SAY("NtSetInformationThread/zero_tls_out_of_range", "%08lX", CODE(s)); }
    { DWORD edge = 64 + 1024; s = pi_set_thread(CURT, 10, &edge, 4); SAY("NtSetInformationThread/zero_tls_past_expansion", "%08lX", CODE(s)); }
    event = CreateEventW(NULL, TRUE, FALSE, NULL); fresh = CreateThread(NULL, 0, pi_wait_thread, event, 0, &fresh_id);
    s = pi_set_thread(fresh, 10, &index, 4); SAY("NtSetInformationThread/zero_tls_other_thread", "%08lX", CODE(s));
    SetEvent(event); WaitForSingleObject(fresh, 10000); CloseHandle(fresh); CloseHandle(event);
    s = pi_set_thread(CUR, 10, &index, 4); SAY("NtSetInformationThread/zero_tls_on_process", "%08lX", CODE(s));
    SAY("NtSetInformationThread/zero_tls_then_free", "%d", TlsFree(index));
    /* 后面的槽（64 以后）：一直要到拿到 64 以后的一个 */
    while (n < 80) { DWORD i = TlsAlloc(); if (i == TLS_OUT_OF_INDEXES) break; many[n++] = i; if (i >= 64) { big = i; break; } }
    if (big != TLS_OUT_OF_INDEXES) pi_tls_ask("NtSetInformationThread/zero_tls_expansion", big);
    else SAY("NtSetInformationThread/zero_tls_expansion", "no_index");
    for (DWORD i = 0; i < n; i++) TlsFree(many[i]);
}

/* 列这个进程的线程：头一条是不是主线程、新开的在不在里面、最后答什么 */
static DWORD pi_main_thread_id;
static void q_procinfo_next_thread(void)
{
    NTS s; HANDLE h = NULL, next, event, fresh; DWORD fresh_id; int count = 0, found = 0, first_is_main;
    if (!pi_next_thread) { SAY("NtGetNextThread/first", "missing"); return; }
    event = CreateEventW(NULL, TRUE, FALSE, NULL);
    fresh = CreateThread(NULL, 0, pi_wait_thread, event, 0, &fresh_id);
    s = pi_next_thread(CUR, NULL, THREAD_QUERY_LIMITED_INFORMATION, 0, 0, &h);
    first_is_main = !s && GetThreadId(h) == pi_main_thread_id;
    SAY("NtGetNextThread/first", "%08lX first_is_main=%d", CODE(s), first_is_main);
    while (!s && count < 4096) {
        count++;
        if (GetThreadId(h) == fresh_id) found = 1;
        next = NULL;
        s = pi_next_thread(CUR, h, THREAD_QUERY_LIMITED_INFORMATION, 0, 0, &next);
        CloseHandle(h); h = next;
    }
    SAY("NtGetNextThread/walk", "%08lX found_new=%d at_least_two=%d", CODE(s), found, count >= 2);
    h = (HANDLE)0xa5a5;
    s = pi_next_thread(CUR, NULL, THREAD_QUERY_LIMITED_INFORMATION, 0, 1, &h); SAY("NtGetNextThread/flags_1", "%08lX untouched=%d", CODE(s), h == (HANDLE)0xa5a5);
    if (!s) CloseHandle(h);
    h = (HANDLE)0xa5a5;
    s = pi_next_thread((HANDLE)0xdead0, NULL, THREAD_QUERY_LIMITED_INFORMATION, 0, 0, &h); SAY("NtGetNextThread/bad_process", "%08lX untouched=%d", CODE(s), h == (HANDLE)0xa5a5);
    s = pi_next_thread(CUR, (HANDLE)0xdead0, THREAD_QUERY_LIMITED_INFORMATION, 0, 0, &h); SAY("NtGetNextThread/bad_thread", "%08lX", CODE(s));
    s = pi_next_thread(CUR, NULL, THREAD_QUERY_LIMITED_INFORMATION, 0, 0, NULL); SAY("NtGetNextThread/null_handle", "%08lX", CODE(s));
    s = pi_next_thread(CURT, NULL, THREAD_QUERY_LIMITED_INFORMATION, 0, 0, &h); SAY("NtGetNextThread/thread_as_process", "%08lX", CODE(s));
    h = NULL; s = pi_next_thread(CUR, NULL, THREAD_ALL_ACCESS, 2, 0, &h);
    { DWORD flags = 0; SAY("NtGetNextThread/inheritable", "%08lX inherit=%d", CODE(s), !s && GetHandleInformation(h, &flags) && (flags & HANDLE_FLAG_INHERIT)); }
    if (!s) CloseHandle(h);
    SetEvent(event); WaitForSingleObject(fresh, 10000); CloseHandle(fresh); CloseHandle(event);
}

/* 令牌的特权：TOKEN_PRIVILEGES 是个数加若干 LUID_AND_ATTRIBUTES（文档「TOKEN_PRIVILEGES」） */
typedef struct { ULONG Count; LUID Luid; ULONG Attributes; } PI_ONE;
static PI_ONE pi_one(ULONG id, ULONG attributes) { PI_ONE p; p.Count = 1; p.Luid.LowPart = id; p.Luid.HighPart = 0; p.Attributes = attributes; return p; }

static void q_procinfo_privileges(void)
{
    NTS s; HANDLE token = NULL, weak = NULL; PI_ONE p, old; ULONG ret;
    if (!pi_adjust) { SAY("NtAdjustPrivilegesToken/disable_change_notify", "missing"); return; }
    if (pNtOpenProcessToken(CUR, TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &token)) { SAY("NtAdjustPrivilegesToken/disable_change_notify", "no_token"); return; }
    pNtOpenProcessToken(CUR, TOKEN_QUERY, &weak);
    p = pi_one(23, 0); memset(&old, 0xa5, sizeof(old)); ret = 0xa5a5a5a5;
    s = pi_adjust(token, FALSE, &p, sizeof(p), &old, &ret);
    SAY("NtAdjustPrivilegesToken/disable_change_notify", "%08lX ret=%lx count=%lu luid=%lu attributes=%lx", CODE(s), (unsigned long)ret, (unsigned long)old.Count, (unsigned long)old.Luid.LowPart, (unsigned long)old.Attributes);
    p = pi_one(23, 0); memset(&old, 0xa5, sizeof(old)); ret = 0xa5a5a5a5;
    s = pi_adjust(token, FALSE, &p, sizeof(p), &old, &ret);
    SAY("NtAdjustPrivilegesToken/disable_again", "%08lX ret=%lx count=%lu", CODE(s), (unsigned long)ret, (unsigned long)old.Count);
    p = pi_one(23, SE_PRIVILEGE_ENABLED); memset(&old, 0xa5, sizeof(old)); ret = 0xa5a5a5a5;
    s = pi_adjust(token, FALSE, &p, sizeof(p), &old, &ret);
    SAY("NtAdjustPrivilegesToken/enable_change_notify", "%08lX ret=%lx count=%lu attributes=%lx", CODE(s), (unsigned long)ret, (unsigned long)old.Count, (unsigned long)old.Attributes);
    p = pi_one(23, SE_PRIVILEGE_ENABLED); s = pi_adjust(token, FALSE, &p, sizeof(p), NULL, NULL);
    SAY("NtAdjustPrivilegesToken/enable_no_old_state", "%08lX", CODE(s));
    p = pi_one(2, SE_PRIVILEGE_ENABLED); memset(&old, 0xa5, sizeof(old)); ret = 0xa5a5a5a5;
    s = pi_adjust(token, FALSE, &p, sizeof(p), &old, &ret);
    SAY("NtAdjustPrivilegesToken/not_held", "%08lX ret=%lx count=%lu", CODE(s), (unsigned long)ret, (unsigned long)old.Count);
    p = pi_one(0x9999, SE_PRIVILEGE_ENABLED); s = pi_adjust(token, FALSE, &p, sizeof(p), NULL, NULL);
    SAY("NtAdjustPrivilegesToken/no_such_privilege", "%08lX", CODE(s));
    p = pi_one(23, SE_PRIVILEGE_ENABLED); s = pi_adjust(weak, FALSE, &p, sizeof(p), NULL, NULL);
    SAY("NtAdjustPrivilegesToken/no_adjust_access", "%08lX", CODE(s));
    p = pi_one(23, 0); ret = 0xa5a5a5a5; memset(&old, 0xa5, sizeof(old));
    s = pi_adjust(token, FALSE, &p, 4, &old, &ret);
    { PI_ONE q = pi_one(23, SE_PRIVILEGE_ENABLED); PI_ONE back; ULONG r2; pi_adjust(token, FALSE, &q, sizeof(q), &back, &r2);
      SAY("NtAdjustPrivilegesToken/old_state_too_small", "%08lX ret=%lx count=%lx still_enabled=%d", CODE(s), (unsigned long)ret, (unsigned long)old.Count, back.Count == 0); }
    p = pi_one(23, 0); s = pi_adjust(token, FALSE, &p, sizeof(p), &old, NULL);
    SAY("NtAdjustPrivilegesToken/old_state_null_return", "%08lX", CODE(s));
    p = pi_one(23, SE_PRIVILEGE_ENABLED); pi_adjust(token, FALSE, &p, sizeof(p), NULL, NULL);
    s = pi_adjust(token, FALSE, NULL, 0, NULL, NULL);
    SAY("NtAdjustPrivilegesToken/null_new_state", "%08lX", CODE(s));
    p = pi_one(23, SE_PRIVILEGE_ENABLED); p.Count = 0; s = pi_adjust(token, FALSE, &p, sizeof(p), NULL, NULL);
    SAY("NtAdjustPrivilegesToken/zero_count", "%08lX", CODE(s));
    s = pi_adjust((HANDLE)0xdead0, FALSE, &p, sizeof(p), NULL, NULL);
    SAY("NtAdjustPrivilegesToken/bad_handle", "%08lX", CODE(s));
    s = pi_adjust(CUR, FALSE, &p, sizeof(p), NULL, NULL);
    SAY("NtAdjustPrivilegesToken/process_handle", "%08lX", CODE(s));
    pNtClose(weak); pNtClose(token);
}

/* 两个地址是不是同一个文件映射出来的 */
static void q_procinfo_same_file(void)
{
    NTS s; BYTE *ntdll = (BYTE *)GetModuleHandleW(L"ntdll.dll"), *k32 = (BYTE *)GetModuleHandleW(L"kernel32.dll");
    WCHAR path[MAX_PATH], dir[MAX_PATH]; HANDLE f, m1, m2; BYTE *v1 = NULL, *v2 = NULL, *v3 = NULL; DWORD done;
    void *heap = HeapAlloc(GetProcessHeap(), 0, 64);
    if (!pi_same) { SAY("NtAreMappedFilesTheSame/same_image", "missing"); return; }
    s = pi_same(ntdll, ntdll + 0x1000); SAY("NtAreMappedFilesTheSame/same_image", "%08lX", CODE(s));
    s = pi_same(ntdll, ntdll); SAY("NtAreMappedFilesTheSame/same_address", "%08lX", CODE(s));
    s = pi_same(ntdll, k32); SAY("NtAreMappedFilesTheSame/two_images", "%08lX", CODE(s));
    s = pi_same(ntdll, heap); SAY("NtAreMappedFilesTheSame/heap_second", "%08lX", CODE(s));
    s = pi_same(heap, ntdll); SAY("NtAreMappedFilesTheSame/heap_first", "%08lX", CODE(s));
    s = pi_same((void *)0x10, ntdll); SAY("NtAreMappedFilesTheSame/unmapped_first", "%08lX", CODE(s));
    s = pi_same(ntdll, (void *)0x10); SAY("NtAreMappedFilesTheSame/unmapped_second", "%08lX", CODE(s));
    /* 同一个数据文件映射两次、再和别的文件比 */
    GetTempPathW(MAX_PATH, dir); GetTempFileNameW(dir, L"kq", 0, path);
    f = CreateFileW(path, GENERIC_READ | GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, FILE_ATTRIBUTE_TEMPORARY, NULL);
    WriteFile(f, "keainie same file question", 26, &done, NULL);
    m1 = CreateFileMappingW(f, NULL, PAGE_READONLY, 0, 0, NULL); m2 = CreateFileMappingW(f, NULL, PAGE_READONLY, 0, 0, NULL);
    if (m1) v1 = MapViewOfFile(m1, FILE_MAP_READ, 0, 0, 0);
    if (m2) v2 = MapViewOfFile(m2, FILE_MAP_READ, 0, 0, 0);
    if (m1) v3 = MapViewOfFile(m1, FILE_MAP_READ, 0, 0, 0);
    s = pi_same(v1, v3); SAY("NtAreMappedFilesTheSame/data_same_section", "%08lX", CODE(s));
    s = pi_same(v1, v2); SAY("NtAreMappedFilesTheSame/data_two_sections", "%08lX", CODE(s));
    s = pi_same(v1, ntdll); SAY("NtAreMappedFilesTheSame/data_and_image", "%08lX", CODE(s));
    s = pi_same(ntdll, v1); SAY("NtAreMappedFilesTheSame/image_and_data", "%08lX", CODE(s));
    if (v1) UnmapViewOfFile(v1);
    if (v2) UnmapViewOfFile(v2);
    if (v3) UnmapViewOfFile(v3);
    if (m1) CloseHandle(m1);
    if (m2) CloseHandle(m2);
    CloseHandle(f); DeleteFileW(path); HeapFree(GetProcessHeap(), 0, heap);
}

/* 处理器拓扑：一条条记录走一遍，看大小对不对得上、各种关系有几条（个数跟机器走，只说是不是和别处一致） */
typedef struct { ULONG Relationship, Size; } PI_HEAD;
static int pi_popcount(ULONG_PTR m) { int n = 0; while (m) { n += m & 1; m >>= 1; } return n; }

/* 走一遍：每条大小不是 0、加起来正好、关系都对；数出每种几条、核的记录里一共几个处理器 */
static int pi_walk(ULONG total, ULONG want, int *records, int *processors)
{
    ULONG at = 0; *records = 0; *processors = 0;
    while (at < total) {
        PI_HEAD *h = (PI_HEAD *)(pi_buf + at);
        if (h->Size < 8 || at + h->Size > total) return 0;
        if (want != 0xffff && h->Relationship != want) return 0;
        if (h->Relationship == 0) {
            /* PROCESSOR_RELATIONSHIP：Flags、EfficiencyClass、保留 20 字节、GroupCount、GROUP_AFFINITY 数组（掩码、组号、保留） */
            BYTE *p = pi_buf + at + 8; USHORT groups = *(USHORT *)(p + 22);
            for (USHORT g = 0; g < groups; g++) *processors += pi_popcount(*(ULONG_PTR *)(p + 24 + g * (sizeof(ULONG_PTR) + 8)));
        }
        (*records)++; at += h->Size;
    }
    return at == total;
}

static void q_procinfo_topology(void)
{
    NTS s; ULONG need, rel; int records, processors; SYSTEM_INFO si;
    const struct { ULONG rel; const char *name; } asks[] = { { 0, "core" }, { 1, "numa" }, { 2, "cache" }, { 3, "package" }, { 4, "group" }, { 0xffff, "all" } };
    if (!pi_system_ex) { SAY("NtQuerySystemInformationEx/core_need", "missing"); return; }
    GetSystemInfo(&si);
    for (int i = 0; i < 6; i++) {
        char id[96];
        rel = asks[i].rel; need = 0xa5a5a5a5;
        s = pi_system_ex(107, &rel, 4, NULL, 0, &need);
        snprintf(id, sizeof(id), "NtQuerySystemInformationEx/%s_need", asks[i].name);
        SAY(id, "%08lX need_nonzero=%d", CODE(s), need != 0xa5a5a5a5 && need != 0);
        memset(pi_buf, 0xa5, sizeof(pi_buf)); pi_ret = 0xa5a5a5a5;
        s = pi_system_ex(107, &rel, 4, pi_buf, sizeof(pi_buf), &pi_ret);
        snprintf(id, sizeof(id), "NtQuerySystemInformationEx/%s", asks[i].name);
        if (s) { SAY(id, "%08lX", CODE(s)); continue; }
        int fits = pi_walk(pi_ret, rel, &records, &processors);
        if (rel == 0) SAY(id, "%08lX ret_is_need=%d walk=%d processors_match=%d", CODE(s), pi_ret == need, fits, processors == (int)si.dwNumberOfProcessors);
        else if (rel == 4) {
            /* GROUP_RELATIONSHIP：最多几组、有几组、保留 20 字节、PROCESSOR_GROUP_INFO 数组（最多几个、有几个、保留 38 字节、掩码） */
            BYTE *g = pi_buf + 8; USHORT active_groups = *(USHORT *)(g + 2);
            BYTE *info = g + 24; ULONG active = info[1]; ULONG_PTR mask = *(ULONG_PTR *)(info + 40);
            SAY(id, "%08lX ret_is_need=%d walk=%d records=%d groups=%u active_match=%d mask_match=%d max_at_least_active=%d", CODE(s), pi_ret == need, fits, records,
                active_groups, active == si.dwNumberOfProcessors, pi_popcount(mask) == (int)active, info[0] >= info[1]);
        }
        else if (rel == 1 || rel == 3) SAY(id, "%08lX ret_is_need=%d walk=%d records=%d", CODE(s), pi_ret == need, fits, records);
        else if (rel == 2) {
            /* CACHE_RELATIONSHIP：级、几路、行多大、多大、种类 */
            ULONG at = 0; int levels_ok = 1, line_ok = 1;
            while (fits && at < pi_ret) {
                BYTE *c = pi_buf + at + 8;
                levels_ok &= c[0] >= 1 && c[0] <= 4; line_ok &= *(USHORT *)(c + 2) >= 32;
                at += ((PI_HEAD *)(pi_buf + at))->Size;
            }
            SAY(id, "%08lX ret_is_need=%d walk=%d some=%d levels_ok=%d line_ok=%d", CODE(s), pi_ret == need, fits, records > 0, levels_ok, line_ok);
        }
        else SAY(id, "%08lX ret_is_need=%d walk=%d processors_match=%d", CODE(s), pi_ret == need, fits, processors == (int)si.dwNumberOfProcessors);
    }
    /* 每种头一条多大：只有 1 组时和机器无关 */
    {
        ULONG sizes[5] = { 0 };
        for (ULONG r = 0; r < 5; r++) {
            rel = r; memset(pi_buf, 0, 64);
            if (!pi_system_ex(107, &rel, 4, pi_buf, sizeof(pi_buf), &need)) sizes[r] = ((PI_HEAD *)pi_buf)->Size;
        }
        SAY("NtQuerySystemInformationEx/record_sizes", "core=%lu numa=%lu cache=%lu package=%lu group=%lu", (unsigned long)sizes[0], (unsigned long)sizes[1], (unsigned long)sizes[2], (unsigned long)sizes[3], (unsigned long)sizes[4]);
    }
    rel = 4; need = 0xa5a5a5a5;
    s = pi_system_ex(107, &rel, 4, pi_buf, 8, &need); SAY("NtQuerySystemInformationEx/group_short", "%08lX need_nonzero=%d", CODE(s), need != 0xa5a5a5a5 && need != 0);
    rel = 0x77; s = pi_system_ex(107, &rel, 4, pi_buf, sizeof(pi_buf), &need); SAY("NtQuerySystemInformationEx/unknown_relationship", "%08lX", CODE(s));
    rel = 4; s = pi_system_ex(107, &rel, 2, pi_buf, sizeof(pi_buf), &need); SAY("NtQuerySystemInformationEx/input_short", "%08lX", CODE(s));
    s = pi_system_ex(107, NULL, 0, pi_buf, sizeof(pi_buf), &need); SAY("NtQuerySystemInformationEx/no_input", "%08lX", CODE(s));
    rel = 4; s = pi_system_ex(107, &rel, 8, pi_buf, sizeof(pi_buf), &need); SAY("NtQuerySystemInformationEx/input_long", "%08lX", CODE(s));
    rel = 4; s = pi_system_ex(107, &rel, 4, pi_buf, sizeof(pi_buf), NULL); SAY("NtQuerySystemInformationEx/null_return", "%08lX", CODE(s));
}

static void q_procinfo(void)
{
    pi_main_thread_id = GetCurrentThreadId();
    pi_set_process = pi_ntdll("NtSetInformationProcess");
    pi_set_thread = pi_ntdll("NtSetInformationThread");
    pi_next_thread = pi_ntdll("NtGetNextThread");
    pi_adjust = pi_ntdll("NtAdjustPrivilegesToken");
    pi_same = pi_ntdll("NtAreMappedFilesTheSame");
    pi_system_ex = pi_ntdll("NtQuerySystemInformationEx");
    q_procinfo_process();
    q_procinfo_thread();
    q_procinfo_tls();
    q_procinfo_next_thread();
    q_procinfo_privileges();
    q_procinfo_same_file();
    q_procinfo_topology();
}
