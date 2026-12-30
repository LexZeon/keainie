/* SPDX-License-Identifier: MIT
 * 微软 IFileOperation、IFileOperationProgressSink、CreateFileW 的 FILE_SHARE_DELETE。
 * 只在可丢弃的测试环境空目录运行。第一项不共享删除，问第二项还做不做。
 * 只交给系统这次新建的两个空文件，不枚举、不清空回收站。 */
#define COBJMACROS
#include <windows.h>
#include <shlobj.h>
#include <stdio.h>

typedef IFileOperationProgressSink Sink;
static WCHAR paths[2][MAX_PATH];
static LONG refs = 1;
static ULONG WINAPI retain(Sink *self) { return InterlockedIncrement(&refs); }
static ULONG WINAPI release(Sink *self) { return InterlockedDecrement(&refs); }
static HRESULT WINAPI query(Sink *self, REFIID iid, void **out)
{
    *out = NULL;
    if (!IsEqualIID(iid, &IID_IUnknown) && !IsEqualIID(iid, &IID_IFileOperationProgressSink))
        return E_NOINTERFACE;
    *out = self;
    retain(self);
    return S_OK;
}

/* 通知可能换了接口指针。按完整路径认项目，只报序号。 */
static int number(IShellItem *item)
{
    WCHAR *name = NULL;
    int n = 0;
    if (item && SUCCEEDED(IShellItem_GetDisplayName(item, SIGDN_FILESYSPATH, &name))) {
        for (int i = 0; i < 2; ++i)
            if (!lstrcmpiW(name, paths[i])) n = i + 1;
        CoTaskMemFree(name);
    }
    return n;
}
static HRESULT WINAPI before(Sink *self, DWORD flags, IShellItem *item)
{
    printf("PreDeleteItem item=%d flags=%08lx\n", number(item), flags);
    return S_OK;
}
static HRESULT WINAPI after(Sink *self, DWORD flags, IShellItem *item, HRESULT hr, IShellItem *result)
{
    printf("PostDeleteItem item=%d hr=%08lx result=%d\n", number(item), (DWORD)hr, !!result);
    return S_OK;
}
static HRESULT WINAPI finish(Sink *self, HRESULT hr)
{
    printf("FinishOperations hr=%08lx\n", (DWORD)hr);
    return S_OK;
}
static HRESULT WINAPI ok(Sink *self) { return S_OK; }
static HRESULT WINAPI progress(Sink *self, UINT total, UINT done) { return S_OK; }
static HRESULT WINAPI rename_pre(Sink *s, DWORD f, IShellItem *i, LPCWSTR n) { return S_OK; }
static HRESULT WINAPI rename_post(Sink *s, DWORD f, IShellItem *i, LPCWSTR n, HRESULT hr, IShellItem *r)
{ return S_OK; }
static HRESULT WINAPI move_pre(Sink *s, DWORD f, IShellItem *i, IShellItem *d, LPCWSTR n) { return S_OK; }
static HRESULT WINAPI move_post(Sink *s, DWORD f, IShellItem *i, IShellItem *d, LPCWSTR n,
                                HRESULT hr, IShellItem *r) { return S_OK; }
static HRESULT WINAPI new_post(Sink *s, DWORD f, IShellItem *d, LPCWSTR n, LPCWSTR t, DWORD a,
                               HRESULT hr, IShellItem *r) { return S_OK; }
static IFileOperationProgressSinkVtbl table = {
    query, retain, release, ok, finish, rename_pre, rename_post, move_pre, move_post,
    move_pre, move_post, before, after, rename_pre, new_post, progress, ok, ok, ok
};
static Sink sink = {&table};

static int ask(void)
{
    IFileOperation *op = NULL;
    DWORD cookie = 0;
    HRESULT hr = CoCreateInstance(&CLSID_FileOperation, NULL, CLSCTX_INPROC_SERVER,
                                  &IID_IFileOperation, (void **)&op);
    if (FAILED(hr)) return 3;
    hr = IFileOperation_Advise(op, &sink, &cookie);
    BOOL advised = SUCCEEDED(hr);
    if (advised) hr = IFileOperation_SetOperationFlags(op, FOF_NO_UI | FOF_ALLOWUNDO);
    for (int i = 0; i < 2 && SUCCEEDED(hr); ++i) {
        IShellItem *item = NULL;
        hr = SHCreateItemFromParsingName(paths[i], NULL, &IID_IShellItem, (void **)&item);
        if (SUCCEEDED(hr)) {
            hr = IFileOperation_DeleteItem(op, item, NULL);
            IShellItem_Release(item);
        }
    }
    if (SUCCEEDED(hr)) {
        BOOL aborted = -1;
        HRESULT run = IFileOperation_PerformOperations(op);
        HRESULT status = IFileOperation_GetAnyOperationsAborted(op, &aborted);
        printf("PerformOperations hr=%08lx GetAnyOperationsAborted hr=%08lx aborted=%d\n",
               (DWORD)run, (DWORD)status, aborted);
    } else printf("setup hr=%08lx\n", (DWORD)hr);
    if (advised) IFileOperation_Unadvise(op, cookie);
    IFileOperation_Release(op);
    return FAILED(hr) ? 4 : 0;
}

int main(int argc, char **argv)
{
    if (argc != 2 || strcmp(argv[1], "--disposable")) return 2;
    for (int i = 0; i < 2; ++i) {
        DWORD n = GetFullPathNameW(i ? L"recycle-next.tmp" : L"recycle-busy.tmp", MAX_PATH, paths[i], NULL);
        if (!n || n >= MAX_PATH) return 2;
    }
    if (FAILED(CoInitialize(NULL))) return 2;
    int rc = 2;
    HANDLE busy = CreateFileW(paths[0], GENERIC_READ, FILE_SHARE_READ, NULL, CREATE_NEW, 0, NULL);
    if (busy != INVALID_HANDLE_VALUE) {
        HANDLE next = CreateFileW(paths[1], GENERIC_WRITE, 0, NULL, CREATE_NEW, 0, NULL);
        if (next != INVALID_HANDLE_VALUE) {
            CloseHandle(next);
            rc = ask();
            printf("exists first=%d second=%d\n", GetFileAttributesW(paths[0]) != INVALID_FILE_ATTRIBUTES,
                   GetFileAttributesW(paths[1]) != INVALID_FILE_ATTRIBUTES);
        }
        CloseHandle(busy);
    }
    CoUninitialize();
    return rc;
}
