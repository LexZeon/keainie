/* SPDX-License-Identifier: MIT
 * 文档 Keyboard Identifiers and Input Method Editors、LoadKeyboardLayoutW、ActivateKeyboardLayout、
 * MapVirtualKeyExW、ToUnicodeEx、VkKeyScanExW、GetKeyNameTextW。对照题见 ADR 0338。
 * 不建窗口。GetKeyNameTextW 没有布局参数，要在隔离的测试会话跑，最后恢复原 HKL。
 * 每个键一行，十六进制。修饰键由低到高是 Shift、Ctrl、Alt、Caps Lock。
 */
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdio.h>
#include <string.h>
#include <wchar.h>

static HKL layout;
static void units(const WCHAR *s, int n) {
    printf("%d:", n);
    if (n < 0) n = -n;
    for (int i = 0; i < n && i < 64; ++i) printf("%04x", (unsigned)s[i]);
}
static int type(unsigned key, unsigned mods, unsigned flags, int show) {
    BYTE state[256] = {0};
    WCHAR text[64] = {0};
    state[VK_SHIFT] = (mods & 1) ? 128 : 0;
    state[VK_CONTROL] = (mods & 2) ? 128 : 0;
    state[VK_MENU] = (mods & 4) ? 128 : 0;
    state[VK_CAPITAL] = (mods >> 3) & 1;
    int n = ToUnicodeEx(key, MapVirtualKeyExW(key, 0, layout), state, text, 64, flags, layout);
    if (show) units(text, n);
    return n;
}
static void clear_dead(void) {
    for (int i = 0; i < 4; ++i)
        if (type(VK_SPACE, 0, 0, 0) >= 0) break;
}
static void table(unsigned id, int isolated) {
    WCHAR name[9] = {0};
    swprintf(name, 9, L"%08X", id);
    layout = isolated ? LoadKeyboardLayoutW(name, 0) : GetKeyboardLayout(0);
    if (!layout || (isolated && (!ActivateKeyboardLayout(layout, 0) || GetKeyboardLayout(0) != layout))) {
        printf("%08x/error\t%lu\n", id, GetLastError());
        return;
    }
    WCHAR actual[9] = {0};
    GetKeyboardLayoutNameW(actual);
    printf("%08x/load\t%08x %ls\n", id, (unsigned)(ULONG_PTR)layout, actual);
    if (lstrcmpiW(name, actual)) return;
    if (isolated) clear_dead();
    for (unsigned k = 0; k < 256; ++k) {
        printf("%08x/key/%02x\t", id, k);
        for (unsigned m = 0; m < 6; ++m) printf("%x,", MapVirtualKeyExW(k, m, layout));
        for (unsigned prefix = 0xe000; prefix <= 0xe100; prefix += 256)
            for (unsigned m = 1; m <= 3; m += 2) printf("%x,", MapVirtualKeyExW(prefix | k, m, layout));
        for (unsigned bits = 0; bits < 4; ++bits) {
            WCHAR text[64] = {0};
            int n = GetKeyNameTextW((k | bits << 8) << 16, text, 64);
            units(text, n);
            putchar(',');
        }
        for (unsigned m = 0; m < 16; ++m) {
            type(k, m, 4, 1);
            putchar(',');
        }
        putchar('\n');
        printf("%08x/scan/%02x\t", id, k);
        for (unsigned lo = 0; lo < 256; ++lo)
            printf("%04x", (unsigned)(USHORT)VkKeyScanExW((WCHAR)(k * 256 + lo), layout));
        putchar('\n');
    }
    /* 微软 ToUnicodeEx 的第 2 位只预览。无参数不装、不切，也不清重音。 */
    if (!isolated) return;
    /* 先按死键，预览第二键再实按同一键。两次结果相同才说明预览没有动状态。 */
    for (unsigned first = 1; first < 255; ++first) for (unsigned m = 0; m < 16; ++m) {
        if (type(first, m, 4, 0) >= 0) continue;
        for (unsigned k = 0; k < 256; ++k) {
            printf("%08x/dead/%02x.%x/%02x\t", id, first, m, k);
            for (unsigned second = 0; second < 16; ++second) {
                clear_dead();
                type(first, m, 0, 0);
                type(k, second, 4, 1);
                putchar('/');
                type(k, second, 0, 1);
                putchar(',');
            }
            putchar('\n');
        }
        clear_dead();
    }
}
int main(int argc, char **argv) {
    if (argc == 1) {
        WCHAR name[9] = {0};
        if (!GetKeyboardLayoutNameW(name)) return 1;
        table((unsigned)wcstoul(name, NULL, 16), 0);
        return 0;
    }
    /* Keyboard Identifiers and Input Method Editors。另卷，保留旧的六表及无参数题的格式。
       日语另记 GetKeyboardType，由测试者注明实际接的是哪种键盘。 */
    if (argc == 2 && !strcmp(argv[1], "--isolated-iso-jis")) {
        static const unsigned ids[] = {0x411, 0x406, 0x40b, 0x414, 0x41d};
        HKL old = GetKeyboardLayout(0);
        printf("hardware\t%d %d %d\n", GetKeyboardType(0), GetKeyboardType(1), GetKeyboardType(2));
        for (unsigned i = 0; i < sizeof(ids)/sizeof(*ids); ++i) table(ids[i], 1);
        return !ActivateKeyboardLayout(old, 0);
    }
    if (argc != 2 || strcmp(argv[1], "--isolated")) {
        fputs("layouts.exe --isolated | --isolated-iso-jis\n", stderr);
        return 2;
    }
    HKL old = GetKeyboardLayout(0);
    static const unsigned ids[] = {0x409, 0x407, 0x40c, 0x40a, 0x419, 0x411};
    for (unsigned i = 0; i < sizeof(ids)/sizeof(*ids); ++i) table(ids[i], 1);
    return !ActivateKeyboardLayout(old, 0);
}
