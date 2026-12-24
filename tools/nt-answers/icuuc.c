/* SPDX-License-Identifier: MIT
 * 系统自带的 icuuc.dll 里换编码的那几个函数（文档「International Components for Unicode (ICU)」：Windows 10 1703 起系统自带；
 * 各函数照 ICU 的公开文档「ucnv.h」「ucnv_err.h」「ucnv_cb.h」）。Qt 6 的 Qt6Core.dll 直接链着它，没有这个 dll 程序起不来。
 * 只用到这 20 个函数。照真 Windows 打有哪些编码、叫什么名字，拿几种编码换过去、换回来，分几次给、给坏的、地方不够，回调收到什么。
 *   x86_64-w64-mingw32-gcc -O1 -o icuuc.exe icuuc.c；不带参数全问，names 只打名字；
 *   default 只问没给名字时开的那种和系统代码页换出来的一样不一样（底座上换着 KEAINIE_BASE_LANG 跑，每种语言都该答 1）
 * 在底座上跑、和真 Windows 的答案比：icu.sh */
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
        "latin1", "l1", "iso-8859-1", "ISO_8859-1", "iso8859-2", "ISO-8859-15", "latin9", "us-ascii", "ascii", "utf-8", "utf8", "UTF-16", "utf-16le", "UTF-16BE", "utf-32", "UTF-7", "UTF-32LE", "koi8-r", "koi8-u", "ibm437", "cp437", "437", "850", "IBM850", "cp866", "macintosh", "x-mac-roman", "tis-620", "windows-874", "iso-8859-11", "iso-8859-16", "iso-8859-10", "ISO-8859-14", "tscii", "viscii", "ibm037", "cp037", "nonsense", "", "windows_1252", "WINDOWS 1252", "Shift_JIS,version=1", "cp65001", "ucs-2", "iso-10646-ucs-2", "gb_2312-80", "GB2312.1980-0",
        /* 名字看着像我们有的，开的是另一张表 */ "cp874", "cp943", "ibm-1252", "ibm-1255", "ibm-1386", "cp1363", "gb2312-1980", "UTF-16,version=1"};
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

/* 已经有的 52 种编码在真 Windows 2025 上的全部别名（ucnv_countAliases、ucnv_getAlias 列出来的） */
static void aliases(void)
{
    static const char list[] =
        "UTF-8 ibm-1208 ibm-1209 ibm-5304 ibm-5305 ibm-13496 ibm-13497 ibm-17592 ibm-17593 windows-65001 cp1208 x-UTF_8J unicode-1-1-utf-8 unicode-2-0-utf-8 UTF-16 ISO-10646-UCS-2 ibm-1204 "
        "ibm-1205 unicode csUnicode ucs-2 UTF-16BE x-utf-16be UnicodeBigUnmarked ibm-1200 ibm-1201 ibm-13488 ibm-13489 ibm-17584 ibm-17585 ibm-21680 ibm-21681 ibm-25776 ibm-25777 ibm-29872 "
        "ibm-29873 ibm-61955 ibm-61956 windows-1201 cp1200 cp1201 UTF16_BigEndian UTF-16LE x-utf-16le UnicodeLittleUnmarked ibm-1202 ibm-1203 ibm-13490 ibm-13491 ibm-17586 ibm-17587 ibm-21682 "
        "ibm-21683 ibm-25778 ibm-25779 ibm-29874 ibm-29875 UTF16_LittleEndian windows-1200 ISO-8859-1 ibm-819 IBM819 cp819 latin1 8859_1 csISOLatin1 iso-ir-100 ISO_8859-1:1987 l1 819 US-ASCII "
        "ASCII ANSI_X3.4-1968 ANSI_X3.4-1986 ISO_646.irv:1991 iso_646.irv:1983 ISO646-US us csASCII iso-ir-6 cp367 ascii7 646 windows-20127 ibm-367 IBM367 gb18030 ibm-1392 windows-54936 "
        "GB18030 ibm-912_P100-1995 ibm-912 ISO-8859-2 ISO_8859-2:1987 latin2 csISOLatin2 iso-ir-101 l2 8859_2 cp912 912 windows-28592 ibm-913_P100-2000 ibm-913 ISO-8859-3 ISO_8859-3:1988 "
        "latin3 csISOLatin3 iso-ir-109 l3 8859_3 cp913 913 windows-28593 ibm-914_P100-1995 ibm-914 ISO-8859-4 latin4 csISOLatin4 iso-ir-110 ISO_8859-4:1988 l4 8859_4 cp914 914 windows-28594 "
        "ibm-915_P100-1995 ibm-915 ISO-8859-5 cyrillic csISOLatinCyrillic iso-ir-144 ISO_8859-5:1988 8859_5 cp915 915 windows-28595 ibm-1089_P100-1995 ibm-1089 ISO-8859-6 arabic "
        "csISOLatinArabic iso-ir-127 ISO_8859-6:1987 ECMA-114 ASMO-708 8859_6 cp1089 1089 windows-28596 ISO-8859-6-I ISO-8859-6-E x-ISO-8859-6S ibm-9005_X110-2007 ibm-9005 ISO-8859-7 8859_7 "
        "greek greek8 ELOT_928 ECMA-118 csISOLatinGreek iso-ir-126 ISO_8859-7:1987 windows-28597 sun_eu_greek ibm-5012_P100-1999 ibm-5012 ISO-8859-8 hebrew csISOLatinHebrew iso-ir-138 "
        "ISO_8859-8:1988 ISO-8859-8-I ISO-8859-8-E 8859_8 windows-28598 hebrew8 ibm-920_P100-1995 ibm-920 ISO-8859-9 latin5 csISOLatin5 iso-ir-148 ISO_8859-9:1989 l5 8859_9 cp920 920 "
        "windows-28599 ECMA-128 turkish8 turkish ibm-921_P100-1995 ibm-921 ISO-8859-13 8859_13 windows-28603 cp921 921 x-IBM921 ibm-923_P100-1998 ibm-923 ISO-8859-15 Latin-9 l9 8859_15 latin0 "
        "csisolatin0 csisolatin9 iso8859_15_fdis cp923 923 windows-28605 ibm-943_P15A-2003 ibm-943 Shift_JIS MS_Kanji csShiftJIS windows-31j csWindows31J x-sjis x-ms-cp932 cp932 windows-932 "
        "cp943c IBM-943C ms932 pck sjis ibm-943_VSUB_VPUA x-MS932_0213 x-JISAutoDetect euc-jp-2007 EUC-JP Extended_UNIX_Code_Packed_Format_for_Japanese csEUCPkdFmtJapanese X-EUC-JP eucjis "
        "ujis windows-950-2000 Big5 csBig5 windows-950 x-windows-950 x-big5 ms950 windows-936-2000 GBK CP936 MS936 windows-936 ibm-1383_P110-1999 ibm-1383 GB2312 csGB2312 cp1383 1383 EUC-CN "
        "ibm-eucCN hp15CN ibm-1383_VPUA ibm-970_P110_P110-2006_U2 ibm-970 EUC-KR KS_C_5601-1987 windows-51949 csEUCKR ibm-eucKR KSC_5601 5601 cp970 970 ibm-970_VPUA x-IBM970 windows-949-2000 "
        "windows-949 KS_C_5601-1989 csKSC56011987 korean iso-ir-149 ms949 x-KSC5601 windows-874-2000 TIS-620 windows-874 MS874 x-windows-874 ibm-437_P100-1995 ibm-437 IBM437 cp437 437 "
        "csPC8CodePage437 windows-437 ibm-737_P100-1997 ibm-737 IBM737 cp737 windows-737 737 x-IBM737 ibm-775_P100-1996 ibm-775 IBM775 cp775 csPC775Baltic windows-775 775 ibm-850_P100-1995 "
        "ibm-850 IBM850 cp850 850 csPC850Multilingual windows-850 ibm-852_P100-1995 ibm-852 IBM852 cp852 852 csPCp852 windows-852 ibm-855_P100-1995 ibm-855 IBM855 cp855 855 csIBM855 csPCp855 "
        "windows-855 ibm-857_P100-1995 ibm-857 IBM857 cp857 857 csIBM857 windows-857 ibm-860_P100-1995 ibm-860 IBM860 cp860 860 csIBM860 ibm-861_P100-1995 ibm-861 IBM861 cp861 861 cp-is "
        "csIBM861 windows-861 ibm-862_P100-1995 ibm-862 IBM862 cp862 862 csPC862LatinHebrew DOS-862 windows-862 ibm-863_P100-1995 ibm-863 IBM863 cp863 863 csIBM863 ibm-865_P100-1995 ibm-865 "
        "IBM865 cp865 865 csIBM865 ibm-866_P100-1995 ibm-866 IBM866 cp866 866 csIBM866 windows-866 ibm-869_P100-1995 ibm-869 IBM869 cp869 869 cp-gr csIBM869 windows-869 ibm-878_P100-1996 "
        "ibm-878 KOI8-R koi8 csKOI8R windows-20866 cp878 ibm-1168_P100-2002 ibm-1168 KOI8-U windows-21866 ibm-5346_P100-1998 ibm-5346 windows-1250 cp1250 ibm-5347_P100-1998 ibm-5347 "
        "windows-1251 cp1251 ANSI1251 ibm-5348_P100-1997 ibm-5348 windows-1252 cp1252 ibm-5349_P100-1998 ibm-5349 windows-1253 cp1253 ibm-5350_P100-1998 ibm-5350 windows-1254 cp1254 "
        "ibm-9447_P100-2002 ibm-9447 windows-1255 cp1255 ibm-9448_X100-2005 ibm-9448 windows-1256 cp1256 x-windows-1256S ibm-9449_P100-2002 ibm-9449 windows-1257 cp1257 ibm-5354_P100-1998 "
        "ibm-5354 windows-1258 cp1258 macos-0_2-10.2 macintosh mac csMacintosh windows-10000 macroman x-macroman ibm-37_P100-1995 ibm-37 IBM037 ibm-037 ebcdic-cp-us ebcdic-cp-ca ebcdic-cp-wt "
        "ebcdic-cp-nl csIBM037 cp037 037 cpibm37 cp37 ";
    const char *p = list; char name[80];
    while (*p) {
        size_t n = strcspn(p, " "); int e = 0, e2 = 0, e3 = 0, e4 = 0; UConverter *c; const char *m, *q; memcpy(name, p, n); name[n] = 0; p += n + 1;
        c = ucnv_open(name, &e); m = ucnv_getStandardName(name, "MIME", &e3); q = ucnv_getStandardName(name, "IANA", &e4);
        printf("Icu/alias_%s\te=%d name=%s mime=%s,%d iana=%s,%d\n", name, e, c ? ucnv_getName(c, &e2) : "-", m ? m : "-", e3, q ? q : "-", e4); if (c) ucnv_close(c);
    }
}

static int same_as_page(UConverter *c, UINT page, UChar *out, int *n)
{
    static const char in[] = "\x8C\x63\xB0\xA1"; const char *s = in; UChar w[16], *t = out; int e = 0, k = MultiByteToWideChar(page, 0, in, 4, w, 16);
    ucnv_toUnicode(c, &t, out + 16, &s, in + 4, NULL, 1, &e); *n = (int)(t - out); return !e && k == *n && !memcmp(w, out, (size_t)k * sizeof *w);
}
/* 没给名字时开哪种：看系统语言的代码页，不看程序自己声明的活动代码页（清单里的 activeCodePage，GetACP 跟着它变） */
static void page(void)
{
    int e = 0, e2 = 0, n; UConverter *c = ucnv_open(NULL, &e); UChar out[16]; if (!c) { printf("Icu/default_acp_%u\topen=0 e=%d\n", GetACP(), e); return; }
    same_as_page(c, CP_ACP, out, &n); printf("Icu/default_acp_%u\te=%d name=%s %s\n", GetACP(), e, ucnv_getName(c, &e2), wide(out, n)); ucnv_close(c);
}
static void pages(void)
{
    static const char *const list[] = {"ko-KR", "ja-JP", "zh-CN", "zh-TW", "th-TH", "ru-RU", "pl-PL", "el-GR", "tr-TR", "he-IL", "ar-SA", "lt-LT", "vi-VN", "UTF-8"};
    unsigned i; char me[MAX_PATH], copy[MAX_PATH + 20], text[800], line[MAX_PATH + 40]; GetModuleFileNameA(NULL, me, MAX_PATH);
    for (i = 0; i < sizeof list / sizeof *list; i++) {
        STARTUPINFOA si = {sizeof si}; PROCESS_INFORMATION pi; HANDLE u; int k, n; DWORD code = 1;
        snprintf(copy, sizeof copy, "%s-%s.exe", me, list[i]); CopyFileA(me, copy, FALSE);
        n = snprintf(text, sizeof text, "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\"><assemblyIdentity type=\"win32\" name=\"q\" version=\"1.0.0.%u\"/><application xmlns=\"urn:schemas-microsoft-com:asm.v3\"><windowsSettings>"
            "<activeCodePage xmlns=\"http://schemas.microsoft.com/SMI/2019/WindowsSettings\">%s</activeCodePage></windowsSettings></application></assembly>", i + 1, list[i]);
        u = BeginUpdateResourceA(copy, FALSE); for (k = 0; u && k < 2; k++) UpdateResourceA(u, (LPCSTR)24, (LPCSTR)1, (WORD)(k ? 1033 : 0), text, (DWORD)n);
        if (!u || !EndUpdateResourceA(u, FALSE)) { printf("Icu/default_manifest\t%s %lu\n", list[i], GetLastError()); continue; }
        snprintf(line, sizeof line, "\"%s\" page", copy); si.dwFlags = STARTF_USESTDHANDLES; si.hStdOutput = si.hStdError = GetStdHandle(STD_OUTPUT_HANDLE);
        if (!CreateProcessA(copy, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) { printf("Icu/default_spawn\t%s %lu\n", list[i], GetLastError()); continue; }
        WaitForSingleObject(pi.hProcess, 20000); GetExitCodeProcess(pi.hProcess, &code); if (code) printf("Icu/default_child\t%s %lx\n", list[i], code); CloseHandle(pi.hProcess); CloseHandle(pi.hThread); DeleteFileA(copy);
    }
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

/* UTF-16 开头没有 BOM 的：当哪头在前 */
static void utf16(void)
{
    static const struct { const char *id, *bytes; int n; } list[] = {{"be", "\0A\x4F\x60", 4}, {"le", "A\0\x60\x4F", 4}, {"pair", "\xD8\x3D\xDE\x00\0a", 6}, {"fe00", "\xFE\0\0a", 4}, {"ff00", "\xFF\0\0a", 4}, {"ffff", "\xFF\xFF\0a", 4},
        {"bom_later", "\0a\xFF\xFE\0b\xFE\xFF\0c", 10}, {"fe", "\xFE", 1}, {"three", "\0a\0", 3}, {"dc00", "\xDC\0\0a", 4}, {"bom_be", "\xFE\xFF\0a", 4}};
    /* 一段一段给：flush 过的下一段重新认 BOM，没 flush 的接着上一段的次序 */
    static const struct { const char *bytes; int n, flush; } step[] = {{"\xFF\xFE""A\0", 4, 1}, {"\0B\0C", 4, 0}, {"D\0", 2, 1}, {"\xFF\xFE""A\0", 4, 0}, {"D\0", 2, 0}};
    unsigned i; char id[40]; int e = 0; UConverter *c = ucnv_open("utf-16", &e);
    for (i = 0; i < sizeof list / sizeof *list; i++) { sprintf(id, "u16_%s", list[i].id); to(id, "utf-16", list[i].bytes, list[i].n, 100, 100, 1, 1); sprintf(id, "u16_%s_split", list[i].id); to(id, "utf-16", list[i].bytes, list[i].n, 1, 100, 1, 1); }
    printf("Icu/u16_again\t");
    for (i = 0; i <= sizeof step / sizeof *step; i++) {
        UChar out[20], *t = out; int k = i % (sizeof step / sizeof *step); const char *s; if (i == sizeof step / sizeof *step) { ucnv_reset(c); k = 1; }
        s = step[k].bytes; e = 0; ucnv_toUnicode(c, &t, out + 20, &s, s + step[k].n, NULL, (int8_t)step[k].flush, &e); printf("%s%s/e%d", i ? " " : "", wide(out, (int)(t - out)), e);
    }
    printf("\n"); ucnv_close(c);
}

/* 空串的指针是 NULL（空的 std::string_view 就是）：half 先留半个字；source 是 0 整个参数 NULL、1 *source 和 end 都 NULL、2 只有 *source NULL、3 只有 end NULL、4 end 在前面；room 是 0 的目标也是 NULL */
static void null_one(int half, int source, int room, int flush)
{
    int e = 0, e2 = 0; UConverter *c = ucnv_open("gbk", &e), *u = ucnv_open("utf-8", &e); static const char bytes[] = "\xC4\xE3"; static const UChar text[] = {0xD83D, 0xDE00}; UChar out[8], *t = out; char b[8], *q = b; const char *s = bytes; const UChar *w = text;
    calls = 0; log_text[0] = 0; ucnv_setToUCallBack(c, to_call, NULL, NULL, NULL, &e);
    if (half) { ucnv_toUnicode(c, &t, out + 8, &s, bytes + 1, NULL, 0, &e); ucnv_fromUnicode(u, &q, b + 8, &w, text + 1, NULL, 0, &e); }
    if (!room) { t = NULL; q = NULL; }
    s = source == 1 || source == 2 ? NULL : bytes + 1; w = source == 1 || source == 2 ? NULL : text + 1; e = 0;
    ucnv_toUnicode(c, &t, room ? out + 8 : NULL, source ? &s : NULL, source == 2 || source == 4 ? bytes : NULL, NULL, (int8_t)flush, &e);
    printf("Icu/null_to_%d%d%d%d\t%s/e%d/pending%d null=%d calls=%d%s\n", half, source, room, flush, room ? wide(out, (int)(t - out)) : "-", e, ucnv_toUCountPending(c, &e2), s == NULL, calls, log_text); e = e2 = 0;
    ucnv_fromUnicode(u, &q, room ? b + 8 : NULL, source ? &w : NULL, source == 2 || source == 4 ? text : NULL, NULL, (int8_t)flush, &e);
    printf("Icu/null_from_%d%d%d%d\t%s/e%d/pending%d null=%d\n", half, source, room, flush, room ? hex(b, (int)(q - b)) : "-", e, ucnv_fromUCountPending(u, &e2), w == NULL); ucnv_close(c); ucnv_close(u);
}

int main(int argc, char **argv)
{
    HMODULE m = LoadLibraryW(L"icuuc.dll");
    setvbuf(stdout, NULL, _IONBF, 0);
    printf("Icu/library\t%d\n", m != NULL); if (!m) return 1;
#define G(n) if (!(*(FARPROC *)&n = GetProcAddress(m, #n))) printf("Icu/missing\t%s\n", #n)
    G(ucnv_open); G(ucnv_close); G(ucnv_reset); G(ucnv_getMaxCharSize); G(ucnv_getName); G(ucnv_getToUCallBack); G(ucnv_getFromUCallBack); G(ucnv_setToUCallBack); G(ucnv_setFromUCallBack); G(ucnv_cbToUWriteUChars);
    G(ucnv_cbFromUWriteUChars); G(ucnv_toUnicode); G(ucnv_fromUnicode); G(ucnv_toUCountPending); G(ucnv_fromUCountPending); G(ucnv_getStandardName); G(ucnv_getAvailableName); G(ucnv_countAvailable); G(UCNV_FROM_U_CALLBACK_SUBSTITUTE); G(UCNV_TO_U_CALLBACK_SUBSTITUTE);
    if (argc > 1 && !strcmp(argv[1], "page")) { page(); return 0; }
    if (argc > 1 && !strcmp(argv[1], "default")) { int e = 0, n = 0; UConverter *c = ucnv_open(NULL, &e); UChar out[16]; int same = c && same_as_page(c, CP_ACP, out, &n); printf("Icu/default_like_page\t%d %u %s\n", same, GetACP(), wide(out, n)); return 0; }
    names(); if (argc > 1 && !strcmp(argv[1], "names")) return 0;
    opens(); aliases(); page(); pages(); utf16();
    { static const int list[][4] = {{0, 1, 1, 0}, {0, 1, 1, 1}, {1, 1, 1, 0}, {1, 1, 1, 1}, {0, 1, 0, 0}, {0, 1, 0, 1}, {0, 0, 1, 1}, {0, 2, 1, 1}, {0, 3, 1, 1}, {0, 4, 1, 1}}; unsigned i; for (i = 0; i < sizeof list / sizeof *list; i++) null_one(list[i][0], list[i][1], list[i][2], list[i][3]); }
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
