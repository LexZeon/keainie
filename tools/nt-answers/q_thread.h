/* SPDX-License-Identifier: MIT
 * 查线程（NtQueryInformationThread，ADR 0150）。probe.c 和 single.c 共用，单题和整卷问的一样。
 * 要跑它的人给：pNtQueryInformationThread、pNtClose；准备动作 start_thread、end_thread（让它自己返回 3，等它结束）、
 * new_handle、weaker_handle，和从旁边看一眼的 thread_start_address（start_thread 开的线程从哪开始跑）、
 * exe_entry（这个进程的 exe 的入口：映像基址加上头里的 AddressOfEntryPoint，文档「PE Format」）。
 * 文档「NtQueryInformationThread」；编号见 mingw-w64 的 winternl.h：9 是起始地址（一个指针），16 是有没有没做完的读写（4 个字节）。
 * 权限见文档「Thread Security and Access Rights」。 */

#ifndef THREAD_TERMINATE
#define THREAD_TERMINATE 0x1
#endif
#ifndef THREAD_QUERY_INFORMATION
#define THREAD_QUERY_INFORMATION 0x40
#endif
#ifndef THREAD_QUERY_LIMITED_INFORMATION
#define THREAD_QUERY_LIMITED_INFORMATION 0x800
#endif
#define CUR_THREAD ((HANDLE)(LONG_PTR)-2)

/* 问题目所在的这条线程（主线程）从哪开始跑：是不是 exe 的入口。用伪句柄问一次，再复制成真句柄问一次 */
static void q_current_thread(void)
{
    ULONG_PTR buf[2], entry = exe_entry(), first; ULONG need = 0; NTS s; HANDLE h;

    buf[0] = 0; s = pNtQueryInformationThread(CUR_THREAD, 9, buf, sizeof(void *), &need);
    first = buf[0];
    SAY("NtQueryInformationThread/start_address_current", "%08lX need=%lx exe_entry=%d zero=%d", CODE(s), (unsigned long)need,
        first == entry, first == 0);
    st("NtQueryInformationThread/start_address_current_short", pNtQueryInformationThread(CUR_THREAD, 9, buf, sizeof(void *) - 1, NULL));
    h = weaker_handle(CUR_THREAD, THREAD_QUERY_INFORMATION);
    buf[0] = 0; s = pNtQueryInformationThread(h, 9, buf, sizeof(void *), NULL);
    SAY("NtQueryInformationThread/start_address_current_real_handle", "%08lX opened=%d same=%d", CODE(s), h != NULL, buf[0] == first);
    if (h) pNtClose(h);
}

static void q_thread_info(void)
{
    HANDLE t = start_thread(), h; ULONG need, pending; ULONG_PTR buf[16], start = thread_start_address(); NTS s;

    if (!t) return;
    buf[0] = 0; need = 0; s = pNtQueryInformationThread(t, 9, buf, sizeof(void *), &need);
    SAY("NtQueryInformationThread/start_address", "%08lX need=%lx right=%d", CODE(s), (unsigned long)need, buf[0] == start);
    need = 0;
    st("NtQueryInformationThread/start_address_short", pNtQueryInformationThread(t, 9, buf, sizeof(void *) - 1, &need));
    SAY("NtQueryInformationThread/start_address_short_need", "%lx", (unsigned long)need);
    st("NtQueryInformationThread/start_address_long", pNtQueryInformationThread(t, 9, buf, sizeof(void *) + 8, &need));
    pending = 7; need = 0; s = pNtQueryInformationThread(CUR_THREAD, 16, &pending, 4, &need);
    SAY("NtQueryInformationThread/io_pending", "%08lX need=%lx pending=%lx", CODE(s), (unsigned long)need, (unsigned long)pending);
    /* 问当前线程：新开的那条有时还没走到等待那一步，偶尔答 pending=1（Windows 11 桌面机上两遍不一样） */
    pending = 7; s = pNtQueryInformationThread(CUR_THREAD, 16, &pending, 4, NULL);
    SAY("NtQueryInformationThread/io_pending_null_need", "%08lX pending=%lx", CODE(s), (unsigned long)pending);
    st("NtQueryInformationThread/io_pending_short", pNtQueryInformationThread(t, 16, &pending, 2, NULL));
    st("NtQueryInformationThread/bad_class", pNtQueryInformationThread(t, 0x7fff, buf, sizeof(buf), NULL));
    h = new_handle();
    st("NtQueryInformationThread/not_a_thread", pNtQueryInformationThread(h, 9, buf, sizeof(void *), NULL));
    pNtClose(h);
    st("NtQueryInformationThread/current_process", pNtQueryInformationThread(CUR, 9, buf, sizeof(void *), NULL));
    /* 权限：只能结束；只能「有限地查」；能查 */
    h = weaker_handle(t, THREAD_TERMINATE);
    st("NtQueryInformationThread/no_query_access", pNtQueryInformationThread(h, 9, buf, sizeof(void *), NULL));
    pNtClose(h);
    h = weaker_handle(t, THREAD_QUERY_LIMITED_INFORMATION);
    buf[0] = 0; s = pNtQueryInformationThread(h, 9, buf, sizeof(void *), NULL);
    SAY("NtQueryInformationThread/limited_access", "%08lX right=%d", CODE(s), buf[0] == start);
    st("NtQueryInformationThread/io_pending_limited_access", pNtQueryInformationThread(h, 16, &pending, 4, NULL));
    pNtClose(h);
    h = weaker_handle(t, THREAD_QUERY_INFORMATION);
    buf[0] = 0; s = pNtQueryInformationThread(h, 9, buf, sizeof(void *), NULL);
    SAY("NtQueryInformationThread/query_access", "%08lX right=%d", CODE(s), buf[0] == start);
    pNtClose(h);
    end_thread(t);
    buf[0] = 0; s = pNtQueryInformationThread(t, 9, buf, sizeof(void *), NULL);
    SAY("NtQueryInformationThread/start_address_after_exit", "%08lX right=%d", CODE(s), buf[0] == start);
    pNtClose(t);
    st("NtQueryInformationThread/closed", pNtQueryInformationThread(t, 9, buf, sizeof(void *), NULL));
    /* 几样一起错时先报哪个：句柄已经关了，又给了不认识的类别、不对的长度 */
    st("NtQueryInformationThread/closed_bad_class", pNtQueryInformationThread(t, 0x7fff, buf, sizeof(void *), NULL));
    st("NtQueryInformationThread/closed_short", pNtQueryInformationThread(t, 9, buf, 2, NULL));
    q_current_thread();
}
