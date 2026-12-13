/* SPDX-License-Identifier: MIT
 * 等一个东西触发（NtWaitForSingleObject，ADR 0179）。probe.c 和 single.c 共用，单题和整卷问的一样。
 * 用到的人先备好：pNtWaitForSingleObject、pNtCreateEvent、pNtReadFile、pNtOpenDirectoryObject、pNtClose；
 * 准备动作 weaker_handle、set_file、open_file、open_pipe、pipe_reader、named_section、named_objects（名字的拼法借 q_names.h）；
 * 从旁边看 event_is_set。
 * 依据：文档「NtWaitForSingleObject function (winternl.h)」「ZwWaitForSingleObject function (ntifs.h)」：3 个参数（句柄、能不能被叫醒、
 * 超时）；超时是 NULL 就一直等，负数是从现在起多久、正数是到哪个时刻（100 纳秒为单位），0 就是不等、马上答；
 * 答 STATUS_SUCCESS、STATUS_TIMEOUT（0x102）、STATUS_ALERTED、STATUS_USER_APC，句柄不对 STATUS_INVALID_HANDLE，
 * 没有权限 STATUS_ACCESS_DENIED；「Synchronization Object Security and Access Rights」：等要 SYNCHRONIZE；「EVENT_TYPE」：
 * 自动重置的等到一次就复原。
 * 只问马上就有结果的：等的东西已经触发了，或者超时是 0、很短、早就过了。一直等、要别的线程叫醒的以后再问。
 * 文档没说的都问：超时放的地方不能读时先说哪个、不能等的东西（文件、管道、section、目录）答什么。 */

static LARGE_INTEGER wait_time;
#define WAIT_ZERO() (wait_time.QuadPart = 0, &wait_time)
#define WAIT_FOR(v) (wait_time.QuadPart = (v), &wait_time)

static HANDLE wait_event(int type, BOOLEAN set)
{
    HANDLE h = NULL;
    pNtCreateEvent(&h, 0x1F0003, NULL, type, set);
    return h;
}

/* 等一次，句柄等完就关 */
static void wait_ask(const char *id, HANDLE h, BOOLEAN alertable, LARGE_INTEGER *timeout)
{
    st(id, pNtWaitForSingleObject(h, alertable, timeout));
    pNtClose(h);
}

/* 同一个对象再开一个只准 access 的句柄来等；开不出来就说开不出来 */
static void wait_weaker(const char *id, HANDLE h, ULONG access, LARGE_INTEGER *timeout)
{
    HANDLE weak = weaker_handle(h, access);
    if (!weak) { SAY(id, "no_handle"); return; }
    wait_ask(id, weak, FALSE, timeout);
}

static void q_wait(void)
{
    HANDLE h, other; NTS s, again; IOSB io; LARGE_INTEGER at; char buf[4]; struct object_name n; OATTR o;
    HANDLE bad = (HANDLE)(ULONG_PTR)0x7ffffff0;

    /* 事件：手动重置的等完还是触发的；自动重置的等到一次就复原（再等一次看）；没触发的马上超时 */
    h = wait_event(0, 1); s = pNtWaitForSingleObject(h, FALSE, WAIT_ZERO());
    SAY("NtWaitForSingleObject/manual_set", "%08lX set=%d", CODE(s), event_is_set(h)); pNtClose(h);
    h = wait_event(1, 1); s = pNtWaitForSingleObject(h, FALSE, WAIT_ZERO()); again = pNtWaitForSingleObject(h, FALSE, WAIT_ZERO());
    SAY("NtWaitForSingleObject/auto_set", "%08lX again=%08lX", CODE(s), CODE(again)); pNtClose(h);
    wait_ask("NtWaitForSingleObject/manual_unset", wait_event(0, 0), FALSE, WAIT_ZERO());
    wait_ask("NtWaitForSingleObject/auto_unset", wait_event(1, 0), FALSE, WAIT_ZERO());

    /* 超时的几种写法：NULL（一直等，但已经触发了）、很短的一段、早就过了的时刻、很远以后的时刻（已经触发了）、最长的一段（已经触发了） */
    wait_ask("NtWaitForSingleObject/null_timeout_set", wait_event(0, 1), FALSE, NULL);
    h = wait_event(1, 1); s = pNtWaitForSingleObject(h, FALSE, NULL); again = pNtWaitForSingleObject(h, FALSE, WAIT_ZERO());
    SAY("NtWaitForSingleObject/null_timeout_auto_set", "%08lX again=%08lX", CODE(s), CODE(again)); pNtClose(h);
    wait_ask("NtWaitForSingleObject/one_millisecond", wait_event(0, 0), FALSE, WAIT_FOR(-10000));
    wait_ask("NtWaitForSingleObject/one_tick", wait_event(0, 0), FALSE, WAIT_FOR(-1));
    wait_ask("NtWaitForSingleObject/long_ago", wait_event(0, 0), FALSE, WAIT_FOR(1));
    wait_ask("NtWaitForSingleObject/far_future_set", wait_event(0, 1), FALSE, WAIT_FOR(0x7fffffffffffffffLL));
    wait_ask("NtWaitForSingleObject/longest_set", wait_event(0, 1), FALSE, WAIT_FOR((LONGLONG)0x8000000000000000ULL));

    /* 能被叫醒的：没有排着的 APC，和不能叫醒的一样 */
    wait_ask("NtWaitForSingleObject/alertable_unset", wait_event(0, 0), TRUE, WAIT_ZERO());
    wait_ask("NtWaitForSingleObject/alertable_set", wait_event(0, 1), TRUE, WAIT_ZERO());

    /* 超时放的地方不能读；几处都错时先说哪个 */
    wait_ask("NtWaitForSingleObject/bad_timeout_set", wait_event(0, 1), FALSE, (LARGE_INTEGER *)(ULONG_PTR)1);
    wait_ask("NtWaitForSingleObject/bad_timeout_unset", wait_event(0, 0), FALSE, (LARGE_INTEGER *)(ULONG_PTR)1);
    st("NtWaitForSingleObject/bad_handle_bad_timeout", pNtWaitForSingleObject(bad, FALSE, (LARGE_INTEGER *)(ULONG_PTR)1));

    /* 句柄：不存在、0、没有 SYNCHRONIZE、只有 SYNCHRONIZE、自己这个进程、这条线程 */
    st("NtWaitForSingleObject/bad_handle", pNtWaitForSingleObject(bad, FALSE, WAIT_ZERO()));
    st("NtWaitForSingleObject/null_handle", pNtWaitForSingleObject(NULL, FALSE, WAIT_ZERO()));
    h = wait_event(0, 1);
    wait_weaker("NtWaitForSingleObject/no_synchronize", h, 1, WAIT_ZERO());
    wait_weaker("NtWaitForSingleObject/no_synchronize_bad_timeout", h, 1, (LARGE_INTEGER *)(ULONG_PTR)1);
    wait_weaker("NtWaitForSingleObject/synchronize_only", h, SYNCHRONIZE, WAIT_ZERO());
    pNtClose(h);
    st("NtWaitForSingleObject/current_process", pNtWaitForSingleObject((HANDLE)(LONG_PTR)-1, FALSE, WAIT_ZERO()));
    st("NtWaitForSingleObject/current_thread", pNtWaitForSingleObject((HANDLE)(LONG_PTR)-2, FALSE, WAIT_ZERO()));

    /* 文件：同步、异步打开的，读过以后再等一次 */
    set_file("abcdef");
    h = open_file(GENERIC_READ, 1);
    st("NtWaitForSingleObject/file_sync", pNtWaitForSingleObject(h, FALSE, WAIT_ZERO()));
    pNtReadFile(h, NULL, NULL, NULL, &io, buf, 2, NULL, NULL);
    wait_ask("NtWaitForSingleObject/file_sync_after_read", h, FALSE, WAIT_ZERO());
    h = open_file(GENERIC_READ, 0);
    st("NtWaitForSingleObject/file_async", pNtWaitForSingleObject(h, FALSE, WAIT_ZERO()));
    at.QuadPart = 1; pNtReadFile(h, NULL, NULL, NULL, &io, buf, 2, &at, NULL);
    wait_ask("NtWaitForSingleObject/file_async_after_read", h, FALSE, WAIT_ZERO());

    /* 管道：写的一端、读的一端 */
    h = open_pipe();
    st("NtWaitForSingleObject/pipe_writer", pNtWaitForSingleObject(h, FALSE, WAIT_ZERO()));
    st("NtWaitForSingleObject/pipe_reader", pNtWaitForSingleObject(pipe_reader(), FALSE, WAIT_ZERO()));
    pNtClose(pipe_reader()); pNtClose(h);

    /* 本来就不能等的：section、目录（自带的句柄没有 SYNCHRONIZE；目录再开一个只要 SYNCHRONIZE 的看。
     * section 这样再开，真 Windows 开不出来（DuplicateHandle 失败，第二十七批），问的是复制不是等，不问） */
    h = named_section("KeainieAnswersWaitSection");
    st("NtWaitForSingleObject/section", pNtWaitForSingleObject(h, FALSE, WAIT_ZERO()));
    pNtClose(h);
    names_attr(&o, NULL, object_name(&n, named_objects()));
    other = NULL; s = pNtOpenDirectoryObject(&other, 3, &o);
    if (s >= 0) {
        st("NtWaitForSingleObject/directory", pNtWaitForSingleObject(other, FALSE, WAIT_ZERO()));
        wait_weaker("NtWaitForSingleObject/directory_synchronize", other, SYNCHRONIZE, WAIT_ZERO());
        pNtClose(other);
    }
}

#undef WAIT_ZERO
#undef WAIT_FOR
