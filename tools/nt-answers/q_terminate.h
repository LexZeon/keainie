/* SPDX-License-Identifier: MIT
 * NtTerminateProcess 的题。两边共用这一份，用到的人先备好的东西见 host.h。
 * 依据：文档「ZwTerminateProcess function (ntddk.h)」。 */

/* 子进程里做的事（start_child 的参数），结果放在退出码里 */
enum { CHILD_RESTS, CHILD_ENDS_ITSELF, CHILD_BIG_CODE, CHILD_REAL_HANDLE, CHILD_NULL_ALONE, CHILD_NULL_TWICE, CHILD_NULL_WITH_THREAD };
static int child(int what)
{
    HANDLE t; NTS s;

    switch (what) {
    case CHILD_RESTS: rest(); break;
    case CHILD_ENDS_ITSELF: pNtTerminateProcess(CUR, 0x77); break;
    case CHILD_BIG_CODE: pNtTerminateProcess(CUR, (NTS)0xC0001200); break; /* 低 8 位是 0，别的系统容易当成「成功」 */
    case CHILD_REAL_HANDLE: pNtTerminateProcess(weaker_handle(CUR, PROCESS_TERMINATE), 0x78); break;
    case CHILD_NULL_ALONE: s = pNtTerminateProcess(NULL, 0x55); pNtTerminateProcess(CUR, s ? 0x200 : 0x100); break;
    case CHILD_NULL_TWICE: pNtTerminateProcess(NULL, 0x55); s = pNtTerminateProcess(NULL, 0x56); pNtTerminateProcess(CUR, s ? 0x200 : 0x100); break;
    case CHILD_NULL_WITH_THREAD: /* 句柄是 NULL：别的线程都结束，自己接着跑 */
        t = start_thread();
        s = pNtTerminateProcess(NULL, 0x55);
        pNtTerminateProcess(CUR, s ? 0x200 : 0x100 + (NTS)thread_exit_code(t));
    }
    return 1; /* 走到这里说明没结束掉 */
}

static void q_terminate(void)
{
    HANDLE p = start_child(CHILD_RESTS), limited, event; NTS s;
#define ENDS(id, what) do { p = start_child(what); SAY(id, "exit=%lx", (unsigned long)exit_code(p)); pNtClose(p); } while (0)

    /* 开不了子进程（底座还不会建进程）就这一组都不问（ADR 0188）：不然下面拿的是 NULL，NtTerminateProcess(NULL, …) 先结束
     * 这个进程别的线程，第二次就把整个出题程序结束了，后面几组全丢。真 Windows 上子进程总开得起来，答案不变 */
    if (!p) return;
    limited = weaker_handle(p, PROCESS_QUERY_LIMITED_INFORMATION);
    st("NtTerminateProcess/no_terminate_access", pNtTerminateProcess(limited, 1));
    s = pNtTerminateProcess(p, 0x1234);
    SAY("NtTerminateProcess/other", "%08lX exit=%lx", CODE(s), (unsigned long)exit_code(p));
    s = pNtTerminateProcess(p, 0x5678);
    SAY("NtTerminateProcess/already_exited", "%08lX exit=%lx", CODE(s), (unsigned long)exit_code(p));
    st("NtTerminateProcess/already_exited_no_access", pNtTerminateProcess(limited, 1));
    pNtClose(limited); pNtClose(p);
    st("NtTerminateProcess/closed", pNtTerminateProcess(p, 1));
    event = new_handle(); st("NtTerminateProcess/not_a_process", pNtTerminateProcess(event, 1)); pNtClose(event);
    st("NtTerminateProcess/current_thread", pNtTerminateProcess((HANDLE)(LONG_PTR)-2, 1));
    st("NtTerminateProcess/minus_3", pNtTerminateProcess((HANDLE)(LONG_PTR)-3, 1));

    p = start_child(CHILD_ENDS_ITSELF); exit_code(p);
    st("NtTerminateProcess/ended_itself", pNtTerminateProcess(p, 1)); pNtClose(p);
    ENDS("NtTerminateProcess/self", CHILD_ENDS_ITSELF);
    ENDS("NtTerminateProcess/self_big_code", CHILD_BIG_CODE);
    ENDS("NtTerminateProcess/self_by_real_handle", CHILD_REAL_HANDLE);
    ENDS("NtTerminateProcess/null_alone", CHILD_NULL_ALONE);
    ENDS("NtTerminateProcess/null_twice", CHILD_NULL_TWICE);
    ENDS("NtTerminateProcess/null_ends_other_threads", CHILD_NULL_WITH_THREAD);
#undef ENDS
}
