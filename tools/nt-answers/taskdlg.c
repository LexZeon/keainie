// SPDX-License-Identifier: MIT
// 任务对话框（TaskDialogIndirect）摆多大、放着不动时还收多少条消息。
// Learn「TASKDIALOGCONFIG」。每种开 700 毫秒，自己关掉。
// gcc -O2 taskdlg.c -o taskdlg.exe -lcomctl32 -lgdi32
#include <windows.h>
#include <commctrl.h>
#include <stdio.h>

static const char manifest[] =
"<assembly xmlns='urn:schemas-microsoft-com:asm.v1' manifestVersion='1.0'><dependency><dependentAssembly>"
"<assemblyIdentity type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' "
"publicKeyToken='6595b64144ccf1df' language='*'/></dependentAssembly></dependency></assembly>";
static HWND box;
static UINT paints, sizes, others;
static WNDPROC old;
static WCHAR body[200000];

static LRESULT CALLBACK watch(HWND w, UINT m, WPARAM a, LPARAM b)
{
    if (m == WM_PAINT) paints++; else if (m == WM_SIZE || m == WM_WINDOWPOSCHANGED) sizes++; else others++;
    return CallWindowProcW(old, w, m, a, b);
}
static DWORD born;
static HRESULT CALLBACK tell(HWND w, UINT n, WPARAM a, LPARAM b, LONG_PTR which)
{
    static int calm;
    (void)b;
    if (n == TDN_DIALOG_CONSTRUCTED)
    {
        box = w; calm = 0; born = GetTickCount();
        old = (WNDPROC)SetWindowLongPtrW(w, GWLP_WNDPROC, (LONG_PTR)watch);
    }
    if (n == TDN_TIMER)
    {
        // 头 400 毫秒让它摆好，后 600 毫秒不该再有画和改大小
        if (!calm && GetTickCount() - born > 400) { calm = 1; paints = sizes = others = 0; born = GetTickCount(); }
        else if (calm && GetTickCount() - born > 600)
        {
            RECT r, work; MONITORINFO i = {sizeof(i)};
            GetWindowRect(w, &r);
            GetMonitorInfoW(MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST), &i); work = i.rcWork;
            printf("%d/size\t%ld %ld\n", (int)which, r.right - r.left, r.bottom - r.top);
            printf("%d/fits\t%d\n", (int)which, r.top >= work.top && r.bottom <= work.bottom && r.left >= work.left && r.right <= work.right);
            printf("%d/calm\tpaint=%d size=%d\n", (int)which, paints > 3, sizes > 3);
            fflush(stdout);
            SendMessageW(w, TDM_CLICK_BUTTON, IDCANCEL, 0);
            born = GetTickCount() + 100000;
        }
    }
    (void)a;
    return S_OK;
}

int main(void)
{
    static const int lines[] = {0, 1, 5, 30, 60, 200, 1000};
    char dir[MAX_PATH], path[MAX_PATH]; DWORD n; ULONG_PTR cookie; HANDLE f, ctx;
    ACTCTXA c = {sizeof(c)};
    HRESULT (WINAPI *show)(const TASKDIALOGCONFIG *, int *, int *, BOOL *);
    GetTempPathA(sizeof(dir), dir); GetTempFileNameA(dir, "td", 0, path);
    f = CreateFileA(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL); WriteFile(f, manifest, sizeof(manifest) - 1, &n, NULL); CloseHandle(f);
    c.lpSource = path; ctx = CreateActCtxA(&c); ActivateActCtx(ctx, &cookie); DeleteFileA(path);
    show = (void *)GetProcAddress(LoadLibraryW(L"comctl32.dll"), "TaskDialogIndirect");
    if (!show) { puts("没有 TaskDialogIndirect"); return 1; }
    for (int where = 0; where < 4; where++) for (unsigned i = 0; i < ARRAYSIZE(lines); i++)
    {
        TASKDIALOGCONFIG t = {sizeof(t)}; int hit = 0, id = where * 10 + i; HRESULT hr; WCHAR *p = body;
        *p = 0;
        for (int k = 0; k < lines[i]; k++) p += wsprintfW(p, L"   at Some.Long.Namespace.Of.A.Program.Method%d(Int32 value, String text)\r\n", k);
        t.dwFlags = TDF_CALLBACK_TIMER | TDF_ALLOW_DIALOG_CANCELLATION; t.pfCallback = tell; t.lpCallbackData = id;
        t.pszWindowTitle = L"Title"; t.pszMainInstruction = L"Something happened"; t.dwCommonButtons = TDCBF_CLOSE_BUTTON;
        t.pszContent = where == 0 && lines[i] ? body : L"Content";
        if (where == 1) { t.pszExpandedInformation = body; t.dwFlags |= TDF_EXPANDED_BY_DEFAULT; }
        if (where == 2) { t.pszExpandedInformation = body; t.dwFlags |= TDF_EXPANDED_BY_DEFAULT | TDF_EXPAND_FOOTER_AREA; }
        if (where == 3) { t.pszExpandedInformation = body; t.dwFlags |= TDF_SIZE_TO_CONTENT; }
        hr = show(&t, &hit, NULL, NULL);
        printf("%d/done\t%08lx %d\n", id, hr, hit); fflush(stdout);
    }
    puts("END");
    return 0;
}
