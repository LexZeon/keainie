/* SPDX-License-Identifier: MIT
 * 全局原子（第四十八批）。只在 probe.c 里问（`only Atom` 单问这一组）；题单照 Codex T-244 的题稿（C-046 收下），代码自己写，另加 8 道边界。
 * 依据：文档「About Atom Tables」「GlobalAddAtomW」「GlobalFindAtomW」「GlobalGetAtomNameW」「GlobalDeleteAtom」：
 * 字符串原子是 0xC000～0xFFFF，整数原子是 1～0xBFFF（MAKEINTATOM，或者字符串 "#十进制"）；找名字不分大小写；
 * 加一个已有的名字引用数加 1，删一次减 1，减到 0 才真没了；整数原子不计引用。
 * ntdll 这四个调用的参数和第 0 类（基本信息：引用数、标志、名字的字节数、名字）照 Wine 的 include/winternl.h（线索，以真 Windows 的答案为准）。
 * 全局原子表整个窗口站共用，别的程序也在用：名字每次现造（进程号加计时器，不打出来），找不到才加；只删自己这次加出来的引用，
 * 删到 0 以后不再拿那个号去查、去删（号可能已经给了别人）；不打字符串原子的号（动态分的），不列整张表。
 * 循环都有上限（造名字最多 256 次，比名字最多 40 次），没有等待。 */

static NTS (NTAPI *pNtAddAtom)(const WCHAR *, ULONG, USHORT *);
static NTS (NTAPI *pNtFindAtom)(const WCHAR *, ULONG, USHORT *);
static NTS (NTAPI *pNtDeleteAtom)(USHORT);
static NTS (NTAPI *pNtQueryInformationAtom)(USHORT, int, void *, ULONG, ULONG *);

#define ATOM_MARK 0x5A5A

/* 原子号只说是哪一类；没写（还是事先填的 0x5A5A）说 unset */
static const char *atom_kind(USHORT a)
{
    return a == ATOM_MARK ? "unset" : !a ? "zero" : a < 0xC000 ? "integer" : "string";
}

/* 造一个这次独有的名字，n 个字（32～256）："KaX"、两位题号、24 位十六进制（进程号、计时器两半），后面补 z。
 * 这台机器上已经有了（不分大小写；256 个字的还看前 255 个字，怕被截短后撞上）就不要，答 0 */
static int atom_fresh(WCHAR *s, int n, int tag)
{
    static const WCHAR hex[] = L"0123456789abcdef";
    LARGE_INTEGER clock; DWORD words[3]; int i, j, k = 0, taken;
    if (n < 32 || n > 256 || !QueryPerformanceCounter(&clock)) return 0;
    words[0] = GetCurrentProcessId(); words[1] = (DWORD)clock.HighPart; words[2] = clock.LowPart;
    s[k++] = L'K'; s[k++] = L'a'; s[k++] = L'X'; s[k++] = hex[(tag >> 4) & 15]; s[k++] = hex[tag & 15];
    for (i = 0; i < 3; i++) for (j = 7; j >= 0; j--) s[k++] = hex[(words[i] >> (j * 4)) & 15];
    while (k < n) s[k++] = L'z';
    s[n] = 0;
    if (n == 256) { s[255] = 0; taken = GlobalFindAtomW(s) != 0; s[255] = L'z'; if (taken) return 0; }
    return GlobalFindAtomW(s) == 0;
}

/* 收尾：删一次自己加出来的引用（Nt 加的用 Nt 删，Global 加的用 Global 删）；只删一次，失败只记到 stderr，不重试 */
static void atom_drop(USHORT a, int nt)
{
    if (!a || a == ATOM_MARK) return;
    if (nt) {
        NTS s = pNtDeleteAtom(a);
        if (s < 0) fprintf(stderr, "原子收尾 %08lX\n", (unsigned long)s);
    } else {
        ATOM left; DWORD err;
        SetLastError(0); left = GlobalDeleteAtom(a); err = GetLastError();
        if (left || err) fprintf(stderr, "原子收尾 %lu\n", err);
    }
}

/* GlobalGetAtomNameW 给 cap 个字的地方：答几个字、前面几个字和 want 一样、后面一格是不是 0、cap 那一格动没动、失败的错误码 */
static void atom_name(const char *id, USHORT a, const WCHAR *want, int cap)
{
    WCHAR buf[260]; UINT got; DWORD err; size_t n = wcslen(want), i = 0;
    memset(buf, 0x5A, sizeof buf);
    SetLastError(0); got = GlobalGetAtomNameW(a, buf, cap); err = GetLastError();
    while (i < n && i < (size_t)cap && buf[i] == want[i]) i++;
    SAY(id, "got=%u same=%u nul=%d untouched=%d err=%lu", got, (unsigned)i, got < (UINT)cap && !buf[got], buf[cap] == ATOM_MARK, got ? 0UL : err);
}

/* 第 0 类给 len 个字节：状态、写了几个字节、引用数、标志、名字的字节数（没写的是 5a5a）、名字前面几个字和 want 一样、名字后面是不是 0。
 * 放的地方从按 8 对齐的地址往后挪 skew 个字节：结构里只有 USHORT，不强行对齐的话放在栈上哪儿看编译器，
 * 第一次交卷 32 位的就落在了没对齐的地方、答 80000002（64 位碰巧对齐了），所以现在对齐由题自己定 */
struct atom_basic { USHORT refs, flags, bytes; WCHAR name[260]; };
static void atom_query_at(const char *id, USHORT a, int cls, const WCHAR *want, ULONG len, int skew)
{
    union { ULONGLONG align; BYTE room[sizeof(struct atom_basic) + 8]; } u;
    struct atom_basic *b = (struct atom_basic *)(u.room + skew);
    ULONG size = 0x5A5A5A5AUL; NTS s; size_t n = wcslen(want), i = 0;
    memset(&u, 0x5A, sizeof u);
    s = pNtQueryInformationAtom(a, cls, b, len, &size);
    while (i < n && b->name[i] == want[i]) i++;
    SAY(id, "%08lX size=%lx refs=%x flags=%x bytes=%x same=%u nul=%d", (unsigned long)s, size, b->refs, b->flags, b->bytes, (unsigned)i, b->name[n] == 0);
}
static void atom_query(const char *id, USHORT a, int cls, const WCHAR *want, ULONG len)
{
    atom_query_at(id, a, cls, want, len, 0);
}

/* 主线一：Global 先加，Nt 用不同大小写找、再加、删一次，最后 Global 删到 0 */
static void atom_global_first(void)
{
    WCHAR s[41], other[41]; USHORT a, b = ATOM_MARK, f; NTS st; DWORD err; ATOM left;
    const ULONG bytes = 40 * sizeof(WCHAR);
    if (!atom_fresh(s, 40, 1)) { SAY("GlobalAtom/first", "setup=taken"); return; }
    memcpy(other, s, sizeof s); other[0] = L'k'; other[1] = L'A';
    SetLastError(0); f = GlobalFindAtomW(s); err = GetLastError();
    SAY("GlobalAtom/missing", "find=%s err=%lu", atom_kind(f), f ? 0UL : err);
    f = ATOM_MARK; st = pNtFindAtom(s, bytes, &f);
    SAY("NtFindAtom/missing", "%08lX kind=%s", (unsigned long)st, atom_kind(f));
    if (st >= 0) return;
    SetLastError(0); a = GlobalAddAtomW(s); err = GetLastError();
    SAY("GlobalAtom/first", "kind=%s err=%lu", atom_kind(a), a ? 0UL : err);
    if (!a) return;
    SetLastError(0); f = GlobalFindAtomW(other); err = GetLastError();
    SAY("GlobalAtom/find_case", "same=%d err=%lu", f == a, f ? 0UL : err);
    f = ATOM_MARK; st = pNtFindAtom(other, bytes, &f);
    SAY("NtFindAtom/from_global_case", "%08lX same=%d", (unsigned long)st, f == a);
    atom_query("NtQueryInformationAtom/after_find", a, 0, s, sizeof(struct atom_basic));
    st = pNtAddAtom(other, bytes, &b);
    SAY("NtAddAtom/second_case", "%08lX same=%d", (unsigned long)st, b == a);
    if (st < 0 || b != a) { if (st >= 0) atom_drop(b, 1); atom_drop(a, 0); return; }
    atom_query("NtQueryInformationAtom/second", a, 0, s, sizeof(struct atom_basic));
    atom_query("NtQueryInformationAtom/size_zero", a, 0, s, 0);
    atom_query("NtQueryInformationAtom/size_six", a, 0, s, 6);
    atom_query("NtQueryInformationAtom/no_nul_room", a, 0, s, 6 + bytes);
    atom_query("NtQueryInformationAtom/with_nul_room", a, 0, s, 6 + bytes + sizeof(WCHAR));
    atom_query("NtQueryInformationAtom/bad_class", a, 5, s, sizeof(struct atom_basic));
    atom_query_at("NtQueryInformationAtom/aligned_two", a, 0, s, sizeof(struct atom_basic), 2);
    atom_query_at("NtQueryInformationAtom/aligned_four", a, 0, s, sizeof(struct atom_basic), 4);
    atom_name("GlobalAtom/name_first_case", a, s, 41);
    atom_name("GlobalAtom/name_exact_chars", a, s, 40);
    atom_name("GlobalAtom/name_short", a, s, 5);
    atom_name("GlobalAtom/name_one", a, s, 1);
    atom_name("GlobalAtom/name_zero", a, s, 0);
    st = pNtDeleteAtom(b);
    SAY("NtDeleteAtom/drop_second", "%08lX", (unsigned long)st);
    if (st < 0) atom_drop(b, 0);
    atom_query("NtQueryInformationAtom/one_left", a, 0, s, sizeof(struct atom_basic));
    f = GlobalFindAtomW(other);
    SAY("GlobalAtom/one_left", "same=%d", f == a);
    SetLastError(0); left = GlobalDeleteAtom(a); err = GetLastError();
    SAY("GlobalAtom/drop_last", "left=%s err=%lu", atom_kind(left), err);
    SetLastError(0); f = GlobalFindAtomW(s); err = GetLastError();
    SAY("GlobalAtom/after_last", "find=%s err=%lu", atom_kind(f), f ? 0UL : err);
    f = ATOM_MARK; st = pNtFindAtom(s, bytes, &f);
    SAY("NtFindAtom/after_last", "%08lX kind=%s", (unsigned long)st, atom_kind(f));
}

/* 主线二：Nt 先加，Global 找得到，Nt 删到 0 */
static void atom_native_first(void)
{
    WCHAR s[41]; USHORT a = ATOM_MARK, f; NTS st;
    if (!atom_fresh(s, 40, 2)) { SAY("NtAddAtom/first", "setup=taken"); return; }
    st = pNtAddAtom(s, 40 * sizeof(WCHAR), &a);
    SAY("NtAddAtom/first", "%08lX kind=%s", (unsigned long)st, atom_kind(a));
    if (st < 0 || a == ATOM_MARK || !a) return;
    f = GlobalFindAtomW(s);
    SAY("GlobalAtom/from_native", "same=%d", f == a);
    st = pNtDeleteAtom(a);
    SAY("NtDeleteAtom/drop_last", "%08lX", (unsigned long)st);
    if (st < 0) atom_drop(a, 0);
    f = GlobalFindAtomW(s);
    SAY("GlobalAtom/after_native_last", "find=%s", atom_kind(f));
}

/* Global 加一个整数原子（或者 "#十进制"）再找：是哪一类、是不是 want、失败的错误码；加出字符串原子的删一次 */
static void atom_integer(const char *id, const WCHAR *name, USHORT want)
{
    ATOM a, f; DWORD ea, ef;
    SetLastError(0); a = GlobalAddAtomW(name); ea = GetLastError();
    SetLastError(0); f = GlobalFindAtomW(name); ef = GetLastError();
    SAY(id, "add=%s right=%d err=%lu find=%s right=%d err=%lu", atom_kind(a), a == want, a ? 0UL : ea, atom_kind(f), f == want, f ? 0UL : ef);
    if (a >= 0xC000) atom_drop(a, 0);
}

/* Nt 加 "#十进制" 再找：状态、是哪一类、是不是 want、找的状态、找到的是不是同一个 */
static void atom_integer_native(const char *id, const WCHAR *name, USHORT want)
{
    USHORT a = ATOM_MARK, f = ATOM_MARK; ULONG bytes = (ULONG)(wcslen(name) * sizeof(WCHAR)); NTS add, find;
    add = pNtAddAtom(name, bytes, &a);
    find = pNtFindAtom(name, bytes, &f);
    SAY(id, "%08lX kind=%s right=%d find=%08lX same=%d", (unsigned long)add, atom_kind(a), a == want, (unsigned long)find, a != ATOM_MARK && f == a);
    if (add >= 0 && a >= 0xC000 && a != ATOM_MARK) atom_drop(a, 1);
}

/* 加一个 n 个字的名字：Global（nt 为 0）或者 Nt（名字的字节数是 n 的两倍） */
static void atom_long(const char *id, int nt, int n, int tag)
{
    WCHAR s[257]; USHORT a = ATOM_MARK; DWORD err; NTS st;
    if (!atom_fresh(s, n, tag)) { SAY(id, "setup=taken"); return; }
    if (nt) {
        st = pNtAddAtom(s, (ULONG)n * sizeof(WCHAR), &a);
        SAY(id, "%08lX kind=%s", (unsigned long)st, atom_kind(a));
        if (st >= 0) atom_drop(a, 1);
    } else {
        SetLastError(0); a = GlobalAddAtomW(s); err = GetLastError();
        SAY(id, "kind=%s err=%lu", atom_kind(a), a ? 0UL : err);
        atom_drop(a, 0);
    }
}

static void q_atom(void)
{
    USHORT a = ATOM_MARK; NTS st; ATOM left; DWORD err;
    atom_global_first();
    atom_native_first();
    atom_integer("GlobalAtom/integer_low", (LPCWSTR)MAKEINTATOM(1), 1);
    atom_integer("GlobalAtom/integer_high", (LPCWSTR)MAKEINTATOM(0xBFFF), 0xBFFF);
    atom_integer("GlobalAtom/hash_decimal", L"#123", 123);
    atom_integer("GlobalAtom/hash_zero_pad", L"#00123", 123);
    atom_integer("GlobalAtom/hash_last", L"#49151", 0xBFFF);
    atom_integer("GlobalAtom/hash_zero", L"#0", 0);
    atom_integer("GlobalAtom/hash_over", L"#49152", 0);
    atom_name("GlobalAtom/name_123", 123, L"#123", 5);
    SetLastError(0); left = GlobalDeleteAtom(123); err = GetLastError();
    SAY("GlobalAtom/delete_integer", "left=%s err=%lu", atom_kind(left), err);
    atom_integer_native("NtAddAtom/hash_decimal", L"#123", 123);
    atom_integer_native("NtAddAtom/hash_zero_pad", L"#00123", 123);
    atom_integer_native("NtAddAtom/hash_zero", L"#0", 0);
    atom_integer_native("NtAddAtom/hash_over", L"#49152", 0);
    atom_query("NtQueryInformationAtom/integer", 123, 0, L"#123", sizeof(struct atom_basic));
    st = pNtDeleteAtom(123);
    SAY("NtDeleteAtom/integer", "%08lX", (unsigned long)st);
    st = pNtDeleteAtom(0);
    SAY("NtDeleteAtom/zero", "%08lX", (unsigned long)st);
    atom_query("NtQueryInformationAtom/zero", 0, 0, L"", sizeof(struct atom_basic));
    st = pNtAddAtom(L"", 0, &a);
    SAY("NtAddAtom/empty", "%08lX kind=%s", (unsigned long)st, atom_kind(a));
    if (st >= 0 && a >= 0xC000) atom_drop(a, 1);
    a = ATOM_MARK; st = pNtFindAtom(L"", 0, &a);
    SAY("NtFindAtom/empty", "%08lX kind=%s", (unsigned long)st, atom_kind(a));
    atom_long("GlobalAtom/chars_127", 0, 127, 3);
    atom_long("GlobalAtom/chars_128", 0, 128, 4);
    atom_long("GlobalAtom/chars_254", 0, 254, 5);
    atom_long("GlobalAtom/chars_255", 0, 255, 6);
    atom_long("GlobalAtom/chars_256", 0, 256, 7);
    atom_long("NtAddAtom/chars_127", 1, 127, 8);
    atom_long("NtAddAtom/chars_128", 1, 128, 9);
    atom_long("NtAddAtom/chars_254", 1, 254, 10);
    atom_long("NtAddAtom/chars_255", 1, 255, 11);
    atom_long("NtAddAtom/chars_256", 1, 256, 12);
}
