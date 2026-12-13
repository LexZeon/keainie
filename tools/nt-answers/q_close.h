/* SPDX-License-Identifier: MIT
 * NtClose 的题。两边共用这一份：probe.c（整卷）和 single.c（单题，见 ADR 0130）。用到的人先备好 pNtClose、st、SAY，和 host.h 里的东西。 */
static void q_close(void)
{
    HANDLE h = new_handle();
    st("NtClose/ok", pNtClose(h));
    st("NtClose/twice", pNtClose(h));
    st("NtClose/null", pNtClose(NULL));
    st("NtClose/current_process", pNtClose(CUR));
    st("NtClose/current_thread", pNtClose((HANDLE)(LONG_PTR)-2));
    st("NtClose/unaligned_garbage", pNtClose((HANDLE)(ULONG_PTR)0x7ffffff3));
    /* 句柄的低两位：系统给的总是 0，程序可以借来做记号（微软博客「Why are kernel HANDLEs always a multiple of four?」） */
    h = new_handle();
    { NTS s = pNtClose((HANDLE)((ULONG_PTR)h | 3));
      SAY("NtClose/low_bits", "%08lX low=%d still_open=%d", CODE(s), (int)((ULONG_PTR)h & 3), handle_is_open(h)); if (s) pNtClose(h); }
    /* 文档：被 HANDLE_FLAG_PROTECT_FROM_CLOSE 保护的句柄关不掉 */
    h = new_handle();
    protect_handle(h, 1);
    st("NtClose/protected", pNtClose(h));
    protect_handle(h, 0);
    st("NtClose/protected_then_not", pNtClose(h));
    /* -4、-5、-6 是文档里写的令牌伪句柄，-3、-7 不是 */
    st("NtClose/minus_3", pNtClose((HANDLE)(LONG_PTR)-3));
    st("NtClose/minus_4", pNtClose((HANDLE)(LONG_PTR)-4));
    st("NtClose/minus_5", pNtClose((HANDLE)(LONG_PTR)-5));
    st("NtClose/minus_6", pNtClose((HANDLE)(LONG_PTR)-6));
    st("NtClose/minus_7", pNtClose((HANDLE)(LONG_PTR)-7));
}
