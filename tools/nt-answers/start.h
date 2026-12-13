/* SPDX-License-Identifier: MIT
 * 程序启动时拿到的东西：在进程数据块（PEB）和启动参数里逐格找已知的值，说出每一项在第几个字节、是什么样子。
 * 真 Windows 上由 start.c 的子进程叫它；底座造好启动参数以后，也用它来查（经过 single.c）。
 * 依据：文档「PEB structure」「RTL_USER_PROCESS_PARAMETERS structure」只写了两项的位置。其余各项在哪，先看了 Wine 公开源码的
 * include/winternl.h（LGPL-2.1-or-later），再由这里逐格找，用真 Windows 的回答确认。只问 64 位。 */

/* 启动时给的东西，事先都知道 */
struct start_facts {
    HANDLE input, output, error;
    const WCHAR *directory, *image, *command; /* 当前文件夹要带最后的反斜杠 */
    const WCHAR *environment; /* 一条接一条，每条以 0 结尾，最后再多一个 0 */
    const void *image_base;
    int (WINAPI *can_read)(const void *, ULONG_PTR len);
};

typedef struct { USHORT Length, MaximumLength; const WCHAR *Buffer; } USTRING;
static ULONG bytes_of(const WCHAR *s) { ULONG n = 0; while (s[n]) n++; return n * 2; }
static int equal(const void *a, const void *b, ULONG n) { const BYTE *x = a, *y = b; while (n && *x == *y) { x++; y++; n--; } return !n; }

/* 在前 len 个字节里找一个 8 字节的值，说出在哪几格 */
static void find_value(const char *question, const BYTE *block, ULONG len, const void *value)
{
    char places[4][8] = { "", "", "", "" }; ULONG at, n = 0;
    for (at = 0; at < len; at += 8) {
        if (*(void *const *)(block + at) != value || n == 4) continue;
        places[n][0] = ' '; places[n][1] = "0123456789abcdef"[at >> 8 & 15]; places[n][2] = "0123456789abcdef"[at >> 4 & 15]; places[n][3] = "0123456789abcdef"[at & 15];
        n++;
    }
    say(question, "at%s%s%s%s", places[0], places[1], places[2], places[3]);
}

static void find_string(const struct start_facts *f, const char *question, const BYTE *block, const WCHAR *text)
{
    ULONG at, len = bytes_of(text), whole = *(const ULONG *)block;
    for (at = 0x10; at < 0x100; at += 8) {
        const USTRING *s = (const USTRING *)(block + at); const BYTE *where = (const BYTE *)s->Buffer;
        if (s->Length != len || s->MaximumLength < len || !f->can_read(where, s->MaximumLength) || !equal(where, text, len)) continue;
        say(question, "at %03lx spare=%d zero_after=%d inside=%d", CODE(at), s->MaximumLength - len, s->MaximumLength > len && !s->Buffer[len / 2],
            where >= block && where + s->MaximumLength <= block + whole);
        return;
    }
    say(question, "not_found");
}

static void look_at_start(const BYTE *peb, const struct start_facts *f)
{
    const BYTE *block = *(const BYTE *const *)(peb + 0x20), *env; /* 文档「PEB structure」：ProcessParameters */
    ULONG whole = ((const ULONG *)block)[0], used = ((const ULONG *)block)[1], size = 0, at;

    find_value("start/peb_image_base", peb, 0x40, f->image_base);
    find_value("start/peb_parameters", peb, 0x40, block);
    say("start/peb_being_debugged", "%d", peb[2]);
    say("start/sizes", "allocated_covers_used=%d used_covers_all=%d readable=%d", whole >= used, used >= 0x400, f->can_read(block, whole));
    say("start/flags", "normalized=%lx", CODE(((const ULONG *)block)[2] & 1)); /* 1：里面的指针已经是真地址，不是相对开头的距离 */
    find_value("start/standard_input", block, 0x100, f->input);
    find_value("start/standard_output", block, 0x100, f->output);
    find_value("start/standard_error", block, 0x100, f->error);
    find_string(f, "start/current_directory", block, f->directory);
    say("start/current_directory_handle", "open=%d", *(HANDLE const *)(block + 0x48) != NULL); /* 位置出自 Wine 的 winternl.h，下面的 0x50 也是 */
    say("start/dll_path", "length=%x", ((const USTRING *)(block + 0x50))->Length);
    find_string(f, "start/image_path", block, f->image);
    find_string(f, "start/command_line", block, f->command);

    while (f->environment[size] || f->environment[size + 1]) size++;
    size = (size + 2) * 2; /* 连两个结尾的 0，多少字节 */
    for (at = 0x10; at < 0x100; at += 8) {
        env = *(const BYTE *const *)(block + at);
        if (f->can_read(env, size) && equal(env, f->environment, size)) break;
    }
    say("start/environment", "at %03lx same_order=%d", CODE(at), at < 0x100);
    find_value("start/environment_size", block, used < 0x440 ? used & ~7u : 0x440, (const void *)(ULONG_PTR)size);
}
