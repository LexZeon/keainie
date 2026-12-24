/* SPDX-License-Identifier: MIT
 * icuuc.dll：Windows 10 1703 起系统自带的 ICU（文档「International Components for Unicode (ICU)」），这里只有换编码的 20 个函数。
 * 借来的那套里没有这个 dll，Qt 6 的 Qt6Core.dll 直接链着它，缺了所有 Qt 6 程序都起不来。
 *
 * 各函数、两种回调的参数照 ICU 的公开文档「ucnv.h」「ucnv_err.h」「ucnv_cb.h」。编码表用系统自己的代码页（MultiByteToWideChar、
 * WideCharToMultiByte），和真 Windows 上 ICU 的表只差下面 Run 里列的几格——那是在真 Windows 2025 上逐格比出来的
 * （tools/nt-answers/icutab.c）；换不过去时吃掉几个字节、算「没有这个字」还是「不合法」、默认换成什么，问的是 icudef.c；
 * 名字、分几次给、地方不够、回调收到什么，问的是 icuuc.c。
 *
 * 没做的：ISO-2022、HZ、UTF-7、UTF-32、EBCDIC（037 以外）、别的老编码——ucnv_open 答 U_FILE_ACCESS_ERROR，和真的不认得的名字一样，
 * ucnv_countAvailable 也不数它们。名字看着像我们有的、真 Windows 开的却是另一张表的也这样：cp874、cp943、ibm-943、cp949、cp950、
 * ibm-1252、ibm-1255、ibm-1386、cp1363、gb2312-1980。名字后面带的选项
 * 不看（UTF-16,version=1 没有 BOM 时真 Windows 报错误 18）。ICU 别的函数没有。 */
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

/* ucnv_err.h、utypes.h：错误号、缘由 */
enum { AMBIGUOUS = -122, OK = 0, ILLEGAL_ARGUMENT = 1, FILE_ACCESS = 4, NO_MEMORY = 7, INVALID_CHAR = 10, TRUNCATED_CHAR = 11, ILLEGAL_CHAR = 12, OVERFLOW_ERROR = 15 };
enum { UNASSIGNED = 0, ILLEGAL = 1, IRREGULAR = 2, RESET = 3, CLOSED = 4 };

#define API __declspec(dllexport) __cdecl
typedef struct Converter Converter;
/* ucnv_err.h 的 UConverterToUnicodeArgs、UConverterFromUnicodeArgs（真 Windows 的 `Icu/to_gbk_cut_own`：size 是 56） */
typedef struct { uint16_t size; int8_t flush; Converter *converter; const char *source, *sourceLimit; WCHAR *target; const WCHAR *targetLimit; int32_t *offsets; } ToArgs;
typedef struct { uint16_t size; int8_t flush; Converter *converter; const WCHAR *source, *sourceLimit; char *target; const char *targetLimit; int32_t *offsets; } FromArgs;
typedef void(__cdecl *ToCall)(const void *, ToArgs *, const char *, int32_t, int, int *);
typedef void(__cdecl *FromCall)(const void *, FromArgs *, const WCHAR *, int32_t, int32_t, int, int *);

API void UCNV_TO_U_CALLBACK_SUBSTITUTE(const void *context, ToArgs *a, const char *units, int32_t length, int reason, int *e);
API void UCNV_FROM_U_CALLBACK_SUBSTITUTE(const void *context, FromArgs *a, const WCHAR *units, int32_t length, int32_t point, int reason, int *e);
API void ucnv_reset(Converter *c);

/* 和代码页不一样的几格：code 起 count 个对着 to 起 count 个；NONE 是没有这个字；ONE_WAY 的只认进来、不换出去，OUT_ONLY 反过来 */
enum { NONE = 0xFFFF };
enum { BOTH_WAYS, ONE_WAY, OUT_ONLY };
typedef struct { uint16_t code, count, to, way; } Run;

/* 0x1A、0x1C、0x7F 三个控制字转一圈：IBM 的 PC 代码页都这样 */
#define TURNED {0x1A, 1, 0x1C, 0}, {0x1C, 1, 0x7F, 0}, {0x7F, 1, 0x1A, 0}
#define MU {0xE6, 1, 0x3BC, 0}
static const Run gbk[] = {{0xFF, 1, 0xF8F5, 0}, {0}}, big5[] = {{0xFF, 1, 0xF8F8, 0}, {0}}, korean[] = {{0xFF, 1, 0xF8F7, 0}, {0}};
static const Run japanese[] = {TURNED, {0x80, 1, NONE, 0}, {0x8782, 1, 0xF86F, OUT_ONLY}, {0}};
static const Run thai[] = {{0xDB, 4, 0xF8C1, 0}, {0xFC, 4, 0xF8C5, 0}, {0}}, greek[] = {{0xAA, 1, 0xAA, 0}, {0}}, hebrew[] = {{0xCA, 1, NONE, 0}, {0}};
static const Run iso7[] = {{0xA1, 2, 0x2018, 0}, {0xA4, 1, 0x20AC, 0}, {0xA5, 1, 0x20AF, 0}, {0xAA, 1, 0x37A, 0}, {0}}, iso8[] = {{0xAF, 1, 0xAF, 0}, {0xFD, 2, 0x200E, 0}, {0}};
static const Run ukrainian[] = {{0xAE, 1, 0x255D, 0}, {0xBE, 1, 0x256C, 0}, {0}}, roman[] = {{0xBD, 1, 0x3A9, 0}, {0xF0, 1, 0xF8FF, 0}, {0}};
static const Run pc[] = {TURNED, {0}}, pc_mu[] = {TURNED, MU, {0}}, pc852[] = {TURNED, {0xAA, 1, NONE, 0}, {0}};
static const Run pc869[] = {TURNED, {0x80, 6, NONE, 0}, {0x87, 1, NONE, 0}, {0x88, 1, 0x387, 0}, {0x93, 2, NONE, 0}, {0xEF, 1, 0xB4, 0}, {0}};
static const Run ascii[] = {{0x80, 0x80, NONE, 0}, {0}};
static const Run gb2312[] = {{0xA1A4, 1, 0x30FB, 0}, {0xA1AA, 1, 0x2015, 0}, {0xA3A7, 1, 0xB4, 0}, {0xFEE0, 10, 0x2170, 0}, {0xFEEA, 1, 0xFFE2, 0}, {0xFEEB, 1, 0xFFE4, 0}, {0xFEEC, 1, 0xFF07, 0}, {0xFEED, 1, 0x30FC, 0},
    {0xFEEE, 1, 0xF83D, 0}, {0xFEEF, 2, 0x309B, 0}, {0xFEF1, 2, 0x30FD, 0}, {0xFEF3, 1, 0x2010, 0}, {0xFEF4, 1, 0xF83E, 0}, {0xFEF5, 2, 0x3006, 0}, {0xFEF7, 1, 0x3012, 0}, {0xFEF8, 1, 0x3231, 0}, {0xFEF9, 1, 0x2121, 0},
    {0xFEFA, 1, 0x2025, 0}, {0xFEFB, 2, 0x309D, 0}, {0xFEFD, 1, 0x25BD, 0}, {0xFEFE, 1, 0x25BC, 0}, {0}};
static const Run euc_kr[] = {{0xA2E6, 2, NONE, 0}, {0}};
static const Run euc_jp[] = {{0x8EE0, 2, 0xA2, ONE_WAY}, {0x8EE2, 1, 0xAC, ONE_WAY}, {0xA237, 1, 0xFF5E, ONE_WAY}, {0xA243, 1, 0xA6, ONE_WAY}, {0xF321, 10, 0x2170, ONE_WAY}, {0xF32B, 10, 0x2160, ONE_WAY}, {0xF337, 1, 0x3231, ONE_WAY}, {0}};
static const Run gb18030[] = {{0x80, 1, NONE, 0}, {0xFF, 1, NONE, 0}, {0xA2E3, 1, 0x20AC, 0}, {0xA8BC, 1, 0x1E3F, 0}, {0xA8BF, 1, 0x1F9, 0}, {0xA989, 1, 0x303E, 0}, {0xA98A, 12, 0x2FF0, 0},
    {0xFE50, 1, 0x2E81, 0}, {0xFE54, 1, 0x2E84, 0}, {0xFE55, 1, 0x3473, 0}, {0xFE56, 1, 0x3447, 0}, {0xFE57, 1, 0x2E88, 0}, {0xFE58, 1, 0x2E8B, 0}, {0xFE5A, 1, 0x359E, 0}, {0xFE5B, 1, 0x361A, 0}, {0xFE5C, 1, 0x360E, 0},
    {0xFE5D, 1, 0x2E8C, 0}, {0xFE5E, 1, 0x2E97, 0}, {0xFE5F, 1, 0x396E, 0}, {0xFE60, 1, 0x3918, 0}, {0xFE62, 1, 0x39CF, 0}, {0xFE63, 1, 0x39DF, 0}, {0xFE64, 1, 0x3A73, 0}, {0xFE65, 1, 0x39D0, 0}, {0xFE68, 1, 0x3B4E, 0},
    {0xFE69, 1, 0x3C6E, 0}, {0xFE6A, 1, 0x3CE0, 0}, {0xFE6B, 1, 0x2EA7, 0}, {0xFE6E, 1, 0x2EAA, 0}, {0xFE6F, 1, 0x4056, 0}, {0xFE70, 1, 0x415F, 0}, {0xFE71, 1, 0x2EAE, 0}, {0xFE72, 1, 0x4337, 0}, {0xFE73, 1, 0x2EB3, 0},
    {0xFE74, 2, 0x2EB6, 0}, {0xFE77, 1, 0x43B1, 0}, {0xFE78, 1, 0x43AC, 0}, {0xFE79, 1, 0x2EBB, 0}, {0xFE7A, 1, 0x43DD, 0}, {0xFE7B, 1, 0x44D6, 0}, {0xFE7C, 1, 0x4661, 0}, {0xFE7D, 1, 0x464C, 0}, {0xFE80, 1, 0x4723, 0},
    {0xFE81, 1, 0x4729, 0}, {0xFE82, 1, 0x477C, 0}, {0xFE83, 1, 0x478D, 0}, {0xFE84, 1, 0x2ECA, 0}, {0xFE85, 1, 0x4947, 0}, {0xFE86, 1, 0x497A, 0}, {0xFE87, 1, 0x497D, 0}, {0xFE88, 2, 0x4982, 0}, {0xFE8A, 2, 0x4985, 0},
    {0xFE8C, 1, 0x499F, 0}, {0xFE8D, 1, 0x499B, 0}, {0xFE8E, 1, 0x49B7, 0}, {0xFE8F, 1, 0x49B6, 0}, {0xFE92, 1, 0x4CA3, 0}, {0xFE93, 3, 0x4C9F, 0}, {0xFE96, 1, 0x4C77, 0}, {0xFE97, 1, 0x4CA2, 0}, {0xFE98, 7, 0x4D13, 0},
    {0xFE9F, 1, 0x4DAE, 0}, {0}};

/* TWO：后一个字节 0x40～0x7E、0x80～0xFE；SJIS 到 0xFC；EUC 的 0xA1～0xFE */
enum { SINGLE, TWO, SJIS, EUC, EUC_JP, GB18030, UTF8, UTF16, UTF16LE, UTF16BE };
/* also：别的名字，空格隔开，已经去掉大小写、横线、数字前头的 0；真 Windows 2025 认的全在这里（`Icu/alias_*`，那边用 ucnv_getAlias 列的）。
 * 前面带 ! 的真 Windows 说「不只一种编码叫这个」（照样开这一种）；带 - 的问 IANA 的名字时答没有；带 * 的是 EUC-KR 也叫的，
 * 和 ! 一样，问 IANA 的名字时答的是 EUC-KR 的。
 * sub：换不出去时写的（两个字节的先写高的），low 不是 0 的话 U+0100 以下的写它；mark：换不进来的只有一个字节时写 U+001A，不写 U+FFFD */
typedef struct { const char *name, *mime, *iana, *also; uint8_t kind, max; uint16_t page; const Run *runs; uint16_t sub; uint8_t low, mark; } Encoding;
#define WIN(n, ibm, also, runs) {ibm, 0, "windows-" #n, "cp" #n " !windows" #n " " also, SINGLE, 1, n, runs, 0x1A, 0, 0}
#define ISO(n, name, iana, also, runs) {name, "ISO-8859-" #n, iana, "iso8859" #n " 8859" #n " " also, SINGLE, 1, 28590 + n, runs, 0x1A, 0, 0}
#define PC(n, name, mime, iana, also, runs) {name, mime, iana, "ibm" #n " cp" #n " " #n " " also, SINGLE, 1, n, runs, 0x7F, 0, 0}
static const Encoding encodings[] = {
    {"UTF-8", "UTF-8", "UTF-8", "ibm1208 ibm1209 ibm5304 ibm5305 ibm13496 ibm13497 ibm17592 ibm17593 windows65001 cp1208 xutf8j unicode11utf8 unicode20utf8", UTF8, 3, 0, 0, 0, 0, 0},
    {"UTF-16", "UTF-16", "UTF-16", "ucs2 iso10646ucs2 ibm1204 ibm1205 unicode csunicode", UTF16, 2, 0, 0, 0, 0, 0},
    {"UTF-16BE", "UTF-16BE", "UTF-16BE", "xutf16be unicodebigunmarked ibm1200 ibm1201 ibm13488 ibm13489 ibm17584 ibm17585 ibm21680 ibm21681 ibm25776 ibm25777 ibm29872 ibm29873 ibm61955 ibm61956 windows1201 cp1200 cp1201 utf16bigendian", UTF16BE, 2, 0, 0, 0, 0, 0},
    {"UTF-16LE", "UTF-16LE", "UTF-16LE", "xutf16le unicodelittleunmarked ibm1202 ibm1203 ibm13490 ibm13491 ibm17586 ibm17587 ibm21682 ibm21683 ibm25778 ibm25779 ibm29874 ibm29875 utf16littleendian windows1200", UTF16LE, 2, 0, 0, 0, 0, 0},
    {"ISO-8859-1", "ISO-8859-1", "ISO_8859-1:1987", "latin1 l1 ibm819 cp819 88591 csisolatin1 isoir100 iso88591:1987 819", SINGLE, 1, 28591, 0, 0x1A, 0, 0},
    {"US-ASCII", "US-ASCII", "ANSI_X3.4-1968", "ascii ansix3.41968 ansix3.41986 iso646.irv:1991 iso646.irv:1983 iso646us us csascii isoir6 cp367 ascii7 646 windows20127 ibm367", SINGLE, 1, 20127, ascii, 0x1A, 0, 0},
    {"gb18030", "GB18030", "gb18030", "ibm1392 windows54936", GB18030, 4, 936, gb18030, 0x1A, 0, 0},
    ISO(2, "ibm-912_P100-1995", "ISO_8859-2:1987", "latin2 l2 ibm912 iso88592:1987 csisolatin2 isoir101 cp912 912 windows28592", 0),
    ISO(3, "ibm-913_P100-2000", "ISO_8859-3:1988", "latin3 l3 ibm913 iso88593:1988 csisolatin3 isoir109 cp913 913 windows28593", 0),
    ISO(4, "ibm-914_P100-1995", "ISO_8859-4:1988", "latin4 l4 ibm914 csisolatin4 isoir110 iso88594:1988 cp914 914 windows28594", 0),
    ISO(5, "ibm-915_P100-1995", "ISO_8859-5:1988", "ibm915 cyrillic csisolatincyrillic isoir144 iso88595:1988 cp915 915 windows28595", 0),
    ISO(6, "ibm-1089_P100-1995", "ISO_8859-6:1987", "ibm1089 arabic csisolatinarabic isoir127 iso88596:1987 ecma114 asmo708 cp1089 1089 windows28596 iso88596i iso88596e xiso88596s", 0),
    ISO(7, "ibm-9005_X110-2007", "ISO_8859-7:1987", "ibm9005 greek greek8 elot928 ecma118 csisolatingreek isoir126 iso88597:1987 windows28597 suneugreek", iso7),
    ISO(8, "ibm-5012_P100-1999", "ISO_8859-8:1988", "ibm5012 hebrew csisolatinhebrew isoir138 iso88598:1988 iso88598i iso88598e windows28598 hebrew8", iso8),
    ISO(9, "ibm-920_P100-1995", "ISO_8859-9:1989", "latin5 l5 ibm920 csisolatin5 isoir148 iso88599:1989 cp920 920 windows28599 ecma128 turkish8 turkish", 0),
    ISO(13, "ibm-921_P100-1995", "ISO-8859-13", "ibm921 windows28603 cp921 921 xibm921", 0), ISO(15, "ibm-923_P100-1998", "ISO-8859-15", "latin9 l9 ibm923 latin0 csisolatin0 csisolatin9 iso885915fdis cp923 923 windows28605", 0),
    {"ibm-943_P15A-2003", "Shift_JIS", "Shift_JIS", "!shiftjis sjis !cp932 windows31j mskanji csshiftjis cswindows31j xsjis xmscp932 windows932 cp943c ibm943c ms932 pck ibm943vsubvpua xms932213 xjisautodetect", SJIS, 2, 932, japanese, 0xFCFC, 0, 1},
    {"euc-jp-2007", "EUC-JP", "Extended_UNIX_Code_Packed_Format_for_Japanese", "eucjp extendedunixcodepackedformatforjapanese cseucpkdfmtjapanese xeucjp eucjis ujis", EUC_JP, 3, 20932, euc_jp, 0xF4FE, 0, 1},
    {"windows-950-2000", "Big5", "Big5", "big5 csbig5 !windows950 xwindows950 xbig5 ms950", TWO, 2, 950, big5, 0x3F, 0, 0},
    {"windows-936-2000", 0, "GBK", "gbk cp936 !windows936 -xgbk ms936", TWO, 2, 936, gbk, 0x3F, 0, 0},
    {"ibm-1383_P110-1999", "GB2312", "GB2312", "gb2312 euccn ibm1383 csgb2312 cp1383 1383 ibmeuccn hp15cn ibm1383vpua", EUC, 2, 936, gb2312, 0xA1A1, 0x1A, 1},
    {"ibm-970_P110_P110-2006_U2", "EUC-KR", "EUC-KR", "euckr ibm970 windows51949 cseuckr ibmeuckr !5601 cp970 970 ibm970vpua xibm970", EUC, 2, 949, euc_kr, 0xAFFE, 0x1A, 1},
    {"windows-949-2000", "KSC_5601", "KS_C_5601-1987", "!windows949 *ksc56011987 *ksc5601 -windows9492000 !ksc56011989 !csksc56011987 !korean !isoir149 -ms949 -xksc5601", TWO, 2, 949, korean, 0x3F, 0, 0},
    {"windows-874-2000", 0, "TIS-620", "-windows874 !tis620 -windows8742000 -ms874 -xwindows874", SINGLE, 1, 874, thai, 0x3F, 0, 0},
    PC(437, "ibm-437_P100-1995", 0, "IBM437", "cspc8codepage437 windows437", pc_mu), PC(737, "ibm-737_P100-1997", 0, 0, "windows737 xibm737", pc), PC(775, "ibm-775_P100-1996", 0, "IBM775", "cspc775baltic windows775", pc),
    PC(850, "ibm-850_P100-1995", "IBM850", "IBM850", "cspc850multilingual windows850", pc), PC(852, "ibm-852_P100-1995", 0, "IBM852", "cspcp852 windows852", pc852),
    PC(855, "ibm-855_P100-1995", 0, "IBM855", "csibm855 cspcp855 windows855", pc),
    PC(857, "ibm-857_P100-1995", "IBM857", "IBM857", "csibm857 windows857", pc), PC(860, "ibm-860_P100-1995", "IBM860", "IBM860", "csibm860", pc_mu),
    PC(861, "ibm-861_P100-1995", "IBM861", "IBM861", "cpis csibm861 windows861", pc_mu),
    PC(862, "ibm-862_P100-1995", "IBM862", "IBM862", "cspc862latinhebrew dos862 windows862", pc_mu), PC(863, "ibm-863_P100-1995", "IBM863", "IBM863", "csibm863", pc_mu),
    PC(865, "ibm-865_P100-1995", "IBM865", "IBM865", "csibm865", pc_mu),
    PC(866, "ibm-866_P100-1995", "IBM866", "IBM866", "csibm866 windows866", pc), PC(869, "ibm-869_P100-1995", "IBM869", "IBM869", "cpgr csibm869 windows869", pc869),
    {"ibm-878_P100-1996", "KOI8-R", "KOI8-R", "koi8r ibm878 koi8 cskoi8r windows20866 cp878", SINGLE, 1, 20866, 0, 0x1A, 0, 0},
    {"ibm-1168_P100-2002", 0, "KOI8-U", "koi8u ibm1168 windows21866", SINGLE, 1, 21866, ukrainian, 0x1A, 0, 0},
    WIN(1250, "ibm-5346_P100-1998", "ibm5346", 0), WIN(1251, "ibm-5347_P100-1998", "ibm5347 ansi1251", 0), WIN(1252, "ibm-5348_P100-1997", "ibm5348", 0), WIN(1253, "ibm-5349_P100-1998", "ibm5349", greek),
    WIN(1254, "ibm-5350_P100-1998", "ibm5350", 0),
    WIN(1255, "ibm-9447_P100-2002", "ibm9447", hebrew), WIN(1256, "ibm-9448_X100-2005", "ibm9448 xwindows1256s", 0), WIN(1257, "ibm-9449_P100-2002", "ibm9449", 0), WIN(1258, "ibm-5354_P100-1998", "ibm5354", 0),
    {"macos-0_2-10.2", "macintosh", "macintosh", "macintosh xmacroman mac csmacintosh windows10000 macroman", SINGLE, 1, 10000, roman, 0x3F, 0, 0},
    {"ibm-37_P100-1995", 0, "IBM037", "ibm37 cp37 ebcdiccpus ebcdiccpca ebcdiccpwt ebcdiccpnl csibm37 37 cpibm37", SINGLE, 1, 37, 0, 0x3F, 0, 0},
};
enum { ENCODINGS = sizeof encodings / sizeof encodings[0] };

/* 一种编码的两张表，头一回开时建：in1 一个字节的，in2 两个字节的（头一个减 0x80；EUC-JP 的 8F xx yy 放在 xx、yy 去掉最高位那一格，
 * 代码页 20932 就这么摆），out 反过来（0 是没有） */
typedef struct { uint16_t in1[256], in2[128][256], out[0x10000]; } Table;
static Table *volatile tables[ENCODINGS];

static BOOL is_lead(const Encoding *n, int b)
{
    switch (n->kind) {
    case TWO: case GB18030: return b >= 0x81 && b <= 0xFE;
    case SJIS: return (b >= 0x81 && b <= 0x9F) || (b >= 0xE0 && b <= 0xFC);
    case EUC: return b >= 0xA1 && b <= 0xFE;
    case EUC_JP: return b == 0x8E || b == 0x8F || (b >= 0xA1 && b <= 0xFE);
    }
    return FALSE;
}

static uint16_t page_in(int page, int code)
{
    char b[2] = {(char)(code >> 8), (char)code}; WCHAR out[4]; int one = code < 0x100;
    return MultiByteToWideChar((UINT)page, MB_ERR_INVALID_CHARS, one ? b + 1 : b, one ? 1 : 2, out, 4) == 1 ? out[0] : NONE;
}

/* JIS X 0208 的第几行、第几格在代码页 932 里是哪两个字节 */
static int shifted(int row, int cell)
{
    return ((row >> 1) + (row < 62 ? 0x81 : 0xC1)) << 8 | (row & 1 ? cell + 0x9F : cell + 0x40 + (cell >= 63));
}

static uint16_t *cell(Table *t, int code) { return code < 0x100 ? &t->in1[code] : &t->in2[(code >> 8) - 0x80][code & 0xFF]; }

static void fill(const Encoding *n, Table *t)
{
    int lead, trail, code, i, user = 0xE000; const Run *r;
    memset(t->in1, 0xFF, sizeof t->in1); memset(t->in2, 0xFF, sizeof t->in2); memset(t->out, 0, sizeof t->out);
    for (code = 0; code < 0x100; code++) {
        if (is_lead(n, code) || (n->kind == SJIS && (code == 0xA0 || code >= 0xFD))) continue;
        /* EUC 的 0x80～0x9F 是 C1 控制字，头一个字节要用的 8E、8F 除外；A0、FF 没有 */
        if ((n->kind == EUC || n->kind == EUC_JP) && code >= 0x80) { if (code < 0xA0 && code != 0x8E && code != 0x8F) t->in1[code] = (uint16_t)code; continue; }
        t->in1[code] = page_in(n->kind == EUC_JP ? 932 : n->page, code);
    }
    if (n->max > 1) for (lead = 0x81; lead <= 0xFE; lead++) for (trail = 0; trail < 0x100; trail++) {
        code = lead << 8 | trail;
        if (n->kind == EUC_JP) {
            if (lead == 0x8E) t->in2[lead - 0x80][trail] = trail >= 0xA1 && trail <= 0xDF ? (uint16_t)(0xFF61 + trail - 0xA1) : NONE;
            else if (lead >= 0xA1 && trail >= 0xA1 && trail <= 0xFE) t->in2[lead - 0x80][trail] = page_in(932, shifted(lead - 0xA1, trail - 0xA1));
            else if (lead >= 0xA1 && lead <= 0xEE && trail >= 0x21 && trail <= 0x7E) t->in2[lead - 0x80][trail] = page_in(20932, code);
        } else if (is_lead(n, lead) && trail >= (n->kind == EUC ? 0xA1 : 0x40) && trail != 0x7F && trail <= 0xFE)
            t->in2[lead - 0x80][trail] = page_in(n->page, code);
    }
    /* GB2312 没定的格子照次序排在自用区里（真 Windows 的 `Icu/to2_gb2312`：A2A1 是 E000、AAA1 是 E0A4），最后那几格另有（Run 里的 FEE0 起） */
    if (n->runs == gb2312) for (lead = 0xA1; lead <= 0xFE; lead++) for (trail = 0xA1; trail <= 0xFE; trail++) {
        int row = lead - 0xA0, at = trail - 0xA0, known = row == 1 || (row == 2 && ((at >= 17 && at <= 66) || (at >= 69 && at <= 78) || (at >= 81 && at <= 92))) || row == 3 || (row == 4 && at <= 83) || (row == 5 && at <= 86)
            || (row == 6 && (at <= 24 || (at >= 33 && at <= 56))) || (row == 7 && (at <= 33 || (at >= 49 && at <= 81))) || (row == 8 && (at <= 26 || (at >= 37 && at <= 73))) || (row == 9 && at >= 4 && at <= 79)
            || (row >= 16 && row <= 87 && !(row == 55 && at >= 90));
        if (!known) t->in2[lead - 0x80][trail] = (uint16_t)user++;
    }
    for (r = n->runs; r && r->count; r++) for (i = 0; r->way != OUT_ONLY && i < r->count; i++) *cell(t, r->code + i) = r->to == NONE ? NONE : (uint16_t)(r->to + i);
    /* 反过来的：先照代码页挑的（一个字有两格时它挑哪格），换回来还是这个字才算；再补上它没有的 */
    for (i = 1; i < 0x10000; i++) {
        WCHAR u = (WCHAR)i; char b[4]; BOOL used = FALSE; int k;
        if ((i >= 0xD800 && i < 0xE000) || (n->kind == EUC_JP && i >= 0x80)) continue;
        k = WideCharToMultiByte(n->page, WC_NO_BEST_FIT_CHARS, &u, 1, b, 4, NULL, &used);
        if (!k || used || k > 2) continue;
        code = k == 1 ? (uint8_t)b[0] : (uint8_t)b[0] << 8 | (uint8_t)b[1];
        if ((code < 0x100 || code >= 0x8000) && *cell(t, code) == u) t->out[i] = (uint16_t)code;
    }
    for (r = n->runs; r && r->count; r++) for (i = 0; r->way != ONE_WAY && r->to != NONE && i < r->count; i++) t->out[r->to + i] = (uint16_t)(r->code + i);
#define FREE(u) ((u) != NONE && !t->out[u])
    for (code = 0x80; code < 0x100; code++) if (FREE(t->in1[code])) t->out[t->in1[code]] = (uint16_t)code;
    if (n->max > 1) for (i = 0; i < 2; i++) for (code = 0x8000; code < 0xFF00; code++) {
        /* EUC-JP 先用两个字节的（i 是 0），没有的才用三个字节的 */
        uint16_t u = *cell(t, code); if (n->kind == EUC_JP && ((code & 0x80) == 0) != i) continue;
        for (r = n->runs; r && r->count && !(r->way == ONE_WAY && code >= r->code && code < r->code + r->count); r++) {}
        if ((!r || !r->count) && FREE(u)) t->out[u] = (uint16_t)code;
    }
#undef FREE
}

static const Table *table_of(const Encoding *n)
{
    int i = (int)(n - encodings); Table *t = tables[i], *old;
    if (t || n->kind >= UTF8) return t;
    if (!(t = malloc(sizeof *t))) return NULL;
    fill(n, t);
    old = InterlockedCompareExchangePointer((void *volatile *)&tables[i], t, NULL);
    if (!old) return t;
    free(t); return old;
}

/* GB18030 四个字节的（GB 18030-2005 的定义）：BMP 的从 81308130 起，把一、两个字节没有的字挨个排下去；别的面从 90308130 起。
 * U+E7C7 例外，占的是 U+1E3F 的位置（真 Windows 的 `Icu/from_gb18030`）。four[n] 是第 n 个排的是哪个字 */
enum { FOUR = 39420, ABOVE = 189000 };
static uint16_t *volatile four;
static const uint16_t *four_of(const Table *t)
{
    uint16_t *f = four; int i, k = 0;
    if (f) return f;
    if (!(f = malloc((FOUR + 1) * sizeof *f))) return NULL;
    for (i = 0x80; i < 0x10000 && k < FOUR; i++) { if (i >= 0xD800 && i < 0xE000) continue; if (i == 0x1E3F) { f[k++] = 0xE7C7; continue; } if (i != 0xE7C7 && !t->out[i]) f[k++] = (uint16_t)i; }
    while (k <= FOUR) f[k++] = NONE;
    if (InterlockedCompareExchangePointer((void *volatile *)&four, f, NULL)) { free(f); return four; }
    return f;
}

struct Converter {
    const Encoding *of; const Table *table; const uint16_t *four;
    ToCall to; FromCall from; const void *to_context, *from_context;
    uint8_t in[8]; int in_count;       /* 还没凑成一个字的字节 */
    WCHAR high;                        /* 还没等到后一半的前一半 */
    WCHAR over_in[64]; int over_in_count; char over_out[128]; int over_out_count; /* 目标放不下的，下回先给 */
    int8_t order, begun;               /* UTF-16：1 是低字节在前，2 是高字节在前，0 还没定；写过 BOM 没有 */
    int8_t failed_one, failed_low;     /* 现在交给回调的：是不是只有一个字节、是不是 U+0100 以下 */
};

/* ---- 名字 ---- */

/* 大小写、横线、下划线、空格不算，数字前头的 0 不算（ucnv.h：「The comparison ignores case, dashes…」） */
static void plain(const char *from, char *to, size_t room)
{
    size_t n = 0; int digit = 0;
    for (; *from && *from != ',' && n + 1 < room; from++) {
        char c = *from;
        if (c == '-' || c == '_' || c == ' ') { digit = 0; continue; }
        if (c >= 'A' && c <= 'Z') c = (char)(c + 32);
        if (c == '0' && !digit && from[1] >= '0' && from[1] <= '9') continue;
        digit = c >= '0' && c <= '9'; to[n++] = c;
    }
    to[n] = 0;
}

/* 名字是哪种编码；*mark 是名字前面的记号（!、-、*，没有是 0）。正名自己也带记号的写在 also 里，所以先看 also */
static const Encoding *named(const char *name, char *mark)
{
    char want[64], have[64]; int i;
    plain(name, want, sizeof want); *mark = 0;
    if (!want[0]) return NULL;
    for (i = 0; i < ENCODINGS; i++) {
        const char *p = encodings[i].also; size_t n = strlen(want);
        while (*p) {
            const char *end = strchr(p, ' '); size_t k = end ? (size_t)(end - p) : strlen(p); char m = *p == '!' || *p == '-' || *p == '*' ? *p : 0;
            if (m) { p++; k--; }
            if (k == n && !memcmp(p, want, n)) { *mark = m; return &encodings[i]; }
            p += k; while (*p == ' ') p++;
        }
        plain(encodings[i].name, have, sizeof have);
        if (!strcmp(have, want)) return &encodings[i];
    }
    return NULL;
}

API Converter *ucnv_open(const char *name, int *e)
{
    const Encoding *n = NULL; Converter *c; char mark = 0;
    if (!e || *e > 0) return NULL;
    if (name && !name[0]) { *e = ILLEGAL_ARGUMENT; return NULL; }
    if (name) n = named(name, &mark);
    else { /* 没给名字的和「windows-<系统语言的代码页>」开的一样，不看程序自己声明的活动代码页（GetACP），也不说「不只一种」（`Icu/default_acp_*`） */
        DWORD page = 0; char windows[24] = "windows-";
        if (GetLocaleInfoEx(LOCALE_NAME_SYSTEM_DEFAULT, LOCALE_IDEFAULTANSICODEPAGE | LOCALE_RETURN_NUMBER, (WCHAR *)&page, sizeof page / sizeof(WCHAR))) { _ultoa(page, windows + 8, 10); n = named(windows, &mark); }
        mark = 0; if (!n) n = &encodings[0];
    }
    if (!n || (n->kind < UTF8 && !IsValidCodePage(n->page))) { *e = FILE_ACCESS; return NULL; }
    if (!(c = calloc(1, sizeof *c))) { *e = NO_MEMORY; return NULL; }
    c->of = n; c->table = table_of(n); c->to = UCNV_TO_U_CALLBACK_SUBSTITUTE; c->from = UCNV_FROM_U_CALLBACK_SUBSTITUTE;
    if (n->kind == GB18030 && c->table) c->four = four_of(c->table);
    if (n->kind < UTF8 && (!c->table || (n->kind == GB18030 && !c->four))) { free(c); *e = NO_MEMORY; return NULL; }
    if (mark == '!' || mark == '*') *e = AMBIGUOUS;
    return c;
}

/* 重置、关掉时，换过的回调各收到一次：没有单位、长度 0、flush 是 1（真 Windows 的 `Icu/life_reset`、`life_close`） */
static void tell(Converter *c, int reason)
{
    ToArgs t = {sizeof t, 1, c, 0, 0, 0, 0, 0}; FromArgs f = {sizeof f, 1, c, 0, 0, 0, 0, 0}; int e = OK;
    if (c->to != UCNV_TO_U_CALLBACK_SUBSTITUTE) c->to(c->to_context, &t, NULL, 0, reason, &e);
    e = OK;
    if (c->from != UCNV_FROM_U_CALLBACK_SUBSTITUTE) c->from(c->from_context, &f, NULL, 0, 0, reason, &e);
}
static void forget_in(Converter *c) { c->in_count = 0; c->order = 0; }
static void forget_out(Converter *c) { c->high = 0; c->begun = 0; }
API void ucnv_close(Converter *c) { if (c) { tell(c, CLOSED); free(c); } }
API void ucnv_reset(Converter *c) { if (c) { tell(c, RESET); forget_in(c); forget_out(c); c->over_in_count = c->over_out_count = 0; } }
API int8_t ucnv_getMaxCharSize(const Converter *c) { return (int8_t)c->of->max; }
API const char *ucnv_getName(const Converter *c, int *e) { if (!e || *e > 0) return NULL; if (!c) { *e = ILLEGAL_ARGUMENT; return NULL; } return c->of->name; }
API int32_t ucnv_countAvailable(void) { return ENCODINGS; }
API const char *ucnv_getAvailableName(int32_t i) { return i >= 0 && i < ENCODINGS ? encodings[i].name : NULL; }
API const char *ucnv_getStandardName(const char *name, const char *standard, int *e)
{
    const Encoding *n; char mark;
    if (!e || *e > 0) return NULL;
    if (!name || !standard) { *e = ILLEGAL_ARGUMENT; return NULL; }
    if (!(n = named(name, &mark))) return NULL;
    if (mark == '!' || mark == '*') *e = AMBIGUOUS;
    return !_stricmp(standard, "MIME") ? n->mime : _stricmp(standard, "IANA") || mark == '-' ? NULL : mark == '*' ? "EUC-KR" : n->iana;
}
API void ucnv_getToUCallBack(const Converter *c, ToCall *call, const void **context) { *call = c->to; *context = c->to_context; }
API void ucnv_getFromUCallBack(const Converter *c, FromCall *call, const void **context) { *call = c->from; *context = c->from_context; }
API void ucnv_setToUCallBack(Converter *c, ToCall call, const void *context, ToCall *old, const void **old_context, int *e)
{
    if (!e || *e > 0) return;
    if (old) *old = c->to;
    if (old_context) *old_context = c->to_context;
    c->to = call; c->to_context = context;
}
API void ucnv_setFromUCallBack(Converter *c, FromCall call, const void *context, FromCall *old, const void **old_context, int *e)
{
    if (!e || *e > 0) return;
    if (old) *old = c->from;
    if (old_context) *old_context = c->from_context;
    c->from = call; c->from_context = context;
}
API int32_t ucnv_toUCountPending(const Converter *c, int *e) { if (!e || *e > 0) return -1; if (!c) { *e = ILLEGAL_ARGUMENT; return -1; } return c->in_count; }
API int32_t ucnv_fromUCountPending(const Converter *c, int *e) { if (!e || *e > 0) return -1; if (!c) { *e = ILLEGAL_ARGUMENT; return -1; } return c->high != 0; }

/* ---- 字节换成 UTF-16 ---- */

/* 开头那个字：length 是用掉几个字节（0 是还不够），fault 是 -1 换出 point，不然是缘由 */
typedef struct { int length, fault; uint32_t point; } Found;
static Found found(int length, uint32_t point) { Found f = {length, -1, point}; return f; }
static Found fault(int length, int reason) { Found f = {length, reason, 0}; return f; }
static const Found MORE = {0, -1, 0};

/* UTF-8（Unicode 标准表 3-7「Well-Formed UTF-8 Byte Sequences」）：坏的只吃到还合法的前几个（`Icu/bad_utf-8`） */
static Found utf8(const uint8_t *b, int n)
{
    int need = b[0] < 0x80 ? 1 : b[0] >= 0xC2 && b[0] <= 0xDF ? 2 : (b[0] & 0xF0) == 0xE0 ? 3 : b[0] >= 0xF0 && b[0] <= 0xF4 ? 4 : 0, i; uint32_t p;
    if (need <= 1) return need ? found(1, b[0]) : fault(1, ILLEGAL);
    p = b[0] & (0xFF >> (need + 1));
    for (i = 1; i < need; i++) {
        int low = 0x80, high = 0xBF;
        if (i >= n) return MORE;
        if (i == 1) { if (b[0] == 0xE0) low = 0xA0; if (b[0] == 0xED) high = 0x9F; if (b[0] == 0xF0) low = 0x90; if (b[0] == 0xF4) high = 0x8F; }
        if (b[i] < low || b[i] > high) return fault(i, ILLEGAL);
        p = p << 6 | (b[i] & 0x3F);
    }
    return found(need, p);
}

static Found utf16(Converter *c, const uint8_t *b, int n)
{
    int kind = c->of->kind, little; uint32_t u, v;
    if (n < 2) return MORE;
    if (kind == UTF16 && !c->order) { /* 开头的 BOM 定次序，没有 BOM 的当高字节在前（`Icu/u16_*`）；写出去的才照本机 */
        int bom = b[0] == 0xFF && b[1] == 0xFE ? 1 : b[0] == 0xFE && b[1] == 0xFF ? 2 : 0;
        c->order = (int8_t)(bom ? bom : 2);
        if (bom) return found(2, 0xFFFFFFFF);
    }
    little = kind == UTF16LE || (kind == UTF16 && c->order == 1);
#define UNIT(at) (little ? (uint32_t)b[at] | (uint32_t)b[(at) + 1] << 8 : (uint32_t)b[at] << 8 | (uint32_t)b[(at) + 1])
    u = UNIT(0);
    if (u < 0xD800 || u > 0xDFFF) return found(2, u);
    if (u >= 0xDC00) return fault(2, ILLEGAL);
    if (n < 4) return MORE;
    v = UNIT(2);
#undef UNIT
    return v >= 0xDC00 && v <= 0xDFFF ? found(4, 0x10000 + ((u - 0xD800) << 10) + (v - 0xDC00)) : fault(2, ILLEGAL);
}

static Found found_in(int length, uint16_t u) { return u == NONE ? fault(length, UNASSIGNED) : found(length, u); }

static Found decode(Converter *c, const uint8_t *b, int n)
{
    const Encoding *of = c->of; const Table *t = c->table;
    if (of->kind == UTF8) return utf8(b, n);
    if (of->kind >= UTF16) return utf16(c, b, n);
    if (!is_lead(of, b[0])) {
        /* 没有的字节：ASCII、EUC 的 A0、FF 和 GB18030 的 80、FF 算不合法，别的算没有这个字（`Icu/bad_*`） */
        if (t->in1[b[0]] != NONE) return found(1, t->in1[b[0]]);
        return fault(1, of->runs == ascii || of->kind == GB18030 || ((of->kind == EUC || of->kind == EUC_JP) && b[0] >= 0xA0) ? ILLEGAL : UNASSIGNED);
    }
    if (n < 2) return MORE;
    if (of->kind == EUC || of->kind == EUC_JP) {
        if (b[1] < 0xA0 || (b[0] == 0x8E && b[1] >= 0xE5 && b[1] != 0xFF)) return fault(1, ILLEGAL);
        if (b[0] == 0x8F && of->kind == EUC_JP) {
            if (b[1] == 0xA0 || b[1] == 0xFF) return fault(2, ILLEGAL);
            if (n < 3) return MORE;
            if (b[2] < 0xA0) return fault(2, ILLEGAL);
            return b[2] == 0xA0 || b[2] == 0xFF ? fault(3, ILLEGAL) : found_in(3, t->in2[b[1] - 0x80][b[2] & 0x7F]);
        }
        if (b[1] == 0xA0 || b[1] == 0xFF) return fault(2, ILLEGAL);
    } else if (of->kind == GB18030 && b[1] >= 0x30 && b[1] <= 0x39) {
        int32_t at;
        if (n < 3) return MORE;
        if (b[2] < 0x81 || b[2] > 0xFE) return fault(1, ILLEGAL);
        if (n < 4) return MORE;
        if (b[3] < 0x30 || b[3] > 0x39) return fault(1, ILLEGAL);
        at = (((b[0] - 0x81) * 10 + b[1] - 0x30) * 126 + b[2] - 0x81) * 10 + b[3] - 0x30;
        if (at < FOUR) return found_in(4, c->four[at]);
        return at >= ABOVE && at < ABOVE + 0x100000 ? found(4, (uint32_t)(0x10000 + at - ABOVE)) : fault(4, UNASSIGNED);
    } else if (b[1] < 0x40 || b[1] == 0x7F || b[1] > (of->kind == SJIS ? 0xFC : 0xFE)) return fault(of->kind == GB18030 && b[1] == 0xFF ? 2 : 1, ILLEGAL);
    return found_in(2, t->in2[b[0] - 0x80][b[1]]);
}

/* 放进目标，放不下的留到下回、错误 15；offset 写进 offsets */
static void put_in(Converter *c, ToArgs *a, const WCHAR *u, int n, int32_t offset, int *e)
{
    int i;
    for (i = 0; i < n; i++) {
        if (a->target < a->targetLimit && !c->over_in_count) { *a->target++ = u[i]; if (a->offsets) *a->offsets++ = offset; }
        else { if (c->over_in_count < (int)(sizeof c->over_in / sizeof c->over_in[0])) c->over_in[c->over_in_count++] = u[i]; *e = OVERFLOW_ERROR; }
    }
}
API void ucnv_cbToUWriteUChars(ToArgs *a, const WCHAR *u, int32_t n, int32_t offset, int *e) { if (e && *e <= 0) put_in(a->converter, a, u, n, offset, e); }

API void UCNV_TO_U_CALLBACK_SUBSTITUTE(const void *context, ToArgs *a, const char *units, int32_t length, int reason, int *e)
{
    WCHAR u = a->converter && a->converter->of->mark && a->converter->failed_one ? 0x1A : 0xFFFD;
    (void)units; (void)length;
    /* ucnv_err.h：给了 "i" 的只换没有的字，不合法的照样停 */
    if (reason > IRREGULAR || (context && *(const char *)context == 'i' && reason != UNASSIGNED)) return;
    *e = OK; ucnv_cbToUWriteUChars(a, &u, 1, 0, e);
}

API void ucnv_toUnicode(Converter *c, WCHAR **target, const WCHAR *limit, const char **source, const char *end, int32_t *offsets, int8_t flush, int *e)
{
    ToArgs a = {sizeof a, flush, c, 0, end, 0, limit, offsets}; const char *begin; int i;
    if (!e || *e > 0) return;
    /* *source 和 end 都是 NULL 的是空串（空的 std::string_view 就是），留着的半个字照样收尾（`Icu/null_*`） */
    if (!c || !target || !source || (!*source && end) || end < *source || limit < *target) { *e = ILLEGAL_ARGUMENT; return; }
    a.source = begin = *source; a.target = *target;
    for (i = 0; i < c->over_in_count && a.target < limit; i++) { *a.target++ = c->over_in[i]; if (a.offsets) *a.offsets++ = -1; }
    memmove(c->over_in, c->over_in + i, (size_t)(c->over_in_count - i) * sizeof(WCHAR)); c->over_in_count -= i;
    if (c->over_in_count) *e = OVERFLOW_ERROR;
    while (*e <= 0) {
        uint8_t b[12]; int n = c->in_count, held = n, truncated; int32_t at; Found f; WCHAR u[2]; int32_t *mark;
        if (a.source >= end && !(flush && held)) break;
        if (a.target >= limit) { *e = OVERFLOW_ERROR; break; }
        memcpy(b, c->in, (size_t)n); while (n < 4 && a.source + (n - held) < end) { b[n] = (uint8_t)a.source[n - held]; n++; }
        f = decode(c, b, n); truncated = !f.length && flush && a.source + (n - held) >= end; at = held ? -1 : (int32_t)(a.source - begin);
        if (!f.length && !truncated) { memcpy(c->in, b, (size_t)n); c->in_count = n; a.source += n - held; continue; }
        if (truncated) f = fault(n, ILLEGAL);
        if (f.length >= held) { a.source += f.length - held; c->in_count = 0; }
        else { memmove(c->in, c->in + f.length, (size_t)(held - f.length)); c->in_count = held - f.length; }
        if (f.fault < 0) {
            if (f.point == 0xFFFFFFFF) continue; /* BOM */
            if (f.point < 0x10000) { u[0] = (WCHAR)f.point; put_in(c, &a, u, 1, at, e); }
            else { u[0] = (WCHAR)(0xD7C0 + (f.point >> 10)); u[1] = (WCHAR)(0xDC00 | (f.point & 0x3FF)); put_in(c, &a, u, 2, at, e); }
            continue;
        }
        c->failed_one = f.length == 1; mark = a.offsets;
        *e = truncated ? TRUNCATED_CHAR : f.fault == UNASSIGNED ? INVALID_CHAR : ILLEGAL_CHAR;
        c->to(c->to_context, &a, (const char *)b, f.length, f.fault, e);
        for (; mark && mark < a.offsets; mark++) *mark = at < 0 ? -1 : *mark + at;
    }
    if (flush && *e <= 0 && a.source >= end) forget_in(c);
    *source = a.source; *target = a.target;
}

/* ---- UTF-16 换成字节 ---- */

/* 这个字的字节，答几个；0 是没有 */
static int encode(Converter *c, uint32_t p, char *b)
{
    const Encoding *of = c->of; int n = 0, k; uint32_t v;
    if (of->kind == UTF8) {
        if (p < 0x80) { b[0] = (char)p; return 1; }
        k = p < 0x800 ? 2 : p < 0x10000 ? 3 : 4; for (n = k - 1; n; n--) { b[n] = (char)(0x80 | (p & 0x3F)); p >>= 6; } b[0] = (char)((0xF00 >> k) | p); return k;
    }
    if (of->kind >= UTF16) {
        uint32_t w[3]; int count = 0, i;
        if (of->kind == UTF16 && !c->begun) w[count++] = 0xFEFF; /* 照本机的次序，开头写 BOM（`Icu/from_utf16`） */
        c->begun = 1;
        if (p < 0x10000) w[count++] = p; else { w[count++] = 0xD7C0 + (p >> 10); w[count++] = 0xDC00 | (p & 0x3FF); }
        for (i = 0; i < count; i++) { b[n++] = (char)(of->kind == UTF16BE ? w[i] >> 8 : w[i]); b[n++] = (char)(of->kind == UTF16BE ? w[i] : w[i] >> 8); }
        return n;
    }
    if (!p) { b[0] = 0; return 1; }
    v = p < 0x10000 ? c->table->out[p] : 0;
    if (of->kind == EUC_JP && v >= 0x8000 && !(v & 0x80)) { b[0] = (char)0x8F; b[1] = (char)(v >> 8); b[2] = (char)(v | 0x80); return 3; }
    if (v >= 0x100) { b[0] = (char)(v >> 8); b[1] = (char)v; return 2; }
    if (v) { b[0] = (char)v; return 1; }
    if (of->kind != GB18030) return 0;
    if (p >= 0x10000) v = ABOVE + p - 0x10000;
    else if (p == 0xE7C7) { for (v = 0; v < FOUR && c->four[v] != 0xE7C7; v++) {} } /* 只有它不在次序里 */
    else { uint32_t low = 0, high = FOUR; while (low < high) { uint32_t mid = (low + high) / 2, have = c->four[mid] == 0xE7C7 ? 0x1E3F : c->four[mid]; if (have < p) low = mid + 1; else high = mid; } v = low; }
    b[3] = (char)(0x30 + v % 10); v /= 10; b[2] = (char)(0x81 + v % 126); v /= 126; b[1] = (char)(0x30 + v % 10); b[0] = (char)(0x81 + v / 10);
    return 4;
}

static void put_out(Converter *c, FromArgs *a, const char *b, int n, int32_t offset, int *e)
{
    int i;
    for (i = 0; i < n; i++) {
        if (a->target < a->targetLimit && !c->over_out_count) { *a->target++ = b[i]; if (a->offsets) *a->offsets++ = offset; }
        else { if (c->over_out_count < (int)sizeof c->over_out) c->over_out[c->over_out_count++] = b[i]; *e = OVERFLOW_ERROR; }
    }
}
/* 替换字：没有的 U+0100 以下的有的编码另写一个 */
static void put_sub(Converter *c, FromArgs *a, int32_t offset, int *e)
{
    uint16_t sub = c->of->low && c->failed_low ? c->of->low : c->of->sub; char b[8]; int n = c->of->kind >= UTF8 ? encode(c, 0xFFFD, b) : 0;
    if (!n) { if (sub > 0xFF) b[n++] = (char)(sub >> 8); b[n++] = (char)sub; }
    put_out(c, a, b, n, offset, e);
}

/* 从 *u 起取一个字：答用掉几个（0 是还差后一半），配不上的 *point 是那一个代理 */
static int take(const WCHAR *u, const WCHAR *end, uint32_t *point, int *bad)
{
    *bad = 0; *point = u[0];
    if (u[0] < 0xD800 || u[0] > 0xDFFF) return 1;
    if (u[0] < 0xDC00) { if (u + 1 >= end) return 0; if (u[1] >= 0xDC00 && u[1] <= 0xDFFF) { *point = 0x10000 + ((uint32_t)(u[0] - 0xD800) << 10) + (u[1] - 0xDC00); return 2; } }
    *bad = 1; return 1;
}

API void ucnv_cbFromUWriteUChars(FromArgs *a, const WCHAR **source, const WCHAR *end, int32_t offset, int *e)
{
    if (!e || *e > 0) return;
    while (*source < end && *e <= 0) {
        uint32_t p; int bad, n = take(*source, end, &p, &bad), k; char b[8];
        *source += n ? n : 1; k = n && !bad ? encode(a->converter, p, b) : 0;
        if (k) put_out(a->converter, a, b, k, offset, e); else put_sub(a->converter, a, offset, e);
    }
}

/* Unicode 标准的 Default_Ignorable_Code_Point：没有的时候什么也不写（ucnv_err.h：「Default ignorable code points are silently ignored」，
 * 真 Windows 的 `Icu/sub_high_*` 里 200B、FE0F、AD 都没有了） */
static BOOL ignorable(int32_t p)
{
    static const struct { int32_t from, last; } list[] = {{0xAD, 0xAD}, {0x34F, 0x34F}, {0x61C, 0x61C}, {0x115F, 0x1160}, {0x17B4, 0x17B5}, {0x180B, 0x180F}, {0x200B, 0x200F}, {0x202A, 0x202E}, {0x2060, 0x206F}, {0x3164, 0x3164},
        {0xFE00, 0xFE0F}, {0xFEFF, 0xFEFF}, {0xFFA0, 0xFFA0}, {0xFFF0, 0xFFF8}, {0x1BCA0, 0x1BCA3}, {0x1D173, 0x1D17A}, {0xE0000, 0xE0FFF}};
    size_t i; for (i = 0; i < sizeof list / sizeof list[0]; i++) if (p >= list[i].from && p <= list[i].last) return TRUE;
    return FALSE;
}

API void UCNV_FROM_U_CALLBACK_SUBSTITUTE(const void *context, FromArgs *a, const WCHAR *units, int32_t length, int32_t point, int reason, int *e)
{
    (void)units; (void)length;
    if (reason > IRREGULAR) return;
    if (reason == UNASSIGNED && ignorable(point)) { *e = OK; return; }
    if (context && *(const char *)context == 'i' && reason != UNASSIGNED) return;
    *e = OK; put_sub(a->converter, a, 0, e);
}

API void ucnv_fromUnicode(Converter *c, char **target, const char *limit, const WCHAR **source, const WCHAR *end, int32_t *offsets, int8_t flush, int *e)
{
    FromArgs a = {sizeof a, flush, c, 0, end, 0, limit, offsets}; const WCHAR *begin; int i;
    if (!e || *e > 0) return;
    if (!c || !target || !source || (!*source && end) || end < *source || limit < *target) { *e = ILLEGAL_ARGUMENT; return; }
    a.source = begin = *source; a.target = *target;
    for (i = 0; i < c->over_out_count && a.target < limit; i++) { *a.target++ = c->over_out[i]; if (a.offsets) *a.offsets++ = -1; }
    memmove(c->over_out, c->over_out + i, (size_t)(c->over_out_count - i)); c->over_out_count -= i;
    if (c->over_out_count) *e = OVERFLOW_ERROR;
    while (*e <= 0) {
        WCHAR u[2]; uint32_t p; int held = c->high != 0, n = held, used, bad, k, truncated = 0; int32_t at = held ? -1 : (int32_t)(a.source - begin); char b[8]; int32_t *mark;
        if (a.source >= end && !(flush && held)) break;
        if (a.target >= limit) { *e = OVERFLOW_ERROR; break; }
        u[0] = c->high; while (n < 2 && a.source + (n - held) < end) { u[n] = a.source[n - held]; n++; }
        used = take(u, u + n, &p, &bad);
        if (!used) {
            if (!flush) { c->high = u[0]; a.source = end; continue; }
            used = bad = truncated = 1;
        }
        a.source += used - held; c->high = 0;
        if (!bad && (k = encode(c, p, b))) { put_out(c, &a, b, k, at, e); continue; }
        c->failed_low = p < 0x100; mark = a.offsets;
        *e = truncated ? TRUNCATED_CHAR : bad ? ILLEGAL_CHAR : INVALID_CHAR;
        c->from(c->from_context, &a, u, used, (int32_t)p, bad ? ILLEGAL : UNASSIGNED, e);
        for (; mark && mark < a.offsets; mark++) *mark = at < 0 ? -1 : *mark + at;
    }
    if (flush && *e <= 0 && a.source >= end) forget_out(c);
    *source = a.source; *target = a.target;
}
