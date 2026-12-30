// SPDX-License-Identifier: MIT
// 微软 Learn SHCreateItemWithParent、SHCreateDataObject、SHRegSetPathA/W。
// -lshell32 -lshlwapi -lole32 -luuid -ladvapi32 -luser32
#define _WIN32_WINNT 0x0602
#define COBJMACROS
#include <windows.h>
#include <shlobj.h>
#include <shlwapi.h>
#include <stdio.h>

static void paths(void)
{
    HKEY key, child;
    WCHAR sub[80], path[MAX_PATH], raw[MAX_PATH], expanded[MAX_PATH];
    char text[MAX_PATH];
    DWORD created, size, type;
    LONG status;

    /* 只用本次新建的易失键。直接读原值核对类型、长度和末尾零。 */
    swprintf(sub, 80, L"Software\\StubShell-%lu-%lu", GetCurrentProcessId(), GetTickCount());
    if (RegCreateKeyExW(HKEY_CURRENT_USER, sub, 0, NULL, REG_OPTION_VOLATILE, KEY_ALL_ACCESS,
                        NULL, &key, &created)) return;
    if (created != REG_CREATED_NEW_KEY) { RegCloseKey(key); return; }
    if (RegCreateKeyExW(key, L"test", 0, NULL, REG_OPTION_VOLATILE, KEY_ALL_ACCESS,
                        NULL, &child, NULL)) goto done;
    ExpandEnvironmentStringsW(L"%SystemRoot%\\System32", path, MAX_PATH);
    status = SHRegSetPathW(key, L"test", L"path", path, 0);
    size = sizeof(raw);
    printf("path/w %d\n", !status && !RegQueryValueExW(child, L"path", NULL, &type, (BYTE *)raw, &size)
           && type == REG_EXPAND_SZ && size == sizeof(L"%SystemRoot%\\System32")
           && !wcsicmp(raw, L"%SystemRoot%\\System32"));
    printf("path/read %d\n", !SHRegGetPathW(key, L"test", L"path", expanded, 0) && !wcsicmp(expanded, path));
    status = SHRegSetPathA(key, "test", "literal", "Q:\\plain", 0);
    size = sizeof(text);
    printf("path/a %d\n", !status && !RegQueryValueExA(child, "literal", NULL, &type, (BYTE *)text, &size)
           && type == REG_SZ && size == sizeof("Q:\\plain") && !memcmp(text, "Q:\\plain", size));
    printf("path/no-create %d\n", SHRegSetPathW(key, L"absent", L"path", path, 0) != ERROR_SUCCESS
           && RegDeleteKeyW(key, L"absent") == ERROR_FILE_NOT_FOUND);
    RegCloseKey(child);
    RegDeleteKeyW(key, L"test");
    RegDeleteKeyW(key, L"absent");
done:
    RegCloseKey(key);
    RegDeleteKeyW(HKEY_CURRENT_USER, sub);
}

/* 微软 SHCreateDataObject、IDataObject::EnumFormatEtc。
 * 内层额外给一个字节，放掉调用方的引用后，外层仍能取到它和默认格式。 */
static void extra(PCIDLIST_ABSOLUTE parent, PCUITEMID_CHILD child, IDataObject *inner)
{
    FORMATETC fmt = {CF_PRIVATEFIRST, NULL, DVASPECT_CONTENT, -1, TYMED_HGLOBAL}, next;
    STGMEDIUM medium = {TYMED_HGLOBAL};
    IDataObject *outer = NULL;
    IEnumFORMATETC *list;
    BYTE *p;
    unsigned custom = 0, drop = 0;
    medium.hGlobal = GlobalAlloc(GMEM_MOVEABLE, 1);
    if (medium.hGlobal && (p = GlobalLock(medium.hGlobal)))
    {
        *p = 0x61;
        GlobalUnlock(medium.hGlobal);
        if (SUCCEEDED(IDataObject_SetData(inner, &fmt, &medium, TRUE)))
        {
            medium.hGlobal = NULL;
            SHCreateDataObject(parent, 1, &child, inner, &IID_IDataObject, (void **)&outer);
        }
    }
    if (medium.hGlobal) GlobalFree(medium.hGlobal);
    IDataObject_Release(inner);
    printf("item/inner %d\n", outer != NULL);
    if (!outer) return;
    printf("item/query %d\n", IDataObject_QueryGetData(outer, &fmt) == S_OK);
    if (IDataObject_GetData(outer, &fmt, &medium) == S_OK)
    {
        p = GlobalLock(medium.hGlobal);
        printf("item/byte %d\n", p && *p == 0x61);
        if (p) GlobalUnlock(medium.hGlobal);
        ReleaseStgMedium(&medium);
    }
    if (IDataObject_EnumFormatEtc(outer, DATADIR_GET, &list) == S_OK)
    {
        while (IEnumFORMATETC_Next(list, 1, &next, NULL) == S_OK)
        {
            if (next.cfFormat == CF_PRIVATEFIRST) custom++;
            if (next.cfFormat == CF_HDROP) drop++;
            CoTaskMemFree(next.ptd);
        }
        IEnumFORMATETC_Release(list);
    }
    printf("item/formats %d\n", custom == 1 && drop == 1);
    IDataObject_Release(outer);
}

static void items(void)
{
    PIDLIST_ABSOLUTE full = NULL, parent = NULL;
    PCUITEMID_CHILD child;
    IShellFolder *folder = NULL;
    IShellItem *item = NULL;
    IDataObject *data = NULL;
    WCHAR path[MAX_PATH], *result = NULL;
    HRESULT hr;
    FORMATETC fmt = {CF_HDROP, NULL, DVASPECT_CONTENT, -1, TYMED_HGLOBAL};
    STGMEDIUM medium;

    GetSystemDirectoryW(path, MAX_PATH);
    if (FAILED(SHParseDisplayName(path, NULL, &full, 0, NULL))) return;
    if (FAILED(SHBindToParent(full, &IID_IShellFolder, (void **)&folder, &child))) goto done;
    parent = ILClone(full);
    if (!parent || !ILRemoveLastID(parent)) goto done;
    hr = SHCreateItemWithParent(parent, NULL, child, &IID_IShellItem, (void **)&item);
    printf("item/id %d\n", hr == S_OK && SUCCEEDED(IShellItem_GetDisplayName(item, SIGDN_FILESYSPATH, &result))
           && !wcsicmp(result, path));
    CoTaskMemFree(result);
    if (item) IShellItem_Release(item);
    item = NULL;
    result = NULL;
    hr = SHCreateItemWithParent(NULL, folder, child, &IID_IShellItem, (void **)&item);
    printf("item/folder %d\n", hr == S_OK && SUCCEEDED(IShellItem_GetDisplayName(item, SIGDN_FILESYSPATH, &result))
           && !wcsicmp(result, path));
    CoTaskMemFree(result);
    if (item) IShellItem_Release(item);
    hr = SHCreateItemWithParent(parent, NULL, child, &IID_IStream, (void **)&item);
    printf("item/iid %d\n", hr == E_NOINTERFACE && !item);
    hr = SHCreateDataObject(parent, 1, &child, NULL, &IID_IDataObject, (void **)&data);
    if (hr == S_OK && SUCCEEDED(IDataObject_GetData(data, &fmt, &medium)))
    {
        WCHAR file[MAX_PATH];
        printf("item/drop %d\n", DragQueryFileW((HDROP)medium.hGlobal, 0, file, MAX_PATH) && !wcsicmp(file, path));
        ReleaseStgMedium(&medium);
    }
    else printf("item/drop 0\n");
    if (data) extra(parent, child, data);
done:
    if (folder) IShellFolder_Release(folder);
    ILFree(parent);
    ILFree(full);
}

int main(void)
{
    if (FAILED(CoInitialize(NULL))) return 1;
    paths();
    items();
    CoUninitialize();
    return 0;
}
