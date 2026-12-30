/* SPDX-License-Identifier: MIT */
/* 微软 GetGuiResources、GDI Objects、User Objects。只建自己的对象。
 * 先热身再看增减，峰值要在两次查询之间建完、删完才问。 */
#define _WIN32_WINNT 0x0a00
#define UNICODE
#include <windows.h>
#include <stdio.h>
#include <string.h>

enum { N = 64 };
static HANDLE self;
static DWORD count(DWORD flag)
{
    return GetGuiResources(self, flag);
}

static void sample(const char *name, HANDLE process, DWORD flag)
{
    SetLastError(0xbeef);
    DWORD n = GetGuiResources(process, flag);
    DWORD error = GetLastError();
    printf("Gui/%s\t%lu %lu err=%lx\n", name, flag, n, error);
}

static HWND window(void)
{
    return CreateWindowW(L"Static", L"", WS_POPUP, 0, 0, 8, 8, NULL, NULL, NULL, NULL);
}

static LRESULT CALLBACK pass(int code, WPARAM w, LPARAM l)
{
    return CallNextHookEx(NULL, code, w, l);
}

/* 各组只看本组的增量。句柄的实数、系统库存和出错时的答复另问。 */
static void kinds(void)
{
    ACCEL key = {FVIRTKEY, 'A', 42};
    BYTE mask[32] = {0};
    HWND w = window();
    if (w) DestroyWindow(w);
#define CHECK(which, label, type, make, release) do { \
    DWORD before = count(which); \
    type h = (make); \
    DWORD during = count(which); \
    int ok = h && (release); \
    DWORD after = count(which); \
    printf("Gui/" label "\tok=%d delta=%ld left=%ld\n", !!ok, (LONG)(during-before), (LONG)(after-before)); \
} while (0)
    CHECK(0,"pen",HPEN,CreatePen(PS_SOLID,1,0),DeleteObject(h));
    CHECK(0,"brush",HBRUSH,CreateSolidBrush(42),DeleteObject(h));
    CHECK(0,"region",HRGN,CreateRectRgn(0,0,5,5),DeleteObject(h));
    CHECK(0,"bitmap",HBITMAP,CreateBitmap(8,8,1,1,NULL),DeleteObject(h));
    CHECK(0,"dc",HDC,CreateCompatibleDC(NULL),DeleteDC(h));
    CHECK(0,"font",HFONT,CreateFontW(12,0,0,0,0,0,0,0,0,0,0,0,0,L""),DeleteObject(h));
    CHECK(1,"menu",HMENU,CreateMenu(),DestroyMenu(h));
    CHECK(1,"popup",HMENU,CreatePopupMenu(),DestroyMenu(h));
    CHECK(1,"accel",HACCEL,CreateAcceleratorTableW(&key,1),DestroyAcceleratorTable(h));
    CHECK(1,"window",HWND,window(),DestroyWindow(h));
    CHECK(1,"icon",HICON,CreateIcon(NULL,16,16,1,1,mask,mask),DestroyIcon(h));
    CHECK(1,"cursor",HCURSOR,CreateCursor(NULL,0,0,16,16,mask,mask),DestroyCursor(h));
    CHECK(1,"batch",HDWP,BeginDeferWindowPos(1),EndDeferWindowPos(h));
    CHECK(1,"hook",HHOOK,SetWindowsHookExW(WH_GETMESSAGE,pass,NULL,GetCurrentThreadId()),UnhookWindowsHookEx(h));
    w = window();
    CHECK(1,"caret",BOOL,CreateCaret(w,NULL,1,8),DestroyCaret());
    if (w) DestroyWindow(w);
    DWORD before = count(0);
    GetStockObject(BLACK_BRUSH);
    GetSysColorBrush(COLOR_APPWORKSPACE);
    printf("Gui/stock\tdelta=%ld\n", (LONG)(count(0)-before));
}

static void peak(void)
{
    HMENU menus[N] = {0};
    HPEN pens[N] = {0};
    DWORD g = count(0), u = count(1);
    int ok = 1;
    for (int i=0; i<N; i++) {
        menus[i] = CreatePopupMenu();
        pens[i] = CreatePen(PS_SOLID,1,i);
        if (!menus[i] || !pens[i]) ok=0;
    }
    for (int i=0; i<N; i++) {
        if (!DestroyMenu(menus[i])) ok=0;
        if (!DeleteObject(pens[i])) ok=0;
    }
    DWORD gp = count(GR_GDIOBJECTS_PEAK), up = count(GR_USEROBJECTS_PEAK);
    printf("Gui/peak\tok=%d gdi=%d user=%d freed=%d\n",ok,gp>=g+N,up>=u+N,count(0)==g && count(1)==u);
    HMENU a = CreateMenu(), b = CreatePopupMenu(), c = CreatePopupMenu();
    ok = AppendMenuW(a,MF_POPUP,(UINT_PTR)b,L"b") && AppendMenuW(b,MF_POPUP,(UINT_PTR)c,L"c");
    DWORD full = count(1);
    ok = ok && RemoveMenu(b,0,MF_BYPOSITION) && DestroyMenu(a);
    DWORD one = count(1);
    ok = ok && DestroyMenu(c) && !DestroyMenu(c);
    printf("Gui/tree\tok=%d full=%ld detached=%ld left=%ld\n",!!ok,(LONG)(full-u),(LONG)(one-u),(LONG)(count(1)-u));
}

/* 两条线程按事件交班。主线程用真句柄和伪句柄看另一条线程持有的对象。 */
static HANDLE ready, done;
static DWORD WINAPI worker(void *arg)
{
    HBRUSH brush = CreateSolidBrush(1);
    HMENU menu = CreateMenu();
    (void)arg;
    SetEvent(ready);
    DWORD wait = WaitForSingleObject(done,5000);
    return !(DeleteObject(brush) && DestroyMenu(menu) && wait==WAIT_OBJECT_0);
}

static void sharing(void)
{
    HANDLE real = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION,FALSE,GetCurrentProcessId());
    ready = CreateEventW(NULL,FALSE,FALSE,NULL);
    done = CreateEventW(NULL,FALSE,FALSE,NULL);
    DWORD g=count(0), u=count(1), result=1;
    HANDLE thread = CreateThread(NULL,0,worker,NULL,0,NULL);
    int ok = real && thread && WaitForSingleObject(ready,5000)==WAIT_OBJECT_0;
    DWORD a=count(0), b=count(1);
    int same = GetGuiResources(real,0)==a && GetGuiResources(real,1)==b;
    SetEvent(done);
    if (thread && WaitForSingleObject(thread,6000)==WAIT_OBJECT_0) GetExitCodeThread(thread,&result);
    printf("Gui/thread\tok=%d gdi=%ld user=%ld real=%d freed=%d\n",ok && !result,(LONG)(a-g),(LONG)(b-u),same,count(0)==g && count(1)==u);
    if (thread) CloseHandle(thread);
    if (real) CloseHandle(real);
    CloseHandle(ready);
    CloseHandle(done);
}

int main(int argc, char **argv)
{
    self = GetCurrentProcess();
    int check = argc>1 && !strcmp(argv[1],"check");
    if (!check) {
        sample("first",self,0);
        sample("first",self,1);
    }
    peak();
    sharing();
    if (!check) {
        kinds();
        sample("badflag",self,3);
        sample("null",NULL,1);
        HANDLE limited = OpenProcess(SYNCHRONIZE,FALSE,GetCurrentProcessId());
        if (limited) {
            sample("sync",limited,1);
            CloseHandle(limited);
        }
    }
    return 0;
}
