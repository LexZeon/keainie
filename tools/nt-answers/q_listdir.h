/* SPDX-License-Identifier: MIT
 * 列文件夹（NtQueryDirectoryFile）、文件的标准信息（NtQueryInformationFile 第 5 类），第四十一批。probe.c 和 single.c 共用。
 * 题照 Codex T-225 的题稿（它建议先收的 11 道），代码自己写；第一轮探路时 Wine 自带的 dir /b、attrib、del、where 走的就是第 63 类，
 * sort a.txt 卡在第 5 类（docs/base-handbook.md「探路记录」）。
 * 要跑它的人给：pNtQueryDirectoryFile、pNtQueryInformationFile、pNtCreateFile、pNtWriteFile、pNtClose；准备动作 set_file、open_file、
 * open_pipe、pipe_reader；名字的拼法借 q_attributes.h 的 attr_path。
 * 依据：文档「NtQueryDirectoryFile function (ntifs.h)」：FileName 只在这个句柄第一次调用时记下，后来给的不算；第一次当作从头开始，
 * 之后才看 RestartScan；ReturnSingleEntry 只给一条；第一条的名字放不下时可能只写固定部分和一部分名字。到头、没有匹配时答什么没写，都问。
 * 布局：「FILE_ID_EXTD_BOTH_DIR_INFORMATION」（第 63 类）：下一条的偏移、索引、4 个时间、文件尾、分配量、属性、名字长度、EaSize、
 * ReparsePointTag、128 位 FileId、短名长度（1 字节）、短名 12 个 WCHAR、名字；照公开的字段和 x64 的对齐排，名字从第 114 字节起。
 * 「FILE_NAMES_INFORMATION」（第 12 类）：下一条的偏移、索引、名字长度、名字（第 12 字节起）。
 * 「FILE_STANDARD_INFORMATION」（第 5 类）：分配量、文件尾、链接数、待删、是不是文件夹，共 24 字节（最后 2 个是补齐的）。
 * 测试文件夹是测试文件的名字后面加 .d，里面 A1.txt（8 字节）、B1.txt（3）、B2.txt（5），名字都是 6 个字（12 字节）；
 * 第 63 类一条正好是 114 + 12 = 126 字节。索引、时间、FileId 每台机器不一样，只问写没写。 */

#define LD_FILL 0xa5
#define LD_SIZE 4096
#define LD_UNTOUCHED ((ULONG_PTR)0x55555555)
#define LD_OPEN 1
#define LD_OPEN_IF 3
#define LD_OVERWRITE_IF 5
#define LD_DIR 0x1
#define LD_SYNC 0x20
#define LD_NON_DIR 0x40
#define LD_DELETE_ON_CLOSE 0x1000
#define LD_NAME63 114
#define LD_NAME12 12

static unsigned char ld_buf[LD_SIZE];
static IOSB ld_io;
struct ld_mask { USTR u; WCHAR text[16]; };

static void ld_fresh(void)
{
    int i;
    for (i = 0; i < LD_SIZE; i++) ld_buf[i] = LD_FILL; /* 不用 memset：单题那份不引任何库 */
    ld_io.u.Pointer = (void *)LD_UNTOUCHED; ld_io.Information = LD_UNTOUCHED;
}
static ULONG ld_u32(ULONG at) { return ld_buf[at] | ld_buf[at + 1] << 8 | ld_buf[at + 2] << 16 | (ULONG)ld_buf[at + 3] << 24; }
static unsigned long long ld_u64(ULONG at) { return ld_u32(at) | (unsigned long long)ld_u32(at + 4) << 32; }
/* 写到了第几个字节（最后一个不是填充的，+1） */
static ULONG ld_touched(void) { ULONG i = LD_SIZE; while (i && ld_buf[i - 1] == LD_FILL) i--; return i; }
/* 补齐的两个字节：没动、写成 0、别的（别的可能是没初始化的内容，每次不一样，所以不报具体值） */
static const char *ld_tail(ULONG at)
{
    if (ld_buf[at] == LD_FILL && ld_buf[at + 1] == LD_FILL) return "untouched";
    return !ld_buf[at] && !ld_buf[at + 1] ? "zero" : "other";
}
static unsigned long long ld_info(void) { return ld_io.Information == LD_UNTOUCHED ? 0x55555555 : HEX(ld_io.Information); }
/* 名字（UTF-16，只认 ASCII），只读写到了的那部分：截短的题要的是实际写了的前缀 */
static const char *ld_name(char *out, ULONG at, ULONG bytes, ULONG limit)
{
    ULONG i = 0;
    for (; i < bytes / 2 && i < 31 && at + 2 * i + 1 < limit; i++) {
        WCHAR c = (WCHAR)(ld_buf[at + 2 * i] | ld_buf[at + 2 * i + 1] << 8);
        out[i] = c > 32 && c < 127 ? (char)c : '?';
    }
    if (!i) out[i++] = '-';
    out[i] = 0;
    return out;
}

static USTR *ld_mask(struct ld_mask *m, const char *text)
{
    int i = 0;
    if (!text) return NULL;
    for (; text[i]; i++) m->text[i] = (unsigned char)text[i];
    m->text[i] = 0; m->u.Buffer = m->text; m->u.Length = (USHORT)(i * 2); m->u.MaximumLength = m->u.Length + 2;
    return &m->u;
}
static NTS ld_query(HANDLE h, ULONG length, ULONG class, BOOLEAN single, const char *mask, BOOLEAN restart)
{
    struct ld_mask m;
    ld_fresh();
    return pNtQueryDirectoryFile(h, NULL, NULL, NULL, &ld_io, ld_buf, length, class, single, ld_mask(&m, mask), restart);
}

/* 不算题：建、打开、删测试文件夹 */
static NTS ld_create(const char *leaf, ACCESS_MASK access, ULONG disposition, ULONG options, HANDLE *h)
{
    struct attr_name n; IOSB io;
    *h = NULL;
    return pNtCreateFile(h, access | SYNCHRONIZE, attr_path(&n, 1, leaf, OBJ_CASE_INSENSITIVE), &io, NULL, 0, 7, disposition,
                         options | LD_SYNC, NULL, 0);
}
static const char *const ld_files[3][2] = { { ".d\\A1.txt", "abcdefgh" }, { ".d\\B1.txt", "abc" }, { ".d\\B2.txt", "abcde" } };
static void ld_make(void)
{
    HANDLE h; IOSB io; int i, n;
    if (!ld_create(".d", GENERIC_READ, LD_OPEN_IF, LD_DIR, &h)) pNtClose(h);
    for (i = 0; i < 3; i++) {
        if (ld_create(ld_files[i][0], GENERIC_WRITE, LD_OVERWRITE_IF, LD_NON_DIR, &h)) continue;
        for (n = 0; ld_files[i][1][n]; n++) {}
        pNtWriteFile(h, NULL, NULL, NULL, &io, (void *)ld_files[i][1], (ULONG)n, NULL, NULL);
        pNtClose(h);
    }
}
static void ld_remove(void)
{
    HANDLE h; int i;
    for (i = 0; i < 3; i++)
        if (!ld_create(ld_files[i][0], DELETE, LD_OPEN, LD_NON_DIR | LD_DELETE_ON_CLOSE, &h)) pNtClose(h);
    if (!ld_create(".d", DELETE, LD_OPEN, LD_DIR | LD_DELETE_ON_CLOSE, &h)) pNtClose(h);
}
static HANDLE ld_folder(void)
{
    HANDLE h;
    ld_create(".d", FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES, LD_OPEN, LD_DIR, &h);
    return h;
}

/* 第 63 类第一次只要 A1.txt、只要一条，缓冲区给 length；再用同一个句柄、不给名字、给够地方接着要一条（截短了算不算往前走） */
static void ld_c63_first(const char *id, ULONG length)
{
    HANDLE h = ld_folder(); NTS s, again; ULONG k, idset = 0; unsigned long long touched, len, times = 0, next, index, ea, tag, attr, shortlen;
    unsigned long long info, eof; char name[32], after[32];
    s = ld_query(h, length, 63, TRUE, "A1.txt", FALSE);
    touched = ld_touched(); info = ld_info(); len = ld_u32(60); next = ld_u32(0); index = ld_u32(4); eof = ld_u64(40);
    attr = ld_u32(56); ea = ld_u32(64); tag = ld_u32(68); shortlen = ld_buf[88];
    for (k = 0; k < 4; k++) times += ld_u64(8 + 8 * k) != 0;
    for (k = 72; k < 88; k++) idset |= ld_buf[k];
    ld_name(name, LD_NAME63, len, touched);
    again = ld_query(h, LD_SIZE, 63, TRUE, NULL, FALSE);
    if (again) { after[0] = '-'; after[1] = 0; } else ld_name(after, LD_NAME63, ld_u32(60), ld_touched());
    SAY(id, "%08lX info=%llx touched=%llx next=%llx index=%llx times=%llu eof=%llx attr=%llx len=%llx ea=%llx tag=%llx id=%s short=%llx name=%s "
        "then=%08lX %s", CODE(s), info, touched, next, index, times, eof, attr, len, ea, tag, idset ? "set" : "0", shortlen, name,
        CODE(again), after);
    pNtClose(h);
}

/* 第 5 类的一次查询，记下要报的格子 */
struct ld_std { NTS s; unsigned long long info, alloc, eof, links; int del, dir; const char *tail; };
static void ld_standard(HANDLE h, struct ld_std *r)
{
    ld_fresh(); r->s = pNtQueryInformationFile(h, &ld_io, ld_buf, 24, 5);
    r->info = ld_info(); r->alloc = ld_u64(0); r->eof = ld_u64(8); r->links = ld_u32(16);
    r->del = ld_buf[20]; r->dir = ld_buf[21]; r->tail = ld_tail(22);
}
#define LD_STD "%08lX/%llx/%llx/%llx/%llx/%x/%x/%s"
#define LD_STD_OF(r) CODE((r).s), (r).info, (r).alloc, (r).eof, (r).links, (r).del, (r).dir, (r).tail

/* 管道两头的配额不一样时，第 5 类两头各答什么（第四十二批，Codex T-228 的题稿，代码自己写）。
 * 照 q_pipe.h 的单向字节管道建读的一端（文档「NtCreateNamedPipeFile function」第 11、12 个参数是进来、出去的配额），
 * 打开写的一端；两头各查一次，写的一端写 ab 不读，两头再各查一次。每次报 状态/Information/分配量/文件尾/链接数/待删/文件夹/补齐。
 * 准备不成的只报到哪一步。 */
static void ld_quota(const char *id, ULONG inbound, ULONG outbound)
{
    struct pipe_name p; HANDLE r = PIPE_UNTOUCHED, w = PIPE_UNTOUCHED; IOSB io; LARGE_INTEGER timeout; NTS s;
    struct ld_std r1, w1, r2, w2;
    timeout.QuadPart = -500000;
    pipe_iosb_fresh(&io);
    s = pNtCreateNamedPipeFile(&r, PIPE_READ_END, pipe_fresh(&p), &io, PIPE_SHARE_WRITE, PIPE_OPEN_IF, PIPE_SYNC, 0, 0, 0, 1,
                               inbound, outbound, &timeout);
    if (s < 0) { SAY(id, "make=%08lX", CODE(s)); return; }
    pipe_iosb_fresh(&io);
    s = pNtOpenFile(&w, PIPE_WRITE_END, &p.o, &io, 0, PIPE_SYNC | PIPE_NON_DIR);
    if (s < 0) { SAY(id, "open=%08lX", CODE(s)); pNtClose(r); return; }
    ld_standard(r, &r1); ld_standard(w, &w1);
    pipe_iosb_fresh(&io);
    s = pNtWriteFile(w, NULL, NULL, NULL, &io, "ab", 2, NULL, NULL);
    ld_standard(r, &r2); ld_standard(w, &w2);
    SAY(id, "write=%08lX r=" LD_STD " w=" LD_STD " r_ab=" LD_STD " w_ab=" LD_STD, CODE(s),
        LD_STD_OF(r1), LD_STD_OF(w1), LD_STD_OF(r2), LD_STD_OF(w2));
    pNtClose(w); pNtClose(r);
}

static void q_listdir(void)
{
    HANDLE h; NTS s, s2, s3; unsigned long long at, count, last, info; char one[32], two[32], three[32];

    ld_make();
    ld_c63_first("NtQueryDirectoryFile/c63_wide", LD_SIZE);
    ld_c63_first("NtQueryDirectoryFile/c63_one_short", LD_NAME63 + 10);
    ld_c63_first("NtQueryDirectoryFile/c63_exact", LD_NAME63 + 12);

    /* 一次要多条：B*，两条各自的名字、第一条的 next、最后一条的末尾（和 Information 比） */
    h = ld_folder();
    s = ld_query(h, LD_SIZE, 63, FALSE, "B*", FALSE);
    one[0] = two[0] = '-'; one[1] = two[1] = 0; count = 0; at = last = 0;
    if (!s)
        for (;;) {
            if (count < 2) ld_name(count ? two : one, at + LD_NAME63, ld_u32(at + 60), LD_SIZE);
            count++; last = at;
            if (!ld_u32(at) || count == 8) break;
            at += ld_u32(at);
        }
    SAY("NtQueryDirectoryFile/c63_chain", "%08lX info=%llx n=%llu first=%s second=%s step=%llx end=%llx", CODE(s), ld_info(), count, one, two,
        s ? 0ULL : (unsigned long long)ld_u32(0), s ? 0ULL : last + LD_NAME63 + ld_u32((ULONG)last + 60));
    pNtClose(h);

    /* 先要一条，接着要的时候差一个字放不下，再给够 */
    h = ld_folder();
    s = ld_query(h, LD_SIZE, 63, TRUE, "B*", FALSE);
    ld_name(one, LD_NAME63, ld_u32(60), ld_touched());
    s2 = ld_query(h, LD_NAME63 + 10, 63, TRUE, NULL, FALSE);
    at = ld_touched(); info = ld_info();
    s3 = ld_query(h, LD_SIZE, 63, TRUE, NULL, FALSE);
    if (s3) { two[0] = '-'; two[1] = 0; } else ld_name(two, LD_NAME63, ld_u32(60), ld_touched());
    SAY("NtQueryDirectoryFile/c63_next_short", "%08lX first=%s short=%08lX info=%llx touched=%llx again=%08lX name=%s", CODE(s), one, CODE(s2),
        info, at, CODE(s3), two);
    pNtClose(h);

    /* 第 12 类：第一次给的名字记下以后，重来时换一个名字算不算 */
    h = ld_folder();
    s = ld_query(h, LD_SIZE, 12, TRUE, "B*", FALSE);
    ld_name(one, LD_NAME12, ld_u32(8), ld_touched());
    s2 = ld_query(h, LD_SIZE, 12, FALSE, "A*", TRUE);
    two[0] = three[0] = '-'; two[1] = three[1] = 0; count = 0;
    if (!s2) {
        ld_name(two, LD_NAME12, ld_u32(8), LD_SIZE); count = 1;
        if (ld_u32(0)) { at = ld_u32(0); ld_name(three, at + LD_NAME12, ld_u32(at + 8), LD_SIZE); count = 2; if (ld_u32(at)) count = 3; }
    }
    SAY("NtQueryDirectoryFile/replace_restart", "%08lX first=%s restart=%08lX n=%llu names=%s,%s", CODE(s), one, CODE(s2), count, two, three);
    pNtClose(h);

    /* 一个都没有：第一次、接着要、重来各答什么 */
    h = ld_folder();
    s = ld_query(h, LD_SIZE, 12, FALSE, "Z*", FALSE);
    s2 = ld_query(h, LD_SIZE, 12, FALSE, NULL, FALSE);
    s3 = ld_query(h, LD_SIZE, 12, FALSE, NULL, TRUE);
    SAY("NtQueryDirectoryFile/miss", "%08lX then=%08lX restart=%08lX info=%llx", CODE(s), CODE(s2), CODE(s3), ld_info());
    pNtClose(h);

    /* 只有一个：第一次拿到，后面两次到头 */
    h = ld_folder();
    s = ld_query(h, LD_SIZE, 12, FALSE, "A1.txt", FALSE);
    ld_name(one, LD_NAME12, ld_u32(8), ld_touched());
    s2 = ld_query(h, LD_SIZE, 12, FALSE, NULL, FALSE);
    s3 = ld_query(h, LD_SIZE, 12, FALSE, NULL, FALSE);
    SAY("NtQueryDirectoryFile/end", "%08lX name=%s then=%08lX again=%08lX info=%llx", CODE(s), one, CODE(s2), CODE(s3), ld_info());
    pNtClose(h);

    /* 第 5 类：文件、文件夹、管道 */
#define STANDARD(id, file) do { \
        ld_fresh(); s = pNtQueryInformationFile(file, &ld_io, ld_buf, 24, 5); \
        SAY(id, "%08lX info=%llx touched=%llx alloc=%llx eof=%llx links=%llx delete=%x dir=%x tail=%s", CODE(s), ld_info(), \
            (unsigned long long)ld_touched(), ld_u64(0), ld_u64(8), (unsigned long long)ld_u32(16), ld_buf[20], ld_buf[21], ld_tail(22)); \
    } while (0)
    set_file("abcdefgh");
    h = open_file(GENERIC_READ, 1);
    STANDARD("NtQueryInformationFile/standard_file", h);
    pNtClose(h);
    h = ld_folder();
    STANDARD("NtQueryInformationFile/standard_dir", h);
    pNtClose(h);
    h = open_pipe();
    pNtWriteFile(h, NULL, NULL, NULL, &ld_io, "ab", 2, NULL, NULL);
    STANDARD("NtQueryInformationFile/standard_pipe", h);
    pNtClose(h); pNtClose(pipe_reader());
#undef STANDARD

    /* 第五十四批（M5，Notepad++ 要第 6 版公共控件，Wine 的 ntdll 找 winsxs 用第 3 类）：文档里另外几类一条怎么排。
     * 「FILE_DIRECTORY_INFORMATION」（1）名字从 64 起，「FILE_FULL_DIR_INFORMATION」（2）68，「FILE_BOTH_DIR_INFORMATION」（3）94，
     * 「FILE_ID_BOTH_DIR_INFORMATION」（37）104，「FILE_ID_FULL_DIR_INFORMATION」（38）80，「FILE_ID_EXTD_DIR_INFORMATION」（60）88；
     * 名字长度都在 60、文件尾在 40、属性在 56。A1.txt 本来就是 8.3 的名字，问短名长度（第 3、37 类在 68）是不是 0；
     * 编号只问写没写（第 37 类在 96、第 38 类在 72，8 字节）。 */
    {
        static const ULONG classes[6][3] = { { 1, 64, 0 }, { 2, 68, 0 }, { 3, 94, 0 }, { 37, 104, 96 }, { 38, 80, 72 }, { 60, 88, 72 } };
        static const char *const ids[6] = { "NtQueryDirectoryFile/class_1", "NtQueryDirectoryFile/class_2", "NtQueryDirectoryFile/class_3",
                                            "NtQueryDirectoryFile/class_37", "NtQueryDirectoryFile/class_38", "NtQueryDirectoryFile/class_60" };
        int i;
        for (i = 0; i < 6; i++) {
            ULONG fixed = classes[i][1], idat = classes[i][2];
            h = ld_folder();
            s = ld_query(h, LD_SIZE, classes[i][0], TRUE, "A1.txt", FALSE);
            ld_name(one, fixed, ld_u32(60), ld_touched());
            SAY(ids[i], "%08lX info=%llx touched=%llx name=%s len=%llx eof=%llx attr=%llx next=%llx short=%x id=%s", CODE(s), ld_info(),
                (unsigned long long)ld_touched(), one, (unsigned long long)ld_u32(60), ld_u64(40),
                (unsigned long long)ld_u32(56), (unsigned long long)ld_u32(0),
                classes[i][0] == 3 || classes[i][0] == 37 ? ld_buf[68] : 0xee,
                !idat ? "-" : ld_u64(idat) ? "set" : "zero");
            pNtClose(h);
        }
        /* 不是列文件夹的类：第 4 类（文件的基本信息）、第 20 类（文件尾） */
        h = ld_folder();
        s = ld_query(h, LD_SIZE, 4, TRUE, NULL, FALSE);
        s2 = ld_query(h, LD_SIZE, 20, TRUE, NULL, FALSE);
        s3 = ld_query(h, LD_SIZE, 29, TRUE, NULL, FALSE);
        SAY("NtQueryDirectoryFile/not_listing", "c4=%08lX c20=%08lX c29=%08lX info=%llx", CODE(s), CODE(s2), CODE(s3), ld_info());
        pNtClose(h);
        /* 查文件的第 20 类（文件尾）：文档「FILE_END_OF_FILE_INFORMATION」只说设，Wine 的 ntdll 读清单时拿它查大小 */
        set_file("abcdefgh");
        h = open_file(GENERIC_READ, 1);
        ld_fresh();
        s = pNtQueryInformationFile(h, &ld_io, ld_buf, 8, 20);
        SAY("NtQueryInformationFile/end_of_file", "%08lX info=%llx touched=%llx eof=%llx", CODE(s), ld_info(), (unsigned long long)ld_touched(), ld_u64(0));
        pNtClose(h);
    }
    ld_remove();

    /* 第四十二批：管道两头配额不一样（交换、改总量），分配量跟着谁变 */
    ld_quota("NtQueryInformationFile/standard_quota_13", 0x1000, 0x3000);
    ld_quota("NtQueryInformationFile/standard_quota_31", 0x3000, 0x1000);
    ld_quota("NtQueryInformationFile/standard_quota_12", 0x1000, 0x2000);
}
