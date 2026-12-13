/* SPDX-License-Identifier: MIT
 * NtWriteFile 的题。两边共用这一份，用到的人先备好的东西见 host.h。
 * 依据：文档「NtWriteFile function (ntifs.h)」。文档没说检查的先后，用两处都错的参数来问。 */
static void q_write(void)
{
    HANDLE h, event = new_handle(), other, bad = (HANDLE)(ULONG_PTR)0x7ffffff0; /* 没发过的号。关掉的号会发给别的对象，不能拿来当坏句柄 */
     IOSB io; LARGE_INTEGER at; NTS s;
#define WRITE(file, event, text, length, offset) pNtWriteFile(file, event, NULL, NULL, &io, text, length, offset, NULL)
#define RESULT(id) SAY(id, "%08lX info=%llx position=%d text=%s", CODE(s), HEX(io.Information), (int)file_position(h), file_text())
#define AT(n) (at.QuadPart = (n), &at)

    set_file("");
    h = open_file(GENERIC_WRITE, 1);
    s = WRITE(h, NULL, "hello", 5, NULL);
    SAY("NtWriteFile/five", "%08lX iosb=%08lX info=%llx", CODE(s), CODE(io.u.Status), HEX(io.Information));
    s = WRITE(h, NULL, "", 0, NULL); SAY("NtWriteFile/zero", "%08lX info=%llx", CODE(s), HEX(io.Information));
    st("NtWriteFile/zero_null_buffer", WRITE(h, NULL, NULL, 0, NULL));
    st("NtWriteFile/negative_offset", WRITE(h, NULL, "x", 1, AT(-5)));
    st("NtWriteFile/minus_3", WRITE(h, NULL, "x", 1, AT(-3)));
    st("NtWriteFile/null_buffer", WRITE(h, NULL, NULL, 1, NULL));
    st("NtWriteFile/null_iosb", pNtWriteFile(h, NULL, NULL, NULL, NULL, "x", 1, NULL, NULL));
    st("NtWriteFile/bad_offset_pointer", WRITE(h, NULL, "x", 1, (LARGE_INTEGER *)(ULONG_PTR)8));
    SAY("NtWriteFile/failures_write_nothing", "text=%s", file_text());
    pNtClose(h);

    /* 写在哪：给了位置就写那里，当前位置跟着走；-2 是当前位置，-1 是文件末尾 */
    set_file("abcdefgh");
    h = open_file(GENERIC_WRITE, 1);
    s = WRITE(h, NULL, "XY", 2, AT(2)); RESULT("NtWriteFile/at_offset");
    s = WRITE(h, NULL, "Z", 1, NULL); RESULT("NtWriteFile/continues_after_offset");
    s = WRITE(h, NULL, "W", 1, AT(-2)); RESULT("NtWriteFile/current_position");
    s = WRITE(h, NULL, "!", 1, AT(-1)); RESULT("NtWriteFile/end_of_file");
    s = WRITE(h, NULL, "?", 1, AT(12)); RESULT("NtWriteFile/past_end_fills_zero");
    s = WRITE(h, NULL, "", 0, AT(100)); RESULT("NtWriteFile/zero_past_end");
    s = WRITE(h, NULL, NULL, 1, AT(3)); SAY("NtWriteFile/failure_keeps_position", "%08lX position=%d", CODE(s), (int)file_position(h));
    pNtClose(h);

    /* 只有「追加」权限：给的位置不算数，总是写在末尾 */
    set_file("abc");
    h = open_file(FILE_APPEND_DATA, 1);
    s = WRITE(h, NULL, "+", 1, AT(0)); RESULT("NtWriteFile/append_only");
    s = WRITE(h, NULL, "+", 1, AT(-5)); SAY("NtWriteFile/append_only_negative_offset", "%08lX text=%s", CODE(s), file_text());
    pNtClose(h);
    /* 没让系统记当前位置的：不给位置不行 */
    h = open_file(GENERIC_WRITE, 0);
    st("NtWriteFile/no_position_null_offset", WRITE(h, NULL, "x", 1, NULL));
    st("NtWriteFile/no_position_current_position", WRITE(h, NULL, "x", 1, AT(-2)));
    pNtClose(h);

    /* 写完触发的事件 */
    set_file("");
    h = open_file(GENERIC_WRITE, 1);
    s = WRITE(h, event, "x", 1, NULL); SAY("NtWriteFile/sets_event", "%08lX set=%d", CODE(s), event_is_set(event));
    s = WRITE(h, bad, "x", 1, NULL); SAY("NtWriteFile/bad_event", "%08lX text=%s", CODE(s), file_text());
    s = WRITE(h, h, "x", 1, NULL); SAY("NtWriteFile/event_is_a_file", "%08lX text=%s", CODE(s), file_text());
    other = new_handle();
    s = WRITE(h, other, NULL, 1, NULL); SAY("NtWriteFile/failure_event", "%08lX set=%d", CODE(s), event_is_set(other));
    pNtClose(other);
    other = weaker_handle(event, SYNCHRONIZE);
    s = WRITE(h, other, "x", 1, NULL); SAY("NtWriteFile/event_only_for_waiting", "%08lX text=%s", CODE(s), file_text());
    pNtClose(other);

    io.u.Pointer = (void *)(ULONG_PTR)0x55555555; io.Information = 0x55555555; WRITE(h, NULL, NULL, 1, NULL);
    SAY("NtWriteFile/null_buffer_leaves_iosb", "untouched=%d", io.u.Pointer == (void *)(ULONG_PTR)0x55555555 && io.Information == 0x55555555);

    /* 句柄不对，和两处都不对时先报哪个 */
    st("NtWriteFile/not_a_file", WRITE(event, NULL, "x", 1, NULL));
    st("NtWriteFile/not_a_file_null_buffer", WRITE(event, NULL, NULL, 1, NULL));
    st("NtWriteFile/current_process_as_file", WRITE(CUR, NULL, "x", 1, NULL));
    st("NtWriteFile/bad_event_null_buffer", WRITE(h, bad, NULL, 1, NULL));
    st("NtWriteFile/bad_event_null_iosb", pNtWriteFile(h, bad, NULL, NULL, NULL, "x", 1, NULL, NULL));
    st("NtWriteFile/bad_event_bad_offset_pointer", WRITE(h, bad, "x", 1, (LARGE_INTEGER *)(ULONG_PTR)8));
    st("NtWriteFile/negative_offset_null_iosb", pNtWriteFile(h, NULL, NULL, NULL, NULL, "x", 1, AT(-5), NULL));
    st("NtWriteFile/negative_offset_null_buffer", WRITE(h, NULL, NULL, 1, AT(-5)));
    st("NtWriteFile/bad_event_negative_offset", WRITE(h, bad, "x", 1, AT(-5)));
    pNtClose(h);
    st("NtWriteFile/closed_handle", WRITE(h, NULL, "x", 1, NULL));
    st("NtWriteFile/closed_null_iosb", pNtWriteFile(h, NULL, NULL, NULL, NULL, "x", 1, NULL, NULL));
    st("NtWriteFile/closed_null_buffer", WRITE(h, NULL, NULL, 1, NULL));
    st("NtWriteFile/closed_negative_offset", WRITE(h, NULL, "x", 1, AT(-5)));
    io.u.Pointer = (void *)(ULONG_PTR)0x55555555; io.Information = 0x55555555; WRITE(h, NULL, "x", 1, NULL);
    SAY("NtWriteFile/closed_leaves_iosb", "untouched=%d", io.u.Pointer == (void *)(ULONG_PTR)0x55555555 && io.Information == 0x55555555);
    h = open_file(GENERIC_READ, 1);
    st("NtWriteFile/readonly_handle", WRITE(h, NULL, "x", 1, NULL));
    st("NtWriteFile/readonly_null_iosb", pNtWriteFile(h, NULL, NULL, NULL, NULL, "x", 1, NULL, NULL));
    st("NtWriteFile/readonly_null_buffer", WRITE(h, NULL, NULL, 1, NULL));
    st("NtWriteFile/readonly_negative_offset", WRITE(h, NULL, "x", 1, AT(-5)));
    st("NtWriteFile/readonly_bad_event", WRITE(h, bad, "x", 1, NULL));
    st("NtWriteFile/readonly_zero", WRITE(h, NULL, "", 0, NULL));
    pNtClose(h);

    /* 数据只有前一半能读：会不会写进一半 */
    set_file("abcdefghijkl");
    h = open_file(GENERIC_WRITE, 1);
    s = WRITE(h, NULL, half_readable(), 8, NULL); SAY("NtWriteFile/half_readable", "%08lX position=%d text=%s", CODE(s), (int)file_position(h), file_text());
    s = WRITE(h, NULL, half_readable(), 8, AT(-1)); SAY("NtWriteFile/half_readable_at_end", "%08lX position=%d text=%s", CODE(s), (int)file_position(h), file_text());
    pNtClose(h);

    /* 管道：没有位置这回事，给了会怎样 */
    h = open_pipe();
#define SENT(id) SAY(id, "%08lX info=%llx text=%s", CODE(s), s ? 0 : HEX(io.Information), pipe_text())
    s = WRITE(h, NULL, "hello", 5, NULL); SENT("NtWriteFile/pipe");
    s = WRITE(h, NULL, "a", 1, AT(5)); SENT("NtWriteFile/pipe_offset");
    s = WRITE(h, NULL, "b", 1, AT(-1)); SENT("NtWriteFile/pipe_end_of_file");
    s = WRITE(h, NULL, "c", 1, AT(-2)); SENT("NtWriteFile/pipe_current_position");
    s = WRITE(h, NULL, "d", 1, AT(-5)); SENT("NtWriteFile/pipe_negative_offset");
    s = WRITE(h, NULL, "", 0, NULL); SENT("NtWriteFile/pipe_zero");
    s = WRITE(h, NULL, NULL, 1, NULL); SENT("NtWriteFile/pipe_null_buffer");
    s = WRITE(h, NULL, half_readable(), 8, NULL); SENT("NtWriteFile/pipe_half_readable");
    s = WRITE(h, bad, "e", 1, NULL); SENT("NtWriteFile/pipe_bad_event");
    other = new_handle();
    s = WRITE(h, other, "f", 1, NULL); SAY("NtWriteFile/pipe_sets_event", "%08lX set=%d text=%s", CODE(s), event_is_set(other), pipe_text());
    pNtClose(other);
    other = weaker_handle(h, FILE_APPEND_DATA); s = WRITE(other, NULL, "g", 1, NULL); SENT("NtWriteFile/pipe_append_only"); pNtClose(other);
    s = WRITE(pipe_reader(), NULL, "h", 1, NULL); SENT("NtWriteFile/pipe_read_end");
    /* 读的一端没人了 */
    pNtClose(pipe_reader());
    other = new_handle();
    st("NtWriteFile/pipe_broken", WRITE(h, NULL, "i", 1, NULL));
    s = WRITE(h, other, "i", 1, NULL); SAY("NtWriteFile/pipe_broken_event", "%08lX set=%d", CODE(s), event_is_set(other));
    st("NtWriteFile/pipe_broken_zero", WRITE(h, NULL, "", 0, NULL));
    st("NtWriteFile/pipe_broken_null_buffer", WRITE(h, NULL, NULL, 1, NULL));
    pNtClose(other);
    pNtClose(h);

    /* 控制台（打印到窗口里） */
    h = open_console();
#define SHOWN(id) SAY(id, "%08lX info=%llx text=%s", CODE(s), s ? 0 : HEX(io.Information), console_text(h))
    s = WRITE(h, NULL, "hello", 5, NULL); SHOWN("NtWriteFile/console");
    s = WRITE(h, NULL, "a", 1, AT(1)); SHOWN("NtWriteFile/console_offset");
    s = WRITE(h, NULL, "b", 1, AT(-1)); SHOWN("NtWriteFile/console_end_of_file");
    s = WRITE(h, NULL, "c", 1, AT(-2)); SHOWN("NtWriteFile/console_current_position");
    s = WRITE(h, NULL, "d", 1, AT(-5)); SHOWN("NtWriteFile/console_negative_offset");
    s = WRITE(h, NULL, "", 0, NULL); SHOWN("NtWriteFile/console_zero");
    s = WRITE(h, NULL, NULL, 1, NULL); SHOWN("NtWriteFile/console_null_buffer");
    s = WRITE(h, NULL, half_readable(), 8, NULL); SHOWN("NtWriteFile/console_half_readable");
    s = WRITE(h, bad, "e", 1, NULL); SHOWN("NtWriteFile/console_bad_event");
    other = new_handle();
    s = WRITE(h, other, "f", 1, NULL); SAY("NtWriteFile/console_sets_event", "%08lX set=%d text=%s", CODE(s), event_is_set(other), console_text(h));
    pNtClose(other);
    other = weaker_handle(h, GENERIC_READ); st("NtWriteFile/console_read_only", WRITE(other, NULL, "g", 1, NULL)); pNtClose(other);
    pNtClose(h);
    pNtClose(event);
#undef SENT
#undef SHOWN
#undef WRITE
#undef RESULT
#undef AT
}
