// SPDX-License-Identifier: MIT
/* 编辑框随机做事，父窗口在每一条通知里也随机做一件事（看句柄、改字、改选区、换字体、改大小、再打一个字、撤回……）；
   题里自己记着字、选区、撤回的东西，照样走一遍，每条通知和每一步以后都要对得上。hash 是控件自己答的，和真 Windows 直接比。
   最后一段加上销毁窗口，只看活不活得下来（真 Windows 自己常在这里崩）
   库：-lgdi32 */
#include <windows.h>
#include <commctrl.h>
#include <stdio.h>
#include <string.h>
#include <stdlib.h>
/* 换成第 6 版公共控件（写在清单里的那种） */
static BOOL six(void)
{
    static const char text[] = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\"><dependency><dependentAssembly><assemblyIdentity type=\"win32\" name=\"Microsoft.Windows.Common-Controls\" version=\"6.0.0.0\" processorArchitecture=\"*\" publicKeyToken=\"6595b64144ccf1df\" language=\"*\"/></dependentAssembly></dependency></assembly>";
    char path[MAX_PATH]; FILE *f; ACTCTXA c = { sizeof c }; HANDLE k; ULONG_PTR cookie; HMODULE m; BOOL (WINAPI *init)(void);
    GetTempPathA(MAX_PATH - 20, path); strcat(path, "editsix.manifest");
    if (!(f = fopen(path, "wb"))) return FALSE;
    fputs(text, f); fclose(f); c.lpSource = path; k = CreateActCtxA(&c); DeleteFileA(path);
    if (k == INVALID_HANDLE_VALUE || !ActivateActCtx(k, &cookie)) return FALSE;
    m = LoadLibraryW(L"comctl32.dll"); init = (void *)GetProcAddress(m, "InitCommonControls"); if (!init) return FALSE;
    init(); return TRUE;
}
#define MOST 4000
enum { LOOK, SAME, TEXT, SEL, FONT, SIZE_, SEND, TYPE, BACK, UNDO, FORGET, CLEAN, LIMIT, READONLY, HANDLE_, CLEAR, PASTE, ENTER, DELETE_, SELALL, KILL };
static HWND p, ed; static HFONT f, big; static int multi, ansi, v6, kills, wrongs; static unsigned seed;
/* 记下来的一步：哪条通知（0 是做完了）、字、选区、改过、能撤回 */
struct step { int code; WCHAR t[260]; unsigned a, b; int m, u; };
static struct step real[MOST], mine[MOST]; static int nr, nm, told, depth, on;
/* 题里自己记的 */
static struct { WCHAR t[600]; int a, b, m, ro, pos, count, caret; unsigned limit; WCHAR out[600]; } S;
static unsigned rnd(unsigned *x) { *x = *x * 1103515245 + 12345; return *x >> 16 & 0x7fff; }
static void word(unsigned *x, WCHAR *t) { static const WCHAR *const w[] = { L"", L"a", L"bc", L"def ", L"one two", L"x\r\ny", L"\r\n", L"LONGERTEXT", L"q r s t", L"zz\r\n\r\nz" }; int i = rnd(x) % 10; lstrcpyW(t, w[i]); if (!multi && wcschr(t, '\r')) lstrcpyW(t, L"nm"); }

/* ---- 控件 */
static void see(int code)
{
    struct step *s; if (nr >= MOST) return; s = &real[nr++]; s->code = code; s->a = s->b = 0; GetWindowTextW(ed, s->t, 260); SendMessageW(ed, EM_GETSEL, (WPARAM)&s->a, (LPARAM)&s->b); s->m = !!SendMessageW(ed, EM_GETMODIFY, 0, 0); s->u = !!SendMessageW(ed, EM_CANUNDO, 0, 0);
}
static void act(int what, unsigned x)
{
    WCHAR t[300]; char a[600]; HLOCAL h; DWORD s, e;
    switch (what) {
    case LOOK: if ((h = (HLOCAL)SendMessageW(ed, EM_GETHANDLE, 0, 0))) { void *q = LocalLock(h); if (ansi) MultiByteToWideChar(CP_ACP, 0, q, -1, t, 300); else lstrcpynW(t, q, 300); LocalUnlock(h); { WCHAR n[300]; GetWindowTextW(ed, n, 300); if (lstrcmpW(n, t) && wrongs++ < 5) printf("  handle [%ls] text [%ls]\n", t, n); } if (x & 1) SendMessageW(ed, EM_GETHANDLE, 0, 0); } break;
    case SAME: GetWindowTextW(ed, t, 300); SendMessageW(ed, EM_GETSEL, (WPARAM)&s, (LPARAM)&e); SetWindowTextW(ed, t); SendMessageW(ed, EM_SETSEL, s, e); break;
    case TEXT: { WCHAR u[60]; word(&x, t); word(&x, u); lstrcatW(t, u); SetWindowTextW(ed, t); break; }
    case SEL: s = rnd(&x) % 20; e = rnd(&x) % 20; SendMessageW(ed, EM_SETSEL, s, e); break;
    case SELALL: SendMessageW(ed, EM_SETSEL, 0, -1); break;
    case FONT: SendMessageW(ed, WM_SETFONT, (WPARAM)(x & 1 ? big : f), x & 2); break;
    case SIZE_: MoveWindow(ed, 5, 5, 40 + x % 200, 30 + x % 90, TRUE); break;
    case SEND: word(&x, t); SendMessageW(ed, EM_REPLACESEL, x & 1, (LPARAM)t); break;
    case TYPE: SendMessageW(ed, WM_CHAR, 'A' + x % 26, 1); break;
    case ENTER: SendMessageW(ed, WM_CHAR, '\r', 1); break;
    case BACK: SendMessageW(ed, WM_CHAR, 8, 1); break;
    case DELETE_: SendMessageW(ed, WM_KEYDOWN, VK_DELETE, 1); break;
    case UNDO: SendMessageW(ed, EM_UNDO, 0, 0); break;
    case FORGET: SendMessageW(ed, EM_EMPTYUNDOBUFFER, 0, 0); break;
    case CLEAN: SendMessageW(ed, EM_SETMODIFY, 0, 0); break;
    case LIMIT: SendMessageW(ed, EM_SETLIMITTEXT, 5 + x % 60, 0); break;
    case READONLY: SendMessageW(ed, EM_SETREADONLY, x & 1, 0); break;
    case CLEAR: SendMessageW(ed, WM_CLEAR, 0, 0); break;
    case PASTE: SendMessageW(ed, WM_PASTE, 0, 0); break;
    case HANDLE_: if (!multi) break; word(&x, t); h = LocalAlloc(LMEM_MOVEABLE | LMEM_ZEROINIT, 80 + x % 100); if (ansi) { WideCharToMultiByte(CP_ACP, 0, t, -1, a, 600, 0, 0); lstrcpyA(LocalLock(h), a); } else lstrcpyW(LocalLock(h), t); LocalUnlock(h); SendMessageW(ed, EM_SETHANDLE, (WPARAM)h, 0); break;
    case KILL: DestroyWindow(ed); break;
    }
}
/* 第几条通知里做什么：两边照同一个算法，所以做的一样 */
static int choose(int n, unsigned *x)
{
    static const unsigned char w[] = { LOOK, LOOK, LOOK, SAME, SAME, TEXT, SEL, SEL, FONT, SIZE_, SEND, SEND, TYPE, TYPE, BACK, UNDO, FORGET, CLEAN, LIMIT, READONLY, READONLY, HANDLE_, CLEAR, PASTE, ENTER, SELALL };
    unsigned y = seed * 31 + n * 7919 + 17; int r; rnd(&y); rnd(&y); r = rnd(&y); *x = rnd(&y);
    if (r % 100 < 45) return -1;
    if (kills && r % 100 > 95) return KILL;
    return w[rnd(&y) % sizeof w];
}
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (m == WM_COMMAND && l && (HWND)l == ed && on) { int c = HIWORD(w), a; unsigned x; if (c == EN_HSCROLL || c == EN_VSCROLL) { if (depth < 2 && !(real[0].a & 1)) { depth++; act(LOOK, 0); depth--; } return 0; } see(c); if (depth < 2 && (a = choose(told++, &x)) >= 0) { depth++; act(a, x); depth--; } return 0; }
    return DefWindowProcW(h, m, w, l);
}

/* ---- 题里自己记的一份 */
static void did(int code);
static void sel(int a, int b) { int n = lstrlenW(S.t); S.a = min((unsigned)a, (unsigned)n); S.b = min((unsigned)b, (unsigned)n); }
static void forget(void) { S.count = S.caret = 0; S.out[0] = 0; }
static void change(int s, int e, const WCHAR *t, int n) { WCHAR r[600]; lstrcpyW(r, S.t + e); memcpy(S.t + s, t, 2 * n); lstrcpyW(S.t + s + n, r); }
static void cut(int s, int e)
{
    WCHAR r[600], o[600]; lstrcpynW(r, S.t + s, e - s + 1); o[0] = 0;
    if (!S.count && S.out[0]) { if (s == S.pos) { lstrcpyW(o, S.out); lstrcatW(o, r); } else if (e == S.pos) { lstrcpyW(o, r); lstrcatW(o, S.out); } else lstrcpyW(o, r); } else lstrcpyW(o, r);
    lstrcpyW(S.out, o); S.pos = s; S.count = 0; change(s, e, L"", 0); sel(s, s); S.m = 1;
}
static void changed(void) { did(EN_UPDATE); if (multi) S.m = 1; did(EN_CHANGE); }
static int room(const WCHAR *t, int n) { int l = lstrlenW(S.t), k = S.limit > (unsigned)l ? (int)min((unsigned)n, S.limit - l) : 0; if (multi && k && k < n && t[k - 1] == '\r' && t[k] == '\n') k--; return k; }
static int put(const WCHAR *t, int n)
{
    int k = room(t, n), s = S.b; if (!k) return 0;
    change(s, s, t, k); if (s != S.pos + S.count) { if (S.out[0]) S.caret = s; S.out[0] = 0; S.count = 0; S.pos = s; } S.count += k; sel(s + k, s + k); S.m = 1; return k;
}
struct last { int pos, count, caret; WCHAR out[600]; };
static void remember(struct last *l) { l->pos = S.pos; l->count = S.count; l->caret = S.caret; lstrcpyW(l->out, S.out); }
static void puts_(const WCHAR *t, int n, struct last *l, int *none) { int k; if (!n) return; k = put(t, n); if (k) changed(); if (k == n) return; if (!k && l) { remember(l); *none = 1; } did(EN_MAXTEXT); }
static void takeback(const struct last *l)
{
    int s, c, n = lstrlenW(l->out); forget(); if (!l->count && !n) return;
    S.pos = l->pos; S.caret = l->pos; s = min(l->pos, lstrlenW(S.t)); c = min(l->count, lstrlenW(S.t) - s);
    if (multi) { sel(s, s + c); if (c && !S.ro) { cut(s, s + c); changed(); } if (n) { sel(l->pos, l->pos); S.count = 0; puts_(l->out, n, 0, 0); sel(l->pos, l->pos + n); } }
    else { sel(s, s); if (c) cut(s, s + c); if (n) { if (put(l->out, n) < n) did(EN_MAXTEXT); sel(l->pos, l->pos + n); } else sel(v6 ? s : l->caret, v6 ? s : l->caret); changed(); }
}
static void replace(const WCHAR *t, int undo, int sent, int pasted)
{
    int s = min(S.a, S.b), e = max(S.a, S.b), n = lstrlenW(t), none = 0, k = 0; struct last l; if (sent) forget();
    if (multi) { if (s != e) { cut(s, e); changed(); } puts_(t, n, sent ? &l : 0, &none); if (none) takeback(&l); }
    else { if (s != e) cut(s, e); if (n && (k = put(t, n)) < n) { if (sent && !k) { remember(&l); none = 1; } did(EN_MAXTEXT); } if (none) takeback(&l); else if (s != e || k || (sent && !n) || (pasted && !v6)) changed(); }
    if (!undo) forget();
}
static void settext(const WCHAR *t) { lstrcpyW(S.t, t); forget(); sel(0, 0); S.m = 0; if (!multi) { did(EN_UPDATE); did(EN_CHANGE); } }
static void model(int what, unsigned x)
{
    WCHAR t[600], u[60]; int s, e; struct last l;
    switch (what) {
    case SAME: lstrcpyW(t, S.t); s = min(S.a, S.b); e = max(S.a, S.b); settext(t); sel(s, e); break;
    case TEXT: word(&x, t); word(&x, u); lstrcatW(t, u); settext(t); break;
    case SEL: s = rnd(&x) % 20; e = rnd(&x) % 20; sel(s, e); break;
    case SELALL: sel(0, -1); break;
    case SEND: word(&x, t); replace(t, x & 1, 1, 0); break;
    case TYPE: if (S.ro) break; t[0] = 'A' + x % 26; t[1] = 0; replace(t, 1, 0, 0); break;
    case ENTER: if (multi && !S.ro) replace(L"\r\n", 1, 0, 0); break;
    case BACK: if (S.ro) break; if (S.a == S.b) { e = S.b; if (e) { e--; if (multi && e && S.t[e - 1] == '\r' && S.t[e] == '\n') { e--; if (e && S.t[e - 1] == '\r') e--; } } sel(S.b, e); } replace(L"", 1, 0, 0); break;
    case DELETE_: if (S.ro) break; if (S.a == S.b) { e = S.b; if (S.t[e]) { e++; if (multi && S.t[e - 1] == '\r') { if (S.t[e] == '\n') e++; else if (S.t[e] == '\r' && S.t[e + 1] == '\n') e += 2; } } sel(S.b, e); } replace(L"", 1, 0, 0); break;
    case UNDO: remember(&l); takeback(&l); break;
    case FORGET: forget(); break;
    case CLEAN: S.m = 0; break;
    case LIMIT: S.limit = 5 + x % 60; break;
    case READONLY: S.ro = x & 1; break;
    case CLEAR: if (!S.ro) replace(L"", 1, 0, 0); break;
    case PASTE: if (!S.ro) replace(L"PST", 1, 0, 1); break;
    case HANDLE_: if (!multi) break; word(&x, t); lstrcpyW(S.t, t); forget(); sel(0, 0); S.m = 0; break;
    }
}
static void did(int code)
{
    struct step *s; int a; unsigned x; if (nm >= MOST) return; s = &mine[nm++]; s->code = code; lstrcpynW(s->t, S.t, 260); s->a = min(S.a, S.b); s->b = max(S.a, S.b); s->m = S.m; s->u = S.count || S.out[0];
    if (code && depth < 2 && (a = choose(told++, &x)) >= 0) { depth++; model(a, x); depth--; }
}

/* ---- 一趟 */
static void make(void)
{
    ed = (ansi ? CreateWindowExA(0, "EDIT", "", WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL | (multi ? ES_MULTILINE | ES_AUTOVSCROLL : 0), 5, 5, 150, 60, p, (HMENU)7, 0, 0) : CreateWindowExW(0, L"EDIT", L"", WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL | (multi ? ES_MULTILINE | ES_AUTOVSCROLL : 0), 5, 5, 150, 60, p, (HMENU)7, 0, 0));
    SendMessageW(ed, WM_SETFONT, (WPARAM)f, 0); SetWindowTextW(ed, L"hello big world"); memset(&S, 0, sizeof S); lstrcpyW(S.t, L"hello big world"); S.limit = 30000;
}
static void line(const struct step *s) { char o[900], *q = o; const WCHAR *t; for (t = s->t; *t; t++) *t == '\r' ? (void)(*q++ = '\\', *q++ = 'r') : *t == '\n' ? (void)(*q++ = '\\', *q++ = 'n') : (void)(*q++ = (char)*t); *q = 0; printf("%x \"%s\" %u,%u m%d u%d", s->code, o, s->a, s->b, s->m, s->u); }
static void run(const char *name, int steps, int part)
{
    static const unsigned char w[] = { TYPE, TYPE, TYPE, TYPE, TYPE, SEND, SEND, SEND, PASTE, PASTE, BACK, BACK, UNDO, UNDO, UNDO, CLEAR, SEL, SEL, SEL, SEL, SEL, SELALL, TEXT, LIMIT, READONLY, FONT, SIZE_, HANDLE_, LOOK, ENTER, ENTER, DELETE_, FORGET };
    unsigned y = 4711 * part, hash = 0, x; int i, j, k, bad = 0, notes = 0, what; const unsigned char *b; wrongs = 0; make();
    for (i = 0; i < steps; i++) {
        what = w[rnd(&y) % sizeof w]; x = rnd(&y); seed = rnd(&y) * 32768 + rnd(&y); if (what == DELETE_ && !multi) what = BACK; if (what == ENTER && S.ro) what = TYPE; if (what == READONLY && rnd(&y) % 3) x &= ~1;
        nr = told = depth = 0; on = 1; act(what, x); on = 0;
        if (!IsWindow(ed)) { make(); continue; }
        see(0); if (kills) { if (S.limit) S.limit = 0; if (GetWindowTextLengthW(ed) > 200) SetWindowTextW(ed, L"short"); continue; }
        nm = told = depth = 0; model(what, x); did(0); notes += nr;
        for (j = 0; j < nr; j++) for (b = (const unsigned char *)real[j].t, k = 0; k < 2 * lstrlenW(real[j].t) + 2; k++) hash = hash * 33 + b[k] + real[j].code + real[j].a * 7 + real[j].b * 13 + real[j].m * 3 + real[j].u * 5;
        for (j = 0; j < nr && j < nm; j++) if (real[j].code != mine[j].code || lstrcmpW(real[j].t, mine[j].t) || real[j].a != mine[j].a || real[j].b != mine[j].b || real[j].m != mine[j].m || real[j].u != mine[j].u) break;
        if (j < nr || j < nm) { if (bad++ < 3) { printf("%s step %d (%d) note %d: ", name, i, what, j); if (j) { line(&real[j - 1]); printf(" / "); } j < nr ? line(&real[j]) : (void)printf("nothing"); printf(" / own "); j < nm ? line(&mine[j]) : (void)printf("nothing"); printf("\n"); } DestroyWindow(ed); make(); }
        if (lstrlenW(S.t) > 200) { DestroyWindow(ed); make(); }
    }
    if (kills) printf("%s: alive, %d handles wrong\n", name, wrongs); else printf("%s: %d steps %d notes hash %08x, %d wrong, %d handles wrong\n", name, steps, notes, hash, bad, wrongs); fflush(stdout); if (IsWindow(ed)) DestroyWindow(ed);
}
int main(int argc, char **argv)
{
    WNDCLASSW c = { 0 }; HGLOBAL g; int i, j; c.lpfnWndProc = proc; c.lpszClassName = L"nestr"; RegisterClassW(&c); SetErrorMode(SEM_NOGPFAULTERRORBOX | SEM_FAILCRITICALERRORS);
    p = CreateWindowW(L"nestr", L"r", WS_POPUP | WS_VISIBLE, 0, 0, 500, 400, 0, 0, 0, 0); f = CreateFontW(-13, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, 0, 0, NONANTIALIASED_QUALITY, 0, L"Courier New"); big = CreateFontW(-24, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, 0, 0, NONANTIALIASED_QUALITY, 0, L"Courier New");
    if (OpenClipboard(p)) { EmptyClipboard(); g = GlobalAlloc(GMEM_MOVEABLE, 20); lstrcpyW(GlobalLock(g), L"PST"); GlobalUnlock(g); SetClipboardData(CF_UNICODETEXT, g); CloseClipboard(); }
    /* 真机第 2 段第 479 步：只跑多行框，不起子进程。64 位第五版宽字组
       在真机崩溃，没有对应的步骤和总数。保留原来的模型，连偏差那一行一起核。 */
    if (argc == 2 && !strcmp(argv[1], "undo")) {
        multi = 1;
        if (sizeof(void *) == 4) run("v5 multi 2", 1000, 2);
        ansi = 1;
        run("v5 multi ansi 2", 1000, 2);
        ansi = 0;
        if (!(v6 = six())) return 1;
        run("v6 multi 2", 1000, 2);
        return 0;
    }
    if (argc == 2) return 1;
    if (argc > 1) { int k = atoi(argv[1]); char n[60]; kills = k & 1; if (k & 8) v6 = six(); multi = (k & 6) != 0; ansi = (k & 6) == 4; sprintf(n, "%s %s%s%s %s", v6 ? "v6" : "v5", multi ? "multi" : "line", ansi ? " ansi" : "", kills ? " destroy" : "", argv[2]); run(n, 1000, atoi(argv[2])); return 0; }
    for (i = 0; i < 16; i++) if ((i & 6) != 6 && (i & 12) != 12) for (j = 1; j <= 5; j++) {
        STARTUPINFOA si = { sizeof si }; PROCESS_INFORMATION pi; char cmd[600], me[500]; DWORD code; GetModuleFileNameA(0, me, 500); sprintf(cmd, "\"%s\" %d %d", me, i, j); fflush(stdout);
        if (!CreateProcessA(0, cmd, 0, 0, TRUE, 0, 0, 0, &si, &pi)) return 1; if (WaitForSingleObject(pi.hProcess, 60000)) TerminateProcess(pi.hProcess, 0xdead); WaitForSingleObject(pi.hProcess, 5000); GetExitCodeProcess(pi.hProcess, &code); if (code) printf("%d %d: exit %lx\n", i, j, code); CloseHandle(pi.hProcess); CloseHandle(pi.hThread); }
    return 0;
}
