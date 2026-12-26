/* SPDX-License-Identifier: MIT
 * 系统自带的 icu.dll 各样答什么：大小写、域名、排序、断词、日期、数字、规整、语言名、时区、换编码。
 * 数据的版本不一样（真 Windows 2025 是 72.1），所以只挑这几年没改过的问 */
#include <stdio.h>
#include <windows.h>
typedef WCHAR U; typedef int E; static HMODULE m;
#define F(r, n, ...) typedef r(__cdecl *n##_t) __VA_ARGS__; n##_t n = (n##_t)(void *)GetProcAddress(m, #n); if (!n) { printf("没有 " #n "\n"); return 1; }
static void say(const char *what, const U *s, int n, E e) { char t[600]; int k = n > 0 ? WideCharToMultiByte(CP_UTF8, 0, s, n, t, sizeof t - 1, 0, 0) : 0; t[k] = 0; printf("%s：%s（%d，错误 %d）\n", what, t, n, e); }
int main(void) {
    setvbuf(stdout, 0, _IONBF, 0); SetConsoleOutputCP(65001); m = LoadLibraryA("icu.dll"); if (!m) { printf("没有 icu.dll\n"); return 1; }
    U b[300]; E e; int n;
    F(int, u_strToLower, (U *, int, const U *, int, const char *, E *)) F(int, u_strToUpper, (U *, int, const U *, int, const char *, E *))
    e = 0; n = u_strToLower(b, 300, L"IİΣΑΣ ÀÉ", -1, "", &e); say("小写", b, n, e); e = 0; n = u_strToLower(b, 300, L"IİSTANBUL", -1, "tr", &e); say("小写 土耳其", b, n, e); e = 0; n = u_strToUpper(b, 300, L"straße ŉ ﬁ", -1, "de", &e); say("大写", b, n, e);
    e = 0; n = u_strToUpper(b, 3, L"abcdef", -1, "", &e); printf("放不下 %d 错误 %d\n", n, e);
    typedef struct { short size; char trans, r3; int err; int a, b; } Info; F(void *, uidna_openUTS46, (unsigned, E *)) F(int, uidna_nameToASCII, (void *, const U *, int, U *, int, Info *, E *)) F(int, uidna_nameToUnicode, (void *, const U *, int, U *, int, Info *, E *)) F(void, uidna_close, (void *))
    const U *host[] = { L"bücher.de", L"faß.de", L"例え.テスト", L"中国.CN", L"a..b", L"xn--bcher-kva.de", L"-bad-.com" };
    for (unsigned opt = 0; opt <= 0x3c; opt += 0x3c) { e = 0; void *i = uidna_openUTS46(opt, &e); for (int k = 0; k < 7; k++) { Info f = { sizeof f }; e = 0; n = uidna_nameToASCII(i, host[k], -1, b, 300, &f, &e); say("域名", b, n, e); printf("  毛病 %x 换过 %d", f.err, f.trans); Info g = { sizeof g }; n = uidna_nameToUnicode(i, host[k], -1, b, 300, &g, &e); printf(" 回来 %d 字 %x\n", n, g.err); } uidna_close(i); }
    F(void *, ucol_open, (const char *, E *)) F(int, ucol_strcoll, (void *, const U *, int, const U *, int)) F(void, ucol_close, (void *))
    const char *lang[] = { "en", "sv", "de", "zh", "ja", "zh_TW" }; const U *pair[][2] = { { L"z", L"ä" }, { L"cote", L"côté" }, { L"啊", L"八" }, { L"一", L"丁" }, { L"a", L"B" }, { L"あ", L"ア" } };
    for (int l = 0; l < 6; l++) { e = 0; void *c = ucol_open(lang[l], &e); printf("排序 %s 错误 %d：", lang[l], e); for (int k = 0; k < 6; k++) printf("%d ", c ? ucol_strcoll(c, pair[k][0], -1, pair[k][1], -1) : 9); printf("\n"); if (c) ucol_close(c); }
    F(void *, ubrk_open, (int, const char *, const U *, int, E *)) F(int, ubrk_next, (void *)) F(void, ubrk_close, (void *))
    const U *text[] = { L"Hello, world! 3.14 isn't", L"今天天气很好，我们去公园。", L"これは日本語の文章です。", L"ภาษาไทยเขียนติดกัน", L"e\x301\xd83d\xdc68\x200d\xd83d\xdc69\x200d\xd83d\xdc67" };
    for (int k = 0; k < 5; k++) for (int t = 0; t < 4; t++) { e = 0; void *i = ubrk_open(t, "en", text[k], -1, &e); printf("断 %d 种 %d（%d）：", k, t, e); for (int at; i && (at = ubrk_next(i)) >= 0;) printf("%d ", at); printf("\n"); if (i) ubrk_close(i); }
    F(void *, unorm2_getInstance, (const char *, const char *, int, E *)) F(int, unorm2_normalize, (const void *, const U *, int, U *, int, E *))
    const char *form[] = { "nfc", "nfkc", "nfkc_cf" }; for (int k = 0; k < 3; k++) for (int md = 0; md < 2; md++) { e = 0; void *i = unorm2_getInstance(0, form[k], md, &e); n = i ? unorm2_normalize(i, L"ｆｕｌｌ é ﬁ ① 가 K", -1, b, 300, &e) : 0; printf("%s %d ", form[k], md); say("", b, n, e); }
    F(void *, unum_open, (int, const U *, int, const char *, void *, E *)) F(int, unum_formatDouble, (void *, double, U *, int, void *, E *)) F(void, unum_close, (void *))
    const char *where[] = { "en_US", "de_DE", "zh_CN", "hi_IN", "ar_EG" }; for (int k = 0; k < 5; k++) for (int t = 1; t < 4; t++) { e = 0; void *f = unum_open(t, 0, 0, where[k], 0, &e); n = f ? unum_formatDouble(f, 1234567.891, b, 300, 0, &e) : 0; printf("数 %s %d ", where[k], t); say("", b, n, e); if (f) unum_close(f); }
    F(void *, udat_open, (int, int, const char *, const U *, int, const U *, int, E *)) F(int, udat_format, (void *, double, U *, int, void *, E *)) F(void, udat_close, (void *))
    for (int k = 0; k < 5; k++) for (int t = 0; t < 2; t++) { e = 0; void *f = udat_open(-1, t, where[k], L"Asia/Shanghai", -1, 0, 0, &e); n = f ? udat_format(f, 1735200000000., b, 300, 0, &e) : 0; printf("日期 %s %d ", where[k], t); say("", b, n, e); if (f) udat_close(f); }
    F(int, uloc_getDisplayName, (const char *, const char *, U *, int, E *)) e = 0; n = uloc_getDisplayName("zh_Hans_CN", "en", b, 300, &e); say("语言名", b, n, e); e = 0; n = uloc_getDisplayName("fr_CA", "zh", b, 300, &e); say("语言名", b, n, e);
    F(int, ucal_getTimeZoneIDForWindowsID, (const U *, int, const char *, U *, int, E *)) e = 0; n = ucal_getTimeZoneIDForWindowsID(L"China Standard Time", -1, 0, b, 300, &e); say("时区", b, n, e); e = 0; n = ucal_getTimeZoneIDForWindowsID(L"Pacific Standard Time", -1, "CA", b, 300, &e); say("时区", b, n, e);
    return 0;
}
