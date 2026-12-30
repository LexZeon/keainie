// SPDX-License-Identifier: MIT
// 微软 OleGetIconOfFile、OleGetIconOfClass、DefaultIcon、OleMetafilePictFromIconAndLabel。
// -lole32 -lgdi32 -ladvapi32。只在底座用 -DSTUBICON_FIXTURE 建临时类，检查图元文件，不显示。
#include <windows.h>
#include <ole2.h>
#include <stdio.h>

#ifdef STUBICON_FIXTURE
static BOOL read_picture(HGLOBAL h)
{
    METAFILEPICT *picture;
    BOOL ok = FALSE;
    if (!h) return FALSE;
    if ((picture = GlobalLock(h)))
    {
        ok = picture->mm == MM_ANISOTROPIC && picture->hMF && GetMetaFileBitsEx(picture->hMF, 0, NULL);
        DeleteMetaFile(picture->hMF);
        GlobalUnlock(h);
    }
    GlobalFree(h);
    return ok;
}
#endif

int main(void)
{
    CLSID id;
    HGLOBAL image;
    if (FAILED(CoCreateGuid(&id))) return 1;
    image = OleGetIconOfClass(&id, NULL, FALSE);
    printf("icon/missing %d\n", !image);
#ifdef STUBICON_FIXTURE
    WCHAR file[] = L"sample.stubicon";
    HANDLE h = CreateFileW(file, GENERIC_WRITE, 0, NULL, CREATE_NEW, FILE_ATTRIBUTE_NORMAL, NULL);
    if (h == INVALID_HANDLE_VALUE) return 5;
    CloseHandle(h);
    printf("icon/null %d\n", !OleGetIconOfFile(NULL, TRUE));
    printf("icon/file %d\n", read_picture(OleGetIconOfFile(file, TRUE)));
    printf("icon/document %d\n", read_picture(OleGetIconOfFile(file, FALSE)));
    DeleteFileW(file);
    WCHAR path[64] = L"CLSID\\", source[MAX_PATH];
    DWORD created;
    HKEY key, icon;
    if (!StringFromGUID2(&id, path+6, 58) || !GetSystemDirectoryW(source, MAX_PATH-20)) return 2;
    lstrcatW(source, L"\\shell32.dll,0");
    if (RegCreateKeyExW(HKEY_CLASSES_ROOT, path, 0, NULL, REG_OPTION_VOLATILE, KEY_ALL_ACCESS,
                        NULL, &key, &created)) return 3;
    if (created != REG_CREATED_NEW_KEY) { RegCloseKey(key); return 4; }
    if (!RegSetValueExW(key, NULL, 0, REG_SZ, (BYTE *)L"Sample", sizeof(L"Sample")) &&
        !RegCreateKeyExW(key, L"DefaultIcon", 0, NULL, REG_OPTION_VOLATILE, KEY_SET_VALUE, NULL, &icon, NULL))
    {
        if (!RegSetValueExW(icon, NULL, 0, REG_SZ, (BYTE *)source, (lstrlenW(source)+1)*sizeof(WCHAR)))
        {
            printf("icon/label %d\n", read_picture(OleGetIconOfClass(&id, L"Test", FALSE)));
            printf("icon/type %d\n", read_picture(OleGetIconOfClass(&id, NULL, TRUE)));
        }
        RegCloseKey(icon);
        RegDeleteKeyW(key, L"DefaultIcon");
    }
    RegCloseKey(key);
    RegDeleteKeyW(HKEY_CLASSES_ROOT, path);
#endif
    return 0;
}
