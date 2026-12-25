// SPDX-License-Identifier: MIT
/* 库：-lgdi32 -ladvapi32
 * 每种语言的系统上，A 版、W 版的程序打本国字、存、取、撤销，字对不对（文档「WM_CHAR」：A 版的 wParam 是代码页里的字；「Code Pages」）。
 * 不带参数、系统是英语的（CI 上的真 Windows）：每种语言把自己拷一份，旁边放一份清单（文档「Application manifests」的 activeCodePage，
 * Windows 11 起可以写语言名），装上那种语言的键盘布局，开起来答。系统本来就是那种语言的（底座照 KEAINIE_BASE_LANG）：直接答那一种。
 * own_* 是程序自己的窗口收到的 WM_CHAR，照字写出来。wrap_*、dialog_AA_* 这些是编辑框套着一层只往下传的子类，字一路上来回换。
 * 别的只答对不对（和存进去的一样、撤销完还原），错的写出来。
 * 答案 answers.tsv：own_*、法语的全部是真 Windows 2025 答的，两种位数一样；别的语言的存、取、对话框问不到（控件的字照整台机器的代码页换，
 * 清单改不了，要重开机），照文档该是存什么取什么、打什么有什么，填的是法语那几行的「对」。底座上照 small.txt 一种语言跑一遍（lang=）。
 * 知道不一样的：中、日、韩的 own_A 五行，真 Windows 一条 WM_CHAR 里放两个字节，底座分成两条；own_W_sendA、own_W_postA_loopA，
 * 一个字节一条地发给 W 版的窗口，真 Windows 每条各答一个问号，底座拼回那个字。
 * 打的字真 Windows 照键盘布局的语言换；底座只有美式一种布局，照系统的代码页换（补丁 0034）。
 * 中、日、韩的 mask_*_A：0x95 在那些代码页里只是半个字，真 Windows 装着美式键盘时是圆点，装着那种语言的键盘时是问号；底座报的是美式，是圆点。
 * 一行：语言/题\t答 */
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* 语言名、语言号、代码页、键盘布局、几个本国字 */
static const struct { const char *name; WORD id; UINT page; const char *layout; WCHAR text[5]; } langs[] = {
    {"fr-FR", 0x040c, 1252, "0000040C", {0x00e9, 0x00e7, 0x0153, 0x20ac}}, {"ru-RU", 0x0419, 1251, "00000419", {0x0416, 0x044f, 0x0451, 0x2116}}, {"el-GR", 0x0408, 1253, "00000408", {0x03b1, 0x03a9, 0x03ce, 0x0390}},
    {"pl-PL", 0x0415, 1250, "00000415", {0x0142, 0x0104, 0x017c, 0x00f3}}, {"tr-TR", 0x041f, 1254, "0000041F", {0x0131, 0x0130, 0x011f, 0x015e}},
    {"th-TH", 0x041e, 874, "0000041E", {0x0e01, 0x0e33, 0x0e49, 0x0e3f}}, {"ar-SA", 0x0401, 1256, "00000401", {0x0628, 0x0644, 0x0627, 0x064b}},
    {"he-IL", 0x040d, 1255, "0000040D", {0x05d0, 0x05e9, 0x05ea, 0x05b8}}, {"vi-VN", 0x042a, 1258, "0000042A", {0x01a1, 0x0111, 0x0103, 0x0301}},
    {"zh-CN", 0x0804, 936, "00000804", {0x4e2d, 0x6587, 0x3002, 0x20ac}}, {"zh-TW", 0x0404, 950, "00000404", {0x4e2d, 0x9ad4, 0x3002, 0x7063}},
    {"ja-JP", 0x0411, 932, "00000411", {0x3042, 0x6f22, 0xff71, 0x8868}}, {"ko-KR", 0x0412, 949, "00000412", {0xac00, 0xd55c, 0xb098, 0x3131}}};
#define LANGS ((int)(sizeof langs / sizeof *langs))

static const char *lang;
static const WCHAR *native;
static HWND host;
static HINSTANCE me;
static char log_[300];
static const char *take(void) { static char t[300]; strcpy(t, log_); log_[0] = 0; return t; }
static LRESULT CALLBACK proc_a(HWND h, UINT m, WPARAM w, LPARAM l) { if (m == WM_CHAR && strlen(log_) < 280) sprintf(log_ + strlen(log_), "%lx ", (long)w); return DefWindowProcA(h, m, w, l); }
static LRESULT CALLBACK proc_w(HWND h, UINT m, WPARAM w, LPARAM l) { if (m == WM_CHAR && strlen(log_) < 280) sprintf(log_ + strlen(log_), "%lx ", (long)w); return DefWindowProcW(h, m, w, l); }
static void bytes(const char *a) { int i; printf(" "); for (i = 0; i < 30 && a[i]; i++) printf("%02x", (BYTE)a[i]); if (!i) printf("空"); }
static void words(const WCHAR *w) { int i; for (i = 0; i < 20 && w[i]; i++) printf(" %04x", w[i]); if (!i) printf(" 空"); }
static HWND make(int wide, const char *cls, DWORD style)
{
    WCHAR c[40]; int i; for (i = 0; (c[i] = (BYTE)cls[i]); i++) {}
    return wide ? CreateWindowExW(0, c, L"", WS_CHILD | style, 0, 0, 200, 100, host, NULL, me, NULL) : CreateWindowExA(0, cls, "", WS_CHILD | style, 0, 0, 200, 100, host, NULL, me, NULL);
}
static void pump(int wide) { MSG m; if (wide) while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m); else while (PeekMessageA(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageA(&m); }
static char want_a[64];     /* 本国字换成代码页的字节 */
/* 窗口的字，两版各取一遍，和 w 一样的答「对」 */
static void same(HWND h, const WCHAR *w)
{
    char a[64], b[64]; WCHAR u[64]; int na, nw; memset(a, 0, sizeof a); memset(u, 0, sizeof u); WideCharToMultiByte(CP_ACP, 0, w, -1, b, 60, NULL, NULL);
    na = GetWindowTextA(h, a, 60); nw = GetWindowTextW(h, u, 60);
    if (!strcmp(a, b) && !lstrcmpW(u, w) && !memcmp(u, w, 2 * lstrlenW(w)) && na == (int)strlen(b) && nw == lstrlenW(w)) printf("对"); else { printf("错"); bytes(a); printf(" /"); words(u); printf(" %d %d", na, nw); }
}
/* 打一个字：0 发 W 版、1 按字节发 A 版、2 投 W 版 A 版循环、3 投 W 版 W 版循环、4 按字节投 A 版 A 版循环、5 发 WM_IME_CHAR、6 双字节并成一条发 A 版 */
static void type(HWND h, int how, WCHAR c)
{
    char b[8] = {0}; int i, n = WideCharToMultiByte(CP_ACP, 0, &c, 1, b, 8, NULL, NULL);
    switch (how)
    {
    case 0: SendMessageW(h, WM_CHAR, c, 1); break;
    case 1: for (i = 0; i < n; i++) SendMessageA(h, WM_CHAR, (BYTE)b[i], 1); break;
    case 2: PostMessageW(h, WM_CHAR, c, 1); pump(0); break;
    case 3: PostMessageW(h, WM_CHAR, c, 1); pump(1); break;
    case 4: for (i = 0; i < n; i++) PostMessageA(h, WM_CHAR, (BYTE)b[i], 1); pump(0); break;
    case 5: SendMessageW(h, WM_IME_CHAR, c, 1); pump(0); break;
    default: SendMessageA(h, WM_CHAR, (BYTE)b[0] | (n > 1 ? (BYTE)b[1] << 8 : 0), 1); break;
    }
}
static const char *ways[] = {"sendW", "sendA", "postW_loopA", "postW_loopW", "postA_loopA", "ime", "sendA_both"};
static void typing(void)
{
    int maker, how, i; WCHAR all[8]; lstrcpyW(all, native); lstrcatW(all, L"z");
    for (maker = 0; maker < 2; maker++) for (how = 0; how < 7; how++)
    {
        HWND h = make(maker, "Edit", ES_AUTOHSCROLL); printf("%s/type_%c_%s\t", lang, "AW"[maker], ways[how]);
        for (i = 0; native[i]; i++) type(h, how, native[i]);
        type(h, how, 'z'); same(h, all); SendMessageA(h, EM_UNDO, 0, 0); printf(" 撤销"); same(h, L""); SendMessageW(h, EM_UNDO, 0, 0); printf(" 再撤销"); same(h, all); printf("\n"); fflush(stdout); DestroyWindow(h);
    }
}
/* 编辑框套着子类打字：建、套各用哪一版；子类只往下传（文档「CallWindowProcW」） */
static WNDPROC below;
static LRESULT CALLBACK pass_a(HWND h, UINT m, WPARAM w, LPARAM l) { return CallWindowProcA(below, h, m, w, l); }
static LRESULT CALLBACK pass_w(HWND h, UINT m, WPARAM w, LPARAM l) { return CallWindowProcW(below, h, m, w, l); }
static void wrap(HWND h, int wide) { below = (WNDPROC)(wide ? SetWindowLongPtrW(h, GWLP_WNDPROC, (LONG_PTR)pass_w) : SetWindowLongPtrA(h, GWLP_WNDPROC, (LONG_PTR)pass_a)); }
static void wrapped(void)
{
    int maker, wide, how, i; WCHAR all[8]; lstrcpyW(all, native); lstrcatW(all, L"z");
    for (maker = 0; maker < 2; maker++) for (wide = 0; wide < 2; wide++) for (how = 0; how < 7; how++)
    {
        HWND h = make(maker, "Edit", ES_AUTOHSCROLL); wrap(h, wide); printf("%s/wrap_%c%c_%s\t", lang, "AW"[maker], "AW"[wide], ways[how]);
        for (i = 0; native[i]; i++) type(h, how, native[i]);
        type(h, how, 'z'); same(h, all); printf("\n"); fflush(stdout); DestroyWindow(h);
    }
}
/* 密码框用什么遮（文档「EM_SETPASSWORDCHAR」）：A 版给 0x95（单字节的代码页里都是圆点），W 版给那种语言有的圆点；套着 A、W 版的子类各一遍。
 * 取回来的不换字：A 版建的，真 Windows 答 0x95 */
static void masks(void)
{
    int maker, sub, wide; WCHAR dot = (int)strlen(want_a) == lstrlenW(native) ? 0x2022 : 0x25cf;
    for (maker = 0; maker < 2; maker++) for (sub = 0; sub < 3; sub++) for (wide = 0; wide < 2; wide++)
    {
        HWND h = make(maker, "Edit", ES_PASSWORD); WCHAR got, want = wide ? dot : 0x2022; if (sub) wrap(h, sub - 1);
        if (wide) SendMessageW(h, EM_SETPASSWORDCHAR, dot, 0); else SendMessageA(h, EM_SETPASSWORDCHAR, 0x95, 0);
        got = (WCHAR)SendMessageW(h, EM_GETPASSWORDCHAR, 0, 0); printf("%s/mask_%c%s_%c\t%s", lang, "AW"[maker], sub ? sub > 1 ? "W" : "A" : "", "AW"[wide], got == want || got == 0x95 ? "对" : "错"); if (got != want && got != 0x95) printf(" %04x", got);
        printf("\n"); DestroyWindow(h);
    }
    fflush(stdout);
}
/* 程序自己的窗口收到什么 */
static void own(void)
{
    int wide, how; WNDCLASSA a; WNDCLASSW w; HWND h[2];
    memset(&a, 0, sizeof a); memset(&w, 0, sizeof w); a.lpfnWndProc = proc_a; a.lpszClassName = "OwnA"; w.lpfnWndProc = proc_w; w.lpszClassName = L"OwnW"; a.hInstance = w.hInstance = me; RegisterClassA(&a); RegisterClassW(&w);
    h[0] = make(0, "OwnA", 0); h[1] = make(1, "OwnW", 0); type(h[0], 0, native[0]); take();
    for (wide = 0; wide < 2; wide++) for (how = 0; how < 7; how++) { int i; printf("%s/own_%c_%s\t", lang, "AW"[wide], ways[how]); for (i = 0; native[i]; i++) type(h[wide], how, native[i]); printf("%s\n", take()); }
    fflush(stdout); DestroyWindow(h[0]); DestroyWindow(h[1]);
}
/* 存、取、插进去、撤销 */
static void storing(void)
{
    static const char *n[] = {"Edit", "Static", "Button", "ListBox", "ComboBox"}; int c, maker, wide, i, single = (int)strlen(want_a) == lstrlenW(native); WCHAR put[12];
    lstrcpynW(put, native, 2); lstrcatW(put, native); lstrcatW(put, native + 3);
    for (c = 0; c < 5; c++) for (maker = 0; maker < 2; maker++) for (wide = 0; wide < 2; wide++)
    {
        HWND h = make(maker, n[c], 0); printf("%s/text_%s_%c%c\t", lang, n[c], "AW"[maker], "AW"[wide]); if (wide) SetWindowTextW(h, native); else SetWindowTextA(h, want_a); same(h, native); printf(" 长 %d", GetWindowTextLengthA(h) == (int)strlen(want_a));
        if (!c && single) /* 双字节的代码页，选中的位置照字节还是照字，两版不一样 */
        {
            SendMessageW(h, EM_SETSEL, 1, 3); if (wide) SendMessageW(h, EM_REPLACESEL, TRUE, (LPARAM)native); else SendMessageA(h, EM_REPLACESEL, TRUE, (LPARAM)want_a);
            printf(" 换"); same(h, put); SendMessageA(h, EM_UNDO, 0, 0); printf(" 撤销"); same(h, native);
        }
        printf("\n"); DestroyWindow(h);
    }
    for (c = 0; c < 2; c++) for (maker = 0; maker < 2; maker++) for (wide = 0; wide < 2; wide++)
    {
        HWND h = make(maker, n[3 + c], c ? CBS_DROPDOWN : LBS_HASSTRINGS); char ga[64]; WCHAR gw[64]; UINT add = c ? CB_ADDSTRING : LB_ADDSTRING, get = c ? CB_GETLBTEXT : LB_GETTEXT, find = c ? CB_FINDSTRINGEXACT : LB_FINDSTRINGEXACT;
        printf("%s/item_%s_%c%c\t", lang, n[3 + c], "AW"[maker], "AW"[wide]); if (wide) SendMessageW(h, add, 0, (LPARAM)native); else SendMessageA(h, add, 0, (LPARAM)want_a); memset(ga, 0, sizeof ga); memset(gw, 0, sizeof gw);
        i = (int)SendMessageA(h, get, 0, (LPARAM)ga); if (i == (int)strlen(want_a) && !strcmp(ga, want_a)) printf("A 对"); else { printf("A 错 %d", i); bytes(ga); }
        i = (int)SendMessageW(h, get, 0, (LPARAM)gw); if (i == lstrlenW(native) && !memcmp(gw, native, 2 * i)) printf(" W 对"); else { printf(" W 错 %d", i); words(gw); }
        printf(" 找 %d %d", (int)SendMessageA(h, find, -1, (LPARAM)want_a), (int)SendMessageW(h, find, -1, (LPARAM)native)); if (c) { SendMessageA(h, CB_SETCURSEL, 0, 0); printf(" 选"); same(h, native); }
        printf("\n"); DestroyWindow(h);
    }
    fflush(stdout);
}
/* A 版、W 版的模态对话框：里面的编辑框打字，取字。how：0 投进队列、1 发、2 SendInput 送字（文档「KEYBDINPUT」的 KEYEVENTF_UNICODE） */
static int dialog_wide, dialog_how, dialog_wrap, waited;    /* dialog_wrap：编辑框套着 1 A 版、2 W 版的子类 */
static INT_PTR CALLBACK dialog(HWND h, UINT m, WPARAM w, LPARAM l)
{
    HWND e = GetDlgItem(h, 10); int i;
    if (m == WM_INITDIALOG)
    {
        SetFocus(e); waited = 0; if (dialog_wrap) wrap(e, dialog_wrap - 1); if (dialog_how < 2) for (i = 0; native[i]; i++) { if (dialog_how) SendMessageW(e, WM_CHAR, native[i], 1); else PostMessageW(e, WM_CHAR, native[i], 1); }
        SetTimer(h, dialog_how < 2 ? 2 : 1, 20, NULL); return FALSE;
    }
    if (m == WM_TIMER && w == 1)
    {
        INPUT in[8]; KillTimer(h, 1); memset(in, 0, sizeof in); SetForegroundWindow(h); SetFocus(e);
        for (i = 0; i < 8; i++) { in[i].type = INPUT_KEYBOARD; in[i].ki.wScan = native[i / 2]; in[i].ki.dwFlags = KEYEVENTF_UNICODE | (i & 1 ? KEYEVENTF_KEYUP : 0); }
        SendInput(8, in, sizeof *in); SetTimer(h, 2, 20, NULL);
    }
    if (m == WM_TIMER && w == 2 && (GetWindowTextLengthW(e) >= 4 || ++waited > 100)) { KillTimer(h, 2); same(e, native); EndDialog(h, 1); }
    return FALSE;
}
static void dialogs(void)
{
    static WORD t[64]; WORD *p = t; *(DWORD *)p = WS_POPUP | WS_VISIBLE | DS_MODALFRAME; p += 4; *p++ = 1; *p++ = 0; *p++ = 0; *p++ = 100; *p++ = 50; *p++ = 0; *p++ = 0; *p++ = 0; if ((p - t) & 1) p++;
    *(DWORD *)p = WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL; p += 4; *p++ = 2; *p++ = 2; *p++ = 60; *p++ = 12; *p++ = 10; *p++ = 0xffff; *p++ = 0x81; *p++ = 0; *p++ = 0;
    for (dialog_wrap = 0; dialog_wrap < 3; dialog_wrap++) for (dialog_wide = 0; dialog_wide < 2; dialog_wide++) for (dialog_how = 0; dialog_how < 3; dialog_how++)
    {
        printf("%s/dialog_%c%s_%s\t", lang, "AW"[dialog_wide], dialog_wrap ? dialog_wrap > 1 ? "W" : "A" : "", dialog_how == 2 ? "input" : dialog_how ? "send" : "post"); fflush(stdout);
        if (dialog_wide) DialogBoxIndirectParamW(me, (void *)t, NULL, dialog, 0); else DialogBoxIndirectParamA(me, (void *)t, NULL, dialog, 0);
        printf("\n"); fflush(stdout);
    }
}
static int run(int i, int load)
{
    lang = langs[i].name; native = langs[i].text; me = GetModuleHandleW(NULL); if (load) { HKL k = LoadKeyboardLayoutA(langs[i].layout, KLF_ACTIVATE); ActivateKeyboardLayout(k, 0); }
    host = CreateWindowExA(0, "Static", "", WS_POPUP, 10, 10, 600, 500, NULL, NULL, me, NULL);
    WideCharToMultiByte(CP_ACP, 0, native, -1, want_a, 60, NULL, NULL);
    printf("%s/system\t代码页 %d%s\n", lang, GetACP(), GetACP() == langs[i].page ? "" : "（不对）");
    own(); typing(); wrapped(); masks(); storing(); dialogs(); printf("%s/end\tok\n", lang); fflush(stdout); DestroyWindow(host); return 0;
}
static void copy(int i)
{
    char self[MAX_PATH], to[MAX_PATH], line[MAX_PATH + 20]; FILE *f; STARTUPINFOA si; PROCESS_INFORMATION pi; DWORD code = 0;
    GetModuleFileNameA(NULL, self, MAX_PATH); sprintf(to, "langtype-%s.exe", langs[i].name); CopyFileA(self, to, FALSE); sprintf(line, "%s.manifest", to); f = fopen(line, "wb"); if (!f) return;
    fprintf(f, "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\"><compatibility xmlns=\"urn:schemas-microsoft-com:compatibility.v1\"><application><supportedOS Id=\"{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}\"/></application></compatibility>"
        "<application xmlns=\"urn:schemas-microsoft-com:asm.v3\"><windowsSettings><activeCodePage xmlns=\"http://schemas.microsoft.com/SMI/2019/WindowsSettings\">%s</activeCodePage></windowsSettings></application></assembly>\n", langs[i].name); fclose(f);
    fflush(stdout); memset(&si, 0, sizeof si); si.cb = sizeof si; sprintf(line, "%s %d", to, i);
    if (!CreateProcessA(to, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) { printf("%s/system\t开不了 %lu\n", langs[i].name, GetLastError()); return; }
    WaitForSingleObject(pi.hProcess, 30000); GetExitCodeProcess(pi.hProcess, &code); if (code) printf("%s/system\t退出码 %lx\n", langs[i].name, code); CloseHandle(pi.hProcess); CloseHandle(pi.hThread);
    sprintf(line, "%s.manifest", to); DeleteFileA(line); DeleteFileA(to);
}
int main(int c, char **v)
{
    int i; SetConsoleOutputCP(CP_UTF8); setvbuf(stdout, NULL, _IOFBF, 1 << 16);
    if (c > 1) return run(atoi(v[1]) % LANGS, 1);
    for (i = 0; i < LANGS; i++) if (langs[i].id == GetSystemDefaultLangID()) return run(i, 0);
    for (i = 0; i < LANGS; i++) copy(i);
    return 0;
}
