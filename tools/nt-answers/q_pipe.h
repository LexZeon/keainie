/* SPDX-License-Identifier: MIT
 * 开管道（NtCreateNamedPipeFile，ADR 0173）。probe.c 和 single.c 共用，单题和整卷问的一样。
 * 用到的人先备好：pNtCreateNamedPipeFile、pNtOpenFile、pNtCreateFile、pNtReadFile、pNtWriteFile、pNtClose；准备动作 new_handle，
 * 从旁边看 event_is_set；名字的拼法借 q_names.h 的 object_name、names_attr。题号都用 NtCreateNamedPipeFile/ 开头，
 * 打开另一端、读写也算在这一组里（单题记分只比这一种调用开头的题）。
 * 依据：文档「NtCreateNamedPipeFile function」（Win32 devnotes）：14 个参数，依次是句柄放在哪、权限、OBJECT_ATTRIBUTES、
 * IO_STATUS_BLOCK、共享、怎么建、选项、管道类型、读的方式、完成的方式、最多几个实例、进来和出去的配额、默认超时；
 * IO_STATUS_BLOCK 的 Information 是 FILE_CREATED、FILE_OPENED 这类。管道名放在 \??\pipe\ 下面（文档「Pipe Names」的 \\.\pipe\）。
 * 程序用 CreatePipe 时，Wine 的 kernelbase 就这么建（权限 GENERIC_READ | FILE_WRITE_ATTRIBUTES | SYNCHRONIZE，共享 FILE_SHARE_WRITE，
 * PIPE_OPENIF，最多 1 个实例），再用 NtOpenFile 打开写的一端（dlls/kernelbase/sync.c，LGPL，只看了调用的参数）。
 * 不问会一直等下去的：读一个空的、还连着的管道会等，这里只在有数据、对面走了、还没人连上的时候读。 */

#define PIPE_UNTOUCHED ((HANDLE)(ULONG_PTR)0xa5a5a5a4)
#define PIPE_SHARE_READ 1
#define PIPE_SHARE_WRITE 2
/* 文档「NtCreateNamedPipeFile function」「NtCreateFile」：怎么建、选项；「File Access Rights Constants」 */
#define PIPE_SUPERSEDE 0
#define PIPE_OPEN 1
#define PIPE_CREATE 2
#define PIPE_OPEN_IF 3
#define PIPE_OVERWRITE_IF 5
#define PIPE_DIR 0x1
#define PIPE_SYNC 0x20
#define PIPE_NON_DIR 0x40
#define PIPE_READ_ATTRIBUTES 0x80
#define PIPE_WRITE_ATTRIBUTES 0x100
#define PIPE_READ_END (GENERIC_READ | PIPE_WRITE_ATTRIBUTES | SYNCHRONIZE)   /* CreatePipe 的读的一端 */
#define PIPE_WRITE_END (GENERIC_WRITE | PIPE_READ_ATTRIBUTES | SYNCHRONIZE)  /* CreatePipe 的写的一端 */

struct pipe_name { struct object_name n; OATTR o; };
static int pipe_serial;

/* \??\pipe\keainie-answers-pipe-<三位序号>；upper 时整个名字换成大写 */
static OATTR *pipe_name(struct pipe_name *p, int serial, int upper)
{
    static const char lower_text[] = "\\??\\pipe\\keainie-answers-pipe-", upper_text[] = "\\??\\PIPE\\KEAINIE-ANSWERS-PIPE-";
    char s[64]; int i;
    for (i = 0; lower_text[i]; i++) s[i] = upper ? upper_text[i] : lower_text[i];
    s[i++] = (char)('0' + serial / 100 % 10); s[i++] = (char)('0' + serial / 10 % 10); s[i++] = (char)('0' + serial % 10); s[i] = 0;
    names_attr(&p->o, NULL, object_name(&p->n, s));
    return &p->o;
}
static OATTR *pipe_fresh(struct pipe_name *p) { return pipe_name(p, ++pipe_serial, 0); }

static void pipe_iosb_fresh(IOSB *io) { io->u.Pointer = (void *)(ULONG_PTR)0x55555555; io->Information = 0x55555555; }
static const char *pipe_iosb(const IOSB *io) { return io->Information == 0x55555555 ? "untouched" : "written"; }

/* 建一个实例：64 位、32 位都一样的参数，只改题里关心的几个 */
static NTS pipe_make(HANDLE *h, ACCESS_MASK access, OATTR *o, IOSB *io, ULONG share, ULONG disposition, ULONG options,
                     ULONG type, ULONG read_mode, ULONG most, LARGE_INTEGER *timeout)
{
    pipe_iosb_fresh(io);
    return pNtCreateNamedPipeFile(h, access, o, io, share, disposition, options, type, read_mode, 0, most, 4096, 4096, timeout);
}

/* 打出建或者开的结果：成功时句柄像不像样、Information；失败时句柄和 IO_STATUS_BLOCK 动没动 */
static void pipe_said(const char *id, NTS s, HANDLE h, const IOSB *io)
{
    if (s < 0) SAY(id, "%08lX handle=%s iosb=%s", CODE(s), h == PIPE_UNTOUCHED ? "untouched" : h ? "other" : "zero", pipe_iosb(io));
    else SAY(id, "%08lX handle_ok=%d info=%llx", CODE(s), h != PIPE_UNTOUCHED && h && !((ULONG_PTR)h & 3), HEX(io->Information));
}

/* 建一个，打出结果；keep 时留着返回，不然关上 */
static HANDLE pipe_ask(const char *id, OATTR *o, ACCESS_MASK access, ULONG share, ULONG disposition, ULONG options,
                       ULONG type, ULONG read_mode, ULONG most, int keep)
{
    HANDLE h = PIPE_UNTOUCHED; IOSB io; LARGE_INTEGER timeout; NTS s;
    timeout.QuadPart = -500000; /* 50 毫秒，CreateNamedPipe 不给时的默认 */
    s = pipe_make(&h, access, o, &io, share, disposition, options, type, read_mode, most, &timeout);
    pipe_said(id, s, h, &io);
    if (s < 0) return NULL;
    if (keep) return h;
    pNtClose(h);
    return NULL;
}
#define PIPE_LIKE_CREATE_PIPE(id, o, keep) pipe_ask(id, o, PIPE_READ_END, PIPE_SHARE_WRITE, PIPE_OPEN_IF, PIPE_SYNC, 0, 0, 1, keep)

/* 打开另一端（NtOpenFile，CreatePipe 打开写的一端那样） */
static HANDLE pipe_open(const char *id, OATTR *o, ACCESS_MASK access)
{
    HANDLE h = PIPE_UNTOUCHED; IOSB io; NTS s;
    pipe_iosb_fresh(&io);
    s = pNtOpenFile(&h, access, o, &io, 0, PIPE_SYNC | PIPE_NON_DIR);
    pipe_said(id, s, h, &io);
    return s < 0 ? NULL : h;
}

/* 读：读到的字节，0 写成点 */
static void pipe_read(const char *id, HANDLE h, ULONG n, LARGE_INTEGER *at, HANDLE event)
{
    char buf[17] = "################"; IOSB io; NTS s; ULONG i;
    pipe_iosb_fresh(&io);
    s = pNtReadFile(h, event, NULL, NULL, &io, buf, n, at, NULL);
    for (i = 0; i < 16; i++) if (!buf[i]) buf[i] = '.';
    if (event) SAY(id, "%08lX iosb=%s info=%llx buf=%.8s set=%d", CODE(s), pipe_iosb(&io), io.Information == 0x55555555 ? 0 : HEX(io.Information), buf, event_is_set(event));
    else SAY(id, "%08lX iosb=%s info=%llx buf=%.8s", CODE(s), pipe_iosb(&io), io.Information == 0x55555555 ? 0 : HEX(io.Information), buf);
}
static void pipe_write(const char *id, HANDLE h, const char *text, ULONG n)
{
    IOSB io; NTS s;
    pipe_iosb_fresh(&io);
    s = pNtWriteFile(h, NULL, NULL, NULL, &io, text, n, NULL, NULL);
    SAY(id, "%08lX iosb=%s info=%llx", CODE(s), pipe_iosb(&io), io.Information == 0x55555555 ? 0 : HEX(io.Information));
}

static void q_pipe(void)
{
    struct pipe_name p, q; HANDLE server, client, other, event; IOSB io; LARGE_INTEGER at, timeout; NTS s; int name;

    /* 建：像 CreatePipe 那样，再在同一个名字上建第二个实例 */
    server = PIPE_LIKE_CREATE_PIPE("NtCreateNamedPipeFile/like_create_pipe", pipe_fresh(&p), 1);
    PIPE_LIKE_CREATE_PIPE("NtCreateNamedPipeFile/second_instance_max_one", &p.o, 0);
    pipe_ask("NtCreateNamedPipeFile/create_existing", &p.o, PIPE_READ_END, PIPE_SHARE_WRITE, PIPE_CREATE, PIPE_SYNC, 0, 0, 1, 0);

    /* 另一端：打开、再打开一个、打开没有的 */
    client = pipe_open("NtCreateNamedPipeFile/open_other_end", &p.o, PIPE_WRITE_END);
    other = pipe_open("NtCreateNamedPipeFile/open_other_end_again", &p.o, PIPE_WRITE_END); if (other) pNtClose(other);
    other = pipe_open("NtCreateNamedPipeFile/open_missing", pipe_fresh(&q), PIPE_WRITE_END); if (other) pNtClose(other);

    /* 读写：写的一端写，读的一端读；读的一端只能读 */
    if (server && client) {
        pipe_write("NtCreateNamedPipeFile/write", client, "hello", 5);
        pipe_read("NtCreateNamedPipeFile/read_part", server, 3, NULL, NULL);
        pipe_read("NtCreateNamedPipeFile/read_rest", server, 10, NULL, NULL);
        pipe_write("NtCreateNamedPipeFile/write_on_read_end", server, "x", 1);
        pipe_read("NtCreateNamedPipeFile/read_on_write_end", client, 1, NULL, NULL);
        pipe_write("NtCreateNamedPipeFile/write_again", client, "abcdef", 6);
        at.QuadPart = 5; pipe_read("NtCreateNamedPipeFile/read_offset", server, 2, &at, NULL);
        at.QuadPart = -5; pipe_read("NtCreateNamedPipeFile/read_negative_offset", server, 2, &at, NULL);
        event = new_handle(); pipe_read("NtCreateNamedPipeFile/read_event", server, 1, NULL, event); pNtClose(event);
        /* 写的一端走了：剩下的还能读完，读完了是管道断了 */
        pNtClose(client); client = NULL;
        pipe_read("NtCreateNamedPipeFile/read_after_writer_left", server, 10, NULL, NULL);
        pipe_read("NtCreateNamedPipeFile/read_broken", server, 10, NULL, NULL);
        other = pipe_open("NtCreateNamedPipeFile/open_after_writer_left", &p.o, PIPE_WRITE_END); if (other) pNtClose(other);
    }
    if (client) pNtClose(client);
    if (server) pNtClose(server);
    other = pipe_open("NtCreateNamedPipeFile/open_after_close", &p.o, PIPE_WRITE_END); if (other) pNtClose(other);

    /* 读的一端走了，写的一端再写 */
    server = PIPE_LIKE_CREATE_PIPE("NtCreateNamedPipeFile/again", pipe_fresh(&p), 1);
    client = pipe_open("NtCreateNamedPipeFile/again_other_end", &p.o, PIPE_WRITE_END);
    if (server) pNtClose(server);
    if (client) { pipe_write("NtCreateNamedPipeFile/write_after_reader_left", client, "x", 1); pNtClose(client); }

    /* 还没人连上：读、写 */
    server = pipe_ask("NtCreateNamedPipeFile/both_ways", pipe_fresh(&p), GENERIC_READ | GENERIC_WRITE | SYNCHRONIZE,
                      PIPE_SHARE_READ | PIPE_SHARE_WRITE, PIPE_OPEN_IF, PIPE_SYNC, 0, 0, 1, 1);
    if (server) {
        pipe_read("NtCreateNamedPipeFile/read_listening", server, 1, NULL, NULL);
        pipe_write("NtCreateNamedPipeFile/write_listening", server, "x", 1);
        /* 两个方向都行的，另一端只要读 */
        other = pipe_open("NtCreateNamedPipeFile/open_both_ways_read_only", &p.o, GENERIC_READ | SYNCHRONIZE);
        if (other) pNtClose(other);
        pNtClose(server);
    }
    /* 只许写进来的管道（CreatePipe 那样），另一端要读；另一端名字换成大写 */
    server = PIPE_LIKE_CREATE_PIPE("NtCreateNamedPipeFile/inbound", pipe_fresh(&p), 1);
    if (server) {
        other = pipe_open("NtCreateNamedPipeFile/open_inbound_for_reading", &p.o, GENERIC_READ | SYNCHRONIZE);
        if (other) pNtClose(other);
        pNtClose(server);
    }
    server = PIPE_LIKE_CREATE_PIPE("NtCreateNamedPipeFile/inbound_again", pipe_fresh(&p), 1);
    if (server) {
        other = pipe_open("NtCreateNamedPipeFile/open_inbound_upper_case", pipe_name(&q, pipe_serial, 1), PIPE_WRITE_END);
        if (other) pNtClose(other);
        pNtClose(server);
    }

    /* 不限实例的：再建一个实例、各种建法 */
    name = pipe_serial + 1;
    server = pipe_ask("NtCreateNamedPipeFile/unlimited", pipe_fresh(&p), PIPE_READ_END, PIPE_SHARE_WRITE, PIPE_OPEN_IF, PIPE_SYNC, 0, 0, 0xffffffff, 1);
    if (server) {
        pipe_ask("NtCreateNamedPipeFile/unlimited_open_if", &p.o, PIPE_READ_END, PIPE_SHARE_WRITE, PIPE_OPEN_IF, PIPE_SYNC, 0, 0, 0xffffffff, 0);
        pipe_ask("NtCreateNamedPipeFile/unlimited_open", &p.o, PIPE_READ_END, PIPE_SHARE_WRITE, PIPE_OPEN, PIPE_SYNC, 0, 0, 0xffffffff, 0);
        pipe_ask("NtCreateNamedPipeFile/unlimited_create", &p.o, PIPE_READ_END, PIPE_SHARE_WRITE, PIPE_CREATE, PIPE_SYNC, 0, 0, 0xffffffff, 0);
        pipe_ask("NtCreateNamedPipeFile/unlimited_upper_case", pipe_name(&q, name, 1), PIPE_READ_END, PIPE_SHARE_WRITE, PIPE_OPEN_IF, PIPE_SYNC, 0, 0, 0xffffffff, 0);
        pipe_ask("NtCreateNamedPipeFile/unlimited_other_most", &p.o, PIPE_READ_END, PIPE_SHARE_WRITE, PIPE_OPEN_IF, PIPE_SYNC, 0, 0, 2, 0);
        pipe_ask("NtCreateNamedPipeFile/unlimited_other_share", &p.o, PIPE_READ_END, PIPE_SHARE_READ, PIPE_OPEN_IF, PIPE_SYNC, 0, 0, 0xffffffff, 0);
        pipe_ask("NtCreateNamedPipeFile/unlimited_other_type", &p.o, PIPE_READ_END, PIPE_SHARE_WRITE, PIPE_OPEN_IF, PIPE_SYNC, 1, 0, 0xffffffff, 0);
        pNtClose(server);
    }

    /* 怎么建：没有这个名字时 */
    pipe_ask("NtCreateNamedPipeFile/open_new", pipe_fresh(&p), PIPE_READ_END, PIPE_SHARE_WRITE, PIPE_OPEN, PIPE_SYNC, 0, 0, 1, 0);
    pipe_ask("NtCreateNamedPipeFile/create_new", pipe_fresh(&p), PIPE_READ_END, PIPE_SHARE_WRITE, PIPE_CREATE, PIPE_SYNC, 0, 0, 1, 0);
    pipe_ask("NtCreateNamedPipeFile/supersede", pipe_fresh(&p), PIPE_READ_END, PIPE_SHARE_WRITE, PIPE_SUPERSEDE, PIPE_SYNC, 0, 0, 1, 0);
    pipe_ask("NtCreateNamedPipeFile/overwrite_if", pipe_fresh(&p), PIPE_READ_END, PIPE_SHARE_WRITE, PIPE_OVERWRITE_IF, PIPE_SYNC, 0, 0, 1, 0);
    pipe_ask("NtCreateNamedPipeFile/bad_disposition", pipe_fresh(&p), PIPE_READ_END, PIPE_SHARE_WRITE, 6, PIPE_SYNC, 0, 0, 1, 0);

    /* 别的参数 */
    pipe_ask("NtCreateNamedPipeFile/most_zero", pipe_fresh(&p), PIPE_READ_END, PIPE_SHARE_WRITE, PIPE_OPEN_IF, PIPE_SYNC, 0, 0, 0, 0);
    pipe_ask("NtCreateNamedPipeFile/share_none", pipe_fresh(&p), PIPE_READ_END, 0, PIPE_OPEN_IF, PIPE_SYNC, 0, 0, 1, 0);
    pipe_ask("NtCreateNamedPipeFile/share_delete", pipe_fresh(&p), PIPE_READ_END, 4, PIPE_OPEN_IF, PIPE_SYNC, 0, 0, 1, 0);
    pipe_ask("NtCreateNamedPipeFile/message_type", pipe_fresh(&p), PIPE_READ_END, PIPE_SHARE_WRITE, PIPE_OPEN_IF, PIPE_SYNC, 1, 1, 1, 0);
    pipe_ask("NtCreateNamedPipeFile/byte_type_message_read", pipe_fresh(&p), PIPE_READ_END, PIPE_SHARE_WRITE, PIPE_OPEN_IF, PIPE_SYNC, 0, 1, 1, 0);
    pipe_ask("NtCreateNamedPipeFile/bad_type", pipe_fresh(&p), PIPE_READ_END, PIPE_SHARE_WRITE, PIPE_OPEN_IF, PIPE_SYNC, 2, 0, 1, 0);
    pipe_ask("NtCreateNamedPipeFile/folder_option", pipe_fresh(&p), PIPE_READ_END, PIPE_SHARE_WRITE, PIPE_OPEN_IF, PIPE_SYNC | PIPE_DIR, 0, 0, 1, 0);
    pipe_ask("NtCreateNamedPipeFile/sync_without_synchronize", pipe_fresh(&p), GENERIC_READ, PIPE_SHARE_WRITE, PIPE_OPEN_IF, PIPE_SYNC, 0, 0, 1, 0);
    pipe_ask("NtCreateNamedPipeFile/not_sync", pipe_fresh(&p), PIPE_READ_END, PIPE_SHARE_WRITE, PIPE_OPEN_IF, 0, 0, 0, 1, 0);
    pipe_ask("NtCreateNamedPipeFile/write_only_server", pipe_fresh(&p), GENERIC_WRITE | SYNCHRONIZE, PIPE_SHARE_READ, PIPE_OPEN_IF, PIPE_SYNC, 0, 0, 1, 0);
    pipe_ask("NtCreateNamedPipeFile/no_access", pipe_fresh(&p), 0, PIPE_SHARE_WRITE, PIPE_OPEN_IF, 0, 0, 0, 1, 0);

    /* 没给超时、地址不对、名字不对 */
    other = PIPE_UNTOUCHED; s = pipe_make(&other, PIPE_READ_END, pipe_fresh(&p), &io, PIPE_SHARE_WRITE, PIPE_OPEN_IF, PIPE_SYNC, 0, 0, 1, NULL);
    pipe_said("NtCreateNamedPipeFile/no_timeout", s, other, &io); if (s >= 0) pNtClose(other);
    st("NtCreateNamedPipeFile/null_handle", pipe_make(NULL, PIPE_READ_END, pipe_fresh(&p), &io, PIPE_SHARE_WRITE, PIPE_OPEN_IF, PIPE_SYNC, 0, 0, 1, NULL));
    other = PIPE_UNTOUCHED; timeout.QuadPart = -500000;
    s = pNtCreateNamedPipeFile(&other, PIPE_READ_END, pipe_fresh(&p), NULL, PIPE_SHARE_WRITE, PIPE_OPEN_IF, PIPE_SYNC, 0, 0, 0, 1, 4096, 4096, &timeout);
    SAY("NtCreateNamedPipeFile/null_iosb", "%08lX handle=%s", CODE(s), other == PIPE_UNTOUCHED ? "untouched" : other ? "other" : "zero");
    if (s >= 0) pNtClose(other);
    names_attr(&p.o, NULL, object_name(&p.n, "\\??\\pipe\\"));
    PIPE_LIKE_CREATE_PIPE("NtCreateNamedPipeFile/pipe_folder_itself", &p.o, 0);
    names_attr(&p.o, NULL, object_name(&p.n, "\\??\\keainie-answers-missing\\pipe"));
    PIPE_LIKE_CREATE_PIPE("NtCreateNamedPipeFile/missing_device", &p.o, 0);
    names_attr(&p.o, NULL, NULL);
    PIPE_LIKE_CREATE_PIPE("NtCreateNamedPipeFile/no_name", &p.o, 0);
}
