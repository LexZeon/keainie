// SPDX-License-Identifier: MIT
/* 真机 Events/edit 给了普通单行框的异步通知。这里按微软 SetWinEventHook、WinEventProc，
 * 只听本进程当前线程，问即时通知里看到的文字、选区和焦点。另试在通知中换焦点、换字体、再选或销毁。
 * 库：-luser32 -lgdi32 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>

static HWND parent, edit;
static DWORD trigger;
static int action, inside, fired;
static const char *const actions[] = { "none", "destroy", "select", "focus", "font", "reset" };

static void CALLBACK report(HWINEVENTHOOK hook, DWORD event, HWND w, LONG object, LONG child, DWORD tid, DWORD time)
{
    DWORD start = 0, end = 0;
    WCHAR text[32];
    (void)hook;
    (void)tid;
    (void)time;
    if (w != edit || child || (object != OBJID_CARET && !(object == OBJID_CLIENT && event == EVENT_OBJECT_VALUECHANGE)))
        return;
    GetWindowTextW(w, text, 32);
    SendMessageW(w, EM_GETSEL, (WPARAM)&start, (LPARAM)&end);
    printf(" %s%lx/%ld:%d,%lu,%lu,%d", inside ? "+" : "", event, object, lstrlenW(text), start, end, GetFocus() == w);
    if (inside || fired || event != trigger) return;
    inside = fired = 1;
    switch (action)
    {
    case 1: DestroyWindow(w); break;
    case 2: SendMessageW(w, EM_SETSEL, 1, 3); break;
    case 3: SetFocus(parent); break;
    case 4:
        SendMessageW(w, WM_SETFONT, (WPARAM)GetStockObject(SYSTEM_FONT), 0);
        HideCaret(w); /* 新插入符特意藏一层，外面不能替它显示 */
        break;
    case 5: SetWindowTextW(w, L"second"); break;
    }
    inside = 0;
}

static void step(const char *what, UINT msg, WPARAM wp, LPARAM lp)
{
    printf(" %s:", what);
    SendMessageW(edit, msg, wp, lp);
}

static int run(const char *version, DWORD style, DWORD on, int act)
{
    HWINEVENTHOOK hook;
    GUITHREADINFO info = { .cbSize = sizeof(info) };
    WCHAR text[32] = L"";
    DWORD start = 0, end = 0;
    edit = CreateWindowW(L"EDIT", L"old", WS_CHILD | WS_VISIBLE | style, 2, 2, 200, 50, parent, NULL, NULL, NULL);
    if (!edit) return 1;
    SetFocus(edit);
    if (GetFocus() != edit) return 1;
    trigger = on;
    action = act;
    fired = 0;
    hook = SetWinEventHook(EVENT_OBJECT_CREATE, EVENT_OBJECT_VALUECHANGE, GetModuleHandleW(NULL), report,
                           GetCurrentProcessId(), GetCurrentThreadId(), WINEVENT_INCONTEXT);
    if (!hook) return 1;
    printf("EditEvents/%s_%s_%lx_%s", version, style ? "multi" : "line", on, actions[act]);
    if (!act)
    {
        step("set", WM_SETTEXT, 0, (LPARAM)L"abc");
        step("same", WM_SETTEXT, 0, (LPARAM)L"abc");
        step("type", WM_CHAR, 'x', 1);
        step("sel", EM_SETSEL, 0, 2);
        step("replace", EM_REPLACESEL, TRUE, (LPARAM)L"r");
        step("undo", EM_UNDO, 0, 0);
        step("end", EM_SETSEL, 4, 4);
        step("limit", EM_SETLIMITTEXT, 4, 0);
        step("full", WM_CHAR, 'z', 1);
        step("clear", WM_SETTEXT, 0, (LPARAM)L"");
        printf(" away:");
        SetFocus(parent);
        step("unfocused", WM_SETTEXT, 0, (LPARAM)L"abc");
    }
    else if (on == EVENT_OBJECT_VALUECHANGE) step("set", WM_SETTEXT, 0, (LPARAM)L"abcd");
    else step("type", WM_CHAR, 'x', 1);
    if (IsWindow(edit))
    {
        if (act == 4) { printf(" reveal:"); ShowCaret(edit); }
        GetWindowTextW(edit, text, 32);
        SendMessageW(edit, EM_GETSEL, (WPARAM)&start, (LPARAM)&end);
    }
    if (!GetGUIThreadInfo(GetCurrentThreadId(), &info)) return 1;
    printf(" fired=%d alive=%d focus=%d caret=%d text=%ls sel=%lu,%lu\n", fired, IsWindow(edit),
           GetFocus() == edit, info.hwndCaret == edit, text, start, end);
    if (!UnhookWinEvent(hook)) return 1;
    if (IsWindow(edit)) DestroyWindow(edit);
    return 0;
}

/* 与 edit/caret.c 同样用激活上下文选择第六版。 */
static int six(void)
{
    static const char xml[] =
        "<assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\">"
        "<dependency><dependentAssembly><assemblyIdentity type=\"win32\" name=\"Microsoft.Windows.Common-Controls\" "
        "version=\"6.0.0.0\" processorArchitecture=\"*\" publicKeyToken=\"6595b64144ccf1df\" language=\"*\"/>"
        "</dependentAssembly></dependency></assembly>";
    WCHAR dir[MAX_PATH], path[MAX_PATH];
    ACTCTXW ctx = { .cbSize = sizeof(ctx), .lpSource = path };
    HANDLE handle;
    ULONG_PTR cookie;
    FILE *file;
    DWORD len = GetTempPathW(MAX_PATH, dir);
    if (!len || len >= MAX_PATH || !GetTempFileNameW(dir, L"edt", 0, path)) return 0;
    file = _wfopen(path, L"wb");
    if (!file) { DeleteFileW(path); return 0; }
    fputs(xml, file);
    fclose(file);
    handle = CreateActCtxW(&ctx);
    DeleteFileW(path);
    if (handle == INVALID_HANDLE_VALUE || !ActivateActCtx(handle, &cookie)) return 0;
    return LoadLibraryW(L"comctl32.dll") != NULL;
}

int main(void)
{
    static const DWORD events[] = { EVENT_OBJECT_VALUECHANGE, EVENT_OBJECT_HIDE,
                                    EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_SHOW };
    WNDCLASSW cls = { .lpfnWndProc = DefWindowProcW, .lpszClassName = L"EditEventParent" };
    int act;
    unsigned i;
    setvbuf(stdout, NULL, _IONBF, 0);
    if (!RegisterClassW(&cls)) return 1;
    parent = CreateWindowW(cls.lpszClassName, L"", WS_POPUP | WS_VISIBLE, 0, 0, 300, 100, NULL, NULL, NULL, NULL);
    if (!parent) return 1;
    if (run("v5", 0, 0, 0) || run("v5", ES_MULTILINE, 0, 0)) return 1;
    for (i = 0; i < sizeof(events) / sizeof(events[0]); i++)
        for (act = 1; act <= 5; act++)
            if (run("v5", 0, events[i], act)) return 1;
    if (!six() || run("v6", 0, 0, 0) || run("v6", ES_MULTILINE, 0, 0)) return 1;
    DestroyWindow(parent);
    return 0;
}
