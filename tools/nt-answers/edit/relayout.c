// SPDX-License-Identifier: MIT
/* 折行的编辑框来回换宽窄，内存涨不涨：改大小、EM_SETRECT、只重画、换整段字各来回十回，数进程所有堆里占着的块（HeapWalk），多出来超过二十块算涨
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
static int blocks(void)
{
    HANDLE h[64]; DWORD count = GetProcessHeaps(64, h), i; int n = 0;
    for (i = 0; i < count && i < 64; i++)
    {
        PROCESS_HEAP_ENTRY e; memset(&e, 0, sizeof(e)); HeapLock(h[i]);
        while (HeapWalk(h[i], &e)) if (e.wFlags & PROCESS_HEAP_ENTRY_BUSY) n++;
        HeapUnlock(h[i]);
    }
    return n;
}
static void once(HWND e, int way, const WCHAR *t)
{
    RECT narrow = { 0, 0, 200, 390 }, wide = { 0, 0, 290, 390 }; int w;
    if (way == 0) { InvalidateRect(e, NULL, TRUE); UpdateWindow(e); }
    if (way == 1)
    {
        for (w = 200; w <= 700; w += 50) { MoveWindow(e, 0, 0, w, 400, TRUE); UpdateWindow(e); }
        for (w = 700; w >= 200; w -= 50) { MoveWindow(e, 0, 0, w, 400, TRUE); UpdateWindow(e); }
    }
    if (way == 2) { SendMessageW(e, EM_SETRECT, 0, (LPARAM)&narrow); UpdateWindow(e); SendMessageW(e, EM_SETRECT, 0, (LPARAM)&wide); UpdateWindow(e); }
    if (way == 3) { SetWindowTextW(e, t); UpdateWindow(e); SendMessageW(e, EM_SETSEL, 40, 1200); SendMessageW(e, WM_CHAR, 8, 1); UpdateWindow(e); }
}
int main(void)
{
    static const char *const ways[] = { "paint", "resize", "setrect", "delete lines" };
    static WCHAR t[3000]; int v, w, k, i, before, more; HWND parent, e; setvbuf(stdout, NULL, _IONBF, 0);
    for (v = 5; v <= 6; v++)
    {
        if (v == 6 && !six()) { printf("no version 6\n"); return 1; }
        parent = CreateWindowW(L"STATIC", L"", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0, 0, 900, 600, NULL, NULL, NULL, NULL);
        for (k = 0; k < 2; k++) for (w = 0; w < ARRAYSIZE(ways); w++)
        {
            t[0] = 0; for (i = 0; i < 300; i++) lstrcatW(t, k && i % 7 == 6 ? L"word\r\n" : L"word nr ");
            e = CreateWindowW(L"EDIT", t, WS_CHILD | WS_VISIBLE | ES_MULTILINE | ES_AUTOVSCROLL, 0, 0, 300, 400, parent, NULL, NULL, NULL); UpdateWindow(e);
            for (i = 0; i < 2; i++) once(e, w, t);
            before = blocks(); for (i = 0; i < 10; i++) once(e, w, t); more = blocks() - before;
            if (more > 20) printf("v%d %s %s: %d blocks more\n", v, k ? "paragraphs" : "one paragraph", ways[w], more);
            else printf("v%d %s %s: does not grow\n", v, k ? "paragraphs" : "one paragraph", ways[w]);
            DestroyWindow(e);
        }
        DestroyWindow(parent);
    }
    return 0;
}
