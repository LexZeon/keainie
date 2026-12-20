// SPDX-License-Identifier: LGPL-2.1-or-later
// Keainie 的 Windows 外壳 v0（里程碑 M7，ADR 0313）：桌面、任务栏、开始菜单。
//
// 只用文档里的 Win32 接口，真 Windows 上照样能跑（好拿来对照）；底座、默认运行时上都能跑。
// - 桌面：铺满主屏的窗口，类名 Progman、标题 Program Manager（文档「GetShellWindow」说的外壳窗口；程序找桌面用的就是这个类名），
//   放在最底下，SetShellWindow 登记成外壳窗口。
// - 任务栏：主屏底部一条，类名 Shell_TrayWnd（文档「SHAppBarMessage」的任务栏），最上层；左边「开始」按钮，右边时钟。
//   开着时用 SPI_SETWORKAREA 把工作区让出来（文档「SystemParametersInfoW」），最大化的窗口不盖住它；退出时还回去。
// - 开始菜单：点「开始」弹出菜单，列两个开始菜单文件夹（CSIDL_COMMON_PROGRAMS、CSIDL_PROGRAMS）里的快捷方式（.lnk），
//   子文件夹是子菜单（只往下一层）。点了先照 Windows 的做法 ShellExecuteExW 打开快捷方式；打不开的，照微软公开的
//   快捷方式格式（[MS-SHLLINK] Open Specifications）自己读出目标、参数、工作目录，CreateProcessW 起来。
// - 界面文字在资源里（shell.rc 的 STRINGTABLE，中文、英文各一份，照系统的界面语言选），不写死在代码里。
//
// 用法：keainie-shell.exe [--exit-after <秒>]（测试用：到时间自己退出）
#ifndef UNICODE
#define UNICODE
#endif
#ifndef _UNICODE
#define _UNICODE
#endif
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <shellapi.h>
#include <shlobj.h>
#include <stdio.h>
#include <stdlib.h>
#include <wchar.h>
#include "resource.h"

#define TASKBAR_HEIGHT 40
#define START_WIDTH 88
#define CLOCK_WIDTH 96
#define ID_START 100
#define ID_CLOCK 101
#define TIMER_CLOCK 1
#define TIMER_EXIT 2
#define FIRST_ITEM 1000
#define MAX_ITEMS 512

static HINSTANCE instance;
static HWND desktop, taskbar, start_button, clock_label;
static HFONT ui_font;
static RECT old_work_area;
static BOOL work_area_changed;
static WCHAR *items[MAX_ITEMS]; // 菜单项对应的快捷方式完整路径
static int item_count;

static void text(UINT id, WCHAR *out, int size) {
    if (!LoadStringW(instance, id, out, size)) out[0] = 0;
}

static void say(const char *format, ...) {
    va_list args;
    va_start(args, format);
    vfprintf(stdout, format, args);
    va_end(args);
    fflush(stdout);
}

// ---- 快捷方式（[MS-SHLLINK]）----

static WCHAR *read_counted(const BYTE **p, const BYTE *end, BOOL unicode) {
    if (*p + 2 > end) return NULL;
    WORD count = *(const WORD *)*p;
    *p += 2;
    size_t bytes = unicode ? count * 2u : count;
    if (*p + bytes > end) return NULL;
    WCHAR *s = calloc(count + 1, sizeof(WCHAR));
    if (unicode) memcpy(s, *p, bytes);
    else MultiByteToWideChar(CP_ACP, 0, (const char *)*p, count, s, count);
    *p += bytes;
    return s;
}

// 读出快捷方式的目标、参数、工作目录。读不懂答 FALSE。字符串用 free 放。
static BOOL parse_link(const WCHAR *path, WCHAR **target, WCHAR **arguments, WCHAR **directory) {
    *target = *arguments = *directory = NULL;
    HANDLE file = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
    if (file == INVALID_HANDLE_VALUE) return FALSE;
    DWORD size = GetFileSize(file, NULL), got = 0;
    BYTE *data = size && size < (1u << 20) ? malloc(size) : NULL;
    BOOL read = data && ReadFile(file, data, size, &got, NULL) && got == size;
    CloseHandle(file);
    if (!read || size < 0x4C || *(DWORD *)data != 0x4C) {
        free(data);
        return FALSE;
    }
    const BYTE *p = data + 0x4C, *end = data + size;
    DWORD flags = *(DWORD *)(data + 0x14);
    BOOL unicode = (flags & 0x80) != 0;
    if (flags & 0x1) { // HasLinkTargetIDList：跳过
        if (p + 2 > end) goto bad;
        p += 2 + *(const WORD *)p;
    }
    if (flags & 0x2) { // HasLinkInfo
        if (p + 0x1C > end) goto bad;
        DWORD info_size = *(const DWORD *)p, header = *(const DWORD *)(p + 4), info_flags = *(const DWORD *)(p + 8);
        DWORD base_offset = *(const DWORD *)(p + 16), suffix_offset = *(const DWORD *)(p + 24);
        if (p + info_size > end || info_size < 0x1C) goto bad;
        if (info_flags & 1) { // VolumeIDAndLocalBasePath
            if (header >= 0x24 && *(const DWORD *)(p + 28)) {
                const WCHAR *w = (const WCHAR *)(p + *(const DWORD *)(p + 28));
                const WCHAR *suffix = header >= 0x24 && *(const DWORD *)(p + 32) ? (const WCHAR *)(p + *(const DWORD *)(p + 32)) : L"";
                size_t n = wcslen(w) + wcslen(suffix) + 1;
                *target = calloc(n, sizeof(WCHAR));
                wcscpy(*target, w);
                wcscat(*target, suffix);
            } else if (base_offset < info_size) {
                const char *a = (const char *)(p + base_offset);
                const char *suffix = suffix_offset && suffix_offset < info_size ? (const char *)(p + suffix_offset) : "";
                char joined[2 * MAX_PATH];
                snprintf(joined, sizeof joined, "%s%s", a, suffix);
                int n = MultiByteToWideChar(CP_ACP, 0, joined, -1, NULL, 0);
                *target = calloc(n, sizeof(WCHAR));
                MultiByteToWideChar(CP_ACP, 0, joined, -1, *target, n);
            }
        }
        p += info_size;
    }
    WCHAR *name = NULL, *relative = NULL;
    if (flags & 0x4) name = read_counted(&p, end, unicode);
    if (flags & 0x8) relative = read_counted(&p, end, unicode);
    if (flags & 0x10) *directory = read_counted(&p, end, unicode);
    if (flags & 0x20) *arguments = read_counted(&p, end, unicode);
    free(name);
    if (!*target && relative) { // 相对快捷方式自己所在的文件夹
        WCHAR folder[MAX_PATH * 2], full[MAX_PATH * 2];
        wcsncpy(folder, path, MAX_PATH * 2 - 1);
        folder[MAX_PATH * 2 - 1] = 0;
        WCHAR *slash = wcsrchr(folder, L'\\');
        if (slash) slash[1] = 0;
        _snwprintf(full, MAX_PATH * 2, L"%s%s", folder, relative);
        full[MAX_PATH * 2 - 1] = 0;
        *target = _wcsdup(full);
    }
    free(relative);
    free(data);
    return *target != NULL;
bad:
    free(data);
    return FALSE;
}

static BOOL launch(const WCHAR *link) {
    SHELLEXECUTEINFOW info = {sizeof info};
    info.fMask = SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI;
    info.lpFile = link;
    info.nShow = SW_SHOWNORMAL;
    if (ShellExecuteExW(&info)) {
        say("shell/launch\tshellexecute\t%ls\n", link);
        return TRUE;
    }
    DWORD shell_error = GetLastError();
    WCHAR *target, *arguments, *directory;
    if (!parse_link(link, &target, &arguments, &directory)) {
        say("shell/launch\tfailed\t%lu\t%ls\n", shell_error, link);
        return FALSE;
    }
    size_t n = wcslen(target) + (arguments ? wcslen(arguments) : 0) + 4;
    WCHAR *command = calloc(n, sizeof(WCHAR));
    _snwprintf(command, n, arguments && *arguments ? L"\"%s\" %s" : L"\"%s\"", target, arguments);
    STARTUPINFOW startup = {sizeof startup};
    PROCESS_INFORMATION process;
    BOOL ok = CreateProcessW(target, command, NULL, NULL, FALSE, 0, NULL,
                             directory && *directory ? directory : NULL, &startup, &process);
    if (ok) {
        CloseHandle(process.hThread);
        CloseHandle(process.hProcess);
        say("shell/launch\tcreateprocess\t%ls\n", target);
    } else {
        say("shell/launch\tfailed\t%lu\t%lu\t%ls\n", shell_error, GetLastError(), target);
    }
    free(command);
    free(target);
    free(arguments);
    free(directory);
    return ok;
}

// ---- 开始菜单 ----

static int compare_names(const void *a, const void *b) {
    return lstrcmpiW(*(WCHAR *const *)a, *(WCHAR *const *)b);
}

static BOOL ends_with_link(const WCHAR *name) {
    size_t n = wcslen(name);
    return n > 4 && !lstrcmpiW(name + n - 4, L".lnk");
}

// 把一个文件夹里的快捷方式加进菜单，子文件夹做成子菜单（depth 层以内）
static int add_folder(HMENU menu, const WCHAR *folder, int depth) {
    WCHAR pattern[MAX_PATH * 2];
    _snwprintf(pattern, MAX_PATH * 2, L"%s\\*", folder);
    WIN32_FIND_DATAW found;
    HANDLE find = FindFirstFileW(pattern, &found);
    if (find == INVALID_HANDLE_VALUE) return 0;
    WCHAR *names[256];
    BOOL is_folder[256];
    int count = 0;
    do {
        if (found.cFileName[0] == L'.' || count == 256) continue;
        BOOL dir = (found.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) != 0;
        if (!dir && !ends_with_link(found.cFileName)) continue;
        if (dir && depth == 0) continue;
        names[count] = _wcsdup(found.cFileName);
        is_folder[count] = dir;
        count++;
    } while (FindNextFileW(find, &found));
    FindClose(find);
    // 先文件夹后快捷方式，各按名字排
    WCHAR *folders[256], *links[256];
    int nf = 0, nl = 0;
    for (int i = 0; i < count; i++) {
        if (is_folder[i]) folders[nf++] = names[i];
        else links[nl++] = names[i];
    }
    qsort(folders, nf, sizeof(WCHAR *), compare_names);
    qsort(links, nl, sizeof(WCHAR *), compare_names);
    int added = 0;
    for (int i = 0; i < nf; i++) {
        WCHAR sub_path[MAX_PATH * 2];
        _snwprintf(sub_path, MAX_PATH * 2, L"%s\\%s", folder, folders[i]);
        HMENU sub = CreatePopupMenu();
        if (add_folder(sub, sub_path, depth - 1)) {
            AppendMenuW(menu, MF_POPUP | MF_STRING, (UINT_PTR)sub, folders[i]);
            added++;
        } else {
            DestroyMenu(sub);
        }
        free(folders[i]);
    }
    for (int i = 0; i < nl; i++) {
        if (item_count < MAX_ITEMS) {
            WCHAR full[MAX_PATH * 2], label[MAX_PATH];
            _snwprintf(full, MAX_PATH * 2, L"%s\\%s", folder, links[i]);
            wcsncpy(label, links[i], MAX_PATH - 1);
            label[MAX_PATH - 1] = 0;
            label[wcslen(label) - 4] = 0; // 去掉 .lnk
            items[item_count] = _wcsdup(full);
            AppendMenuW(menu, MF_STRING, FIRST_ITEM + item_count, label);
            item_count++;
            added++;
        }
        free(links[i]);
    }
    return added;
}

static void programs_folder(int csidl, const WCHAR *variable, const WCHAR *below, WCHAR *out) {
    out[0] = 0;
    if (SUCCEEDED(SHGetFolderPathW(NULL, csidl, NULL, SHGFP_TYPE_CURRENT, out)) && out[0]) return;
    WCHAR base[MAX_PATH];
    if (GetEnvironmentVariableW(variable, base, MAX_PATH)) _snwprintf(out, MAX_PATH, L"%s\\%s", base, below);
}

static void show_start_menu(void) {
    for (int i = 0; i < item_count; i++) free(items[i]);
    item_count = 0;
    HMENU menu = CreatePopupMenu();
    WCHAR common[MAX_PATH], mine[MAX_PATH], label[128];
    programs_folder(CSIDL_COMMON_PROGRAMS, L"ProgramData", L"Microsoft\\Windows\\Start Menu\\Programs", common);
    programs_folder(CSIDL_PROGRAMS, L"APPDATA", L"Microsoft\\Windows\\Start Menu\\Programs", mine);
    int added = 0;
    if (common[0]) added += add_folder(menu, common, 1);
    if (mine[0] && lstrcmpiW(mine, common)) {
        HMENU own = CreatePopupMenu();
        int n = add_folder(own, mine, 1);
        if (n) {
            if (added) AppendMenuW(menu, MF_SEPARATOR, 0, NULL);
            // 两边的直接排在一起：自己的放在后面
            int count = GetMenuItemCount(own);
            for (int i = 0; i < count; i++) {
                WCHAR name[MAX_PATH];
                MENUITEMINFOW info = {sizeof info};
                info.fMask = MIIM_STRING | MIIM_ID | MIIM_SUBMENU;
                info.dwTypeData = name;
                info.cch = MAX_PATH;
                GetMenuItemInfoW(own, i, TRUE, &info);
                if (info.hSubMenu) {
                    AppendMenuW(menu, MF_POPUP | MF_STRING, (UINT_PTR)info.hSubMenu, name);
                    RemoveMenu(own, i, MF_BYPOSITION);
                    i--;
                    count--;
                } else {
                    AppendMenuW(menu, MF_STRING, info.wID, name);
                }
            }
            added += n;
        }
        DestroyMenu(own);
    }
    if (!added) {
        text(IDS_EMPTY, label, 128);
        AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, label);
    }
    AppendMenuW(menu, MF_SEPARATOR, 0, NULL);
    text(IDS_EXIT, label, 128);
    AppendMenuW(menu, MF_STRING, IDM_EXIT, label);
    say("shell/menu\t%d\tcommon=%ls\tmine=%ls\n", added, common, mine);

    RECT r;
    GetWindowRect(start_button, &r);
    SetForegroundWindow(taskbar);
    UINT chosen = TrackPopupMenu(menu, TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD | TPM_NONOTIFY,
                                 r.left, r.top, 0, taskbar, NULL);
    PostMessageW(taskbar, WM_NULL, 0, 0);
    DestroyMenu(menu);
    if (chosen == IDM_EXIT) {
        PostQuitMessage(0);
    } else if (chosen >= FIRST_ITEM && chosen < FIRST_ITEM + (UINT)item_count) {
        say("shell/chosen\t%ls\n", items[chosen - FIRST_ITEM]);
        launch(items[chosen - FIRST_ITEM]);
    }
}

// ---- 窗口 ----

static void update_clock(void) {
    WCHAR now[32];
    if (GetTimeFormatW(LOCALE_USER_DEFAULT, TIME_NOSECONDS, NULL, NULL, now, 32)) SetWindowTextW(clock_label, now);
}

static LRESULT CALLBACK taskbar_proc(HWND hwnd, UINT msg, WPARAM wparam, LPARAM lparam) {
    switch (msg) {
    case WM_CREATE: {
        WCHAR label[64];
        text(IDS_START, label, 64);
        start_button = CreateWindowExW(0, L"BUTTON", label, WS_CHILD | WS_VISIBLE | BS_PUSHBUTTON,
                                       4, 4, START_WIDTH, TASKBAR_HEIGHT - 8, hwnd, (HMENU)ID_START, instance, NULL);
        RECT r;
        GetClientRect(hwnd, &r);
        clock_label = CreateWindowExW(0, L"STATIC", L"", WS_CHILD | WS_VISIBLE | SS_CENTER | SS_CENTERIMAGE,
                                      r.right - CLOCK_WIDTH - 4, 4, CLOCK_WIDTH, TASKBAR_HEIGHT - 8, hwnd,
                                      (HMENU)ID_CLOCK, instance, NULL);
        SendMessageW(start_button, WM_SETFONT, (WPARAM)ui_font, TRUE);
        SendMessageW(clock_label, WM_SETFONT, (WPARAM)ui_font, TRUE);
        update_clock();
        SetTimer(hwnd, TIMER_CLOCK, 1000, NULL);
        return 0;
    }
    case WM_COMMAND:
        if (LOWORD(wparam) == ID_START && HIWORD(wparam) == BN_CLICKED) show_start_menu();
        return 0;
    case WM_TIMER:
        if (wparam == TIMER_CLOCK) update_clock();
        if (wparam == TIMER_EXIT) PostQuitMessage(0);
        return 0;
    case WM_CTLCOLORSTATIC:
        SetBkMode((HDC)wparam, TRANSPARENT);
        SetTextColor((HDC)wparam, RGB(255, 255, 255));
        return (LRESULT)GetStockObject(NULL_BRUSH);
    case WM_CLOSE:
        return 0; // 任务栏不让人关
    case WM_DESTROY:
        PostQuitMessage(0);
        return 0;
    }
    return DefWindowProcW(hwnd, msg, wparam, lparam);
}

static LRESULT CALLBACK desktop_proc(HWND hwnd, UINT msg, WPARAM wparam, LPARAM lparam) {
    switch (msg) {
    case WM_PAINT: {
        PAINTSTRUCT ps;
        HDC dc = BeginPaint(hwnd, &ps);
        RECT r;
        GetClientRect(hwnd, &r);
        HBRUSH back = CreateSolidBrush(RGB(42, 96, 140));
        FillRect(dc, &r, back);
        DeleteObject(back);
        WCHAR name[64];
        text(IDS_DESKTOP_MARK, name, 64);
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, RGB(150, 190, 220));
        HFONT old = SelectObject(dc, ui_font);
        r.right -= 16;
        r.bottom -= TASKBAR_HEIGHT + 12;
        DrawTextW(dc, name, -1, &r, DT_RIGHT | DT_BOTTOM | DT_SINGLELINE);
        SelectObject(dc, old);
        EndPaint(hwnd, &ps);
        return 0;
    }
    case WM_ERASEBKGND:
        return 1;
    case WM_WINDOWPOSCHANGING:
        // 桌面一直在最底下
        ((WINDOWPOS *)lparam)->hwndInsertAfter = HWND_BOTTOM;
        return 0;
    case WM_CLOSE:
        return 0;
    }
    return DefWindowProcW(hwnd, msg, wparam, lparam);
}

int WINAPI wWinMain(HINSTANCE hinstance, HINSTANCE prev, PWSTR cmdline, int show) {
    (void)prev;
    (void)show;
    instance = hinstance;
    int argc;
    WCHAR **argv = CommandLineToArgvW(GetCommandLineW(), &argc);
    int exit_after = 0;
    for (int i = 1; argv && i + 1 < argc; i++)
        if (!wcscmp(argv[i], L"--exit-after")) exit_after = _wtoi(argv[i + 1]);
    (void)cmdline;

    NONCLIENTMETRICSW metrics = {sizeof metrics};
    if (SystemParametersInfoW(SPI_GETNONCLIENTMETRICS, sizeof metrics, &metrics, 0))
        ui_font = CreateFontIndirectW(&metrics.lfMessageFont);
    if (!ui_font) ui_font = GetStockObject(DEFAULT_GUI_FONT);

    int width = GetSystemMetrics(SM_CXSCREEN), height = GetSystemMetrics(SM_CYSCREEN);
    WNDCLASSW wc = {0};
    wc.hInstance = hinstance;
    wc.hCursor = LoadCursorW(NULL, IDC_ARROW);
    wc.lpfnWndProc = desktop_proc;
    wc.lpszClassName = L"Progman";
    RegisterClassW(&wc);
    wc.lpfnWndProc = taskbar_proc;
    wc.hbrBackground = CreateSolidBrush(RGB(24, 28, 36));
    wc.lpszClassName = L"Shell_TrayWnd";
    RegisterClassW(&wc);

    desktop = CreateWindowExW(WS_EX_TOOLWINDOW, L"Progman", L"Program Manager", WS_POPUP | WS_VISIBLE,
                              0, 0, width, height, NULL, NULL, hinstance, NULL);
    SetWindowPos(desktop, HWND_BOTTOM, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    HMODULE user = GetModuleHandleW(L"user32.dll");
    BOOL(WINAPI * set_shell_window)(HWND) = user ? (void *)GetProcAddress(user, "SetShellWindow") : NULL;
    if (set_shell_window) set_shell_window(desktop);

    taskbar = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, L"Shell_TrayWnd", L"", WS_POPUP | WS_VISIBLE,
                              0, height - TASKBAR_HEIGHT, width, TASKBAR_HEIGHT, NULL, NULL, hinstance, NULL);

    RECT work = {0, 0, width, height - TASKBAR_HEIGHT};
    if (SystemParametersInfoW(SPI_GETWORKAREA, 0, &old_work_area, 0) &&
        SystemParametersInfoW(SPI_SETWORKAREA, 0, &work, 0))
        work_area_changed = TRUE;
    say("shell/ready\t%dx%d\tdesktop=%d\ttaskbar=%d\tworkarea=%d\n", width, height, desktop != NULL, taskbar != NULL,
        work_area_changed);
    if (exit_after > 0) SetTimer(taskbar, TIMER_EXIT, exit_after * 1000, NULL);

    MSG msg;
    while (GetMessageW(&msg, NULL, 0, 0) > 0) {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    if (work_area_changed) SystemParametersInfoW(SPI_SETWORKAREA, 0, &old_work_area, 0);
    say("shell/exit\n");
    return 0;
}
