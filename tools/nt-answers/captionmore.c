/* SPDX-License-Identifier: MIT
 * 文档「WM_GETTITLEBARINFOEX」「WM_NCHITTEST」「WM_NCRBUTTONUP」「WM_NCLBUTTONDBLCLK」。
 * 隐藏窗口，不动光标。在 WM_CONTEXTMENU 截住菜单，不让它弹出。-luser32 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>

static LRESULT CALLBACK record(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (m == WM_CONTEXTMENU || m == WM_SYSCOMMAND || m == WM_CLOSE) {
        printf(" %x:%x:%x", m, wp == (WPARAM)w ? 1 : (unsigned)wp, (unsigned)lp);
        return 0;
    }
    if (m == WM_NCHITTEST) printf(" hit");
    return DefWindowProcW(w, m, wp, lp);
}

static void ask(HWND w, const char *name)
{
    TITLEBARINFOEX t = { .cbSize = sizeof(t) };
    RECT r;
    GetWindowRect(w, &r);
    printf("CM/%s dpi=%u", name, GetDpiForWindow(w));
    printf(" ret=%lld", (long long)SendMessageW(w, WM_GETTITLEBARINFOEX, 0, (LPARAM)&t));
    for (int i = 0; i < 6; i++) {
        RECT b = t.rgrect[i];
        if (!IsRectEmpty(&b)) OffsetRect(&b, -r.right, -r.top);
        printf(" %ld,%ld,%ld,%ld:%lx", b.left,b.top,b.right,b.bottom,t.rgstate[i]);
    }
    printf("\nCM/%s_hits", name);
    int last = -99;
    for (int x = 1; x <= 320; x++) {
        int h = (int)DefWindowProcW(w, WM_NCHITTEST, 0, MAKELPARAM(r.right-x, r.top+16*GetDpiForWindow(w)/96));
        if (h != last) printf(" %d:%d", x, h);
        last = h;
    }
    printf("\nCM/%s_icon", name);
    SendMessageW(w, WM_NCLBUTTONDBLCLK, HTSYSMENU, MAKELPARAM(r.left+15,r.top+16));
    printf("\nCM/%s_right", name);
    SendMessageW(w, WM_NCRBUTTONUP, HTCAPTION, MAKELPARAM(r.left+110,r.top+16));
    puts("");
}

/* CB/kid_max_middle 那行没有按下却有 size:0。分开问隐藏窗口直接转发和旧题的真鼠标。
 * 文档「PostMessageW」「GetCapture」「WM_CANCELMODE」。不发全局输入。 */
static HWND parent;
static int button;
static LRESULT CALLBACK forward(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (m == WM_NCCALCSIZE) return 0;
    if (m == WM_NCHITTEST) return button;
    if (m == WM_NCLBUTTONDOWN) {
        printf(" down:%u", (unsigned)wp);
        return DefWindowProcW(parent,m,wp,lp);
    }
    if (m == WM_APP) {
        TITLEBARINFOEX t = { .cbSize=sizeof(t) };
        SendMessageW(w,WM_GETTITLEBARINFOEX,0,(LPARAM)&t);
        printf(" parent_capture=%d max_state=%lx", GetCapture()==parent, t.rgstate[3]);
        SendMessageW(w, WM_CANCELMODE, 0, 0);
        return 0;
    }
    if (m == WM_CAPTURECHANGED) printf(" released");
    if (m == WM_SIZE) printf(" size:%u", (unsigned)wp);
    if (m == WM_SYSCOMMAND) { printf(" sys:%x", (unsigned)wp); return 0; }
    return DefWindowProcW(w,m,wp,lp);
}

static DWORD WINAPI child_test(void *unused)
{
    (void)unused;
    WNDCLASSW c = { .lpfnWndProc=forward, .lpszClassName=L"forward", .hInstance=GetModuleHandleW(NULL) };
    if (!RegisterClassW(&c)) return 3;
    const int hits[] = {HTMINBUTTON,HTMAXBUTTON,HTCLOSE};
    for (int i=0; i<3; i++) {
        button=hits[i];
        printf("CM/child_%d",button);
        parent=CreateWindowW(c.lpszClassName,L"",WS_OVERLAPPEDWINDOW & ~WS_SYSMENU,
                             100,100,500,300,NULL,NULL,c.hInstance,NULL);
        if (!parent) return 4;
        HWND k=CreateWindowW(c.lpszClassName,L"",WS_CHILD,0,0,500,300,parent,NULL,c.hInstance,NULL);
        if (!k) return 5;
        LPARAM middle=MAKELPARAM(350,245);
        LRESULT hit=SendMessageW(k,WM_NCHITTEST,0,middle);
        if (!PostMessageW(parent,WM_APP,0,0) || !PostMessageW(parent,WM_LBUTTONUP,0,MAKELPARAM(250,145))) return 6;
        LRESULT result=SendMessageW(k,WM_NCLBUTTONDOWN,hit,middle);
        printf(" ret=%lld\n",(long long)result);
        DestroyWindow(parent);
        MSG msg;
        while (PeekMessageW(&msg,NULL,0,0,PM_REMOVE)) DispatchMessageW(&msg);
    }
    return 0;
}

int main(void)
{
    SetProcessDPIAware();
    WNDCLASSW c = { .lpfnWndProc=record, .lpszClassName=L"cm", .hInstance=GetModuleHandleW(NULL) };
    if (!RegisterClassW(&c)) return 1;
    HWND w = CreateWindowW(c.lpszClassName,L"",WS_OVERLAPPEDWINDOW,100,100,700,300,NULL,NULL,c.hInstance,NULL);
    if (!w) return 2;
    ask(w,"usual");
    HMENU menu = GetSystemMenu(w,FALSE);
    EnableMenuItem(menu,SC_CLOSE,MF_BYCOMMAND|MF_GRAYED);
    ask(w,"gray");
    DeleteMenu(menu,SC_CLOSE,MF_BYCOMMAND);
    ask(w,"removed");
    DestroyWindow(w);
    /* 不依赖隐藏窗口一定处理投进去的松开。上限十秒，主程序返回时只退出本题。 */
    HANDLE worker = CreateThread(NULL,0,child_test,NULL,0,NULL);
    if (!worker) return 7;
    DWORD code=8;
    if (WaitForSingleObject(worker,10000)==WAIT_OBJECT_0) GetExitCodeThread(worker,&code);
    else puts(" timeout");
    CloseHandle(worker);
    return (int)code;
}
