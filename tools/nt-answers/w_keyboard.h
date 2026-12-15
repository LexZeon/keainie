/* SPDX-License-Identifier: MIT
 * 键盘布局（ADR 0293；文档「GetKeyboardLayout」「GetKeyboardLayoutNameW」「GetKeyboardLayoutList」「MapVirtualKeyExW」「ToUnicodeEx」
 * 「GetKeyNameTextW」「VkKeyScanExW」「Keyboard Input Overview」的扫描码、「Virtual-Key Codes」）。真游戏（SDL3 的程序）每帧问布局，
 * 开头拿 MapVirtualKey 把每个扫描码和虚拟键对一遍、拿 ToUnicode 给键起名字；底座以前都答还没做。
 * 跑题的两台 Windows 都是英语（美国）布局，本机的底座也只有美式布局；和布局有关的只在这一种布局下比。
 * kb_layout_*：GetKeyboardLayout 这条线程、按号问自己、别的线程、没有的线程，布局的名字，列表几个、是什么；
 * kb_map<种类>_<块>：MapVirtualKeyExW 五种换法（0 虚拟键到扫描码、1 扫描码到虚拟键、2 虚拟键到字符、3 扫描码到分左右的虚拟键、
 *   4 虚拟键到带 E0 的扫描码），每块 64 个只打不是 0 的；种类 1、3 另问带 E0 的扫描码；坏的种类、坏的布局、空的布局；
 * kb_unicode_*：ToUnicodeEx 字母、数字、符号带不带 Shift、Caps Lock、Ctrl、右 Alt，回车、退格、制表、Esc、空格、F1、小键盘、
 *   松开的键、不改状态的标志、Shift 键本身、坏的虚拟键；打答几、前几个字（多打一个看后面写没写 0）；
 * kb_name_*：GetKeyNameTextW 每个扫描码（扩展的另打），bit 25（不分左右），缓冲区小的、0 的；
 * kb_vkscan：VkKeyScanExW 一串字符。
 * 第二版：名字里 0x20 以下、0x7E 以上的字打成 \uXXXX（第一版原样打，Tab 把一行拆开）；不分左右的位多问几个键；
 *   Ctrl+Shift 的几个；有消息队列的别的线程的布局。
 * window.c 在 main 前包含这个文件，probe_monitor() 以后调 probe_keyboard()。 */

static DWORD WINAPI kb_idle_thread(void *p)
{
    WaitForSingleObject((HANDLE)p, 5000);
    return 0;
}

/* 先 PeekMessage 有了消息队列再等 */
static DWORD WINAPI kb_queue_thread(void *p)
{
    MSG msg;
    PeekMessageW(&msg, NULL, 0, 0, PM_NOREMOVE);
    SetEvent(((HANDLE *)p)[1]);
    WaitForSingleObject(((HANDLE *)p)[0], 5000);
    return 0;
}

/* 打一个键的名字：0x20 以下、0x7E 以上的字打成 \uXXXX */
static void kb_print_name(const WCHAR *text, int length)
{
    int i;
    for (i = 0; i < length; i++)
        if (text[i] < 0x20 || text[i] > 0x7E) printf("\\u%04X", text[i]);
        else printf("%c", (char)text[i]);
}

static void kb_name_one(const char *key, LONG lparam)
{
    WCHAR text[64];
    int r = GetKeyNameTextW(lparam, text, 64);
    printf("Window/kb_name_%s\t%d ", key, r);
    if (r > 0) kb_print_name(text, r);
    printf("\n");
}

static void kb_unicode(const char *key, UINT vk, UINT scan, const BYTE *state, UINT flags, HKL hkl)
{
    WCHAR buf[8];
    int r, i, shown;
    for (i = 0; i < 8; i++) buf[i] = 0xA5A5;
    r = ToUnicodeEx(vk, scan, state, buf, 8, flags, hkl);
    printf("Window/kb_unicode_%s\t%d", key, r);
    shown = r > 0 ? r + 1 : 1;
    for (i = 0; i < shown && i < 8; i++) printf(" %04X", buf[i]);
    printf("\n");
}

static void probe_keyboard(void)
{
    HKL mine = GetKeyboardLayout(0), list[16], other;
    WCHAR name[KL_NAMELENGTH + 8], text[64];
    static const WCHAR scan_chars[] = L"aAzZ09!@ \r\n\t\b\x1b`~-_=+[{]};:'\",<.>/?\\|\x00e9\x4e2d";
    BYTE state[256];
    UINT i, type, block, n;
    int r;
    DWORD tid = 0;
    HANDLE stop = CreateEventW(NULL, TRUE, FALSE, NULL), th;

    printf("Window/kb_layout_this\t%08lX\n", (unsigned long)(ULONG_PTR)mine);
    printf("Window/kb_layout_by_id\t%d\n", GetKeyboardLayout(GetCurrentThreadId()) == mine);
    th = CreateThread(NULL, 0, kb_idle_thread, stop, 0, &tid);
    other = GetKeyboardLayout(tid);
    printf("Window/kb_layout_other_thread\t%d\n", other == mine);
    SetEvent(stop);
    WaitForSingleObject(th, 5000);
    CloseHandle(th);
    {
        HANDLE pair[2];
        pair[0] = stop;
        pair[1] = CreateEventW(NULL, TRUE, FALSE, NULL);
        ResetEvent(stop);
        th = CreateThread(NULL, 0, kb_queue_thread, pair, 0, &tid);
        WaitForSingleObject(pair[1], 5000);
        printf("Window/kb_layout_queue_thread\t%08lX\n", (unsigned long)(ULONG_PTR)GetKeyboardLayout(tid));
        SetEvent(stop);
        WaitForSingleObject(th, 5000);
        CloseHandle(th);
        CloseHandle(pair[1]);
    }
    CloseHandle(stop);
    printf("Window/kb_layout_bad_thread\t%08lX\n", (unsigned long)(ULONG_PTR)GetKeyboardLayout(0xFFFFFFF0));
    memset(name, 0xA5, sizeof name);
    r = GetKeyboardLayoutNameW(name);
    name[KL_NAMELENGTH + 7] = 0;
    printf("Window/kb_layout_name\t%d %ls\n", r, name);
    n = GetKeyboardLayoutList(0, NULL);
    printf("Window/kb_layout_count\t%u\n", n);
    memset(list, 0xA5, sizeof list);
    n = GetKeyboardLayoutList(16, list);
    printf("Window/kb_layout_list\t%u", n);
    for (i = 0; i < n && i < 16; i++) printf(" %08lX", (unsigned long)(ULONG_PTR)list[i]);
    printf("\n");

    for (type = 0; type <= 4; type++)
        for (block = 0; block < 4; block++) {
            printf("Window/kb_map%u_%02X\t", type, block * 64);
            for (i = block * 64; i < block * 64 + 64; i++) {
                UINT v = MapVirtualKeyExW(i, type, mine);
                if (v) printf("%02X=%X,", i, v);
            }
            printf("\n");
        }
    for (type = 1; type <= 3; type += 2)
        for (block = 0; block < 2; block++) {
            printf("Window/kb_map%u_E0%02X\t", type, block * 64);
            for (i = block * 64; i < block * 64 + 64; i++) {
                UINT v = MapVirtualKeyExW(0xE000 | i, type, mine);
                if (v) printf("%02X=%X,", i, v);
            }
            printf("\n");
        }
    printf("Window/kb_map_bad_type\t%X %X\n", MapVirtualKeyExW('A', 5, mine), MapVirtualKeyExW('A', 99, mine));
    printf("Window/kb_map_bad_layout\t%X %X\n", MapVirtualKeyExW('A', 0, (HKL)(ULONG_PTR)0x12345678),
           MapVirtualKeyExW(0x1E, 1, (HKL)(ULONG_PTR)0x12345678));
    printf("Window/kb_map_null_layout\t%X %X\n", MapVirtualKeyExW('A', 0, NULL), MapVirtualKeyExW(0x1E, 1, NULL));
    printf("Window/kb_map_plain\t%X %X %X\n", MapVirtualKeyW('A', 0), MapVirtualKeyW(0x1E, 1), MapVirtualKeyW('A', 2));

    memset(state, 0, sizeof state);
    kb_unicode("a", 'A', 0x1E, state, 0, mine);
    kb_unicode("1", '1', 0x02, state, 0, mine);
    kb_unicode("oem1", VK_OEM_1, 0x27, state, 0, mine);
    kb_unicode("oem7", VK_OEM_7, 0x28, state, 0, mine);
    kb_unicode("space", VK_SPACE, 0x39, state, 0, mine);
    kb_unicode("return", VK_RETURN, 0x1C, state, 0, mine);
    kb_unicode("back", VK_BACK, 0x0E, state, 0, mine);
    kb_unicode("tab", VK_TAB, 0x0F, state, 0, mine);
    kb_unicode("escape", VK_ESCAPE, 0x01, state, 0, mine);
    kb_unicode("f1", VK_F1, 0x3B, state, 0, mine);
    kb_unicode("shift_key", VK_SHIFT, 0x2A, state, 0, mine);
    kb_unicode("left", VK_LEFT, 0x4B, state, 0, mine);
    kb_unicode("numpad5", VK_NUMPAD5, 0x4C, state, 0, mine);
    kb_unicode("decimal", VK_DECIMAL, 0x53, state, 0, mine);
    kb_unicode("divide", VK_DIVIDE, 0x35, state, 0, mine);
    kb_unicode("multiply", VK_MULTIPLY, 0x37, state, 0, mine);
    kb_unicode("add", VK_ADD, 0x4E, state, 0, mine);
    kb_unicode("bad_vk", 0xFF, 0, state, 0, mine);
    kb_unicode("zero_vk", 0, 0x1E, state, 0, mine);
    kb_unicode("a_up", 'A', 0x1E | 0x8000, state, 0, mine);
    kb_unicode("a_flag4", 'A', 0x1E, state, 4, mine);
    kb_unicode("a_null_layout", 'A', 0x1E, state, 0, NULL);
    state[VK_SHIFT] = 0x80;
    kb_unicode("shift_a", 'A', 0x1E, state, 0, mine);
    kb_unicode("shift_1", '1', 0x02, state, 0, mine);
    kb_unicode("shift_oem1", VK_OEM_1, 0x27, state, 0, mine);
    kb_unicode("shift_oem_plus", VK_OEM_PLUS, 0x0D, state, 0, mine);
    kb_unicode("shift_space", VK_SPACE, 0x39, state, 0, mine);
    kb_unicode("shift_tab", VK_TAB, 0x0F, state, 0, mine);
    state[VK_LSHIFT] = 0x80;
    kb_unicode("shift_both_a", 'A', 0x1E, state, 0, mine);
    memset(state, 0, sizeof state);
    state[VK_LSHIFT] = 0x80;
    kb_unicode("lshift_only_a", 'A', 0x1E, state, 0, mine);
    memset(state, 0, sizeof state);
    state[VK_CAPITAL] = 0x01;
    kb_unicode("caps_a", 'A', 0x1E, state, 0, mine);
    kb_unicode("caps_1", '1', 0x02, state, 0, mine);
    state[VK_SHIFT] = 0x80;
    kb_unicode("caps_shift_a", 'A', 0x1E, state, 0, mine);
    memset(state, 0, sizeof state);
    state[VK_CONTROL] = 0x80;
    kb_unicode("ctrl_a", 'A', 0x1E, state, 0, mine);
    kb_unicode("ctrl_z", 'Z', 0x2C, state, 0, mine);
    kb_unicode("ctrl_2", '2', 0x03, state, 0, mine);
    kb_unicode("ctrl_6", '6', 0x07, state, 0, mine);
    kb_unicode("ctrl_oem4", VK_OEM_4, 0x1A, state, 0, mine);
    kb_unicode("ctrl_oem5", VK_OEM_5, 0x2B, state, 0, mine);
    kb_unicode("ctrl_oem_minus", VK_OEM_MINUS, 0x0C, state, 0, mine);
    kb_unicode("ctrl_space", VK_SPACE, 0x39, state, 0, mine);
    kb_unicode("ctrl_return", VK_RETURN, 0x1C, state, 0, mine);
    kb_unicode("ctrl_back", VK_BACK, 0x0E, state, 0, mine);
    state[VK_SHIFT] = 0x80;
    kb_unicode("ctrl_shift_2", '2', 0x03, state, 0, mine);
    kb_unicode("ctrl_shift_a", 'A', 0x1E, state, 0, mine);
    kb_unicode("ctrl_shift_6", '6', 0x07, state, 0, mine);
    kb_unicode("ctrl_shift_minus", VK_OEM_MINUS, 0x0C, state, 0, mine);
    kb_unicode("ctrl_shift_oem4", VK_OEM_4, 0x1A, state, 0, mine);
    kb_unicode("ctrl_shift_back", VK_BACK, 0x0E, state, 0, mine);
    kb_unicode("ctrl_shift_return", VK_RETURN, 0x1C, state, 0, mine);
    kb_unicode("ctrl_shift_1", '1', 0x02, state, 0, mine);
    memset(state, 0, sizeof state);
    state[VK_CONTROL] = 0x80;
    state[VK_MENU] = 0x80;
    kb_unicode("ctrl_alt_a", 'A', 0x1E, state, 0, mine);
    memset(state, 0, sizeof state);
    state[VK_MENU] = 0x80;
    kb_unicode("alt_a", 'A', 0x1E, state, 0, mine);
    memset(state, 0, sizeof state);
    state[VK_NUMLOCK] = 0x01;
    kb_unicode("numlock_numpad5", VK_NUMPAD5, 0x4C, state, 0, mine);
    kb_unicode("numlock_decimal", VK_DECIMAL, 0x53, state, 0, mine);
    memset(state, 0, sizeof state);
    memset(text, 0xA5, sizeof text);
    r = ToUnicodeEx('A', 0x1E, state, text, 0, 0, mine);
    printf("Window/kb_unicode_size0\t%d %04X\n", r, text[0]);
    r = ToUnicodeEx('A', 0x1E, state, text, 1, 0, mine);
    printf("Window/kb_unicode_size1\t%d %04X %04X\n", r, text[0], text[1]);

    for (block = 0; block < 8; block++) {
        printf("Window/kb_name_%02X\t", block * 16);
        for (i = block * 16; i < block * 16 + 16; i++) {
            r = GetKeyNameTextW((LONG)(i << 16), text, 64);
            if (r > 0) {
                printf("%02X=", i);
                kb_print_name(text, r);
                printf(";");
            }
        }
        printf("\n");
    }
    for (block = 0; block < 8; block++) {
        printf("Window/kb_name_e%02X\t", block * 16);
        for (i = block * 16; i < block * 16 + 16; i++) {
            r = GetKeyNameTextW((LONG)(i << 16 | 1 << 24), text, 64);
            if (r > 0) {
                printf("%02X=", i);
                kb_print_name(text, r);
                printf(";");
            }
        }
        printf("\n");
    }
    r = GetKeyNameTextW((LONG)(0x36 << 16 | 1 << 25), text, 64);
    printf("Window/kb_name_dont_care_rshift\t%d %ls\n", r, r > 0 ? text : L"");
    r = GetKeyNameTextW((LONG)(0x1D << 16 | 1 << 24 | 1 << 25), text, 64);
    printf("Window/kb_name_dont_care_rctrl\t%d %ls\n", r, r > 0 ? text : L"");
    kb_name_one("dont_care_lshift", 0x2A << 16 | 1 << 25);
    kb_name_one("dont_care_lctrl", 0x1D << 16 | 1 << 25);
    kb_name_one("dont_care_ralt", 0x38 << 16 | 1 << 24 | 1 << 25);
    kb_name_one("dont_care_home", 0x47 << 16 | 1 << 24 | 1 << 25);
    kb_name_one("dont_care_num_enter", 0x1C << 16 | 1 << 24 | 1 << 25);
    kb_name_one("dont_care_num_slash", 0x35 << 16 | 1 << 24 | 1 << 25);
    kb_name_one("dont_care_a", 0x1E << 16 | 1 << 25);
    kb_name_one("low_bits", 0x1E << 16 | 0xFFFF);
    kb_name_one("high_bits", (LONG)(0x1E << 16 | 0xFCu << 24));
    memset(text, 0xA5, sizeof text);
    r = GetKeyNameTextW((LONG)(0x1C << 16), text, 3);
    printf("Window/kb_name_small\t%d %04X %04X %04X\n", r, text[0], text[1], text[2]);
    memset(text, 0xA5, sizeof text);
    r = GetKeyNameTextW((LONG)(0x1C << 16), text, 0);
    printf("Window/kb_name_size0\t%d %04X\n", r, text[0]);
    memset(text, 0xA5, sizeof text);
    r = GetKeyNameTextW((LONG)(0x1E << 16), text, 1);
    printf("Window/kb_name_size1\t%d %04X %04X\n", r, text[0], text[1]);

    printf("Window/kb_vkscan\t");
    for (i = 0; scan_chars[i]; i++) printf("%04X=%04X,", scan_chars[i], (USHORT)VkKeyScanExW(scan_chars[i], mine));
    printf("%04X=%04X\n", 0, (USHORT)VkKeyScanExW(0, mine));
    printf("Window/kb_vkscan_plain\t%04X %04X\n", (USHORT)VkKeyScanW(L'a'), (USHORT)VkKeyScanW(L'A'));
}
