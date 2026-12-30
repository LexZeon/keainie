// SPDX-License-Identifier: MIT
// 微软 CopyFileExW、CopyFileW、CreateFileW、CreateHardLinkW，真机 q_eof.h。问覆盖后另一名字下的正文、属性和错误。
// 在一次性 NTFS 工作目录编译，无参数。只在本次新建的子目录里动文件。
#define _WIN32_WINNT 0x0601
#include <windows.h>
#include <stdio.h>
#include <string.h>

static const WCHAR src[] = L"src", dst[] = L"dst", other[] = L"other";
enum mode { shorter, empty, alias, protected_alias, hidden, readonly, system_file,
            no_write, exclusive, other_name, hidden_src, mapped, from_readonly, last };
static const char *const tags[last] = {"shorter", "empty", "alias", "hidden-alias", "hidden", "readonly",
                             "system", "no-write", "exclusive", "other-name", "hidden-src"};
/* 两个入口共用布置和读回。保留两份原题的行名，方便和旧记录对照。 */
static const char *const plain_tags[last] = {"shorter", "empty", "same", NULL, "hidden", "readonly",
                                   "system", "deny-write", "keep", "links", NULL, "mapped", "from-readonly"};

static BOOL put(const WCHAR *name, const char *bytes)
{
    HANDLE h = CreateFileW(name, GENERIC_WRITE, 0, NULL, CREATE_NEW, FILE_ATTRIBUTE_NORMAL, NULL);
    if (h == INVALID_HANDLE_VALUE) return FALSE;
    DWORD n, length = (DWORD)strlen(bytes);
    BOOL ok = WriteFile(h, bytes, length, &n, NULL) && n == length;
    return CloseHandle(h) && ok;
}

static const char *content(const WCHAR *name)
{
    HANDLE h = CreateFileW(name, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (h == INVALID_HANDLE_VALUE) return GetLastError() == ERROR_FILE_NOT_FOUND ? "-" : "open";
    char data[12];
    DWORD n;
    BOOL ok = ReadFile(h, data, sizeof(data), &n, NULL);
    if (!CloseHandle(h) || !ok) return "read";
    if (!n) return "empty";
    if (n == 3 && !memcmp(data, "new", 3)) return "new";
    if (n == 8 && !memcmp(data, "original", 8)) return "old";
    if (n == 9 && !memcmp(data, "old draft", 9)) return "old";
    return "other";
}

static BOOL clear(const WCHAR *name)
{
    if (GetFileAttributesW(name) == INVALID_FILE_ATTRIBUTES) return GetLastError() == ERROR_FILE_NOT_FOUND;
    return SetFileAttributesW(name, FILE_ATTRIBUTE_NORMAL) && DeleteFileW(name);
}

#ifdef KEAINIE_TEST
/* 微软 CopyFileW、真机 eof_section_no_view_shrink。映射错误号和系统位留给真机答。 */
static unsigned failed, count;
static BOOL check(enum mode m, BOOL ok, DWORD err, const char *from, const char *to, const char *link, DWORD attrs)
{
    BOOL succeeds = m == shorter || m == empty || m == other_name || m == from_readonly;
    if (attrs == INVALID_FILE_ATTRIBUTES || strcmp(from, m == empty ? "empty" : "new") ||
        strcmp(link, m == other_name ? "new" : "-")) return FALSE;
    if (m == system_file) return !strcmp(to, ok ? "new" : "old");
    if (!!ok != succeeds || (!ok && !err) || strcmp(to, succeeds || m == alias ? from : "old")) return FALSE;
    if (m == hidden || m == readonly)
        return err == ERROR_ACCESS_DENIED && (attrs & (m == hidden ? FILE_ATTRIBUTE_HIDDEN : FILE_ATTRIBUTE_READONLY));
    if (m == from_readonly) return attrs & FILE_ATTRIBUTE_READONLY;
    return TRUE;
}
#endif

static BOOL probe(enum mode m, BOOL plain)
{
    BOOL same = m == alias || m == protected_alias;
    if (!put(src, m == empty ? "" : "new")) return FALSE;
    if (same ? !CreateHardLinkW(dst, src, NULL) : !put(dst, plain ? "original" : "old draft")) return FALSE;
    if (m == other_name && !CreateHardLinkW(other, dst, NULL)) return FALSE;
    if (m == hidden_src && !SetFileAttributesW(src, FILE_ATTRIBUTE_HIDDEN)) return FALSE;
    if (m == from_readonly && !SetFileAttributesW(src, FILE_ATTRIBUTE_READONLY)) return FALSE;
    DWORD attr = m == hidden || m == protected_alias ? FILE_ATTRIBUTE_HIDDEN :
                 m == readonly ? FILE_ATTRIBUTE_READONLY : m == system_file ? FILE_ATTRIBUTE_SYSTEM : 0;
    if (attr && !SetFileAttributesW(dst, attr)) return FALSE;
    HANDLE held = NULL, section = NULL;
    if (m == no_write || m == mapped)
    {
        held = CreateFileW(dst, GENERIC_READ, m == mapped ? 7 : FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
        if (held == INVALID_HANDLE_VALUE) return FALSE;
        if (m == mapped)
        {
            section = CreateFileMappingW(held, NULL, PAGE_READONLY, 0, 0, NULL);
            if (!section) { CloseHandle(held); return FALSE; }
        }
    }
    SetLastError(0);
    BOOL ok = plain ? CopyFileW(src, dst, m == exclusive) :
              CopyFileExW(src, dst, NULL, NULL, NULL, m == exclusive ? COPY_FILE_FAIL_IF_EXISTS : 0);
    DWORD error = ok ? 0 : GetLastError();
    if (section && !CloseHandle(section)) return FALSE;
    if (held && !CloseHandle(held)) return FALSE;
    const char *from = content(src), *to = content(dst), *link = content(other);
    DWORD after = GetFileAttributesW(dst);
    if (plain)
    {
        printf("CT/%s ok=%d err=%lu src=%s dst=%s alias=%s attrs=%lx\n",
               plain_tags[m], ok, error, from, to, link, after);
#ifdef KEAINIE_TEST
        ++count;
        if (!check(m, ok, error, from, to, link, after)) ++failed;
#endif
    }
    else
        printf("%s ok=%d err=%lu src=%s dst=%s other=%s attr=%lu\n", tags[m], ok, error, from, to, link,
               after & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_READONLY | FILE_ATTRIBUTE_SYSTEM));
    return clear(other) && clear(dst) && clear(src);
}

int main(void)
{
    WCHAR dir[64];
    if (swprintf(dir, 64, L"copy-target-%lu-%lu", GetCurrentProcessId(), GetTickCount()) < 0 ||
        !CreateDirectoryW(dir, NULL) || !SetCurrentDirectoryW(dir)) return 2;
    BOOL ok = TRUE;
    for (enum mode m = shorter; m < last && ok; ++m)
        if (tags[m]) ok = probe(m, FALSE);
    for (enum mode m = shorter; m < last && ok; ++m)
        if (plain_tags[m]) ok = probe(m, TRUE);
    if (!SetCurrentDirectoryW(L"..") || !RemoveDirectoryW(dir)) return 3;
#ifdef KEAINIE_TEST
    printf("copy-target failed=%u/%u\n", failed, count);
    if (failed || count != 11) return 1;
#endif
    return ok ? 0 : 4;
}
