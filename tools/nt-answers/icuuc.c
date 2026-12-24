/* SPDX-License-Identifier: MIT
 * 系统自带的 icuuc.dll 里换编码的那几个函数（文档「International Components for Unicode (ICU)」：Windows 10 1703 起系统自带；
 * 各函数照 ICU 的公开文档「ucnv.h」「ucnv_err.h」「ucnv_cb.h」）。Qt 6 的 Qt6Core.dll 直接链着它，没有这个 dll 程序起不来。
 * 只用到这 20 个函数。照真 Windows 打有哪些编码、叫什么名字，拿几种编码换过去、换回来，分几次给、给坏的、地方不够，回调收到什么。
 *   x86_64-w64-mingw32-gcc -O1 -o icuuc.exe icuuc.c；不带参数全问，names 只打名字 */
#include <windows.h>
#include <stdio.h>
#include <stdint.h>
#include <string.h>
typedef struct UConverter UConverter;
typedef WCHAR UChar;
typedef struct { uint16_t size; int8_t flush; UConverter *converter; const char *source, *sourceLimit; UChar *target; const UChar *targetLimit; int32_t *offsets; } ToArgs;
typedef struct { uint16_t size; int8_t flush; UConverter *converter; const UChar *source, *sourceLimit; char *target; const char *targetLimit; int32_t *offsets; } FromArgs;
typedef void(__cdecl *ToCall)(const void *, ToArgs *, const char *, int32_t, int, int *);
typedef void(__cdecl *FromCall)(const void *, FromArgs *, const UChar *, int32_t, int32_t, int, int *);
#define F(r, n, a) static r(__cdecl *n) a
F(UConverter *, ucnv_open, (const char *, int *)); F(void, ucnv_close, (UConverter *)); F(void, ucnv_reset, (UConverter *)); F(int8_t, ucnv_getMaxCharSize, (const UConverter *));
F(const char *, ucnv_getName, (const UConverter *, int *)); F(void, ucnv_getToUCallBack, (const UConverter *, ToCall *, const void **)); F(void, ucnv_getFromUCallBack, (const UConverter *, FromCall *, const void **));
F(void, ucnv_setToUCallBack, (UConverter *, ToCall, const void *, ToCall *, const void **, int *)); F(void, ucnv_setFromUCallBack, (UConverter *, FromCall, const void *, FromCall *, const void **, int *));
F(void, ucnv_cbToUWriteUChars, (ToArgs *, const UChar *, int32_t, int32_t, int *)); F(void, ucnv_cbFromUWriteUChars, (FromArgs *, const UChar **, const UChar *, int32_t, int *));
F(void, ucnv_toUnicode, (UConverter *, UChar **, const UChar *, const char **, const char *, int32_t *, int8_t, int *)); F(void, ucnv_fromUnicode, (UConverter *, char **, const char *, const UChar **, const UChar *, int32_t *, int8_t, int *));
F(int32_t, ucnv_toUCountPending, (const UConverter *, int *)); F(int32_t, ucnv_fromUCountPending, (const UConverter *, int *)); F(const char *, ucnv_getStandardName, (const char *, const char *, int *));
F(const char *, ucnv_getAvailableName, (int32_t)); F(int32_t, ucnv_countAvailable, (void)); F(void, UCNV_FROM_U_CALLBACK_SUBSTITUTE, (void)); F(void, UCNV_TO_U_CALLBACK_SUBSTITUTE, (void));

static const char *hex(const char *b, int n) { static char t[4][400]; static int k; char *o = t[k++ & 3]; int i, a = 0; o[0] = 0; for (i = 0; i < n && a < 390; i++) a += sprintf(o + a, "%02X", (unsigned char)b[i]); return o; }
static const char *wide(const UChar *b, int n) { static char t[4][400]; static int k; char *o = t[k++ & 3]; int i, a = 0; o[0] = 0; for (i = 0; i < n && a < 390; i++) a += sprintf(o + a, "%s%04X", i ? "." : "", b[i]); return o; }

static void names(void)
{
    int i, n = ucnv_countAvailable();
    printf("Icu/count\t%d\n", n);
    for (i = 0; i < n; i++) {
        const char *a = ucnv_getAvailableName(i), *m, *q; int e1 = 0, e2 = 0, e3 = 0; UConverter *c;
        m = ucnv_getStandardName(a, "MIME", &e1); q = ucnv_getStandardName(a, "IANA", &e2); c = ucnv_open(a, &e3);
        printf("Icu/name_%03d\t%s mime=%s iana=%s errors=%d,%d,%d max=%d\n", i, a, m ? m : "-", q ? q : "-", e1, e2, e3, c ? ucnv_getMaxCharSize(c) : -1);
        if (c) ucnv_close(c);
    }
    printf("Icu/name_past\t%d %d\n", ucnv_getAvailableName(n) == NULL, ucnv_getAvailableName(-1) == NULL);
}

static void opens(void)
{
    static const char *const list[] = {"gbk", "GBK", "gb2312", "GB18030", "x-gbk", "cp936", "windows-936", "hz-gb-2312", "HZ", "shift_jis", "Shift-JIS", "sjis", "cp932", "windows-31j", "ms_kanji", "big5", "Big5-HKSCS", "cp950", "euc-jp", "eucjp", "EUC-KR", "cp949", "ks_c_5601-1987", "euc-cn", "euc-tw", "iso-2022-jp", "iso-2022-kr", "iso-2022-cn", "windows-1252", "cp1252", "CP1250", "win-1251",
        "latin1", "l1", "iso-8859-1", "ISO_8859-1", "iso8859-2", "ISO-8859-15", "latin9", "us-ascii", "ascii", "utf-8", "utf8", "UTF-16", "utf-16le", "UTF-16BE", "utf-32", "UTF-7", "UTF-32LE", "koi8-r", "koi8-u", "ibm437", "cp437", "437", "850", "IBM850", "cp866", "macintosh", "x-mac-roman", "tis-620", "windows-874", "iso-8859-11", "iso-8859-16", "iso-8859-10", "ISO-8859-14", "tscii", "viscii", "ibm037", "cp037", "nonsense", "", "windows_1252", "WINDOWS 1252", "Shift_JIS,version=1", "cp65001", "ucs-2", "iso-10646-ucs-2", "gb_2312-80", "GB2312.1980-0"};
    unsigned i;
    for (i = 0; i < sizeof(list) / sizeof(list[0]); i++) {
        int e = 0, e2 = 0, e3 = 0, e4 = 0; UConverter *c = ucnv_open(list[i], &e); const char *n = c ? ucnv_getName(c, &e2) : "-", *m = ucnv_getStandardName(list[i], "MIME", &e3), *q = ucnv_getStandardName(list[i], "IANA", &e4);
        printf("Icu/open_%s\topen=%d e=%d name=%s,%d mime=%s,%d iana=%s,%d\n", list[i], c != NULL, e, n, e2, m ? m : "-", e3, q ? q : "-", e4);
        if (c) ucnv_close(c);
    }
    { int e = 0; UConverter *c = ucnv_open(NULL, &e); int e2 = 0; printf("Icu/open_null\topen=%d e=%d name=%s\n", c != NULL, e, c ? ucnv_getName(c, &e2) : "-"); if (c) ucnv_close(c);
      e = 7; c = ucnv_open("gbk", &e); printf("Icu/open_already_failed\topen=%d e=%d\n", c != NULL, e); if (c) ucnv_close(c);
      e = 0; printf("Icu/standard_bad\t%d", ucnv_getStandardName("gbk", "NOPE", &e) == NULL); printf(" e=%d\n", e); ucnv_close(NULL); }
}

static int calls; static char log_text[900];
static void __cdecl to_call(const void *context, ToArgs *a, const char *units, int32_t length, int reason, int *e)
{
    size_t at = strlen(log_text); calls++;
    if (at + 100 < sizeof log_text) snprintf(log_text + at, sizeof(log_text) - at, " [%d size=%d flush=%d units=%s left=%d room=%d e=%d]", reason, a->size, a->flush, hex(units, length), (int)(a->sourceLimit - a->source), (int)(a->targetLimit - a->target), *e);
    if (reason <= 2) { UChar x = 0xFFFD; *e = 0; ucnv_cbToUWriteUChars(a, &x, 1, 0, e); }
    (void)context;
}
static void __cdecl from_call(const void *context, FromArgs *a, const UChar *units, int32_t length, int32_t point, int reason, int *e)
{
    size_t at = strlen(log_text); calls++;
    if (at + 100 < sizeof log_text) snprintf(log_text + at, sizeof(log_text) - at, " [%d size=%d flush=%d units=%s point=%x left=%d room=%d e=%d]", reason, a->size, a->flush, wide(units, length), (int)point, (int)(a->sourceLimit - a->source), (int)(a->targetLimit - a->target), *e);
    if (reason <= 2) { const UChar x = '?', *p = &x; *e = 0; ucnv_cbFromUWriteUChars(a, &p, &x + 1, 0, e); }
    (void)context;
}

/* 几次给 `split` 个字节，目标每次有 room 个 */
static void to(const char *id, const char *name, const char *bytes, int n, int split, int room, int flush, int own)
{
    int e = 0; UConverter *c = ucnv_open(name, &e); UChar out[200], *t = out; const char *s = bytes; int at = 0, step = 0;
    printf("Icu/%s\t", id); if (!c) { printf("open=0 e=%d\n", e); return; }
    calls = 0; log_text[0] = 0; if (own) ucnv_setToUCallBack(c, to_call, NULL, NULL, NULL, &e);
    while (step++ < 24) {
        int give = at + split < n ? at + split : n; const UChar *limit = t + room; UChar *from = t; if (limit > out + 200) limit = out + 200;
        e = 0; ucnv_toUnicode(c, &t, limit, &s, bytes + give, NULL, (int8_t)(flush && give == n), &e);
        { int e2 = 0; int p = ucnv_toUCountPending(c, &e2); printf("%s%s/e%d/read%d/pending%d", step > 1 ? " " : "", wide(from, (int)(t - from)), e, (int)(s - bytes), p); }
        at = give; if (e != 15 && at >= n) break;
    }
    printf(" calls=%d%s\n", calls, log_text); ucnv_close(c);
}
static void from(const char *id, const char *name, const UChar *text, int n, int split, int room, int flush, int own)
{
    int e = 0; UConverter *c = ucnv_open(name, &e); char out[200], *t = out; const UChar *s = text; int at = 0, step = 0;
    printf("Icu/%s\t", id); if (!c) { printf("open=0 e=%d\n", e); return; }
    calls = 0; log_text[0] = 0; if (own) ucnv_setFromUCallBack(c, from_call, NULL, NULL, NULL, &e);
    while (step++ < 24) {
        int give = at + split < n ? at + split : n; const char *limit = t + room; char *begin = t; if (limit > out + 200) limit = out + 200;
        e = 0; ucnv_fromUnicode(c, &t, limit, &s, text + give, NULL, (int8_t)(flush && give == n), &e);
        { int e2 = 0; int p = ucnv_fromUCountPending(c, &e2); printf("%s%s/e%d/read%d/pending%d", step > 1 ? " " : "", hex(begin, (int)(t - begin)), e, (int)(s - text), p); }
        at = give; if (e != 15 && at >= n) break;
    }
    printf(" calls=%d%s\n", calls, log_text); ucnv_close(c);
}

int main(int argc, char **argv)
{
    HMODULE m = LoadLibraryW(L"icuuc.dll");
    setvbuf(stdout, NULL, _IONBF, 0);
    printf("Icu/library\t%d\n", m != NULL); if (!m) return 1;
#define G(n) if (!(*(FARPROC *)&n = GetProcAddress(m, #n))) printf("Icu/missing\t%s\n", #n)
    G(ucnv_open); G(ucnv_close); G(ucnv_reset); G(ucnv_getMaxCharSize); G(ucnv_getName); G(ucnv_getToUCallBack); G(ucnv_getFromUCallBack); G(ucnv_setToUCallBack); G(ucnv_setFromUCallBack); G(ucnv_cbToUWriteUChars);
    G(ucnv_cbFromUWriteUChars); G(ucnv_toUnicode); G(ucnv_fromUnicode); G(ucnv_toUCountPending); G(ucnv_fromUCountPending); G(ucnv_getStandardName); G(ucnv_getAvailableName); G(ucnv_countAvailable); G(UCNV_FROM_U_CALLBACK_SUBSTITUTE); G(UCNV_TO_U_CALLBACK_SUBSTITUTE);
    names(); if (argc > 1 && !strcmp(argv[1], "names")) return 0;
    opens();
    { int e = 0; UConverter *c = ucnv_open("gbk", &e); ToCall t = NULL; FromCall f = NULL; const void *x = (void *)1, *y = (void *)1; ucnv_getToUCallBack(c, &t, &x); ucnv_getFromUCallBack(c, &f, &y);
      printf("Icu/default_callbacks\tto=%d from=%d contexts=%d,%d\n", (void *)t == (void *)UCNV_TO_U_CALLBACK_SUBSTITUTE, (void *)f == (void *)UCNV_FROM_U_CALLBACK_SUBSTITUTE, x == NULL, y == NULL); ucnv_close(c); }
    to("to_gbk", "gbk", "\xC4\xE3\xBA\xC3!", 5, 100, 100, 1, 0); to("to_gbk_split", "gbk", "\xC4\xE3\xBA\xC3!", 5, 1, 100, 1, 0); to("to_gbk_room", "gbk", "\xC4\xE3\xBA\xC3!", 5, 100, 1, 1, 0);
    to("to_gbk_cut", "gbk", "a\xC4", 2, 100, 100, 1, 0); to("to_gbk_cut_own", "gbk", "a\xC4", 2, 100, 100, 1, 1); to("to_gbk_cut_no_flush", "gbk", "a\xC4", 2, 100, 100, 0, 1);
    to("to_gbk_bad", "gbk", "a\xC4\x20\x62\xFF\x63\x81\x7F\x64\x80", 10, 100, 100, 1, 0); to("to_gbk_bad_own", "gbk", "a\xC4\x20\x62\xFF\x63\x81\x7F\x64\x80", 10, 100, 100, 1, 1); to("to_gbk_bad_split", "gbk", "a\xC4\x20\x62\xFF\x63", 6, 1, 100, 1, 1); to("to_gbk_unassigned", "gbk", "\xA2\xA1\xAA\xA1\xFE\xFE\xA6\xD9", 8, 100, 100, 1, 1);
    to("to_gb18030_four", "gb18030", "\x81\x30\x81\x30\x94\x39\xDA\x33\x41", 9, 100, 100, 1, 0); to("to_gb18030_split", "gb18030", "\x81\x30\x81\x30\x94\x39\xDA\x33\x41", 9, 3, 100, 1, 0); to("to_gb18030_bad", "gb18030", "\x81\x30\x41\x84\x31\xA5\x30\x62\x90\x30", 10, 100, 100, 1, 1);
    to("to_sjis", "shift_jis", "\x93\xFA\x96\x7B\xB1\x5C\x7E\x80\xA0\xFD", 10, 100, 100, 1, 1); to("to_sjis_split", "shift_jis", "\x93\xFA\x96\x7B\xB1", 5, 1, 100, 1, 1); to("to_big5", "big5", "\xA4\xA4\xA4\xE5\xA3\xE1\xF9\xD5\x81\x40", 10, 100, 100, 1, 1); to("to_eucjp", "euc-jp", "\xC6\xFC\xCB\xDC\x8E\xB1\x8F\xB0\xA1\xFF", 10, 100, 100, 1, 1); to("to_euckr", "euc-kr", "\xC7\xD1\xB1\xDB\x80\xFE\xFE", 7, 100, 100, 1, 1);
    to("to_1252", "windows-1252", "\x80\x81\x8D\x9F\xE9\xFF", 6, 100, 100, 1, 1); to("to_1252_room", "windows-1252", "abcdef", 6, 100, 2, 1, 0); to("to_latin1", "iso-8859-1", "\x80\x9F\xE9", 3, 100, 100, 1, 1); to("to_ascii", "us-ascii", "a\x80\xFF", 3, 100, 100, 1, 1); to("to_874", "windows-874", "\xA1\xDB\xFC\x80", 4, 100, 100, 1, 1); to("to_1255", "windows-1255", "\xE0\xD9\xCA\xFF", 4, 100, 100, 1, 1);
    to("to_koi8r", "koi8-r", "\xF0\xD2\xC9", 3, 100, 100, 1, 1); to("to_utf8", "utf-8", "\xE4\xBD\xA0\xF0\x9F\x98\x80\xC0\xAF\xED\xA0\x80\xE4\xBD", 14, 100, 100, 1, 1); to("to_utf16", "utf-16", "\xFF\xFE\x41\x00\x60\x4F", 6, 100, 100, 1, 1); to("to_iso2022jp", "iso-2022-jp", "a\x1B$B\x46\x7C\x4B\x5C\x1B(Bb", 12, 100, 100, 1, 1); to("to_iso2022jp_split", "iso-2022-jp", "a\x1B$B\x46\x7C\x4B\x5C\x1B(Bb", 12, 1, 100, 1, 1);
    { static const UChar hi[] = {0x4F60, 0x597D, '!'}, bad[] = {'a', 0xD83D, 0xDE00, 0x0E01, 0xD800, 'b', 0xDC00, 0x20AC}, accents[] = {0xE9, 0x20AC, 0x100, 0x2018, 0xFF21, 0x81}, cut[] = {'a', 0xD83D}, jp[] = {'a', 0x65E5, 0x672C, 'b', 0xFF71, 0x5C, 0xA5, 0x203E};
      from("from_gbk", "gbk", hi, 3, 100, 100, 1, 0); from("from_gbk_room", "gbk", hi, 3, 100, 1, 1, 0); from("from_gbk_split", "gbk", hi, 3, 1, 100, 1, 0); from("from_gbk_bad", "gbk", bad, 8, 100, 100, 1, 0); from("from_gbk_bad_own", "gbk", bad, 8, 100, 100, 1, 1); from("from_gbk_bad_split", "gbk", bad, 8, 1, 100, 1, 1); from("from_gb18030", "gb18030", bad, 8, 100, 100, 1, 1);
      from("from_1252", "windows-1252", accents, 6, 100, 100, 1, 0); from("from_1252_own", "windows-1252", accents, 6, 100, 100, 1, 1); from("from_latin1", "iso-8859-1", accents, 6, 100, 100, 1, 0); from("from_ascii", "us-ascii", accents, 6, 100, 100, 1, 0); from("from_cut", "gbk", cut, 2, 100, 100, 1, 0); from("from_cut_own", "gbk", cut, 2, 100, 100, 1, 1); from("from_cut_no_flush", "gbk", cut, 2, 100, 100, 0, 1);
      from("from_sjis", "shift_jis", jp, 8, 100, 100, 1, 1); from("from_eucjp", "euc-jp", jp, 8, 100, 100, 1, 1); from("from_big5", "big5", hi, 3, 100, 100, 1, 1); from("from_euckr", "euc-kr", jp, 8, 100, 100, 1, 1); from("from_iso2022jp", "iso-2022-jp", jp, 8, 100, 100, 1, 0); from("from_iso2022jp_no_flush", "iso-2022-jp", jp, 3, 100, 100, 0, 0); from("from_utf8", "utf-8", bad, 8, 100, 100, 1, 0); from("from_utf16", "utf-16", hi, 3, 100, 100, 1, 0); }
    printf("END\n");
    return 0;
}
