/* SPDX-License-Identifier: MIT
 * 给别的线程的窗口发消息、挪位置（里程碑 M9：VLC 的画面窗口是另一条线程建的）。文档「SendMessageW」「SendMessageTimeoutW」
 * 「SendNotifyMessageW」「SendMessageCallbackW」「InSendMessageEx」「ReplyMessage」「GetQueueStatus」「SetWindowPos」（SWP_ASYNCWINDOWPOS）
 * 「ShowWindowAsync」。一条线程建一个窗口、照主线程说的停在不同的地方，主线程发。window.c 在 probe_outline() 以后调 probe_send()。 */
#define XS_ASK (WM_APP + 0x371)
#define XS_BACK (WM_APP + 0x372)
#define XS_SLOW (WM_APP + 0x373)
#define XS_REPLY (WM_APP + 0x374)
#define XS_POSTED (WM_APP + 0x375)
#define XS_GO (WM_APP + 0x376)
#define XS_KILL (WM_APP + 0x377)

static HWND xs_far, xs_near;
static HANDLE xs_ready, xs_go, xs_asleep;
static char xs_log[1024];
static volatile LONG xs_at;
static DWORD xs_far_thread;

/* 两条线程都往里写，先后照拿到的号 */
static void xs_note(const char *format, ...)
{
    char one[96];
    va_list args;
    int n;
    LONG at;
    va_start(args, format);
    n = vsnprintf(one, sizeof(one), format, args);
    va_end(args);
    at = InterlockedExchangeAdd(&xs_at, n);
    if (at + n < (LONG)sizeof(xs_log)) memcpy(xs_log + at, one, n);
}

static void xs_print(const char *name)
{
    printf("Window/xsend_%s\t%s\n", name, xs_log);
    memset(xs_log, 0, sizeof(xs_log));
    xs_at = 0;
}

static LRESULT CALLBACK xs_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    const char *who = w == xs_near ? "near" : "far";
    LRESULT r;
    switch (m) {
    case XS_ASK:
        xs_note(" %s:ask(%d,%d)in=%d,%lx,mine=%d", who, (int)wp, (int)lp, InSendMessage(), InSendMessageEx(NULL),
                GetCurrentThreadId() == GetWindowThreadProcessId(w, NULL));
        return (LRESULT)0x1234567800000000 + wp;
    case XS_BACK: /* 正在答的时候反过来问发的那边 */
        xs_note(" %s:back", who);
        r = SendMessageW((HWND)lp, XS_ASK, wp, 7);
        xs_note(" %s:got=%d", who, (int)r);
        return 5;
    case XS_SLOW:
        xs_note(" %s:slow", who);
        Sleep((DWORD)wp);
        xs_note(" %s:slow_end", who);
        return 6;
    case XS_REPLY:
    {
        /* 发的那条线程这时已经醒了，睡完再记，两边记的先后才是定的 */
        DWORD flags;
        BOOL again;
        r = ReplyMessage(77);
        flags = InSendMessageEx(NULL);
        again = ReplyMessage(78);
        Sleep(60);
        xs_note(" %s:reply=%d,%lx,again=%d %s:reply_end", who, (int)r, flags, again, who);
    }
        return 8;
    case XS_POSTED: xs_note(" %s:posted(%d)in=%d", who, (int)wp, InSendMessage()); return 0;
    case XS_KILL:
        xs_note(" %s:kill=%d", who, DestroyWindow(w));
        return 9;
    case WM_WINDOWPOSCHANGING: xs_note(" %s:changing%s", who, InSendMessage() ? "!" : ""); break;
    case WM_WINDOWPOSCHANGED: xs_note(" %s:changed%s", who, InSendMessage() ? "!" : ""); break;
    case WM_SIZE: xs_note(" %s:size(%d,%d)%s", who, LOWORD(lp), HIWORD(lp), InSendMessage() ? "!" : ""); break;
    case WM_SHOWWINDOW: xs_note(" %s:show(%d,%d)%s", who, (int)wp, (int)lp, InSendMessage() ? "!" : ""); break;
    case WM_SETTEXT: xs_note(" %s:settext%s", who, InSendMessage() ? "!" : ""); break;
    case WM_GETTEXT: xs_note(" %s:gettext%s", who, InSendMessage() ? "!" : ""); break;
    case WM_ENABLE: xs_note(" %s:enable(%d)%s", who, (int)wp, InSendMessage() ? "!" : ""); break;
    case WM_STYLECHANGED: xs_note(" %s:style%s", who, InSendMessage() ? "!" : ""); break;
    }
    return DefWindowProcW(w, m, wp, lp);
}

static DWORD CALLBACK xs_thread(void *arg)
{
    MSG msg;
    DWORD r;
    int kind = (int)(INT_PTR)arg;
    xs_far_thread = GetCurrentThreadId();
    xs_far = CreateWindowW(L"probe send", L"far", WS_POPUP, 10, 10, 50, 50, NULL, NULL, NULL, NULL);
    while (PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&msg);
    memset(xs_log, 0, sizeof(xs_log));
    xs_at = 0;
    SetEvent(xs_ready);
    if (kind == 0) { /* 一直取 */
        while (GetMessageW(&msg, NULL, 0, 0) > 0) DispatchMessageW(&msg);
    } else if (kind == 1) { /* 先睡着不取，叫醒了再取 */
        WaitForSingleObject(xs_go, 5000);
        r = GetQueueStatus(QS_ALLINPUT);
        xs_note(" status=%x,%x", LOWORD(r) & (QS_SENDMESSAGE | QS_POSTMESSAGE), HIWORD(r) & (QS_SENDMESSAGE | QS_POSTMESSAGE));
        r = PeekMessageW(&msg, NULL, XS_POSTED, XS_POSTED, PM_NOREMOVE);
        xs_note(" peek=%d", (int)r);
        r = GetQueueStatus(QS_ALLINPUT);
        xs_note(" status=%x,%x", LOWORD(r) & (QS_SENDMESSAGE | QS_POSTMESSAGE), HIWORD(r) & (QS_SENDMESSAGE | QS_POSTMESSAGE));
        SetEvent(xs_asleep);
        while (GetMessageW(&msg, NULL, 0, 0) > 0) DispatchMessageW(&msg);
    } else if (kind == 2) { /* 等东西的时候来消息 */
        r = MsgWaitForMultipleObjects(1, &xs_go, FALSE, 3000, QS_POSTMESSAGE);
        xs_note(" wait_post=%lx", r);
        ResetEvent(xs_go);
        SetEvent(xs_asleep);
        r = MsgWaitForMultipleObjects(1, &xs_go, FALSE, 3000, QS_SENDMESSAGE);
        xs_note(" wait_send=%lx", r);
        while (GetMessageW(&msg, NULL, 0, 0) > 0) DispatchMessageW(&msg);
    } else { /* 不取，线程完了 */
        WaitForSingleObject(xs_go, 5000);
    }
    return 0;
}

static HANDLE xs_start(int kind)
{
    HANDLE t;
    ResetEvent(xs_ready);
    ResetEvent(xs_go);
    ResetEvent(xs_asleep);
    t = CreateThread(NULL, 0, xs_thread, (void *)(INT_PTR)kind, 0, NULL);
    WaitForSingleObject(xs_ready, 5000);
    return t;
}

static void xs_stop(HANDLE t)
{
    SetEvent(xs_go);
    PostThreadMessageW(xs_far_thread, WM_QUIT, 0, 0);
    if (WaitForSingleObject(t, 5000)) xs_note(" stuck");
    CloseHandle(t);
}

static void CALLBACK xs_callback(HWND w, UINT m, ULONG_PTR data, LRESULT r)
{
    xs_note(" callback(%d,%d,%d,%d)", w == xs_far, m == XS_ASK, (int)data, (int)r);
}

static void xs_pump(DWORD ms)
{
    MSG msg;
    DWORD end = GetTickCount() + ms;
    while ((int)(end - GetTickCount()) > 0) {
        while (PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&msg);
        Sleep(2);
    }
}

static DWORD CALLBACK xs_release(void *arg)
{
    Sleep((DWORD)(ULONG_PTR)arg);
    SetEvent(xs_go);
    return 0;
}

static void probe_send(void)
{
#define XS_DO(what, call) (SetLastError(0xbeef), r = (LRESULT)(call), e = GetLastError(), xs_note(" %s=%llx,e%lx", what, r, e))
    WNDCLASSW wc = {0};
    DWORD_PTR out = 0x99;
    WCHAR text[16];
    HANDLE t, later;
    LRESULT r;
    RECT rect;
    DWORD e, start;

    xs_ready = CreateEventW(NULL, TRUE, FALSE, NULL);
    xs_go = CreateEventW(NULL, TRUE, FALSE, NULL);
    xs_asleep = CreateEventW(NULL, TRUE, FALSE, NULL);
    wc.lpfnWndProc = xs_proc;
    wc.lpszClassName = L"probe send";
    RegisterClassW(&wc);
    xs_near = CreateWindowW(L"probe send", L"near", WS_POPUP, 0, 0, 40, 40, NULL, NULL, NULL, NULL);
    xs_pump(20);
    memset(xs_log, 0, sizeof(xs_log));
    xs_at = 0;

    /* 对面一直在取 */
    t = xs_start(0);
    XS_DO("send", SendMessageW(xs_far, XS_ASK, 1, 2));
    XS_DO("near", SendMessageW(xs_near, XS_ASK, 3, 4));
    XS_DO("timeout", SendMessageTimeoutW(xs_far, XS_ASK, 5, 6, SMTO_NORMAL, 2000, &out));
    xs_note(" out=%llx", (unsigned long long)out);
    xs_print("plain");
    XS_DO("back", SendMessageW(xs_far, XS_BACK, 9, (LPARAM)xs_near));
    xs_print("nested");
    /* SMTO_BLOCK：等的时候不理对面发来的，对面问回来就卡住，等到时间 */
    XS_DO("block", SendMessageTimeoutW(xs_far, XS_BACK, 9, (LPARAM)xs_near, SMTO_BLOCK, 150, &out));
    xs_pump(50);
    xs_print("nested_block");
    start = GetTickCount();
    XS_DO("reply", SendMessageW(xs_far, XS_REPLY, 0, 0));
    xs_note(" early=%d", GetTickCount() - start < 50);
    Sleep(120);
    xs_print("reply");
    XS_DO("near_reply", ReplyMessage(1));
    XS_DO("post", PostMessageW(xs_far, XS_POSTED, 1, 0));
    Sleep(50);
    XS_DO("notify", SendNotifyMessageW(xs_far, XS_ASK, 2, 0));
    Sleep(50);
    XS_DO("callback", SendMessageCallbackW(xs_far, XS_ASK, 3, 0, xs_callback, 42));
    Sleep(50);
    xs_note(" pump");
    xs_pump(30);
    XS_DO("callback_near", SendMessageCallbackW(xs_near, XS_ASK, 4, 0, xs_callback, 43));
    xs_print("one_way");
    /* 带指针的，同一个进程里照样通 */
    XS_DO("settext", SetWindowTextW(xs_far, L"hello"));
    memset(text, 0, sizeof(text));
    XS_DO("gettext", GetWindowTextW(xs_far, text, 16));
    xs_note(" %c%c", (char)text[0], (char)text[4]);
    XS_DO("length", SendMessageW(xs_far, WM_GETTEXTLENGTH, 0, 0));
    xs_print("text");
    XS_DO("pos", SetWindowPos(xs_far, NULL, 20, 30, 60, 70, SWP_NOZORDER | SWP_NOACTIVATE));
    GetWindowRect(xs_far, &rect);
    xs_note(" at=%ld,%ld,%ld,%ld", rect.left, rect.top, rect.right, rect.bottom);
    xs_print("pos");
    XS_DO("show", ShowWindow(xs_far, SW_SHOWNOACTIVATE));
    xs_note(" visible=%d", IsWindowVisible(xs_far));
    XS_DO("hide", ShowWindow(xs_far, SW_HIDE));
    xs_note(" visible=%d", IsWindowVisible(xs_far));
    xs_print("show");
    XS_DO("enable", EnableWindow(xs_far, FALSE));
    XS_DO("style", SetWindowLongW(xs_far, GWL_EXSTYLE, WS_EX_TOOLWINDOW) & 0xffff);
    xs_print("change");
    XS_DO("destroy", SendMessageW(xs_far, XS_KILL, 0, 0));
    XS_DO("gone", SendMessageW(xs_far, XS_ASK, 0, 0));
    XS_DO("gone_timeout", SendMessageTimeoutW(xs_far, XS_ASK, 0, 0, SMTO_NORMAL, 100, &out));
    xs_note(" out=%llx", (unsigned long long)out);
    xs_stop(t);
    xs_print("gone");

    /* 对面先不取：到时间、投递的和发来的谁先 */
    t = xs_start(1);
    out = 0x99;
    XS_DO("timeout", SendMessageTimeoutW(xs_far, XS_ASK, 1, 0, SMTO_NORMAL, 60, &out));
    xs_note(" out=%llx", (unsigned long long)out);
    PostMessageW(xs_far, XS_POSTED, 1, 0);
    XS_DO("notify", SendNotifyMessageW(xs_far, XS_ASK, 2, 0));
    XS_DO("async", SetWindowPos(xs_far, NULL, 21, 31, 61, 71, SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS));
    GetWindowRect(xs_far, &rect);
    xs_note(" at=%ld,%ld", rect.left, rect.right);
    XS_DO("show_async", ShowWindowAsync(xs_far, SW_SHOWNOACTIVATE));
    xs_note(" visible=%d |", IsWindowVisible(xs_far));
    SetEvent(xs_go);
    WaitForSingleObject(xs_asleep, 5000);
    Sleep(60);
    GetWindowRect(xs_far, &rect);
    xs_note(" at=%ld,%ld visible=%d", rect.left, rect.right, IsWindowVisible(xs_far));
    xs_stop(t);
    xs_print("late");

    /* 等着东西的线程：只等投递的，发来的叫不醒它 */
    t = xs_start(2);
    later = CreateThread(NULL, 0, xs_release, (void *)(ULONG_PTR)150, 0, NULL);
    XS_DO("send", SendMessageW(xs_far, XS_ASK, 1, 0));
    WaitForSingleObject(xs_asleep, 5000);
    xs_stop(t);
    WaitForSingleObject(later, 5000);
    CloseHandle(later);
    xs_print("wait");

    /* 对面的线程没取就完了 */
    t = xs_start(3);
    later = CreateThread(NULL, 0, xs_release, (void *)(ULONG_PTR)60, 0, NULL);
    XS_DO("send", SendMessageW(xs_far, XS_ASK, 1, 0));
    xs_note(" window=%d", IsWindow(xs_far));
    xs_stop(t);
    WaitForSingleObject(later, 5000);
    CloseHandle(later);
    xs_print("thread_gone");

    /* 自己在等对面答的时候，别人投递来的不处理 */
    t = xs_start(0);
    PostMessageW(xs_near, XS_POSTED, 1, 0);
    XS_DO("slow", SendMessageW(xs_far, XS_SLOW, 40, 0));
    xs_note(" pump");
    xs_pump(20);
    xs_stop(t);
    xs_print("slow");

    DestroyWindow(xs_near);
    UnregisterClassW(L"probe send", NULL);
    CloseHandle(xs_ready);
    CloseHandle(xs_go);
    CloseHandle(xs_asleep);
}
