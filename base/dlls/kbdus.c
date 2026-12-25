/* SPDX-License-Identifier: MIT
 * KBDUS.DLL：英语（美国）键盘布局。有的程序不问系统，自己把这个 dll 载进来读里头的表（GTK 3、GTK 4 全家：把按键换成快捷键），
 * 没有它，Ctrl+C、Ctrl+V 这些快捷键一个都不灵。中文布局（00000804、00000404、00000c04）用的也是它。
 *
 * 程序怎么找到它：`HKLM\SYSTEM\CurrentControlSet\Control\Keyboard Layouts\<布局名字>` 的「Layout File」，
 * 在 system32 里；登记项由 kbdus.rgs 带着（底座照 dll 自带的脚本登记，ADR 0262）。
 * 导出 KbdLayerDescriptor，答一张表的地址。表的样子照 Wine 的 include/kbd.h（查接口）写的自己的声明；
 * 里头的数照真 Windows 的答案（tools/nt-answers/q_kbdus.c，371 行），和 base/crates/nt/src/layout.rs 是同一个布局，改一处要改两处。
 */
#define WIN32_LEAN_AND_MEAN
#include <windows.h>

/* 32 位的这份，表里的指针也占 8 个字节，高的 4 个是 0（真 Windows 的 SysWOW64 里那份就是这样，GTK 3、GTK 4 的 32 位程序在 64 位
 * Windows 上照这个读）：指针和紧跟着它的都从 8 的倍数起 */
#define WIDE __attribute__((aligned(8)))
struct bit { BYTE vk, bits; };
struct modifiers { const struct bit *bits WIDE; WORD most WIDE; BYTE number[4]; };
struct wchar_table { const void *rows WIDE; BYTE columns WIDE, size; };
struct key_text { BYTE scan; const WCHAR *text WIDE; };
struct scan_key { BYTE scan; USHORT vk; };
struct layer {
    const struct modifiers *modifiers WIDE;
    const struct wchar_table *tables WIDE;
    const void *dead_keys WIDE;
    const struct key_text *names WIDE, *names_extended WIDE;
    WCHAR *const *names_dead WIDE;
    const USHORT *scans WIDE;
    BYTE scan_count WIDE;
    const struct scan_key *e0 WIDE, *e1 WIDE;
    DWORD flags WIDE;
    BYTE ligature_most, ligature_size;
    const void *ligatures WIDE;
    DWORD type WIDE, subtype;
};
C_ASSERT(sizeof(struct layer) == 104 && FIELD_OFFSET(struct layer, flags) == 80 && FIELD_OFFSET(struct layer, type) == 96);
C_ASSERT(sizeof(struct key_text) == 16 && sizeof(struct wchar_table) == 16 && FIELD_OFFSET(struct modifiers, most) == 8);

#define NONE 0xf000 /* 这一列没有字 */

/* 哪几个键是修饰键、各占哪一位；三个都不按、Shift、Ctrl、两个一起，各看第几列。Alt 不在里头：带 Alt 的没有字 */
static const struct bit bits[] = {{VK_SHIFT, 1}, {VK_CONTROL, 2}, {VK_MENU, 4}, {0, 0}};
static const struct modifiers modifiers = {bits, 3, {0, 1, 2, 3}};

/* 每行：虚拟键、标志（1 是 Caps Lock 也算 Shift）、各列的字 */
static const struct { BYTE vk, attributes; WCHAR text[2]; } two[] = {
    {VK_OEM_3, 0, {'`', '~'}}, {'1', 0, {'1', '!'}}, {'3', 0, {'3', '#'}}, {'4', 0, {'4', '$'}}, {'5', 0, {'5', '%'}},
    {'7', 0, {'7', '&'}}, {'8', 0, {'8', '*'}}, {'9', 0, {'9', '('}}, {'0', 0, {'0', ')'}}, {VK_OEM_PLUS, 0, {'=', '+'}},
#define LETTER(c) {c, 1, {c + 32, c}}
    LETTER('Q'), LETTER('W'), LETTER('E'), LETTER('R'), LETTER('T'), LETTER('Y'), LETTER('U'), LETTER('I'), LETTER('O'),
    LETTER('P'), LETTER('A'), LETTER('S'), LETTER('D'), LETTER('F'), LETTER('G'), LETTER('H'), LETTER('J'), LETTER('K'),
    LETTER('L'), LETTER('Z'), LETTER('X'), LETTER('C'), LETTER('V'), LETTER('B'), LETTER('N'), LETTER('M'),
    {VK_OEM_1, 0, {';', ':'}}, {VK_OEM_7, 0, {'\'', '"'}}, {VK_OEM_COMMA, 0, {',', '<'}}, {VK_OEM_PERIOD, 0, {'.', '>'}},
    {VK_OEM_2, 0, {'/', '?'}}, {VK_DECIMAL, 0, {'.', '.'}}, {VK_TAB, 0, {'\t', '\t'}}, {VK_ADD, 0, {'+', '+'}},
    {VK_DIVIDE, 0, {'/', '/'}}, {VK_MULTIPLY, 0, {'*', '*'}}, {VK_SUBTRACT, 0, {'-', '-'}}, {0, 0, {0, 0}},
};
static const struct { BYTE vk, attributes; WCHAR text[3]; } three[] = {
    {VK_OEM_4, 0, {'[', '{', 0x1b}}, {VK_OEM_6, 0, {']', '}', 0x1d}}, {VK_OEM_5, 0, {'\\', '|', 0x1c}},
    {VK_OEM_102, 0, {'\\', '|', 0x1c}}, {VK_BACK, 0, {'\b', '\b', 0x7f}}, {VK_ESCAPE, 0, {0x1b, 0x1b, 0x1b}},
    {VK_RETURN, 0, {'\r', '\r', '\n'}}, {VK_SPACE, 0, {' ', ' ', ' '}}, {VK_CANCEL, 0, {3, 3, 3}}, {0, 0, {0, 0, 0}},
};
static const struct { BYTE vk, attributes; WCHAR text[4]; } four[] = {
    {'2', 0, {'2', '@', NONE, 0}}, {'6', 0, {'6', '^', NONE, 0x1e}}, {VK_OEM_MINUS, 0, {'-', '_', NONE, 0x1f}},
    {0, 0, {0, 0, 0, 0}},
};
static const struct { BYTE vk, attributes; WCHAR text[1]; } one[] = {
    {VK_NUMPAD0, 0, {'0'}}, {VK_NUMPAD1, 0, {'1'}}, {VK_NUMPAD2, 0, {'2'}}, {VK_NUMPAD3, 0, {'3'}}, {VK_NUMPAD4, 0, {'4'}},
    {VK_NUMPAD5, 0, {'5'}}, {VK_NUMPAD6, 0, {'6'}}, {VK_NUMPAD7, 0, {'7'}}, {VK_NUMPAD8, 0, {'8'}}, {VK_NUMPAD9, 0, {'9'}},
    {0, 0, {0}},
};
/* 小键盘放最后：按字找键的从头找，先找着上面那排 */
static const struct wchar_table tables[] = {
    {three, 3, sizeof *three}, {four, 4, sizeof *four}, {two, 2, sizeof *two}, {one, 1, sizeof *one}, {NULL, 0, 0},
};

/* 扫描码换虚拟键。高字节：1 扩展键，2 换得出好几个，4 特别处理，8 小键盘（Num Lock 开着换成数字） */
#define EXT 0x100
#define MULTI 0x200
#define SPECIAL 0x400
#define PAD (0x800 | SPECIAL)
#define NO 0xff
static const USHORT scans[0x7f] = {
    NO, VK_ESCAPE, '1', '2', '3', '4', '5', '6', '7', '8', '9', '0', VK_OEM_MINUS, VK_OEM_PLUS, VK_BACK, VK_TAB,
    'Q', 'W', 'E', 'R', 'T', 'Y', 'U', 'I', 'O', 'P', VK_OEM_4, VK_OEM_6, VK_RETURN, VK_LCONTROL, 'A', 'S',
    'D', 'F', 'G', 'H', 'J', 'K', 'L', VK_OEM_1, VK_OEM_7, VK_OEM_3, VK_LSHIFT, VK_OEM_5, 'Z', 'X', 'C', 'V',
    'B', 'N', 'M', VK_OEM_COMMA, VK_OEM_PERIOD, VK_OEM_2, VK_RSHIFT | EXT, VK_MULTIPLY | MULTI,
    VK_LMENU, VK_SPACE, VK_CAPITAL, VK_F1, VK_F2, VK_F3, VK_F4, VK_F5,
    VK_F6, VK_F7, VK_F8, VK_F9, VK_F10, VK_NUMLOCK | EXT | MULTI, VK_SCROLL | MULTI, VK_HOME | PAD,
    VK_UP | PAD, VK_PRIOR | PAD, VK_SUBTRACT, VK_LEFT | PAD, VK_CLEAR | PAD, VK_RIGHT | PAD, VK_ADD, VK_END | PAD,
    VK_DOWN | PAD, VK_NEXT | PAD, VK_INSERT | PAD, VK_DELETE | PAD, VK_SNAPSHOT, NO, VK_OEM_102, VK_F11,
    VK_F12, VK_CLEAR, 0xee, 0xf1, 0xea, 0xf9, 0xf5, 0xf3, NO, NO, 0xfb, VK_HELP, VK_F13, VK_F14, VK_F15, VK_F16,
    VK_F17, VK_F18, VK_F19, VK_F20, VK_F21, VK_F22, VK_F23, 0xed, NO, 0xe9, NO, 0xc1, NO, NO, VK_F24, NO,
    NO, NO, NO, 0xeb, VK_TAB, NO, 0xc2,
};
static const struct scan_key e0[] = {
    {0x10, VK_MEDIA_PREV_TRACK | EXT}, {0x19, VK_MEDIA_NEXT_TRACK | EXT}, {0x1d, VK_RCONTROL | EXT},
    {0x20, VK_VOLUME_MUTE | EXT}, {0x21, VK_LAUNCH_APP2 | EXT}, {0x22, VK_MEDIA_PLAY_PAUSE | EXT},
    {0x24, VK_MEDIA_STOP | EXT}, {0x2e, VK_VOLUME_DOWN | EXT}, {0x30, VK_VOLUME_UP | EXT}, {0x32, VK_BROWSER_HOME | EXT},
    {0x35, VK_DIVIDE | EXT}, {0x37, VK_SNAPSHOT | EXT}, {0x38, VK_RMENU | EXT}, {0x47, VK_HOME | EXT}, {0x48, VK_UP | EXT},
    {0x49, VK_PRIOR | EXT}, {0x4b, VK_LEFT | EXT}, {0x4d, VK_RIGHT | EXT}, {0x4f, VK_END | EXT}, {0x50, VK_DOWN | EXT},
    {0x51, VK_NEXT | EXT}, {0x52, VK_INSERT | EXT}, {0x53, VK_DELETE | EXT}, {0x5b, VK_LWIN | EXT}, {0x5c, VK_RWIN | EXT},
    {0x5d, VK_APPS | EXT}, {0x5f, VK_SLEEP | EXT}, {0x65, VK_BROWSER_SEARCH | EXT}, {0x66, VK_BROWSER_FAVORITES | EXT},
    {0x67, VK_BROWSER_REFRESH | EXT}, {0x68, VK_BROWSER_STOP | EXT}, {0x69, VK_BROWSER_FORWARD | EXT},
    {0x6a, VK_BROWSER_BACK | EXT}, {0x6b, VK_LAUNCH_APP1 | EXT}, {0x6c, VK_LAUNCH_MAIL | EXT},
    {0x6d, VK_LAUNCH_MEDIA_SELECT | EXT}, {0x1c, VK_RETURN | EXT}, {0x46, VK_CANCEL | EXT}, {0, 0},
};
static const struct scan_key e1[] = {{0x1d, VK_PAUSE}, {0, 0}};

/* 键的名字（和 GetKeyNameText 答的一样） */
static const struct key_text names[] = {
    {0x01, L"Esc"}, {0x0e, L"Backspace"}, {0x0f, L"Tab"}, {0x1c, L"Enter"}, {0x1d, L"Ctrl"}, {0x2a, L"Shift"},
    {0x36, L"Right Shift"}, {0x37, L"Num *"}, {0x38, L"Alt"}, {0x39, L"Space"}, {0x3a, L"Caps Lock"}, {0x3b, L"F1"},
    {0x3c, L"F2"}, {0x3d, L"F3"}, {0x3e, L"F4"}, {0x3f, L"F5"}, {0x40, L"F6"}, {0x41, L"F7"}, {0x42, L"F8"}, {0x43, L"F9"},
    {0x44, L"F10"}, {0x45, L"Pause"}, {0x46, L"Scroll Lock"}, {0x47, L"Num 7"}, {0x48, L"Num 8"}, {0x49, L"Num 9"},
    {0x4a, L"Num -"}, {0x4b, L"Num 4"}, {0x4c, L"Num 5"}, {0x4d, L"Num 6"}, {0x4e, L"Num +"}, {0x4f, L"Num 1"},
    {0x50, L"Num 2"}, {0x51, L"Num 3"}, {0x52, L"Num 0"}, {0x53, L"Num Del"}, {0x54, L"Sys Req"}, {0x57, L"F11"},
    {0x58, L"F12"}, {0x7c, L"F13"}, {0x7d, L"F14"}, {0x7e, L"F15"}, {0x7f, L"F16"}, {0x80, L"F17"}, {0x81, L"F18"},
    {0x82, L"F19"}, {0x83, L"F20"}, {0x84, L"F21"}, {0x85, L"F22"}, {0x86, L"F23"}, {0x87, L"F24"}, {0, NULL},
};
static const struct key_text names_extended[] = {
    {0x1c, L"Num Enter"}, {0x1d, L"Right Ctrl"}, {0x35, L"Num /"}, {0x37, L"Prnt Scrn"}, {0x38, L"Right Alt"},
    {0x45, L"Num Lock"}, {0x46, L"Break"}, {0x47, L"Home"}, {0x48, L"Up"}, {0x49, L"Page Up"}, {0x4b, L"Left"},
    {0x4d, L"Right"}, {0x4f, L"End"}, {0x50, L"Down"}, {0x51, L"Page Down"}, {0x52, L"Insert"}, {0x53, L"Delete"},
    {0x54, L"<00>"}, {0x56, L"Help"}, {0x5b, L"Left Windows"}, {0x5c, L"Right Windows"}, {0x5d, L"Application"}, {0, NULL},
};

static const struct layer layer = {
    .modifiers = &modifiers, .tables = tables, .names = names, .names_extended = names_extended,
    .scans = scans, .scan_count = sizeof scans / sizeof *scans, .e0 = e0, .e1 = e1,
    .flags = 1 << 16, /* 高 16 位是版本 */
};

/* 答的地址也是 8 个字节 */
__declspec(dllexport) UINT64 KbdLayerDescriptor(void);
UINT64 KbdLayerDescriptor(void) { return (ULONG_PTR)&layer; }
