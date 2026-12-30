// SPDX-License-Identifier: MIT
// 文档「IFileOperation::DeleteItem」「IFileOperationProgressSink::PreDeleteItem / PostDeleteItem」「SHFileOperationW」。
// 一批里前后各夹一个普通文件，中间换着放：普通、被占着、只读、排好队以后不见了、空文件夹、有东西的文件夹、里面有个被占着的文件夹、
// 两层的（里面有只读的）、里面有个链接指着别的文件夹（那边的东西要还在，记成 keep）。
// 放进回收站（bin）和永久删除（gone）各问一遍，再问老接口（old）。记下每个回调的旗子和结果、整批怎么答、还剩什么。
// 只动自己新建的夹子。
#define COBJMACROS
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <shlobj.h>
#include <stdio.h>
static WCHAR root[MAX_PATH];
static LONG refs = 1;
static const char *tail(IShellItem *item)
{
    static char out[4][64]; static int turn; char *s = out[turn++ & 3]; WCHAR *path; strcpy(s, "-");
    if (item && SUCCEEDED(IShellItem_GetDisplayName(item, SIGDN_FILESYSPATH, &path))) {
        size_t n = lstrlenW(root);
        if (!_wcsnicmp(path, root, n)) snprintf(s, 64, "%ls", path + n + 1); else strcpy(s, "外头");
        CoTaskMemFree(path);
    }
    return s;
}
typedef IFileOperationProgressSink Sink;
static HRESULT WINAPI query(Sink *self, REFIID iid, void **out)
{
    *out = NULL;
    if (!IsEqualIID(iid, &IID_IUnknown) && !IsEqualIID(iid, &IID_IFileOperationProgressSink)) return E_NOINTERFACE;
    *out = self; InterlockedIncrement(&refs); return S_OK;
}
static ULONG WINAPI retain(Sink *self) { return InterlockedIncrement(&refs); }
static ULONG WINAPI release(Sink *self) { return InterlockedDecrement(&refs); }
static HRESULT WINAPI finish(Sink *self, HRESULT hr) { printf(" finish/%lx", (DWORD)hr); return S_OK; }
static HRESULT WINAPI before(Sink *self, DWORD flags, IShellItem *item) { printf(" pre:%s/%lx", tail(item), flags); return S_OK; }
static HRESULT WINAPI after(Sink *self, DWORD flags, IShellItem *item, HRESULT hr, IShellItem *made)
{ printf(" post:%s/%lx/%lx/%d", tail(item), flags, (DWORD)hr, !!made); return S_OK; }
static HRESULT WINAPI noop(Sink *self) { return S_OK; }
static HRESULT WINAPI progress(Sink *self, UINT total, UINT done) { return S_OK; }
static HRESULT WINAPI rename_pre(Sink *s, DWORD f, IShellItem *i, LPCWSTR n) { return S_OK; }
static HRESULT WINAPI rename_post(Sink *s, DWORD f, IShellItem *i, LPCWSTR n, HRESULT hr, IShellItem *r) { return S_OK; }
static HRESULT WINAPI move_pre(Sink *s, DWORD f, IShellItem *i, IShellItem *d, LPCWSTR n) { return S_OK; }
static HRESULT WINAPI move_post(Sink *s, DWORD f, IShellItem *i, IShellItem *d, LPCWSTR n, HRESULT hr, IShellItem *r) { return S_OK; }
static HRESULT WINAPI new_post(Sink *s, DWORD f, IShellItem *d, LPCWSTR n, LPCWSTR t, DWORD a, HRESULT hr, IShellItem *r) { return S_OK; }
static IFileOperationProgressSinkVtbl table = {query, retain, release, noop, finish, rename_pre, rename_post, move_pre, move_post,
    move_pre, move_post, before, after, rename_pre, new_post, progress, noop, noop, noop};
static Sink sink = {&table};
static WCHAR *at(const WCHAR *leaf) { static WCHAR out[8][MAX_PATH]; static int turn; WCHAR *s = out[turn++ & 7]; swprintf(s, MAX_PATH, L"%ls\\%ls", root, leaf); return s; }
static void put(const WCHAR *leaf, DWORD attributes) { HANDLE h = CreateFileW(at(leaf), GENERIC_WRITE, 0, 0, CREATE_NEW, attributes, 0); if (h != INVALID_HANDLE_VALUE) CloseHandle(h); }
static HANDLE hold(const WCHAR *leaf) { return CreateFileW(at(leaf), GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, 0, 0); }
static int there(const WCHAR *leaf) { return GetFileAttributesW(at(leaf)) != INVALID_FILE_ATTRIBUTES; }
static void one(const char *kind, int how, DWORD flags)
{
    static int turn; WCHAR base[MAX_PATH]; GetCurrentDirectoryW(MAX_PATH, base); HANDLE held = INVALID_HANDLE_VALUE;
    swprintf(root, MAX_PATH, L"%ls\\ds%d-%d", base, (int)sizeof(void *) * 8, ++turn); CreateDirectoryW(root, 0);
    put(L"a", 0); put(L"c", 0);
    if (!strcmp(kind, "readonly")) put(L"b", FILE_ATTRIBUTE_READONLY); else if (kind[0] != 'd') put(L"b", 0);
    if (kind[0] == 'd') { CreateDirectoryW(at(L"b"), 0); if (strcmp(kind, "dir-empty")) { put(L"b\\1", 0); put(L"b\\2", 0); put(L"b\\3", 0); } }
    if (!strcmp(kind, "busy")) held = hold(L"b");
    if (!strcmp(kind, "dir-busy")) held = hold(L"b\\2");
    if (!strcmp(kind, "dir-deep")) { CreateDirectoryW(at(L"b\\s"), 0); put(L"b\\s\\4", FILE_ATTRIBUTE_READONLY); put(L"b\\s\\5", 0); SetFileAttributesW(at(L"b\\2"), FILE_ATTRIBUTE_READONLY); }
    CreateDirectoryW(at(L"keep"), 0); put(L"keep\\k", 0);
    if (!strcmp(kind, "dir-link") && !CreateSymbolicLinkW(at(L"b\\2l"), at(L"keep"), SYMBOLIC_LINK_FLAG_DIRECTORY | SYMBOLIC_LINK_FLAG_ALLOW_UNPRIVILEGED_CREATE)) printf("没有链接 ");
    printf("DelSink/%s%s/%s\t", how == 2 ? "old-" : "", flags & FOF_ALLOWUNDO ? "bin" : "gone", kind);
    if (how == 2) {
        WCHAR names[3 * MAX_PATH + 1] = {0}, *next = names; SHFILEOPSTRUCTW op = {.wFunc = FO_DELETE, .pFrom = names, .fFlags = (FILEOP_FLAGS)flags};
        for (int i = 0; i < 3; i++) { lstrcpyW(next, at(i == 0 ? L"a" : i == 1 ? L"b" : L"c")); next += lstrlenW(next) + 1; }
        if (!strcmp(kind, "missing")) DeleteFileW(at(L"b"));
        int result = SHFileOperationW(&op); printf("%x aborted=%d", result, !!op.fAnyOperationsAborted);
    } else {
        IFileOperation *op; DWORD cookie; BOOL aborted = -1; CoCreateInstance(&CLSID_FileOperation, 0, CLSCTX_INPROC_SERVER, &IID_IFileOperation, (void **)&op);
        IFileOperation_SetOperationFlags(op, flags); IFileOperation_Advise(op, &sink, &cookie);
        for (int i = 0; i < 3; i++) { IShellItem *item; if (SHCreateItemFromParsingName(at(i == 0 ? L"a" : i == 1 ? L"b" : L"c"), 0, &IID_IShellItem, (void **)&item)) continue; IFileOperation_DeleteItem(op, item, 0); IShellItem_Release(item); }
        if (!strcmp(kind, "missing")) DeleteFileW(at(L"b"));
        HRESULT hr = IFileOperation_PerformOperations(op); IFileOperation_GetAnyOperationsAborted(op, &aborted); IFileOperation_Unadvise(op, cookie); IFileOperation_Release(op);
        printf(" => %lx aborted=%d", (DWORD)hr, aborted);
    }
    printf(" left=%d%d%d", there(L"a"), there(L"b"), there(L"c")); if (kind[0] == 'd') printf(" in=%d%d%d", there(L"b\\1"), there(L"b\\2"), there(L"b\\3"));
    printf(" keep=%d", there(L"keep\\k"));
    puts(""); if (held != INVALID_HANDLE_VALUE) CloseHandle(held);
}
int main(void)
{
    static const char *kinds[] = {"plain", "busy", "readonly", "missing", "dir-empty", "dir", "dir-busy", "dir-deep", "dir-link"};
    CoInitialize(0);
    for (int how = 0; how < 3; how += 2) for (int undo = 1; undo >= 0; undo--) {

        for (int i = 0; i < 9; i++) { one(kinds[i], how, FOF_NO_UI | (undo ? FOF_ALLOWUNDO : 0)); fflush(stdout); }
    }
    return 0;
}
