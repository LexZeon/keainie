/* SPDX-License-Identifier: MIT
 * 系统自带的 icuuc.dll 的每种编码：换不过去时吃掉几个字节、算「没有这个字」还是「不合法」，不给回调时换成什么，
 * offsets 填什么，重置、关掉时回调收到什么。
 *   x86_64-w64-mingw32-gcc -O1 -o icudef.exe icudef.c */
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

static struct { int calls, reason, length, e; char units[8]; } seen;
static char life[400];
static void __cdecl to_note(const void *c, Args *a, const char *u, int32_t n, int r, int *e)
{
    int i; (void)c; (void)a; (void)e;
    if (r > 2) { size_t at = strlen(life); snprintf(life + at, sizeof(life) - at, " to:%d,flush=%d,units=%d,n=%d,e=%d", r, a->flush, u != NULL, n, *e); return; }
    if (seen.calls++) return;
    seen.reason = r; seen.length = n; seen.e = *e; for (i = 0; i < n && i < 8; i++) seen.units[i] = u[i];
}
static void __cdecl from_note(const void *c, Args *a, const WCHAR *u, int32_t n, int32_t p, int r, int *e)
{
    (void)c; (void)a; if (r > 2) { size_t at = strlen(life); snprintf(life + at, sizeof(life) - at, " from:%d,flush=%d,units=%d,n=%d,p=%x,e=%d", r, a->flush, u != NULL, n, (int)p, *e); }
}

static void show(const char *id, UConverter *c, const char *b, int n)
{
    WCHAR out[32], *t = out; const char *s = b; int e = 0, i, at[32]; memset(at, 0x55, sizeof at);
    ucnv_reset(c); ucnv_toUnicode(c, &t, out + 32, &s, s + n, at, 1, &e); printf("%s\te=%d ", id, e);
    for (i = 0; i < t - out; i++) printf("%s%04X@%d", i ? "." : "", out[i], at[i]);
    printf("\n");
}
static void give(const char *id, UConverter *c, const WCHAR *u, int n)
{
    char out[64], *t = out; const WCHAR *s = u; int e = 0, i, at[64];
    ucnv_reset(c); ucnv_fromUnicode(c, &t, out + 64, &s, s + n, at, 1, &e); printf("%s\te=%d ", id, e);
    for (i = 0; i < t - out; i++) printf("%s%02X@%d", i ? "." : "", (unsigned char)out[i], at[i]);
    printf("\n");
}

static void one(const char *name)
{
    int e = 0, i, j, k, runs = 0; UConverter *c = ucnv_open(name, &e), *d; char id[80], last[256] = "", text[256]; int from = -1;
    if (!c) { printf("Icu/defaults_%s\topen e=%d\n", name, e); return; }
    e = 0; d = ucnv_open(name, &e); e = 0; ucnv_setToUCallBack(d, to_note, NULL, NULL, NULL, &e);
    /* 头一个字节、后一个字节的各种组合：换不过去的吃掉几个、什么缘由；按头一个字节把一样的并起来 */
    for (i = 0x80; i <= 0x100; i++) {
        size_t at = 0; int was = 0, start = 0; text[0] = 0;
        for (j = 0; i < 0x100 && j <= 0x100; j++) {
            int now = 0;
            if (j < 0x100) { char b[2] = {(char)i, (char)j}; WCHAR out[8], *t = out; const char *s = b; e = 0; seen.calls = 0; ucnv_reset(d); ucnv_toUnicode(d, &t, out + 8, &s, b + 2, NULL, 1, &e); if (seen.calls && (unsigned char)seen.units[0] == i && !(seen.length == 1 && j == 0xFFF)) now = 1 + seen.length * 4 + seen.reason; }
            if (j == 0 || now != was || j == 0x100) { if (j) { if (at + 20 < sizeof text && was) at += snprintf(text + at, sizeof(text) - at, " %02X-%02X:%d/%d", start, j - 1, (was - 1) / 4, (was - 1) % 4); } start = j; was = now; }
        }
        if (i == 0x100 || strcmp(text, last)) { if (from >= 0 && runs++ < 40) printf("Icu/bad_%s\t%02X-%02X%s\n", name, from, i - 1, last); from = i; strcpy(last, text); }
    }
    /* 默认的替换：头一个没有的单字节、头一个没有的双字节、不合法的、U+FF 以下没有的、以上没有的 */
    for (i = 0; i < 256; i++) { char b = (char)i; WCHAR out[8], *t = out; const char *s = &b; e = 0; seen.calls = 0; ucnv_reset(d); ucnv_toUnicode(d, &t, out + 8, &s, s + 1, NULL, 1, &e); if (seen.calls && seen.reason == 0) { sprintf(id, "Icu/sub1_%s_%02X", name, i); show(id, c, &b, 1); break; } }
    for (i = k = 0; i < 0x10000 && !k; i++) { char b[2] = {(char)(i >> 8), (char)i}; WCHAR out[8], *t = out; const char *s = b; if (i < 0x8000) continue; e = 0; seen.calls = 0; ucnv_reset(d); ucnv_toUnicode(d, &t, out + 8, &s, s + 2, NULL, 1, &e); if (seen.calls && seen.reason == 0 && seen.length == 2) { sprintf(id, "Icu/sub2_%s_%04X", name, i); show(id, c, b, 2); k = 1; } }
    sprintf(id, "Icu/mixed_%s", name); show(id, c, "a\x81\x20\xFF\x81\xFF z\x81", 9);
    { static const WCHAR low[] = {'a', 0xA6, 0xC6, 0xAD, 0x7F, 0x1A, 0x80}, high[] = {'b', 0x378, 'c', 0xD83D, 0xDE00, 0xD800, 0xFFFF, 0xFFFD, 0x200B, 0xFE0F, 0xAD, 'd'}; sprintf(id, "Icu/sub_low_%s", name); give(id, c, low, 7); sprintf(id, "Icu/sub_high_%s", name); give(id, c, high, 12); }
    ucnv_close(c); ucnv_close(d);
}

/* EUC-JP：每次给 split 个字节，不给回调换出什么，给回调的每次收到哪几个字节、什么缘由 */
static char three_text[300];
static void __cdecl three_note(const void *c, Args *a, const char *u, int32_t n, int r, int *e)
{
    size_t at = strlen(three_text); int i; (void)c; (void)a; if (r > 2 || at + 40 > sizeof three_text) return;
    at += sprintf(three_text + at, " [%d e%d ", r, *e); for (i = 0; i < n; i++) at += sprintf(three_text + at, "%02X", (unsigned char)u[i]); sprintf(three_text + at, "]"); *e = 0;
}
static void three(const char *id, const char *b, int n, int split)
{
    int e = 0, at, i, k; UConverter *c = ucnv_open("euc-jp", &e); printf("Icu/three_%s%s\t", id, split < n ? "_split" : ""); three_text[0] = 0;
    for (k = 0; k < 2; k++) {
        WCHAR out[32], *t = out; const char *s = b; if (k) { ucnv_setToUCallBack(c, three_note, NULL, NULL, NULL, &e); }
        for (at = 0; at < n; at += split) { int32_t offsets[32]; e = 0; ucnv_toUnicode(c, &t, out + 32, &s, b + (at + split < n ? at + split : n), offsets, (int8_t)(at + split >= n), &e); }
        for (i = 0; i < t - out; i++) { printf("%s%04X", i ? "." : "", out[i]); }
        printf("/e%d ", e);
    }
    printf("%s\n", three_text); ucnv_close(c);
}

int main(void)
{
    static const char *const list[] = {"gbk", "shift_jis", "big5", "euc-kr", "windows-949", "gb2312", "euc-jp", "gb18030", "windows-874", "windows-1250", "windows-1252", "windows-1253", "windows-1255", "windows-1257", "iso-8859-1", "iso-8859-3", "iso-8859-6", "iso-8859-7", "iso-8859-8", "us-ascii", "koi8-r", "macintosh", "ibm437", "ibm852", "ibm869", "ibm037", "utf-8"};
    HMODULE m = LoadLibraryW(L"icuuc.dll"); unsigned i; int e = 0; UConverter *c;
    setvbuf(stdout, NULL, _IONBF, 0);
    if (!m) { printf("Icu/library\t0\n"); return 1; }
#define G(n) if (!(*(FARPROC *)&n = GetProcAddress(m, #n))) printf("Icu/missing\t%s\n", #n)
    G(ucnv_open); G(ucnv_close); G(ucnv_reset); G(ucnv_setToUCallBack); G(ucnv_setFromUCallBack); G(ucnv_toUnicode); G(ucnv_fromUnicode);
    for (i = 0; i < sizeof list / sizeof list[0]; i++) one(list[i]);
    /* EUC-JP 三个字节的：8F B0 后面各种第三个字节，8F 后面各种第二个字节；一次给完、一个一个给（一个一个给时真 Windows 的 offsets 是没准的数，不打） */
    { static const unsigned char last[] = {0x00, 0x20, 0x21, 0x41, 0x7F, 0x80, 0x8E, 0x8F, 0x9F, 0xA0, 0xA1, 0xA2, 0xFE, 0xFF}; char id[40];
      for (i = 0; i < 3 * sizeof last; i++) {
          unsigned char x = last[i % sizeof last]; char b[6] = {(char)0x8F, (char)(i < sizeof last ? 0xB0 : x), (char)(i < sizeof last ? x : i < 2 * sizeof last ? 'y' : 0xFE), (char)0xA4, (char)0xA2, 'z'};
          sprintf(id, "%02X%02X", (unsigned char)b[1], (unsigned char)b[2]); three(id, b, 6, 6); three(id, b, 6, 1);
      }
      three("cut2", "a\x8F\xB0", 3, 3); three("cut2", "a\x8F\xB0", 3, 1); three("cut1", "a\x8F", 2, 2); three("again", "\x8F\x8F\xB0\xA1z", 5, 5); three("again", "\x8F\x8F\xB0\xA1z", 5, 1); three("twice", "\x8F\xB0\x8F\xB0\xA1z", 6, 6); three("twice", "\x8F\xB0\x8F\xB0\xA1z", 6, 1); three("kana", "\x8F\xB0\x8E\xB1z", 5, 5); three("kana", "\x8F\xB0\x8E\xB1z", 5, 1); }
    c = ucnv_open("gbk", &e); ucnv_setToUCallBack(c, to_note, NULL, NULL, NULL, &e); ucnv_setFromUCallBack(c, from_note, NULL, NULL, NULL, &e); printf("Icu/life_set\t%s\n", life); life[0] = 0;
    ucnv_reset(c); printf("Icu/life_reset\t%s\n", life); life[0] = 0; ucnv_close(c); printf("Icu/life_close\t%s\n", life);
    printf("END\n"); return 0;
}
