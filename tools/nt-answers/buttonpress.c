// SPDX-License-Identifier: MIT
/* 微软 BN_CLICKED、BM_CLICK、WM_CAPTURECHANGED、DestroyWindow 和真机 Events/button。
 * 在按下、弹起、自动换勾、交回捕获和获焦的回调中禁用或重建按钮。换件后让新按钮抓鼠标。
 * check 只核对通知和新窗口的捕获。完整卷另问选中状态、焦点变化和单独高亮。 */
#define _WIN32_WINNT 0x0601
#include <windows.h>
#include <commctrl.h>
#include <stdio.h>
#include <string.h>

static HWND host, button, fresh;
static WNDPROC original;
enum point { normal, disabled, focus, push, pop, check, release, dropdown };
enum action { disable, replace, transfer };
static enum point point;
static enum action action;
static int active, acted, clicked, invalid, failed, verbose, states;

static HWND make(DWORD style)
{
    return CreateWindowW(L"Button", L"test", WS_VISIBLE | WS_CHILD | BS_NOTIFY | style,
                         5, 5, 120, 40, host, (HMENU)7, NULL, NULL);
}

static void change(enum point at)
{
    if (!active || point != at || acted) return;
    acted = 1;
    if (action == disable) {
        EnableWindow(button, FALSE);
        if (IsWindowEnabled(button)) failed++;
    } else {
        if ((action == replace && !DestroyWindow(button)) || !(fresh = make(BS_AUTOCHECKBOX))) {
            failed++;
            return;
        }
        SetCapture(fresh);
        if (GetCapture() != fresh) failed++;
    }
}

static LRESULT CALLBACK child(HWND w, UINT m, WPARAM a, LPARAM b)
{
    LRESULT result = CallWindowProcW(original, w, m, a, b);
    if (m == BM_SETSTATE) change(a ? push : pop);
    if (m == BM_SETCHECK) change(check);
    if (m == WM_CAPTURECHANGED) change(release);
    return result;
}

static LRESULT CALLBACK parent(HWND w, UINT m, WPARAM a, LPARAM b)
{
    if (active && m == WM_NOTIFY && ((NMHDR *)b)->hwndFrom == button && ((NMHDR *)b)->code == BCN_DROPDOWN)
        change(dropdown);
    if (active && m == WM_COMMAND && (HWND)b == button) {
        if (HIWORD(a) == BN_SETFOCUS) change(focus);
        if (HIWORD(a) == BN_CLICKED) {
            clicked++;
            if (!IsWindow(button) || !IsWindowEnabled(button)) invalid++;
        }
    }
    return DefWindowProcW(w, m, a, b);
}

static void ask(int v, int method, enum point at, enum action how, DWORD style)
{
    static const char *const points[] = {"normal","disabled","focus","push","pop","check","release","dropdown"};
    static const char *const actions[] = {"disable","replace","transfer"};
    static const char *const methods[] = {"click","mouse","space"};
    point = at;
    action = how;
    acted = clicked = invalid = 0;
    fresh = NULL;
    SetFocus(host);
    button = make(style);
    if (!button) ExitProcess(5);
    original = (WNDPROC)SetWindowLongPtrW(button, GWLP_WNDPROC, (LONG_PTR)child);
    if (!original) ExitProcess(6);
    if (method == 2) SetFocus(button);
    if (verbose) {
        printf("Press/v%d_%lu_%s_%s_%s", v, style, methods[method], points[at], actions[how]);
        fflush(stdout);
    }
    active = 1;
    change(disabled);
    if (at == dropdown) {
        SendMessageW(button, WM_LBUTTONDOWN, MK_LBUTTON, MAKELPARAM(118, 10));
        if (IsWindow(button)) SendMessageW(button, WM_LBUTTONUP, 0, MAKELPARAM(118, 10));
    } else if (!method) SendMessageW(button, BM_CLICK, 0, 0);
    else if (method == 1) {
        SendMessageW(button, WM_LBUTTONDOWN, MK_LBUTTON, MAKELPARAM(9, 9));
        if (IsWindow(button)) SendMessageW(button, WM_LBUTTONUP, 0, MAKELPARAM(9, 9));
    } else {
        SendMessageW(button, WM_KEYDOWN, VK_SPACE, 1);
        if (IsWindow(button)) SendMessageW(button, WM_KEYUP, VK_SPACE, 0xc0000001);
    }
    active = 0;
    int lost = fresh && GetCapture() != fresh;
    int state = IsWindow(button) ? (int)SendMessageW(button, BM_GETSTATE, 0, 0) : -1;
    if (verbose) printf("\tact=%d cmd=%d invalid=%d lost=%d state=%d cap=%d\n", acted, clicked,
                        invalid, lost, state, GetCapture() == button);
    if (acted != (at != normal) || invalid || lost || (at == normal && clicked != 1)) failed++;
    if (GetCapture()) ReleaseCapture();
    if (IsWindow(button)) DestroyWindow(button);
    if (fresh) DestroyWindow(fresh);
}

static void CALLBACK event(HWINEVENTHOOK h, DWORD e, HWND w, LONG obj, LONG id, DWORD tid, DWORD time)
{
    (void)h; (void)e; (void)tid; (void)time;
    if (w == button && obj == OBJID_CLIENT && !id) states++;
}

static void pump(void)
{
    MSG m;
    while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
}

/* Events/button 的 gone 前确实给过 BM_SETSTATE。对照普通换焦、隐藏和没有按下的情形。 */
static void highlight(int v)
{
    HWINEVENTHOOK hook = SetWinEventHook(EVENT_OBJECT_STATECHANGE, EVENT_OBJECT_STATECHANGE,
        NULL, event, GetCurrentProcessId(), GetCurrentThreadId(), WINEVENT_OUTOFCONTEXT);
    if (!hook) ExitProcess(7);
    for (int i = 0; i < 6; i++) {
        button = make(BS_AUTOCHECKBOX);
        if (!button) ExitProcess(8);
        SetFocus(button);
        if (i % 2) SendMessageW(button, BM_SETSTATE, TRUE, 0);
        pump();
        states = 0;
        if (i < 2) SetFocus(host);
        else if (i < 4) ShowWindow(button, SW_HIDE);
        else DestroyWindow(button);
        pump();
        int state = IsWindow(button) ? (int)SendMessageW(button, BM_GETSTATE, 0, 0) : -1;
        printf("Highlight/v%d_%d\tevents=%d state=%d focus=%d\n", v, i, states, state, GetFocus() == button);
        if (IsWindow(button)) DestroyWindow(button);
        pump();
    }
    UnhookWinEvent(hook);
}

static int six(void)
{
    static const char xml[] =
        "<assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\">"
        "<dependency><dependentAssembly><assemblyIdentity type=\"win32\" name=\"Microsoft.Windows.Common-Controls\" "
        "version=\"6.0.0.0\" processorArchitecture=\"*\" publicKeyToken=\"6595b64144ccf1df\" language=\"*\"/>"
        "</dependentAssembly></dependency></assembly>";
    WCHAR dir[MAX_PATH], path[MAX_PATH];
    ACTCTXW ctx = { .cbSize = sizeof(ctx), .lpSource = path };
    ULONG_PTR cookie;
    DWORD len = GetTempPathW(MAX_PATH, dir);
    if (!len || len >= MAX_PATH || !GetTempFileNameW(dir, L"efc", 0, path)) return 0;
    FILE *file = _wfopen(path, L"wb");
    if (!file) { DeleteFileW(path); return 0; }
    fputs(xml, file);
    fclose(file);
    HANDLE handle = CreateActCtxW(&ctx);
    DeleteFileW(path);
    if (handle == INVALID_HANDLE_VALUE) return 0;
    BOOL ok = ActivateActCtx(handle, &cookie);
    ReleaseActCtx(handle);
    return ok && LoadLibraryW(L"comctl32.dll") != NULL;
}

int main(int argc, char **argv)
{
    static const DWORD styles[] = {BS_PUSHBUTTON, BS_AUTOCHECKBOX, BS_AUTO3STATE, BS_AUTORADIOBUTTON};
    WNDCLASSW wc = {.lpfnWndProc=parent, .lpszClassName=L"PressTest", .hInstance=GetModuleHandleW(NULL)};
    verbose = argc == 1;
    if (!verbose && (argc != 2 || strcmp(argv[1], "check"))) return 1;
    if (!RegisterClassW(&wc)) return 2;
    host = CreateWindowW(wc.lpszClassName, L"", WS_POPUP | WS_VISIBLE, 10, 10, 240, 100, NULL, NULL, wc.hInstance, NULL);
    if (!host) return 3;
    for (int v = 5; v <= 6; v++) {
        if (v == 6 && !six()) return 4;
        for (unsigned s = 0; s < ARRAYSIZE(styles); s++)
            for (int m = 0; m < 3; m++)
                for (enum point p = normal; p <= release; p++) {
                    if ((p == focus && m == 2) || (p == check && !s)) continue;
                    ask(v, m, p, disable, styles[s]);
                    if (p > disabled) ask(v, m, p, replace, styles[s]);
                    /* 另一个窗口接走捕获，原按钮还在。只查捕获归属，是否继续发命令等真机。 */
                    if (p == pop || p == check) ask(v, m, p, transfer, styles[s]);
                }
        if (v == 6) ask(v, 1, dropdown, replace, BS_SPLITBUTTON);
        if (verbose) highlight(v);
    }
    DestroyWindow(host);
    printf("Press/result\tfailed=%d\n", failed);
    return 0;
}
