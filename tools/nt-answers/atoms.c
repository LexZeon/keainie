// SPDX-License-Identifier: MIT
/* 窗口类、登记的消息、剪贴板格式的编号从几起、哪些先放好。GetClassInfo 答的就是类的编号，收返回值只看低 8 位的程序（Mono）
   碰到低 8 位是零的会当成没有。号码每次开机不一样的只问有没有。-luser32 */
#include <windows.h>
#include <stdio.h>
int main(void) {
    static const char *cls[] = { "Button", "Edit", "Static", "ListBox", "ScrollBar", "ComboBox", "ComboLBox", "MDIClient", "#32770", "IME", "tooltips_class32", "SysListView32" };
    static const char *fmt[] = { "ObjectLink", "OwnerLink", "Native", "Binary", "FileName", "FileNameW", "NetworkName", "DataObject", "Embedded Object", "Embed Source", "Custom Link Source", "Link Source", "Object Descriptor", "Link Source Descriptor", "OleDraw", "Rich Text Format", "HTML Format", "keainie atoms" };
    char b[64]; setvbuf(stdout, 0, _IONBF, 0);
    for (int i = 0; i < 12; i++) { WNDCLASSA w; WNDCLASSEXA x = { sizeof x }; int r = GetClassInfoA(0, cls[i], &w), q = GetClassInfoExA(0, cls[i], &x);
        if (i < 9) printf("class %s %x\n", cls[i], r); else printf("class %s %s\n", cls[i], !r ? "none" : r & 0xff ? "found" : "looks like FALSE"); if (r != q) printf("  ex %x\n", q); }
    for (int i = 0; i < 18; i++) { UINT r = RegisterClipboardFormatA(fmt[i]), m = RegisterWindowMessageA(fmt[i]); if (i < 15) printf("format %s %x\n", fmt[i], r); else printf("format %s %s\n", fmt[i], r > 0xc01f ? "after the fixed ones" : "among them"); if (r != m) printf("  message %x\n", m); }
    for (UINT a = 0xc000; a < 0xc020; a++) { SetLastError(0); int n = GetClipboardFormatNameA(a, b, 64); printf("%x %s %lu\n", a, n ? b : "-", n ? 0 : GetLastError()); }
    WNDCLASSA w = { 0, DefWindowProcA, 0, 0, GetModuleHandleA(0), 0, 0, 0, 0, "keainie atoms" }; ATOM a = RegisterClassA(&w); printf("own class is the format of that name %d\n", a == RegisterClipboardFormatA("keainie atoms"));
    puts("end"); return 0; }
