/* SPDX-License-Identifier: MIT
 * 问真 Windows：键盘布局 dll 和登记项（GTK 的程序靠它们把按键换成快捷键）。
 *
 * 依据：文档「Keyboard Layouts」登记项的说法（`HKLM\SYSTEM\CurrentControlSet\Control\Keyboard Layouts\<名字>` 的
 * 「Layout File」「Layout Text」）、「LoadKeyboardLayoutW」「ActivateKeyboardLayout」「GetKeyboardLayoutNameW」。
 * dll 里导出的 KbdLayerDescriptor 答一张表的地址，表的样子照 Wine 的 include/kbd.h（查接口）自己写的声明；
 * 只读表里的数据，不看任何代码。
 *
 * 打印：一行一个「题名 <制表符> 答案」。
 */
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdio.h>
#include <string.h>

/* 表的声明：32 位的那份（SysWOW64 里的）指针也占 8 个字节 */
#define WIDE __attribute__((aligned(8)))
struct bit { BYTE vk, bits; };
struct modifiers { struct bit *bits WIDE; WORD most WIDE; BYTE number[]; };
struct wchars { BYTE vk, attributes; WCHAR text[]; };
struct wchar_table { struct wchars *rows WIDE; BYTE columns WIDE, size; };
struct key_text { BYTE scan; WCHAR *text WIDE; };
struct scan_key { BYTE scan; USHORT vk; };
struct layer {
    struct modifiers *modifiers WIDE;
    struct wchar_table *tables WIDE;
    void *dead_keys WIDE;
    struct key_text *names WIDE, *names_extended WIDE;
    WCHAR **names_dead WIDE;
    USHORT *scans WIDE;
    BYTE scan_count WIDE;
    struct scan_key *e0 WIDE, *e1 WIDE;
    DWORD flags WIDE;
    BYTE ligature_most, ligature_size;
    void *ligatures WIDE;
    DWORD type WIDE, subtype;
};

static void line(const char *name, const char *text) { printf("Kbdus/%s\t%s\n", name, text); fflush(stdout); }
static void number(const char *name, unsigned long long n) { char b[32]; snprintf(b, sizeof b, "%llx", n); line(name, b); }

/* 登记项里的一个字：读不到写错误号 */
static void registry(const char *name, HKEY root, const char *path, const char *value)
{
    char text[260]; DWORD size = sizeof text, type = 0;
    LSTATUS e = RegGetValueA(root, path, value, RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND, &type, text, &size);
    if (e) snprintf(text, sizeof text, "error=%ld", (long)e);
    line(name, text);
}

static void walk(const struct layer *t)
{
    char name[64], text[256]; int i, k, at;
    number("scan_count", t->scan_count); number("flags", t->flags); number("type", t->type); number("subtype", t->subtype);
    number("ligature_most", t->ligature_most); number("ligature_size", t->ligature_size);
    number("has_ligatures", t->ligatures != NULL); number("has_dead_keys", t->dead_keys != NULL); number("has_names_dead", t->names_dead != NULL);
    for (i = 0; t->modifiers->bits[i].vk; i++) { snprintf(name, sizeof name, "modifier_%02x", t->modifiers->bits[i].vk); number(name, t->modifiers->bits[i].bits); }
    number("modifier_most", t->modifiers->most);
    for (i = 0; i <= t->modifiers->most; i++) { snprintf(name, sizeof name, "column_of_%x", i); number(name, t->modifiers->number[i]); }
    for (i = 0; t->tables[i].rows; i++) {
        const BYTE *row = (const BYTE *)t->tables[i].rows;
        /* 一行多大：两个字节加每列一个字 */
        if (t->tables[i].size != 2 + 2 * t->tables[i].columns) number("odd_row_size", t->tables[i].size);
        for (; row[0]; row += t->tables[i].size) {
            const struct wchars *w = (const struct wchars *)row; int n = t->tables[i].columns;
            while (n && w->text[n - 1] == 0xf000) n--;   /* 后面「没有字」的列不算：和少一列一样 */
            at = snprintf(text, sizeof text, "a=%x", w->attributes);
            for (k = 0; k < n; k++) at += snprintf(text + at, sizeof text - at, " %04x", w->text[k]);
            snprintf(name, sizeof name, "key_%02x", w->vk); line(name, text);
        }
    }
    for (i = 0; i < t->scan_count; i++) { snprintf(name, sizeof name, "scan_%02x", i); number(name, t->scans[i]); }
    for (i = 0; t->e0[i].scan || t->e0[i].vk; i++) { snprintf(name, sizeof name, "scan_e0%02x", t->e0[i].scan); number(name, t->e0[i].vk); }
    for (i = 0; t->e1[i].scan || t->e1[i].vk; i++) { snprintf(name, sizeof name, "scan_e1%02x", t->e1[i].scan); number(name, t->e1[i].vk); }
    for (i = 0; t->names[i].text; i++) { snprintf(name, sizeof name, "name_%02x", t->names[i].scan); snprintf(text, sizeof text, "%ls", t->names[i].text); line(name, text); }
    for (i = 0; t->names_extended[i].text; i++) { snprintf(name, sizeof name, "name_e0%02x", t->names_extended[i].scan); snprintf(text, sizeof text, "%ls", t->names_extended[i].text); line(name, text); }
}

/* 照布局的名字找 dll、载进来：程序就是这么找的 */
static void load(const char *layout)
{
    char path[160], file[MAX_PATH], full[MAX_PATH * 2], name[64]; DWORD size = sizeof file; HMODULE dll;
    const struct layer *(*descriptor)(void);
    snprintf(path, sizeof path, "SYSTEM\\CurrentControlSet\\Control\\Keyboard Layouts\\%s", layout);
    if (RegGetValueA(HKEY_LOCAL_MACHINE, path, "Layout File", RRF_RT_REG_SZ, NULL, file, &size)) { snprintf(name, sizeof name, "load_%s", layout); line(name, "no-file"); return; }
    GetSystemDirectoryA(full, MAX_PATH); strcat(full, "\\"); strcat(full, file);
    dll = LoadLibraryA(full);
    snprintf(name, sizeof name, "load_%s", layout);
    if (!dll) { number(name, GetLastError()); return; }
    descriptor = (void *)GetProcAddress(dll, "KbdLayerDescriptor");
    line(name, descriptor ? "ok" : "no-export");
    if (!descriptor) return;
    snprintf(name, sizeof name, "same_twice_%s", layout); number(name, descriptor() == descriptor());
    if (!strcmp(layout, "00000409")) walk(descriptor());
}

/* 换布局的消息收到几条：0x50 WM_INPUTLANGCHANGEREQUEST，0x51 WM_INPUTLANGCHANGE */
static int told;
static LRESULT CALLBACK count(HWND w, UINT m, WPARAM a, LPARAM b) { if (m == 0x50 || m == 0x51) told++; return DefWindowProcA(w, m, a, b); }
static void drain(void) { MSG m; while (PeekMessageA(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageA(&m); }

int main(void)
{
    WNDCLASSA class = {0}; HWND window;
    static const char *const layouts[] = { "00000409", "00000804", "00000404", "00000c04" };
    char path[160], name[64], text[64]; unsigned i; HKL old, back; HKEY key; WCHAR one[4]; BYTE state[256] = {0};
    for (i = 0; i < sizeof layouts / sizeof *layouts; i++) {
        snprintf(path, sizeof path, "SYSTEM\\CurrentControlSet\\Control\\Keyboard Layouts\\%s", layouts[i]);
        snprintf(name, sizeof name, "file_%s", layouts[i]); registry(name, HKEY_LOCAL_MACHINE, path, "Layout File");
        snprintf(name, sizeof name, "text_%s", layouts[i]); registry(name, HKEY_LOCAL_MACHINE, path, "Layout Text");
        snprintf(name, sizeof name, "display_%s", layouts[i]); registry(name, HKEY_LOCAL_MACHINE, path, "Layout Display Name");
        snprintf(name, sizeof name, "id_%s", layouts[i]); registry(name, HKEY_LOCAL_MACHINE, path, "Layout Id");
    }
    registry("preload_1", HKEY_CURRENT_USER, "Keyboard Layout\\Preload", "1");
    number("open_substitutes", RegOpenKeyExA(HKEY_CURRENT_USER, "Keyboard Layout\\Substitutes", 0, KEY_QUERY_VALUE, &key));
    number("open_toggle", RegOpenKeyExA(HKEY_CURRENT_USER, "Keyboard Layout\\Toggle", 0, KEY_QUERY_VALUE, &key));
    for (i = 0; i < 2; i++) load(layouts[i]);

    /* 切布局 */
    old = GetKeyboardLayout(0); number("layout", (ULONG_PTR)old);
    SetLastError(0xbeef); number("activate_same", (ULONG_PTR)ActivateKeyboardLayout(old, 0)); number("activate_same_error", GetLastError());
    SetLastError(0xbeef); number("activate_next", (ULONG_PTR)ActivateKeyboardLayout((HKL)1, 0)); number("activate_next_error", GetLastError());
    SetLastError(0xbeef); number("activate_prev", (ULONG_PTR)ActivateKeyboardLayout((HKL)0, 0)); number("activate_prev_error", GetLastError());
    SetLastError(0xbeef); number("activate_bad", (ULONG_PTR)ActivateKeyboardLayout((HKL)0x12345678, 0)); number("activate_bad_error", GetLastError());
    SetLastError(0xbeef); number("activate_low_word", (ULONG_PTR)ActivateKeyboardLayout((HKL)0x0409, 0)); number("activate_low_word_error", GetLastError());
    SetLastError(0xbeef); number("activate_process", (ULONG_PTR)ActivateKeyboardLayout(old, KLF_SETFORPROCESS)); number("activate_process_error", GetLastError());
    /* 有焦点的窗口：切到本来就是的布局，告不告诉它 */
    class.lpfnWndProc = count; class.lpszClassName = "kbdus-told"; RegisterClassA(&class);
    window = CreateWindowA("kbdus-told", "", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0, 0, 200, 100, NULL, NULL, NULL, NULL);
    SetForegroundWindow(window); SetFocus(window); drain(); told = 0;
    ActivateKeyboardLayout(old, 0); drain(); number("told_same", told);
    ActivateKeyboardLayout((HKL)1, 0); drain(); number("told_next", told);
    DestroyWindow(window);
    number("layout_after", (ULONG_PTR)GetKeyboardLayout(0));
    SetLastError(0xbeef); back = LoadKeyboardLayoutA("00000409", 0); number("load_layout", (ULONG_PTR)back);
    SetLastError(0xbeef); back = LoadKeyboardLayoutA("00000409", KLF_ACTIVATE); number("load_layout_activate", (ULONG_PTR)back);
    text[0] = 0; GetKeyboardLayoutNameA(text); line("layout_name", text);
    number("list", GetKeyboardLayoutList(0, NULL));

    /* 和 ToUnicodeEx 对一遍：表里写的和系统换出来的是不是一回事（Ctrl+C 是 3） */
    state[VK_CONTROL] = 0x80; memset(one, 0, sizeof one);
    number("control_c", ToUnicodeEx('C', 0x2e, state, one, 4, 0, old)); number("control_c_char", one[0]);
    line("end", "1");
    return 0;
}
