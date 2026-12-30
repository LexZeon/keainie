// SPDX-License-Identifier: MIT
// 微软 SHFileOperationW、IFileOperation::{DeleteItem,DeleteItems,PerformOperations,GetAnyOperationsAborted}、
// IFileOperationProgressSink。只在新建的目录里给三个新文件排队。真机须显式选 --windows，留原件，不清回收站。
#define COBJMACROS
#include <windows.h>
#include <shlobj.h>
#include <stdio.h>
#include <string.h>

enum method { LEGACY, QUEUE, ARRAY };
enum action { NORMAL, VETO, HIDE_BIN };
static WCHAR paths[3][MAX_PATH];
static WCHAR root[MAX_PATH], bin[MAX_PATH], paused[MAX_PATH];
static LONG refs = 1;
static enum action action;

static HRESULT WINAPI query(IFileOperationProgressSink *self, REFIID iid, void **out)
{
    *out = NULL;
    if (!IsEqualIID(iid, &IID_IUnknown) && !IsEqualIID(iid, &IID_IFileOperationProgressSink))
        return E_NOINTERFACE;
    *out = self;
    IFileOperationProgressSink_AddRef(self);
    return S_OK;
}

static ULONG WINAPI retain(IFileOperationProgressSink *self) { return InterlockedIncrement(&refs); }
static ULONG WINAPI release(IFileOperationProgressSink *self) { return InterlockedDecrement(&refs); }

static HRESULT WINAPI finish(IFileOperationProgressSink *self, HRESULT hr)
{
    printf(" finish=%08lx", (DWORD)hr);
    return S_OK;
}

static int number(IShellItem *item)
{
    WCHAR *path;
    int index = 0;
    if (SUCCEEDED(IShellItem_GetDisplayName(item, SIGDN_FILESYSPATH, &path))) {
        for (int i = 0; i < 3; ++i)
            if (!lstrcmpiW(path, paths[i])) index = i + 1;
        CoTaskMemFree(path);
    }
    return index;
}

static HRESULT WINAPI before(IFileOperationProgressSink *self, DWORD flags, IShellItem *item)
{
    int index = number(item);
    printf(" pre=%d", index);
    if (index == 2) {
        if (action == VETO) return E_ABORT;
        // ADR 0344。只挪本题刚建的替身。这次没有文件被占用，能检出回收失败后偷偷直删。
        if (action == HIDE_BIN && !MoveFileW(bin, paused)) return E_FAIL;
    }
    return S_OK;
}

static HRESULT WINAPI after(IFileOperationProgressSink *self, DWORD flags, IShellItem *item,
                            HRESULT hr, IShellItem *dest)
{
    printf(" post=%d/%08lx", number(item), (DWORD)hr);
    return S_OK;
}

static HRESULT WINAPI noop(IFileOperationProgressSink *self) { return S_OK; }
static HRESULT WINAPI progress(IFileOperationProgressSink *self, UINT total, UINT done) { return S_OK; }
static HRESULT WINAPI rename_pre(IFileOperationProgressSink *self, DWORD flags, IShellItem *item,
                                 LPCWSTR name) { return S_OK; }
static HRESULT WINAPI rename_post(IFileOperationProgressSink *self, DWORD flags, IShellItem *item,
                                  LPCWSTR name, HRESULT hr, IShellItem *dest) { return S_OK; }
static HRESULT WINAPI move_pre(IFileOperationProgressSink *self, DWORD flags, IShellItem *item,
                               IShellItem *folder, LPCWSTR name) { return S_OK; }
static HRESULT WINAPI move_post(IFileOperationProgressSink *self, DWORD flags, IShellItem *item,
                                IShellItem *folder, LPCWSTR name, HRESULT hr, IShellItem *dest) { return S_OK; }
static HRESULT WINAPI new_post(IFileOperationProgressSink *self, DWORD flags, IShellItem *folder,
                               LPCWSTR name, LPCWSTR tmpl, DWORD attrs, HRESULT hr, IShellItem *dest) { return S_OK; }

static IFileOperationProgressSinkVtbl methods = {
    query, retain, release, noop, finish, rename_pre, rename_post, move_pre, move_post,
    move_pre, move_post, before, after, rename_pre, new_post, progress, noop, noop, noop
};
static IFileOperationProgressSink sink = {&methods};

static HRESULT queue(IFileOperation *op, enum method how)
{
    if (how == QUEUE) {
        for (int i = 0; i < 3; ++i) {
            IShellItem *item;
            HRESULT hr = SHCreateItemFromParsingName(paths[i], NULL, &IID_IShellItem, (void **)&item);
            if (FAILED(hr)) return hr;
            hr = IFileOperation_DeleteItem(op, item, NULL);
            IShellItem_Release(item);
            if (FAILED(hr)) return hr;
        }
        return S_OK;
    }

    PIDLIST_ABSOLUTE ids[3] = {0};
    IShellItemArray *array;
    HRESULT hr = S_OK;
    for (int i = 0; i < 3 && SUCCEEDED(hr); ++i)
        hr = SHParseDisplayName(paths[i], NULL, &ids[i], 0, NULL);
    if (SUCCEEDED(hr)) hr = SHCreateShellItemArrayFromIDLists(3, (PCIDLIST_ABSOLUTE *)ids, &array);
    if (SUCCEEDED(hr)) {
        hr = IFileOperation_DeleteItems(op, (IUnknown *)array);
        IShellItemArray_Release(array);
    }
    for (int i = 0; i < 3; ++i) CoTaskMemFree(ids[i]);
    return hr;
}

// 每一位对应一个原名。找不到和没权查要分开报。
static int present(void)
{
    int mask = 0;
    for (int i = 0; i < 3; ++i) {
        if (GetFileAttributesW(paths[i]) != INVALID_FILE_ATTRIBUTES) mask |= 1 << i;
        else if (GetLastError() != ERROR_FILE_NOT_FOUND) return -1;
    }
    return mask;
}

static HRESULT modern(enum method how, DWORD flags)
{
    IFileOperation *op;
    DWORD cookie = 0;
    BOOL aborted = FALSE;
    HRESULT hr = CoCreateInstance(&CLSID_FileOperation, NULL, CLSCTX_INPROC_SERVER,
                                  &IID_IFileOperation, (void **)&op);
    if (FAILED(hr)) return hr;
    hr = IFileOperation_SetOperationFlags(op, flags);
    if (SUCCEEDED(hr)) hr = IFileOperation_Advise(op, &sink, &cookie);
    if (SUCCEEDED(hr)) {
        hr = queue(op, how);
        if (SUCCEEDED(hr)) {
            printf(" queued=%d", present());
            HRESULT result = IFileOperation_PerformOperations(op);
            hr = IFileOperation_GetAnyOperationsAborted(op, &aborted);
            printf(" result=%08lx query=%08lx aborted=%d", (DWORD)result, (DWORD)hr, !!aborted);
        }
        HRESULT unadvise = IFileOperation_Unadvise(op, cookie);
        if (SUCCEEDED(hr)) hr = unadvise;
    }
    IFileOperation_Release(op);
    return hr;
}

static void legacy(DWORD flags)
{
    // 微软 SHFILEOPSTRUCTW 的 pFrom 是双零结尾的多串，三项放在同一次调用里。
    WCHAR names[3 * MAX_PATH + 1] = {0}, *next = names;
    SHFILEOPSTRUCTW op = {.wFunc = FO_DELETE, .pFrom = names, .fFlags = (FILEOP_FLAGS)flags};
    for (int i = 0; i < 3; ++i) {
        lstrcpyW(next, paths[i]);
        next += lstrlenW(next) + 1;
    }
    int result = SHFileOperationW(&op);
    printf(" result=%08x aborted=%d", result, !!op.fAnyOperationsAborted);
}

static int inside(WCHAR *path, const WCHAR *leaf)
{
    int n = swprintf(path, MAX_PATH, L"%ls\\%ls", root, leaf);
    return n > 0 && n < MAX_PATH;
}

static int run(const char *label, enum method how, int busy, DWORD flags, enum action on_second)
{
    HANDLE held = INVALID_HANDLE_VALUE;
    HRESULT hr = S_OK;
    action = on_second;
    printf("%s", label);
    for (int i = 0; i < 3; ++i) {
        WCHAR leaf[64];
        DWORD written;
        int len = swprintf(leaf, 64, L"%hs-%d.txt", label, i + 1);
        if (len <= 0 || len >= 64) return 0;
        if (!inside(paths[i], leaf)) return 0;
        HANDLE h = CreateFileW(paths[i], GENERIC_WRITE, 0, NULL, CREATE_NEW, FILE_ATTRIBUTE_NORMAL, NULL);
        if (h == INVALID_HANDLE_VALUE) return 0;
        BOOL ok = WriteFile(h, leaf, len * sizeof(WCHAR), &written, NULL);
        if (!CloseHandle(h) || !ok || written != len * sizeof(WCHAR)) return 0;
    }
    // 微软 CreateFileW 的 FILE_SHARE_DELETE。占着的那项可读，不许删除或改名。
    if (busy) {
        held = CreateFileW(paths[busy - 1], GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
        if (held == INVALID_HANDLE_VALUE) return 0;
    }
    if (how == LEGACY) legacy(flags);
    else hr = modern(how, flags);
    if (busy) CloseHandle(held);
    printf(" setup=%08lx left=%d\n", (DWORD)hr, present());
    return SUCCEEDED(hr);
}

int main(int argc, char **argv)
{
    const DWORD undo = FOF_NO_UI | FOF_ALLOWUNDO;
    const WCHAR *folder = sizeof(void *) == 8 ? L"batch64" : L"batch32";
    const char *tags[] = {"sh", "queue", "array"};
    if (argc != 2) return 2;
    int base = !strcmp(argv[1], "--base");
    if (base) {
        // ADR 0344。底座只许在无窗口且给了假废纸篓时做。
        struct { DWORD count, result; ULONGLONG path; } mode = {0};
        if (!PostMessageW(0, 0x4b545253, (WPARAM)&mode, sizeof(mode)) || mode.result != 3 ||
            !SetCurrentDirectoryW(L"C:\\cases")) return 3;
    } else if (strcmp(argv[1], "--windows")) return 2;
    DWORD n = GetFullPathNameW(folder, MAX_PATH, root, NULL);
    if (!n || n >= MAX_PATH || !CreateDirectoryW(root, NULL)) return 4;
    if (base && (!inside(bin, L"bin") || !inside(paused, L"paused") || !CreateDirectoryW(bin, NULL))) return 4;
    if (FAILED(CoInitialize(NULL))) return 5;
    int ok = 1;
    for (int how = LEGACY; how <= ARRAY; ++how) {
        for (int busy = 0; busy <= 3; ++busy) {
            char label[16];
            snprintf(label, sizeof(label), "%s%d", tags[how], busy);
            ok &= run(label, how, busy, undo, NORMAL);
        }
    }
    ok &= run("warn", LEGACY, 2, undo | FOF_WANTNUKEWARNING, NORMAL);
    ok &= run("recycle", ARRAY, 2, FOF_NO_UI | FOFX_RECYCLEONDELETE, NORMAL);
    ok &= run("record", QUEUE, 2, FOF_NO_UI | FOFX_ADDUNDORECORD, NORMAL);
    ok &= run("veto", ARRAY, 0, undo, VETO);
    if (base) ok &= run("offline", ARRAY, 0, undo, HIDE_BIN);
    CoUninitialize();
    if (ok) puts("END");
    return !ok;
}
