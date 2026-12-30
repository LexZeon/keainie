// SPDX-License-Identifier: MIT
// 微软 AssocGetPerceivedType、Perceived Types。-lshlwapi -lole32 -ladvapi32
// 默认只查扩展名。STUBASSOC_FIXTURE 仅在底座临时环境登记一个易失扩展名。
#define _WIN32_WINNT 0x0601
#include <windows.h>
#include <shlwapi.h>
#include <stdio.h>

static void check(const char *label, const WCHAR *ext, PERCEIVED type, int mask, const WCHAR *name)
{
    WCHAR *out = NULL;
    PERCEIVED result = PERCEIVED_TYPE_UNKNOWN;
    PERCEIVEDFLAG flags = 0;
    HRESULT hr = AssocGetPerceivedType(ext, &result, &flags, &out);
    printf("assoc/%s %d\n", label, hr == S_OK && type == result && (flags & mask) == mask &&
           out && !lstrcmpiW(out, name));
    CoTaskMemFree(out);
}

int main(void)
{
    PERCEIVED type = PERCEIVED_TYPE_UNKNOWN;
    PERCEIVEDFLAG flags = 0;
    check("jpg", L".jpg", PERCEIVED_TYPE_IMAGE, PERCEIVEDFLAG_HARDCODED, L"image");
    check("gif", L".GIF", PERCEIVED_TYPE_IMAGE, PERCEIVEDFLAG_HARDCODED, L"image");
    check("png", L".png", PERCEIVED_TYPE_IMAGE, PERCEIVEDFLAG_HARDCODED, L"image");
    printf("assoc/no-name %d\n", AssocGetPerceivedType(L".bmp", &type, &flags, NULL) == S_OK &&
           type == PERCEIVED_TYPE_IMAGE && (flags & PERCEIVEDFLAG_GDIPLUS));
#ifdef STUBASSOC_FIXTURE
    HKEY key;
    DWORD created;
    WCHAR ext[64];
    swprintf(ext, 64, L".stubassoc%lu", GetCurrentProcessId());
    if (RegCreateKeyExW(HKEY_CLASSES_ROOT, ext, 0, NULL, REG_OPTION_VOLATILE, KEY_SET_VALUE,
                        NULL, &key, &created)) return 1;
    if (created != REG_CREATED_NEW_KEY) { RegCloseKey(key); return 2; }
    AssocGetPerceivedType(ext, &type, &flags, NULL);
    printf("assoc/empty %d\n", type == PERCEIVED_TYPE_UNSPECIFIED && flags == PERCEIVEDFLAG_UNDEFINED);
    if (!RegSetValueExW(key, L"PerceivedType", 0, REG_SZ, (BYTE *)L"text", sizeof(L"text")))
        check("text", ext, PERCEIVED_TYPE_TEXT, PERCEIVEDFLAG_SOFTCODED, L"text");
    if (!RegSetValueExW(key, L"PerceivedType", 0, REG_SZ, (BYTE *)L"mykind", sizeof(L"mykind")))
        check("custom", ext, PERCEIVED_TYPE_CUSTOM, PERCEIVEDFLAG_SOFTCODED, L"mykind");
    RegCloseKey(key);
    RegDeleteKeyW(HKEY_CLASSES_ROOT, ext);
#else
    const WCHAR *ext[] = {L".txt", L".jpeg", L".zip", L".mp4", L".docx", L".stubnoassociation"};
    for (unsigned i = 0; i < sizeof(ext)/sizeof(ext[0]); ++i)
    {
        type = PERCEIVED_TYPE_UNKNOWN;
        flags = 0;
        HRESULT hr = AssocGetPerceivedType(ext[i], &type, &flags, NULL);
        printf("assoc/edge%u %lx %d %lx\n", i, hr, type, flags);
    }
#endif
    return 0;
}
