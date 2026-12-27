// SPDX-License-Identifier: MIT
// Learn「TASKDIALOGCONFIG」「TDN_EXPANDO_BUTTON_CLICKED」「EnumChildWindows」。
// 问真 Windows：指定宽度和按内容定宽一起给谁算数？展开、再收起，按钮移到哪里？
// gcc -O2 taskdlg2.c -o taskdlg2.exe -lcomctl32 -lgdi32
// 不带参数跑全部，perf 只跑计时组（时间截止 TDN_CREATED，随后验字数和滚动）。坐标是相对对话框客户区的左、上、宽、高，顶层是屏幕坐标。
#include <windows.h>
#include <commctrl.h>
#include <stdio.h>
#include <string.h>

static const char manifest[] =
"<assembly xmlns='urn:schemas-microsoft-com:asm.v1' manifestVersion='1.0'><dependency><dependentAssembly>"
"<assemblyIdentity type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' "
"publicKeyToken='6595b64144ccf1df' language='*'/></dependentAssembly></dependency></assembly>";
static WCHAR body[900000];
static HWND box, toggle;
static int step, child, changed, timing, expanded, phase, paint;
static LARGE_INTEGER start, freq;

static BOOL CALLBACK describe(HWND w, LPARAM id)
{
    RECT r;
    char cls[96] = "", title[64] = "";
    SCROLLINFO si = {sizeof(si), SIF_RANGE | SIF_PAGE | SIF_POS};
    GetWindowRect(w, &r);
    if (w != box) MapWindowPoints(NULL, box, (POINT *)&r, 2);
    GetClassNameA(w, cls, sizeof(cls));
    if (!lstrcmpiA(cls, "Button")) GetWindowTextA(w, title, sizeof(title));
    if (w != box && (!strcmp(title, "&Details") || !strcmp(title, "&Dismiss details"))) toggle = w;
    GetScrollInfo(w, SB_VERT, &si);
    printf("%d/%d/%d\t%s id=%d visible=%d style=%08lx length=%d rect=%ld,%ld,%ld,%ld scroll=%d,%d,%u,%d\n",
           (int)id, step, child++, cls, GetDlgCtrlID(w), IsWindowVisible(w), GetWindowLongW(w, GWL_STYLE), GetWindowTextLengthW(w),
           r.left, r.top, r.right-r.left, r.bottom-r.top, si.nMin, si.nMax, si.nPage, si.nPos);
    return TRUE;
}

// Learn「WM_VSCROLL」：SB_BOTTOM 应该可以到最后一页。真机可能没有独立的文本窗口。
static BOOL CALLBACK bottom(HWND w, LPARAM id)
{
    SCROLLINFO si = {sizeof(si), SIF_RANGE | SIF_PAGE | SIF_POS};
    int length = GetWindowTextLengthW(w);
    if (length > 32767 || (GetWindowLongW(w, GWL_STYLE) & WS_VSCROLL))
    {
        static WCHAR readback[ARRAYSIZE(body)];
        int got = GetWindowTextW(w, readback, ARRAYSIZE(readback));
        SendMessageW(w, WM_VSCROLL, SB_BOTTOM, 0);
        UpdateWindow(w);
        GetScrollInfo(w, SB_VERT, &si);
        printf("%d/end\tlength=%d got=%d equal=%d pos=%d last=%d\n", (int)id, length, got,
               got == lstrlenW(body) && !lstrcmpW(body, readback), si.nPos, si.nMax + 1 - (int)si.nPage);
    }
    return TRUE;
}

// Learn「WM_PAINT」：没有更新区就不用 BeginPaint。paint 参数单跑这题，
// 在真实的任务对话框上只要一次内部重画，限取 64 次，防止空转饿死关框用的计时器。
static WNDPROC old;
static LRESULT CALLBACK watch(HWND w, UINT m, WPARAM a, LPARAM b)
{
    if (m == WM_PAINT && !GetUpdateRect(w, NULL, FALSE)) return 0;
    return CallWindowProcW(old, w, m, a, b);
}

static void internal_paint(HWND w)
{
    MSG msg;
    int count = 0;
    UpdateWindow(w);
    old = (WNDPROC)SetWindowLongPtrW(w, GWLP_WNDPROC, (LONG_PTR)watch);
    if (!old) { puts("paint/subclass\tfailed"); return; }
    RedrawWindow(w, NULL, NULL, RDW_INTERNALPAINT | RDW_NOCHILDREN);
    while (count < 64 && PeekMessageW(&msg, w, WM_PAINT, WM_PAINT, PM_REMOVE))
    {
        count++;
        DispatchMessageW(&msg);
    }
    printf("paint/internal\tcount=%d pending=%d\n", count, GetUpdateRect(w, NULL, FALSE));
    RedrawWindow(w, NULL, NULL, RDW_NOINTERNALPAINT | RDW_NOCHILDREN);
    SetWindowLongPtrW(w, GWLP_WNDPROC, (LONG_PTR)old);
}

static HRESULT CALLBACK tell(HWND w, UINT n, WPARAM a, LPARAM b, LONG_PTR id)
{
    LARGE_INTEGER now;
    (void)b;
    if (n == TDN_CREATED)
    {
        QueryPerformanceCounter(&now);
        printf("%d/created_us\t%lld\n", (int)id, (now.QuadPart-start.QuadPart)*1000000/freq.QuadPart);
        fflush(stdout);
        if (timing)
        {
            box = w; child = 0;
            describe(w, id);
            EnumChildWindows(w, describe, id);
            EnumChildWindows(w, bottom, id);
            PostMessageW(w, TDM_CLICK_BUTTON, IDCANCEL, 0);
        }
    }
    if (n == TDN_EXPANDO_BUTTON_CLICKED) { expanded = !!a; changed++; }
    if (n != TDN_TIMER || timing) return S_OK;
    // 留时间给展开动画。控件没有单独的 HWND 时用同一个助记键，没收到通知就明说。
    if (++phase < 2) return S_OK;
    phase = 0;
    if (paint)
    {
        internal_paint(w);
        SendMessageW(w, TDM_CLICK_BUTTON, IDCANCEL, 0);
        return S_OK;
    }
    box = w; toggle = NULL; child = 0;
    printf("%d/%d/state\texpanded=%d changes=%d\n", (int)id, step, expanded, changed);
    describe(w, id);
    EnumChildWindows(w, describe, id);
    fflush(stdout);
    if (step == 2 || id < 10 || !body[0] || changed != step)
    {
        if (changed != step) printf("%d/missing\t%d\n", (int)id, step);
        SendMessageW(w, TDM_CLICK_BUTTON, IDCANCEL, 0);
    }
    else
    {
        step++;
        if (toggle) SendMessageW(toggle, BM_CLICK, 0, 0);
        else PostMessageW(w, WM_SYSCHAR, 'd', 0x20000001);
    }
    return S_OK;
}

int main(int argc, char **argv)
{
    static const struct { int lines, flags, width; } cases[] = {
        {0}, {1}, {5}, {30}, {60}, {200}, {1,TDF_SIZE_TO_CONTENT}, {30,TDF_SIZE_TO_CONTENT},
        {5,0,120}, {30,0,300},
        {1}, {30}, {200}, {200,TDF_EXPANDED_BY_DEFAULT}, {200,TDF_EXPAND_FOOTER_AREA},
        {30,TDF_EXPAND_FOOTER_AREA|TDF_EXPANDED_BY_DEFAULT}, {1,TDF_SIZE_TO_CONTENT},
        {200,TDF_SIZE_TO_CONTENT}, {200,TDF_SIZE_TO_CONTENT|TDF_EXPAND_FOOTER_AREA},
        {200,0,120}, {200,0,300}, {200,0,800}, {200,TDF_SIZE_TO_CONTENT,300},
        {200,TDF_EXPAND_FOOTER_AREA,300}, {0}, {200,TDF_ENABLE_HYPERLINKS},
        {200,TDF_EXPANDED_BY_DEFAULT}, {200,TDF_EXPANDED_BY_DEFAULT|TDF_EXPAND_FOOTER_AREA},
        {5,TDF_EXPANDED_BY_DEFAULT|TDF_EXPAND_FOOTER_AREA}, {30,TDF_EXPANDED_BY_DEFAULT,300}
    };
    MONITORINFO mi = {sizeof(mi)};
    char dir[MAX_PATH], path[MAX_PATH]; DWORD n; ULONG_PTR cookie; HANDLE f, ctx;
    ACTCTXA c = {sizeof(c)};
    HRESULT (WINAPI *show)(const TASKDIALOGCONFIG *, int *, int *, BOOL *);
    if (!GetTempPathA(sizeof(dir), dir) || !GetTempFileNameA(dir, "td", 0, path)) return 1;
    f = CreateFileA(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    if (f == INVALID_HANDLE_VALUE) return 1;
    if (!WriteFile(f, manifest, sizeof(manifest) - 1, &n, NULL) || n != sizeof(manifest) - 1)
    {
        CloseHandle(f); DeleteFileA(path); return 1;
    }
    CloseHandle(f);
    c.lpSource = path; ctx = CreateActCtxA(&c); DeleteFileA(path);
    if (ctx == INVALID_HANDLE_VALUE || !ActivateActCtx(ctx, &cookie)) return 1;
    show = (void *)GetProcAddress(LoadLibraryW(L"comctl32.dll"), "TaskDialogIndirect");
    if (!show) { puts("没有 TaskDialogIndirect"); return 1; }
    GetMonitorInfoW(MonitorFromWindow(NULL, MONITOR_DEFAULTTOPRIMARY), &mi);
    printf("work\t%ld %ld %ld %ld\n", mi.rcWork.left, mi.rcWork.top, mi.rcWork.right, mi.rcWork.bottom);
    QueryPerformanceFrequency(&freq);
    paint = argc > 1 && !strcmp(argv[1], "paint");
    for (int i = 0; i < (int)ARRAYSIZE(cases)+4; i++)
    {
        TASKDIALOGCONFIG t = {sizeof(t)};
        int hit = 0, k = i - (int)ARRAYSIZE(cases);
        WCHAR *p = body;
        HRESULT hr;
        if (paint && i != 13) continue;
        timing = k >= 0;
        if (!timing && argc > 1 && !strcmp(argv[1], "perf")) continue;
        int lines = timing ? (k ? 10000 : 1) : cases[i].lines;
        *p = 0;
        for (int j = 0; j < lines; j++)
            p += wsprintfW(p, L"   at Some.Long.Namespace.Of.A.Program.Method%d(Int32 value, String text)\r\n", j);
        step = changed = phase = 0;
        t.dwFlags = TDF_ALLOW_DIALOG_CANCELLATION | (timing ? TDF_EXPANDED_BY_DEFAULT : TDF_CALLBACK_TIMER | cases[i].flags);
        expanded = !!(t.dwFlags & TDF_EXPANDED_BY_DEFAULT);
        t.cxWidth = timing ? 0 : cases[i].width;
        t.pfCallback = tell; t.lpCallbackData = i;
        t.pszWindowTitle = L"Title"; t.pszMainInstruction = L"Something happened"; t.dwCommonButtons = TDCBF_CLOSE_BUTTON;
        t.pszContent = i < 10 && lines ? body : L"Content";
        if (i == 25) t.pszContent = L"<a href=\"https://example.invalid/\">Content</a>";
        if (i == 26 || i == 27) t.pszContent = body;
        if (i == 28) lstrcpyW(body, L"短行\n第二行\n\n第四行\n第五行");
        if (i == 29) for (WCHAR *q = body; *q; q++) if (*q == '\r' || *q == '\n') *q = ' ';
        if (i == 23) t.pszFooter = L"Footer";
        if (i >= 10)
        {
            t.pszExpandedInformation = body;
            t.pszCollapsedControlText = L"&Details"; t.pszExpandedControlText = L"&Dismiss details";
        }
        printf("%d/input\tlines=%d flags=%x width=%u\n", i, lines, t.dwFlags, t.cxWidth);
        fflush(stdout);
        QueryPerformanceCounter(&start);
        hr = show(&t, &hit, NULL, NULL);
        printf("%d/done\t%08lx %d\n", i, hr, hit);
    }
    DeactivateActCtx(0, cookie);
    ReleaseActCtx(ctx);
    puts("END");
    return 0;
}
