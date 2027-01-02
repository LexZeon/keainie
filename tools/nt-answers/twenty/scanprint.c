/* scanf、printf 的长度写法整张格子：新的 C 运行库（ucrtbase）和老的（msvcrt），窄的宽的，选项各样。
 * SPDX-License-Identifier: MIT */
#include <windows.h>
#include <stdarg.h>
#include <stdio.h>
#include <string.h>
#include <wchar.h>
#include <locale.h>

typedef int (__cdecl *common_scan)(unsigned __int64, const void *, size_t, const void *, void *, va_list);
typedef int (__cdecl *common_print)(unsigned __int64, void *, size_t, const void *, void *, va_list);
typedef int (__cdecl *old_scan)(const void *, const void *, ...);
typedef int (__cdecl *old_print)(void *, size_t, const void *, va_list);
typedef void (__cdecl *handler)(const wchar_t *, const wchar_t *, const wchar_t *, unsigned, uintptr_t);
typedef handler (__cdecl *set_handler)(handler);

static common_scan ucrt_scan;
static common_print ucrt_print;
static old_scan crt_scan;
static old_print crt_print;
static BOOL wide;
static unsigned __int64 options;
static int invalid;

static void __cdecl quiet(const wchar_t *a, const wchar_t *b, const wchar_t *c, unsigned d, uintptr_t e) { invalid++; }

static int scan_v(const void *in, size_t len, const void *fmt, ...)
{
    va_list args;
    int ret;
    va_start(args, fmt);
    ret = ucrt_scan(options, in, len, fmt, NULL, args);
    va_end(args);
    return ret;
}

static int print_v(void *out, size_t len, const void *fmt, ...)
{
    va_list args;
    int ret;
    va_start(args, fmt);
    if (ucrt_print) ret = ucrt_print(options, out, len, fmt, NULL, args);
    else ret = crt_print(out, len, fmt, args);
    va_end(args);
    return ret;
}

static const void *text(const char *from, wchar_t *room)
{
    int i;
    if (!wide) return from;
    for (i = 0; (room[i] = (unsigned char)from[i]); i++) ;
    return room;
}

static BYTE got[4][64];

static int scan(const char *in, const char *fmt)
{
    wchar_t a[128], b[64];
    memset(got, 0xaa, sizeof(got));
    invalid = 0;
    if (ucrt_scan) return scan_v(text(in, a), (size_t)-1, text(fmt, b), got[0], got[1], got[2], got[3]);
    return crt_scan(text(in, a), text(fmt, b), got[0], got[1], got[2], got[3]);
}

static void show(int n)
{
    int last = 63, i;
    while (last >= 0 && got[n][last] == 0xaa) last--;
    if (last < 0) { printf("-"); return; }
    for (i = 0; i <= last; i++) printf("%02x", got[n][i]);
}

static const char *mods[] = { "", "h", "hh", "hhh", "l", "ll", "lll", "j", "z", "t", "w", "L", "I", "I32", "I64", "F", "N", "T", "q", "hl", "lh", "jz", "tt", "zz", "wl", "I3" };
static const char *kinds[] = { "d", "i", "u", "x", "X", "o", "p", "b", "c", "C", "s", "S", "[a-h]", "f", "e", "g", "a", "A", "F", "n", "Z" };

static void grid(void)
{
    unsigned m, k;
    char fmt[32];
    for (m = 0; m < ARRAYSIZE(mods); m++)
    {
        printf("[%s]", mods[m]);
        for (k = 0; k < ARRAYSIZE(kinds); k++)
        {
            const char *in = strchr("cCsS[", kinds[k][0]) ? "hello" : strchr("feGgaAF", kinds[k][0]) ? "3.25" : "1234567012345670 9";
            int ret;
            sprintf(fmt, "%%%s%s", mods[m], kinds[k]);
            ret = scan(in, fmt);
            printf(" %s %d%s ", kinds[k], ret, invalid ? "!" : "");
            show(0);
        }
        printf("\n");
    }
}

/* 老的库遇到没有右括号的 [ 会读过这一串字的结尾，答案是隔壁放着什么，不问 */
static BOOL endless(const char *fmt)
{
    const char *open = strchr(fmt, '[');
    if (ucrt_scan || !open++) return FALSE;
    if (*open == '^') open++;
    return !*open || !strchr(open + 1, ']');
}

static void odd(void)
{
    static const struct { const char *in, *fmt; } t[] =
    {
        { "456789 -12345", "%td%td" }, { "456789 -12345", "%zu%zd" }, { "456789 -12345", "%jd%jd" }, { "456789 -12345", "%hhd%hhd" },
        { "300 -300", "%hhd%hhu" }, { "70000 -70000", "%hd%hu" }, { "99999999999 -99999999999", "%d%d" }, { "99999999999 -99999999999", "%u%u" },
        { "99999999999999999999999 -99999999999999999999999", "%lld%lld" }, { "99999999999999999999999 5", "%llu%d" }, { "ffffffffff 1", "%x%x" },
        { "-1", "%u" }, { "-1", "%x" }, { "+0x1f", "%x" }, { "0x", "%x" }, { "0x", "%i" }, { "0xg", "%i%c" }, { "08", "%i%c" }, { "010", "%i" }, { "0b101", "%i%s" },
        { "12345", "%3td%td" }, { "12345", "%*td" }, { "12 34", "%*td%d" }, { "12345", "%0d" }, { "12345", "%02d%d" }, { "5", "%t" }, { "5", "%l" }, { "5", "%" }, { "%5", "%%%d" }, { " %5", "%%%d" },
        { "k5", "%k%d" }, { "5 6", "%d%k%d" }, { "", "%d" }, { "", "" }, { "", "%n" }, { "", "x" }, { "  ", "%d" }, { "  ", "%c%c%c" }, { "  ", "%s" }, { "  ", " " }, { "a", "b" }, { "a", "%d" }, { "-", "%d" }, { "+-5", "%d" },
        { "12ab", "%d%n" }, { "12ab", "%d%hhn%s" }, { "12ab", "%d%lln%s" }, { "12ab", "%*d%n" }, { "12ab", "%d%zn%s" }, { "12ab", "%d%hn%s" },
        { "1.5e", "%f%s" }, { "1.5e+", "%f%s" }, { "1.5ex", "%f%s" }, { ".", "%f" }, { ".5", "%f" }, { "5.", "%f%s" }, { "0x1.8p1", "%f%s" }, { "0x1.8p1", "%lf" }, { "inf", "%f" }, { "infinity!", "%f%s" }, { "nan(1)x", "%f%s" }, { "nanx", "%f%s" }, { "in", "%f" }, { "1e999", "%f" }, { "1e999", "%lf" }, { "1e-999", "%lf" }, { "-0", "%f" }, { "1,5", "%f%s" }, { "123456", "%3f%f" }, { "1.25", "%Lf" }, { "1.25", "%llf" }, { "1.25", "%hf" },
        { "abc-def", "%[a-c]%s" }, { "abc-def", "%[c-a]%s" }, { "]a", "%[]]%s" }, { "a]b", "%[^]]%s" }, { "a^b", "%[a^]%s" }, { "a-b", "%[a-]%s" }, { "xyz", "%[a]%s" }, { "xyz", "%[^]" }, { "xyz", "%[" }, { "abc", "%2[a-z]%s" }, { "", "%[a]" }, { "abc", "%*[a]%s" },
        { "hello world", "%3c%s" }, { "hello", "%9c" }, { "hello", "%3s%s" }, { "hello", "%*s%s" }, { "hello", "%5c%c" }, { "a b", "a b" }, { "ab", "a b%n" }, { "a  b", "a b%n" }, { "a\tb 7", "a b%d" },
        { "123", "%p" }, { "0x123", "%p" }, { "0000000012345678 9", "%p%d" }, { "-5", "%p" }, { "12", "%P" }, { "1 2 3 4", "%d%d%d%d" }, { "1 x 3", "%d%d%d" }, { "1", "%d%d" }, { "1", "%d%s" }, { "1 ", "%d%c%c" }, { "1:2", "%d:%d" }, { "1 :2", "%d:%d" }, { "1 :2", "%d :%d" },
    };
    unsigned i, k;
    for (i = 0; i < ARRAYSIZE(t); i++)
    {
        int ret;
        if (endless(t[i].fmt)) continue;
        ret = scan(t[i].in, t[i].fmt);
        printf("%u <%s> <%s> %d%s", i, t[i].in, t[i].fmt, ret, invalid ? "!" : "");
        for (k = 0; k < 4; k++) { printf(" "); show(k); }
        printf("\n");
    }
}

static void odd2(void)
{
    static const struct { const char *in, *fmt; } t[] =
    {
        { "12", "%*d%d" }, { "", "%hf" }, { "", "%k" }, { "a", "ab" }, { "a", "a" }, { "", " " }, { "", " x" }, { "", "%%" }, { "", "%*d" }, { "12", "%*d" }, { "12", "%*d%n" }, { "", "%c" }, { "", "%9c" }, { "", "%[a]" }, { "", "%*[a]" }, { "", "%[" }, { "", " %n" }, { "", "%*n" }, { "", "%n%d" }, { "a", "a%d" }, { "a", "a%c" }, { "a", "a%n%c" },
        { "x", "%*c%c" }, { "x", "%*c%d" }, { " ", "%*s%s" }, { "5 ", "%*d %d" }, { "5 ", "%*d x" }, { "0x", "%p" }, { "0x1g", "%x%s" }, { "0x1", "%2x%s" }, { "0x1", "%1x%s" }, { "0x1", "%3x%s" }, { "-0x10", "%i" }, { "-0x10", "%x" }, { "-0x10", "%3x%s" }, { "+5", "%u" }, { "- 5", "%d%s" }, { "-5", "%1d%d" }, { "0x-5", "%x%s" }, { "00x5", "%x%s" }, { "0 5", "%i%d" }, { "09", "%o%d" },
        { "18446744073709551616", "%llu" }, { "18446744073709551615", "%llu" }, { "18446744073709551615", "%lld" }, { "9223372036854775808", "%lld" }, { "-9223372036854775808", "%lld" }, { "-9223372036854775809", "%lld" }, { "9223372036854775808", "%lli" }, { "9223372036854775808", "%llu" }, { "ffffffffffffffffff", "%llx" }, { "-5", "%llu" }, { "-18446744073709551616", "%llu" }, { "-18446744073709551615", "%llu" }, { "7777777777777777777777777", "%llo" },
        { "99999999999999999999", "%d" }, { "99999999999999999999", "%u" }, { "99999999999999999999", "%x" }, { "-99999999999999999999", "%d" }, { "99999999999999999999", "%hhd" }, { "99999999999999999999", "%hd" }, { "4294967295", "%d" }, { "4294967296", "%d" }, { "4294967296", "%u" }, { "99999999999999999999", "%zu" }, { "99999999999999999999", "%zd" }, { "99999999999999999999", "%jd" }, { "99999999999999999999", "%p" }, { "fffffffffffffffffffff", "%p" }, { "99999999999999999999x", "%ld%s" },
        { "1.5e5.5", "%f%f" }, { "1e+x", "%f%s" }, { "1e5x", "%4f%s" }, { "1e5x", "%2f%s" }, { "1e5x", "%3f%s" }, { "1.5", "%1f%s" }, { "1.5", "%2f%s" }, { "-.5", "%f" }, { "-.", "%f%s" }, { "+.e1", "%f%s" }, { "1.e1x", "%f%s" }, { "0x.8p1", "%f%s" }, { "0x", "%f%s" }, { "0xg", "%f%s" }, { "0x1p", "%f%s" }, { "0x1px", "%f%s" }, { "0x1p+x", "%f%s" }, { "0x1x", "%f%s" }, { "0x.", "%f%s" }, { "0x.x", "%f%s" }, { "0x1.8", "%3f%s" }, { "0x1.8", "%2f%s" },
        { "inx", "%f%s" }, { "infinit", "%f%s" }, { "infinitx", "%f%s" }, { "infix", "%f%s" }, { "INFINITY", "%f" }, { "inf", "%2f%s" }, { "infinity", "%3f%s" }, { "infinity", "%5f%s" }, { "-inf", "%f" }, { "NAN(", "%f%s" }, { "nan()", "%f%s" }, { "nan(ind)x", "%f%s" }, { "nan(snan)x", "%f%s" }, { "nan(a_9)x", "%f%s" }, { "nan(a-b)x", "%f%s" }, { "-nan", "%f" }, { "-nan(ind)", "%lf" }, { "nan(snan)", "%lf" }, { "na", "%f%s" }, { "nax", "%f%s" }, { "nan(1)", "%4f%s" }, { "x", "%f%s" }, { "-x", "%f%s" }, { "-", "%f%s" }, { " ", "%f" },
        { "1234567890", "%f" }, { "3e-46", "%f" }, { "1e-44", "%f" }, { "3.5e38", "%f" }, { "3.4028235e38", "%f" }, { "1.17549435e-38", "%f" }, { "1e400", "%f" }, { "-1e400", "%lf" }, { "16777217", "%f" }, { "1.00000017881393432617187499", "%f" }, { "1.00000017881393432617187500", "%f" }, { "1.00000017881393432617187501", "%f" }, { "9007199254740993", "%lf" }, { "4.9406564584124654e-324", "%lf" }, { "2.4703282292062327e-324", "%lf" }, { "1e5", "%E" }, { "1e5", "%G" }, { "1.5.5", "%f%f" },
        { "abcd", "%2c%s" }, { "ab cd", "%*2c%s" }, { "a,b", "%[^,],%s" }, { "]", "%[]]" }, { "]x", "%[^]]%s" }, { "^a", "%[^^]%s" }, { "^a", "%[^]%s" }, { "a-c", "%[a-a]%s" }, { "a-c", "%[-a]%s" }, { "b-c", "%[a--]%s" }, { "a%b", "%[a%]%s" }, { "a b", "%[a b]%s" }, { "abc", "%[abc" }, { "abc", "%[a-" }, { "abc", "%[^" }, { "abc", "%[]" }, { "AbC", "%[a-z]%s" }, { "AbC", "%[A-z]%s" }, { "a\\b", "%[a\\]%s" },
        { "a", "%0c" }, { "a", "%0s" }, { "abc", "%0[a-z]" }, { "12", "%00d" }, { "12", "%01d" }, { "12", "%*0d" }, { "5", "%-5d" }, { "5", "%+d" }, { "5", "%#d" }, { "5", "% d" }, { "5", "%.3d" }, { "5", "%5.3d" }, { "1.5", "%5.3f" }, { "12", "%99999999999d" }, { "12", "%l2d" }, { "12", "%2ld%d" }, { "12", "%h1d%d" }, { "12", "%I641d%d" }, { "5", "%d$" }, { "5", "%1$d" }, { "5", "%D" }, { "5", "%U" }, { "5", "%O" }, { "1f", "%I64X" }, { "1f", "%IX" },
        { " x", "%c%c" }, { " x", " %c" }, { "x y", "%*s %c" }, { "%", "%%" }, { "5%", "%d%%%n" }, { "5 %", "%d%%%n" }, { "5 %", "%d %%%n" }, { "5", "%dd" }, { "5d", "%dd%n" }, { "a  b", "a b" }, { "a", "a   %n" }, { "a\n\t 5", "a%d%n" }, { "a\vb", "a b%n" }, { "1,234", "%d,%d" }, { "12:34:56", "%2d:%2d:%2d%n" }, { "2027-01-02", "%d-%d-%d" }, { "2027-01-02", "%4d%2d%2d" }, { "20270102", "%4d%2d%2d" }, { "#ff8000", "#%2hhx%2hhx%2hhx" }, { "ff8000", "%2x%2x%2x" }, { "10.0.19045", "%d.%d.%d" }, { "key=value x", "%[^=]=%s" }, { "  key  =  value", " %[^= ] = %s" },
    };
    unsigned i, k;
    for (i = 0; i < ARRAYSIZE(t); i++)
    {
        int ret;
        if (endless(t[i].fmt)) continue;
        ret = scan(t[i].in, t[i].fmt);
        printf("%u <", i);
        for (k = 0; t[i].in[k]; k++) if (t[i].in[k] < ' ') printf("\\%x", t[i].in[k]); else printf("%c", t[i].in[k]);
        printf("> <%s> %d%s", t[i].fmt, ret, invalid ? "!" : "");
        for (k = 0; k < 4; k++) { printf(" "); show(k); }
        printf("\n");
    }
}

static void odd3(void)
{
    static const struct { const char *in, *fmt; } t[] =
    {
        { "1d5", "%f%s" }, { "1D5", "%f%s" }, { "1E5", "%f%s" }, { "NAN(IND)", "%f" }, { "NaN(SNaN)", "%f" }, { "-nan(snan)", "%f" }, { "-nan(snan)", "%lf" }, { "nan(ind", "%f%s" }, { "nan(indx)x", "%f%s" }, { "+inf", "%f" }, { "+nan", "%lf" }, { "nan(ind)", "%lf" }, { "nan(0x1f)", "%lf" }, { "InFiNiTy", "%lf" }, { "nan (1)", "%f%s" },
        { "1.#INF", "%f%s" }, { "1.#QNAN", "%f%s" }, { "-1.#IND", "%f%s" }, { "1.#INFx", "%f%s" }, { "1.#SNAN", "%f%s" }, { "1.#", "%f%s" },
        { "%", "%5%" }, { "%", "%*%" }, { "%", "%l%" }, { "%", "%-5%" }, { "% 5", "%*%%d" }, { "-0", "%f" }, { "-0", "%d" }, { "++5", "%d" }, { "+-5", "%d%s" }, { "+ 5", "%f%s" }, { "1.5x", "%*f%s" }, { "12abc", "%*[0-9]%s" }, { "12abc", "%*3c%s" }, { "  xy", "%*s%c" }, { "  xy", "%*c%s" },
        { "16777219", "%f" }, { "16777221", "%f" }, { "0.1", "%f" }, { "0.3", "%f" }, { "8388609.5", "%f" }, { "8388610.5", "%f" }, { "4194304.25", "%f" }, { "4194304.75", "%f" }, { "9007199254740995", "%lf" }, { "9007199254740993", "%lf" }, { "4503599627370496.5", "%lf" }, { "4503599627370497.5", "%lf" }, { "0x1.000003p0", "%f" }, { "0x1.000001p0", "%f" }, { "0x1.00000000000008p0", "%lf" }, { "0x1.00000000000018p0", "%lf" }, { "1e-50", "%f" }, { "0x1p-149", "%f" }, { "0x1p-150", "%f" }, { "0x1p2000", "%lf" }, { "1e99999999999999999999", "%lf" }, { "1e-99999999999999999999", "%lf" }, { "0e99999999999999999999", "%lf" }, { "0.000000000000000000000000000000000000000000000000000000001e57", "%f" }, { "123456789012345678901234567890123456789012345678901234567890", "%lf" },
        { "0x10", "%d%s" }, { "0x10", "%u%s" }, { "0x10", "%o%s" }, { "010", "%d" }, { "0B101", "%i%s" }, { "0x1f", "%5i%s" }, { "1 2 3", "%d%d%n%d" }, { "12", "%n%*d%n" }, { "abc", "%*c%n%c%n" }, { "abc", "%2c%n" }, { "  ab  ", "%s%n" }, { "  ab  ", "%s %n" }, { "ab", "%[a]%n" }, { "1.5 2", "%f%n" }, { "1e5x", "%f%n" },
        { "a]b", "%[]a]%s" }, { "a^b", "%[^^]%s" }, { "a]b", "%[^]b]%s" }, { "-5", "%[+-]%d" }, { "f-a", "%[f-a]" }, { "c", "%[z-a]" }, { "a-", "%[a\\-]%s" }, { "a b\tc", "%[^\t]%s" }, { "ab cd ef", "%[^c]c%s" }, { "ABC", "%[^a-z]" }, { "a-z", "%[^-]%s" }, { "a-z", "%[a-a-z]%s" }, { "abc def", "%3s%3s%s" }, { "abc", "%3s%s" }, { "abcdef", "%1s%2s%s" },
        { "5", "%hhhd" }, { "5", "%LLd" }, { "5", "%hw" }, { "5", "%ll" }, { "x5", "x%d" }, { "X5", "x%d" }, { " x5", "x%d" }, { "x 5", "x%d" }, { "x5", " x%d" }, { "a", "%2c" }, { "ab", "%3c" }, { "1,,2", "%d,%d,%d" }, { "0", "%i" }, { "00", "%i" }, { "0", "%x" }, { "0", "%p" }, { "0", "%f" }, { "0", "%o" }, { "00.5", "%f" }, { "1..5", "%f%s" }, { "1e5e5", "%f%s" }, { "1e 5", "%f%d" }, { "1e-", "%f%s" }, { "1e-x", "%f%s" }, { "0x1.p1", "%f%s" }, { "0X1P+1", "%f%s" }, { "0x1p1f", "%f%s" }, { "0x1.g", "%f%s" }, { "0xp1", "%f%s" },
    };
    unsigned i, k;
    for (i = 0; i < ARRAYSIZE(t); i++)
    {
        int ret;
        if (endless(t[i].fmt)) continue;
        ret = scan(t[i].in, t[i].fmt);
        printf("%u <", i);
        for (k = 0; t[i].in[k]; k++) if (t[i].in[k] < ' ') printf("\\%x", t[i].in[k]); else printf("%c", t[i].in[k]);
        printf("> <");
        for (k = 0; t[i].fmt[k]; k++) if (t[i].fmt[k] < ' ') printf("\\%x", t[i].fmt[k]); else printf("%c", t[i].fmt[k]);
        printf("> %d%s", ret, invalid ? "!" : "");
        for (k = 0; k < 4; k++) { printf(" "); show(k); }
        printf("\n");
    }
}

static int scan_s(const char *in, const char *fmt, ...)
{
    wchar_t a[128], b[64];
    va_list args;
    int ret;
    va_start(args, fmt);
    memset(got, 0xaa, sizeof(got));
    invalid = 0;
    if (ucrt_scan) ret = ucrt_scan(options | 1, text(in, a), (size_t)-1, text(fmt, b), NULL, args);
    else ret = -99;
    va_end(args);
    return ret;
}

typedef int *(__cdecl *errno_at)(void);
static errno_at err;
static old_scan crt_scan_s;

/* 带大小的那一族：装不下怎么答、写了什么 */
static void secure(void)
{
    static const struct { const char *in, *fmt; unsigned size; } t[] =
    {
        { "hello", "%s", 64 }, { "hello", "%s", 6 }, { "hello", "%s", 5 }, { "hello", "%s", 1 }, { "hello", "%s", 0 }, { "hello", "%3s", 4 }, { "hello", "%3s", 3 }, { "hello", "%c", 1 }, { "hello", "%c", 0 }, { "hello", "%3c", 3 }, { "hello", "%3c", 2 }, { "hello", "%3c", 1 }, { "hello", "%5c", 5 }, { "hello", "%9c", 9 }, { "hello", "%9c", 4 }, { "hello", "%[a-z]", 6 }, { "hello", "%[a-z]", 5 }, { "hello", "%[a-z]", 1 }, { "hello", "%[a-z]", 0 }, { "hello", "%3[a-z]", 3 }, { "hello", "%3[a-z]", 4 }, { "hello", "%[^l]", 3 }, { "hello", "%[^l]", 2 },
        { "hello", "%S", 6 }, { "hello", "%S", 5 }, { "hello", "%ls", 6 }, { "hello", "%ls", 5 }, { "hello", "%hs", 6 }, { "hello", "%hs", 5 }, { "hello", "%lc", 1 }, { "hello", "%lc", 0 }, { "hello", "%3lc", 2 }, { "", "%s", 5 }, { " ", "%s", 0 }, { "", "%c", 0 }, { "xyz", "%[a]", 0 }, { "xyz", "%[a]", 5 }, { "", "%[a]", 0 },
    };
    unsigned i, k;
    for (i = 0; i < ARRAYSIZE(t); i++)
    {
        int ret, e;
        *err() = 0;
        if (crt_scan_s)
        {
            wchar_t a[128], b[64];
            memset(got, 0xaa, sizeof(got));
            invalid = 0;
            ret = crt_scan_s(text(t[i].in, a), text(t[i].fmt, b), got[0], t[i].size, got[1], 8u, got[2], 8u);
        }
        else ret = scan_s(t[i].in, t[i].fmt, got[0], t[i].size, got[1], 8u, got[2], 8u);
        e = *err();
        printf("%u <%s> <%s> %u: %d%s %d ", i, t[i].in, t[i].fmt, t[i].size, ret, invalid ? "!" : "", e);
        show(0);
        printf("\n");
    }
    if (crt_scan_s) return;
    for (k = 1; k <= 7; k += 2)
    {
        int ret, n = -7;
        *err() = 0;
        ret = scan_s("12 hello 34", "%d %s %d", got[0], got[1], k, &n);
        printf("二 %u: %d%s %d ", k, ret, invalid ? "!" : "", *err());
        show(0); printf(" "); show(1); printf(" %d\n", n);
        *err() = 0;
        ret = scan_s("12 hello 34", "%d %*s %d", got[0], &n);
        printf("跳 %d%s %d ", ret, invalid ? "!" : "", *err());
        show(0); printf(" %d\n", n);
    }
    for (k = 0; k < 3; k++)
    {
        static const char *big[] = { "99999999999999999999", "1e999", "zzz" };
        int ret;
        *err() = 0;
        ret = scan_s(big[k], k == 1 ? "%lf" : "%d", got[0]);
        printf("大 %s: %d%s %d ", big[k], ret, invalid ? "!" : "", *err());
        show(0); printf("\n");
    }
}

typedef FILE *(__cdecl *open_file)(const char *, const char *);
typedef int (__cdecl *one_file)(FILE *);
typedef int (__cdecl *put_file)(const char *, FILE *);
typedef int (__cdecl *common_file)(unsigned __int64, FILE *, const void *, void *, va_list);
typedef int (__cdecl *old_file)(FILE *, const void *, ...);
static common_file ucrt_file;
static old_file crt_file;

static int scan_f(FILE *f, const void *fmt, ...)
{
    va_list args;
    int ret;
    va_start(args, fmt);
    ret = ucrt_file(options, f, fmt, NULL, args);
    va_end(args);
    return ret;
}

/* 从文件里读：没成的时候停在哪一个字上 */
static void from_file(HMODULE crt)
{
    static const struct { const char *in, *fmt; } t[] =
    {
        { "abc", "%d" }, { "-x", "%d" }, { "0xg", "%x" }, { "0xg", "%i" }, { "12x", "%d" }, { "12", "%d" }, { "12 ", "%d" }, { "1.5ex", "%f" }, { "1.5e+x", "%f" }, { "1.5x", "%f" }, { "+.ex", "%f" }, { "0x1px", "%f" }, { "0xg", "%f" }, { "infix", "%f" }, { "inx", "%f" }, { "infx", "%f" }, { "nan(a-b)", "%f" }, { "nan(ab)c", "%f" }, { "nanx", "%f" },
        { "ab cd", "%s" }, { "abab-", "%[ab]" }, { "xab", "%[ab]" }, { "abc", "%2c" }, { "abc", "%5c" }, { "12ab", "%d%k" }, { "ab", "b" }, { "5 %", "%d%%" }, { "5%x", "%d%%" }, { "  x", " " }, { "  x", "%d" }, { "12345", "%3d" }, { "1e5", "%2f" }, { "0x12", "%2x" }, { "0x12", "%1x" }, { "12", "%n" }, { "12", "x%n" }, { "a\r\nb", "%s" }, { "a\r\nb", "%3c" },
    };
    open_file op = (void *)GetProcAddress(crt, "fopen");
    one_file cl = (void *)GetProcAddress(crt, "fclose"), ge = (void *)GetProcAddress(crt, "fgetc"), eof = (void *)GetProcAddress(crt, "feof");
    put_file pu = (void *)GetProcAddress(crt, "fputs");
    char dir[MAX_PATH], path[MAX_PATH];
    wchar_t b[64];
    unsigned i;
    GetTempPathA(MAX_PATH, dir);
    sprintf(path, "%sscnfile%lu.txt", dir, GetCurrentProcessId());
    for (i = 0; i < ARRAYSIZE(t); i++)
    {
        FILE *f = op(path, "wb");
        int ret, c, e;
        if (!f) { printf("开不了\n"); return; }
        pu(t[i].in, f); cl(f);
        f = op(path, "r");
        memset(got, 0xaa, sizeof(got));
        ret = ucrt_file ? scan_f(f, text(t[i].fmt, b), got[0], got[1]) : crt_file(f, text(t[i].fmt, b), got[0], got[1]);
        e = eof(f);
        printf("%u <", i);
        for (c = 0; t[i].in[c]; c++) if (t[i].in[c] < ' ') printf("\\%x", t[i].in[c]); else printf("%c", t[i].in[c]);
        printf("> <%s> %d ", t[i].fmt, ret);
        show(0);
        printf(" %s剩<", e ? "到头 " : "");
        while ((c = ge(f)) != EOF) if (c < ' ') printf("\\%x", c); else printf("%c", c);
        printf(">\n");
        cl(f);
    }
    DeleteFileA(path);
}

/* 换了语言以后，窄字和宽字怎么换 */
static void languages(HMODULE crt)
{
    static const char *langs[] = { "C", ".936", ".1252", ".65001" };
    static const char *ins[] = { "\xd6\xd0\xce\xc4 x", "\xe4\xb8\xad\xe6\x96\x87 x", "\xe9t\xe9", "\xd6", "1,5", "1.5" };
    static const char *fmts[] = { "%ls", "%lc", "%2lc", "%S", "%s", "%1ls", "%3ls", "%l[^ ]", "%f" };
    char *(__cdecl *set)(int, const char *) = (void *)GetProcAddress(crt, "setlocale");
    unsigned i, k, j;
    for (i = 0; i < ARRAYSIZE(langs); i++)
    {
        printf("语言 %s %d\n", langs[i], set(LC_ALL, langs[i]) != NULL);
        for (k = 0; k < ARRAYSIZE(ins); k++)
            for (j = 0; j < ARRAYSIZE(fmts); j++)
            {
                int ret;
                if ((k >= 4) != (j == 8)) continue;
                ret = scan(ins[k], fmts[j]);
                printf("%u.%u %s %d ", i, k, fmts[j], ret);
                show(0);
                printf("\n");
            }
    }
    if (wide && set(LC_ALL, ".936"))
    {
        static const wchar_t han[] = L"\x4e2d\x6587 x";
        static const wchar_t *w[] = { L"%hs", L"%hc", L"%2hc", L"%ls", L"%h[^ ]", L"%1hs" };
        for (i = 0; i < 1; i++)
        {
            for (j = 0; j < ARRAYSIZE(w); j++)
            {
                int ret;
                memset(got, 0xaa, sizeof(got));
                ret = ucrt_scan ? scan_v(han, (size_t)-1, w[j], got[0], got[1]) : crt_scan(han, w[j], got[0], got[1]);
                printf("宽 %u %ls %d ", i, w[j], ret);
                show(0);
                printf("\n");
            }
        }
    }
}

/* 打印没成时：答多少、留下什么 */
static void failed_print(void)
{
    static const char *t[] = { "ab%hhhd", "ab%Ld", "abcdef%n", "ab%d%Nd", "abcdefgh", "abcdefg", "ab%5d", "ab%9d" };
    static const unsigned __int64 more[] = { 0, 1, 2, 0x24, 8 };
    unsigned i, k, n;
    for (k = 0; k < (ucrt_print ? ARRAYSIZE(more) : 1); k++)
        for (i = 0; i < ARRAYSIZE(t); i++)
            for (n = 0; n < 3; n++)
            {
                unsigned __int64 was = options;
                wchar_t b[64];
                int ret, e;
                memset(got, 0xaa, sizeof(got));
                invalid = 0;
                *err() = 0;
                options |= more[k];
                ret = print_v(n == 2 ? NULL : got[0], n == 2 ? 0 : n ? 20 : 8, text(t[i], b), 7, 8);
                e = *err();
                options = was;
                printf("%u.%u.%u %s %d%s %d ", k, i, n, t[i], ret, invalid ? "!" : "", e);
                show(0);
                printf("\n");
            }
}

static void out(const char *name, const char *fmt, int kind)
{
    static const BYTE word[] = { 'a', 0, 'b', 0, 0, 0 };
    wchar_t b[64];
    union { char a[256]; wchar_t w[256]; } o;
    int ret, i;
    memset(&o, 0, sizeof(o));
    memset(got, 0xaa, sizeof(got));
    invalid = 0;
    if (kind == 1) ret = print_v(&o, 200, text(fmt, b), word, 77, 78, 79);
    else if (kind == 2) ret = print_v(&o, 200, text(fmt, b), 3.25, 77, 78, 79);
    else if (kind == 3) ret = print_v(&o, 200, text(fmt, b), got[0], 77, 78, 79);
    else if (kind == 4) ret = print_v(&o, 200, text(fmt, b), 'k', 77, 78, 79);
    else ret = print_v(&o, 200, text(fmt, b), (unsigned __int64)0xfffffffe80018085ull, 77, 78, 79);
    if ((kind == 1 || kind == 3) && ret > 5) printf(" %s long%s<", name, invalid ? "!" : "");
    else printf(" %s %d%s<", name, ret, invalid ? "!" : "");
    for (i = 0; i < 60; i++)
    {
        unsigned c = wide ? o.w[i] : (unsigned char)o.a[i];
        if (!c) break;
        if (i && (kind == 1 || kind == 3) && (wide ? o.w[i - 1] : o.a[i - 1]) == '|' && c != '7') { printf("?"); break; } /* 一个地址漏出来了，每回不同 */
        if (c < 0x20 || c > 0x7e) printf("\\%x", c); else printf("%c", c);
    }
    printf(">");
    if (kind == 3) show(0);
}

static void print_grid(void)
{
    static const char *show_kinds[] = { "d", "i", "u", "x", "X", "o", "b", "B", "p", "c", "C", "s", "S", "f", "e", "g", "a", "F", "n", "Z", "y" };
    unsigned m, k;
    char fmt[32];
    for (m = 0; m < ARRAYSIZE(mods); m++)
    {
        printf("[%s]", mods[m]);
        for (k = 0; k < ARRAYSIZE(show_kinds); k++)
        {
            char c = show_kinds[k][0];
            if (c == 'Z') continue; /* 要一个结构的地址，不问 */
            sprintf(fmt, "%%%s%s|%%d", mods[m], show_kinds[k]);
            out(show_kinds[k], fmt, c == 's' || c == 'S' ? 1 : strchr("fegaF", c) ? 2 : c == 'n' ? 3 : c == 'c' || c == 'C' ? 4 : 0);
        }
        printf("\n");
    }
}

static void print_odd(void)
{
    static const char *t[] =
    {
        "%5hhd|%d", "%-8td|%d", "%08zx|%d", "%+hd|%d", "% jd|%d", "%#tx|%d", "%#hho|%d", "%.0hhd|%d", "%.3hhu|%d", "%'d|%d", "%", "%l", "%t", "%z", "%j", "%h", "%5", "%5%|", "%-", "%.", "%.5", "%k|%d", "%5k|%d", "%I128d|%d", "%I", "%I6", "%I64", "%Ix|%d", "%Iy|%d", NULL, "%+x|%d", "%+ d|%d", "%0-5hhd|%d", "%hhd%hhd|", "%hhi|%d", "%hhX|%d", "%tX|%d", "%zo|%d", "%.2hhd|", "%1$d|",
    };
    unsigned i;
    for (i = 0; i < ARRAYSIZE(t); i++)
    {
        if (!t[i]) continue;
        printf("%u", i);
        out(t[i], t[i], 0);
        printf("\n");
    }
}

static void print_odd2(void)
{
    static const char *t[] = { "%l5d|%d", "%hh5d|%d", "%I645d|%d", "%I64%|", "%l%|", "%5l%|", "%-5%|", "%05%|", "%.3%|", "%*%|", "%ld%ld|", "%hh|%d", "%02hhx|%d", "%02hhX|%d", "%4hhd|%d", "%-4hhd|%d", "%+hhd|%d", "% hhd|%d", "%#hhx|%d", "%.5hhx|%d", "%hhb|%d", "%zd|%d", "%zx|%d", "%jx|%d", "%tx|%d", "%I32x|%d", "%Ix|%d", "%wd|%d", "%Ld|%d", "%Td|%d", "%Nd|%d", "%5k", "%-5k|", "%ly|%d", "%hhhd|%d", "%hld|%d", "%lhd|%d", "%zzd|%d", "%I64I64d|%d", "%lI64d|%d", "%I64ld|%d", "ab%", "ab%5", "ab%l", "%\\1|%d", "%d%", "%hhn|%d", "%.", "%.l", "%.*", "%*", "%.-5d|%d", "%..5d|%d", "%5.2.3d|%d", "%5 d|%d", "%5-d|%d", "%0 5d|%d", "%--5d|%d" };
    static const char *f[] = { "%a|%d", "%A|%d", "%.0a|%d", "%.1a|%d", "%.20a|%d", "%20a|%d", "%-20a|%d", "%020a|%d", "%#.0a|%d", "%+a|%d", "%la|%d", "%La|%d" };
    unsigned i;
    for (i = 0; i < ARRAYSIZE(t); i++)
    {
        if (!t[i]) continue;
        printf("%u", i);
        out(t[i], t[i], 0);
        printf("\n");
    }
    for (i = 0; i < ARRAYSIZE(f); i++)
    {
        printf("f%u", i);
        out(f[i], f[i], 2);
        printf("\n");
    }
}

static void part(const char *what)
{
    HMODULE crt;
    BOOL old;
    set_handler set;
    /* 四个字：s 格子，o、r 零碎，p 打印格子，q、t 打印零碎，v 更零碎，k 带大小，f 文件，l 语言，u 打印没成；n 新、m 老、2 是 120、0 是 100；a 窄 w 宽；选项一位 */
    old = what[1] != 'n';
    wide = what[2] == 'w';
    options = (unsigned __int64)strtoul(what + 3, NULL, 16);
    ucrt_scan = NULL;
    ucrt_print = NULL;
    ucrt_file = NULL;
    printf("-- %s\n", what);
    crt = LoadLibraryA(!old ? "ucrtbase.dll" : what[1] == 'm' ? "msvcrt.dll" : what[1] == '2' ? "msvcr120.dll" : what[1] == '0' ? "msvcr100.dll" : "msvcr90.dll");
    if (!crt) { printf("none here\n"); return; }
    if (old)
    {
        crt_scan = (old_scan)GetProcAddress(crt, wide ? "swscanf" : "sscanf");
        crt_print = (old_print)GetProcAddress(crt, wide ? "_vsnwprintf" : "_vsnprintf");
    }
    else
    {
        ucrt_scan = (common_scan)GetProcAddress(crt, wide ? "__stdio_common_vswscanf" : "__stdio_common_vsscanf");
        ucrt_print = (common_print)GetProcAddress(crt, wide ? "__stdio_common_vswprintf" : "__stdio_common_vsprintf");
    }
    err = (errno_at)GetProcAddress(crt, "_errno");
    if (old)
    {
        crt_scan_s = (old_scan)GetProcAddress(crt, wide ? "swscanf_s" : "sscanf_s");
        crt_file = (old_file)GetProcAddress(crt, wide ? "fwscanf" : "fscanf");
    }
    else ucrt_file = (common_file)GetProcAddress(crt, wide ? "__stdio_common_vfwscanf" : "__stdio_common_vfscanf");
    if ((set = (set_handler)GetProcAddress(crt, "_set_invalid_parameter_handler"))) set(quiet);
    switch (what[0])
    {
    case 's': grid(); break;
    case 'o': odd(); break;
    case 'p': print_grid(); break;
    case 'q': print_odd(); break;
    case 'r': odd2(); break;
    case 'v': odd3(); break;
    case 'k': secure(); break;
    case 'f': from_file(crt); break;
    case 'l': languages(crt); break;
    case 'u': failed_print(); break;
    case 't': print_odd2(); break;
    }
}

int main(int argc, char **argv)
{
    static const char *const groups[][9] =
    {
        { "grid", "sna0", "snw2", "sna4", "sma0", "smw0", "s2a0", "s2w0" },
        { "odd", "ona0", "onw2", "oma0", "omw0", "o2a0", "o2w0" },
        { "odder", "rna0", "rnw2", "rma0", "rmw0", "r2a0", "r2w0" },
        { "oddest", "vna0", "vna4", "vnw2", "vma0", "v2a0", "v2w0" },
        { "sizes", "kna0", "knw2", "kma0", "kmw0", "k2w0" },
        { "files", "fna0", "fnw0", "fma0", "fmw0", "f2a0", "f2w0" },
        { "langs", "lna0", "lnw2", "lma0", "lmw0" },
        { "print", "pna0", "pnw4", "pma0", "pmw0", "p2a0" },
        { "printodd", "qna0", "qnw4", "qma0", "q2w0", "tna0", "tnw4", "tma0", "tmw0" },
        { "failed", "una0", "unw0", "uma0", "umw0", "u2w0" },
    };
    unsigned i, k;
    setvbuf(stdout, 0, _IONBF, 0);
    for (i = 0; argc > 1 && i < ARRAYSIZE(groups); i++)
        for (k = 1; !strcmp(groups[i][0], argv[1]) && k < ARRAYSIZE(groups[i]) && groups[i][k]; k++) part(groups[i][k]);
    fflush(stdout);
    TerminateProcess(GetCurrentProcess(), 0);
    return 0;
}
