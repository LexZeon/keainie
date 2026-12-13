/* SPDX-License-Identifier: MIT
 * 复制句柄（NtDuplicateObject，ADR 0171）。probe.c 和 single.c 共用，单题和整卷问的一样。
 * 要跑它的人给：pNtDuplicateObject、pNtCreateEvent、pNtClose、pNtQueryInformationProcess、pNtQueryInformationThread；
 * 准备动作 protect_handle，从旁边看 handle_is_open、event_is_set（host.h）。CUR_THREAD 在 q_thread.h。
 * 文档「ZwDuplicateObject」：7 个参数（源进程、源句柄、目标进程、新句柄放在哪、权限、句柄属性、选项）；
 * 选项 DUPLICATE_CLOSE_SOURCE 1、DUPLICATE_SAME_ACCESS 2、DUPLICATE_SAME_ATTRIBUTES 4（文档「DuplicateHandle」）；
 * 新句柄放在哪可以不给（「if no duplicate handle is to be created」）。权限见「Process Security and Access Rights」。
 * 新句柄有多少权限看不见（要 NtQueryObject），这里看能不能用它做要那项权限的事：查进程要 PROCESS_QUERY_LIMITED_INFORMATION，
 * event_is_set 是 WaitForSingleObject，要 SYNCHRONIZE（没有就等不了，答 0，/no_access）。 */

#define DUP_CLOSE_SOURCE 1
#define DUP_SAME_ACCESS 2
#define DUP_SAME_ATTRIBUTES 4
#define DUP_UNTOUCHED ((HANDLE)(ULONG_PTR)0xa5a5a5a4)

static HANDLE dup_event(BOOLEAN set)
{
    HANDLE h = NULL;
    return pNtCreateEvent(&h, 0x1F0003, NULL, 0, set) ? NULL : h;
}

/* 新句柄：没动、0，或者像样的（4 的倍数、和源句柄不一样） */
static const char *dup_said(HANDLE d, HANDLE from)
{
    if (d == DUP_UNTOUCHED) return "untouched";
    if (!d) return "zero";
    return d != from && !((ULONG_PTR)d & 3) ? "ok" : "odd";
}

/* 复制一个事件：成功时看新句柄像不像样、是不是同一个事件（源事件开始时就触发了）、源句柄还在不在 */
static void dup_event_ask(const char *id, HANDLE source_process, HANDLE target_process, ACCESS_MASK access, ULONG attributes, ULONG options)
{
    HANDLE e = dup_event(1), d = DUP_UNTOUCHED; NTS s = pNtDuplicateObject(source_process, e, target_process, &d, access, attributes, options);
    if (s < 0) SAY(id, "%08lX handle=%s source_open=%d", CODE(s), dup_said(d, e), handle_is_open(e));
    else SAY(id, "%08lX handle=%s same_event=%d source_open=%d", CODE(s), dup_said(d, e), event_is_set(d), handle_is_open(e));
    if (s >= 0 && d) pNtClose(d);
    if (handle_is_open(e)) pNtClose(e);
}

/* 复制进程的伪句柄，再拿新句柄查进程（要 PROCESS_QUERY_LIMITED_INFORMATION） */
static void dup_process_ask(const char *id, ACCESS_MASK access, ULONG options)
{
    ULONG_PTR buf[6]; ULONG need; HANDLE d = DUP_UNTOUCHED; NTS s = pNtDuplicateObject(CUR, CUR, CUR, &d, access, 0, options);
    if (s < 0) { SAY(id, "%08lX handle=%s", CODE(s), dup_said(d, CUR)); return; }
    SAY(id, "%08lX handle=%s query=%08lX", CODE(s), dup_said(d, CUR), CODE(pNtQueryInformationProcess(d, 0, buf, sizeof(buf), &need)));
    pNtClose(d);
}

static void q_dup(void)
{
    HANDLE e, d, weak; ULONG io; NTS s;

    /* 事件：照原样的权限、不要权限、一起关掉源句柄 */
    dup_event_ask("NtDuplicateObject/same_access", CUR, CUR, 0, 0, DUP_SAME_ACCESS);
    dup_event_ask("NtDuplicateObject/no_access", CUR, CUR, 0, 0, 0);
    dup_event_ask("NtDuplicateObject/asked_access", CUR, CUR, 0x100000 /* SYNCHRONIZE */, 0, 0);
    dup_event_ask("NtDuplicateObject/close_source", CUR, CUR, 0, 0, DUP_SAME_ACCESS | DUP_CLOSE_SOURCE);
    dup_event_ask("NtDuplicateObject/inherit", CUR, CUR, 0, 2 /* OBJ_INHERIT */, DUP_SAME_ACCESS);
    dup_event_ask("NtDuplicateObject/bad_attributes", CUR, CUR, 0, 0x10000, DUP_SAME_ACCESS);
    dup_event_ask("NtDuplicateObject/bad_options", CUR, CUR, 0, 0, DUP_SAME_ACCESS | 8);
    dup_event_ask("NtDuplicateObject/null_source_process", NULL, CUR, 0, 0, DUP_SAME_ACCESS);
    dup_event_ask("NtDuplicateObject/null_target_process", CUR, NULL, 0, 0, DUP_SAME_ACCESS);
    dup_event_ask("NtDuplicateObject/null_target_process_close_source", CUR, NULL, 0, 0, DUP_SAME_ACCESS | DUP_CLOSE_SOURCE);
    dup_event_ask("NtDuplicateObject/thread_as_target_process", CUR, CUR_THREAD, 0, 0, DUP_SAME_ACCESS);

    /* 源句柄不对 */
    d = DUP_UNTOUCHED; s = pNtDuplicateObject(CUR, (HANDLE)(ULONG_PTR)0x7ffffff0, CUR, &d, 0, 0, DUP_SAME_ACCESS);
    SAY("NtDuplicateObject/bad_source", "%08lX handle=%s", CODE(s), dup_said(d, NULL));
    d = DUP_UNTOUCHED; s = pNtDuplicateObject(CUR, NULL, CUR, &d, 0, 0, DUP_SAME_ACCESS);
    SAY("NtDuplicateObject/null_source", "%08lX handle=%s", CODE(s), dup_said(d, NULL));

    /* 新句柄放在哪不给：不关源句柄时、关源句柄时 */
    e = dup_event(0);
    s = pNtDuplicateObject(CUR, e, CUR, NULL, 0, 0, DUP_SAME_ACCESS);
    SAY("NtDuplicateObject/no_target_handle", "%08lX source_open=%d", CODE(s), handle_is_open(e));
    s = pNtDuplicateObject(CUR, e, CUR, NULL, 0, 0, DUP_CLOSE_SOURCE);
    SAY("NtDuplicateObject/no_target_handle_close_source", "%08lX source_open=%d", CODE(s), handle_is_open(e));
    if (handle_is_open(e)) pNtClose(e);
    /* 上一道答「源句柄还在」：是没关，还是关了以后新句柄落在同一个号码上？源事件已触发、新句柄不要权限：还能等就是原来的 */
    e = dup_event(1);
    s = pNtDuplicateObject(CUR, e, CUR, NULL, 0, 0, DUP_CLOSE_SOURCE);
    SAY("NtDuplicateObject/no_target_handle_close_source_waitable", "%08lX source_open=%d waitable=%d", CODE(s), handle_is_open(e), event_is_set(e));
    if (handle_is_open(e)) pNtClose(e);

    /* 权限比源句柄多：只有 SYNCHRONIZE 的句柄再要全部权限 */
    e = dup_event(1); weak = NULL;
    pNtDuplicateObject(CUR, e, CUR, &weak, 0x100000, 0, 0);
    d = DUP_UNTOUCHED; s = pNtDuplicateObject(CUR, weak, CUR, &d, 0x1F0003, 0, 0);
    SAY("NtDuplicateObject/more_access_than_source", "%08lX handle=%s same_event=%d", CODE(s), dup_said(d, weak), s >= 0 && event_is_set(d));
    if (s >= 0) pNtClose(d);
    if (weak) pNtClose(weak);

    /* 关不掉的源句柄：一起关掉源句柄时、照原样的属性时（新句柄也关不掉吗） */
    protect_handle(e, 1);
    d = DUP_UNTOUCHED; s = pNtDuplicateObject(CUR, e, CUR, &d, 0, 0, DUP_SAME_ACCESS | DUP_CLOSE_SOURCE);
    SAY("NtDuplicateObject/protected_close_source", "%08lX handle=%s source_open=%d", CODE(s), dup_said(d, e), handle_is_open(e));
    if (s >= 0 && d) pNtClose(d);
    d = DUP_UNTOUCHED; s = pNtDuplicateObject(CUR, e, CUR, &d, 0, 0, DUP_SAME_ACCESS | DUP_SAME_ATTRIBUTES);
    if (s >= 0) {
        NTS closed = pNtClose(d);
        SAY("NtDuplicateObject/protected_same_attributes", "%08lX close_new=%08lX", CODE(s), CODE(closed));
        if (closed) { protect_handle(d, 0); pNtClose(d); }
    } else SAY("NtDuplicateObject/protected_same_attributes", "%08lX", CODE(s));
    d = DUP_UNTOUCHED; s = pNtDuplicateObject(CUR, e, CUR, &d, 0, 0, DUP_SAME_ACCESS);
    if (s >= 0) SAY("NtDuplicateObject/protected_plain", "%08lX close_new=%08lX", CODE(s), CODE(pNtClose(d)));
    else SAY("NtDuplicateObject/protected_plain", "%08lX", CODE(s));
    protect_handle(e, 0);
    pNtClose(e);

    /* 进程的伪句柄：复制出真句柄，权限照要的给（只能结束的查不了），照原样是全部权限 */
    dup_process_ask("NtDuplicateObject/current_process_limited", 0x1000 /* PROCESS_QUERY_LIMITED_INFORMATION */, 0);
    dup_process_ask("NtDuplicateObject/current_process_terminate_only", 0x1 /* PROCESS_TERMINATE */, 0);
    dup_process_ask("NtDuplicateObject/current_process_same_access", 0, DUP_SAME_ACCESS);
    dup_process_ask("NtDuplicateObject/current_process_close_source", 0, DUP_SAME_ACCESS | DUP_CLOSE_SOURCE);

    /* 线程的伪句柄：复制出真句柄，拿它问有没有没做完的读写（ThreadIsIoPending 16，要 THREAD_QUERY_INFORMATION） */
    d = DUP_UNTOUCHED; s = pNtDuplicateObject(CUR, CUR_THREAD, CUR, &d, 0, 0, DUP_SAME_ACCESS);
    if (s >= 0) {
        SAY("NtDuplicateObject/current_thread", "%08lX handle=%s query=%08lX", CODE(s), dup_said(d, CUR_THREAD),
            CODE(pNtQueryInformationThread(d, 16, &io, sizeof(io), NULL)));
        pNtClose(d);
    } else SAY("NtDuplicateObject/current_thread", "%08lX handle=%s", CODE(s), dup_said(d, CUR_THREAD));
}
