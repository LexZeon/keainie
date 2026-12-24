/* SPDX-License-Identifier: MIT
 * 系统自带的 icuuc.dll 的每张编码表，和 Windows 自己的代码页（MultiByteToWideChar、WideCharToMultiByte）逐格比，只打不一样的几格，
 * 再打一个整张表的校验数。我们的 icuuc.dll 用代码页加这几格的例外来做，照这个对。
 *   x86_64-w64-mingw32-gcc -O1 -o icutab.exe icutab.c */
#include <windows.h>
#include <stdio.h>
#include <stdint.h>
#include <string.h>
typedef struct UConverter UConverter;
typedef struct { uint16_t size; int8_t flush; UConverter *converter; } Args;
typedef void(__cdecl *ToCall)(const void *, Args *, const char *, int32_t, int, int *);
typedef void(__cdecl *FromCall)(const void *, Args *, const WCHAR *, int32_t, int32_t, int, int *);
#define F(r, n, a) static r(__cdecl *n) a
F(UConverter *, ucnv_open, (const char *, int *)); F(void, ucnv_close, (UConverter *)); F(void, ucnv_reset, (UConverter *));
F(void, ucnv_setToUCallBack, (UConverter *, ToCall, const void *, ToCall *, const void **, int *)); F(void, ucnv_setFromUCallBack, (UConverter *, FromCall, const void *, FromCall *, const void **, int *));
F(void, ucnv_toUnicode, (UConverter *, WCHAR **, const WCHAR *, const char **, const char *, int32_t *, int8_t, int *)); F(void, ucnv_fromUnicode, (UConverter *, char **, const char *, const WCHAR **, const WCHAR *, int32_t *, int8_t, int *));
/* 回调什么也不写、不改错误，转换当场停，错误号就是缘由：10 没有这个字，11 截断，12 不合法 */
static void __cdecl to_stop(const void *c, Args *a, const char *u, int32_t n, int r, int *e) { (void)c; (void)a; (void)u; (void)n; (void)r; (void)e; }
static void __cdecl from_stop(const void *c, Args *a, const WCHAR *u, int32_t n, int32_t p, int r, int *e) { (void)c; (void)a; (void)u; (void)n; (void)p; (void)r; (void)e; }
static uint32_t crc;
static void sum(uint32_t v) { int i; crc ^= v; for (i = 0; i < 32; i++) crc = crc & 1 ? crc >> 1 ^ 0xEDB88320u : crc >> 1; }

static int32_t decode(UConverter *c, const unsigned char *b, int n)
{
    WCHAR out[8], *t = out; const char *s = (const char *)b; int e = 0;
    ucnv_reset(c); ucnv_toUnicode(c, &t, out + 8, &s, s + n, NULL, 1, &e);
    if (e > 0) return -e;
    return t - out == 1 ? out[0] : t - out == 2 ? 0x10000 | (sum(out[1]), out[0]) : -100 - (int)(t - out);
}
static int32_t page(int cp, const unsigned char *b, int n) { WCHAR out[8]; int k = MultiByteToWideChar(cp, MB_ERR_INVALID_CHARS, (const char *)b, n, out, 8); return k == 1 ? out[0] : k == 2 ? 0x10000 | out[0] : -1; }
static int32_t encode(UConverter *c, WCHAR u)
{
    char out[8], *t = out; const WCHAR *s = &u; int e = 0, i, v = 0;
    ucnv_reset(c); ucnv_fromUnicode(c, &t, out + 8, &s, &u + 1, NULL, 1, &e);
    if (e > 0) return -e;
    for (i = 0; i < t - out; i++) v = v << 8 | (unsigned char)out[i];
    return v;
}
static int32_t unpage(int cp, WCHAR u) { char out[8]; BOOL used = 0; int i, v = 0, k = WideCharToMultiByte(cp, WC_NO_BEST_FIT_CHARS, &u, 1, out, 8, NULL, &used); if (!k || used) return -1; for (i = 0; i < k; i++) v = v << 8 | (unsigned char)out[i]; return v; }

static struct { int32_t from, last, a, b; int step_a, step_b, lines, all; } run;
static void flush_run(const char *id) { if (run.last >= run.from && run.last >= 0) { if (++run.lines <= 160) printf("%s\t%X-%X icu=%d/%X+%d page=%d/%X+%d\n", id, run.from, run.last, run.a < 0 ? run.a : 0, run.a, run.step_a, run.b < 0 ? run.b : 0, run.b, run.step_b); } run.from = 1; run.last = 0; }
static void differ(const char *id, int32_t at, int32_t a, int32_t b)
{
    int n = at - run.from; run.all++;
    if (run.last >= run.from && run.last == at - 1) {
        if (n == 1) { run.step_a = a >= 0 && run.a >= 0 ? a - run.a : 0; run.step_b = b >= 0 && run.b >= 0 ? b - run.b : 0; if (run.step_a > 1 || run.step_a < 0) run.step_a = 99; if (run.step_b > 1 || run.step_b < 0) run.step_b = 99; }
        if (run.step_a != 99 && run.step_b != 99 && a == run.a + (a >= 0 ? run.step_a * n : 0) && b == run.b + (b >= 0 ? run.step_b * n : 0)) { run.last = at; return; }
    }
    if (run.step_a == 99) run.step_a = 0; if (run.step_b == 99) run.step_b = 0;
    flush_run(id); run.from = run.last = at; run.a = a; run.b = b; run.step_a = run.step_b = 0;
}
static void table(const char *name, int cp)
{
    int e = 0, i, j; UConverter *c = ucnv_open(name, &e); char id[80]; static unsigned char lead[256]; int leads = 0;
    if (!c) { printf("Icu/table_%s\topen e=%d\n", name, e); return; }
    e = 0; ucnv_setToUCallBack(c, to_stop, NULL, NULL, NULL, &e); ucnv_setFromUCallBack(c, from_stop, NULL, NULL, NULL, &e);
    sprintf(id, "Icu/to1_%s", name); crc = ~0u; memset(&run, 0, sizeof run); run.from = 1;
    for (i = 0; i < 256; i++) { unsigned char b = (unsigned char)i; int32_t a = decode(c, &b, 1), p = page(cp, &b, 1); lead[i] = a == -11; leads += lead[i]; sum(a); if (lead[i] ? !IsDBCSLeadByteEx(cp, b) : a != p && !(a < 0 && p < 0)) differ(id, i, a, p); }
    flush_run(id); printf("%s\tall crc=%08x differ=%d lines=%d leads=%d\n", id, crc, run.all, run.lines, leads);
    if (leads) {
        sprintf(id, "Icu/to2_%s", name); crc = ~0u; memset(&run, 0, sizeof run); run.from = 1;
        for (i = 0; i < 256; i++) if (lead[i]) for (j = 0; j < 256; j++) { unsigned char b[2] = {(unsigned char)i, (unsigned char)j}; int32_t a = decode(c, b, 2), p = page(cp, b, 2); sum(a); if (a != p && !(a < 0 && p < 0)) differ(id, i << 8 | j, a, p); }
        flush_run(id); printf("%s\tall crc=%08x differ=%d lines=%d\n", id, crc, run.all, run.lines);
    }
    sprintf(id, "Icu/from_%s", name); crc = ~0u; memset(&run, 0, sizeof run); run.from = 1;
    for (i = 0; i < 0x10000; i++) { int32_t a, p; if (i >= 0xD800 && i < 0xE000) continue; a = encode(c, (WCHAR)i); p = unpage(cp, (WCHAR)i); sum(a); if (a != p && !(a < 0 && p < 0)) differ(id, i, a, p); }
    flush_run(id); printf("%s\tall crc=%08x differ=%d lines=%d\n", id, crc, run.all, run.lines);
    ucnv_close(c);
}

int main(void)
{
    static const struct { const char *name; int cp; } list[] = {{"gbk", 936}, {"shift_jis", 932}, {"big5", 950}, {"euc-kr", 949}, {"windows-949", 949}, {"gb2312", 936}, {"euc-jp", 20932}, {"gb18030", 936}, {"windows-874", 874},
        {"windows-1250", 1250}, {"windows-1251", 1251}, {"windows-1252", 1252}, {"windows-1253", 1253}, {"windows-1254", 1254}, {"windows-1255", 1255}, {"windows-1256", 1256}, {"windows-1257", 1257}, {"windows-1258", 1258},
        {"iso-8859-1", 28591}, {"iso-8859-2", 28592}, {"iso-8859-3", 28593}, {"iso-8859-4", 28594}, {"iso-8859-5", 28595}, {"iso-8859-6", 28596}, {"iso-8859-7", 28597}, {"iso-8859-8", 28598}, {"iso-8859-9", 28599}, {"iso-8859-13", 28603}, {"iso-8859-15", 28605}, {"us-ascii", 20127},
        {"koi8-r", 20866}, {"koi8-u", 21866}, {"macintosh", 10000}, {"ibm437", 437}, {"ibm850", 850}, {"ibm852", 852}, {"ibm855", 855}, {"ibm857", 857}, {"ibm860", 860}, {"ibm861", 861}, {"ibm862", 862}, {"ibm863", 863}, {"ibm865", 865}, {"ibm866", 866}, {"ibm869", 869}, {"ibm737", 737}, {"ibm775", 775}, {"ibm037", 37}};
    HMODULE m = LoadLibraryW(L"icuuc.dll"); unsigned i;
    static char room[1 << 16]; setvbuf(stdout, room, _IOFBF, sizeof room);
    if (!m) { printf("Icu/library\t0\n"); return 1; }
#define G(n) if (!(*(FARPROC *)&n = GetProcAddress(m, #n))) printf("Icu/missing\t%s\n", #n)
    G(ucnv_open); G(ucnv_close); G(ucnv_reset); G(ucnv_setToUCallBack); G(ucnv_setFromUCallBack); G(ucnv_toUnicode); G(ucnv_fromUnicode);
    for (i = 0; i < sizeof list / sizeof list[0]; i++) table(list[i].name, list[i].cp);
    printf("END\n"); return 0;
}
