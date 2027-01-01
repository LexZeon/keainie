/* SPDX-License-Identifier: MIT
 * 全局原子整个桌面一份（文档「About Atom Tables」「GlobalAddAtomW」）：别的进程加的找不找得到，进程没了还在不在，引用数一起数不数，
 * 进程自己的那张（AddAtomW）别人看不看得见；按名字挂的窗口属性跨进程。一行一题。
 * 编译：x86_64-w64-mingw32-gcc -O1 -static globalatom.c -luser32 */
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static char self[MAX_PATH];
static const char *name_of(ATOM a) { static char n[300]; if (!GlobalGetAtomNameA(a, n, 300)) sprintf(n, "none %lu", GetLastError()); return n; }
static void run(const char *what, ULONG one, ULONG two)
{
    char line[600]; STARTUPINFOA si = {sizeof si}; PROCESS_INFORMATION pi; sprintf(line, "\"%s\" %s %lu %lu", self, what, one, two); fflush(stdout);
    if (!CreateProcessA(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) { printf("start %lu\n", GetLastError()); return; }
    while (MsgWaitForMultipleObjects(1, &pi.hProcess, FALSE, 20000, QS_ALLINPUT) == 1) { MSG m; while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m); }
}
static BOOL CALLBACK each(HWND w, LPWSTR n, HANDLE v, ULONG_PTR p) { if (!IS_INTRESOURCE(n) && !wcsncmp(n, L"Keainie", 7)) printf("  prop %ls '%s'\n", n, name_of((ATOM)(ULONG_PTR)v)); return TRUE; }
static void atoms(void)
{
    ATOM mine = GlobalAddAtomA("Keainie.Test.Parent"), again = GlobalAddAtomA("KEAINIE.test.PARENT"), local = AddAtomA("Keainie.Test.Local"); int n = 0;
    printf("same\t%d\n", mine == again); run("find", mine, local); printf("child's is still here\t%d '%s'\n", GlobalFindAtomA("Keainie.Test.Child") != 0, name_of(GlobalFindAtomA("Keainie.Test.Child")));
    printf("child took one\t"); while (GlobalFindAtomA("Keainie.Test.Parent") && n < 9) { GlobalDeleteAtom(mine); n++; } printf("%d\n", n);
    run("gone", mine, 0); while (GlobalFindAtomA("Keainie.Test.Child")) GlobalDeleteAtom(GlobalFindAtomA("Keainie.Test.Child"));
}
static void find(ATOM parent, ATOM local)
{
    char n[300]; printf("  parent's\t%d '%s'\n", GlobalFindAtomA("keainie.test.parent") == parent, name_of(parent)); printf("  local\t%d %u\n", FindAtomA("Keainie.Test.Local") != 0, GetAtomNameA(local, n, 300));
    printf("  add\t%d\n", GlobalAddAtomA("Keainie.Test.Parent") == parent); SetLastError(0); printf("  delete twice\t%u", GlobalDeleteAtom(parent)); printf(" %u\n", GlobalDeleteAtom(parent)); printf("  child's\t%d\n", GlobalAddAtomA("Keainie.Test.Child") != 0);
}
static void props(void)
{
    HWND w = CreateWindowExA(0, "static", "w", WS_OVERLAPPEDWINDOW, 0, 0, 100, 50, NULL, NULL, NULL, NULL); printf("set\t%d\n", SetPropA(w, "Keainie.Test.Prop", (HANDLE)(ULONG_PTR)GlobalAddAtomA("Keainie.Test.Value")));
    run("read", (ULONG)(ULONG_PTR)w, 0); printf("after\n"); EnumPropsExW(w, each, 0); printf("child's value\t'%s'\n", name_of((ATOM)(ULONG_PTR)GetPropA(w, "Keainie.Test.Theirs")));
    DestroyWindow(w); printf("name left\t%d\nvalue left\t%d\n", GlobalFindAtomA("Keainie.Test.Prop") != 0, GlobalFindAtomA("Keainie.Test.Value") != 0); while (GlobalFindAtomA("Keainie.Test.Value")) GlobalDeleteAtom(GlobalFindAtomA("Keainie.Test.Value")); while (GlobalFindAtomA("Keainie.Test.Other")) GlobalDeleteAtom(GlobalFindAtomA("Keainie.Test.Other"));
}
static void read_props(HWND w)
{
    printf("  value\t'%s'\n", name_of((ATOM)(ULONG_PTR)GetPropA(w, "KEAINIE.test.PROP"))); printf("  by atom\t'%s'\n", name_of((ATOM)(ULONG_PTR)GetPropA(w, MAKEINTRESOURCEA(GlobalFindAtomA("Keainie.Test.Prop")))));
    printf("  set\t%d\n", SetPropA(w, "Keainie.Test.Theirs", (HANDLE)(ULONG_PTR)GlobalAddAtomA("Keainie.Test.Other"))); printf("  remove\t%d\n", RemovePropA(w, "Keainie.Test.None") != NULL); int n = EnumPropsExW(w, each, 0); printf("  enum\t%d\n", n);
}
static void messages(void)
{
    UINT m = RegisterWindowMessageA("Keainie.Test.Message"), f = RegisterClipboardFormatA("Keainie.Test.Format"); printf("message\t%d\nformat\t%d\n", m >= 0xc000, f >= 0xc000); printf("not a global atom\t%d\n", GlobalFindAtomA("Keainie.Test.Message") != 0); run("same", m, f);
}
/* 先登记两个别的名字：两边次序一样时，各进程各一份的表也凑巧给一样的号 */
static void same(UINT m, UINT f) { char n[100] = ""; RegisterClipboardFormatA("Keainie.Test.Other"); RegisterWindowMessageA("Keainie.Test.Another"); printf("  message\t%d\n  format\t%d\n", RegisterWindowMessageA("keainie.TEST.message") == m, RegisterClipboardFormatA("Keainie.Test.Format") == f); GetClipboardFormatNameA(f, n, 100); printf("  name\t'%s'\n", n); }
int main(int argc, char **argv)
{
    const char *p = argc > 1 ? argv[1] : "atoms"; ULONG a = argc > 2 ? strtoul(argv[2], NULL, 10) : 0, b = argc > 3 ? strtoul(argv[3], NULL, 10) : 0; setvbuf(stdout, NULL, _IONBF, 0); GetModuleFileNameA(NULL, self, MAX_PATH);
    if (!strcmp(p, "atoms")) atoms(); else if (!strcmp(p, "find")) find(a, b); else if (!strcmp(p, "gone")) printf("  gone\t%d\n", GlobalFindAtomA("Keainie.Test.Parent") != 0); else if (!strcmp(p, "props")) props(); else if (!strcmp(p, "read")) read_props((HWND)(ULONG_PTR)a); else if (!strcmp(p, "messages")) messages(); else if (!strcmp(p, "same")) same(a, b);
    return 0;
}
