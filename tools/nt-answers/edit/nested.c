// SPDX-License-Identifier: MIT
/* 父窗口在第几条通知里做一件事（看句柄、改字、改选区、再打一个字、撤回、销毁……），控件手上那一半活接着怎么做：
   一格一行，说了什么（代号:字数,选中）、最后的字、选中、改没改、撤不撤得回，再撤两回
   库：-lgdi32；一共 9280 格，一口气要一分半，加 -DPART=1 到 4 只跑其中四分之一（第 5 版单行、多行，第 6 版单行、多行），
   small.txt 里拆成四行并着跑，答案还是同一份 */
#include <windows.h>
#include <commctrl.h>
#include <stdio.h>
#include <string.h>
#include <stdlib.h>
/* 换成第 6 版公共控件（写在清单里的那种） */
static BOOL six(void)
{
    static const char text[] = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\"><dependency><dependentAssembly><assemblyIdentity type=\"win32\" name=\"Microsoft.Windows.Common-Controls\" version=\"6.0.0.0\" processorArchitecture=\"*\" publicKeyToken=\"6595b64144ccf1df\" language=\"*\"/></dependentAssembly></dependency></assembly>";
    char path[MAX_PATH]; FILE *f; ACTCTXA c = { sizeof c }; HANDLE k; ULONG_PTR cookie; HMODULE m; BOOL (WINAPI *init)(void);
    GetTempPathA(MAX_PATH - 20, path); strcat(path, "editsix.manifest");
    if (!(f = fopen(path, "wb"))) return FALSE;
    fputs(text, f); fclose(f); c.lpSource = path; k = CreateActCtxA(&c); DeleteFileA(path);
    if (k == INVALID_HANDLE_VALUE || !ActivateActCtx(k, &cookie)) return FALSE;
    m = LoadLibraryW(L"comctl32.dll"); init = (void *)GetProcAddress(m, "InitCommonControls"); if (!init) return FALSE;
    init(); return TRUE;
}
static char said[3000]; static HWND p, ed; static HFONT f, big;
#ifdef PART
enum { FIRST = (PART - 1) * 2320, LAST = PART * 2320 };
#else
enum { FIRST = 0, LAST = 9280 };
#endif
/* 传 pastecopy 在本进程单跑粘贴、限长粘贴中重选、撤销、复制或再粘贴。
   两版单行和多行共 208 格，仍和原卷逐行比。不碰整卷的续跑标记。 */
static int pastecopy, insertgone, delselect, replacegone, vertical;

/* 真机 nested：删字、退格和清除的前三次通知，另取多行框撤销时
   改宽、放不回去和撤销输入的横滚次序。两版共 864 格。 */
static int delete_case(int op, int when, int a, int multiline)
{
    if (when > 3) return 0;
    if (op == 14 || op == 15 || op == 17) return 1;
    if (!multiline) return 0;
    if (op == 11) return a == 10;
    return (op == 5 || op == 9 || op == 18) && a == 18;
}

/* 真机 nested：只取多行框插字时的销毁和相邻的删字、滚动对照。
   先删后插的操作从第三次通知起销毁，避开真机在删字阶段崩溃的格子。 */
static int insert_case(int op, int when, int a)
{
    if (a != 0 && a != 14) return 0;
    switch (op) {
    case 0: case 2: case 3: case 5: case 7: case 8: case 19:
        return !a || when >= 3;
    case 1: case 4: case 6: case 11: case 14: case 15: case 17: case 18:
        return 1;
    default:
        return 0;
    }
}
static int from, now, act, at, seen, busy, multi, ready;
static const char *const ops[] = { "type", "typeplain", "send", "paste", "back", "undo", "undotyped", "sendlimit", "pastelimit", "sendfull", "settext", "typescroll", "scrollcaret", "linescroll", "backscroll", "delscroll", "pair", "clear", "undodeleted", "enter" };
static const char *const acts[] = { "none", "handle", "same", "abc", "empty", "sel14", "selend", "sel41", "send", "type", "undo", "forget", "readonly", "limit5", "destroy", "sethandle", "copy", "font", "size", "back", "unmodify", "clear5", "paste", "long" };
/* 真机 nested：先删后插和单行超限。保留不干预、临时改限长和只删不插的对照。
   第六版多行框和第五版回车在部分通知里销毁时真机崩溃，分卷不问这些格。 */
static int replace_case(const char *v, const char *op, int when, const char *action)
{
    int destroy = !strcmp(action, "destroy");
    if (!destroy && strcmp(action, "none") && strcmp(action, "limit5")) return 0;
    if (!strcmp(op, "back") || !strcmp(op, "clear") || !strcmp(op, "undotyped")) return 1;
    if (strcmp(op, "send") && strcmp(op, "paste") && strcmp(op, "undo") &&
        strcmp(op, "sendlimit") && strcmp(op, "pastelimit") && strcmp(op, "sendfull") &&
        strcmp(op, "enter")) return 0;
    if (destroy && multi && when <= 2 && (!strcmp(v, "v6") || (when == 1 && !strcmp(op, "enter")))) return 0;
    return 1;
}
static void put(const char *t) { if (strlen(said) + strlen(t) < sizeof said - 1) strcat(said, t); }
static void text(const WCHAR *t, char *o) { char *s = o; for (; *t && o - s < 300; t++) *t == '\r' ? (void)(*o++ = '\\', *o++ = 'r') : *t == '\n' ? (void)(*o++ = '\\', *o++ = 'n') : (void)(o += sprintf(o, *t < 127 ? "%c" : "<%x>", *t)); *o = 0; }
static void clip(const WCHAR *t) { HGLOBAL g; if (!OpenClipboard(p)) return; EmptyClipboard(); g = GlobalAlloc(GMEM_MOVEABLE, 2 * lstrlenW(t) + 2); lstrcpyW(GlobalLock(g), t); GlobalUnlock(g); SetClipboardData(CF_UNICODETEXT, g); CloseClipboard(); }
static void perform(void)
{
    WCHAR t[400]; char o[700]; DWORD a, b; HLOCAL h; WCHAR *q;
    switch (act) {
    case 1: h = (HLOCAL)SendMessageW(ed, EM_GETHANDLE, 0, 0); if (!h) { put(" h0"); break; } q = LocalLock(h); text(q, o); put(" h[\""); put(o); put("\"]"); LocalUnlock(h); break;
    case 2: GetWindowTextW(ed, t, 400); SendMessageW(ed, EM_GETSEL, (WPARAM)&a, (LPARAM)&b); SetWindowTextW(ed, t); SendMessageW(ed, EM_SETSEL, a, b); break;
    case 3: SetWindowTextW(ed, L"abc"); break;
    case 4: SetWindowTextW(ed, L""); break;
    case 5: SendMessageW(ed, EM_SETSEL, 1, 4); break;
    case 6: SendMessageW(ed, EM_SETSEL, 900, 900); break;
    case 7: SendMessageW(ed, EM_SETSEL, 4, 1); break;
    case 8: SendMessageW(ed, EM_REPLACESEL, 1, (LPARAM)L"<>"); break;
    case 9: SendMessageW(ed, WM_CHAR, 'z', 1); break;
    case 10: SendMessageW(ed, EM_UNDO, 0, 0); break;
    case 11: SendMessageW(ed, EM_EMPTYUNDOBUFFER, 0, 0); break;
    case 12: SendMessageW(ed, EM_SETREADONLY, 1, 0); break;
    case 13: SendMessageW(ed, EM_SETLIMITTEXT, 5, 0); break;
    case 14: DestroyWindow(ed); break;
    case 15: h = LocalAlloc(LMEM_MOVEABLE, 40); lstrcpyW(LocalLock(h), L"new handle"); LocalUnlock(h); SendMessageW(ed, EM_SETHANDLE, (WPARAM)h, 0); break;
    case 16: SendMessageW(ed, EM_SETSEL, 0, 2); SendMessageW(ed, WM_COPY, 0, 0); break;
    case 17: SendMessageW(ed, WM_SETFONT, (WPARAM)big, 0); break;
    case 18: MoveWindow(ed, 10, 10, 30, 30, FALSE); break;
    case 19: SendMessageW(ed, WM_CHAR, 8, 1); break;
    case 20: SendMessageW(ed, EM_SETMODIFY, 0, 0); break;
    case 21: SendMessageW(ed, EM_SETSEL, 0, 5); SendMessageW(ed, WM_CLEAR, 0, 0); break;
    case 22: SendMessageW(ed, WM_PASTE, 0, 0); break;
    case 23: { int i; for (i = 0; i < 390; i++) t[i] = i % 7 == 6 ? ' ' : 'a' + i % 26; t[i] = 0; SetWindowTextW(ed, t); break; }
    }
}
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (m == WM_COMMAND && l && (HWND)l == ed && at && ready) {
        DWORD a = 0, b = 0; char o[80]; SendMessageW(ed, EM_GETSEL, (WPARAM)&a, (LPARAM)&b); sprintf(o, " %s%x:%d,%lu,%lu", busy ? "(" : "", HIWORD(w), GetWindowTextLengthW(ed), a, b); put(o);
        if (!busy && ++seen == at) { busy = 1; perform(); busy = 0; put(" ."); }
        return 0;
    }
    return DefWindowProcW(h, m, w, l);
}
static void show(void)
{
    WCHAR t[400]; char o[700]; DWORD a, b; if (!IsWindow(ed)) { printf(" gone"); return; }
    GetWindowTextW(ed, t, 400); text(t, o); SendMessageW(ed, EM_GETSEL, (WPARAM)&a, (LPARAM)&b);
    printf(" \"%s\" %lu,%lu m%d u%d n%d", o, a, b, (int)SendMessageW(ed, EM_GETMODIFY, 0, 0), (int)SendMessageW(ed, EM_CANUNDO, 0, 0), (int)SendMessageW(ed, EM_GETLINECOUNT, 0, 0));
}
static void type(const char *t) { for (; *t; t++) SendMessageW(ed, WM_CHAR, *t, 1); }
static void one(const char *v, int op)
{
    static const WCHAR lines[] = L"one\r\ntwo\r\nthree\r\nfour\r\nfive\r\nsix"; BOOL small = op == 11 || op == 14 || op == 15 || op == 13, tall = op == 12 || op == 13; LRESULT r = 0; ready = 0;
    now++; if (!pastecopy && !insertgone && !delselect && !replacegone && !vertical) { HANDLE m = OpenFileMappingA(FILE_MAP_ALL_ACCESS, FALSE, "Local\\nestedat"); int *k = m ? MapViewOfFile(m, FILE_MAP_ALL_ACCESS, 0, 0, 4) : 0; if (k) { *k = now; UnmapViewOfFile(k); } CloseHandle(m); }
    printf("%s %s %s %d %s:", v, multi ? "multi" : "line", ops[op], act ? at : 0, acts[act]); fflush(stdout);
    ed = CreateWindowW(L"EDIT", L"", WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL | (multi ? ES_MULTILINE | ES_AUTOVSCROLL : 0), 10, 10, small ? 60 : 300, multi ? tall ? 44 : 90 : 24, p, (HMENU)7, 0, 0);
    SendMessageW(ed, WM_SETFONT, (WPARAM)f, 0); SetWindowTextW(ed, tall ? lines : L"hello big world"); clip(L"PST"); SendMessageW(ed, EM_SETSEL, 6, 9); said[0] = 0; seen = 0; busy = 0;
    switch (op) { /* 先摆好 */
    case 1: SendMessageW(ed, EM_SETSEL, 6, 6); break;
    case 5: type("X"); break;
    case 6: SendMessageW(ed, EM_SETSEL, 6, 6); type("XY"); break;
    case 7: case 8: SendMessageW(ed, EM_SETLIMITTEXT, 14, 0); break;
    case 9: SendMessageW(ed, EM_SETLIMITTEXT, 12, 0); break;
    case 11: SendMessageW(ed, EM_SETSEL, 15, 15); break;
    case 12: SendMessageW(ed, EM_SETSEL, 900, 900); break;
    case 14: case 15: SendMessageW(ed, EM_SETSEL, 14, 14); SendMessageW(ed, EM_SCROLLCARET, 0, 0); SendMessageW(ed, EM_SETSEL, 3, 3); break;
    case 18: SendMessageW(ed, WM_CLEAR, 0, 0); break;
    }
    if (!act) at = 99;
    ready = 1;
    switch (op) {
    case 0: case 1: case 11: r = SendMessageW(ed, WM_CHAR, 'X', 1); break;
    case 2: r = SendMessageW(ed, EM_REPLACESEL, 1, (LPARAM)L"REP"); break;
    case 3: r = SendMessageW(ed, WM_PASTE, 0, 0); break;
    case 4: case 14: r = SendMessageW(ed, WM_CHAR, 8, 1); break;
    case 5: case 6: case 18: r = SendMessageW(ed, EM_UNDO, 0, 0); break;
    case 7: case 9: r = SendMessageW(ed, EM_REPLACESEL, 1, (LPARAM)L"REPLACE"); break;
    case 8: clip(L"PASTED"); r = SendMessageW(ed, WM_PASTE, 0, 0); break;
    case 10: r = SendMessageW(ed, WM_SETTEXT, 0, (LPARAM)L"set"); break;
    case 12: r = SendMessageW(ed, EM_SCROLLCARET, 0, 0); break;
    case 13: r = SendMessageW(ed, EM_LINESCROLL, 2, 2); break;
    case 15: r = SendMessageW(ed, WM_KEYDOWN, VK_DELETE, 1); break;
    case 16: r = SendMessageW(ed, WM_UNICHAR, 0x1f600, 1); break;
    case 17: r = SendMessageW(ed, WM_CLEAR, 0, 0); break;
    case 19: r = SendMessageW(ed, WM_CHAR, '\r', 1); break;
    }
    if (act && seen < at) { printf(" -\n"); at = 0; DestroyWindow(ed); return; }
    at = 0; printf("%s =%d", said, (int)r); show(); if (IsWindow(ed)) { SendMessageW(ed, EM_UNDO, 0, 0); printf(" | undo"); show(); SendMessageW(ed, EM_UNDO, 0, 0); printf(" | undo"); show(); }
    printf("\n"); fflush(stdout); if (IsWindow(ed)) DestroyWindow(ed);
}
static void body(const char *v)
{
    int op, when, a;
    for (multi = 0; multi < 2; multi++) for (op = 0; op < (int)(sizeof ops / sizeof *ops); op++) for (when = 1; when < 6; when++) for (a = 0; a < (int)(sizeof acts / sizeof *acts); a++) {
        if (!a && when > 1) continue;
        /* 真机 scrollcaret 和 linescroll：滚到底、只滚两行各 116 格，含清除首行、换字和销毁。 */
        if (vertical && (!multi || (op != 12 && op != 13))) continue;
        if (replacegone && !replace_case(v, ops[op], when, acts[a])) continue;
        if (delselect && !delete_case(op, when, a, multi)) continue;
        if (insertgone && (!multi || !insert_case(op, when, a))) continue;
        if (pastecopy && ((op != 3 && op != 8) ||
            (a != 0 && a != 5 && a != 7 && a != 10 && a != 16 && a != 22))) continue;
        if (now >= LAST) return;
        if (now < from) { now++; continue; }
        act = a; at = when; one(v, op); }
}
int main(int argc, char **argv)
{
    WNDCLASSW c = { 0 }; c.lpfnWndProc = proc; c.lpszClassName = L"nest"; RegisterClassW(&c);
    if (argc < 2) { HANDLE m = CreateFileMappingA(INVALID_HANDLE_VALUE, 0, PAGE_READWRITE, 0, 4, "Local\\nestedat"); int *k = MapViewOfFile(m, FILE_MAP_ALL_ACCESS, 0, 0, 4), i; *k = FIRST;
        for (i = 0; i < 900; i++) { STARTUPINFOA si = { sizeof si }; PROCESS_INFORMATION pi; char cmd[600], me[500]; DWORD code; GetModuleFileNameA(0, me, 500); sprintf(cmd, "\"%s\" %d", me, *k); fflush(stdout); if (!CreateProcessA(0, cmd, 0, 0, TRUE, 0, 0, 0, &si, &pi)) return 1; if (WaitForSingleObject(pi.hProcess, 600000)) TerminateProcess(pi.hProcess, 0xdead); WaitForSingleObject(pi.hProcess, 5000); GetExitCodeProcess(pi.hProcess, &code); CloseHandle(pi.hProcess); CloseHandle(pi.hThread); if (!code) return 0; printf(" crash %lx\n", code); }
        return 0; }
    vertical = !strcmp(argv[1], "vertical");
    pastecopy = !strcmp(argv[1], "pastecopy");
    insertgone = !strcmp(argv[1], "insertgone");
    replacegone = !strcmp(argv[1], "replacegone");
    delselect = !strcmp(argv[1], "delselect");
    SetErrorMode(SEM_NOGPFAULTERRORBOX | SEM_FAILCRITICALERRORS); from = atoi(argv[1]); p = CreateWindowW(L"nest", L"r", WS_POPUP | WS_VISIBLE, 0, 0, 500, 400, 0, 0, 0, 0);
    f = CreateFontW(-13, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, 0, 0, NONANTIALIASED_QUALITY, 0, L"Courier New"); big = CreateFontW(-24, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, 0, 0, NONANTIALIASED_QUALITY, 0, L"Courier New");
    body("v5"); if (six()) body("v6"); return 0;
}
