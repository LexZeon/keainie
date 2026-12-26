// SPDX-License-Identifier: MIT
/* SetWindowSubclass、GetWindowSubclass、RemoveWindowSubclass、DefSubclassProc 在别的线程上叫：文档「SetWindowSubclass」说不能跨线程套。
   别的线程同时一直叫装、摘（都不成）时消息还都到得了底。
   自己的线程一直装、别的线程一直摘，真 Windows 自己也会丢消息、会崩，不收在这里。5 是自带的公共控件，6 是写在清单里的第 6 版。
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
typedef BOOL(WINAPI *Set)(HWND, SUBCLASSPROC, UINT_PTR, DWORD_PTR);
typedef BOOL(WINAPI *Get)(HWND, SUBCLASSPROC, UINT_PTR, DWORD_PTR *);
typedef BOOL(WINAPI *Remove)(HWND, SUBCLASSPROC, UINT_PTR);
typedef LRESULT(WINAPI *Def)(HWND, UINT, WPARAM, LPARAM);
static Set set;
static Get get;
static Remove rem;
static Def def;
static HWND window;
static int first, second, base, version;
static volatile LONG stop;

static LRESULT CALLBACK bottom(HWND h, UINT m, WPARAM w, LPARAM l) { return m == WM_APP ? base++, 77 : DefWindowProcW(h, m, w, l); }
static LRESULT CALLBACK one(HWND h, UINT m, WPARAM w, LPARAM l, UINT_PTR id, DWORD_PTR r) { return m == WM_APP ? first++ : 0, def(h, m, w, l); }
static LRESULT CALLBACK two(HWND h, UINT m, WPARAM w, LPARAM l, UINT_PTR id, DWORD_PTR r) { return m == WM_APP ? second++ : 0, def(h, m, w, l); }
static void ask(const char *name)
{
    int r;
    first = second = base = 0, r = (int)SendMessageW(window, WM_APP, 0, 0);
    printf("%d %s one %d two %d bottom %d answer %d\n", version, name, first, second, base, r), fflush(stdout);
}
/* 装、问、摘、往下传各叫一遍 */
static DWORD WINAPI calls(void *name)
{
    DWORD_PTR r = 9;
    BOOL ok;
    SetLastError(1234), ok = set(window, one, 1, 5), printf("%d %s set_new %d error %lu\n", version, (char *)name, ok, GetLastError());
    SetLastError(1234), ok = get(window, one, 1, &r), printf("%d %s get_new %d %d error %lu\n", version, (char *)name, ok, (int)r, GetLastError()), r = 9;
    SetLastError(1234), ok = set(window, two, 2, 6), printf("%d %s set_again %d error %lu\n", version, (char *)name, ok, GetLastError());
    SetLastError(1234), ok = get(window, two, 2, &r), printf("%d %s get_old %d %d error %lu\n", version, (char *)name, ok, (int)r, GetLastError());
    SetLastError(1234), ok = rem(window, two, 2), printf("%d %s remove_old %d error %lu\n", version, (char *)name, ok, GetLastError());
    SetLastError(1234), ok = rem(window, two, 9), printf("%d %s remove_none %d error %lu\n", version, (char *)name, ok, GetLastError());
    base = 0, r = def(window, WM_APP, 0, 0), printf("%d %s def %d bottom %d\n", version, (char *)name, (int)r, base), fflush(stdout);
    return 0;
}
static DWORD WINAPI spin(void *x)
{
    int i;
    for (i = 0; i < 300000 && !stop; i++) set(window, one, 1, i), rem(window, one, 1);
    return 0;
}
int main(void)
{
    WNDCLASSW c = { 0 };
    c.lpfnWndProc = bottom, c.lpszClassName = L"subthread", RegisterClassW(&c);
    for (version = 5; version <= 6; version++) {
        HMODULE m;
        HANDLE t;
        int i, lost = 0;
        if (version == 6 && !six()) return 1;
        m = LoadLibraryW(L"comctl32.dll");
        set = (Set)GetProcAddress(m, MAKEINTRESOURCEA(410)), get = (Get)GetProcAddress(m, MAKEINTRESOURCEA(411));
        rem = (Remove)GetProcAddress(m, MAKEINTRESOURCEA(412)), def = (Def)GetProcAddress(m, MAKEINTRESOURCEA(413));
        window = CreateWindowExW(0, L"subthread", L"x", WS_POPUP, 0, 0, 10, 10, 0, 0, 0, 0);
        t = CreateThread(0, 0, calls, "bare", 0, 0), WaitForSingleObject(t, 5000), CloseHandle(t), ask("bare_after");
        set(window, two, 2, 4), ask("own"), t = CreateThread(0, 0, calls, "other", 0, 0), WaitForSingleObject(t, 5000), CloseHandle(t);
        ask("other_after"), calls("same"), ask("same_after");
        rem(window, one, 1), set(window, two, 2, 4), stop = 0;
        t = CreateThread(0, 0, spin, 0, 0, 0);
        for (i = 0; i < 20000; i++) lost += SendMessageW(window, WM_APP, 0, 0) != 77;
        stop = 1, WaitForSingleObject(t, 5000), CloseHandle(t), printf("%d busy lost %d\n", version, lost), ask("busy_after");
        DestroyWindow(window);
    }
    return 0;
}
