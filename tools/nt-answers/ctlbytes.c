/* SPDX-License-Identifier: MIT
 * 自带控件多出来的那几个字节（类的 cbWndExtra）程序读不读得到、写不写得进（文档「SetWindowLongPtrW」「GetWindowLongPtrW」只说位置不对
 * 答 0、错误码 ERROR_INVALID_INDEX），写完控件还好不好用。每一行一个控件、一种宽度，依次是各个位置：r 读、w 写（写的是刚读到的，读不到的
 * 写 0x1234；MDIClient 只写位置 0，后面写得进、写坏了真 Windows 自己会崩），ok 是行，数字是错误码；读到的不是 0 的带一个 +。
 *照自带的类再做一个、多要 16 个字节的（super），对话框的也看。
 * 库：-lgdi32 -luser32 */
#include <windows.h>
#include <stdio.h>
static const int spots[] = {0, 2, 4, 6, 8, 12, 16, 20, 24, 30, 72, 80, 96};
typedef LONG_PTR (WINAPI *word_get)(HWND, int); static WORD (WINAPI *get_word)(HWND, int), (WINAPI *set_word)(HWND, int, WORD);
static LONG_PTR get(HWND h, int size, int at) { return size == 8 ? GetWindowLongPtrW(h, at) : size == 4 ? GetWindowLongW(h, at) : get_word(h, at); }
static LONG_PTR set(HWND h, int size, int at, LONG_PTR v) { return size == 8 ? SetWindowLongPtrW(h, at, v) : size == 4 ? SetWindowLongW(h, at, (LONG)v) : set_word(h, at, (WORD)v); }
static void say(char c, DWORD e, int some) { putchar(c); if (e) printf("%lu", e); else printf("ok"); if (some) putchar('+'); }
static void bytes(HWND h, const char *name, int most)
{
    static const int sizes[] = {8, 4, 2}; int s; unsigned i;
    for (s = 0; s < 3; s++) {
        printf("CtlBytes/%s_%s\t", name, s == 0 ? "ptr" : s == 1 ? "long" : "word");
        for (i = 0; i < sizeof spots / sizeof *spots; i++) {
            LONG_PTR v, old; DWORD e;
            SetLastError(0); v = get(h, sizes[s], spots[i]); e = GetLastError(); printf("%d:", spots[i]); say('r', e, v != 0); if (spots[i] > most) { putchar(' '); continue; }
            SetLastError(0); old = set(h, sizes[s], spots[i], e ? 0x1234 : v); e = GetLastError(); say('w', e, old != 0); putchar(' ');
        }
        printf("\n"); fflush(stdout);
    }
}
static LRESULT CALLBACK plain(HWND h, UINT m, WPARAM w, LPARAM l) { return DefWindowProcW(h, m, w, l); }
static INT_PTR CALLBACK dialog(HWND h, UINT m, WPARAM w, LPARAM l) { (void)h; (void)w; (void)l; return m == WM_INITDIALOG; }
static HWND top;
static void one(const char *name, const WCHAR *class, DWORD style, int super)
{
    WNDCLASSEXW c; HWND h; WCHAR made[40]; char shown[40]; HFONT font = GetStockObject(ANSI_FIXED_FONT); CLIENTCREATESTRUCT mdi = {0}; int extra; LONG_PTR a, b, f; c.cbSize = sizeof c; GetClassInfoExW(NULL, class, &c); extra = c.cbWndExtra;
    if (super) { lstrcpyW(made, L"Super"); lstrcatW(made, class); c.lpszClassName = made; c.cbWndExtra += 16; c.hInstance = GetModuleHandleW(NULL); c.lpszMenuName = NULL; RegisterClassExW(&c); class = made; }
    h = CreateWindowExW(0, class, L"hello", WS_CHILD | WS_VISIBLE | style, 5, 5, 120, 80, top, (HMENU)7, GetModuleHandleW(NULL), &mdi);
    if (style & LBS_HASSTRINGS) { SendMessageW(h, LB_ADDSTRING, 0, (LPARAM)L"one"); SendMessageW(h, LB_ADDSTRING, 0, (LPARAM)L"two"); } if (style & CBS_HASSTRINGS) SendMessageW(h, CB_ADDSTRING, 0, (LPARAM)L"one");
    SendMessageW(h, WM_SETFONT, (WPARAM)font, 0); snprintf(shown, sizeof shown, "%s%s", super ? "super_" : "", name); printf("CtlBytes/%s_class\t%s%d\n", shown, h ? "" : "no window ", extra); bytes(h, shown, class[0] == 'M' ? 0 : 999);
    f = SendMessageW(h, WM_GETFONT, 0, 0); a = SendMessageW(h, WM_GETTEXTLENGTH, 0, 0); b = SendMessageW(h, style & LBS_HASSTRINGS ? LB_GETCOUNT : style & CBS_HASSTRINGS ? CB_GETCOUNT : WM_GETTEXTLENGTH, 0, 0);
    printf("CtlBytes/%s_after\tfont %d text %d count %d", shown, f == (LONG_PTR)font, (int)a, (int)b);
    if (super) { SetLastError(0); SetWindowLongPtrW(h, extra, 0x5678); SendMessageW(h, WM_SETFONT, (WPARAM)GetStockObject(SYSTEM_FONT), 0); printf(" own %lx %lu font %d", (long)GetWindowLongPtrW(h, extra), GetLastError(), SendMessageW(h, WM_GETFONT, 0, 0) == (LRESULT)GetStockObject(SYSTEM_FONT)); }
    if (style & CBS_HASSTRINGS && !(style & LBS_HASSTRINGS)) { COMBOBOXINFO info = {sizeof info}; GetComboBoxInfo(h, &info); printf("\n"); bytes(info.hwndList, super ? "super_ComboList" : "ComboList", 999); printf("CtlBytes/%s_list\tcount %d", shown, (int)SendMessageW(info.hwndList, LB_GETCOUNT, 0, 0)); }
    DestroyWindow(h); printf(" gone %d\n", !IsWindow(h)); fflush(stdout);
}
int main(void)
{
    static const struct { const char *name; const WCHAR *class; DWORD style; } all[] = {{"Button", L"Button", 0}, {"ComboBox", L"ComboBox", CBS_DROPDOWNLIST | CBS_HASSTRINGS}, {"ComboLBox", L"ComboLBox", LBS_HASSTRINGS}, {"Edit", L"Edit", 0}, {"EditMany", L"Edit", ES_MULTILINE}, {"ListBox", L"ListBox", LBS_HASSTRINGS}, {"Static", L"Static", 0}, {"ScrollBar", L"ScrollBar", 0}, {"MDIClient", L"MDIClient", 0}};
    struct { DLGTEMPLATE t; WORD rest[8]; } blank = {{WS_POPUP, 0, 0, 0, 0, 90, 60}, {0}}; WNDCLASSW c = {0}; HWND h; int i; HMODULE user = GetModuleHandleW(L"user32.dll"); get_word = (void *)GetProcAddress(user, "GetWindowWord"); set_word = (void *)GetProcAddress(user, "SetWindowWord");
    c.lpfnWndProc = plain; c.hInstance = GetModuleHandleW(NULL); c.lpszClassName = L"cb"; c.cbWndExtra = 24; RegisterClassW(&c); top = CreateWindowExW(0, L"cb", L"", WS_OVERLAPPEDWINDOW, 10, 10, 400, 300, NULL, NULL, c.hInstance, NULL);
    for (i = 0; i < (int)(sizeof all / sizeof *all); i++) one(all[i].name, all[i].class, all[i].style, 0);
    for (i = 0; i < 7; i++) one(all[i].name, all[i].class, all[i].style, 1);
    bytes(top, "plain", 999); h = CreateDialogIndirectParamW(c.hInstance, &blank.t, top, dialog, 0); printf("CtlBytes/dialog\t"); for (i = 0; i < 2; i++) { int at = i ? (int)DWLP_USER : DWLP_MSGRESULT; SetLastError(0); SetWindowLongPtrW(h, at, 0x77 + i); printf("%lu %lx ", GetLastError(), (long)GetWindowLongPtrW(h, at)); } printf("\n"); DestroyWindow(h);
    printf("CtlBytes/END\tok\n"); return 0;
}
