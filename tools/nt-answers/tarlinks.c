/* SPDX-License-Identifier: MIT
 * 系统自带的 tar.exe 解包时遇到链接：先有目标、后有目标、没有目标、指到外面、绝对的、经链接往里放、
 * 名字上已经有东西、硬链接、长目标（GNU 的 K、pax 的 linkpath）。
 * 答的是退出码、出来的是什么、读得到什么。FreeBSD tar(5)、微软「tar on Windows」。 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <winioctl.h>
#include <stddef.h>
#include <stdio.h>
#include <string.h>

typedef struct { DWORD tag; WORD size, reserved; WORD so, sl, po, pl; union { struct { DWORD flags; WCHAR s[1]; } link; WCHAR mount[1]; } u; } raw_t;
static HANDLE out;
static char block[512];
static DWORD wrote;

static void put(const void *data, unsigned size)
{
    static const char zeros[512];
    WriteFile(out, data, size, &wrote, NULL);
    if (size % 512) WriteFile(out, zeros, 512 - size % 512, &wrote, NULL);
}
static void item(char type, const char *name, const char *link, const char *body)
{
    unsigned sum = 0, size = body ? (unsigned)strlen(body) + (type == 'K') : 0;
    memset(block, 0, 512);
    strncpy(block, name, 100); strcpy(block + 100, type == '5' ? "0000755" : "0000644");
    strcpy(block + 108, "0000000"); strcpy(block + 116, "0000000");
    sprintf(block + 124, "%011o", size); strcpy(block + 136, "14000000000");
    memset(block + 148, ' ', 8); block[156] = type;
    if (link) strncpy(block + 157, link, 100);
    memcpy(block + 257, "ustar\00000", 8);
    for (int i = 0; i < 512; i++) sum += (BYTE)block[i];
    sprintf(block + 148, "%06o", sum); block[155] = ' ';
    put(block, 512);
    if (size) put(body, size);
}
static void start(void) { out = CreateFileW(L"t.tar", GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL); }
static int extract(const WCHAR *more)
{
    PROCESS_INFORMATION process;
    WCHAR line[200] = L"tar -xf ..\\t.tar";
    SECURITY_ATTRIBUTES inherit = { sizeof(inherit), NULL, TRUE };
    HANDLE quiet = CreateFileW(L"said.txt", GENERIC_WRITE, 3, &inherit, CREATE_ALWAYS, 0, NULL);
    STARTUPINFOW info = { sizeof(info) };
    DWORD code = 999;
    if (out) { memset(block, 0, 512); put(block, 512); put(block, 512); CloseHandle(out); out = NULL; }
    info.dwFlags = STARTF_USESTDHANDLES; info.hStdOutput = info.hStdError = quiet;
    wcscat(line, more);
    CreateDirectoryW(L"x", NULL);
    if (CreateProcessW(NULL, line, NULL, NULL, TRUE, 0, NULL, L"x", &info, &process)) {
        WaitForSingleObject(process.hProcess, 60000); GetExitCodeProcess(process.hProcess, &code);
        CloseHandle(process.hThread); CloseHandle(process.hProcess);
    }
    CloseHandle(quiet);
    return (int)code;
}
/* 一样东西是什么：不在、文件夹、文件，或者哪种链接指着哪；再是照它读得到什么 */
static const char *is(const char *name)
{
    static char text[6][600]; static int turn;
    char *to = text[turn++ % 6], path[300], body[40] = "";
    WIN32_FIND_DATAA found;
    BYTE data[4096]; DWORD got = 0;
    HANDLE file;
    sprintf(path, "x\\%s", name);
    file = FindFirstFileA(path, &found);
    if (file == INVALID_HANDLE_VALUE) { sprintf(to, "%s=no", name); return to; }
    FindClose(file);
    int n = sprintf(to, "%s=%s", name, found.dwFileAttributes & 16 ? "folder" : "file");
    if (found.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT) {
        file = CreateFileA(path, 0, 7, NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT, NULL);
        if (DeviceIoControl(file, FSCTL_GET_REPARSE_POINT, NULL, 0, data, sizeof(data), &got, NULL)) {
            raw_t *raw = (raw_t *)data;
            WCHAR *names = raw->tag == IO_REPARSE_TAG_SYMLINK ? raw->u.link.s : raw->u.mount, sub[300] = {0}, cwd[300], *at;
            memcpy(sub, (BYTE *)names + raw->so, raw->sl < 598 ? raw->sl : 598);
            GetCurrentDirectoryW(300, cwd);
            n += sprintf(to + n, ":%lx:%lu:", raw->tag, raw->tag == IO_REPARSE_TAG_SYMLINK ? raw->u.link.flags : 9);
            if ((at = wcsstr(sub, cwd))) n += sprintf(to + n, "%.*S<here>%S", (int)(at - sub), sub, at + wcslen(cwd));
            else n += sprintf(to + n, "%S", sub);
        }
        CloseHandle(file);
    }
    file = CreateFileA(path, GENERIC_READ, 7, NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, NULL);
    if (file == INVALID_HANDLE_VALUE) sprintf(to + n, "->%lu", GetLastError());
    else {
        BY_HANDLE_FILE_INFORMATION info;
        GetFileInformationByHandle(file, &info);
        if (!(info.dwFileAttributes & 16)) { ReadFile(file, body, 30, &got, NULL); sprintf(to + n, "->\"%s\" links=%lu", body, info.nNumberOfLinks); }
        CloseHandle(file);
    }
    return to;
}
static void write_file(const char *name, const char *body)
{
    HANDLE file = CreateFileA(name, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    WriteFile(file, body, (DWORD)strlen(body), &wrote, NULL); CloseHandle(file);
}
static char *read_out(const char *name)
{
    static char body[60]; DWORD got = 0;
    HANDLE file = CreateFileA(name, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (file == INVALID_HANDLE_VALUE) return "no";
    ReadFile(file, body, 50, &got, NULL); body[got] = 0; CloseHandle(file);
    return body;
}
/* 只删这道题自己的工作文件夹；链接只删自己，不进去 */
static void wipe(const char *folder)
{
    char mask[600], path[600]; WIN32_FIND_DATAA found; HANDLE all;
    sprintf(mask, "%s\\*", folder);
    if ((all = FindFirstFileA(mask, &found)) == INVALID_HANDLE_VALUE) return;
    do {
        if (!strcmp(found.cFileName, ".") || !strcmp(found.cFileName, "..")) continue;
        sprintf(path, "%s\\%s", folder, found.cFileName);
        if (!(found.dwFileAttributes & 16)) DeleteFileA(path);
        else { if (!(found.dwFileAttributes & 1024)) wipe(path); RemoveDirectoryA(path); }
    } while (FindNextFileA(all, &found));
    FindClose(all);
}

int main(void)
{
    static char deep[400];
    int code;
    CreateDirectoryW(L"tarlinks_work", NULL);
    if (!SetCurrentDirectoryW(L"tarlinks_work")) return 1;
    wipe(".");
    write_file("outside.txt", "outside"); CreateDirectoryW(L"away", NULL); write_file("away\\kept.txt", "kept");

    start(); item('0', "a.txt", NULL, "one"); item('5', "d/", NULL, NULL); item('0', "d/in.txt", NULL, "in");
    item('2', "l", "a.txt", NULL); item('2', "ld", "d", NULL); item('2', "d/up", "../a.txt", NULL); item('2', "lds", "d/", NULL);
    code = extract(L""); printf("Tarlinks/after\t%d %s %s %s %s\n", code, is("l"), is("ld"), is("d/up"), is("lds"));
    printf("Tarlinks/after_through\t%s\n", is("ld/in.txt")); wipe("x");

    start(); item('2', "l", "a.txt", NULL); item('2', "ld", "d", NULL); item('2', "lds", "d/", NULL);
    item('0', "a.txt", NULL, "one"); item('5', "d/", NULL, NULL); item('0', "d/in.txt", NULL, "in");
    code = extract(L""); printf("Tarlinks/before\t%d %s %s %s\n", code, is("l"), is("ld"), is("lds")); wipe("x");

    start(); item('2', "none", "nope", NULL); item('2', "none2", "sub/nope", NULL); item('0', "last", NULL, "last");
    code = extract(L""); printf("Tarlinks/missing\t%d %s %s %s\n", code, is("none"), is("none2"), is("last")); wipe("x");

    start(); item('2', "out", "../outside.txt", NULL); item('2', "outd", "../away", NULL); item('2', "root", "/nowhere/x", NULL);
    item('2', "drive", "C:/nowhere/x", NULL); item('2', "far", "../../../../../../../../../../../../../../nowhere", NULL); item('0', "last", NULL, "last");
    code = extract(L""); printf("Tarlinks/outside\t%d %s %s %s %s\n", code, is("out"), is("outd"), is("root"), is("last"));
    printf("Tarlinks/outside_more\t%s %s\n", is("drive"), is("far")); wipe("x");

    start(); item('2', "outd", "../away", NULL); item('0', "outd/kept.txt", NULL, "changed"); item('0', "outd/new.txt", NULL, "new"); item('0', "last", NULL, "last");
    code = extract(L""); printf("Tarlinks/through\t%d %s %s %s", code, is("outd"), is("outd/new.txt"), is("last"));
    printf(" kept=%s", read_out("away\\kept.txt")); printf(" new=%s\n", read_out("away\\new.txt")); wipe("x"); DeleteFileW(L"away\\new.txt"); write_file("away\\kept.txt", "kept");

    start(); item('5', "d/", NULL, NULL); item('2', "ld", "d", NULL); item('0', "ld/new.txt", NULL, "new"); item('0', "last", NULL, "last");
    code = extract(L""); printf("Tarlinks/through_inside\t%d %s %s %s %s\n", code, is("ld"), is("ld/new.txt"), is("d/new.txt"), is("last")); wipe("x");

    start(); item('2', "same", "../outside.txt", NULL); item('0', "same", NULL, "second");
    code = extract(L""); printf("Tarlinks/file_over_link\t%d %s", code, is("same")); printf(" outside=%s\n", read_out("outside.txt")); wipe("x"); write_file("outside.txt", "outside");

    CreateDirectoryW(L"x", NULL); write_file("x\\was.txt", "was"); CreateDirectoryW(L"x\\empty", NULL); CreateDirectoryW(L"x\\full", NULL); write_file("x\\full\\kept.txt", "kept");
    start(); item('0', "a.txt", NULL, "one"); item('2', "was.txt", "a.txt", NULL); item('2', "empty", "a.txt", NULL); item('2', "full", "a.txt", NULL); item('0', "last", NULL, "last");
    code = extract(L""); printf("Tarlinks/over\t%d %s %s %s %s %s\n", code, is("was.txt"), is("empty"), is("full"), is("full/kept.txt"), is("last"));
    code = extract(L""); printf("Tarlinks/again\t%d %s %s %s\n", code, is("was.txt"), is("a.txt"), is("last")); wipe("x");

    start(); item('0', "a.txt", NULL, "one"); item('1', "h", "a.txt", NULL); item('1', "hn", "nope", NULL); item('1', "ho", "../outside.txt", NULL); item('0', "last", NULL, "last");
    code = extract(L""); printf("Tarlinks/hard\t%d %s %s %s %s\n", code, is("h"), is("hn"), is("ho"), is("last"));
    printf("Tarlinks/hard_outside\t%s\n", read_out("outside.txt")); wipe("x");

    start(); item('0', "a.txt", NULL, "one"); item('1', "h", "./a.txt", NULL); item('5', "d/", NULL, NULL); item('1', "hd", "d", NULL); item('1', "a.txt", "a.txt", NULL);
    code = extract(L""); printf("Tarlinks/hard_more\t%d %s %s %s\n", code, is("h"), is("hd"), is("a.txt")); wipe("x");

    start(); item('0', "a.txt", NULL, "one"); item('2', "l", "a.txt", NULL); item('1', "hl", "l", NULL);
    code = extract(L""); printf("Tarlinks/hard_to_link\t%d %s %s\n", code, is("hl"), is("a.txt")); wipe("x");

    /* 一百多字节的目标 */
    for (int i = 0; i < 12; i++) strcat(deep, "long-folder/");
    strcat(deep, "end.txt");
    { char line[500]; int size = (int)strlen(deep) + 14; sprintf(line, "%d linkpath=%s\n", size, deep);
      start(); item('K', "././@LongLink", NULL, deep); item('2', "gnu", "long-folder", NULL); item('x', "PaxHeader", NULL, line); item('2', "pax", "long-folder", NULL); }
    code = extract(L""); printf("Tarlinks/long\t%d %s %s\n", code, is("gnu"), is("pax")); wipe("x");

    start(); item('2', "utf", "\xe4\xb8\xad.txt", NULL); item('2', "empty", "", NULL); item('0', "last", NULL, "last");
    code = extract(L""); printf("Tarlinks/odd\t%d utf=%d %s %s\n", code, GetFileAttributesW(L"x\\utf") != INVALID_FILE_ATTRIBUTES, is("empty"), is("last")); wipe("x");

    SetCurrentDirectoryW(L".."); wipe("tarlinks_work"); RemoveDirectoryW(L"tarlinks_work");
    return 0;
}
