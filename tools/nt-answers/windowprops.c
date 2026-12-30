// SPDX-License-Identifier: MIT
// 微软 SHGetPropertyStoreForWindow、IPropertyStore、System.AppUserModel.ID。
// 只用自己的隐藏窗口。-lshell32 -lole32 -luuid -luser32，另加 --probe 问边界。
#define _WIN32_WINNT 0x0602
#define COBJMACROS
#define UNICODE
#include <windows.h>
#include <shlobj.h>
#include <stdio.h>
#include <initguid.h>
#include <propkey.h>

static const PROPERTYKEY *const id = &PKEY_AppUserModel_ID;
static const PROPERTYKEY *const pin = &PKEY_AppUserModel_PreventPinning;

static HRESULT open_store(HWND w, IPropertyStore **store)
{
    return SHGetPropertyStoreForWindow(w, &IID_IPropertyStore, (void **)store);
}

static HWND make(void)
{
    return CreateWindowW(L"Static", L"", WS_POPUP, 0, 0, 32, 32, NULL, NULL, GetModuleHandleW(NULL), NULL);
}

static int read_id(IPropertyStore *store, const WCHAR *expected)
{
    PROPVARIANT v = {0};
    HRESULT hr = IPropertyStore_GetValue(store, id, &v);
    int ok = hr == S_OK && (expected ? v.vt == VT_LPWSTR && v.pwszVal && !wcscmp(v.pwszVal, expected)
                                      : v.vt == VT_EMPTY);
    if (ok && expected && *v.pwszVal) *v.pwszVal = 'X';
    PropVariantClear(&v);
    return ok;
}

static int has_keys(IPropertyStore *store, unsigned mask)
{
    DWORD count = 0;
    unsigned seen = 0;
    if (IPropertyStore_GetCount(store, &count) != S_OK || count > 2) return 0;
    for (DWORD i = 0; i < count; ++i) {
        PROPERTYKEY key;
        if (IPropertyStore_GetAt(store, i, &key) != S_OK) return 0;
        unsigned bit = IsEqualPropertyKey(key, *id) ? 1 : IsEqualPropertyKey(key, *pin) ? 2 : 0;
        if (!bit || (seen & bit)) return 0;
        seen |= bit;
    }
    return seen == mask;
}

#ifdef WINDOWPROPS_FIXTURE
/* 只测底座内部约束。这里故意不清空就销毁，真 Windows 上不做。 */
static int lifetime(void)
{
    PROPVARIANT v = {0};
    int ok = 1;
    v.vt = VT_LPWSTR;
    v.pwszVal = L"Test.Window.Old";
    for (int i = 0; i < 64 && ok; i++) {
        HWND w = make();
        IPropertyStore *store = NULL;
        if (!w) return 0;
        ok = open_store(w, &store) == S_OK && read_id(store, NULL) &&
             IPropertyStore_SetValue(store, id, &v) == S_OK;
        if (store && (i & 1)) IPropertyStore_Release(store);
        if (!DestroyWindow(w)) ok = 0;
        if (store && !(i & 1)) IPropertyStore_Release(store);
    }
    return ok;
}

/* 同一属性号、不同组。改掉传进去的 GUID，再试一次未支持的类型，旧值都应保留。 */
static int other_group(IPropertyStore *store)
{
    PROPERTYKEY key = *id;
    GUID guid = id->fmtid;
    PROPVARIANT v = {0}, got = {0};
    int ok;
    key.fmtid.Data1 ^= 1;
    v.vt = VT_CLSID;
    v.puuid = &guid;
    ok = IPropertyStore_SetValue(store, &key, &v) == S_OK;
    guid.Data1 ^= 1;
    v.vt = VT_R8;
    v.dblVal = 0.5;
    ok = ok && FAILED(IPropertyStore_SetValue(store, &key, &v)) &&
         IPropertyStore_GetValue(store, &key, &got) == S_OK && got.vt == VT_CLSID && got.puuid &&
         IsEqualGUID(got.puuid, &id->fmtid) && read_id(store, L"Test.Window.Two");
    PropVariantClear(&got);
    v.vt = VT_EMPTY;
    return IPropertyStore_SetValue(store, &key, &v) == S_OK && ok && has_keys(store, 3);
}

struct handoff {
    HWND window;
    HANDLE ready, resume;
};

static DWORD WINAPI writer(void *arg)
{
    struct handoff *sync = arg;
    PROPVARIANT v = {0};
    int ok = 1;
    if (FAILED(CoInitialize(NULL))) return 1;
    for (int i = 0; i < 400 && ok; ++i) {
        IPropertyStore *store = NULL;
        if (FAILED(open_store(sync->window, &store))) { ok = 0; break; }
        v.vt = i % 3 ? VT_LPWSTR : VT_EMPTY;
        v.pwszVal = i % 3 == 1 ? L"Test.Window.A" : L"Test.Window.B";
        ok = IPropertyStore_SetValue(store, id, &v) == S_OK;
        IPropertyStore_Release(store);
        if (i == 1) {
            SetEvent(sync->ready);
            WaitForSingleObject(sync->resume, INFINITE);
        }
    }
    CoUninitialize();
    return ok ? 0 : 1;
}

/* 一个线程交替增删，一个取副本。等写者退出再销毁窗口。 */
static int concurrent(HWND w, IPropertyStore *store)
{
    struct handoff sync = {w, CreateEventW(NULL, FALSE, FALSE, NULL), CreateEventW(NULL, FALSE, FALSE, NULL)};
    HANDLE wait[2] = {sync.ready, NULL};
    DWORD code = 1;
    int ok = 0;
    if (!sync.ready || !sync.resume) goto done;
    wait[1] = CreateThread(NULL, 0, writer, &sync, 0, NULL);
    if (!wait[1]) goto done;
    /* 先确认写者设的值已经在另一线程看到，再交错取值、换值。 */
    ok = WaitForMultipleObjects(2, wait, FALSE, INFINITE) == WAIT_OBJECT_0 && read_id(store, L"Test.Window.A");
    SetEvent(sync.resume);
    for (int i = 0; i < 800 && ok; ++i) {
        PROPVARIANT got = {0};
        ok = IPropertyStore_GetValue(store, id, &got) == S_OK &&
             (got.vt == VT_EMPTY || (got.vt == VT_LPWSTR && got.pwszVal &&
              (!wcscmp(got.pwszVal, L"Test.Window.A") || !wcscmp(got.pwszVal, L"Test.Window.B"))));
        PropVariantClear(&got);
    }
    WaitForSingleObject(wait[1], INFINITE);
    GetExitCodeThread(wait[1], &code);
    CloseHandle(wait[1]);
done:
    if (sync.ready) CloseHandle(sync.ready);
    if (sync.resume) CloseHandle(sync.resume);
    return ok && !code && read_id(store, NULL);
}
#endif

static void probe(HWND w, IPropertyStore *a, IPropertyStore *b)
{
    PROPERTYKEY key;
    PROPVARIANT v = {0};
    IPropertyStore *after = NULL;
    DWORD count = 0;
    HRESULT hr;

    printf("probe/index %08lx\n", IPropertyStore_GetAt(a, 0, &key));
    v.vt = VT_LPWSTR;
    v.pwszVal = L"Test.Window.Probe";
    hr = IPropertyStore_SetValue(a, id, &v);
    printf("probe/before-commit %08lx %d\n", hr, read_id(b, v.pwszVal));
    v.vt = VT_EMPTY;
    IPropertyStore_SetValue(a, id, &v);
    IPropertyStore_Commit(a);
    DestroyWindow(w);
    hr = IPropertyStore_GetCount(a, &count);
    printf("probe/after-close %08lx %lu\n", hr, count);
    hr = open_store(w, &after);
    printf("probe/reopen %08lx\n", hr);
    if (SUCCEEDED(hr) && after) IPropertyStore_Release(after);
}

int main(int argc, char **argv)
{
    WCHAR label[] = L"Test.Window.\x4e00";
    HWND x, y;
    IPropertyStore *a = NULL, *b = NULL, *c = NULL;
    PROPVARIANT v = {0}, got = {0}, empty = {0};
    HRESULT hr;
    int result = 1;
    if (FAILED(CoInitialize(NULL))) return 1;
    x = make();
    y = make();
    if (!x || !y || FAILED(open_store(x, &a)) || FAILED(open_store(x, &b)) || FAILED(open_store(y, &c))) goto done;
    printf("window/empty %d\n", read_id(a, NULL) && has_keys(a, 0));
    v.vt = VT_BOOL;
    v.boolVal = VARIANT_TRUE;
    hr = IPropertyStore_SetValue(a, pin, &v);
    v.vt = VT_LPWSTR;
    v.pwszVal = label;
    printf("window/write %d\n", hr == S_OK && IPropertyStore_SetValue(a, id, &v) == S_OK &&
           IPropertyStore_Commit(a) == S_OK);
    label[0] = 'Z';
    printf("window/copies %d\n", read_id(a, L"Test.Window.\x4e00") && read_id(b, L"Test.Window.\x4e00"));
    printf("window/keys %d\n", has_keys(b, 3));
    printf("window/separate %d\n", read_id(c, NULL) && has_keys(c, 0));
    IPropertyStore_Release(a);
    IPropertyStore_Release(b);
    a = b = NULL;
    if (FAILED(open_store(x, &a)) || FAILED(open_store(x, &b))) goto done;
    printf("window/reopen %d\n", read_id(a, L"Test.Window.\x4e00") &&
           IPropertyStore_GetValue(a, pin, &got) == S_OK && got.vt == VT_BOOL && got.boolVal == VARIANT_TRUE);
    PropVariantClear(&got);
    v.pwszVal = L"Test.Window.Two";
    printf("window/replace %d\n", IPropertyStore_SetValue(b, id, &v) == S_OK &&
           IPropertyStore_Commit(b) == S_OK && read_id(a, v.pwszVal) && has_keys(a, 3));
#ifdef WINDOWPROPS_FIXTURE
    printf("window/group %d\n", other_group(b));
#endif
    printf("window/delete %d\n", IPropertyStore_SetValue(a, id, &empty) == S_OK &&
           IPropertyStore_Commit(a) == S_OK && read_id(b, NULL) && has_keys(b, 2));
    printf("window/clear %d\n", IPropertyStore_SetValue(b, pin, &empty) == S_OK &&
           IPropertyStore_Commit(b) == S_OK && has_keys(a, 0));
#ifdef WINDOWPROPS_FIXTURE
    printf("window/thread %d\n", concurrent(x, a));
    printf("window/lifetime %d\n", lifetime());
#endif
    if (argc == 2 && !strcmp(argv[1], "--probe")) {
        probe(x, a, b);
        x = NULL;
    }
    result = 0;
done:
    if (a) IPropertyStore_Release(a);
    if (b) IPropertyStore_Release(b);
    if (c) IPropertyStore_Release(c);
    if (x) DestroyWindow(x);
    if (y) DestroyWindow(y);
    CoUninitialize();
    return result;
}
