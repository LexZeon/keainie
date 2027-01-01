/* 滑块多长多宽、槽在哪：各种粗细、各种样式，五版六版各问一遍 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <commctrl.h>
#include <stdio.h>
#include <string.h>
static void act(void)
{
    char p[MAX_PATH], f[MAX_PATH]; ULONG_PTR ck; FILE *o; ACTCTXA ac = {sizeof(ac)};
    GetTempPathA(MAX_PATH, p); snprintf(f, MAX_PATH, "%sthumbs.manifest", p); o = fopen(f, "w");
    fprintf(o, "<?xml version='1.0' encoding='UTF-8' standalone='yes'?><assembly xmlns='urn:schemas-microsoft-com:asm.v1' manifestVersion='1.0'><dependency><dependentAssembly><assemblyIdentity type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'/></dependentAssembly></dependency></assembly>");
    fclose(o); ac.lpSource = f; ActivateActCtx(CreateActCtxA(&ac), &ck); DeleteFileA(f);
}
int main(int argc, char **argv)
{
    static const struct { const char *name; DWORD style; } st[] = {{"bottom", 0}, {"bottom, no ticks", TBS_NOTICKS}, {"top", TBS_TOP}, {"top, no ticks", TBS_TOP | TBS_NOTICKS}, {"both", TBS_BOTH}, {"both, no ticks", TBS_BOTH | TBS_NOTICKS}, {"selection", TBS_ENABLESELRANGE}, {"both, selection", TBS_BOTH | TBS_ENABLESELRANGE}, {"fixed", TBS_FIXEDLENGTH}, {"fixed, selection", TBS_FIXEDLENGTH | TBS_ENABLESELRANGE}};
    static const int sizes[] = {0, 3, 6, 9, 10, 12, 15, 18, 20, 21, 22, 23, 24, 25, 26, 27, 28, 30, 32, 40, 80};
    HWND w, bar; unsigned i, k, v; INITCOMMONCONTROLSEX icc = {sizeof(icc), ICC_BAR_CLASSES};
    if (argc > 1 && !strcmp(argv[1], "six")) act();
    { HMODULE h = LoadLibraryW(L"comctl32.dll"); BOOL (WINAPI *init)(const INITCOMMONCONTROLSEX *) = (void *)GetProcAddress(h, "InitCommonControlsEx"); init(&icc); }
    w = CreateWindowExW(0, L"STATIC", L"a", WS_OVERLAPPEDWINDOW, 40, 40, 400, 300, 0, 0, 0, 0);
    for (v = 0; v < 2; v++) for (i = 0; i < sizeof(st) / sizeof(*st); i++) for (k = 0; k < sizeof(sizes) / sizeof(*sizes); k++) {
        RECT t, c; int n = sizes[k];
        bar = CreateWindowExW(0, TRACKBAR_CLASSW, L"", WS_CHILD | st[i].style | (v ? TBS_VERT : 0), 0, 0, v ? n : 160, v ? 160 : n, w, 0, 0, 0);
        SendMessageW(bar, TBM_SETRANGE, TRUE, MAKELONG(0, 20)); SendMessageW(bar, TBM_SETPOS, TRUE, 7); SendMessageW(bar, TBM_GETTHUMBRECT, 0, (LPARAM)&t); SendMessageW(bar, TBM_GETCHANNELRECT, 0, (LPARAM)&c);
        printf("%s%s %d: length %d thumb %ld %ld %ld %ld channel %ld %ld %ld %ld\n", v ? "upright " : "", st[i].name, n, (int)SendMessageW(bar, TBM_GETTHUMBLENGTH, 0, 0), t.left, t.top, t.right, t.bottom, c.left, c.top, c.right, c.bottom);
        DestroyWindow(bar);
    }
    return 0;
}
