// SPDX-License-Identifier: MIT
// 安装包的题：同一个安装包在真 Windows 和底座上各装一遍、卸一遍，每一步以后把盘上的文件、登记项、快捷方式、窗口里有什么打出来，一行一样，两边逐行对。
//   look.exe nsis          点着装：一页页走，每页打窗口里有哪些控件；装完看、开、卸
//   look.exe nsis-silent   静默装、静默卸
//   look.exe msi           msiexec 装 msi.c 做的包：点着装、再开一遍挑卸载
//   look.exe msi-silent    静默装、弄坏了修、卸
//   look.exe steps         带写成 dll 的自定义动作的 MSI：装、装到一半不成退回来、换新版、不带 /q 的卸和装
//   look.exe sfx           自解压的
// 安装包在哪：后面跟 at:<文件夹>；没给就用编进来的（ask.sh 把包变成 package.h 放在文件头上，定义 PACKED）。
// 库：-lole32 -loleaut32 -luuid -lshell32 -lshlwapi -ladvapi32 -luser32 -lversion -lmsi
#define COBJMACROS
#define UNICODE
#define _UNICODE
#include <windows.h>
#include <shellapi.h>
#include <shlobj.h>
#include <commctrl.h>
#include <fcntl.h>
#include <io.h>
#include <msi.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <wchar.h>

typedef struct { const wchar_t *name; const char *text; } Packed;
#ifdef PACKED
static const Packed *packed_list(void);
#endif

static wchar_t packages[MAX_PATH], temporary[MAX_PATH];
static struct { wchar_t path[MAX_PATH]; const wchar_t *name; } places[16];
static int place_count;

/// 一行 UTF-8
static void say(const wchar_t *format, ...)
{
    static wchar_t text[9000];
    static char out[27000];
    va_list list;
    va_start(list, format);
    int n = _vsnwprintf(text, 8990, format, list);
    va_end(list);
    if (n < 0) n = 8990;
    text[n] = 0;
    // 换行这类写成看得见的
    int o = 0;
    for (wchar_t *p = text; *p; p++) {
        if (*p == '\r') { out[o++] = '\\'; out[o++] = 'r'; }
        else if (*p == '\n') { out[o++] = '\\'; out[o++] = 'n'; }
        else if (*p == '\t') { out[o++] = '\\'; out[o++] = 't'; }
        else {
            int units = (*p & 0xFC00) == 0xD800 && (p[1] & 0xFC00) == 0xDC00 ? 2 : 1;
            o += WideCharToMultiByte(CP_UTF8, 0, p, units, out + o, 8, NULL, NULL);
            p += units - 1;
        }
    }
    out[o++] = '\n';
    fwrite(out, 1, o, stdout);
    fflush(stdout);
}

static void place(int folder, const wchar_t *name)
{
    if (SHGetFolderPathW(NULL, folder, NULL, 0, places[place_count].path) == S_OK && places[place_count].path[0])
        places[place_count++].name = name;
}

/// 路径里跟着机器走的那一截（用户的文件夹、临时文件夹）换成名字
static const wchar_t *plain(const wchar_t *text)
{
    static wchar_t kept[4][5000];
    static int turn;
    wchar_t *out = kept[turn = (turn + 1) & 3];
    size_t o = 0;
    while (*text && o < 4800) {
        int hit = 0;
        for (int i = 0; i < place_count && !hit; i++) {
            size_t n = wcslen(places[i].path);
            if (n && !_wcsnicmp(text, places[i].path, n)) {
                o += swprintf(out + o, 5000 - o, L"<%ls>", places[i].name);
                text += n;
                hit = 1;
            }
        }
        if (!hit) out[o++] = *text++;
    }
    out[o] = 0;
    return out;
}

static unsigned long long hash_of(const wchar_t *path)
{
    static unsigned char block[65536];
    unsigned long long h = 14695981039346656037ull;
    HANDLE f = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, NULL, OPEN_EXISTING, 0, NULL);
    DWORD got;
    if (f == INVALID_HANDLE_VALUE) return 0;
    while (ReadFile(f, block, sizeof block, &got, NULL) && got) for (DWORD i = 0; i < got; i++) h = (h ^ block[i]) * 1099511628211ull;
    CloseHandle(f);
    return h;
}

/// 一个文件夹里的，照系统列的次序；`sizes`：连大小、内容的指纹、时间一起
static void files(const wchar_t *root, const wchar_t *under)
{
    wchar_t pattern[1000], path[1000];
    WIN32_FIND_DATAW d;
    swprintf(pattern, 1000, L"%ls%ls\\*", root, under);
    HANDLE h = FindFirstFileW(pattern, &d);
    if (h == INVALID_HANDLE_VALUE) {
        say(L"  %ls：没有，错误 %lu", plain(pattern), GetLastError());
        return;
    }
    do {
        if (!wcscmp(d.cFileName, L".") || !wcscmp(d.cFileName, L"..")) continue;
        swprintf(path, 1000, L"%ls%ls\\%ls", root, under, d.cFileName);
        // 归档、未索引两位跟着卷走，不比
        DWORD attributes = d.dwFileAttributes & ~(FILE_ATTRIBUTE_ARCHIVE | FILE_ATTRIBUTE_NOT_CONTENT_INDEXED | FILE_ATTRIBUTE_NORMAL);
        if (d.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) {
            say(L"  夹 %ls\\%ls 属性 %lx", under, d.cFileName, attributes);
            swprintf(path, 1000, L"%ls\\%ls", under, d.cFileName);
            wchar_t *next = _wcsdup(path);
            files(root, next);
            free(next);
        } else {
            SYSTEMTIME t;
            FILETIME here;
            FileTimeToSystemTime(&d.ftLastWriteTime, &t);
            // cab 里记的是当地时间（msi.c 按世界时记的），装出来的当地时间才是原来那个
            if (t.wHour != 3 && FileTimeToLocalFileTime(&d.ftLastWriteTime, &here)) FileTimeToSystemTime(&here, &t);
            const wchar_t *when = t.wYear == 2026 && t.wMonth == 1 && t.wDay == 2 ? L"原来的时间" : L"新";
            if (t.wYear == 2026 && t.wMonth == 1 && t.wDay == 2 && (t.wHour != 3 || t.wMinute != 4 || t.wSecond != 6)) when = L"时间差了";
            const wchar_t *dot = wcsrchr(d.cFileName, '.');
            if (dot && (!_wcsicmp(dot, L".lnk") || !_wcsicmp(dot, L".tmp") || !_wcsicmp(dot, L".msi") || !_wcsicmp(dot, L".log")) && wcsicmp(d.cFileName, L"write.log"))
                say(L"  文件 %ls\\%ls 属性 %lx %ls", under, d.cFileName, attributes, when);
            else
                say(L"  文件 %ls\\%ls %lu 字节 %016llx 属性 %lx %ls", under, d.cFileName, d.nFileSizeLow, hash_of(path), attributes, when);
        }
    } while (FindNextFileW(h, &d));
    FindClose(h);
}

static void one_value(const wchar_t *name, DWORD kind, const BYTE *data, DWORD size, int deep)
{
    static wchar_t text[6000];
    static const wchar_t *kinds[] = { L"无", L"SZ", L"EXPAND", L"BINARY", L"DWORD", L"DWORD_BE", L"LINK", L"MULTI", L"", L"", L"", L"QWORD" };
    int n = 0;
    text[0] = 0;
    if (!wcscmp(name, L"InstallDate") || !wcscmp(name, L"InstallSource")) { // 哪天、从哪装的，跟着机器走
        say(L"  %*ls值 %ls %ls %ls", deep * 2, L"", name, kind < 12 ? kinds[kind] : L"？", size > 2 ? L"（有）" : L"（空的）");
        return;
    }
    if (kind == REG_SZ || kind == REG_EXPAND_SZ || kind == REG_MULTI_SZ) {
        const wchar_t *p = (const wchar_t *)data;
        for (DWORD i = 0; i < size / 2 && n < 5900; i++) {
            if (p[i]) text[n++] = p[i];
            else if (kind == REG_MULTI_SZ || i != size / 2 - 1) { text[n++] = L'|'; }
        }
        if (!size || p[size / 2 - 1]) { wcscpy(text + n, L"（没有结尾的 0）"); n += (int)wcslen(text + n); }
        text[n] = 0;
    } else if (kind == REG_DWORD && size == 4) swprintf(text, 6000, L"%08lx", *(DWORD *)data);
    else for (DWORD i = 0; i < size && i < 200; i++) n += swprintf(text + n, 6000 - n, L"%02x", data[i]);
    say(L"  %*ls值 %ls %ls = %ls", deep * 2, L"", *name ? name : L"（默认）", kind < 12 ? kinds[kind] : L"？", plain(text));
}

static int sorted;

/// 一把键连下面的
static void key(HKEY root, const wchar_t *path, REGSAM view, int deep)
{
    static BYTE data[20000];
    HKEY k;
    LONG e = RegOpenKeyExW(root, path, 0, KEY_READ | view, &k);
    if (e) {
        say(L"  %*ls%ls：没有，错误 %ld", deep * 2, L"", path, e);
        return;
    }
    say(L"  %*ls键 %ls", deep * 2, L"", path);
    wchar_t name[600];
    wchar_t *names[100];
    int count = 0;
    for (; count < 100; count++) {
        DWORD n = 600;
        if (RegEnumValueW(k, count, name, &n, NULL, NULL, NULL, NULL)) break;
        names[count] = _wcsdup(name);
    }
    // 系统照写的先后列；MSI 写的先后是它自己的事，按名字排了再比
    for (int i = 0; sorted && i < count; i++)
        for (int j = i + 1; j < count; j++)
            if (_wcsicmp(names[j], names[i]) < 0) { wchar_t *one = names[i]; names[i] = names[j]; names[j] = one; }
    for (int i = 0; i < count; i++) {
        DWORD size = sizeof data, kind;
        wcscpy(name, names[i]);
        free(names[i]);
        if (RegQueryValueExW(k, name, NULL, &kind, data, &size)) continue;
        one_value(name, kind, data, size, deep + 1);
    }
    for (DWORD i = 0;; i++) {
        DWORD n = 600;
        if (RegEnumKeyExW(k, i, name, &n, NULL, NULL, NULL, NULL)) break;
        wchar_t *next = _wcsdup(name);
        key(k, next, view, deep + 1);
        free(next);
    }
    RegCloseKey(k);
}

static void both(HKEY root, const wchar_t *called, const wchar_t *path)
{
    say(L"%ls\\%ls 64 位那边", called, path);
    key(root, path, KEY_WOW64_64KEY, 0);
    say(L"%ls\\%ls 32 位那边", called, path);
    key(root, path, KEY_WOW64_32KEY, 0);
}

static void value(HKEY root, const wchar_t *path, const wchar_t *name)
{
    static BYTE data[4000];
    for (int side = 0; side < 2; side++) {
        HKEY k;
        DWORD size = sizeof data, kind;
        LONG e = RegOpenKeyExW(root, path, 0, KEY_READ | (side ? KEY_WOW64_32KEY : KEY_WOW64_64KEY), &k);
        say(L"%ls 的 %ls，%ls 位那边", path, name, side ? L"32" : L"64");
        if (!e) {
            e = RegQueryValueExW(k, name, NULL, &kind, data, &size);
            RegCloseKey(k);
        }
        if (e) say(L"  没有，错误 %ld", e);
        else one_value(name, kind, data, size, 0);
    }
}

static DWORD at32(const BYTE *p) { return p[0] | p[1] << 8 | p[2] << 16 | (DWORD)p[3] << 24; }

/// 快捷方式文件里头（公开的格式 [MS-SHLLINK]）：头里的几样、LinkInfo、几串字、后面有哪几块
static void inside(const wchar_t *path)
{
    static BYTE b[20000];
    static wchar_t text[3000];
    DWORD got = 0;
    HANDLE f = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
    if (f == INVALID_HANDLE_VALUE) return;
    ReadFile(f, b, sizeof b, &got, NULL);
    CloseHandle(f);
    if (got < 0x4c) return;
    DWORD flags = at32(b + 0x14), at = 0x4c;
    FILETIME t;
    SYSTEMTIME s;
    memcpy(&t, b + 0x2c, 8);
    FileTimeToSystemTime(&t, &s);
    say(L"  里头：记号 %08lx 属性 %lx 改的时间 %ls 大小 %lu 图标 %ld 显示 %lu 热键 %04x", flags, at32(b + 0x18) & ~0x2020,
        !t.dwHighDateTime ? L"没有" : s.wYear == 2026 && s.wMonth == 1 && s.wDay == 2 ? L"原来的" : L"新的", at32(b + 0x34), at32(b + 0x38), at32(b + 0x3c), b[0x40] | b[0x41] << 8);
    if (flags & 1) {
        int items = 0;
        DWORD end = at + 2 + (b[at] | b[at + 1] << 8);
        for (DWORD p = at + 2; p + 2 <= end && (b[p] | b[p + 1] << 8); p += b[p] | b[p + 1] << 8) {
            items++;
            if (items <= 2) say(L"  里头：第 %d 项 %u 字节，头一个 %02x", items, b[p] | b[p + 1] << 8, b[p + 2]);
        }
        say(L"  里头：一共 %d 项", items);
        at = end;
    }
    if (flags & 2) {
        const BYTE *l = b + at;
        say(L"  里头：LinkInfo 头 %lx 记号 %lx 卷 %lx 种类 %lu", at32(l + 4), at32(l + 8), at32(l + 12), at32(l + 12) ? at32(l + at32(l + 12) + 4) : 0);
        MultiByteToWideChar(CP_ACP, 0, (const char *)l + at32(l + 16), -1, text, 3000);
        say(L"  里头：本地路径（窄） %ls", text);
        MultiByteToWideChar(CP_ACP, 0, (const char *)l + at32(l + 24), -1, text, 3000);
        say(L"  里头：后半截（窄） %ls", text);
        if (at32(l + 4) >= 0x24) {
            say(L"  里头：本地路径 %ls", (const wchar_t *)(l + at32(l + 0x1c)));
            say(L"  里头：后半截 %ls", (const wchar_t *)(l + at32(l + 0x20)));
        }
        at += at32(l);
    }
    static const wchar_t *names[] = { L"名字", L"相对路径", L"在哪跑", L"参数", L"图标" };
    for (int i = 0; i < 5; i++) {
        if (!(flags & 4u << i)) continue;
        int n = b[at] | b[at + 1] << 8;
        memcpy(text, b + at + 2, n * 2);
        text[n] = 0;
        say(L"  里头：%ls %d 个字%ls %ls", names[i], n, n && !text[n - 1] ? L"（带结尾的 0）" : L"", i == 1 ? L"" : plain(text));
        if (i == 1) {
            const wchar_t *p = text;
            while (!wcsncmp(p, L"..\\", 3)) p += 3;
            say(L"  里头：相对路径去掉 ..\\ 是 %ls", p);
        }
        at += 2 + n * 2;
    }
    while (at + 8 <= got && at32(b + at) >= 8) {
        say(L"  里头：块 %08lx %lx 字节", at32(b + at + 4), at32(b + at));
        at += at32(b + at);
    }
    say(L"  里头：剩 %lu 字节", got - at);
}

/// 一个快捷方式里写着什么
static void shortcut(const wchar_t *path)
{
    IShellLinkW *link;
    IPersistFile *file;
    wchar_t text[2000], icon[1000];
    WIN32_FIND_DATAW found;
    WORD hot = 0;
    int show = 0, index = 0;
    say(L"快捷方式 %ls", plain(path));
    if (GetFileAttributesW(path) == INVALID_FILE_ATTRIBUTES) {
        say(L"  没有，错误 %lu", GetLastError());
        return;
    }
    HRESULT h = CoCreateInstance(&CLSID_ShellLink, NULL, CLSCTX_INPROC_SERVER, &IID_IShellLinkW, (void **)&link);
    if (h) {
        say(L"  建不出 ShellLink %08lx", h);
        return;
    }
    IShellLinkW_QueryInterface(link, &IID_IPersistFile, (void **)&file);
    h = IPersistFile_Load(file, path, STGM_READ);
    say(L"  读 %08lx", h);
    text[0] = 0;
    h = IShellLinkW_GetPath(link, text, 2000, &found, SLGP_RAWPATH);
    say(L"  指着 %08lx %ls", h, plain(text));
    text[0] = 0;
    h = IShellLinkW_GetArguments(link, text, 2000);
    say(L"  参数 %08lx %ls", h, plain(text));
    text[0] = 0;
    h = IShellLinkW_GetWorkingDirectory(link, text, 2000);
    say(L"  在哪跑 %08lx %ls", h, plain(text));
    text[0] = 0;
    h = IShellLinkW_GetDescription(link, text, 2000);
    say(L"  说明 %08lx %ls", h, plain(text));
    icon[0] = 0;
    h = IShellLinkW_GetIconLocation(link, icon, 1000, &index);
    say(L"  图标 %08lx %ls,%d", h, plain(icon), index);
    h = IShellLinkW_GetHotkey(link, &hot);
    say(L"  热键 %08lx %04x", h, hot);
    h = IShellLinkW_GetShowCmd(link, &show);
    say(L"  怎么显示 %08lx %d", h, show);
    IShellLinkDataList *more;
    if (!IShellLinkW_QueryInterface(link, &IID_IShellLinkDataList, (void **)&more)) {
        DWORD flags = 0;
        h = IShellLinkDataList_GetFlags(more, &flags);
        say(L"  记号 %08lx %08lx", h, flags);
        IShellLinkDataList_Release(more);
    }
    IPersistFile_Release(file);
    IShellLinkW_Release(link);
    inside(path);
}

/// 等一个文件写好（大小不再变），打它的内容
static void content(const wchar_t *path)
{
    char bytes[3000];
    DWORD got = 0;
    HANDLE f = INVALID_HANDLE_VALUE;
    for (int i = 0; i < 20 && f == INVALID_HANDLE_VALUE; i++) {
        f = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
        if (f == INVALID_HANDLE_VALUE) Sleep(100);
    }
    if (f == INVALID_HANDLE_VALUE) {
        say(L"  %ls：没有，错误 %lu", plain(path), GetLastError());
        return;
    }
    ReadFile(f, bytes, sizeof bytes - 1, &got, NULL);
    CloseHandle(f);
    bytes[got] = 0;
    for (char *line = strtok(bytes, "\r\n"); line; line = strtok(NULL, "\r\n")) {
        wchar_t text[3000];
        MultiByteToWideChar(CP_UTF8, 0, line, -1, text, 3000);
        wchar_t *made = wcsstr(text, L"\\7zS"); // 解开用的文件夹，名字每回不一样
        if (made) for (wchar_t *c = made + 4; *c && *c != '\\'; c++) *c = 'x';
        say(L"  | %ls", plain(text));
    }
}

static DWORD run(const wchar_t *command, DWORD wait, PROCESS_INFORMATION *kept)
{
    STARTUPINFOW s = { sizeof s };
    PROCESS_INFORMATION p;
    DWORD code = 0;
    wchar_t *line = _wcsdup(command);
    BOOL good = CreateProcessW(NULL, line, NULL, NULL, FALSE, 0, NULL, temporary, &s, &p);
    free(line);
    if (!good) {
        say(L"  开不了 %ls：错误 %lu", plain(command), GetLastError());
        if (kept) memset(kept, 0, sizeof *kept);
        return ~0u;
    }
    if (kept) {
        *kept = p;
        return 0;
    }
    if (WaitForSingleObject(p.hProcess, wait)) {
        say(L"  %lu 毫秒还没完，停掉", wait);
        TerminateProcess(p.hProcess, 99);
    }
    GetExitCodeProcess(p.hProcess, &code);
    CloseHandle(p.hProcess);
    CloseHandle(p.hThread);
    return code;
}

/// 照外壳的办法打开（双击）
static void shell(const wchar_t *verb, const wchar_t *path, const wchar_t *arguments)
{
    SHELLEXECUTEINFOW x = { sizeof x };
    x.fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_FLAG_NO_UI;
    x.lpVerb = verb;
    x.lpFile = path;
    x.lpParameters = arguments;
    x.nShow = SW_SHOWNORMAL;
    BOOL good = ShellExecuteExW(&x);
    DWORD code = 12345;
    if (good && x.hProcess) {
        WaitForSingleObject(x.hProcess, 30000);
        GetExitCodeProcess(x.hProcess, &code);
        CloseHandle(x.hProcess);
    }
    say(L"外壳打开 %ls（%ls）：%d，错误 %lu，退出码 %lu", plain(path), verb ? verb : L"默认", good, good ? 0 : GetLastError(), code);
}

// ---- 一页页走 ----

typedef struct { const wchar_t *title; HWND found; } Want;

static BOOL CALLBACK match(HWND w, LPARAM at)
{
    Want *want = (Want *)at;
    wchar_t name[300], title[300];
    GetClassNameW(w, name, 300);
    GetWindowTextW(w, title, 300);
    if (!IsWindowVisible(w) || !wcsstr(title, want->title)) return TRUE;
    if (wcscmp(name, L"#32770") && wcscmp(name, L"NieNieDemo") && wcscmp(name, L"MsiDialogCloseClass") && wcscmp(name, L"TWizardForm")) return TRUE;
    want->found = w;
    return FALSE;
}

static HWND window_called(const wchar_t *title, DWORD wait)
{
    for (DWORD spent = 0;; spent += 50) {
        Want want = { title, NULL };
        EnumWindows(match, (LPARAM)&want);
        if (want.found || spent >= wait) return want.found;
        Sleep(50);
    }
}

static RECT frame_of_page;
static wchar_t page_text[60000];
static size_t page_length;

static void add(const wchar_t *format, ...)
{
    va_list list;
    va_start(list, format);
    int n = _vsnwprintf(page_text + page_length, 59000 - page_length, format, list);
    va_end(list);
    if (n > 0) page_length += n;
}

/// 位置、大小跟着字体走，另外打一行
static int with_places;

static BOOL CALLBACK control(HWND w, LPARAM top)
{
    wchar_t name[200], text[3000];
    RECT r;
    int deep = 1;
    for (HWND up = GetAncestor(w, GA_PARENT); up && up != (HWND)top; up = GetAncestor(up, GA_PARENT)) deep++;
    GetClassNameW(w, name, 200);
    text[0] = 0;
    DWORD_PTR got = 0;
    SendMessageTimeoutW(w, WM_GETTEXT, 3000, (LPARAM)text, SMTO_ABORTIFHUNG, 3000, &got);
    LONG style = GetWindowLongW(w, GWL_STYLE), wide = GetWindowLongW(w, GWL_EXSTYLE);
    add(L"%*ls%ls #%d 样式 %08lx/%08lx%ls%ls “%ls”", deep * 2, L"", name, (int)(short)GetDlgCtrlID(w), style & ~WS_VISIBLE, wide,
        IsWindowVisible(w) ? L"" : L" 看不见", IsWindowEnabled(w) ? L"" : L" 按不动", plain(text));
    if (!_wcsicmp(name, L"Button") && ((style & 15) == BS_AUTOCHECKBOX || (style & 15) == BS_AUTORADIOBUTTON || (style & 15) == BS_CHECKBOX || (style & 15) == BS_RADIOBUTTON))
        add(L" 勾 %d", (int)SendMessageW(w, BM_GETCHECK, 0, 0));
    if (!_wcsicmp(name, L"msctls_progress32")) add(L" 到 %d", (int)SendMessageW(w, PBM_GETPOS, 0, 0));
    if (!_wcsicmp(name, L"SysTreeView32")) add(L" %d 项", (int)SendMessageW(w, TVM_GETCOUNT, 0, 0));
    if (!_wcsicmp(name, L"SysListView32")) add(L" %d 行", (int)SendMessageW(w, LVM_GETITEMCOUNT, 0, 0));
    if (!_wcsicmp(name, L"ComboBox") || !_wcsicmp(name, L"ListBox")) {
        int box = !_wcsicmp(name, L"ComboBox"), count = (int)SendMessageW(w, box ? CB_GETCOUNT : LB_GETCOUNT, 0, 0);
        add(L" %d 条，选着 %d：", count, (int)SendMessageW(w, box ? CB_GETCURSEL : LB_GETCURSEL, 0, 0));
        // 开始菜单里原来有什么跟着机器走，只有语言那个框照抄
        for (int i = 0; box && i < count && i < 10; i++) {
            text[0] = 0;
            SendMessageW(w, CB_GETLBTEXT, i, (LPARAM)text);
            add(L"[%ls]", text);
        }
    }
    if (with_places) {
        GetWindowRect(w, &r);
        add(L" @%ld,%ld %ldx%ld", r.left - frame_of_page.left, r.top - frame_of_page.top, r.right - r.left, r.bottom - r.top);
    }
    add(L"\n");
    return TRUE;
}

static void read_page(HWND top)
{
    wchar_t title[300], name[100];
    page_length = 0;
    page_text[0] = 0;
    GetWindowRect(top, &frame_of_page);
    GetWindowTextW(top, title, 300);
    GetClassNameW(top, name, 100);
    add(L"%ls 样式 %08lx/%08lx “%ls”", name, GetWindowLongW(top, GWL_STYLE), GetWindowLongW(top, GWL_EXSTYLE), title);
    if (with_places) add(L" %ldx%ld", frame_of_page.right - frame_of_page.left, frame_of_page.bottom - frame_of_page.top);
    add(L"\n");
    EnumChildWindows(top, control, (LPARAM)top);
}

/// 没等到时：现在桌面上看得见的顶层窗口
static BOOL CALLBACK show_window(HWND w, LPARAM none)
{
    (void)none;
    if (!IsWindowVisible(w)) return TRUE;
    read_page(w);
    for (wchar_t *line = page_text, *end; (end = wcschr(line, L'\n')); line = end + 1) {
        *end = 0;
        say(L"  ? %ls", line);
    }
    return TRUE;
}

/// 等这一页不动了、那个按钮按得下去，打出来；`before` 是上一页的样子，等到和它不一样
static HWND page(const wchar_t *called, const wchar_t *title, int button, DWORD wait)
{
    static wchar_t before[60000], last[60000];
    HWND top = NULL;
    int same = 0;
    DWORD spent;
    for (spent = 0; spent < wait; spent += 100) {
        top = window_called(title, 0);
        if (top) {
            read_page(top);
            HWND b = GetDlgItem(top, button);
            same = !wcscmp(page_text, last) ? same + 1 : 0;
            wcscpy(last, page_text);
            if (same >= 5 && wcscmp(page_text, before) && (!button || (b && IsWindowEnabled(b) && IsWindowVisible(b)))) break;
        }
        Sleep(100);
    }
    say(L"页 %ls", called);
    if (!top || spent >= wait) {
        say(L"  没等到");
        EnumWindows(show_window, 0);
        return NULL;
    }
    for (wchar_t *line = last, *end; (end = wcschr(line, L'\n')); line = end + 1) {
        *end = 0;
        say(L"  %ls", line);
    }
    read_page(top);
    wcscpy(before, page_text);
    last[0] = 0;
    return top;
}

static void press(HWND top, int id)
{
    HWND b = top ? GetDlgItem(top, id) : NULL;
    // 文档「BM_CLICK」说对话框不在前台时可能不管用（真 Windows 上开始菜单那一页就是），所以送按钮自己会送的 WM_COMMAND
    if (b) PostMessageW(top, WM_COMMAND, MAKEWPARAM(id, BN_CLICKED), (LPARAM)b);
    else say(L"  没有 %d 号按钮", id);
}

static BOOL CALLBACK find_deep(HWND w, LPARAM at)
{
    LONG_PTR *want = (LONG_PTR *)at;
    if (GetDlgCtrlID(w) != want[0] || !IsWindowVisible(w)) return TRUE;
    want[1] = (LONG_PTR)w;
    return FALSE;
}

static HWND deep(HWND top, int id)
{
    LONG_PTR want[2] = { id, 0 };
    if (top) EnumChildWindows(top, find_deep, (LPARAM)want);
    return (HWND)want[1];
}

// ---- 这个包装下去的东西在哪 ----

static wchar_t installed[MAX_PATH], programs[MAX_PATH], desktop[MAX_PATH];

static void look(const wchar_t *when)
{
    wchar_t path[1000];
    say(L"-- %ls：文件", when);
    files(installed, L"");
    say(L"-- %ls：登记项", when);
    both(HKEY_LOCAL_MACHINE, L"HKLM", L"Software\\NieNieDemo");
    both(HKEY_LOCAL_MACHINE, L"HKLM", L"Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\NieNieDemo");
    both(HKEY_LOCAL_MACHINE, L"HKLM", L"Software\\Microsoft\\Windows\\CurrentVersion\\App Paths\\nienie.exe");
    value(HKEY_LOCAL_MACHINE, L"Software\\RegisteredApplications", L"NieNieDemo");
    both(HKEY_CURRENT_USER, L"HKCU", L"Software\\NieNieDemo");
    both(HKEY_CLASSES_ROOT, L"HKCR", L".nienie");
    both(HKEY_CLASSES_ROOT, L"HKCR", L"NieNieDemo.Document");
    say(L"-- %ls：快捷方式", when);
    swprintf(path, 1000, L"%ls\\捏捏演示", programs);
    files(path, L"");
    static const wchar_t *names[] = { L"捏捏演示", L"report", L"卸载" };
    for (int i = 0; i < 3; i++) {
        swprintf(path, 1000, L"%ls\\捏捏演示\\%ls.lnk", programs, names[i]);
        shortcut(path);
    }
    swprintf(path, 1000, L"%ls\\捏捏演示.lnk", desktop);
    shortcut(path);
}

/// 装好的东西用起来：快捷方式、文件关联、App Paths
static void use(void)
{
    wchar_t path[1000];
    say(L"-- 用起来");
    swprintf(path, 1000, L"%ls\\setup.ini", installed);
    content(path);
    swprintf(path, 1000, L"%ls\\report.txt", installed);
    content(path);
    swprintf(path, 1000, L"%ls\\捏捏演示\\report.lnk", programs);
    shell(NULL, path, NULL);
    swprintf(path, 1000, L"%ls\\link.txt", installed);
    content(path);
    swprintf(path, 1000, L"%ls\\例子.nienie", installed);
    shell(L"report", path, NULL);
    swprintf(path, 1000, L"%ls\\verb.txt", installed);
    content(path);
    swprintf(path, 1000, L"/report \"%ls\\apppath.txt\"", installed);
    shell(NULL, L"nienie.exe", path);
    swprintf(path, 1000, L"%ls\\apppath.txt", installed);
    content(path);
}

/// 卸载程序把自己抄到临时文件夹再干活，原来的那个马上退：等到登记的卸载信息没了、文件夹也没了
static void wait_gone(void)
{
    int i;
    for (i = 0; i < 300 && GetFileAttributesW(installed) != INVALID_FILE_ATTRIBUTES; i++) Sleep(100);
    Sleep(500);
    say(L"文件夹%ls了", i < 300 ? L"没" : L"还在，等不到它没");
}

static void nsis(int silent)
{
    wchar_t command[1000];
    PROCESS_INFORMATION p = { 0 };
    DWORD code = 0;
    SHGetFolderPathW(NULL, CSIDL_PROGRAM_FILESX86, NULL, 0, installed);
    wcscat(installed, L"\\捏捏演示");
    SHGetFolderPathW(NULL, CSIDL_COMMON_PROGRAMS, NULL, 0, programs);
    SHGetFolderPathW(NULL, CSIDL_DESKTOPDIRECTORY, NULL, 0, desktop);
    if (silent) {
        swprintf(command, 1000, L"\"%ls\\nsis-setup.exe\" /S", packages);
        say(L"静默装：退出码 %lu", run(command, 120000, NULL));
        look(L"静默装完");
        use();
        swprintf(command, 1000, L"\"%ls\\uninstall.exe\" /S", installed);
        say(L"静默卸：退出码 %lu", run(command, 60000, NULL));
        wait_gone();
        look(L"静默卸完");
        // 装到自己挑的文件夹
        wcscpy(installed, temporary);
        wcscat(installed, L"\\自己 挑的");
        swprintf(command, 1000, L"\"%ls\\nsis-setup.exe\" /S /D=%ls", packages, installed);
        say(L"静默装到别处：退出码 %lu", run(command, 120000, NULL));
        say(L"  程序在不在：%d", GetFileAttributesW(installed) != INVALID_FILE_ATTRIBUTES);
        swprintf(command, 1000, L"\"%ls\\uninstall.exe\" /S", installed);
        say(L"再卸：退出码 %lu", run(command, 60000, NULL));
        wait_gone();
        return;
    }
    swprintf(command, 1000, L"\"%ls\\nsis-setup.exe\"", packages);
    run(command, 0, &p);
    HWND top = page(L"挑语言", L"Installer Language", 1, 15000);
    press(top, 1);
    const wchar_t *title = L"捏捏演示 Setup";
    top = page(L"欢迎", title, 1, 15000);
    press(top, 1);
    top = page(L"许可", title, 1, 15000);
    press(top, 1);
    top = page(L"装哪几样", title, 1, 15000);
    press(top, 1);
    top = page(L"装到哪", title, 1, 15000);
    press(top, 1);
    top = page(L"开始菜单", title, 1, 15000);
    HWND edit = deep(top, 1002);
    say(L"  开始菜单那一格 %d", edit != NULL);
    press(top, 1);
    top = page(L"装完了", title, 1, 25000);
    press(top, 1);
    top = page(L"最后一页", title, 1, 15000);
    press(top, 1);
    HWND demo = window_called(L"捏捏演示 1.2.3", 30000);
    say(L"勾着「运行」点完成：程序的窗口%ls", demo ? L"出来了" : L"没出来");
    if (demo) PostMessageW(demo, WM_CLOSE, 0, 0);
    if (p.hProcess) {
        WaitForSingleObject(p.hProcess, 30000);
        GetExitCodeProcess(p.hProcess, &code);
    }
    say(L"安装程序的退出码 %lu", code);
    look(L"点着装完");
    use();
    // 从卸载程序卸
    swprintf(command, 1000, L"\"%ls\\uninstall.exe\"", installed);
    run(command, 0, &p);
    title = L"捏捏演示 Uninstall";
    top = page(L"卸：要不要", title, 1, 15000);
    press(top, 1);
    top = page(L"卸：完了", title, 1, 15000);
    press(top, 1);
    top = page(L"卸：最后一页", title, 1, 15000);
    press(top, 1);
    wait_gone();
    look(L"点着卸完");
}

// ---- msi 包（msi.c 做的）----

#define PRODUCT L"{4E1E4E1E-0000-4D53-8000-000000000001}"

/// 写着这几个字的按钮
static BOOL CALLBACK find_text(HWND w, LPARAM at)
{
    void **want = (void **)at;
    wchar_t text[300];
    GetWindowTextW(w, text, 300);
    if (!IsWindowVisible(w) || wcscmp(text, want[0])) return TRUE;
    want[1] = w;
    return FALSE;
}

static void press_text(HWND top, const wchar_t *text)
{
    void *want[2] = { (void *)text, NULL };
    if (top) EnumChildWindows(top, find_text, (LPARAM)want);
    if (want[1]) PostMessageW(want[1], BM_CLICK, 0, 0);
    else say(L"  没有写着 %ls 的", text);
}

static void product(void)
{
    static const wchar_t *names[] = { L"InstalledProductName", L"VersionString", L"Publisher", L"InstallLocation", L"Language", L"PackageCode", L"AssignmentType",
        L"ProductName", L"Version", L"PackageName", L"InstallDate", L"InstallSource", L"LocalPackage" };
    wchar_t text[1000];
    DWORD size = 1000;
    say(L"  产品 %d，功能 %d", MsiQueryProductStateW(PRODUCT), MsiQueryFeatureStateW(PRODUCT, L"Main"));
    for (int i = 0; i < 13; i++) {
        size = 1000;
        text[0] = 0;
        UINT code = MsiGetProductInfoW(PRODUCT, names[i], text, &size);
        // 哪天装的、从哪装的、包抄到哪跟着机器走
        if (i >= 10 && text[0]) wcscpy(text, i == 12 ? (GetFileAttributesW(text) != INVALID_FILE_ATTRIBUTES ? L"（在）" : L"（登记了，文件不在）") : L"（有）");
        say(L"  %ls %u “%ls”", names[i], code, plain(text));
    }
    static const wchar_t *parts[] = { L"{4E1E4E1E-0000-4D53-8000-000000000108}", L"{4E1E4E1E-0000-4D53-8000-000000000109}", L"{4E1E4E1E-0000-4D53-8000-000000000101}" };
    for (int i = 0; i < 3; i++) {
        size = 1000;
        text[0] = 0;
        int state = MsiGetComponentPathW(PRODUCT, parts[i], text, &size);
        say(L"  部件 %d “%ls”", state, plain(text));
    }
}

static void look_msi(const wchar_t *when)
{
    wchar_t path[1000];
    say(L"-- %ls：文件", when);
    files(installed, L"");
    say(L"-- %ls：登记项", when);
    both(HKEY_LOCAL_MACHINE, L"HKLM", L"Software\\NieNieMsi");
    both(HKEY_LOCAL_MACHINE, L"HKLM", L"Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\" PRODUCT);
    both(HKEY_LOCAL_MACHINE, L"HKLM", L"Software\\Microsoft\\Windows\\CurrentVersion\\App Paths\\niemsi.exe");
    both(HKEY_CLASSES_ROOT, L"HKCR", L".niemsi");
    both(HKEY_CLASSES_ROOT, L"HKCR", L"NieNieMsi.Document");
    value(HKEY_LOCAL_MACHINE, L"SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Environment", L"NIENIE_MSI");
    say(L"-- %ls：Windows Installer 记着的", when);
    product();
    say(L"-- %ls：快捷方式", when);
    swprintf(path, 1000, L"%ls\\捏捏演示包", programs);
    files(path, L"");
    static const wchar_t *names[] = { L"捏捏演示包", L"report" };
    for (int i = 0; i < 2; i++) {
        swprintf(path, 1000, L"%ls\\捏捏演示包\\%ls.lnk", programs, names[i]);
        shortcut(path);
    }
    swprintf(path, 1000, L"%ls\\捏捏演示包.lnk", desktop);
    shortcut(path);
}

static void use_msi(void)
{
    wchar_t path[1000];
    say(L"-- 用起来");
    swprintf(path, 1000, L"%ls\\setup.ini", installed);
    content(path);
    swprintf(path, 1000, L"%ls\\report.txt", installed);
    content(path);
    swprintf(path, 1000, L"%ls\\捏捏演示包\\report.lnk", programs);
    shell(NULL, path, NULL);
    swprintf(path, 1000, L"%ls\\link.txt", installed);
    content(path);
    // 文件类型：随便一个 .niemsi，双击
    wchar_t mine[1000];
    swprintf(mine, 1000, L"%ls\\我的 文件.niemsi", temporary);
    CloseHandle(CreateFileW(mine, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL));
    shell(NULL, mine, NULL);
    swprintf(path, 1000, L"%ls\\verb.txt", installed);
    content(path);
    DeleteFileW(mine);
}

static void msi(int silent)
{
    sorted = 1;
    wchar_t command[1000], path[1000];
    PROCESS_INFORMATION p = { 0 };
    DWORD code = 0;
    SHGetFolderPathW(NULL, CSIDL_PROGRAM_FILES, NULL, 0, installed);
    wcscat(installed, L"\\捏捏演示包");
    SHGetFolderPathW(NULL, CSIDL_COMMON_PROGRAMS, NULL, 0, programs);
    SHGetFolderPathW(NULL, CSIDL_COMMON_DESKTOPDIRECTORY, NULL, 0, desktop);
    if (silent) {
        swprintf(command, 1000, L"msiexec.exe /i \"%ls\\demo.msi\" /qn /norestart", packages);
        say(L"静默装：退出码 %lu", run(command, 120000, NULL));
        look_msi(L"静默装完");
        use_msi();
        // 弄坏再修
        swprintf(path, 1000, L"%ls\\lib\\readme.txt", installed);
        say(L"弄坏：删 %d", DeleteFileW(path));
        swprintf(path, 1000, L"%ls\\捏捏演示包.lnk", desktop);
        say(L"弄坏：删快捷方式 %d", DeleteFileW(path));
        say(L"弄坏：删登记项 %ld", RegDeleteKeyExW(HKEY_LOCAL_MACHINE, L"Software\\NieNieMsi", KEY_WOW64_64KEY, 0));
        say(L"修：退出码 %lu", run(L"msiexec.exe /fomus " PRODUCT L" /qn /norestart", 120000, NULL));
        look_msi(L"修完");
        say(L"再装一遍：退出码 %lu", run(command, 120000, NULL));
        say(L"静默卸：退出码 %lu", run(L"msiexec.exe /x " PRODUCT L" /qn /norestart", 120000, NULL));
        look_msi(L"静默卸完");
        say(L"再卸一遍：退出码 %lu", run(L"msiexec.exe /x " PRODUCT L" /qn /norestart", 120000, NULL));
        return;
    }
    const wchar_t *title = L"捏捏演示包";
    swprintf(command, 1000, L"msiexec.exe /i \"%ls\\demo.msi\"", packages);
    run(command, 0, &p);
    HWND top = page(L"欢迎", title, 0, 20000);
    press_text(top, L"下一步(&N)");
    top = page(L"装到哪", title, 0, 15000);
    press_text(top, L"安装(&I)");
    void *finish[2] = { L"完成(&F)", NULL };
    for (int i = 0; i < 600 && !finish[1]; i++) {
        Sleep(100);
        top = window_called(title, 0);
        if (top) EnumChildWindows(top, find_text, (LPARAM)finish);
    }
    top = page(L"最后一页", title, 0, 15000);
    press_text(top, L"完成(&F)");
    HWND demo = window_called(L"捏捏演示 1.2.3", 30000);
    say(L"勾着「运行」点完成：程序的窗口%ls", demo ? L"出来了" : L"没出来");
    if (demo) PostMessageW(demo, WM_CLOSE, 0, 0);
    WaitForSingleObject(p.hProcess, 30000);
    GetExitCodeProcess(p.hProcess, &code);
    say(L"退出码 %lu", code);
    look_msi(L"点着装完");
    use_msi();
    // 再开一遍同一个包：问修还是卸
    run(command, 0, &p);
    top = page(L"已经装着", title, 0, 20000);
    press_text(top, L"卸载(&U)");
    finish[1] = NULL;
    for (int i = 0; i < 600 && !finish[1]; i++) {
        Sleep(100);
        top = window_called(title, 0);
        if (top) EnumChildWindows(top, find_text, (LPARAM)finish);
    }
    top = page(L"卸完", title, 0, 15000);
    press_text(top, L"完成(&F)");
    WaitForSingleObject(p.hProcess, 30000);
    GetExitCodeProcess(p.hProcess, &code);
    say(L"退出码 %lu", code);
    look_msi(L"点着卸完");
}

// ---- 带写成 dll 的自定义动作的 MSI（msi.c 做的 steps-1.msi 到 steps-3.msi，动作在 step.c 里）----

#define STEPS_1 L"{4E1E4E1E-0000-4D53-8000-000000000021}"
#define STEPS_2 L"{4E1E4E1E-0000-4D53-8000-000000000022}"
#define STEPS_3 L"{4E1E4E1E-0000-4D53-8000-000000000023}"

static void look_steps(const wchar_t *when)
{
    static const wchar_t *products[] = { STEPS_1, STEPS_2, STEPS_3 }, *log = L"C:\\Users\\Public\\nienie-steps.txt";
    wchar_t path[300];
    say(L"-- %ls：做了哪几步", when);
    content(log);
    DeleteFileW(log);
    say(L"-- %ls：剩下什么", when);
    files(installed, L"");
    both(HKEY_LOCAL_MACHINE, L"HKLM", L"Software\\NieNieSteps");
    for (int i = 0; i < 3; i++) {
        say(L"  第 %d 版 %d", i + 1, MsiQueryProductStateW(products[i]));
        swprintf(path, 300, L"Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\%ls", products[i]);
        value(HKEY_LOCAL_MACHINE, path, L"DisplayVersion");
    }
}

typedef struct { wchar_t seen[20][400]; int count; HWND yes; } Watch;

/// 是不是 msiexec 的窗口：真 Windows 上装的那一半在服务里，进程号不是我们开的那个
static int from_installer(HWND w)
{
    DWORD process = 0, size = MAX_PATH;
    wchar_t name[MAX_PATH] = L"";
    GetWindowThreadProcessId(w, &process);
    HANDLE p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, process);
    if (p) QueryFullProcessImageNameW(p, 0, name, &size);
    CloseHandle(p);
    size = (DWORD)wcslen(name);
    return size > 11 && !_wcsicmp(name + size - 11, L"msiexec.exe");
}

static BOOL CALLBACK find_yes(HWND w, LPARAM at)
{
    wchar_t text[100];
    GetWindowTextW(w, text, 100);
    if (!IsWindowVisible(w) || (wcscmp(text, L"&Yes") && wcscmp(text, L"是(&Y)") && wcscmp(text, L"OK") && wcscmp(text, L"确定"))) return TRUE;
    *(HWND *)at = w;
    return FALSE;
}

static BOOL CALLBACK buttons(HWND w, LPARAM at)
{
    wchar_t name[100], text[200], *out = (wchar_t *)at;
    GetClassNameW(w, name, 100);
    GetWindowTextW(w, text, 200);
    if (!_wcsicmp(name, L"Button") && IsWindowVisible(w)) wsprintfW(out + wcslen(out), L" [%s]%s", text, IsWindowEnabled(w) ? L"" : L"按不动");
    return TRUE;
}

/// 出来过哪些对话框：标题、有哪些按钮，一种打一回（进度条上的字一直在变，不打）
static BOOL CALLBACK watch(HWND w, LPARAM at)
{
    Watch *all = (Watch *)at;
    wchar_t name[100], text[400], title[200];
    GetClassNameW(w, name, 100);
    if (!IsWindowVisible(w) || (wcscmp(name, L"#32770") && wcsncmp(name, L"MsiDialog", 9)) || !from_installer(w)) return TRUE;
    GetWindowTextW(w, title, 200);
    swprintf(text, 400, L"%ls “%ls”", name, title);
    EnumChildWindows(w, buttons, (LPARAM)text);
    HWND yes = NULL;
    EnumChildWindows(w, find_yes, (LPARAM)&yes);
    if (yes) all->yes = yes;
    for (int i = 0; i < all->count; i++)
        if (!wcscmp(all->seen[i], text)) return TRUE;
    if (all->count == 20) return TRUE;
    wcscpy(all->seen[all->count++], text);
    say(L"  出来 %ls", text);
    read_page(w);
    for (wchar_t *line = page_text, *end; (end = wcschr(line, L'\n')); line = end + 1) {
        *end = 0;
        // 还要多久一直在变，进度到哪也是
        if (wcsstr(line, L"Time remaining")) wcscpy(wcsstr(line, L"Time remaining"), L"（还要多久）");
        if (wcsstr(line, L" 到 ")) wcscpy(wcsstr(line, L" 到 "), L"（到哪了）");
        say(L"    %ls", line);
    }
    return TRUE;
}

static BOOL CALLBACK find_cancel(HWND w, LPARAM at)
{
    wchar_t text[100];
    GetWindowTextW(w, text, 100);
    if (!IsWindowVisible(w) || !IsWindowEnabled(w) || (wcscmp(text, L"Cancel") && wcscmp(text, L"取消"))) return TRUE;
    *(HWND *)at = w;
    return FALSE;
}

/// 装的过程里点「取消」
static BOOL CALLBACK cancel_it(HWND w, LPARAM at)
{
    HWND button = NULL;
    wchar_t name[100];
    GetClassNameW(w, name, 100);
    if (!IsWindowVisible(w) || (wcscmp(name, L"#32770") && wcsncmp(name, L"MsiDialog", 9)) || !from_installer(w)) return TRUE;
    EnumChildWindows(w, find_cancel, (LPARAM)&button);
    if (!button) return TRUE;
    PostMessageW(button, BM_CLICK, 0, 0);
    *(int *)at = 1;
    return FALSE;
}

/// 自定义动作写的那份里有没有这几个字：到哪一步了
static int reached(const char *step)
{
    static char text[60000];
    DWORD size = 0;
    HANDLE f = CreateFileW(L"C:\\Users\\Public\\nienie-steps.txt", GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, NULL, OPEN_EXISTING, 0, NULL);
    if (f == INVALID_HANDLE_VALUE) return 0;
    ReadFile(f, text, sizeof text - 1, &size, NULL);
    CloseHandle(f);
    text[size] = 0;
    return strstr(text, step) != NULL;
}

/// 跑一条命令，看着它出来哪些对话框，问要不要的都答「是」，只能说知道了的点「确定」；`cancel`：头一个排进去的动作在跑的时候点「取消」
static void watched(const wchar_t *called, const wchar_t *command, int cancel)
{
    Watch all = { 0 };
    PROCESS_INFORMATION p = { 0 };
    DWORD code = 0;
    say(L"%ls", called);
    run(command, 0, &p);
    for (int i = 0; i < 900 && WaitForSingleObject(p.hProcess, 30); i++) {
        all.yes = NULL;
        EnumWindows(watch, (LPARAM)&all);
        if (cancel && reached("干活")) {
            int done = 0;
            EnumWindows(cancel_it, (LPARAM)&done);
            if (done) {
                say(L"  点取消");
                cancel = 0;
                Sleep(300);
                continue;
            }
        }
        if (!all.yes) continue;
        HWND box = GetAncestor(all.yes, GA_ROOT);
        PostMessageW(box, WM_COMMAND, MAKEWPARAM(GetDlgCtrlID(all.yes), BN_CLICKED), (LPARAM)all.yes);
        for (int j = 0; j < 100 && IsWindow(box) && IsWindowVisible(box); j++) Sleep(50);
    }
    GetExitCodeProcess(p.hProcess, &code);
    say(L"  退出码 %lu", code);
}

/// 有自己的对话框的那一版：等到最后那一页，那时候已经退干净了没有，再点完成
static void to_the_end(const wchar_t *called, const wchar_t *command, int cancel)
{
    PROCESS_INFORMATION p = { 0 };
    DWORD code = 0;
    void *finish[2] = { L"完成(&F)", NULL };
    say(L"%ls", called);
    run(command, 0, &p);
    for (int i = 0; i < 600 && cancel && !reached("干活"); i++) Sleep(50);
    if (cancel) press_text(page(L"正在做", L"捏捏步骤", 0, 10000), L"取消");
    HWND top = NULL;
    for (int i = 0; i < 600 && !finish[1]; i++) {
        Sleep(50);
        top = window_called(L"捏捏步骤", 0);
        if (top) EnumChildWindows(top, find_text, (LPARAM)finish);
    }
    top = page(L"最后一页", L"捏捏步骤", 0, 15000);
    look_steps(L"还没点完成");
    press_text(top, L"完成(&F)");
    if (WaitForSingleObject(p.hProcess, 30000)) say(L"  30 秒还没退");
    GetExitCodeProcess(p.hProcess, &code);
    say(L"退出码 %lu", code);
}

static void steps(void)
{
    wchar_t one[1000], two[1000], three[1000], command[1200];
    sorted = 1;
    SHGetFolderPathW(NULL, CSIDL_PROGRAM_FILES, NULL, 0, installed);
    wcscat(installed, L"\\捏捏步骤");
    swprintf(one, 1000, L"msiexec.exe /i \"%ls\\steps-1.msi\" /norestart", packages);
    swprintf(two, 1000, L"msiexec.exe /i \"%ls\\steps-2.msi\" /norestart", packages);
    swprintf(three, 1000, L"msiexec.exe /i \"%ls\\steps-3.msi\" /norestart", packages);
    swprintf(command, 1200, L"%ls /qn FAIL=1", one);
    say(L"头一回就不成：退出码 %lu", run(command, 120000, NULL));
    look_steps(L"退回来以后");
    swprintf(command, 1200, L"%ls /qn", one);
    say(L"装第一版：退出码 %lu", run(command, 120000, NULL));
    look_steps(L"装完第一版");
    swprintf(command, 1200, L"%ls /qn FAIL=1", two);
    say(L"换第二版，半路不成：退出码 %lu", run(command, 120000, NULL));
    look_steps(L"没换成");
    swprintf(command, 1200, L"%ls /qn", one);
    say(L"再装第一版：退出码 %lu", run(command, 120000, NULL));
    look_steps(L"又装了第一版");
    swprintf(command, 1200, L"%ls /qn", two);
    say(L"换第二版：退出码 %lu", run(command, 120000, NULL));
    look_steps(L"换完");
    // 「应用和功能」里登记的就是这一句，不带 /q
    watched(L"卸，不带 /q", L"msiexec.exe /X" STEPS_2, 0);
    look_steps(L"卸完");
    swprintf(command, 1200, L"%ls SLOW=1", one);
    watched(L"没有自己的对话框的包，不带 /q 装", command, 0);
    look_steps(L"装完");
    watched(L"卸，带 /qb", L"msiexec.exe /x " STEPS_1 L" /qb /norestart", 0);
    look_steps(L"又卸完");
    watched(L"再照登记的那句卸一遍", L"msiexec.exe /X" STEPS_1, 0);
    swprintf(command, 1200, L"%ls /qb SLOW=1", one);
    watched(L"带 /qb 装，半路取消", command, 1);
    look_steps(L"取消以后");
    swprintf(command, 1200, L"%ls FAIL=1", three);
    to_the_end(L"有自己的对话框的包，装到一半不成", command, 0);
    swprintf(command, 1200, L"%ls SLOW=1", three);
    to_the_end(L"有自己的对话框的包，半路取消", command, 1);
}

// ---- 自解压的 ----

/// 临时文件夹里还有没有解开时用的那种文件夹（名字以 7zS 开头）
static int leftover(void)
{
    wchar_t pattern[1000];
    WIN32_FIND_DATAW d;
    int count = 0;
    swprintf(pattern, 1000, L"%ls\\7zS*", temporary);
    HANDLE h = FindFirstFileW(pattern, &d);
    if (h == INVALID_HANDLE_VALUE) return 0;
    do count++;
    while (FindNextFileW(h, &d));
    FindClose(h);
    return count;
}

static void sfx(void)
{
    static const wchar_t *report = L"C:\\Users\\Public\\nienie-sfx.txt";
    wchar_t command[1000];
    for (int quiet = 0; quiet < 2; quiet++) {
        PROCESS_INFORMATION p = { 0 };
        DWORD code = 0;
        say(L"-- 自解压：%ls", quiet ? L"带 -y 不问" : L"先问要不要装");
        swprintf(command, 1000, L"\"%ls\\sfx-setup.exe\"%ls", packages, quiet ? L" -y" : L"");
        run(command, 0, &p);
        if (!quiet) press(page(L"要不要装", L"捏捏演示", IDYES, 15000), IDYES);
        if (WaitForSingleObject(p.hProcess, 60000)) say(L"  60 秒还没完");
        GetExitCodeProcess(p.hProcess, &code);
        say(L"退出码 %lu", code);
        content(report);
        say(L"报告删 %d，解开用的文件夹剩 %d 个", DeleteFileW(report), leftover());
    }
}

// ---- Inno Setup 的：拿一个开源的、没有许可页的包（Ditto），只装、卸，不开它 ----
#define DITTO L"DittoSetup_3_25_113_0.exe"

/// 窗口里看得见、写着字的，连类一起打出来
static BOOL CALLBACK show_text(HWND w, LPARAM p)
{
    wchar_t called[100], text[600];
    (void)p;
    if (!IsWindowVisible(w)) return TRUE;
    GetClassNameW(w, called, 100);
    text[0] = 0;
    SendMessageTimeoutW(w, WM_GETTEXT, 600, (LPARAM)text, SMTO_ABORTIFHUNG, 1000, NULL);
    for (wchar_t *c = text; *c; c++) if (*c == '\r' || *c == '\n') *c = ' ';
    if (*text) say(L"  %ls%ls “%ls”", called, IsWindowEnabled(w) ? L"" : L" 按不动", plain(text));
    return TRUE;
}

/// 等安装向导上有这颗按钮（按得动），说一遍这一页，点下去。向导是 Delphi 的窗口，按钮的消息先到上一层再转给它自己
static HWND wizard(const wchar_t *title, const wchar_t *button, DWORD wait, int click)
{
    void *want[2] = { (void *)button, NULL };
    HWND top = NULL;
    for (DWORD spent = 0; spent < wait; spent += 100) {
        top = window_called(title, 0);
        want[1] = NULL;
        if (top) EnumChildWindows(top, find_text, (LPARAM)want);
        if (want[1] && IsWindowVisible(want[1]) && IsWindowEnabled(want[1])) break;
        want[1] = NULL;
        Sleep(100);
    }
    say(L"页（%ls）", button);
    if (!want[1]) {
        say(L"  没等到");
        EnumWindows(show_window, 0);
        return NULL;
    }
    Sleep(500);
    EnumChildWindows(top, show_text, 0);
    HWND b = want[1];
    if (click) PostMessageW(GetParent(b), WM_COMMAND, MAKEWPARAM(GetDlgCtrlID(b), BN_CLICKED), (LPARAM)b);
    return top;
}

static BOOL CALLBACK find_list(HWND w, LPARAM p)
{
    wchar_t called[100];
    GetClassNameW(w, called, 100);
    if (wcscmp(called, L"TNewCheckListBox") || !IsWindowVisible(w)) return TRUE;
    *(HWND *)p = w;
    return FALSE;
}

static void look_inno(const wchar_t *when)
{
    wchar_t path[1000];
    say(L"-- %ls：文件", when);
    files(installed, L"");
    say(L"-- %ls：登记项", when);
    both(HKEY_LOCAL_MACHINE, L"HKLM", L"Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Ditto_is1");
    key(HKEY_CURRENT_USER, L"Software\\Ditto", 0, 0);
    value(HKEY_CURRENT_USER, L"Software\\Microsoft\\Windows\\CurrentVersion\\Run", L"Ditto");
    both(HKEY_CLASSES_ROOT, L"HKCR", L".dto");
    both(HKEY_CLASSES_ROOT, L"HKCR", L"Ditto");
    say(L"-- %ls：快捷方式", when);
    static const wchar_t *names[] = { L"Ditto", L"Uninstall Ditto" };
    for (int i = 0; i < 2; i++) {
        swprintf(path, 1000, L"%ls\\Ditto\\%ls.lnk", programs, names[i]);
        shortcut(path);
    }
}

static void inno(void)
{
    static const wchar_t *title = L"Setup - Ditto 3.25.113.0";
    wchar_t setup[MAX_PATH], command[1000];
    PROCESS_INFORMATION p = { 0 };
    DWORD code = 0;
    sorted = 1;
    SHGetFolderPathW(NULL, CSIDL_PROGRAM_FILES, NULL, 0, installed);
    wcscat(installed, L"\\Ditto");
    SHGetFolderPathW(NULL, CSIDL_COMMON_PROGRAMS, NULL, 0, programs);
    swprintf(setup, MAX_PATH, L"%ls\\" DITTO, packages);
#ifdef PACKED
    // 别人的包不往仓库的分支里放，问真 Windows 时由那台机器自己从官方的地方下
    swprintf(command, 1000, L"curl.exe -fsSL -o \"%ls\" https://github.com/sabrogden/Ditto/releases/download/3.25.113.0/" DITTO, setup);
    run(command, 120000, NULL);
#endif
    say(L"包的指纹 %016llx", hash_of(setup));
    swprintf(command, 1000, L"\"%ls\" /SP- /LANG=English", setup);
    run(command, 0, &p);
    HWND top = window_called(title, 30000);
    if (!top) {
        say(L"没有叫 %ls 的窗口", title);
        EnumWindows(show_window, 0);
    }
    wizard(title, L"&Next", 5000, 1);
    Sleep(1000);
    wizard(title, L"&Next", 15000, 1);
    top = wizard(title, L"&Finish", 90000, 0);
    // 头一项是「Launch Ditto」：它是盯剪贴板的，不开。选中它按一下空格就去了勾
    HWND list = NULL;
    if (top) EnumChildWindows(top, find_list, (LPARAM)&list);
    if (list) {
        say(L"装完要不要跑的有 %ld 样", (long)SendMessageW(list, LB_GETCOUNT, 0, 0));
        SendMessageW(list, LB_SETCURSEL, 0, 0);
        PostMessageW(list, WM_KEYDOWN, VK_SPACE, 0x00390001);
        PostMessageW(list, WM_KEYUP, VK_SPACE, 0xC0390001);
        Sleep(300);
    }
    wizard(title, L"&Finish", 5000, 1);
    if (WaitForSingleObject(p.hProcess, 60000)) say(L"  60 秒还没完");
    GetExitCodeProcess(p.hProcess, &code);
    Sleep(1500);
    say(L"退出码 %lu，它自己%ls", code, FindWindowW(L"QPasteClass", NULL) || FindWindowW(NULL, L"Ditto") ? L"开起来了" : L"没开");
    look_inno(L"装完");
    swprintf(command, 1000, L"\"%ls\\unins000.exe\" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART", installed);
    say(L"卸：退出码 %lu", run(command, 60000, NULL));
    for (int i = 0; i < 300 && GetFileAttributesW(installed) != INVALID_FILE_ATTRIBUTES; i++) Sleep(100);
    look_inno(L"卸完");
}

#ifdef PACKED
static void unpack(void)
{
    static signed char back[256];
    const char *letters = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    memset(back, -1, sizeof back);
    for (int i = 0; i < 64; i++) back[(unsigned char)letters[i]] = (signed char)i;
    wcscpy(packages, temporary);
    wcscat(packages, L"\\包");
    CreateDirectoryW(packages, NULL);
    const Packed *packed = packed_list();
    for (int i = 0; packed[i].name; i++) {
        size_t n = strlen(packed[i].text), o = 0;
        unsigned char *out = malloc(n);
        unsigned bits = 0, held = 0;
        for (size_t j = 0; j < n; j++) {
            int v = back[(unsigned char)packed[i].text[j]];
            if (v < 0) continue;
            held = held << 6 | (unsigned)v;
            if ((bits += 6) >= 8) out[o++] = (unsigned char)(held >> (bits -= 8));
        }
        wchar_t path[1000];
        DWORD wrote;
        swprintf(path, 1000, L"%ls\\%ls", packages, packed[i].name);
        HANDLE f = CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
        WriteFile(f, out, (DWORD)o, &wrote, NULL);
        CloseHandle(f);
        free(out);
    }
}
#endif

int main(int argc, char **argv)
{
    wchar_t base[MAX_PATH];
    _setmode(_fileno(stdout), _O_BINARY);
    CoInitialize(NULL);
    GetTempPathW(MAX_PATH, base);
    GetLongPathNameW(base, temporary, MAX_PATH);
    if (temporary[wcslen(temporary) - 1] == '\\') temporary[wcslen(temporary) - 1] = 0;
    wcscpy(places[place_count].path, temporary);
    places[place_count++].name = L"临时文件夹";
    place(CSIDL_DESKTOPDIRECTORY, L"桌面");
    place(CSIDL_COMMON_PROGRAMS, L"公用开始菜单");
    place(CSIDL_PROGRAMS, L"开始菜单");
    place(CSIDL_PROFILE, L"用户");
#ifdef PACKED
    unpack();
#else
    if (argc < 3 || strncmp(argv[argc - 1], "at:", 3)) {
        say(L"look.exe <哪一样> at:<安装包的文件夹>");
        return 2;
    }
    MultiByteToWideChar(CP_ACP, 0, argv[--argc] + 3, -1, packages, MAX_PATH);
#endif
    SetCurrentDirectoryW(temporary); // 开起来的程序当前文件夹跟着它走
    for (int i = 1; i < argc; i++) {
        with_places = strstr(argv[i], "places") != NULL;
        if (!strncmp(argv[i], "nsis-silent", 11)) nsis(1);
        else if (!strncmp(argv[i], "nsis", 4)) nsis(0);
        else if (!strncmp(argv[i], "sfx", 3)) sfx();
        else if (!strncmp(argv[i], "steps", 5)) steps();
        else if (!strncmp(argv[i], "inno", 4)) inno();
        else if (!strncmp(argv[i], "msi-silent", 10)) msi(1);
        else if (!strncmp(argv[i], "msi", 3)) msi(0);
        else say(L"不认识 %hs", argv[i]);
    }
    return 0;
}
