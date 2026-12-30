/* SPDX-License-Identifier: MIT
 * 微软 Windows Commands「icacls」、ACE_HEADER、GetNamedSecurityInfoW。
 * 只读文件的 DACL。/verify 检查结构和顺序，/findsid 对照 SID，绝不改宿主权限。 */
#include "paths.h"
#include <aclapi.h>
#include <sddl.h>

static BOOL recursive, verify, keep_going;
static PSID wanted;

static BOOL principal(PSID sid)
{
    WCHAR name[256], domain[256], *str = NULL;
    DWORD n = ARRAYSIZE(name), d = ARRAYSIZE(domain);
    SID_NAME_USE type;
    if (LookupAccountSidW(NULL, sid, name, &n, domain, &d, &type))
        return (!*domain || (put(domain) && put(L"\\"))) && put(name);
    if (!ConvertSidToStringSidW(sid, &str)) return FALSE;
    BOOL ok = put(str);
    LocalFree(str);
    return ok;
}

/* 微软 File Security and Access Rights、icacls 的权限缩写。 */
static BOOL show_ace(ACCESS_ALLOWED_ACE *ace)
{
    BYTE flags = ace->Header.AceFlags;
    WCHAR mask[24];
    if (!principal(&ace->SidStart) || !put(L":")) return FALSE;
    if ((flags & INHERITED_ACE) && !put(L"(I)")) return FALSE;
    if ((flags & OBJECT_INHERIT_ACE) && !put(L"(OI)")) return FALSE;
    if ((flags & CONTAINER_INHERIT_ACE) && !put(L"(CI)")) return FALSE;
    if ((flags & INHERIT_ONLY_ACE) && !put(L"(IO)")) return FALSE;
    if ((flags & NO_PROPAGATE_INHERIT_ACE) && !put(L"(NP)")) return FALSE;
    if (ace->Header.AceType == ACCESS_DENIED_ACE_TYPE && !put(L"(DENY)")) return FALSE;
    switch (ace->Mask) {
    case FILE_ALL_ACCESS: return put(L"(F)");
    case FILE_GENERIC_READ | FILE_GENERIC_EXECUTE: return put(L"(RX)");
    case FILE_GENERIC_READ: return put(L"(R)");
    case FILE_GENERIC_WRITE: return put(L"(W)");
    case DELETE: return put(L"(D)");
    default:
        _snwprintf(mask, ARRAYSIZE(mask), L"(0x%08lx)", ace->Mask);
        return put(mask);
    }
}

static DWORD inspect(const WCHAR *path, PACL acl)
{
    if (!acl) return verify || wanted ? 0 : ERROR_NOT_SUPPORTED;
    if (!IsValidAcl(acl)) return ERROR_INVALID_ACL;
    int previous = 0;
    BOOL matched = FALSE;
    if (!verify && !wanted && !put(path)) return ERROR_WRITE_FAULT;
    for (DWORD i = 0; i < acl->AceCount; i++) {
        void *item;
        if (!GetAce(acl, i, &item)) return ERROR_INVALID_ACL;
        ACCESS_ALLOWED_ACE *ace = item;
        BYTE type = ace->Header.AceType;
        if (type != ACCESS_ALLOWED_ACE_TYPE && type != ACCESS_DENIED_ACE_TYPE) return ERROR_NOT_SUPPORTED;
        if (ace->Header.AceSize < offsetof(ACCESS_ALLOWED_ACE, SidStart) + 8 ||
            !IsValidSid(&ace->SidStart) ||
            offsetof(ACCESS_ALLOWED_ACE, SidStart) + GetLengthSid(&ace->SidStart) > ace->Header.AceSize)
            return ERROR_INVALID_ACL;
        /* 显式拒绝、显式允许、继承拒绝、继承允许。 */
        int rank = (ace->Header.AceFlags & INHERITED_ACE ? 2 : 0) + (type == ACCESS_ALLOWED_ACE_TYPE);
        if (verify && rank < previous) return ERROR_INVALID_ACL;
        previous = rank;
        if (wanted) matched |= EqualSid(wanted, &ace->SidStart);
        else if (!verify && (!put(i ? L"\r\n " : L" ") || !show_ace(ace))) return ERROR_WRITE_FAULT;
    }
    if (matched && !put(path)) return ERROR_WRITE_FAULT;
    return (matched || (!wanted && !verify)) && !put(L"\r\n") ? ERROR_WRITE_FAULT : 0;
}

static BOOL matches(const WCHAR *dir, const WCHAR *pattern, unsigned depth);

static BOOL visit(WCHAR *path, unsigned depth)
{
    DWORD attrs = GetFileAttributesW(path);
    if (attrs == INVALID_FILE_ATTRIBUTES) { report(GetLastError(), path); return FALSE; }
    if (depth > 256 || (attrs & FILE_ATTRIBUTE_REPARSE_POINT)) {
        report(ERROR_NOT_SUPPORTED, path);
        return FALSE;
    }
    PACL acl = NULL;
    PSECURITY_DESCRIPTOR sd = NULL;
    DWORD err = GetNamedSecurityInfoW(path, SE_FILE_OBJECT, DACL_SECURITY_INFORMATION,
                                      NULL, NULL, &acl, NULL, &sd);
    if (!err) err = inspect(path, acl);
    LocalFree(sd);
    if (err) report(err, path);
    BOOL ok = !err;
    if ((!ok && !keep_going) || !recursive || !(attrs & FILE_ATTRIBUTE_DIRECTORY)) return ok;
    WCHAR *pattern = join(path, L"*");
    if (!pattern) return FALSE;
    BOOL children = matches(path, pattern, depth+1);
    free(pattern);
    return ok && children;
}

/* 微软 icacls 的 name 支持末段通配符，/t 对匹配的目录再逐层查。 */
static BOOL matches(const WCHAR *dir, const WCHAR *pattern, unsigned depth)
{
    BOOL ok = TRUE, found = FALSE;
    WIN32_FIND_DATAW item;
    HANDLE h = FindFirstFileW(pattern, &item);
    if (h == INVALID_HANDLE_VALUE) {
        DWORD err = GetLastError();
        if (depth && err == ERROR_FILE_NOT_FOUND) return TRUE;
        report(err, pattern);
        return FALSE;
    }
    do {
        if (dots(item.cFileName)) continue;
        found = TRUE;
        WCHAR *child = join(dir, item.cFileName);
        if (!child || !visit(child, depth)) ok = FALSE;
        free(child);
        if (!ok && !keep_going) break;
    } while (FindNextFileW(h, &item));
    if (GetLastError() != ERROR_NO_MORE_FILES) ok = FALSE;
    FindClose(h);
    return ok && (depth || found);
}

static BOOL paths(WCHAR *pattern)
{
    if (!wcspbrk(pattern, L"*?")) return visit(pattern, 0);
    WCHAR *dir = absolute(pattern);
    if (!dir) return FALSE;
    WCHAR *slash = wcsrchr(dir, '\\');
    if (!slash) { free(dir); return FALSE; }
    slash[1] = 0;
    BOOL ok = !wcspbrk(dir, L"*?") && matches(dir, pattern, 0);
    free(dir);
    return ok;
}

int wmain(int argc, WCHAR **argv)
{
    if (argc == 2 && same(argv[1], L"/?"))
        return !put(L"icacls <path> [/verify | /findsid <name|*SID>] [/t] [/c] [/q]\r\n");
    if (argc < 2) return 1;
    const WCHAR *sid = NULL;
    for (int i = 2; i < argc; i++) {
        if (same(argv[i], L"/t")) recursive = TRUE;
        else if (same(argv[i], L"/c")) keep_going = TRUE;
        else if (same(argv[i], L"/q")) continue; /* 本来就不报逐项成功。 */
        else if (!sid && same(argv[i], L"/verify")) verify = TRUE;
        else if (!verify && !sid && same(argv[i], L"/findsid") && i+1 < argc) sid = argv[++i];
        else { report(ERROR_NOT_SUPPORTED, argv[i]); return 1; }
    }
    /* 微软 icacls 和 LookupAccountNameW。数字形式以星号开头，也能给环境里的账号名。 */
    union { SID align; BYTE data[SECURITY_MAX_SID_SIZE]; } storage;
    if (sid && *sid == '*') {
        if (!ConvertStringSidToSidW(sid+1, &wanted)) return 1;
    } else if (sid) {
        WCHAR domain[256];
        DWORD n = sizeof(storage), len = ARRAYSIZE(domain);
        SID_NAME_USE type;
        if (!*sid || !LookupAccountNameW(NULL, sid, &storage, &n, domain, &len, &type)) return 1;
        wanted = &storage;
    }
    BOOL ok = paths(argv[1]);
    if (sid && *sid == '*') LocalFree(wanted);
    return !ok;
}
