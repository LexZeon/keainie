/* SPDX-License-Identifier: MIT
 * 查、设文件读写到哪了（NtQueryInformationFile、NtSetInformationFile 的 FilePositionInformation，ADR 0177）。probe.c 和 single.c 共用，
 * 单题和整卷问的一样。用到的人先备好的东西见 host.h：pNtQueryInformationFile、pNtSetInformationFile、pNtReadFile、pNtWriteFile、pNtClose；
 * 准备动作 set_file、open_file、new_handle、open_pipe、pipe_reader；从旁边看 file_position、file_text。
 * 依据：文档「NtQueryInformationFile function (ntifs.h)」「NtSetInformationFile function (ntifs.h)」：查什么、设什么是第 14 类
 * FilePositionInformation，结构见文档「FILE_POSITION_INFORMATION structure (wdm.h)」：一个 LARGE_INTEGER，当前位置；
 * 要读或写数据的权限、同步打开。文档没说长度不对、权限不够、异步打开、不是磁盘文件、几个参数都错时先说哪个，这些都问。 */

#define POSITION 14
#define P_FILL 0xa5
#define P_UNTOUCHED ((LONGLONG)0xa5a5a5a5a5a5a5a5ULL)
#define P_FRESH() (memset(pos, P_FILL, sizeof(pos)), io.u.Pointer = (void *)(ULONG_PTR)0x55555555, io.Information = 0x55555555)
#define P_IOSB() (io.u.Pointer == (void *)(ULONG_PTR)0x55555555 && io.Information == 0x55555555 ? "untouched" : "written")
#define P_INFO() (io.Information == 0x55555555 ? 0 : HEX(io.Information))

/* 查：结果是 at，后 8 个字节（只给 16 字节的那道会用到）动没动是 tail */
static void q_position_query(void)
{
    HANDLE h, other, bad = (HANDLE)(ULONG_PTR)0x7ffffff0; IOSB io; NTS s; LONGLONG pos[2]; LARGE_INTEGER at; char buf[4];
#define QUERY(file, into, length, class) (P_FRESH(), pNtQueryInformationFile(file, &io, into, length, class))
#define GOT(id) SAY(id, "%08lX iosb=%s info=%llx at=%s%llx tail=%s", CODE(s), P_IOSB(), P_INFO(), pos[0] == P_UNTOUCHED ? "untouched:" : "", \
                    HEX(pos[0]), pos[1] == P_UNTOUCHED ? "untouched" : "written")

    /* 同步打开的：从 0 开始，读几个字节往后走几个 */
    set_file("abcdefgh");
    h = open_file(GENERIC_READ | GENERIC_WRITE, 1);
    s = QUERY(h, pos, 8, POSITION); GOT("NtQueryInformationFile/position_start");
    pNtReadFile(h, NULL, NULL, NULL, &io, buf, 3, NULL, NULL);
    s = QUERY(h, pos, 8, POSITION); GOT("NtQueryInformationFile/position_after_read");

    /* 长度：大了、小了、0、没地方放 */
    s = QUERY(h, pos, 16, POSITION); GOT("NtQueryInformationFile/position_long");
    s = QUERY(h, pos, 7, POSITION); GOT("NtQueryInformationFile/position_short");
    s = QUERY(h, NULL, 0, POSITION); GOT("NtQueryInformationFile/position_zero");
    s = QUERY(h, NULL, 8, POSITION); GOT("NtQueryInformationFile/position_null_buffer");
    P_FRESH(); s = pNtQueryInformationFile(h, NULL, pos, 8, POSITION); GOT("NtQueryInformationFile/position_null_iosb");

    /* 查什么：0 和很大的数 */
    s = QUERY(h, pos, 8, 0); GOT("NtQueryInformationFile/class_zero");
    s = QUERY(h, pos, 8, 0x7fff); GOT("NtQueryInformationFile/bad_class");

    /* 句柄：不存在、不是文件；几处都错时先说哪个 */
    s = QUERY(bad, pos, 8, POSITION); GOT("NtQueryInformationFile/position_bad_handle");
    s = QUERY(bad, pos, 7, POSITION); GOT("NtQueryInformationFile/bad_handle_short");
    s = QUERY(bad, pos, 8, 0x7fff); GOT("NtQueryInformationFile/bad_handle_bad_class");
    s = QUERY(h, pos, 7, 0x7fff); GOT("NtQueryInformationFile/short_bad_class");
    other = new_handle();
    s = QUERY(other, pos, 8, POSITION); GOT("NtQueryInformationFile/position_event");
    pNtClose(other);

    /* 异步打开的（系统不替程序记位置）：在第 5 个字节读过以后 */
    other = open_file(GENERIC_READ, 0);
    at.QuadPart = 5; pNtReadFile(other, NULL, NULL, NULL, &io, buf, 2, &at, NULL);
    s = QUERY(other, pos, 8, POSITION); GOT("NtQueryInformationFile/position_async");
    pNtClose(other);

    /* 只有读属性的权限 */
    other = open_file(FILE_READ_ATTRIBUTES, 1);
    s = QUERY(other, pos, 8, POSITION); GOT("NtQueryInformationFile/position_attributes_only");
    pNtClose(other);

    /* 管道（写的那一端，写过两个字节） */
    other = open_pipe();
    pNtWriteFile(other, NULL, NULL, NULL, &io, "ab", 2, NULL, NULL);
    s = QUERY(other, pos, 8, POSITION); GOT("NtQueryInformationFile/position_pipe");
    pNtClose(other); pNtClose(pipe_reader());
    pNtClose(h);
#undef QUERY
#undef GOT
}

/* 设：设完从旁边看当前位置（now）；第一道再接着读两个字节，看是不是从那里读 */
static void q_position_set(void)
{
    HANDLE h, other, bad = (HANDLE)(ULONG_PTR)0x7ffffff0; IOSB io; NTS s; LONGLONG pos[2]; char buf[4];
#define SET(file, to, length, class) (P_FRESH(), pos[0] = (to), pNtSetInformationFile(file, &io, pos, length, class))
#define GOT(id, file) SAY(id, "%08lX iosb=%s info=%llx now=%llx", CODE(s), P_IOSB(), P_INFO(), HEX(file_position(file)))

    set_file("abcdefgh");
    h = open_file(GENERIC_READ | GENERIC_WRITE, 1);
    s = SET(h, 6, 8, POSITION); GOT("NtSetInformationFile/position", h);
    memset(buf, '#', sizeof(buf)); pNtReadFile(h, NULL, NULL, NULL, &io, buf, 2, NULL, NULL);
    SAY("NtSetInformationFile/position_then_read", "buf=%c%c now=%llx", buf[0], buf[1], HEX(file_position(h)));

    /* 设到末尾以后：不会把文件变长 */
    s = SET(h, 100, 8, POSITION); GOT("NtSetInformationFile/position_past_end", h);
    SAY("NtSetInformationFile/position_past_end_text", "%s", file_text());
    s = SET(h, 0x7fffffffffffffffLL, 8, POSITION); GOT("NtSetInformationFile/position_huge", h);
    s = SET(h, -1, 8, POSITION); GOT("NtSetInformationFile/position_negative", h);
    s = SET(h, 1, 8, POSITION); GOT("NtSetInformationFile/position_back", h);

    /* 长度：大了、小了；没地方拿、没地方放结果 */
    s = SET(h, 2, 16, POSITION); GOT("NtSetInformationFile/position_long", h);
    s = SET(h, 3, 7, POSITION); GOT("NtSetInformationFile/position_short", h);
    P_FRESH(); s = pNtSetInformationFile(h, &io, NULL, 8, POSITION); GOT("NtSetInformationFile/position_null_buffer", h);
    P_FRESH(); pos[0] = 4; s = pNtSetInformationFile(h, NULL, pos, 8, POSITION); GOT("NtSetInformationFile/position_null_iosb", h);

    /* 设什么：0 和很大的数 */
    s = SET(h, 5, 8, 0); GOT("NtSetInformationFile/class_zero", h);
    s = SET(h, 5, 8, 0x7fff); GOT("NtSetInformationFile/bad_class", h);

    /* 句柄：不存在、不是文件；几处都错时先说哪个 */
    s = SET(bad, 5, 8, POSITION); GOT("NtSetInformationFile/position_bad_handle", h);
    s = SET(bad, 5, 7, POSITION); GOT("NtSetInformationFile/bad_handle_short", h);
    s = SET(bad, 5, 8, 0x7fff); GOT("NtSetInformationFile/bad_handle_bad_class", h);
    s = SET(h, 5, 7, 0x7fff); GOT("NtSetInformationFile/short_bad_class", h);
    other = new_handle();
    s = SET(other, 5, 8, POSITION); GOT("NtSetInformationFile/position_event", h);
    pNtClose(other);

    /* 异步打开的、只有读属性权限的、管道 */
    other = open_file(GENERIC_READ, 0);
    s = SET(other, 5, 8, POSITION); GOT("NtSetInformationFile/position_async", other);
    pNtClose(other);
    other = open_file(FILE_READ_ATTRIBUTES, 1);
    s = SET(other, 5, 8, POSITION); GOT("NtSetInformationFile/position_attributes_only", other);
    pNtClose(other);
    other = open_pipe();
    s = SET(other, 5, 8, POSITION); GOT("NtSetInformationFile/position_pipe", h);
    pNtClose(other); pNtClose(pipe_reader());
    pNtClose(h);
#undef SET
#undef GOT
}
#undef POSITION
#undef P_FILL
#undef P_UNTOUCHED
#undef P_FRESH
#undef P_IOSB
#undef P_INFO
