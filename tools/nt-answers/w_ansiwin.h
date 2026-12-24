/* SPDX-License-Identifier: MIT
 * 单字节版（A 版）的窗口：标题在 CreateWindowExA、SetWindowTextA、WM_SETTEXT 里给，宽字版、单字节版各读回来；
 * 缓冲不够时怎么截。window.c 在 main 前包含这个文件，调 probe_ansiwin()。只问公开接口。 */

static LRESULT CALLBACK aw_ansi(HWND w, UINT m, WPARAM a, LPARAM b) { return DefWindowProcA(w, m, a, b); }
static LRESULT CALLBACK aw_wide(HWND w, UINT m, WPARAM a, LPARAM b) { return DefWindowProcW(w, m, a, b); }

static void aw_look(const char *name, HWND w)
{
    WCHAR wide[16]; char text[16]; int i, n;
    memset(wide, 0, sizeof wide); memset(text, 0, sizeof text);
    n = GetWindowTextW(w, wide, 16); printf("Window/ansiwin_%s\tunicode=%d W=%d,%d:", name, IsWindowUnicode(w), GetWindowTextLengthW(w), n);
    for (i = 0; i < n; i++) printf("%x.", wide[i]);
    n = GetWindowTextA(w, text, 16); printf(" A=%d,%d:", GetWindowTextLengthA(w), n); for (i = 0; i < n; i++) printf("%x.", (unsigned char)text[i]);
    n = GetWindowTextA(w, text, 3); printf(" A3=%d:", n); for (i = 0; i < n; i++) printf("%x.", (unsigned char)text[i]);
    n = (int)SendMessageA(w, WM_GETTEXT, 16, (LPARAM)text); printf(" sendA=%d", n);
    n = (int)SendMessageW(w, WM_GETTEXT, 16, (LPARAM)wide); printf(" sendW=%d\n", n);
}

static void probe_ansiwin(void)
{
    WNDCLASSA a = {0}; WNDCLASSW u = {0}; HWND w; int i;
    a.lpfnWndProc = aw_ansi; a.lpszClassName = "KeainieAnsi"; a.hInstance = GetModuleHandleA(NULL); RegisterClassA(&a);
    u.lpfnWndProc = aw_wide; u.lpszClassName = L"KeainieWide"; u.hInstance = a.hInstance; RegisterClassW(&u);
    for (i = 0; i < 2; i++) {
        const char *cls = i ? "KeainieWide" : "KeainieAnsi";
        w = CreateWindowExA(0, cls, "a\xe9\x80", WS_POPUP, 0, 0, 10, 10, NULL, NULL, a.hInstance, NULL); aw_look(i ? "wide_made_a" : "ansi_made_a", w);
        SetWindowTextA(w, "\xfcz"); aw_look(i ? "wide_set_a" : "ansi_set_a", w);
        SetWindowTextW(w, L"\x20ac\x4e2dq\x201c"); aw_look(i ? "wide_set_w" : "ansi_set_w", w);
        SendMessageA(w, WM_SETTEXT, 0, (LPARAM)"\x93k"); aw_look(i ? "wide_send_a" : "ansi_send_a", w);
        SendMessageA(w, WM_SETTEXT, 0, 0); aw_look(i ? "wide_send_null" : "ansi_send_null", w); DestroyWindow(w);
        w = CreateWindowExW(0, i ? L"KeainieWide" : L"KeainieAnsi", L"x\x4e2d\x20ac", WS_POPUP, 0, 0, 10, 10, NULL, NULL, a.hInstance, NULL);
        aw_look(i ? "wide_made_w" : "ansi_made_w", w); DestroyWindow(w);
    }
}
