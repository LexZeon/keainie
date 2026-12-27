/* SPDX-License-Identifier: MIT
 * 文档「TB_ADDBUTTONS」「TB_GETBUTTON」「TBBUTTON」「TB_INSERTBUTTON」。
 * 传宽字串加按钮，取两回，问 iString 是索引还是地址、保留字节是否影响比较。
 * 删除以后只用自己存的字串或索引，绝不解引用控件原来的地址。库：-luser32 */
#include <windows.h>
#include <commctrl.h>
#include <stdio.h>
#include <string.h>

static BOOL six(void)
{
    static const char text[] = "<?xml version='1.0' encoding='UTF-8' standalone='yes'?><assembly xmlns='urn:schemas-microsoft-com:asm.v1' manifestVersion='1.0'><dependency><dependentAssembly><assemblyIdentity type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'/></dependentAssembly></dependency></assembly>";
    char dir[MAX_PATH], path[MAX_PATH];
    DWORD n = GetTempPathA(MAX_PATH, dir), written;
    ACTCTXA ctx = {.cbSize = sizeof(ctx)};
    ULONG_PTR cookie;
    if (!n || n >= MAX_PATH || !GetTempFileNameA(dir, "btn", 0, path)) return FALSE;
    HANDLE f = CreateFileA(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    if (f == INVALID_HANDLE_VALUE) { DeleteFileA(path); return FALSE; }
    WriteFile(f, text, sizeof(text) - 1, &written, NULL);
    CloseHandle(f);
    ctx.lpSource = path;
    HANDLE act = CreateActCtxA(&ctx);
    DeleteFileA(path);
    return act != INVALID_HANDLE_VALUE && ActivateActCtx(act, &cookie);
}

int main(void)
{
    INITCOMMONCONTROLSEX init = {sizeof(init), ICC_BAR_CLASSES};
    if (!six()) return 1;
    BOOL (WINAPI *start)(const INITCOMMONCONTROLSEX *) =
        (void *)GetProcAddress(LoadLibraryW(L"comctl32.dll"), "InitCommonControlsEx");
    if (!start || !start(&init)) return 1;
    HWND parent = CreateWindowW(L"Static", L"", WS_POPUP, 0, 0, 300, 100, NULL, NULL, NULL, NULL);
    HWND bar = CreateWindowW(TOOLBARCLASSNAMEW, L"", WS_CHILD | TBSTYLE_LIST, 0, 0, 300, 32, parent, NULL, NULL, NULL);
    wchar_t label[] = L" &One ", out[32];
    TBBUTTON button = {.iBitmap = I_IMAGENONE, .idCommand = 42, .fsState = TBSTATE_ENABLED,
                       .fsStyle = BTNS_AUTOSIZE | BTNS_DROPDOWN, .iString = (INT_PTR)label};
    TBBUTTON a, b;
    SendMessageW(bar, TB_BUTTONSTRUCTSIZE, sizeof(button), 0);
    if (!SendMessageW(bar, TB_ADDBUTTONSW, 1, (LPARAM)&button)) return 1;
    memset(&a, 0, sizeof(a));
    memset(&b, 0x55, sizeof(b));
    if (!SendMessageW(bar, TB_GETBUTTON, 0, (LPARAM)&a) || !SendMessageW(bar, TB_GETBUTTON, 0, (LPARAM)&b)) return 1;
    printf("答 Toolbar/index\t%d\n", IS_INTRESOURCE(a.iString));
    printf("答 Toolbar/same\t%d\n", !memcmp(&a, &b, sizeof(a)));
    printf("答 Toolbar/reserved\t%d\n", !memcmp(a.bReserved, b.bReserved, sizeof(a.bReserved)));
    BYTE zero[sizeof(b.bReserved)] = {0};
    printf("答 Toolbar/zero\t%d\n", !memcmp(b.bReserved, zero, sizeof(zero)));
    memcpy(b.bReserved, a.bReserved, sizeof(b.bReserved));
    printf("答 Toolbar/exceptReserved\t%d\n", !memcmp(&a, &b, sizeof(a)));
    if (!IS_INTRESOURCE(a.iString)) a.iString = (INT_PTR)label;
    for (int wide = 0; wide < 2; ++wide) {
        SendMessageW(bar, TB_DELETEBUTTON, 0, 0);
        SendMessageW(bar, wide ? TB_INSERTBUTTONW : TB_INSERTBUTTONA, 0, (LPARAM)&a);
        LRESULT len = SendMessageW(bar, TB_GETBUTTONTEXTW, 42, (LPARAM)out);
        printf("答 Toolbar/insert%c\t%ld\n", wide ? 'W' : 'A', (long)len);
    }
    DestroyWindow(parent);
    puts("END");
    return 0;
}
