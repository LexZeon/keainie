/* SPDX-License-Identifier: MIT */
/* 出错框（文档「MessageBoxW」，ADR 0286）：这一组的过关线「出错框有字、按钮能点」。
 * 在子进程里问（带 --msgbox-child 开自己）：出错框在底座上崩了、卡了，只丢这几行，前面的题不受影响。父进程用 PeekNamedPipe 带超时转发子进程打的行，
 * 最后打一行 Window/msgbox_child（子进程的退出码、超时没有）。
 * 子进程里每种出错框在另一条线程里开，主线程照线程找到它（EnumThreadWindows，类名 #32770），等它看得见，读：
 * 标题、样式、默认按钮（DM_GETDEFID）、焦点在哪个子窗口、子窗口一个个的类名、ID、样式、文字（InternalGetWindowText，不发消息）、字体（WM_GETFONT），
 * 再按一下（给按钮 BM_CLICK、给框 WM_CLOSE、ESC、回车），等 MessageBoxW 答什么。窗口多大、摆在哪单打一行（_size，和字体的宽有关，Mac 的字体不一样时对不上）。
 * 和屏幕有关的打差（窗口中心减工作区中心）。一种没找到就不往下问。 */

#define MB_PRESS_CLOSE (-1)
#define MB_PRESS_ESC (-2)
#define MB_PRESS_ENTER (-3)

typedef struct {
    const char *name;
    const WCHAR *text;
    const WCHAR *caption;
    UINT type;
    int press;
    int result;
} mb_case;

static DWORD WINAPI mb_thread(void *p)
{
    mb_case *c = p;
    c->result = MessageBoxW(NULL, c->text, c->caption, c->type);
    return 0;
}

static BOOL CALLBACK mb_find(HWND w, LPARAM l)
{
    WCHAR cls[64];
    if (GetClassNameW(w, cls, 64) && !lstrcmpW(cls, L"#32770")) {
        *(HWND *)l = w;
        return FALSE;
    }
    return TRUE;
}

/* UTF-8，换行、制表、竖线写成 \n、\r、\t、\| */
static void mb_text(char *at, size_t n, const WCHAR *s)
{
    char raw[2000];
    size_t used = 0;
    const char *p;
    if (!WideCharToMultiByte(CP_UTF8, 0, s, -1, raw, (int)sizeof raw, NULL, NULL)) raw[0] = 0;
    for (p = raw; *p && used + 3 < n; p++) {
        if (*p == '\n' || *p == '\r' || *p == '\t' || *p == '|') {
            at[used++] = '\\';
            at[used++] = *p == '\n' ? 'n' : *p == '\r' ? 'r' : *p == '\t' ? 't' : '|';
        } else
            at[used++] = *p;
    }
    at[used] = 0;
}

/* 字体：WM_GETFONT（别的线程的窗口，带超时）→ LOGFONT 的高和名字 */
static void mb_font(char *at, size_t n, HWND w)
{
    DWORD_PTR font = 0;
    LOGFONTW lf;
    char face[100];
    if (!SendMessageTimeoutW(w, WM_GETFONT, 0, 0, SMTO_BLOCK | SMTO_ABORTIFHUNG, 500, &font)) {
        snprintf(at, n, "?");
        return;
    }
    if (!font || !GetObjectW((HFONT)font, sizeof lf, &lf)) {
        snprintf(at, n, "0");
        return;
    }
    tx_name(face, sizeof face, lf.lfFaceName);
    snprintf(at, n, "%ld/%ld/%s", lf.lfHeight, lf.lfWeight, face);
}

/* 问一种；没找到、没答的答 0（后面的不问了） */
static int mb_one(mb_case *c)
{
    static char line[6000], size[3000];
    DWORD tid, start = GetTickCount();
    HANDLE t = CreateThread(NULL, 0, mb_thread, c, 0, &tid);
    HWND dlg = NULL, w;
    WCHAR wtext[600];
    char text[2000], font[160];
    size_t used, sized;
    DWORD_PTR def = 0;
    GUITHREADINFO gui;
    RECT r, cr, work = {0, 0, 0, 0};
    int answered;
    c->result = -99;
    while (!dlg && GetTickCount() - start < 1500) {
        EnumThreadWindows(tid, mb_find, (LPARAM)&dlg);
        if (!dlg) Sleep(5);
    }
    while (dlg && !IsWindowVisible(dlg) && GetTickCount() - start < 1500) Sleep(5);
    if (!dlg || !IsWindowVisible(dlg)) {
        printf("Window/msgbox_%s\tfound=%d visible=0\n", c->name, dlg != NULL);
        return 0;
    }
    /* 框自己 */
    wtext[0] = 0;
    InternalGetWindowText(dlg, wtext, 600);
    mb_text(text, sizeof text, wtext);
    if (!SendMessageTimeoutW(dlg, DM_GETDEFID, 0, 0, SMTO_BLOCK | SMTO_ABORTIFHUNG, 500, &def)) def = 0xdead;
    memset(&gui, 0, sizeof gui);
    gui.cbSize = sizeof gui;
    GetGUIThreadInfo(tid, &gui);
    mb_font(font, sizeof font, dlg);
    used = (size_t)snprintf(line, sizeof line, "caption=%s style=%lx ex=%lx def=%lx focus=%d active=%d owner=%d font=%s", text,
                            (unsigned long)GetWindowLongW(dlg, GWL_STYLE), (unsigned long)GetWindowLongW(dlg, GWL_EXSTYLE),
                            (unsigned long)def, gui.hwndFocus ? GetDlgCtrlID(gui.hwndFocus) : -1, gui.hwndActive == dlg,
                            GetWindow(dlg, GW_OWNER) != NULL, font);
    /* 多大、摆在哪（和工作区中心比） */
    GetWindowRect(dlg, &r);
    GetClientRect(dlg, &cr);
    SystemParametersInfoW(SPI_GETWORKAREA, 0, &work, 0);
    /* 第一版纵向也打了：2022、2025 差 1（工作区高 728、720），纵向怎么摆没看清，第二版只打横向 */
    sized = (size_t)snprintf(size, sizeof size, "window=%ld,%ld client=%ld,%ld center_x=%ld", r.right - r.left, r.bottom - r.top,
                             cr.right, cr.bottom, (r.left + r.right) / 2 - (work.left + work.right) / 2);
    /* 子窗口，照 Z 序 */
    for (w = GetWindow(dlg, GW_CHILD); w; w = GetWindow(w, GW_HWNDNEXT)) {
        WCHAR cls[64];
        char name[100];
        RECT wr;
        cls[0] = 0;
        GetClassNameW(w, cls, 64);
        tx_name(name, sizeof name, cls);
        wtext[0] = 0;
        InternalGetWindowText(w, wtext, 600);
        mb_text(text, sizeof text, wtext);
        mb_font(font, sizeof font, w);
        if (used < sizeof line)
            used += (size_t)snprintf(line + used, sizeof line - used, " | %s:%d:%lx:%d:%s:font=%s", name, GetDlgCtrlID(w),
                                     (unsigned long)GetWindowLongW(w, GWL_STYLE), IsWindowVisible(w) != 0, text, font);
        GetWindowRect(w, &wr);
        MapWindowPoints(NULL, dlg, (POINT *)&wr, 2);
        if (sized < sizeof size)
            sized += (size_t)snprintf(size + sized, sizeof size - sized, " %d:%ld,%ld,%ld,%ld", GetDlgCtrlID(w), wr.left, wr.top,
                                      wr.right, wr.bottom);
    }
    /* 按一下 */
    if (c->press > 0) {
        /* 第一版：MB_OK 的 OK 按钮 ID 是 2（IDCANCEL）不是 1，按 1 找不到就干等到超时；找不到的记下来、关掉 */
        HWND button = GetDlgItem(dlg, c->press);
        if (!button && used < sizeof line) used += (size_t)snprintf(line + used, sizeof line - used, " | nobutton=%d", c->press);
        if (button) PostMessageW(button, BM_CLICK, 0, 0);
        else PostMessageW(dlg, WM_CLOSE, 0, 0);
    } else if (c->press == MB_PRESS_CLOSE)
        PostMessageW(dlg, WM_CLOSE, 0, 0);
    else
        PostMessageW(dlg, WM_KEYDOWN, c->press == MB_PRESS_ESC ? VK_ESCAPE : VK_RETURN, 1);
    answered = WaitForSingleObject(t, 1500) == WAIT_OBJECT_0;
    CloseHandle(t);
    if (answered)
        printf("Window/msgbox_%s\t%s | result=%d\n", c->name, line, c->result);
    else
        printf("Window/msgbox_%s\t%s | result=timeout still=%d\n", c->name, line, IsWindow(dlg) != 0);
    printf("Window/msgbox_%s_size\t%s\n", c->name, size);
    return answered;
}

/* --msgbox-child：问完退出 */
static int msgbox_child(void)
{
    static WCHAR longer[400];
    static mb_case cases[] = {
        {"ok", L"Hello, world.", L"Probe ok", MB_OK, IDCANCEL, 0}, /* MB_OK 的 OK 按钮 ID 是 2 */
        {"ok1", L"Press one.", L"Probe ok1", MB_OK, IDOK, 0},          /* 按 ID 1 找不到 */
        {"mixed", L"出错了：File not found（找不到文件）", L"Probe 出错", MB_OKCANCEL | MB_ICONERROR, IDCANCEL, 0},
        {"lines", L"First line\nSecond line\n\nFourth line", L"Probe lines", MB_YESNO | MB_ICONQUESTION, IDNO, 0},
        {"long", longer, L"Probe long", MB_OK | MB_ICONWARNING, MB_PRESS_CLOSE, 0},
        {"ync", L"Save changes?", L"Probe ync", MB_YESNOCANCEL | MB_ICONINFORMATION | MB_DEFBUTTON2, MB_PRESS_ESC, 0},
        {"retry", L"Disk not ready.", L"Probe retry", MB_ABORTRETRYIGNORE | MB_DEFBUTTON3, IDRETRY, 0},
        {"enter", L"Press enter.", L"Probe enter", MB_OKCANCEL | MB_DEFBUTTON2 | MB_TOPMOST | MB_SETFOREGROUND, MB_PRESS_ENTER, 0},
        {"ctc", L"Try again?", L"Probe ctc", MB_CANCELTRYCONTINUE, IDCONTINUE, 0},
        {"nocaption", L"No caption.", NULL, MB_OK | MB_ICONSTOP, IDCANCEL, 0},
    };
    unsigned i;
    for (i = 0; i < 300; i++) longer[i] = (WCHAR)(i % 10 == 9 ? L' ' : L'a' + i % 26);
    longer[300] = 0;
    for (i = 0; i < sizeof cases / sizeof cases[0]; i++)
        if (!mb_one(&cases[i])) break;
    printf("Window/msgbox_done\t%u\n", i);
    return 0;
}

static void probe_msgbox(void)
{
    WCHAR self[MAX_PATH], cmd[MAX_PATH + 32];
    HANDLE rd = NULL, wr = NULL;
    SECURITY_ATTRIBUTES sa = {sizeof sa, NULL, TRUE};
    STARTUPINFOW si;
    PROCESS_INFORMATION pi;
    DWORD start, avail, done, code = 0, got = 0;
    int late = 0;
    static char out[32768];
    if (!GetModuleFileNameW(NULL, self, MAX_PATH) || !CreatePipe(&rd, &wr, &sa, 0)) {
        printf("Window/msgbox_child\tfail\n");
        return;
    }
    SetHandleInformation(rd, HANDLE_FLAG_INHERIT, 0);
    memset(&si, 0, sizeof si);
    si.cb = sizeof si;
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdOutput = wr;
    si.hStdError = wr;
    si.hStdInput = GetStdHandle(STD_INPUT_HANDLE);
    swprintf(cmd, MAX_PATH + 32, L"\"%ls\" --msgbox-child", self);
    if (!CreateProcessW(self, cmd, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) {
        printf("Window/msgbox_child\tfail:start:%lu\n", GetLastError());
        CloseHandle(rd);
        CloseHandle(wr);
        return;
    }
    CloseHandle(wr);
    start = GetTickCount();
    for (;;) {
        avail = 0;
        if (!PeekNamedPipe(rd, NULL, 0, NULL, &avail, NULL)) break; /* 子进程那头关了 */
        if (avail && got < sizeof out - 1) {
            if (avail > sizeof out - 1 - got) avail = sizeof out - 1 - got;
            if (ReadFile(rd, out + got, avail, &done, NULL)) got += done;
            continue;
        }
        if (GetTickCount() - start > 7000) {
            late = 1;
            TerminateProcess(pi.hProcess, 0xEF);
            break;
        }
        Sleep(10);
    }
    WaitForSingleObject(pi.hProcess, 2000);
    GetExitCodeProcess(pi.hProcess, &code);
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    CloseHandle(rd);
    fwrite(out, 1, got, stdout);
    if (got && out[got - 1] != '\n') printf("\n");
    printf("Window/msgbox_child\texit=%lx late=%d\n", code, late);
}
