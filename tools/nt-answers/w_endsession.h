/* SPDX-License-Identifier: MIT
 * 结束会话那两条消息交给 DefWindowProc 时答什么（ADR 0279；文档「WM_QUERYENDSESSION」「WM_ENDSESSION」「DefWindowProcW」）。
 * Mac 上点「退出」（Cmd-Q、Dock）时底座照结束会话的规矩先问程序（结束会话的整串消息在 endsession.c 里用重启管理器问）。
 * endsession_default：DefWindowProc 收到 WM_QUERYENDSESSION（lParam 是 0、ENDSESSION_LOGOFF、ENDSESSION_CLOSEAPP、
 * ENDSESSION_CRITICAL|ENDSESSION_LOGOFF）答的；窗口过程交给 DefWindowProc 时 SendMessage 答的、WM_ENDSESSION(TRUE) 答的，
 * 这期间窗口收到了哪些消息，之后窗口还在不在。
 * window.c 在 main 前包含这个文件，probe_paint() 以后调 probe_endsession()。 */

static int endsession_recording;
static char endsession_seen[96];

static LRESULT CALLBACK endsession_proc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp)
{
    if (endsession_recording) {
        size_t at = strlen(endsession_seen);
        if (at + 8 < sizeof(endsession_seen))
            snprintf(endsession_seen + at, sizeof(endsession_seen) - at, "%s%02x", at ? " " : "", msg);
    }
    return DefWindowProcW(hwnd, msg, wp, lp);
}

static void probe_endsession(void)
{
    WNDCLASSW wc = {0};
    HWND p;
    LRESULT query[4], sent, ended;
    static const LPARAM why[4] = {0, (LPARAM)ENDSESSION_LOGOFF, ENDSESSION_CLOSEAPP,
                                  (LPARAM)(ENDSESSION_CRITICAL | ENDSESSION_LOGOFF)};
    int i;

    wc.lpfnWndProc = endsession_proc;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = L"KeainieEndSession";
    RegisterClassW(&wc);
    p = CreateWindowExW(0, L"KeainieEndSession", L"p", WS_POPUP | WS_VISIBLE, 40, 40, 120, 80, NULL, NULL,
                        wc.hInstance, NULL);
    if (!p) {
        printf("Window/endsession_default\tcreate=0\n");
        return;
    }
    for (i = 0; i < 4; i++)
        query[i] = DefWindowProcW(p, WM_QUERYENDSESSION, 0, why[i]);
    endsession_seen[0] = 0;
    endsession_recording = 1;
    sent = SendMessageW(p, WM_QUERYENDSESSION, 0, ENDSESSION_CLOSEAPP);
    ended = SendMessageW(p, WM_ENDSESSION, TRUE, ENDSESSION_CLOSEAPP);
    endsession_recording = 0;
    printf("Window/endsession_default\tquery=%lld,%lld,%lld,%lld send=%lld end=%lld window=%d seen=%s\n",
           (long long)query[0], (long long)query[1], (long long)query[2], (long long)query[3], (long long)sent,
           (long long)ended, IsWindow(p) ? 1 : 0, endsession_seen);
    DestroyWindow(p);
}
