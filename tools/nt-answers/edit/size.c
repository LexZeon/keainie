// SPDX-License-Identifier: MIT
/* 边距比窗口还大时，写字的框怎么定；空窗口
   库：-lgdi32 */
#include <windows.h>
#include <commctrl.h>
#include <stdio.h>
#include <string.h>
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
static HWND p;
static void m(HWND e, const char *w) { RECT r; SendMessageW(e, EM_GETRECT, 0, (LPARAM)&r); printf(" %s(%ld,%ld,%ld,%ld)", w, r.left, r.top, r.right, r.bottom); }
static void body(const char *v)
{
    static const struct { int l, r; } mg[] = { { 30, 40 }, { 5, 6 }, { 0, 0 }, { 0, 50 }, { 50, 0 } }; HFONT a = CreateFontW(-20, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, 0, 0, NONANTIALIASED_QUALITY, 0, L"Arial"); DWORD st[] = { 0, ES_MULTILINE }; int k, i, w, x; HWND e; char n[20];
    for (x = 0; x < 2; x++) for (k = 0; k < 2; k++) for (i = 0; i < 5; i++) {
        e = CreateWindowExW(x ? WS_EX_CLIENTEDGE : 0, L"EDIT", L"abc", WS_CHILD | WS_VISIBLE | st[k], 0, 0, 200, 80, p, 0, 0, 0); SendMessageW(e, WM_SETFONT, (WPARAM)a, 0); SendMessageW(e, EM_SETMARGINS, 3, MAKELONG(mg[i].l, mg[i].r)); printf("%s edge%d kind%d margins %d %d", v, x, k, mg[i].l, mg[i].r); m(e, "set");
        for (w = 90; w >= 60; w--) { sprintf(n, "w%d", w); MoveWindow(e, 0, 0, w, 80, 1); m(e, n); } for (w = 24; w >= 0; w--) { sprintf(n, "w%d", w); MoveWindow(e, 0, 0, w, 80, 1); m(e, n); } MoveWindow(e, 0, 0, 60, 80, 1); m(e, "w60"); MoveWindow(e, 0, 0, 0, 0, 1); m(e, "zero"); SendMessageW(e, EM_SETMARGINS, 3, MAKELONG(3, 4)); m(e, "margins"); SendMessageW(e, WM_SETFONT, (WPARAM)a, 0); m(e, "font"); MoveWindow(e, 0, 0, 200, 80, 1); m(e, "back"); printf("\n"); DestroyWindow(e);
        e = CreateWindowExW(x ? WS_EX_CLIENTEDGE : 0, L"EDIT", L"abc", WS_CHILD | WS_VISIBLE | st[k], 0, 0, 0, 0, p, 0, 0, 0); printf("%s empty edge%d kind%d", v, x, k); m(e, "new"); SendMessageW(e, WM_SETFONT, (WPARAM)a, 0); m(e, "font"); SendMessageW(e, EM_SETMARGINS, 3, MAKELONG(mg[i].l, mg[i].r)); m(e, "margins"); MoveWindow(e, 0, 0, 77, 0, 1); m(e, "w77"); MoveWindow(e, 0, 0, 77, 9, 1); m(e, "h9"); MoveWindow(e, 0, 0, 200, 80, 1); m(e, "back"); printf("\n"); DestroyWindow(e); }
    fflush(stdout);
}
int main(void) { p = CreateWindowW(L"#32770", L"r", WS_POPUP | WS_VISIBLE, 0, 0, 500, 400, 0, 0, 0, 0); body("v5"); if (six()) body("v6"); return 0; }
