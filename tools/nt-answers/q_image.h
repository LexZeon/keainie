/* SPDX-License-Identifier: MIT
 * 映射 exe、dll（SEC_IMAGE）的题。两边共用这一份：probe.c（整卷）和 single.c（单题，见 ADR 0130）。
 * 样本不是编出来的，是这里照文档「PE Format」一个字节一个字节拼的小 dll：想改哪里就改哪里，也不看编译器的脸色。
 * 同一个文件的映像，系统会记住上次挑的地址，所以每次都换一个新文件（host.h 的 new_image）。 */
#define SEC_IMAGE_NO_EXEC 0x11000000u
#define SCN_SHARED 0x10000000u
#define SCN_X 0x20000000u
#define SCN_R 0x40000000u
#define SCN_W 0x80000000u
#define WIDE (sizeof(void *) == 8)

/* 拼文件 */
static BYTE pe[0x8000];
static ULONG pe_size;
struct piece { ULONG flags, virtual_size, raw_size; char fill; };
static void put2(ULONG at, ULONG v) { pe[at] = (BYTE)v; pe[at + 1] = (BYTE)(v >> 8); }
static void put4(ULONG at, ULONG v) { put2(at, v); put2(at + 2, v >> 16); }
static ULONG get4(ULONG at) { return pe[at] | (ULONG)pe[at + 1] << 8 | (ULONG)pe[at + 2] << 16 | (ULONG)pe[at + 3] << 24; }
static ULONG page_up(ULONG n) { return (n + 0xfff) & ~0xfffu; }

#define PE 0x80u                /* PE 签名在哪 */
#define OPT (PE + 24)           /* 可选头 */
#define HEADERS 0x600u          /* SizeOfHeaders */
static int wide;                /* 拼 64 位的还是 32 位的 */
static ULONG dirs(void) { return OPT + (wide ? 112 : 96); }
static ULONG table(unsigned i) { return dirs() + 16 * 8 + i * 40; }
static void put_base(ULONG_PTR base) { if (wide) { put4(OPT + 24, (ULONG)base); put4(OPT + 28, (ULONG)((unsigned long long)base >> 32)); } else put4(OPT + 28, (ULONG)base); }
static void flag(ULONG on, ULONG off) { put2(OPT + 70, ((get4(OPT + 70) & 0xffff) | on) & ~off); } /* DllCharacteristics */
#define DYNAMIC_BASE 0x40u

static void build(const struct piece *pieces, unsigned count, ULONG_PTR base)
{
    ULONG at = 0x1000, raw = HEADERS, i, j;
    for (i = 0; i < sizeof(pe); i++) pe[i] = 0;
    pe[0] = 'M'; pe[1] = 'Z'; put4(0x3c, PE);
    pe[PE] = 'P'; pe[PE + 1] = 'E';
    put2(PE + 4, wide ? 0x8664 : 0x14c); put2(PE + 6, count); put2(PE + 20, dirs() + 16 * 8 - OPT);
    put2(PE + 22, 0x2022 | (wide ? 0 : 0x100)); /* EXECUTABLE_IMAGE、LARGE_ADDRESS_AWARE、DLL、32BIT_MACHINE */
    put2(OPT, wide ? 0x20b : 0x10b);
    put_base(base);
    put4(OPT + 32, 0x1000); put4(OPT + 36, 0x200);   /* 对齐 */
    put2(OPT + 40, 6); put2(OPT + 48, 6);            /* 系统版本、子系统版本 */
    put4(OPT + 60, HEADERS);
    put2(OPT + 68, 3);                               /* 控制台 */
    put2(OPT + 70, DYNAMIC_BASE | 0x100);            /* 还有 NX_COMPAT */
    put4(dirs() - 4, 16);
    for (i = 0; i < count; i++) {
        ULONG h = table(i);
        pe[h] = '.'; pe[h + 1] = (BYTE)('a' + i);
        put4(h + 8, pieces[i].virtual_size); put4(h + 12, at); put4(h + 16, pieces[i].raw_size);
        put4(h + 20, pieces[i].raw_size ? raw : 0); put4(h + 36, pieces[i].flags);
        for (j = 0; j < pieces[i].raw_size; j++) pe[raw + j] = (BYTE)pieces[i].fill;
        raw += pieces[i].raw_size; at += page_up(pieces[i].virtual_size);
    }
    for (i = table(count); i < HEADERS; i++) pe[i] = 'H'; /* 节表后面、SizeOfHeaders 以内 */
    put4(OPT + 56, at); pe_size = raw;
}

/* 平常的样子：代码两页、只读一页、数据三页（文件里只有 0x200 字节）、重定位一页。数据的开头有一个指向自己的指针 */
enum { CODE_, RDATA, DATA, RELOC };
#define PAGES_AT(i) ((i) == CODE_ ? 0x1000u : (i) == RDATA ? 0x3000u : (i) == DATA ? 0x4000u : 0x7000u)
static void sample(ULONG_PTR base)
{
    static const struct piece pieces[] = { { SCN_R | SCN_X | 0x20, 0x1234, 0x1400, 'C' }, { SCN_R | 0x40, 0x10, 0x200, 'R' },
                                           { SCN_R | SCN_W | 0x40, 0x3000, 0x200, 'D' }, { SCN_R | 0x02000040, 0x100, 0x200, 0 } };
    ULONG raw; ULONG_PTR pointer = base + PAGES_AT(DATA); unsigned i;
    build(pieces, 4, base);
    raw = get4(table(DATA) + 20);
    for (i = 0; i < (wide ? 8u : 4u); i++) pe[raw + i] = (BYTE)((unsigned long long)pointer >> (8 * i));
    raw = get4(table(RELOC) + 20);
    put4(raw, PAGES_AT(DATA)); put4(raw + 4, 12); put2(raw + 8, wide ? 0xa000 : 0x3000); /* DIR64、HIGHLOW；后面一项是 0，凑对齐 */
    put4(dirs() + 5 * 8, PAGES_AT(RELOC)); put4(dirs() + 5 * 8 + 4, 12);
}
static int still_wide(void) { wide = WIDE; return wide; }

/* 现在空着的一个地方 */
static ULONG_PTR free_place(SIZE_T n)
{
    void *p = NULL; SIZE_T none = 0;
    if (pNtAllocateVirtualMemory(CUR, &p, 0, &n, MEM_RESERVE, PAGE_NOACCESS)) return 0;
    pNtFreeVirtualMemory(CUR, &p, &none, MEM_RELEASE);
    return (ULONG_PTR)p;
}
static void *hold(ULONG_PTR at)
{
    void *p = (void *)at; SIZE_T n = 0x10000;
    return pNtAllocateVirtualMemory(CUR, &p, 0, &n, MEM_RESERVE, PAGE_NOACCESS) ? NULL : p;
}
static void release(void *p) { SIZE_T n = 0; if (p) pNtFreeVirtualMemory(CUR, &p, &n, MEM_RELEASE); }

static NTS image_section(HANDLE *h, ULONG access, ULONG protect)
{
    HANDLE f = new_image(pe, pe_size, GENERIC_READ | GENERIC_EXECUTE); NTS s;
    s = make_section(h, access, 0, protect, SEC_IMAGE, f); pNtClose(f);
    return s;
}
static ULONG_PTR word(const char *p) { return *(const ULONG_PTR *)p; }
static ULONG_PTR header_base(const char *p)
{
    return wide ? (ULONG_PTR)*(const unsigned long long *)(p + OPT + 24) : (ULONG_PTR)*(const ULONG *)(p + OPT + 28);
}
static NTS image_map(HANDLE h, char **p) { void *at = NULL; SIZE_T n = 0; NTS s = map(h, &at, &n, PAGE_READONLY); *p = (char *)at; return s; }
/* 建一个 section、映射好。32 位时系统挑的新地址偶尔已经有东西，会放到别处：换个新文件重来（见 probe.c 的 q_image_kind） */
static char *image_view(HANDLE *h)
{
    char *p = NULL; int turn;
    for (turn = 0; turn < 20; turn++) {
        if (image_section(h, SECTION_ALL_ACCESS, PAGE_EXECUTE_READ)) return NULL;
        if (!image_map(*h, &p) || !p) return p;
        pNtUnmapViewOfSection(CUR, p); pNtClose(*h);
    }
    return NULL;
}
static void done(HANDLE h, char *p) { if (p) pNtUnmapViewOfSection(CUR, p); pNtClose(h); }

/* 整个视图一段一段是什么保护：第几页:保护。r 是预留着没提交 */
static void layout(const char *id, char *p)
{
    char text[200]; unsigned n = 0, k; char *at = p; MEMORY_BASIC_INFORMATION m;
    while (n < sizeof(text) - 24 && !pNtQueryVirtualMemory(CUR, at, 0, &m, sizeof(m), NULL) && m.AllocationBase == p) {
        unsigned long long numbers[2]; unsigned i, d;
        numbers[0] = (unsigned long long)(at - p) >> 12; numbers[1] = m.State == MEM_COMMIT ? m.Protect : 0;
        if (n) text[n++] = ' ';
        for (i = 0; i < 2; i++) {
            char hex[17]; d = 0;
            do { hex[d++] = "0123456789abcdef"[numbers[i] & 15]; numbers[i] >>= 4; } while (numbers[i]);
            if (i && m.State != MEM_COMMIT) text[n++] = 'r'; else while (d) text[n++] = hex[--d];
            if (!i) text[n++] = ':';
        }
        at += m.RegionSize;
    }
    text[n] = 0; k = (unsigned)((ULONG_PTR)(at - p) >> 12);
    SAY(id, "%s pages=%x", text, k);
}
/* 映射时的参数写八种保护。成了就写「成了」：第几次映射、在不在原来的地方，状态码不一样，另外问 */
static void every_image_view(const char *id, HANDLE h)
{
    char text[120]; unsigned i, n = 0, d; void *p; SIZE_T size; ULONG s;
    for (i = 0; i < 8; i++) {
        p = NULL; size = 0; s = (ULONG)map(h, &p, &size, view_kinds[i]);
        if (i) text[n++] = ' ';
        if (s >> 31) { for (d = 8; d; d--) text[n++] = "0123456789ABCDEF"[s >> (d * 4 - 4) & 15]; continue; }
        text[n++] = 'o'; text[n++] = 'k'; pNtUnmapViewOfSection(CUR, p);
    }
    text[n] = 0; SAY(id, "%s", text);
}
static ULONG protect_now(char *p) { MEMORY_BASIC_INFORMATION m; return pNtQueryVirtualMemory(CUR, p, 0, &m, sizeof(m), NULL) ? 0 : m.Protect; }

static void q_image_create(void)
{
    static const ULONG file_access[] = { GENERIC_READ, GENERIC_WRITE, GENERIC_EXECUTE, GENERIC_READ | GENERIC_WRITE, GENERIC_READ | GENERIC_EXECUTE };
    static const char *const file_names[] = { "read", "write", "execute", "read_write", "read_execute" };
    HANDLE f, h; NTS s[8]; unsigned i, k; char *p; SIZE_T need; SECTION_BASIC b; void *at; SIZE_T n;

    sample(0x10000000);
    for (i = 0; i < 5; i++) {
        f = new_image(pe, pe_size, file_access[i]);
        for (k = 0; k < 8; k++) { s[k] = make_section(&h, SECTION_ALL_ACCESS, 0, view_kinds[k], SEC_IMAGE, f); if (!s[k]) pNtClose(h); }
        SAY(name("NtCreateSection/image_file_", file_names[i]), "%08lX %08lX %08lX %08lX %08lX %08lX %08lX %08lX", CODE(s[0]), CODE(s[1]), CODE(s[2]), CODE(s[3]), CODE(s[4]), CODE(s[5]), CODE(s[6]), CODE(s[7]));
        pNtClose(f);
    }
    f = new_image(pe, pe_size, GENERIC_READ | GENERIC_EXECUTE);
    for (k = 0; k < 8; k++) { s[k] = make_section(&h, SECTION_ALL_ACCESS, 0, view_kinds[k], SEC_IMAGE_NO_EXEC, f); if (!s[k]) pNtClose(h); }
    SAY("NtCreateSection/image_no_execute", "%08lX %08lX %08lX %08lX %08lX %08lX %08lX %08lX", CODE(s[0]), CODE(s[1]), CODE(s[2]), CODE(s[3]), CODE(s[4]), CODE(s[5]), CODE(s[6]), CODE(s[7]));
    for (k = 0; k < 3; k++) { s[k] = make_section(&h, SECTION_ALL_ACCESS, 0, PAGE_READONLY, SEC_IMAGE | (k == 0 ? SEC_COMMIT : k == 1 ? SEC_RESERVE : 0x10000000u | SEC_COMMIT), f); if (!s[k]) pNtClose(h); }
    SAY("NtCreateSection/image_and_commit_reserve_no_execute", "%08lX %08lX %08lX", CODE(s[0]), CODE(s[1]), CODE(s[2]));
    for (k = 0; k < 3; k++) { s[k] = make_section(&h, SECTION_ALL_ACCESS, 0, PAGE_READONLY, k == 0 ? SEC_IMAGE | 0x40000000u : k == 1 ? SEC_IMAGE | 0x80000000u : SEC_IMAGE_NO_EXEC | 0x40000000u, f); if (!s[k]) pNtClose(h); }
    SAY("NtCreateSection/image_and_writecombine_large_pages", "%08lX %08lX %08lX", CODE(s[0]), CODE(s[1]), CODE(s[2]));
    for (k = 0; k < 2; k++) {
        s[0] = make_section(&h, SECTION_ALL_ACCESS, k ? 0x100000 : 0x1800, PAGE_EXECUTE_READ, SEC_IMAGE, f);
        st(k ? "NtCreateSection/image_bigger" : "NtCreateSection/image_smaller", s[0]);
        if (!s[0]) {
            section_basic(k ? "NtQuerySection/image_bigger" : "NtQuerySection/image_smaller", h);
            at = NULL; n = 0; s[1] = map(h, &at, &n, PAGE_READONLY);
            SAY(k ? "NtMapViewOfSection/image_bigger" : "NtMapViewOfSection/image_smaller", "%08lX size=%llx", CODE(s[1]), HEX(n));
            if (s[1] >= 0) pNtUnmapViewOfSection(CUR, at);
            pNtClose(h);
        }
    }
    if (!make_section(&h, SECTION_ALL_ACCESS, 0, PAGE_EXECUTE_READ, SEC_IMAGE, f)) {
        section_basic("NtQuerySection/image", h);
        need = 0; st("NtQuerySection/image_basic_short", pNtQuerySection(h, 0, &b, sizeof(b) - 1, &need)); pNtClose(h);
    }
    pNtClose(f);
    p = image_view(&h); layout("NtQueryVirtualMemory/image_layout", p); done(h, p);
}

/* 改坏一处，看建不建得成、映射成什么样。again：映射答 40000003（系统挑的地方这个进程里已经有东西）就换个新文件重来，最多 20 次 */
static void odd_again(const char *what, int again)
{
    static char both[80]; HANDLE h; char *p = NULL; NTS s, m = 0; unsigned i, k = 0; int turn;
    const char *first = "NtCreateSection/image_";
    while (*first) both[k++] = *first++;
    for (i = 0; what[i]; i++) both[k++] = what[i];
    both[k] = 0;
    for (turn = 0; ; turn++) {
        s = image_section(&h, SECTION_ALL_ACCESS, PAGE_EXECUTE_READ);
        if (s) break;
        m = image_map(h, &p);
        if (!again || m != 0x40000003 || turn == 19) break;
        pNtUnmapViewOfSection(CUR, p); pNtClose(h); p = NULL;
    }
    st(both, s);
    if (s) return;
    if (m < 0) { st(name("NtMapViewOfSection/image_", what), m); pNtClose(h); return; }
    st(name("NtMapViewOfSection/image_", what), m);
    layout(name("NtQueryVirtualMemory/image_", what), p);
    done(h, p);
}
static void odd(const char *what) { odd_again(what, 0); }
static void shift(unsigned from, long by) { unsigned i; for (i = from; i < 4; i++) put4(table(i) + 12, get4(table(i) + 12) + (ULONG)by); put4(OPT + 56, get4(OPT + 56) + (ULONG)by); }
static void q_image_odd(void)
{
    unsigned i;
    still_wide();
#define ODD(what, change) do { sample(0x10000000); change; odd(what); } while (0)
    sample(0x10000000); pe_size = 0; odd("empty_file");
    ODD("one_byte", pe_size = 1);
    ODD("not_mz", pe[0] = 'h');
    ODD("only_dos_header", pe_size = 0x40);
    ODD("pe_offset_past_the_file", put4(0x3c, 0x7ff0));
    ODD("pe_offset_not_aligned", put4(0x3c, PE + 1));
    ODD("bad_signature", pe[PE] = 'Q');
    ODD("bad_magic", put2(OPT, 0x999));
    ODD("unknown_machine", put2(PE + 4, 0x1234));
    ODD("arm64_machine", put2(PE + 4, 0xaa64));
    ODD("not_marked_executable", put2(PE + 22, 0x2020));
    ODD("cut_in_headers", pe_size = OPT + 20);
    ODD("cut_after_headers", pe_size = HEADERS);
    ODD("cut_in_section", pe_size = get4(table(CODE_) + 20) + 0x100);
    ODD("cut_last_byte", pe_size--);
    ODD("no_sections", put2(PE + 6, 0));
    ODD("small_optional_header", put2(PE + 20, 64));
    ODD("fewer_directories", put4(dirs() - 4, 6));
    ODD("more_directories", put4(dirs() - 4, 17));
    ODD("headers_size_zero", put4(OPT + 60, 0));
    ODD("headers_size_small", put4(OPT + 60, 0x100));
    ODD("headers_size_not_aligned", put4(OPT + 60, 0x555));
    ODD("headers_size_past_first_section", put4(OPT + 60, 0x1200));
    ODD("image_size_zero", put4(OPT + 56, 0));
    ODD("image_size_one_page_less", put4(OPT + 56, get4(OPT + 56) - 0x1000));
    ODD("image_size_more", put4(OPT + 56, get4(OPT + 56) + 0x3000));
    ODD("sections_swapped", (put4(table(0) + 12, 0x3000), put4(table(1) + 12, 0x1000)));
    ODD("sections_overlap", shift(RDATA, -0x1000));
    ODD("section_not_on_a_page", put4(table(RDATA) + 12, 0x3200));
    ODD("gap_after_headers", shift(CODE_, 0x1000));
    ODD("section_empty", (put4(table(RDATA) + 8, 0), put4(table(RDATA) + 16, 0)));
    ODD("section_without_content", (put4(table(RDATA) + 16, 0), put4(table(RDATA) + 20, 0)));
    ODD("section_content_at_zero", put4(table(RDATA) + 20, 0));
    ODD("section_content_more_pages", put4(table(RDATA) + 16, 0x1400));
    /* 内容超出文件末尾：中间的节、最后的节，超出的是用得到的还是用不到的 */
    ODD("section_past_the_file", put4(table(RDATA) + 20, 0x8000));
    ODD("last_section_past_the_file", put4(table(RELOC) + 20, 0x8000));
    ODD("section_partly_past_the_file", (put4(table(RDATA) + 8, 0x1000), put4(table(RDATA) + 16, 0x1000)));
    ODD("section_tail_past_the_file", (put4(table(RDATA) + 8, 0x700), put4(table(RDATA) + 16, 0x1000)));
    ODD("section_last_use_at_the_end_of_the_file", (put4(table(RDATA) + 8, 0x600), put4(table(RDATA) + 16, 0x1000)));
    ODD("last_section_tail_past_the_file", put4(table(RELOC) + 16, 0x400));
    ODD("last_section_virtual_size_zero_past_the_file", (put4(table(RELOC) + 8, 0), put4(table(RELOC) + 16, 0x400)));
    ODD("section_huge", put4(table(DATA) + 8, 0xfffff000));
    ODD("file_alignment_odd", put4(OPT + 36, 0x300));
    ODD("file_alignment_zero", put4(OPT + 36, 0));
    ODD("file_alignment_16", put4(OPT + 36, 0x10));
    ODD("file_alignment_bigger", put4(OPT + 36, 0x2000));
    ODD("section_alignment_odd", put4(OPT + 32, 0x1800));
    ODD("section_alignment_bigger", put4(OPT + 32, 0x2000));
    ODD("subsystem_unknown", put2(OPT + 68, 0x77));
    ODD("subsystem_version_future", put2(OPT + 48, 99));
    ODD("base_not_64k", put_base(0x10001000));
    ODD("base_zero", put_base(0));
    /* 对齐小于一页：内存里和文件里一模一样 */
    sample(0x10000000); put4(OPT + 32, 0x200);
    for (i = 0; i < 4; i++) put4(table(i) + 12, get4(table(i) + 20));
    put4(table(DATA) + 8, 0x200); put4(OPT + 56, pe_size); put4(dirs() + 5 * 8, 0); put4(dirs() + 5 * 8 + 4, 0);
    odd("low_alignment");
    put4(OPT + 60, 0); odd("low_alignment_headers_size_zero"); put4(OPT + 60, HEADERS);
    put4(table(DATA) + 20, get4(table(CODE_) + 20)); odd("low_alignment_content_from_elsewhere"); /* 内存里和文件里的位置不一样 */
    put4(table(DATA) + 20, get4(table(DATA) + 12)); put4(OPT + 32, 0x20); put4(OPT + 36, 0x20); odd("low_alignment_20");
    put4(OPT + 32, 0x200); put4(OPT + 36, 0x20); odd("low_alignment_two_kinds");
    /* 另一种位数的映像。样本带 DYNAMICBASE，放在哪由系统给这个文件挑；32 位进程里挑的地方偶尔已经有东西，就放到别处、答 40000003
     * （运行 49108400985、49118319913、49134125811，ADR 0187）。和 image_view 一样换个新文件重来，可换 20 个新文件也有一次全碰上
     * （2022，ADR 0221 记的）。32 位进程改成不带 DYNAMICBASE、首选基址是刚问过空着的地方（ADR 0223，顾问提的）；64 位进程一直答得一样，不动 */
    wide = !WIDE;
    if (WIDE) sample(0x10000000);
    else { sample(free_place(0x100000)); flag(0, DYNAMIC_BASE); }
    odd_again("other_bits", 1); still_wide();
}

/* 八种权限的节各一页，后面四种「共用」的 */
static void q_image_protect(void)
{
    static const ULONG flags[] = { 0, SCN_R, SCN_W, SCN_R | SCN_W, SCN_X, SCN_R | SCN_X, SCN_W | SCN_X, SCN_R | SCN_W | SCN_X,
                                   SCN_SHARED | SCN_R, SCN_SHARED | SCN_R | SCN_W, SCN_SHARED | SCN_R | SCN_X, SCN_SHARED | SCN_R | SCN_W | SCN_X };
    static const char *const names[] = { "header", "noaccess", "readonly", "readwrite", "execute", "execute_readwrite", "shared_readonly", "shared_readwrite" };
    static const unsigned which[] = { 0, 1, 2, 4, 6, 8, 9, 10 };
    struct piece pieces[12]; HANDLE h; char *p, *q; unsigned i, k; ULONG s[8], now[8], old; void *at; SIZE_T n;

    for (i = 0; i < 12; i++) { pieces[i].flags = flags[i] | 0x40; pieces[i].virtual_size = 0x1000; pieces[i].raw_size = 0x200; pieces[i].fill = (char)('a' + i); }
    still_wide(); build(pieces, 12, 0x10000000);
    if (!(p = image_view(&h))) return;
    layout("NtQueryVirtualMemory/image_section_flags", p);
    for (i = 0; i < 8; i++) {
        for (k = 0; k < 8; k++) {
            at = p + which[i] * 0x1000; n = 0x1000; old = 0;
            s[k] = (ULONG)pNtProtectVirtualMemory(CUR, &at, &n, view_kinds[k], &old); now[k] = protect_now(p + which[i] * 0x1000);
        }
        SAY(name("NtProtectVirtualMemory/image_", names[i]), "%08lX %08lX %08lX %08lX %08lX %08lX %08lX %08lX", CODE(s[0]), CODE(s[1]), CODE(s[2]), CODE(s[3]), CODE(s[4]), CODE(s[5]), CODE(s[6]), CODE(s[7]));
        SAY(name("NtQueryVirtualMemory/image_protected_", names[i]), "%lx %lx %lx %lx %lx %lx %lx %lx", CODE(now[0]), CODE(now[1]), CODE(now[2]), CODE(now[3]), CODE(now[4]), CODE(now[5]), CODE(now[6]), CODE(now[7]));
    }
    at = p; n = 0x3000; old = 0; st("NtProtectVirtualMemory/image_three_sections", pNtProtectVirtualMemory(CUR, &at, &n, PAGE_READWRITE, &old));
    layout("NtQueryVirtualMemory/image_three_sections", p);
    done(h, p);

    /* 写：共用的节别处看得见，别的归自己。文件不变 */
    if (!(p = image_view(&h))) return;
    if (image_map(h, &q) < 0) { done(h, p); return; }
    *(volatile char *)(p + 0x4000) = '1'; *(volatile char *)(p + 0xa000) = '2';
    at = p + 0x2000; n = 0x1000; pNtProtectVirtualMemory(CUR, &at, &n, PAGE_READWRITE, &old); *(volatile char *)(p + 0x2000) = '3';
    SAY("NtMapViewOfSection/image_writes", "readwrite=%c%c shared=%c%c readonly=%c%c", p[0x4000], q[0x4000], p[0xa000], q[0xa000], p[0x2000], q[0x2000]);
    layout("NtQueryVirtualMemory/image_written", p);
    pNtUnmapViewOfSection(CUR, p); image_map(h, &p);
    SAY("NtMapViewOfSection/image_writes_after_unmap", "readwrite=%c shared=%c", p[0x4000], p[0xa000]);
    /* 提交、取消提交、释放、从中间取消映射 */
    at = p + 0x4000; n = 0x1000; st("NtAllocateVirtualMemory/image_commit", pNtAllocateVirtualMemory(CUR, &at, 0, &n, MEM_COMMIT, PAGE_READWRITE));
    SAY("NtQueryVirtualMemory/image_committed", "%lx", CODE(protect_now(p + 0x4000)));
    at = p + 0x2000; n = 0x1000; st("NtAllocateVirtualMemory/image_commit_readonly_as_readwrite", pNtAllocateVirtualMemory(CUR, &at, 0, &n, MEM_COMMIT, PAGE_READWRITE));
    SAY("NtQueryVirtualMemory/image_committed_readonly_as_readwrite", "%lx", CODE(protect_now(p + 0x2000)));
    at = p + 0x4000; n = 0x1000; st("NtFreeVirtualMemory/image_decommit", pNtFreeVirtualMemory(CUR, &at, &n, MEM_DECOMMIT));
    at = p; n = 0; st("NtFreeVirtualMemory/image_release", pNtFreeVirtualMemory(CUR, &at, &n, MEM_RELEASE));
    st("NtUnmapViewOfSection/image_from_middle", pNtUnmapViewOfSection(CUR, p + 0x5432));
    done(h, q);
}

/* 文件里的内容怎么摆进内存：每个字节写成它在文件里的位置除以 256，看内存里是哪一段 */
static void contents(const char *what, const ULONG *at, unsigned count)
{
    HANDLE h; char *p = NULL, text[120]; unsigned i, n = 0; NTS s = image_section(&h, SECTION_ALL_ACCESS, PAGE_EXECUTE_READ);
    if (s) { st(name("NtMapViewOfSection/image_content_", what), s); return; }
    if (image_map(h, &p) < 0) { pNtClose(h); return; }
    for (i = 0; i < count; i++) { BYTE b = (BYTE)p[at[i]]; if (i) text[n++] = ' '; text[n++] = "0123456789abcdef"[b >> 4]; text[n++] = "0123456789abcdef"[b & 15]; }
    text[n] = 0; SAY(name("NtMapViewOfSection/image_content_", what), "%s", text);
    done(h, p);
}
static void q_image_contents(void)
{
    static const ULONG header[] = { HEADERS - 1, HEADERS, 0xfff }, rdata[] = { 0x3000, 0x30ff, 0x3100, 0x31ff, 0x3200, 0x3fff }, low[] = { HEADERS - 1, HEADERS, 0xfff, 0x1000, 0x1fff };
    static const ULONG cut[] = { 0x188, 0x1ff, 0x200, 0x228, 0x3ff, 0x400, 0x554, 0x555, 0x5ff, 0x600, 0x7ff }, tail[] = { 0x3110, 0x31ff, 0x3200, 0x330f, 0x3310, 0x33ff, 0x3400, 0x35ff };
    ULONG i;
#define CONTENT(what, where, change) do { sample(0x10000000); flag(0, DYNAMIC_BASE); for (i = table(4); i < pe_size; i++) pe[i] = (BYTE)(i >> 8); change; contents(what, where, ARRAYSIZE(where)); } while (0)
    CONTENT("header", header, (void)0);
    CONTENT("header_size_small", header, put4(OPT + 60, 0x100));
    CONTENT("header_size_not_aligned", header, put4(OPT + 60, 0x555));
    CONTENT("section", rdata, (void)0);
    CONTENT("section_at_zero", rdata, put4(table(RDATA) + 20, 0));
    CONTENT("header_cut_at_100", cut, put4(OPT + 60, 0x100));
    CONTENT("header_cut_at_300", cut, put4(OPT + 60, 0x300));
    CONTENT("header_cut_at_400", cut, put4(OPT + 60, 0x400));
    CONTENT("header_cut_at_555", cut, put4(OPT + 60, 0x555));
    CONTENT("low_alignment_short_headers", low, (put4(OPT + 32, 0x200), put4(table(0) + 12, get4(table(0) + 20)), put4(table(1) + 12, get4(table(1) + 20)), put4(table(2) + 12, get4(table(2) + 20)), put4(table(3) + 12, get4(table(3) + 20)),
                                    put4(table(2) + 8, 0x200), put4(OPT + 56, pe_size), put4(dirs() + 5 * 8, 0), put4(dirs() + 5 * 8 + 4, 0), put4(OPT + 60, 0x400)));
    CONTENT("section_start_110", tail, put4(table(RDATA) + 20, get4(table(RDATA) + 20) + 0x110));
    CONTENT("section_start_110_size_f0", tail, (put4(table(RDATA) + 20, get4(table(RDATA) + 20) + 0x110), put4(table(RDATA) + 16, 0xf0)));
    CONTENT("section_start_110_size_f1", tail, (put4(table(RDATA) + 20, get4(table(RDATA) + 20) + 0x110), put4(table(RDATA) + 16, 0xf1)));
    CONTENT("section_past_the_end_of_the_file", rdata, put4(table(RDATA) + 16, 0x1400));
    CONTENT("section_start_not_aligned", rdata, put4(table(RDATA) + 20, get4(table(RDATA) + 20) + 0x110));
    CONTENT("section_size_not_aligned", rdata, put4(table(RDATA) + 16, 0x101));
    CONTENT("section_more_pages", rdata, put4(table(RDATA) + 16, 0x400));
    CONTENT("low_alignment", low, (put4(OPT + 32, 0x200), put4(table(0) + 12, get4(table(0) + 20)), put4(table(1) + 12, get4(table(1) + 20)), put4(table(2) + 12, get4(table(2) + 20)), put4(table(3) + 12, get4(table(3) + 20)),
                                    put4(table(2) + 8, 0x200), put4(OPT + 56, pe_size), put4(dirs() + 5 * 8, 0), put4(dirs() + 5 * 8 + 4, 0)));
}

/* 节的对齐比一页大、不许执行的映像、写过以后再改保护、「共用」的节改过保护再写 */
static void q_image_more(void)
{
    HANDLE f, h; char *p, *q; void *at; SIZE_T n; ULONG old, now[8], s[8]; unsigned i, k; NTS m;
    static const ULONG pages[] = { 0x4000, 0xa000 }; static const char *const names[] = { "written", "shared_written" };
    struct piece pieces[12];

    sample(0x10000000); put4(OPT + 32, 0x4000);
    for (i = 0; i < 4; i++) put4(table(i) + 12, 0x4000 * (i + 1));
    put4(OPT + 56, 0x14000); put4(dirs() + 5 * 8, 0); put4(dirs() + 5 * 8 + 4, 0);
    odd("section_alignment_16k");

    sample(0x10000000); f = new_image(pe, pe_size, GENERIC_READ);
    for (k = 0; k < 2; k++) {
        ULONG_PTR base = free_place(0x100000); HANDLE g; void *busy = hold(base); sample(base); if (k) flag(0, DYNAMIC_BASE);
        g = new_image(pe, pe_size, GENERIC_READ);
        if (!make_section(&h, SECTION_ALL_ACCESS, 0, PAGE_READONLY, SEC_IMAGE_NO_EXEC, g)) {
            m = image_map(h, &p); /* 随便放在一个空地方，碰巧就在文件头写的地址，才返回 0。原来的地址占着，免得碰巧又挑中它 */
            SAY(k ? "NtMapViewOfSection/image_no_execute_no_dynamicbase" : "NtMapViewOfSection/image_no_execute_dynamicbase", "0_only_if_there=%d header=%s", (m == 0) == (header_base(p) == (ULONG_PTR)p), header_base(p) == base ? "file" : "other");
            done(h, p);
        }
        pNtClose(g); release(busy);
    }
    if (!make_section(&h, SECTION_ALL_ACCESS, 0, PAGE_READONLY, SEC_IMAGE_NO_EXEC, f)) {
        section_basic("NtQuerySection/image_no_execute", h);
        every_image_view("NtMapViewOfSection/image_no_execute", h);
        m = image_map(h, &p); st("NtMapViewOfSection/image_no_execute_first", m);
        if (m >= 0) {
            layout("NtQueryVirtualMemory/image_no_execute", p); region("NtQueryVirtualMemory/image_no_execute_code", p + 0x1000, p);
            for (k = 0; k < 8; k++) { at = p + 0x1000; n = 0x1000; s[k] = (ULONG)pNtProtectVirtualMemory(CUR, &at, &n, view_kinds[k], &old); now[k] = protect_now(p + 0x1000); }
            SAY("NtProtectVirtualMemory/image_no_execute", "%08lX %08lX %08lX %08lX %08lX %08lX %08lX %08lX", CODE(s[0]), CODE(s[1]), CODE(s[2]), CODE(s[3]), CODE(s[4]), CODE(s[5]), CODE(s[6]), CODE(s[7]));
            SAY("NtQueryVirtualMemory/image_protected_no_execute", "%lx %lx %lx %lx %lx %lx %lx %lx", CODE(now[0]), CODE(now[1]), CODE(now[2]), CODE(now[3]), CODE(now[4]), CODE(now[5]), CODE(now[6]), CODE(now[7]));
            pNtUnmapViewOfSection(CUR, p);
        }
        pNtClose(h);
    }
    pNtClose(f);

    for (i = 0; i < 12; i++) { pieces[i].flags = 0x40 | SCN_R | SCN_W | (i == 9 ? SCN_SHARED : 0); pieces[i].virtual_size = 0x1000; pieces[i].raw_size = 0x200; pieces[i].fill = (char)('a' + i); }
    build(pieces, 12, 0x10000000); odd("all_writable");
    pieces[0].flags = SCN_R | SCN_X | 0x20; build(pieces, 12, 0x10000000); odd("writable_and_code");
    if (!(p = image_view(&h))) return;
    for (i = 0; i < 2; i++) {
        *(volatile char *)(p + pages[i]) = 'W';
        for (k = 0; k < 8; k++) { at = p + pages[i]; n = 0x1000; s[k] = (ULONG)pNtProtectVirtualMemory(CUR, &at, &n, view_kinds[k], &old); now[k] = protect_now(p + pages[i]); }
        SAY(name("NtProtectVirtualMemory/image_", names[i]), "%08lX %08lX %08lX %08lX %08lX %08lX %08lX %08lX", CODE(s[0]), CODE(s[1]), CODE(s[2]), CODE(s[3]), CODE(s[4]), CODE(s[5]), CODE(s[6]), CODE(s[7]));
        SAY(name("NtQueryVirtualMemory/image_protected_", names[i]), "%lx %lx %lx %lx %lx %lx %lx %lx", CODE(now[0]), CODE(now[1]), CODE(now[2]), CODE(now[3]), CODE(now[4]), CODE(now[5]), CODE(now[6]), CODE(now[7]));
    }
    if (image_map(h, &q) >= 0) {
        at = p + 0xa000; n = 0x1000; pNtProtectVirtualMemory(CUR, &at, &n, PAGE_READWRITE, &old);
        *(volatile char *)(p + 0xa000) = 'X';
        SAY("NtMapViewOfSection/image_shared_protected_then_written", "mine=%c other=%c now=%lx", p[0xa000], q[0xa000], CODE(protect_now(p + 0xa000)));
        at = q + 0x6000; n = 0x1000; old = 0; m = pNtProtectVirtualMemory(CUR, &at, &n, PAGE_READWRITE | PAGE_GUARD, &old);
        SAY("NtProtectVirtualMemory/image_guard", "%08lX old=%lx now=%lx", CODE(m), CODE(old), CODE(protect_now(q + 0x6000)));
        pNtUnmapViewOfSection(CUR, q);
    }
    done(h, p);
}

static void q_image_map(void)
{
    static const ULONG made[] = { PAGE_READONLY, PAGE_READWRITE, PAGE_WRITECOPY, PAGE_EXECUTE, PAGE_EXECUTE_READ, PAGE_EXECUTE_WRITECOPY };
    static const char *const made_names[] = { "readonly", "readwrite", "writecopy", "execute", "execute_read", "execute_writecopy" };
    static const ULONG rights[] = { SECTION_QUERY, SECTION_MAP_READ, SECTION_MAP_WRITE, SECTION_MAP_EXECUTE, SECTION_MAP_READ | SECTION_MAP_EXECUTE };
    static const char *const right_names[] = { "query", "read", "write", "execute", "read_execute" };
    HANDLE h, h2, f; char *p, *q; void *at, *busy; SIZE_T n; NTS s; unsigned i; LARGE_INTEGER off; ULONG_PTR base;

    still_wide(); base = free_place(0x100000); sample(base);
    for (i = 0; i < 6; i++) {
        f = new_image(pe, pe_size, GENERIC_READ | GENERIC_WRITE | GENERIC_EXECUTE);
        if (!make_section(&h, SECTION_ALL_ACCESS, 0, made[i], SEC_IMAGE, f)) {
            every_image_view(name("NtMapViewOfSection/image_of_", made_names[i]), h);
            if (image_map(h, &p) >= 0) { layout(name("NtQueryVirtualMemory/image_of_", made_names[i]), p); pNtUnmapViewOfSection(CUR, p); }
            pNtClose(h);
        }
        pNtClose(f);
    }
    for (i = 0; i < 5; i++) if (!image_section(&h, rights[i], PAGE_EXECUTE_READ)) { every_image_view(name("NtMapViewOfSection/image_handle_", right_names[i]), h); pNtClose(h); }

    /* 第一份、第二份、都取消以后再来；同一个文件另建一个 section */
    if (!(p = image_view(&h))) return;
    SAY("NtMapViewOfSection/image_once", "header=%s pointer=%s", header_base(p) == (ULONG_PTR)p ? "here" : "other", word(p + 0x4000) == (ULONG_PTR)p + 0x4000 ? "here" : "other");
    region("NtQueryVirtualMemory/image_header", p, p); region("NtQueryVirtualMemory/image_code", p + 0x1000, p); region("NtQueryVirtualMemory/image_data", p + 0x4000, p);
    SAY("NtMapViewOfSection/image_contents", "after_table=%d after_headers=%d code_end=%d code_after=%d code_last=%d data=%d data_after=%d data_last=%d", p[HEADERS - 1], p[HEADERS], p[0x2233], p[0x2234], p[0x23ff], p[0x41ff], p[0x4200], p[0x6fff]);
    s = image_map(h, &q); SAY("NtMapViewOfSection/image_twice", "%08lX header=%s pointer=%s", CODE(s), header_base(q) == (ULONG_PTR)p ? "first" : "other", word(q + 0x4000) == (ULONG_PTR)p + 0x4000 ? "first" : "other");
    pNtUnmapViewOfSection(CUR, q); pNtUnmapViewOfSection(CUR, p);
    s = image_map(h, &q); SAY("NtMapViewOfSection/image_again", "%08lX same_place=%d", CODE(s), q == p);
    pNtUnmapViewOfSection(CUR, q); pNtClose(h);

    f = new_image(pe, pe_size, GENERIC_READ | GENERIC_EXECUTE);
    if (!make_section(&h, SECTION_ALL_ACCESS, 0, PAGE_EXECUTE_READ, SEC_IMAGE, f) && !make_section(&h2, SECTION_ALL_ACCESS, 0, PAGE_EXECUTE_READ, SEC_IMAGE, f)) {
        image_map(h, &p); s = image_map(h2, &q);
        SAY("NtMapViewOfSection/image_other_section", "%08lX header=%s", CODE(s), header_base(q) == header_base(p) ? "same" : "other");
        pNtUnmapViewOfSection(CUR, q); pNtUnmapViewOfSection(CUR, p); pNtClose(h); pNtClose(h2);
    }
    /* 拿同一个文件当普通文件映射，看原来的字节 */
    if (!make_section(&h, SECTION_ALL_ACCESS, 0, PAGE_READONLY, SEC_COMMIT, f)) { p = view(h, PAGE_READONLY); SAY("NtMapViewOfSection/image_file_as_data", "header=%s", header_base(p) == base ? "file" : "other"); done(h, p); }
    pNtClose(f);

    /* 指定地方 */
    if (!image_section(&h, SECTION_ALL_ACCESS, PAGE_EXECUTE_READ)) {
        at = (void *)free_place(0x10000); p = at; n = 0; s = map(h, &at, &n, PAGE_READONLY);
        SAY("NtMapViewOfSection/image_at_address", "%08lX there=%d header=%s", CODE(s), at == p, s >= 0 && header_base(at) == (ULONG_PTR)at ? "here" : "other");
        if (s >= 0) pNtUnmapViewOfSection(CUR, at);
        busy = hold(free_place(0x10000)); at = busy; n = 0; st("NtMapViewOfSection/image_at_taken_address", s = map(h, &at, &n, PAGE_READONLY)); if (s >= 0) pNtUnmapViewOfSection(CUR, at);
        release(busy);
        /* 只要一部分 */
        at = NULL; n = 0x1001; s = map(h, &at, &n, PAGE_READONLY); SAY("NtMapViewOfSection/image_part", "%08lX size=%llx", CODE(s), HEX(n)); if (s >= 0) { layout("NtQueryVirtualMemory/image_part", at); pNtUnmapViewOfSection(CUR, at); }
        at = NULL; n = 0x8001; st("NtMapViewOfSection/image_too_big", s = map(h, &at, &n, PAGE_READONLY)); if (s >= 0) pNtUnmapViewOfSection(CUR, at);
        off.QuadPart = 0x1000; at = NULL; n = 0; st("NtMapViewOfSection/image_offset_one_page", s = pNtMapViewOfSection(h, CUR, &at, 0, 0, &off, &n, 1, 0, PAGE_READONLY)); if (s >= 0) pNtUnmapViewOfSection(CUR, at);
        off.QuadPart = 0x10000; at = NULL; n = 0; st("NtMapViewOfSection/image_offset_past_the_end", s = pNtMapViewOfSection(h, CUR, &at, 0, 0, &off, &n, 1, 0, PAGE_READONLY)); if (s >= 0) pNtUnmapViewOfSection(CUR, at);
        pNtClose(h);
    }
    /* 够大的，从 64 KB 的地方开始 */
    put4(table(RELOC) + 8, 0x18000); put4(OPT + 56, 0x7000 + 0x18000);
    if (!image_section(&h, SECTION_ALL_ACCESS, PAGE_EXECUTE_READ)) {
        off.QuadPart = 0x10000; at = NULL; n = 0; s = pNtMapViewOfSection(h, CUR, &at, 0, 0, &off, &n, 1, 0, PAGE_READONLY);
        SAY("NtMapViewOfSection/image_offset", "%08lX size=%llx offset=%llx", CODE(s), HEX(n), HEX(off.QuadPart));
        if (s >= 0) { layout("NtQueryVirtualMemory/image_offset", at); pNtUnmapViewOfSection(CUR, at); }
        pNtClose(h);
    }
    sample(base);
    if (!image_section(&h, SECTION_ALL_ACCESS, PAGE_EXECUTE_READ)) {
        at = NULL; n = 0; s = pNtMapViewOfSection(h, CUR, &at, 0x7fffffff, 0, NULL, &n, 1, 0, PAGE_READONLY); SAY("NtMapViewOfSection/image_zero_bits", "%s fits=%d", s < 0 ? "没成" : "成了", (ULONG_PTR)at < 0x80000000u); if (s >= 0) pNtUnmapViewOfSection(CUR, at);
        at = NULL; n = 0; s = pNtMapViewOfSection(h, CUR, &at, 0, 0, NULL, &n, 1, MEM_TOP_DOWN, PAGE_READONLY); SAY("NtMapViewOfSection/image_top_down", "%s", s < 0 ? "没成" : "成了"); if (s >= 0) pNtUnmapViewOfSection(CUR, at);
        pNtClose(h);
    }
}

/* 谁改重定位、坏的重定位表（ADR 0122、0125、0126）。首选地址先占住，除了 base_is_free */
static void moved(const char *id, ULONG_PTR base, int keep_free)
{
    HANDLE h; char *p = NULL; NTS s, m = 0; void *busy = keep_free ? NULL : hold(base); int turn, refused = 0;
    for (turn = 0; turn < 60; turn++) {
        if ((s = image_section(&h, SECTION_MAP_READ | SECTION_MAP_EXECUTE | SECTION_QUERY, PAGE_EXECUTE_READ))) { SAY(id, "create=%08lX", CODE(s)); break; }
        m = image_map(h, &p);
        if (m < 0) { SAY(id, "create=00000000 map=%08lX", CODE(m)); pNtClose(h); break; }
        if (header_base(p) == (ULONG_PTR)p || (header_base(p) == base && ++refused == 3)) {
            SAY(id, "create=00000000 map=%08lX at_preferred=%d header_here=%d pointer_here=%d", CODE(m), (ULONG_PTR)p == base, header_base(p) == (ULONG_PTR)p, word(p + 0x4000) == (ULONG_PTR)p + 0x4000);
            done(h, p); break;
        }
        done(h, p);
    }
    release(busy);
}
static void q_image_relocate(void)
{
    ULONG_PTR base; ULONG raw, dir, type; char text[40]; unsigned n = 0; void *busy; HANDLE h; char *p; NTS s;
    still_wide(); base = free_place(0x100000); dir = dirs() + 5 * 8; sample(base); raw = get4(table(RELOC) + 20);
#define MOVED(what, change) do { sample(base); change; moved("NtMapViewOfSection/image_" what, base, 0); } while (0)
#define STRIP (put2(PE + 22, (get4(PE + 22) & 0xffff) | 1), put4(dir, 0), put4(dir + 4, 0))
    MOVED("no_dynamicbase", flag(0, DYNAMIC_BASE));
    MOVED("no_dynamicbase_no_relocs", (flag(0, DYNAMIC_BASE), STRIP));
    sample(base); flag(0, DYNAMIC_BASE); moved("NtMapViewOfSection/image_no_dynamicbase_base_is_free", base, 1);
    MOVED("dynamicbase_no_relocs", STRIP);
    MOVED("reloc_table_ends_with_empty_block", put4(dir + 4, 20));
    MOVED("reloc_table_plus_4_zero_bytes", put4(dir + 4, 16));
    MOVED("reloc_table_plus_12_zero_bytes", put4(dir + 4, 24));
    MOVED("reloc_table_plus_16_zero_bytes", put4(dir + 4, 28));
    MOVED("reloc_table_ends_with_8_bytes_too_long", (put4(dir + 4, 20), put4(raw + 16, 0x40)));
    MOVED("reloc_first_type_unknown", pe[raw + 9] |= 0xf0);
    MOVED("reloc_last_type_unknown", pe[raw + 11] |= 0xf0);
    MOVED("reloc_directory_empty", (put4(dir, 0), put4(dir + 4, 0)));
    MOVED("section_virtual_size_zero", put4(table(RDATA) + 8, 0));
    MOVED("size_not_aligned", put4(OPT + 56, get4(OPT + 56) - 0xf00));
    /* 基址空着，但改不了：放在首选地址，还是照样挪开 */
    sample(base); STRIP; moved("NtMapViewOfSection/image_dynamicbase_no_relocs_base_is_free", base, 1);
    sample(base); pe[raw + 9] |= 0xf0; moved("NtMapViewOfSection/image_reloc_bad_base_is_free", base, 1);
    sample(base); moved("NtMapViewOfSection/image_dynamicbase_base_is_free", base, 1);
    MOVED("reloc_size_past_the_image", put4(dir + 4, 0x2000));
    MOVED("no_dynamicbase_reloc_last_bytes_of_image", (flag(0, DYNAMIC_BASE), put4(raw, 0x7000), put2(raw + 8, (wide ? 0xa000 : 0x3000) | 0xffe)));
    /* 新加的 */
    MOVED("reloc_block_odd_size", put4(raw + 4, 13));
    MOVED("reloc_block_size_not_multiple_of_4", (put4(raw + 4, 10), put4(dir + 4, 10)));
    MOVED("reloc_block_too_small", put4(raw + 4, 4));
    MOVED("reloc_page_past_the_image", put4(raw, 0x100000));
    MOVED("reloc_page_not_aligned", (put4(raw, 0x3ff0), put2(raw + 8, (wide ? 0xa000 : 0x3000) | 0x10)));
    MOVED("reloc_in_header", put2(raw + 10, (wide ? 0xa000 : 0x3000) | 0)); /* 同一个地方改两次 */
    MOVED("reloc_across_pages", (put2(raw + 10, (wide ? 0xa000 : 0x3000) | 0xffe)));
    MOVED("reloc_last_bytes_of_image", (put4(raw, 0x7000), put2(raw + 8, (wide ? 0xa000 : 0x3000) | 0xffe)));
    MOVED("reloc_table_past_the_image", put4(dir, 0x9000));
    MOVED("reloc_table_not_in_a_section", put4(dir, 0x7f00));
    /* 重定位的 16 种类型，各放一项在数据里没用到的地方：y 是照改（文件头也变），n 是整个不改，x 是建不成 */
    for (type = 0; type < 16; type++) {
        sample(base); put2(raw + 10, type << 12 | 0x100); busy = hold(base);
        s = image_section(&h, SECTION_ALL_ACCESS, PAGE_EXECUTE_READ); text[n] = 'x';
        if (!s) { if (image_map(h, &p) >= 0) { text[n] = header_base(p) == base ? 'n' : 'y'; pNtUnmapViewOfSection(CUR, p); } pNtClose(h); }
        n++; release(busy);
    }
    text[n] = 0; SAY("NtMapViewOfSection/image_reloc_types", "%s", text);
    MOVED("reloc_type_high_low_halves", (put2(raw + 8, 0x1000), put2(raw + 10, 0x2002))); /* HIGH、LOW */
    sample(base); put4(OPT + 56, get4(OPT + 56) + 0x1000); put4(table(RELOC) + 12, get4(table(RELOC) + 12) + 0x1000); put4(dir, get4(dir) + 0x1000);
    { s = image_section(&h, SECTION_ALL_ACCESS, PAGE_EXECUTE_READ); SAY("NtCreateSection/image_gap_between_sections", "create=%08lX", CODE(s)); if (!s) pNtClose(h); }
}

static void q_image_info(void)
{
    HANDLE h; BYTE info[0x48]; char text[0x40 * 2 + 1], *p; SIZE_T need = 0, size = wide ? 0x40 : 0x30; NTS s; unsigned i, k; ULONG dir; ULONG_PTR entry;
    sample(0x10000000);
    put4(OPT + 16, 0x1234); put2(OPT + 2, 0x0302); put2(OPT + 44, 0x0504); put2(OPT + 46, 0x0706); put2(OPT + 48, 0x0005); put2(OPT + 50, 0x0002);
    put4(OPT + 64, 0x0b0c0d0e); put4(dirs() - 8, 0x13141516);
    if (wide) { put4(OPT + 72, 0x00210000); put4(OPT + 80, 0x00032000); put4(OPT + 88, 0x00430000); put4(OPT + 96, 0x00054000); }
    else { put4(OPT + 72, 0x00210000); put4(OPT + 76, 0x00032000); put4(OPT + 80, 0x00430000); put4(OPT + 84, 0x00054000); }
    if (image_section(&h, SECTION_ALL_ACCESS, PAGE_EXECUTE_READ)) return;
    for (i = 0; i < sizeof(info); i++) info[i] = 0xcc;
    s = pNtQuerySection(h, 1, info, size, &need);
    entry = *(ULONG_PTR *)info; for (i = 0; i < sizeof(void *); i++) info[i] = 0; /* 入口的地址每次不一样，另外问 */
    for (i = 0; i < size; i++) { text[i * 2] = "0123456789abcdef"[info[i] >> 4]; text[i * 2 + 1] = "0123456789abcdef"[info[i] & 15]; }
    text[size * 2] = 0; SAY("NtQuerySection/image_info", "%08lX need=%llx %s", CODE(s), HEX(need), text);
    if (image_map(h, &p) >= 0) { SAY("NtQuerySection/image_info_entry", "%s", entry == (ULONG_PTR)p + 0x1234 ? "in_view" : entry == 0x10001234 ? "preferred" : "other"); pNtUnmapViewOfSection(CUR, p); }
    st("NtQuerySection/image_info_short", pNtQuerySection(h, 1, info, size - 1, NULL));
    st("NtQuerySection/image_info_long", pNtQuerySection(h, 1, info, size + 1, NULL));
    pNtClose(h);
    { /* 有没有代码、几个标志 */
        static const char *const names[] = { "plain", "no_dynamicbase", "no_relocs", "no_entry", "no_code", "no_entry_no_code", "low_alignment", "no_execute", "with_managed_code" };
        for (k = 0; k < 9; k++) {
            HANDLE f; sample(0x10000000); put4(OPT + 16, 0x1234); dir = dirs() + 5 * 8;
            if (k == 1) flag(0, DYNAMIC_BASE);
            if (k == 2) { put2(PE + 22, (get4(PE + 22) & 0xffff) | 1); put4(dir, 0); put4(dir + 4, 0); }
            if (k == 3 || k == 5) put4(OPT + 16, 0);
            if (k == 4 || k == 5) put4(table(CODE_) + 36, SCN_R | 0x40);
            if (k == 6) { put4(OPT + 32, 0x200); for (i = 0; i < 4; i++) put4(table(i) + 12, get4(table(i) + 20)); put4(table(DATA) + 8, 0x200); put4(OPT + 56, pe_size); put4(dir, 0); put4(dir + 4, 0); }
            if (k == 8) { put4(dirs() + 14 * 8, 0x3000); put4(dirs() + 14 * 8 + 4, 0x48); }
            f = new_image(pe, pe_size, GENERIC_READ | GENERIC_EXECUTE);
            s = make_section(&h, SECTION_ALL_ACCESS, 0, PAGE_READONLY, k == 7 ? SEC_IMAGE_NO_EXEC : SEC_IMAGE, f); pNtClose(f);
            if (s) { st(name("NtQuerySection/image_info_flags_", names[k]), s); continue; }
            s = pNtQuerySection(h, 1, info, size, NULL);
            SAY(name("NtQuerySection/image_info_flags_", names[k]), "%08lX code=%x flags=%x", CODE(s), info[wide ? 0x32 : 0x22], info[wide ? 0x33 : 0x23]);
            pNtClose(h);
        }
        sample(0x10000000);
    }
    put4(OPT + 16, 0); if (!image_section(&h, SECTION_ALL_ACCESS, PAGE_EXECUTE_READ)) { pNtQuerySection(h, 1, info, size, NULL); entry = *(ULONG_PTR *)info; if (image_map(h, &p) >= 0) { SAY("NtQuerySection/image_info_no_entry", "%s", entry == (ULONG_PTR)p ? "base" : entry ? "other" : "0"); pNtUnmapViewOfSection(CUR, p); } pNtClose(h); }
}
static void q_images(void)
{
    still_wide(); q_image_create(); q_image_odd(); q_image_contents(); q_image_protect(); q_image_more(); q_image_map(); q_image_relocate(); q_image_info();
}
