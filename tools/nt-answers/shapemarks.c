// SPDX-License-Identifier: MIT
/* 一段以组合符、元音、声调、连接符开头（或者整段都是）时，ScriptShape 的字形属性、字符属性、簇答什么；输出的数组前后都放了
   记号，写出界看得见。最后把一簇叠到很多个字
   库：-lusp10 -lgdi32 */
#include <windows.h>
#include <usp10.h>
#include <stdio.h>
#include <string.h>
#define PAD 64
static HDC dc; static int spoilt;
static LONG WINAPI fell(EXCEPTION_POINTERS *p) { printf(" crash %lx\n", p->ExceptionRecord->ExceptionCode); fflush(stdout); TerminateProcess(GetCurrentProcess(), 9); return 0; }
/* 前后各留一页的数组 */
struct guarded { BYTE *all; SIZE_T size; };
static void *reserve(struct guarded *g, SIZE_T n) { g->size = n; g->all = HeapAlloc(GetProcessHeap(), 0, n + 2 * PAD); memset(g->all, 0xcc, n + 2 * PAD); memset(g->all + PAD, 0, n); return g->all + PAD; }
static void release(struct guarded *g, const char *what) { SIZE_T i; for (i = 0; i < PAD; i++) if (g->all[i] != 0xcc || g->all[PAD + g->size + i] != 0xcc) { printf(" [%s written outside]", what); spoilt++; break; } HeapFree(GetProcessHeap(), 0, g->all); }
static void shape(const char *name, const WCHAR *t, int n, int quiet)
{
    SCRIPT_ITEM items[260]; SCRIPT_CONTROL sc = { 0 }; SCRIPT_STATE ss = { 0 }; int count = 0, i, k; HRESULT hr = ScriptItemize(t, n, 250, &sc, &ss, items, &count);
    if (!quiet) printf("%s: items %d", name, count); fflush(stdout); if (FAILED(hr)) { printf(" itemize %lx\n", hr); return; }
    for (i = 0; i < count; i++) {
        SCRIPT_CACHE c = 0; int from = items[i].iCharPos, len = items[i + 1].iCharPos - from, most = len * 3 + 16, got = 0; struct guarded a, b, d, e, f, g, h; SCRIPT_ANALYSIS sa = items[i].a;
        WORD *glyphs = reserve(&a, 2 * most), *clusters = reserve(&b, 2 * len); SCRIPT_VISATTR *va = reserve(&d, sizeof *va * most); int *w = reserve(&e, 4 * most); GOFFSET *o = reserve(&f, sizeof *o * most); SCRIPT_LOGATTR *la = reserve(&g, sizeof *la * len); int *dx = reserve(&h, 4 * (len + 1)); ABC abc = { 0 };
        hr = ScriptShape(dc, &c, t + from, len, most, &sa, glyphs, clusters, va, &got);
        if (!quiet) { printf(" | %d-%d hr %lx", from, from + len, hr); if (hr == USP_E_SCRIPT_NOT_IN_FONT) { sa.eScript = SCRIPT_UNDEFINED; hr = ScriptShape(dc, &c, t + from, len, most, &sa, glyphs, clusters, va, &got); printf("/%lx", hr); } }
        if (SUCCEEDED(hr)) {
            if (!quiet) { printf(" g%d", got); for (k = 0; k < got; k++) printf(" %d%s%s%s", va[k].uJustification, va[k].fClusterStart ? "c" : "-", va[k].fDiacritic ? "d" : "-", va[k].fZeroWidth ? "z" : "-"); printf(" clust"); for (k = 0; k < len; k++) printf(" %d", clusters[k]); }
            hr = ScriptPlace(dc, &c, glyphs, got, va, &sa, w, o, &abc); if (!quiet && FAILED(hr)) printf(" place %lx", hr);
            hr = ScriptBreak(t + from, len, &sa, la); if (!quiet) { printf(" stops "); for (k = 0; k < len; k++) printf("%d", la[k].fCharStop); }
            ScriptGetLogicalWidths(&sa, len, got, w, clusters, va, dx);
        }
        ScriptFreeCache(&c); release(&a, "glyphs"); release(&b, "clusters"); release(&d, "visattr"); release(&e, "widths"); release(&f, "offsets"); release(&g, "logattr"); release(&h, "logical");
    }
    if (!quiet) { printf("\n"); fflush(stdout); }
}
static void string(const WCHAR *t, int n)
{
    SCRIPT_STRING_ANALYSIS s = 0; int i, x; HRESULT hr = ScriptStringAnalyse(dc, t, n, n * 3 / 2 + 16, -1, SSA_GLYPHS | SSA_FALLBACK | SSA_LINK | SSA_BREAK, 0, 0, 0, 0, 0, 0, &s);
    if (FAILED(hr)) return; for (i = 0; i <= n; i += 7) ScriptStringCPtoX(s, i, FALSE, &x); ScriptStringOut(s, 0, 0, 0, 0, 0, 0, FALSE); ScriptStringFree(&s);
}
static struct { const char *name; WCHAR from, to, mark, base; const WCHAR *font; } scripts[] = {
    { "latin", 0x20, 0x7e, 0x301, 'a', L"Segoe UI" }, { "hebrew", 0x5b0, 0x5ea, 0x5b4, 0x5d0, L"Segoe UI" }, { "arabic", 0x610, 0x6d3, 0x64e, 0x628, L"Segoe UI" }, { "syriac", 0x700, 0x74a, 0x730, 0x712, L"Segoe UI Historic" }, { "thaana", 0x780, 0x7b1, 0x7a6, 0x780, L"MV Boli" },
    { "devanagari", 0x900, 0x97f, 0x93f, 0x915, L"Nirmala UI" }, { "bengali", 0x981, 0x9fb, 0x9bf, 0x995, L"Nirmala UI" }, { "gurmukhi", 0xa01, 0xa75, 0xa3f, 0xa15, L"Nirmala UI" }, { "gujarati", 0xa81, 0xaf1, 0xabf, 0xa95, L"Nirmala UI" }, { "oriya", 0xb01, 0xb77, 0xb3f, 0xb15, L"Nirmala UI" },
    { "tamil", 0xb82, 0xbfa, 0xbbf, 0xb95, L"Nirmala UI" }, { "telugu", 0xc01, 0xc7f, 0xc3f, 0xc15, L"Nirmala UI" }, { "kannada", 0xc82, 0xcf2, 0xcbf, 0xc95, L"Nirmala UI" }, { "malayalam", 0xd02, 0xd7f, 0xd3f, 0xd15, L"Nirmala UI" }, { "sinhala", 0xd82, 0xdf4, 0xdd2, 0xd9a, L"Nirmala UI" },
    { "thai", 0xe01, 0xe5b, 0xe34, 0xe01, L"Tahoma" }, { "thai leelawadee", 0xe01, 0xe5b, 0xe48, 0xe01, L"Leelawadee UI" }, { "lao", 0xe81, 0xedf, 0xeb4, 0xe81, L"Leelawadee UI" }, { "tibetan", 0xf00, 0xfd4, 0xf72, 0xf40, L"Microsoft Himalaya" }, { "myanmar", 0x1000, 0x109f, 0x102d, 0x1000, L"Myanmar Text" }, { "khmer", 0x1780, 0x17f9, 0x17b7, 0x1780, L"Leelawadee UI" }, { "mongolian", 0x1800, 0x18aa, 0x180b, 0x1820, L"Mongolian Baiti" } };
int main(int argc, char **argv)
{
    int s, i, j, k; WCHAR t[300]; char n[80]; HFONT f; SetUnhandledExceptionFilter(fell); SetErrorMode(SEM_NOGPFAULTERRORBOX | SEM_FAILCRITICALERRORS); dc = CreateCompatibleDC(0);
    if (argc > 2) { static WCHAR other[64]; MultiByteToWideChar(CP_ACP, 0, argv[2], -1, other, 64); scripts[atoi(argv[1])].font = other; }
    if (argc < 2) { /* 一种文字一个进程 */
        char me[MAX_PATH], c[MAX_PATH + 20]; GetModuleFileNameA(0, me, MAX_PATH);
        for (s = 0; s < (int)ARRAYSIZE(scripts); s++) { STARTUPINFOA si = { sizeof si }; PROCESS_INFORMATION pi; DWORD code; sprintf(c, "\"%s\" %d", me, s); fflush(stdout); if (!CreateProcessA(0, c, 0, 0, TRUE, 0, 0, 0, &si, &pi)) return 1; if (WaitForSingleObject(pi.hProcess, 60000)) TerminateProcess(pi.hProcess, 0xdead); WaitForSingleObject(pi.hProcess, 5000); GetExitCodeProcess(pi.hProcess, &code); if (code) printf("%s: exit %lx\n", scripts[s].name, code); CloseHandle(pi.hProcess); CloseHandle(pi.hThread); }
        return 0; }
    s = atoi(argv[1]); f = CreateFontW(-20, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, 0, 0, 0, 0, scripts[s].font); SelectObject(dc, f);
    { WCHAR m = scripts[s].mark, b = scripts[s].base; const WCHAR sets[][8] = { { m }, { m, b }, { m, m, b }, { m, m }, { b, m }, { m, ' ', b }, { ' ', m }, { 0x200d, b }, { b, 0x200d }, { 0x200c }, { 0x200d, m }, { b, 0x200d, m, 0x200c }, { m, b, m, b, m, m } };
      for (i = 0; i < (int)ARRAYSIZE(sets); i++) { sprintf(n, "%s %d", scripts[s].name, i); shape(n, sets[i], lstrlenW(sets[i]), 0); }
      if (!HeapValidate(GetProcessHeap(), 0, 0)) printf("%s: heap spoilt by the first letters\n", scripts[s].name);
      /* 这种文字里的每个字都放在开头试一遍 */
      for (i = scripts[s].from; i <= scripts[s].to; i++) { t[0] = i; t[1] = b; t[2] = i; shape("", t, 1, 1); shape("", t, 2, 1); shape("", t, 3, 1); string(t, 3); }
      printf("%s: every first letter ok, outside %d\n", scripts[s].name, spoilt); fflush(stdout);
      /* 一个字上叠很多个 */
      for (k = 15; k < 200; k += k < 30 ? 1 : 40) { t[0] = b; for (i = 1; i < k; i++) t[i] = m; shape("", t, k, 1); string(t, k); for (i = 0; i < k; i++) t[i] = m; shape("", t, k, 1); string(t, k); }
      printf("%s: piled ok, outside %d\n", scripts[s].name, spoilt); fflush(stdout);
      /* 乱排 */
      { unsigned x = 77 + s; for (j = 0; j < 200; j++) { static const WCHAR odd[] = { 0x200c, 0x200d, 0x20, 0x25cc, 0xa, 0x200b, 0x301, '1' }; k = 1 + (x = x * 1103515245 + 12345, x >> 16) % 40; for (i = 0; i < k; i++) { x = x * 1103515245 + 12345; t[i] = (x >> 16) % 6 ? scripts[s].from + (x >> 18) % (scripts[s].to - scripts[s].from + 1) : (x >> 20) % 2 ? odd[(x >> 21) % 8] : m; } shape("", t, k, 1); string(t, k); } }
      printf("%s: random ok, outside %d\n", scripts[s].name, spoilt); fflush(stdout); }
    if (!HeapValidate(GetProcessHeap(), 0, 0)) printf("%s: heap spoilt\n", scripts[s].name);
    return 0;
}
