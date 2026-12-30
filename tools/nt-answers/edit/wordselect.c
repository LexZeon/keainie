// SPDX-License-Identifier: MIT
/* 据微软 EditWordBreakProc、EM_SETWORDBREAKPROC、WM_NCDESTROY。
 * 双击或按词走，问左、右词界时原控件没了，还会问谁？换字后选的是哪一段？
 * 不在回调返回后读取旧串。SetKeyboardState 只改本线程，向自己的编辑框发消息。 */
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static HWND parent, edit, fresh;
static int active, action, trigger, depth, changed, stale, failed, calls, destroyed;
enum { per_kind = 36, total = 6 * per_kind };
enum { KEEP, DROP, RECREATE, NEST, SHORTEN, REWRITE, RESELECT, COUNT };
static const char *const cases[] = {"keep", "drop", "recreate", "nest", "short", "rewrite", "select"};
static const char *const inputs[] = {"double", "left", "right", "extend_left", "extend_right"};

static HWND make(const WCHAR *text, int multi, int ansi)
{
    DWORD style = WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL | (multi ? ES_MULTILINE : 0);
    HWND h = ansi ? CreateWindowA("EDIT", "", style, 0, 0, 300, 80, parent, (HMENU)7, NULL, NULL)
                  : CreateWindowW(L"EDIT", L"", style, 0, 0, 300, 80, parent, (HMENU)7, NULL, NULL);
    if (h && !SetWindowTextW(h, text)) failed = 1;
    return h;
}

static int boundary(int at, int n, int code)
{
    int answer = code == WB_LEFT ? 0 : code == WB_RIGHT ? n : 0;
    if (!active) return answer;
    ++calls;
    printf(" %s%c%d/%d", depth ? "+" : "", code == WB_LEFT ? 'L' : code == WB_RIGHT ? 'R' : '?', at, n);
    if (destroyed || !IsWindow(edit)) { ++stale; putchar('!'); return answer; }
    if (code != trigger || (changed && !depth)) return answer;
    if (action == KEEP) return answer;
    changed = 1;
    putchar('*');
    if (action == NEST && !depth) {
        depth = 1;
        SendMessageW(edit, WM_LBUTTONDBLCLK, MK_LBUTTON, MAKELPARAM(10, 5));
        depth = 0;
    } else if (action == DROP || action == RECREATE || action == NEST) {
        destroyed = DestroyWindow(edit);
        if (!destroyed) failed = 1;
        if (action == RECREATE) {
            fresh = make(L"next", 0, 0);
            if (!fresh) failed = 1;
            SendMessageW(fresh, EM_SETSEL, 1, 2);
        }
    } else {
        if (action != RESELECT && !SetWindowTextW(edit, action == SHORTEN ? L"ok" : L"ABCDEFGHIJK"))
            failed = 1;
        SendMessageW(edit, EM_SETSEL, 1, 2);
    }
    return answer;
}

static int CALLBACK wide(WCHAR *text, int at, int n, int code)
{
    (void)text;
    return boundary(at, n, code);
}

static int CALLBACK narrow(char *text, int at, int n, int code)
{
    (void)text;
    return boundary(at, n, code);
}

static int ask(int version, int kind, int input)
{
    int ansi = kind >= 2, multi = kind & 1;
    int pos = multi ? 8 : 5;
    DWORD a = 0, b = 0;
    BYTE saved[256], keys[256] = {0};
    changed = stale = failed = calls = destroyed = 0;
    fresh = NULL;
    edit = make(multi ? L"abc\r\ndefghi" : L"abcdefghijk", multi, ansi);
    if (!edit || failed) return 0;
    if (ansi) SendMessageA(edit, EM_SETWORDBREAKPROC, 0, (LPARAM)narrow);
    else SendMessageW(edit, EM_SETWORDBREAKPROC, 0, (LPARAM)wide);
    SendMessageW(edit, EM_SETSEL, pos, pos);
    printf("WordSelect/v%d_%c_%s_%s_%c_%s\t", version, ansi ? 'A' : 'W', multi ? "multi" : "line",
           inputs[input], trigger == WB_LEFT ? 'L' : 'R', cases[action]);
    fflush(stdout);
    if (!GetKeyboardState(saved)) return 0;
    if (input) keys[VK_CONTROL] = keys[VK_LCONTROL] = 0x80;
    if (input >= 3) keys[VK_SHIFT] = keys[VK_LSHIFT] = 0x80;
    if (!SetKeyboardState(keys)) return 0;
    active = 1;
    if (input) SendMessageW(edit, WM_KEYDOWN, input & 1 ? VK_LEFT : VK_RIGHT, 1);
    else SendMessageW(edit, WM_LBUTTONDBLCLK, MK_LBUTTON, MAKELPARAM(10, 5));
    active = 0;
    if (!SetKeyboardState(saved)) return 0;
    if (!destroyed && !input) SendMessageW(edit, WM_LBUTTONUP, 0, MAKELPARAM(10, 5));
    if ((action == DROP || action == NEST || action == RECREATE) && !destroyed) failed = 1;
    HWND h = fresh ? fresh : edit;
    if (IsWindow(h)) {
        SendMessageW(h, EM_GETSEL, (WPARAM)&a, (LPARAM)&b);
        printf(" %s%d/%lu-%lu", fresh ? "new" : "len", GetWindowTextLengthW(h), a, b);
        if (fresh && (a != 1 || b != 2)) failed = 1;
        DestroyWindow(h);
    } else printf(" gone");
    printf(" stale=%d failed=%d\n", stale, failed);
    fflush(stdout);
    return !failed && calls && (action == KEEP || changed);
}

static int six(void)
{
    static const char xml[] =
        "<assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\">"
        "<dependency><dependentAssembly><assemblyIdentity type=\"win32\" name=\"Microsoft.Windows.Common-Controls\" "
        "version=\"6.0.0.0\" processorArchitecture=\"*\" publicKeyToken=\"6595b64144ccf1df\" language=\"*\"/>"
        "</dependentAssembly></dependency></assembly>";
    WCHAR dir[MAX_PATH], path[MAX_PATH];
    ACTCTXW ctx = { .cbSize = sizeof(ctx), .lpSource = path };
    ULONG_PTR cookie;
    DWORD len = GetTempPathW(MAX_PATH, dir);
    if (!len || len >= MAX_PATH || !GetTempFileNameW(dir, L"efc", 0, path)) return 0;
    FILE *file = _wfopen(path, L"wb");
    if (!file) { DeleteFileW(path); return 0; }
    fputs(xml, file);
    fclose(file);
    HANDLE handle = CreateActCtxW(&ctx);
    DeleteFileW(path);
    if (handle == INVALID_HANDLE_VALUE) return 0;
    BOOL ok = ActivateActCtx(handle, &cookie);
    ReleaseActCtx(handle);
    return ok && LoadLibraryW(L"comctl32.dll") != NULL;
}

int main(int argc, char **argv)
{
    int index = 0, which = -1, check = argc == 2 && !strcmp(argv[1], "check");
    if (argc == 2 && !check) {
        char *end;
        long n = strtol(argv[1], &end, 10);
        if (*end || end == argv[1] || n < 0 || n >= total) return 1;
        which = (int)n;
    } else if (argc != 1 && !check) return 1;
    SetErrorMode(SEM_NOGPFAULTERRORBOX | SEM_FAILCRITICALERRORS);
    parent = CreateWindowW(L"STATIC", L"", WS_POPUP, 0, 0, 400, 120, NULL, NULL, NULL, NULL);
    if (!parent) return 2;
    for (int v = 5; v <= 6; ++v) {
        if (v == 6 && !six()) return 3;
        /* 第六版 A 建窗的断词编码仍待真机。check 只验控件寿命，不给换字后的选区判分。 */
        for (int kind = 0; kind < (v == 5 ? 4 : 2); ++kind) {
            int late = 0, tested = 0;
            for (int input = 0; input < 5; ++input)
            for (trigger = WB_LEFT; trigger <= WB_RIGHT; ++trigger) {
                if (input && trigger != (input & 1 ? WB_LEFT : WB_RIGHT)) continue;
                for (action = 0; action < COUNT; ++action) {
                    if (action == NEST && (input || trigger == WB_RIGHT)) continue;
                    if (action == KEEP && !input && trigger == WB_RIGHT) continue;
                    if (which < 0 || which == index) {
                        if (!ask(v, kind, input)) return 4;
                        late += stale;
                        ++tested;
                    }
                    ++index;
                }
            }
            if (check) printf("WordLife/v%d_%c_%s tested=%d stale=%d\n", v, kind >= 2 ? 'A' : 'W',
                              kind & 1 ? "multi" : "line", tested, late);
        }
    }
    DestroyWindow(parent);
    return index != total;
}
