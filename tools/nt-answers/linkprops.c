// SPDX-License-Identifier: MIT
// 微软 IPropertyStore、System.AppUserModel.ID、IPersistFile、IPersistStream。
// 只动临时文件和内存流，不打开目标。gcc -O1 -static linkprops.c -lole32 -luuid
#define COBJMACROS
#define UNICODE
#include <windows.h>
#include <shobjidl.h>
#include <stdio.h>
#include <initguid.h>
#include <propkey.h>

static unsigned errors;
#define CHECK(expr) do { if (!(expr)) { printf("line %d: %s\n", __LINE__, #expr); errors++; } } while (0)
#define TRY(expr) do { HRESULT result = (expr); if (FAILED(result)) { \
    printf("line %d: %s=%08lx\n", __LINE__, #expr, result); errors++; goto done; } } while (0)

static HRESULT create(IPropertyStore **store)
{
    return CoCreateInstance(&CLSID_ShellLink, NULL, CLSCTX_INPROC_SERVER, &IID_IPropertyStore, (void **)store);
}

static void check_id(IPropertyStore *store, const WCHAR *id)
{
    PROPVARIANT v = {0};
    TRY(IPropertyStore_GetValue(store, &PKEY_AppUserModel_ID, &v));
    if (id) CHECK(v.vt == VT_LPWSTR && v.pwszVal && !wcscmp(v.pwszVal, id));
    else CHECK(v.vt == VT_EMPTY);
    if (v.vt == VT_LPWSTR && v.pwszVal && *v.pwszVal) *v.pwszVal = 'X';
done:
    PropVariantClear(&v);
}

static void enumerate(IPropertyStore *store, unsigned expected)
{
    DWORD count = 0, found = 0;
    PROPERTYKEY key;
    TRY(IPropertyStore_GetCount(store, &count));
    for (DWORD i = 0; i < count; i++) {
        TRY(IPropertyStore_GetAt(store, i, &key));
        if (IsEqualGUID(&key.fmtid, &PKEY_AppUserModel_ID.fmtid) && key.pid == PKEY_AppUserModel_ID.pid) found++;
    }
    printf("keys=%lu id=%lu\n", count, found);
    CHECK(found == expected);
done:
    return;
}

static void roundtrip(const WCHAR *file)
{
    WCHAR id[] = L"Test.安装.一";
    IPropertyStore *store = NULL, *again = NULL;
    IPersistFile *out = NULL, *in = NULL;
    IShellLinkW *link = NULL;
    WCHAR args[64] = {0};
    PROPVARIANT v = {0}, got = {0};
    TRY(create(&store));
    TRY(IPropertyStore_QueryInterface(store, &IID_IShellLinkW, (void **)&link));
    TRY(IShellLinkW_SetArguments(link, L"--test 安装"));
    TRY(IPropertyStore_QueryInterface(store, &IID_IPersistFile, (void **)&out));
    v.vt = VT_LPWSTR;
    v.pwszVal = id;
    TRY(IPropertyStore_SetValue(store, &PKEY_AppUserModel_ID, &v));
    id[0] = 'Z';
    TRY(IPropertyStore_Commit(store));
    check_id(store, L"Test.安装.一");
    check_id(store, L"Test.安装.一");
    enumerate(store, 1);
    TRY(IPersistFile_Save(out, file, TRUE));
    TRY(create(&again));
    TRY(IPropertyStore_QueryInterface(again, &IID_IPersistFile, (void **)&in));
    TRY(IPersistFile_Load(in, file, STGM_READ));
    check_id(again, L"Test.安装.一");
    IShellLinkW_Release(link);
    link = NULL;
    TRY(IPropertyStore_QueryInterface(again, &IID_IShellLinkW, (void **)&link));
    TRY(IShellLinkW_GetArguments(link, args, ARRAYSIZE(args)));
    CHECK(!wcscmp(args, L"--test 安装"));

    v.pwszVal = L"Test.Second";
    TRY(IPropertyStore_SetValue(store, &PKEY_AppUserModel_ID, &v));
    v.vt = VT_BOOL;
    v.boolVal = VARIANT_TRUE;
    TRY(IPropertyStore_SetValue(store, &PKEY_AppUserModel_PreventPinning, &v));
    TRY(IPropertyStore_Commit(store));
    enumerate(store, 1);
    TRY(IPersistFile_Save(out, file, TRUE));
    check_id(again, L"Test.安装.一");
    TRY(IPersistFile_Load(in, file, STGM_READ));
    check_id(again, L"Test.Second");
    TRY(IPropertyStore_GetValue(again, &PKEY_AppUserModel_PreventPinning, &got));
    CHECK(got.vt == VT_BOOL && got.boolVal == VARIANT_TRUE);

    v.vt = VT_EMPTY;
    TRY(IPropertyStore_SetValue(store, &PKEY_AppUserModel_ID, &v));
    TRY(IPropertyStore_Commit(store));
    TRY(IPersistFile_Save(out, file, TRUE));
    TRY(IPersistFile_Load(in, file, STGM_READ));
    check_id(again, NULL);
    enumerate(again, 0);
    PropVariantClear(&got);
    TRY(IPropertyStore_GetValue(again, &PKEY_AppUserModel_PreventPinning, &got));
    CHECK(got.vt == VT_BOOL && got.boolVal == VARIANT_TRUE);
done:
    PropVariantClear(&got);
    if (link) IShellLinkW_Release(link);
    if (out) IPersistFile_Release(out);
    if (in) IPersistFile_Release(in);
    if (store) IPropertyStore_Release(store);
    if (again) IPropertyStore_Release(again);
}

// 依据 [MS-SHLLINK] 2.1、2.5、[MS-PROPSTORE] 和 [MS-OLEPS]，直接列字节，不借底座写样本。
// 头后先放 SpecialFolderDataBlock，再放一个 53 字节的组，里头的值长 25 字节。
static const BYTE sample[] = {
    0x4c,0,0,0, 1,0x14,2,0, 0,0,0,0, 0xc0,0,0,0, 0,0,0,0x46,
    [20] = 0x80, [60] = 1,
    [76] = 16,0,0,0, 5,0,0,0xa0, 0,0,0,0, 0,0,0,0,
    65,0,0,0, 9,0,0,0xa0, 53,0,0,0, '1','S','P','S',
    0x55,0x28,0x4c,0x9f, 0x79,0x9f,0x39,0x4b, 0xa8,0xd0,0xe1,0xd4,0x2d,0xe1,0xd5,0xf3,
    25,0,0,0, 5,0,0,0, 0, VT_LPWSTR,0,0,0, 4,0,0,0, 'A',0,'.',0,'B',0,0,0,
    0,0,0,0, 0,0,0,0, 0,0,0,0
};

static HRESULT load(IPersistStream *persist, const BYTE *data, DWORD size)
{
    IStream *stream;
    LARGE_INTEGER start = {0};
    HRESULT hr = CreateStreamOnHGlobal(NULL, TRUE, &stream);
    if (FAILED(hr)) return hr;
    hr = IStream_Write(stream, data, size, NULL);
    if (SUCCEEDED(hr)) hr = IStream_Seek(stream, start, STREAM_SEEK_SET, NULL);
    if (SUCCEEDED(hr)) hr = IPersistStream_Load(persist, stream);
    IStream_Release(stream);
    return hr;
}

static void fixture(void)
{
    IPropertyStore *store = NULL;
    IPersistStream *persist = NULL;
    IStream *stream = NULL;
    LARGE_INTEGER tail;
    BYTE bytes[sizeof(sample)];
    PROPVARIANT v = {0}, got = {0};
    PROPERTYKEY other = { {0x45673210,1,2,{3,4,5,6,7,8,9,10}}, 2 };
    ULONG count = 0;

    TRY(create(&store));
    TRY(IPropertyStore_QueryInterface(store, &IID_IPersistStream, (void **)&persist));
    TRY(load(persist, sample, sizeof(sample)));
    check_id(store, L"A.B");
    puts("sample loaded");
    // 第二组独立增删。删到最后一组后重建，核对写出的块和两个结束字。
    v.vt = VT_UI4;
    v.ulVal = 0xf1234567;
    TRY(IPropertyStore_SetValue(store, &other, &v));
    TRY(IPropertyStore_GetValue(store, &other, &got));
    CHECK(got.vt == VT_UI4 && got.ulVal == v.ulVal);
    v.vt = VT_EMPTY;
    TRY(IPropertyStore_SetValue(store, &PKEY_AppUserModel_ID, &v));
    check_id(store, NULL);
    PropVariantClear(&got);
    TRY(IPropertyStore_GetValue(store, &other, &got));
    CHECK(got.vt == VT_UI4 && got.ulVal == 0xf1234567);
    TRY(IPropertyStore_SetValue(store, &other, &v));
    v.vt = VT_LPWSTR;
    v.pwszVal = L"A.B";
    TRY(IPropertyStore_SetValue(store, &PKEY_AppUserModel_ID, &v));
    TRY(IPropertyStore_Commit(store));
    TRY(CreateStreamOnHGlobal(NULL, TRUE, &stream));
    TRY(IPersistStream_Save(persist, stream, FALSE));
    tail.QuadPart = -(LONGLONG)(sizeof(sample) - 92);
    TRY(IStream_Seek(stream, tail, STREAM_SEEK_END, NULL));
    TRY(IStream_Read(stream, bytes, sizeof(bytes), &count));
    printf("tail=%lu same=%d\n", count, count == sizeof(sample) - 92 && !memcmp(bytes, sample + 92, count));
    CHECK(count == sizeof(sample) - 92 && !memcmp(bytes, sample + 92, count));

    // 不解码的 VT_BLOB 和已知类型同组。增删旁边的值，原始字节也必须还在。
    memcpy(bytes, sample, sizeof(sample));
    bytes[133] = VT_BLOB;
    bytes[137] = 8;
    TRY(load(persist, bytes, sizeof(bytes)));
    PROPERTYKEY sibling = PKEY_AppUserModel_ID;
    sibling.pid = 99;
    v.vt = VT_CLSID;
    v.puuid = &other.fmtid;
    TRY(IPropertyStore_SetValue(store, &sibling, &v));
    PropVariantClear(&got);
    TRY(IPropertyStore_GetValue(store, &sibling, &got));
    CHECK(got.vt == VT_CLSID && got.puuid && IsEqualGUID(got.puuid, &other.fmtid));
    v.vt = VT_I4;
    v.lVal = -20;
    TRY(IPropertyStore_SetValue(store, &sibling, &v));
    PropVariantClear(&got);
    TRY(IPropertyStore_GetValue(store, &sibling, &got));
    CHECK(got.vt == VT_I4 && got.lVal == -20);
    v.vt = VT_EMPTY;
    TRY(IPropertyStore_SetValue(store, &sibling, &v));
    TRY(IPropertyStore_Commit(store));
    TRY(IPersistStream_Save(persist, stream, FALSE));
    TRY(IStream_Seek(stream, tail, STREAM_SEEK_END, NULL));
    BYTE saved[sizeof(sample)];
    TRY(IStream_Read(stream, saved, sizeof(saved), &count));
    CHECK(count == sizeof(sample) - 92 && !memcmp(saved, bytes + 92, count));
    puts("opaque checked");

    // 换成没有附加块的快捷方式，不能读到上一份的值。
    TRY(load(persist, sample, sizeof(sample)));
    memset(bytes + 76, 0, 4);
    TRY(load(persist, bytes, 80));
    check_id(store, NULL);

    // 底座保护测试。坏的附加块不能串用上一本，具体 HRESULT 和真机分开问。
    static const unsigned bad[] = {92,100,104,124,137,148,149,153};
    for (unsigned i = 0; i < ARRAYSIZE(bad); i++) {
        TRY(load(persist, sample, sizeof(sample)));
        memcpy(bytes, sample, sizeof(sample));
        bytes[bad[i]] = 0xff;
        HRESULT hr = load(persist, bytes, sizeof(bytes));
        PropVariantClear(&got);
        HRESULT read = IPropertyStore_GetValue(store, &PKEY_AppUserModel_ID, &got);
        printf("offset=%u load=%08lx get=%08lx type=%u\n", bad[i], hr, read, got.vt);
        CHECK(FAILED(hr) || FAILED(read) || got.vt == VT_EMPTY);
    }
    TRY(load(persist, sample, sizeof(sample)));
    TRY(load(persist, sample, sizeof(sample) - 9));
    check_id(store, NULL);
done:
    PropVariantClear(&got);
    if (stream) IStream_Release(stream);
    if (persist) IPersistStream_Release(persist);
    if (store) IPropertyStore_Release(store);
}

int main(void)
{
    WCHAR dir[MAX_PATH], tmp[MAX_PATH], file[MAX_PATH];
    if (FAILED(CoInitializeEx(NULL, COINIT_APARTMENTTHREADED))) return 2;
    DWORD len = GetTempPathW(ARRAYSIZE(dir), dir);
    if (!len || len >= ARRAYSIZE(dir) || !GetTempFileNameW(dir, L"lnk", 0, tmp)) return 2;
    // 先拿空文件，再改成 .lnk。遇同名就停，不覆盖别人的快捷方式。
    if (wcslen(tmp) + 4 >= ARRAYSIZE(file) || !MoveFileW(tmp, wcscat(wcscpy(file, tmp), L".lnk"))) {
        DeleteFileW(tmp);
        CoUninitialize();
        return 2;
    }
    roundtrip(file);
    CHECK(DeleteFileW(file));
    fixture();
    CoUninitialize();
    printf("linkprops errors=%u\n", errors);
    return errors != 0;
}
