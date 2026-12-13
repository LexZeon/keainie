/* SPDX-License-Identifier: MIT
 * 读文件（NtReadFile，ADR 0172）。probe.c 和 single.c 共用，单题和整卷问的一样。用到的人先备好的东西见 host.h：
 * pNtReadFile、pNtClose；准备动作 set_file、open_file、new_handle、half_readable，从旁边看 file_position、event_is_set。
 * 依据：文档「NtReadFile function (ntifs.h)」：参数和 NtWriteFile 一样（句柄、事件、APC、APC 的参数、IO_STATUS_BLOCK、
 * 放在哪、读多少、从哪读、Key）；读到末尾是 STATUS_END_OF_FILE（文档「NTSTATUS Values」C0000011）。
 * 文档没说检查的先后，用两处都错的参数来问。管道要等底座能开管道（下一轮），这里只问磁盘上的文件。 */

/* 读到的：没动的字节是 #，0 是点 */
static const char *read_shown(const char *buf, int n)
{
    static char text[20]; int i;
    for (i = 0; i < n && i < 16; i++) text[i] = buf[i] ? buf[i] : '.';
    text[i] = 0;
    return text;
}

static void q_read(void)
{
    HANDLE h, event = new_handle(), other, bad = (HANDLE)(ULONG_PTR)0x7ffffff0; IOSB io; LARGE_INTEGER at; NTS s; char buf[16];
    char *half = (char *)half_readable();
#define FRESH() (memset(buf, '#', sizeof(buf)), io.u.Pointer = (void *)(ULONG_PTR)0x55555555, io.Information = 0x55555555)
#define READ(file, event, into, length, offset) (FRESH(), pNtReadFile(file, event, NULL, NULL, &io, into, length, offset, NULL))
#define IOSB_SAID() (io.u.Pointer == (void *)(ULONG_PTR)0x55555555 && io.Information == 0x55555555 ? "untouched" : "written")
#define GOT(id) SAY(id, "%08lX iosb=%s info=%llx position=%d buf=%s", CODE(s), IOSB_SAID(), \
                    io.Information == 0x55555555 ? 0 : HEX(io.Information), (int)file_position(h), read_shown(buf, 6))
#define AT(n) (at.QuadPart = (n), &at)

    /* 一段一段往后读：读到末尾前读不满，到了末尾报 END_OF_FILE */
    set_file("abcdefgh");
    h = open_file(GENERIC_READ, 1);
    s = READ(h, NULL, buf, 3, NULL); GOT("NtReadFile/three");
    s = READ(h, NULL, buf, 3, NULL); GOT("NtReadFile/continues");
    s = READ(h, NULL, buf, 5, NULL); GOT("NtReadFile/short_at_end");
    s = READ(h, NULL, buf, 3, NULL); GOT("NtReadFile/at_end");
    s = READ(h, NULL, buf, 0, NULL); GOT("NtReadFile/zero_at_end");
    s = READ(h, NULL, buf, 0, AT(0)); GOT("NtReadFile/zero_at_start");

    /* 从哪读：给了位置就从那里，当前位置跟着走；-2 是当前位置，-1 在写里是末尾 */
    s = READ(h, NULL, buf, 2, AT(1)); GOT("NtReadFile/at_offset");
    s = READ(h, NULL, buf, 2, AT(-2)); GOT("NtReadFile/current_position");
    s = READ(h, NULL, buf, 2, AT(-1)); GOT("NtReadFile/end_of_file_offset");
    s = READ(h, NULL, buf, 2, AT(-5)); GOT("NtReadFile/negative_offset");
    s = READ(h, NULL, buf, 2, AT(100)); GOT("NtReadFile/past_end_offset");
    s = READ(h, NULL, buf, 2, AT(8)); GOT("NtReadFile/offset_at_end");

    /* 坏地址 */
    s = READ(h, NULL, NULL, 3, AT(0)); GOT("NtReadFile/null_buffer");
    s = READ(h, NULL, NULL, 0, AT(0)); GOT("NtReadFile/null_buffer_zero");
    s = READ(h, NULL, buf, 3, (LARGE_INTEGER *)(ULONG_PTR)8); GOT("NtReadFile/bad_offset_pointer");
    FRESH(); st("NtReadFile/null_iosb", pNtReadFile(h, NULL, NULL, NULL, NULL, buf, 3, AT(0), NULL));
    SAY("NtReadFile/null_iosb_position", "position=%d buf=%s", (int)file_position(h), read_shown(buf, 6));
    /* 放的地方只有前 4 个字节能写：读 8 个会怎样，前 4 个写进去没有 */
    s = READ(h, NULL, half, 8, AT(0));
    SAY("NtReadFile/half_writable", "%08lX iosb=%s position=%d first=%.4s", CODE(s), IOSB_SAID(), (int)file_position(h), half);
    memcpy(half, "half", 4);
    s = READ(h, NULL, half, 3, AT(0));
    SAY("NtReadFile/half_writable_fits", "%08lX position=%d first=%.4s", CODE(s), (int)file_position(h), half);
    memcpy(half, "half", 4);

    /* 读完触发的事件 */
    s = READ(h, event, buf, 2, AT(0)); SAY("NtReadFile/sets_event", "%08lX set=%d buf=%s", CODE(s), event_is_set(event), read_shown(buf, 4));
    other = new_handle();
    s = READ(h, other, buf, 2, AT(8)); SAY("NtReadFile/at_end_event", "%08lX set=%d", CODE(s), event_is_set(other));
    pNtClose(other);
    s = READ(h, bad, buf, 2, AT(0)); GOT("NtReadFile/bad_event");
    s = READ(h, h, buf, 2, AT(0)); GOT("NtReadFile/event_is_a_file");
    other = weaker_handle(event, SYNCHRONIZE);
    s = READ(h, other, buf, 2, AT(0)); GOT("NtReadFile/event_only_for_waiting");
    pNtClose(other);

    /* 两处都不对时先报哪个 */
    st("NtReadFile/bad_event_null_buffer", READ(h, bad, NULL, 1, AT(0)));
    st("NtReadFile/bad_event_null_iosb", pNtReadFile(h, bad, NULL, NULL, NULL, buf, 1, AT(0), NULL));
    st("NtReadFile/negative_offset_null_buffer", READ(h, NULL, NULL, 1, AT(-5)));
    st("NtReadFile/bad_event_negative_offset", READ(h, bad, buf, 1, AT(-5)));
    st("NtReadFile/past_end_null_buffer", READ(h, NULL, NULL, 1, AT(100)));
    pNtClose(h);

    /* 句柄不对 */
    s = READ(h, NULL, buf, 1, AT(0)); SAY("NtReadFile/closed_handle", "%08lX iosb=%s buf=%s", CODE(s), IOSB_SAID(), read_shown(buf, 2));
    st("NtReadFile/closed_null_buffer", READ(h, NULL, NULL, 1, AT(0)));
    st("NtReadFile/not_a_file", READ(event, NULL, buf, 1, AT(0)));
    st("NtReadFile/current_process_as_file", READ(CUR, NULL, buf, 1, AT(0)));
    h = open_file(GENERIC_WRITE, 1);
    s = READ(h, NULL, buf, 1, AT(0)); GOT("NtReadFile/write_only_handle");
    st("NtReadFile/write_only_null_buffer", READ(h, NULL, NULL, 1, AT(0)));
    pNtClose(h);

    /* 没让系统记当前位置的：不给位置不行，给了就照读 */
    h = open_file(GENERIC_READ, 0);
    s = READ(h, NULL, buf, 2, NULL); GOT("NtReadFile/no_position_null_offset");
    s = READ(h, NULL, buf, 2, AT(-2)); GOT("NtReadFile/no_position_current_position");
    s = READ(h, NULL, buf, 2, AT(3)); GOT("NtReadFile/no_position_at_offset");
    pNtClose(h);

    /* 空文件 */
    set_file("");
    h = open_file(GENERIC_READ, 1);
    s = READ(h, NULL, buf, 4, NULL); GOT("NtReadFile/empty_file");
    s = READ(h, NULL, buf, 0, NULL); GOT("NtReadFile/empty_file_zero");
    pNtClose(h);
    pNtClose(event);
#undef FRESH
#undef READ
#undef IOSB_SAID
#undef GOT
#undef AT
}
