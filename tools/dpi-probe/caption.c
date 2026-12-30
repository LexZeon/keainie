/* SPDX-License-Identifier: MIT
 * 只在底座无窗口模式跑。文档「WM_NCMOUSEMOVE」「WM_NCRBUTTONUP」「WM_INITMENUPOPUP」，
 * 真 Windows 的 CB/rect_full、Window/zm_dbl_sysmenu。看子窗口标题栏上的实际像素，菜单用上箭头选末项。
 * -luser32 -lgdi32 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>

static int menus, closes, icon, command;
static COLORREF sample(HWND w, int s);
static COLORREF pushed = CLR_INVALID;
static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (m == WM_APP) {
        if (GetCapture() == w) pushed = sample(w, (int)wp);
        SendMessageW(w,WM_CANCELMODE,0,0);
        return 0;
    }
    if (m == WM_INITMENUPOPUP && (HMENU)wp == GetSystemMenu(w,FALSE)) {
        if (HIWORD(lp)) menus++;
        PostMessageW(w,WM_KEYDOWN,VK_UP,0);
        PostMessageW(w,WM_KEYDOWN,VK_RETURN,0);
    }
    if (m == WM_SYSCOMMAND) {
        if (wp == (SC_CLOSE|HTSYSMENU)) icon++;
        if (wp == SC_CLOSE) command++;
    }
    if (m == WM_CLOSE) { closes++; return 0; }
    if (m == WM_ENTERIDLE) EndMenu();
    return DefWindowProcW(w,m,wp,lp);
}

static COLORREF sample(HWND w, int s)
{
    HDC dc = GetWindowDC(w);
    COLORREF color = GetPixel(dc, (400-18)*s, 13*s);
    ReleaseDC(w,dc);
    return color;
}

int main(void)
{
    SetProcessDPIAware();
    WNDCLASSW c = { .lpfnWndProc=proc, .lpszClassName=L"buttons", .hInstance=GetModuleHandleW(NULL) };
    if (!RegisterClassW(&c)) return 1;
    HWND w = CreateWindowW(c.lpszClassName,L"",WS_OVERLAPPEDWINDOW|WS_VISIBLE,60,50,900,600,NULL,NULL,c.hInstance,NULL);
    int s = GetDpiForWindow(w)/96;
    if (!w || !s) return 2;
    HWND k = CreateWindowW(c.lpszClassName,L"",WS_CHILD|WS_VISIBLE|WS_OVERLAPPEDWINDOW,0,0,400*s,180*s,w,NULL,c.hInstance,NULL);
    if (!k) return 3;
    RECT r;
    GetWindowRect(k,&r);
    LPARAM at=MAKELPARAM(r.right-24*s,r.top+16*s);
    SendMessageW(k, WM_NCPAINT, 1, 0);
    COLORREF plain=sample(k,s);
    SendMessageW(k, WM_NCMOUSEMOVE, HTCLOSE, at);
    COLORREF hot=sample(k,s);
    SendMessageW(k, WM_NCMOUSELEAVE, 0, 0);
    COLORREF left=sample(k,s);
    if (!PostMessageW(k,WM_APP,s,0)) return 4;
    SendMessageW(k,WM_NCLBUTTONDOWN,HTCLOSE,at);
    COLORREF canceled = sample(k,s);
    EnableMenuItem(GetSystemMenu(k,FALSE),SC_CLOSE,MF_BYCOMMAND|MF_GRAYED);
    SendMessageW(k,WM_NCPAINT,1,0);
    SendMessageW(k,WM_NCMOUSEMOVE,HTCLOSE,at);
    COLORREF gray = sample(k,s);
    SendMessageW(w, WM_NCLBUTTONDBLCLK, HTSYSMENU, MAKELPARAM(60+15*s,50+16*s));
    SendMessageW(w, WM_NCRBUTTONUP, HTCAPTION, MAKELPARAM(60+110*s,50+16*s));
    printf("scale=%d plain=%lx hot=%lx left=%lx pushed=%lx canceled=%lx gray=%lx close=%d menu=%d icon=%d command=%d\n",
           s,plain,hot,left,pushed,canceled,gray,closes,menus,icon,command);
    DestroyWindow(w);
    return pushed == CLR_INVALID || pushed == plain || pushed == hot || canceled != plain || gray == hot ||
           plain == CLR_INVALID || hot == plain || left != plain || closes != 2 || menus != 1 || icon != 1 || command != 1;
}
