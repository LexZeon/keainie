// SPDX-License-Identifier: MIT
/* 库：-lgdi32 -lcomdlg32
 * 控件和对话框自己在里头建的窗口算哪一版的：外面那个用 A 版、W 版的函数各建一回，里头的一扇一行。
 * 老程序拿到里头的编辑框，用 A 版换过程，再把问来的当函数直接叫：里头那个得算 A 版的，问来的才是地址
 * （文档「SetWindowLongPtrW」：可能给地址，也可能给句柄；「IsWindowUnicode」）。直接建的窗口、换过程的全部走法在 procways.c。
 *
 * 行名：第几版公共控件:外面那个_哪版建/里头的类_同类第几扇。5、6 是 comctl32 的版本，自带的类两版下也是两份。
 * 后面：IsWindowUnicode；GetWindowLongPtr A、W 版各给什么；SetWindowLongPtr A、W 版各给什么（p 地址，h 句柄）；
 *   旧过程拿来直接叫、A 版和 W 版各设一次字再取，对不对（o 对，x 错，- 给的是句柄，不叫）；最后是拆了以后的 IsWindowUnicode。
 * 不带第 6 版清单时，里头只有下拉框的编辑框跟着外面那一版，别的一律 W 版；带清单时一律 W 版。
 * 没问的：日期控件拉下来的月历、工具栏和翻页器的箭头这些要点鼠标才有的窗口。 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <commctrl.h>
#include <commdlg.h>
#include <stdio.h>
#include <string.h>

static HINSTANCE me; static HWND top; static HMODULE common_controls; static int version; static char tag[80]; static WNDPROC old;
static struct { char cls[40]; int n; } seen[40]; static int kinds;
static char given(LONG_PTR p) { return !p ? '0' : (ULONG_PTR)p >> 16 == 0xffff ? 'h' : 'p'; }
static LRESULT CALLBACK mine(HWND h, UINT m, WPARAM w, LPARAM l) { return old(h, m, w, l); }

static char direct(HWND h, WNDPROC p, int wide)
{
    char ok;
    if (given((LONG_PTR)p) != 'p') return '-';
    old = p;
    if (wide) {
        WCHAR b[40] = L""; SetWindowLongPtrW(h, GWLP_WNDPROC, (LONG_PTR)mine); SendMessageW(h, WM_SETTEXT, 0, (LPARAM)L"ab\xe9" L"d"); SendMessageW(h, WM_GETTEXT, 40, (LPARAM)b); ok = lstrcmpW(b, L"ab\xe9" L"d") ? 'x' : 'o';
        SetWindowLongPtrW(h, GWLP_WNDPROC, (LONG_PTR)p);
    } else {
        char b[40] = ""; SetWindowLongPtrA(h, GWLP_WNDPROC, (LONG_PTR)mine); SendMessageA(h, WM_SETTEXT, 0, (LPARAM)"ab\xe9" "d"); SendMessageA(h, WM_GETTEXT, 40, (LPARAM)b); ok = strcmp(b, "ab\xe9" "d") ? 'x' : 'o';
        SetWindowLongPtrA(h, GWLP_WNDPROC, (LONG_PTR)p);
    }
    return ok;
}
static void one(HWND h)
{
    char cls[40]; int i; LONG_PTR ga, gw, sa, sw; int first; char da, dw;
    if (!h) { printf("%d:%s\t没有\n", version, tag); return; }
    GetClassNameA(h, cls, 40); for (i = 0; i < kinds && strcmp(seen[i].cls, cls); i++) {} if (i == kinds && kinds < 40) strcpy(seen[kinds].cls, cls), seen[kinds++].n = 0;
    first = IsWindowUnicode(h); ga = GetWindowLongPtrA(h, GWLP_WNDPROC); gw = GetWindowLongPtrW(h, GWLP_WNDPROC);
    sa = SetWindowLongPtrA(h, GWLP_WNDPROC, (LONG_PTR)DefWindowProcA); SetWindowLongPtrA(h, GWLP_WNDPROC, sa); if (first) SetWindowLongPtrW(h, GWLP_WNDPROC, gw);
    sw = SetWindowLongPtrW(h, GWLP_WNDPROC, (LONG_PTR)DefWindowProcW); SetWindowLongPtrW(h, GWLP_WNDPROC, sw); if (!first) SetWindowLongPtrA(h, GWLP_WNDPROC, ga);
    da = direct(h, (WNDPROC)ga, 0); dw = direct(h, (WNDPROC)gw, 1); if (first) SetWindowLongPtrW(h, GWLP_WNDPROC, gw); else SetWindowLongPtrA(h, GWLP_WNDPROC, ga);
    printf("%d:%s/%s_%d\t%d %c%c %c%c %c%c %d\n", version, tag, cls, seen[i].n++, first, given(ga), given(gw), given(sa), given(sw), da, dw, IsWindowUnicode(h));
}
static BOOL CALLBACK each(HWND h, LPARAM l) { (void)l; one(h); return TRUE; }
static void inside(HWND h) { kinds = 0; if (h) EnumChildWindows(h, each, 0); else printf("%d:%s\t没建成\n", version, tag); }

static HWND make(int wide, const char *cls, DWORD style)
{
    WCHAR u[60]; MultiByteToWideChar(CP_ACP, 0, cls, -1, u, 60);
    return wide ? CreateWindowExW(0, u, L"", WS_CHILD | style, 0, 0, 90, 60, top, 0, me, 0) : CreateWindowExA(0, cls, "", WS_CHILD | style, 0, 0, 90, 60, top, 0, me, 0);
}
/* 下拉框：里头的编辑框和列表 */
static void combo(const char *name, int wide, const char *cls, DWORD style)
{
    HWND c = make(wide, cls, style); COMBOBOXINFO i = { sizeof i }; sprintf(tag, "%s_%c", name, "AW"[wide]); inside(c);
    if (GetComboBoxInfo(c, &i) && !(style & 3 & CBS_SIMPLE && (style & 3) == CBS_SIMPLE)) one(i.hwndList);
    DestroyWindow(c);
}
static WNDPROC wrapped[2];
static LRESULT CALLBACK wrap_a(HWND h, UINT m, WPARAM w, LPARAM l) { return CallWindowProcA(wrapped[0], h, m, w, l); }
static LRESULT CALLBACK wrap_w(HWND h, UINT m, WPARAM w, LPARAM l) { return CallWindowProcW(wrapped[1], h, m, w, l); }
/* 照下拉框的过程登记自己的类：哪版问来、哪版登记、包没包一层 */
static void combo_classes(void)
{
    int i, wide; char name[40], label[40]; WCHAR u[40];
    for (i = 0; i < 6; i++) {
        WNDCLASSA a; WNDCLASSW w; int reg = i >> 1 & 1; GetClassInfoA(0, "ComboBox", &a); GetClassInfoW(0, L"ComboBox", &w); if (i < 4 && i & 1) a.lpfnWndProc = w.lpfnWndProc; else if (i < 4) w.lpfnWndProc = a.lpfnWndProc;
        if (i >= 4) reg = i & 1, wrapped[0] = a.lpfnWndProc, wrapped[1] = w.lpfnWndProc, a.lpfnWndProc = wrap_a, w.lpfnWndProc = wrap_w;
        sprintf(name, "MyCombo%d%d", version, i); MultiByteToWideChar(CP_ACP, 0, name, -1, u, 40); a.lpszClassName = name; w.lpszClassName = u; a.hInstance = w.hInstance = me; a.style &= ~CS_GLOBALCLASS; w.style &= ~CS_GLOBALCLASS;
        if (!(reg ? RegisterClassW(&w) : RegisterClassA(&a))) { printf("%d:%s\t登记不了\n", version, name); continue; }
        if (i < 4) sprintf(label, "Combo.问%c登记%c", "AW"[i & 1], "AW"[reg]); else sprintf(label, "Combo.包一层登记%c", "AW"[reg]);
        for (wide = 0; wide < 2; wide++) combo(label, wide, name, CBS_DROPDOWN);
    }
}
/* 程序自己往 A 版建的窗口、下拉框里放的编辑框，样式里带不带 0x200（没有文档的一位）：照程序用的函数 */
static void own_edits(void)
{
    static const char *parents[] = { "Static", "ComboBox" }; int i, bit, wide;
    for (i = 0; i < 2; i++) for (bit = 0; bit < 2; bit++) for (wide = 0; wide < 2; wide++) {
        HWND p = make(0, parents[i], i ? CBS_DROPDOWNLIST : 0), e; DWORD style = WS_CHILD | (bit ? 0x200 : 0); sprintf(tag, "自己放在%s里%s_%c", parents[i], bit ? ".带0x200" : "", "AW"[wide]); kinds = 0;
        e = wide ? CreateWindowExW(0, L"Edit", L"", style, 0, 0, 20, 20, p, 0, me, 0) : CreateWindowExA(0, "Edit", "", style, 0, 0, 20, 20, p, 0, me, 0); one(e); DestroyWindow(p);
    }
}
/* 对话框模板里的 */
static WORD sheet[400];
static void template(DWORD style, int simple)
{
    static const WORD atoms[] = { 0x81, 0x85, 0x80, 0x82, 0x83, 0x84 }; WORD *p = sheet; int i; memset(sheet, 0, sizeof sheet);
    *(DWORD *)p = style; p += 4; *p++ = simple ? 2 : 6; p += 2; *p++ = 200; *p++ = 100; p += 3;
    for (i = 0; i < (simple ? 2 : 6); i++) { p = (WORD *)(((ULONG_PTR)p + 3) & ~3); *(DWORD *)p = WS_CHILD | (i == 1 ? CBS_DROPDOWN : 0); p += 4; p += 2; *p++ = 60; *p++ = 20; *p++ = (WORD)(100 + i); *p++ = 0xffff; *p++ = atoms[i]; p += 2; }
}
static INT_PTR CALLBACK quiet(HWND h, UINT m, WPARAM w, LPARAM l) { (void)h; (void)w; (void)l; return m == WM_INITDIALOG; }
static void dialogs(int wide)
{
    HWND d; template(WS_POPUP, 0); d = wide ? CreateDialogIndirectParamW(me, (void *)sheet, top, quiet, 0) : CreateDialogIndirectParamA(me, (void *)sheet, top, quiet, 0);
    sprintf(tag, "对话框_%c", "AW"[wide]); inside(d); DestroyWindow(d);
}
static void property_sheet(int wide)
{
    HWND x; HPROPSHEETPAGE page; HPROPSHEETPAGE (WINAPI *page_of)(const void *) = (void *)GetProcAddress(common_controls, wide ? "CreatePropertySheetPageW" : "CreatePropertySheetPageA"); INT_PTR (WINAPI *open)(const void *) = (void *)GetProcAddress(common_controls, wide ? "PropertySheetW" : "PropertySheetA");
    template(WS_CHILD, 1); sprintf(tag, "属性页_%c", "AW"[wide]);
    if (wide) { PROPSHEETPAGEW g = { sizeof g }; PROPSHEETHEADERW h = { sizeof h }; g.dwFlags = PSP_DLGINDIRECT; g.hInstance = me; g.pResource = (void *)sheet; g.pfnDlgProc = quiet; page = page_of(&g); h.dwFlags = PSH_MODELESS; h.hInstance = me; h.nPages = 1; h.phpage = &page; h.pszCaption = L"s"; h.hwndParent = top; x = (HWND)open(&h); }
    else { PROPSHEETPAGEA g = { sizeof g }; PROPSHEETHEADERA h = { sizeof h }; g.dwFlags = PSP_DLGINDIRECT; g.hInstance = me; g.pResource = (void *)sheet; g.pfnDlgProc = quiet; page = page_of(&g); h.dwFlags = PSH_MODELESS; h.hInstance = me; h.nPages = 1; h.phpage = &page; h.pszCaption = "s"; h.hwndParent = top; x = (HWND)open(&h); }
    inside(x); DestroyWindow(x);
}
/* 系统的对话框：等它备好就看，看完就关 */
static HHOOK watch; static int looked;
static LRESULT CALLBACK look(int code, WPARAM w, LPARAM l) { if (code == HCBT_ACTIVATE && !looked) { looked = 1; inside((HWND)w); PostMessageW((HWND)w, WM_COMMAND, IDCANCEL, 0); } return CallNextHookEx(watch, code, w, l); }
static UINT_PTR CALLBACK common(HWND h, UINT m, WPARAM w, LPARAM l) { (void)w; (void)l; if (m == WM_INITDIALOG) { inside(h); PostMessageW(h, WM_COMMAND, IDCANCEL, 0); } return 0; }
static void system_dialogs(int wide)
{
    static COLORREF custom[16]; char c = "AW"[wide]; looked = 0; watch = SetWindowsHookExW(WH_CBT, look, NULL, GetCurrentThreadId()); sprintf(tag, "消息框_%c", c); if (wide) MessageBoxW(top, L"m", L"m", MB_OKCANCEL); else MessageBoxA(top, "m", "m", MB_OKCANCEL); UnhookWindowsHookEx(watch);
    sprintf(tag, "查找_%c", c);
    if (wide) { static WCHAR b[40]; FINDREPLACEW f = { sizeof f }; HWND x; f.hwndOwner = top; f.hInstance = me; f.Flags = FR_ENABLEHOOK; f.lpstrFindWhat = b; f.wFindWhatLen = 80; f.lpfnHook = common; x = FindTextW(&f); if (x) DestroyWindow(x); }
    else { static char b[40]; FINDREPLACEA f = { sizeof f }; HWND x; f.hwndOwner = top; f.hInstance = me; f.Flags = FR_ENABLEHOOK; f.lpstrFindWhat = b; f.wFindWhatLen = 40; f.lpfnHook = common; x = FindTextA(&f); if (x) DestroyWindow(x); }
    sprintf(tag, "颜色_%c", c);
    if (wide) { CHOOSECOLORW o = { sizeof o }; o.hwndOwner = top; o.Flags = CC_ENABLEHOOK | CC_FULLOPEN; o.lpCustColors = custom; o.lpfnHook = common; ChooseColorW(&o); }
    else { CHOOSECOLORA o = { sizeof o }; o.hwndOwner = top; o.Flags = CC_ENABLEHOOK | CC_FULLOPEN; o.lpCustColors = custom; o.lpfnHook = common; ChooseColorA(&o); }
}
/* 公共控件里头的 */
static void controls(int wide)
{
    char c = "AW"[wide]; HWND h, e; int i;
    static const struct { const char *cls; DWORD style; UINT ask; } tips[] = { { "SysTabControl32", TCS_TOOLTIPS, TCM_GETTOOLTIPS }, { "ToolbarWindow32", TBSTYLE_TOOLTIPS | CCS_NORESIZE, TB_GETTOOLTIPS }, { "SysTreeView32", 0, TVM_GETTOOLTIPS }, { "msctls_trackbar32", TBS_TOOLTIPS, TBM_GETTOOLTIPS }, { "SysListView32", LVS_REPORT, LVM_GETTOOLTIPS } };
    sprintf(tag, "ComboBoxEx32_%c", c); h = make(wide, "ComboBoxEx32", CBS_DROPDOWN); inside(h); DestroyWindow(h);
    sprintf(tag, "ComboBoxEx32.简单_%c", c); h = make(wide, "ComboBoxEx32", CBS_SIMPLE); inside(h); DestroyWindow(h);
    sprintf(tag, "SysIPAddress32_%c", c); h = make(wide, "SysIPAddress32", 0); inside(h); DestroyWindow(h);
    sprintf(tag, "SysDateTimePick32_%c", c); h = make(wide, "SysDateTimePick32", DTS_UPDOWN); inside(h); DestroyWindow(h);
    sprintf(tag, "SysMonthCal32_%c", c); h = make(wide, "SysMonthCal32", 0); inside(h); DestroyWindow(h);
    for (i = 0; i < 2; i++) {
        /* 上下按钮挂在别人的编辑框上：它自己也套一层 */
        HWND buddy = make(i, "Edit", 0); sprintf(tag, "上下按钮_%c.伙伴%c", c, "AW"[i]); h = make(wide, "msctls_updown32", UDS_SETBUDDYINT | UDS_ARROWKEYS); SendMessageW(h, UDM_SETBUDDY, (WPARAM)buddy, 0); kinds = 0; one(buddy); DestroyWindow(h); DestroyWindow(buddy);
    }
    for (i = 0; i < 2; i++) {
        LVITEMA item = { LVIF_TEXT }; item.pszText = (char *)"row"; sprintf(tag, "列表视图_%c.改名%c", c, "AW"[i]); h = make(wide, "SysListView32", LVS_REPORT | LVS_EDITLABELS | WS_VISIBLE); SendMessageA(h, LVM_INSERTITEMA, 0, (LPARAM)&item); SetFocus(h);
        kinds = 0; e = (HWND)SendMessageW(h, i ? LVM_EDITLABELW : LVM_EDITLABELA, 0, 0); one(e); if (!i) { sprintf(tag, "列表视图_%c", c); one((HWND)SendMessageW(h, LVM_GETHEADER, 0, 0)); } DestroyWindow(h);
    }
    for (i = 0; i < 2; i++) {
        TVINSERTSTRUCTA item = { 0 }; HTREEITEM row; item.item.mask = TVIF_TEXT; item.item.pszText = (char *)"row"; sprintf(tag, "树_%c.改名%c", c, "AW"[i]); h = make(wide, "SysTreeView32", TVS_EDITLABELS | WS_VISIBLE); row = (HTREEITEM)SendMessageA(h, TVM_INSERTITEMA, 0, (LPARAM)&item); SetFocus(h);
        kinds = 0; e = (HWND)SendMessageW(h, i ? TVM_EDITLABELW : TVM_EDITLABELA, 0, (LPARAM)row); one(e); DestroyWindow(h);
    }
    for (i = 0; i < 5; i++) { sprintf(tag, "%s_%c", tips[i].cls, c); h = make(wide, tips[i].cls, tips[i].style); kinds = 0; one((HWND)SendMessageW(h, tips[i].ask, 0, 0)); DestroyWindow(h); }
}
static BOOL six(void)
{
    static const char text[] = "<?xml version='1.0' encoding='UTF-8' standalone='yes'?><assembly xmlns='urn:schemas-microsoft-com:asm.v1' manifestVersion='1.0'><dependency><dependentAssembly><assemblyIdentity type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'/></dependentAssembly></dependency></assembly>";
    char path[MAX_PATH]; FILE *f; ACTCTXA c = { sizeof c }; HANDLE k; ULONG_PTR cookie;
    GetTempPathA(MAX_PATH - 20, path); strcat(path, "procinner.manifest"); if (!(f = fopen(path, "wb"))) return FALSE;
    fputs(text, f); fclose(f); c.lpSource = path; k = CreateActCtxA(&c); DeleteFileA(path); return k != INVALID_HANDLE_VALUE && ActivateActCtx(k, &cookie);
}
int main(void)
{
    static const struct { const char *name; DWORD style; } styles[] = { { "Combo", CBS_DROPDOWN }, { "Combo.简单", CBS_SIMPLE }, { "Combo.只选", CBS_DROPDOWNLIST }, { "Combo.自画", CBS_DROPDOWN | CBS_OWNERDRAWFIXED | CBS_HASSTRINGS } }; int i, wide;
    me = GetModuleHandleA(NULL); setvbuf(stdout, NULL, _IONBF, 0); top = CreateWindowExA(0, "Static", "p", WS_OVERLAPPEDWINDOW, 0, 0, 300, 300, 0, 0, me, 0);
    for (version = 5; version < 7; version++) {
        INITCOMMONCONTROLSEX all = { sizeof all, 0xfff }; BOOL (WINAPI *init)(const INITCOMMONCONTROLSEX *);
        if (version == 6 && !six()) break;
        common_controls = LoadLibraryW(L"comctl32.dll"); init = (void *)GetProcAddress(common_controls, "InitCommonControlsEx"); if (!init || !init(&all)) break;
        for (i = 0; i < 4; i++) for (wide = 0; wide < 2; wide++) combo(styles[i].name, wide, "ComboBox", styles[i].style);
        combo_classes(); own_edits(); for (wide = 0; wide < 2; wide++) { dialogs(wide); controls(wide); property_sheet(wide); system_dialogs(wide); }
    }
    printf("END/\tok\n"); return 0;
}
