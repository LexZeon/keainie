// SPDX-License-Identifier: LGPL-2.1-or-later
// 微软「SHFileOperationW」「IFileOperation」「IContextMenu::InvokeCommand」。只让 trash.py 在新环境里跑。
// 先问底座：没有无窗口的测试替身就退出，尤其不能在真 Windows 上清空。
#define COBJMACROS
#include <windows.h>
#include <shlobj.h>
#include <stdio.h>

static int failures;

static void check(const char *what, int ok)
{
    if (!ok) { printf("FAIL %s\n", what); failures++; }
}

/* 成了、没有废纸篓可放（ADR 0344 自己定的）、有人开着（真 Windows 的答法，delsink.c） */
enum { FINE, NO_BIN, BUSY };

/* 微软「SHFILEOPSTRUCTW」：整个列表再补一个零。 */
static int remove_list(const WCHAR *from, DWORD flags, int fail)
{
    SHFILEOPSTRUCTW op = {.wFunc = FO_DELETE, .pFrom = from, .fFlags = flags};
    int rc = SHFileOperationW(&op);
    /* 微软「SHFileOperationW」：0x75 包括按标志静默取消。 */
    if (rc == (fail == BUSY ? ERROR_SHARING_VIOLATION : fail ? 0x75 : 0) &&
        !!op.fAnyOperationsAborted == (fail == NO_BIN)) return 1;
    printf("SHFileOperationW rc=%d aborted=%d expected_failure=%d\n", rc, op.fAnyOperationsAborted, fail);
    return 0;
}

static int remove_one(const WCHAR *name, DWORD flags, int fail)
{
    WCHAR from[MAX_PATH + 1] = {0};
    lstrcpynW(from, name, MAX_PATH);
    return remove_list(from, flags, fail);
}

static HRESULT operation(IFileOperation **op, DWORD flags)
{
    HRESULT hr = CoCreateInstance(&CLSID_FileOperation, NULL, CLSCTX_INPROC_SERVER,
                                  &IID_IFileOperation, (void **)op);
    if (SUCCEEDED(hr) && flags) hr = IFileOperation_SetOperationFlags(*op, flags);
    return hr;
}

static HRESULT queue_one(IFileOperation *op, const WCHAR *path, BOOL batch)
{
    IShellItem *item = NULL;
    IShellItemArray *array = NULL;
    HRESULT hr = SHCreateItemFromParsingName(path, NULL, &IID_IShellItem, (void **)&item);
    if (SUCCEEDED(hr) && batch)
        hr = SHCreateShellItemArrayFromShellItem(item, &IID_IShellItemArray, (void **)&array);
    if (SUCCEEDED(hr)) hr = batch ? IFileOperation_DeleteItems(op, (IUnknown *)array)
                                  : IFileOperation_DeleteItem(op, item, NULL);
    if (array) IShellItemArray_Release(array);
    if (item) IShellItem_Release(item);
    return hr;
}

/* 微软「IFileOperation::GetAnyOperationsAborted」：执行返回成功也要查中止位。
 * 没有废纸篓可放时的返回值按 ADR 0344 验，不当成真 Windows 的答案；有人开着的照 delsink.c：整批答成功，只置中止位。 */
static void perform(IFileOperation *op, HRESULT queued, int fail)
{
    if (FAILED(queued)) {
        printf("FAIL queue hr=%08lx\n", queued);
        failures++;
        return;
    }
    BOOL aborted = !fail;
    HRESULT hr = IFileOperation_PerformOperations(op), want = fail == NO_BIN ? HRESULT_FROM_WIN32(ERROR_CANCELLED) : S_OK;
    HRESULT query = IFileOperation_GetAnyOperationsAborted(op, &aborted);
    printf("IFileOperation hr=%08lx aborted=%d\n", hr, aborted);
    check("PerformOperations", hr == want);
    check("GetAnyOperationsAborted", query == S_OK && !!aborted == !!fail);
}

static void modern(const WCHAR *path, BOOL batch, BOOL fail, DWORD flags)
{
    IFileOperation *op = NULL;
    HRESULT hr = operation(&op, flags);
    if (SUCCEEDED(hr)) hr = queue_one(op, path, batch);
    check("queued", GetFileAttributesW(path) != INVALID_FILE_ATTRIBUTES);
    perform(op, hr, fail);
    if (op) IFileOperation_Release(op);
}

/* 微软「SHCreateShellItemArrayFromIDLists」「IFileOperation::DeleteItems」。
 * 一次交三个不同项目，执行前就放掉数组和路径表。 */
static HRESULT queue_array(IFileOperation *op, const WCHAR *paths[])
{
    PIDLIST_ABSOLUTE ids[3] = {0};
    IShellItemArray *array = NULL;
    HRESULT hr = S_OK;
    for (int i = 0; i < 3 && SUCCEEDED(hr); ++i)
        hr = SHParseDisplayName(paths[i], NULL, &ids[i], 0, NULL);
    if (SUCCEEDED(hr)) hr = SHCreateShellItemArrayFromIDLists(3, (PCIDLIST_ABSOLUTE_ARRAY)ids, &array);
    if (SUCCEEDED(hr)) hr = IFileOperation_DeleteItems(op, (IUnknown *)array);
    if (array) IShellItemArray_Release(array);
    for (int i = 0; i < 3; ++i) CoTaskMemFree(ids[i]);
    return hr;
}

/* 微软「CreateFileW」的 FILE_SHARE_DELETE，ADR 0344 第三条。
 * 按指定顺序排队，用不共享删除的打开让其中一项失败。stop 为 3 时全程不占用。 */
static void recycle_batch(const char *kind, int stop)
{
    WCHAR list[4 * MAX_PATH + 1] = {0}, *next = list;
    const WCHAR *paths[4];
    for (int i = 0; i < 4; ++i) {
        paths[i] = next;
        int length = swprintf(next, MAX_PATH, L"C:\\cases\\%hs-%d-%lc", kind, stop, L"zamr"[i]);
        if (length <= 0 || length >= MAX_PATH) {
            check("batch path", FALSE);
            return;
        }
        next += length + 1;
        if (i == 2) ++next; /* 第四个留给下一批。 */
    }
    printf("batch %s stop=%d\n", kind, stop);
    HANDLE busy = INVALID_HANDLE_VALUE;
    if (stop < 3) {
        busy = CreateFileW(paths[stop], GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
        check("open busy", busy != INVALID_HANDLE_VALUE);
        if (busy == INVALID_HANDLE_VALUE) return;
    }
    IFileOperation *op = NULL;
    if (!strcmp(kind, "shell")) {
        check("SHFileOperationW batch", remove_list(list, FOF_NO_UI | FOF_ALLOWUNDO, stop < 3 ? BUSY : FINE));
    } else {
        BOOL array = !strcmp(kind, "array");
        HRESULT hr = operation(&op, array ? FOF_NO_UI | FOFX_ADDUNDORECORD : 0);
        if (array) {
            if (SUCCEEDED(hr)) hr = queue_array(op, paths);
        } else {
            for (int i = 0; i < 3 && SUCCEEDED(hr); ++i) hr = queue_one(op, paths[i], FALSE);
        }
        for (int i = 0; i < 3; ++i)
            check("batch queued", GetFileAttributesW(paths[i]) != INVALID_FILE_ATTRIBUTES);
        perform(op, hr, stop < 3 ? BUSY : FINE);
    }
    /* 老接口停在那一项，新接口只留下那一项 */
    for (int i = 0; i < 3; ++i)
        check("batch before release", (GetFileAttributesW(paths[i]) != INVALID_FILE_ATTRIBUTES) == (op ? i == stop : i >= stop));
    if (busy != INVALID_HANDLE_VALUE) CloseHandle(busy);
    if (op) {
        /* 解除占用再执行：上次剩下的项目不能跟着新请求被删。 */
        perform(op, queue_one(op, paths[3], FALSE), FALSE);
        IFileOperation_Release(op);
    }
}

static void menu(BOOL fail)
{
    PIDLIST_ABSOLUTE pidl = NULL;
    PCUITEMID_CHILD child;
    IShellFolder *parent = NULL;
    IContextMenu *menu = NULL;
    CMINVOKECOMMANDINFO cmd = {.cbSize = sizeof(cmd), .lpVerb = "delete"};
    HRESULT hr = SHParseDisplayName(L"C:\\cases\\menu", NULL, &pidl, 0, NULL);
    if (SUCCEEDED(hr)) hr = SHBindToParent(pidl, &IID_IShellFolder, (void **)&parent, &child);
    if (SUCCEEDED(hr)) hr = IShellFolder_GetUIObjectOf(parent, NULL, 1, &child, &IID_IContextMenu, NULL, (void **)&menu);
    check("menu ready", SUCCEEDED(hr));
    if (SUCCEEDED(hr)) hr = IContextMenu_InvokeCommand(menu, &cmd);
    printf("menu hr=%08lx\n", hr);
    check("menu", (FAILED(hr)) == fail);
    if (menu) IContextMenu_Release(menu);
    if (parent) IShellFolder_Release(parent);
    CoTaskMemFree(pidl);
}

/* 微软「IShellFolder::EnumObjects」。和 SHQueryRecycleBin 的项目数相互核对。 */
static void enumerate_bin(void)
{
    IShellFolder *bin = NULL;
    IEnumIDList *items = NULL;
    PITEMID_CHILD item;
    int count = 0;
    HRESULT hr = CoCreateInstance(&CLSID_RecycleBin, NULL, CLSCTX_INPROC_SERVER,
                                  &IID_IShellFolder, (void **)&bin);
    if (SUCCEEDED(hr)) hr = IShellFolder_EnumObjects(bin, NULL, SHCONTF_FOLDERS | SHCONTF_NONFOLDERS, &items);
    if (items) {
        while ((hr = IEnumIDList_Next(items, 1, &item, NULL)) == S_OK) {
            ++count;
            CoTaskMemFree(item);
        }
        IEnumIDList_Release(items);
    }
    if (bin) IShellFolder_Release(bin);
    printf("enum hr=%08lx count=%d\n", hr, count);
    check("enum", hr == S_FALSE && count == 11);
}

int main(int argc, char **argv)
{
    struct { DWORD count, result; ULONGLONG path; } mode = {0};
    DWORD flags = FOF_NO_UI | FOF_ALLOWUNDO;
    if (argc != 2) return 2;
    if (!strcmp(argv[1], "start")) return 0;
    if (!PostMessageW(0, 0x4b545253, (WPARAM)&mode, sizeof(mode)) || mode.result != 3) return 3;
    if (!strcmp(argv[1], "bench")) {
        LARGE_INTEGER a, b, f;
        int ok = 0;
        QueryPerformanceFrequency(&f);
        QueryPerformanceCounter(&a);
        for (int i = 0; i < 1000; i++) {
            WCHAR name[64];
            swprintf(name, 64, L"C:\\cases\\small%d", i);
            ok += remove_one(name, flags, FALSE);
        }
        QueryPerformanceCounter(&b);
        printf("delete %d/1000 %.2f ms\n", ok, 1000.0 * (b.QuadPart - a.QuadPart) / f.QuadPart);
        return ok != 1000;
    }
    if (FAILED(CoInitialize(NULL))) return 4;
    if (!strcmp(argv[1], "batch")) {
        for (int stop = 0; stop <= 3; ++stop) {
            recycle_batch("shell", stop);
            recycle_batch("item", stop);
            recycle_batch("array", stop);
        }
        CoUninitialize();
        return !!failures;
    }
    BOOL fail = !strcmp(argv[1], "deny");
    check("file", remove_one(L"C:\\cases\\file", flags, fail));
    check("mapped", remove_one(L"S:\\中文🌲", flags, fail));
    check("link", remove_one(L"C:\\cases\\link", flags, fail));
    check("target", GetFileAttributesW(L"C:\\cases\\folder\\data") != INVALID_FILE_ATTRIBUTES);
    check("folder", remove_one(L"C:\\cases\\folder", flags, fail));
    check("readonly", remove_one(L"C:\\cases\\ro", flags, fail));
    check("direct", remove_one(L"C:\\cases\\direct", FOF_NO_UI, FALSE));
    HANDLE h = CreateFileW(L"C:\\cases\\busy", GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
    check("open", h != INVALID_HANDLE_VALUE);
    check("busy", remove_one(L"C:\\cases\\busy", flags, BUSY));
    CloseHandle(h);
    h = CreateFileW(L"C:\\cases\\shared", GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_DELETE,
                    NULL, OPEN_EXISTING, 0, NULL);
    check("shared open", h != INVALID_HANDLE_VALUE);
    check("shared", remove_one(L"C:\\cases\\shared", flags, fail));
    CloseHandle(h);
    modern(L"C:\\cases\\item", FALSE, fail, flags);
    modern(L"C:\\cases\\array", TRUE, fail, FOF_NO_UI | FOFX_RECYCLEONDELETE);
    modern(L"C:\\cases\\default", FALSE, fail, 0);
    modern(L"C:\\cases\\permanent", FALSE, FALSE, FOF_NO_UI);
    menu(fail);
    SHQUERYRBINFO info = {.cbSize = sizeof(info)};
    HRESULT hr = SHQueryRecycleBinW(NULL, &info);
    printf("query hr=%08lx count=%lld\n", hr, info.i64NumItems);
    if (!fail) {
        check("query", SUCCEEDED(hr) && info.i64NumItems == 11);
        SHQUERYRBINFO ansi = {.cbSize = sizeof(ansi)};
        check("ansi", SUCCEEDED(SHQueryRecycleBinA(NULL, &ansi)) && ansi.i64NumItems == 11 &&
              ansi.i64Size == info.i64Size && info.i64Size > 0);
        enumerate_bin();
    }
    check("empty A", SHEmptyRecycleBinA(NULL, NULL, 7) == E_ACCESSDENIED);
    check("empty", FAILED(SHEmptyRecycleBinW(NULL, NULL, 7)));
    CoUninitialize();
    return !!failures;
}
