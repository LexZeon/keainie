/* bcp47mrm.dll 的两个函数：哪些语言标记算写得对，一个语言离一串里最近的有多远。
 * 照公开文档「IsWellFormedTag」「GetDistanceOfClosestLanguageInList」写的考题；答案是真 Windows 的。
 * SPDX-License-Identifier: MIT */
#include <windows.h>
#include <stdio.h>

int main(void)
{
    static const WCHAR *const tags[] = { L"en", L"en-US", L"EN-us", L"zh-Hans-CN", L"zh-Hant", L"zh-cmn-Hans-CN", L"zh-yue", L"sr-Latn-RS", L"de-CH-1901", L"sl-rozaj-biske", L"es-419", L"de-DE-u-co-phonebk",
        L"en-a-bbb-x-a-ccc", L"x-whatever", L"x", L"x-", L"x-a", L"i-klingon", L"i-default", L"en-GB-oed", L"sgn-BE-FR", L"qps-ploc", L"qps-plocm", L"und", L"mul", L"root", L"english", L"abcdefgh", L"abcdefghi", L"a", L"1", L"12", L"e1",
        L"", L"-", L"en-", L"-en", L"en--US", L"en_US", L"en-US-", L"en US", L"en-U", L"en-USA", L"en-U1", L"en-41", L"en-4190", L"en-abcd", L"en-abcde", L"en-abcdefghi", L"en-US-US", L"en-Latn-Latn", L"en-US-Latn", L"en-u", L"en-u-", L"en-u-a", L"en-u-ab",
        L"en-a-bb-a-cc", L"en-a-bb-b-cc", L"de-1901-1901", L"en-x", L"en-x-a", L"en-x-abcdefghi", L"zh-cmn-yue-gan", L"zh-cmn-yue-gan-hak", L"abcd-cmn", L"zh-min-nan", L"art-lojban", L"en-0-abc", L"en-9-abc", L"\x4e2d\x6587", L"e\x00f1", L"en\x2013US", L" en", L"en-US,fr", L"en-US;fr", L"*", L"en-*",
        L"en-aaaaa-bbbbb-ccccc-ddddd-eeeee-fffff-ggggg-hhhhh-iiiii-jjjjj-kkkkk-lllll-mmmmm-nnnnn", L"en-x-aaaaaaaa-aaaaaaaa-aaaaaaaa-aaaaaaaa-aaaaaaaa-aaaaaaaa-aaaaaaaa-aaaaaaaa-aaaaaaaa-aaaaaaaa" };
    static const struct { const WCHAR *one, *list; WCHAR by; } far_[] = { { L"en-US", L"en-US", ';' }, { L"en-US", L"en-GB", ';' }, { L"en-US", L"en", ';' }, { L"en", L"en-US", ';' }, { L"en-US", L"fr-FR", ';' }, { L"en-US", L"fr-FR;en-GB", ';' },
        { L"en-US", L"fr-FR;de-DE;en-US", ';' }, { L"zh-CN", L"zh-TW", ';' }, { L"zh-CN", L"zh-Hans", ';' }, { L"zh-CN", L"zh-Hant", ';' }, { L"zh-HK", L"zh-TW", ';' }, { L"pt-PT", L"pt-BR", ';' }, { L"es-MX", L"es-419;es-ES", ';' }, { L"es-MX", L"es-ES", ';' },
        { L"en-US", L"", ';' }, { L"", L"en-US", ';' }, { L"en-US", L"en-US,fr-FR", ',' }, { L"en-US", L"en-US,fr-FR", ';' }, { L"en_US", L"en-US", ';' }, { L"en-US", L"EN-us", ';' }, { L"und", L"en-US", ';' }, { L"en-US", L"und", ';' }, { L"x", L"en", ';' } };
    HMODULE m = LoadLibraryW(L"bcp47mrm.dll"); unsigned i;
    BOOLEAN (WINAPI *well)(const WCHAR *) = (void *)GetProcAddress(m, "IsWellFormedTag");
    HRESULT (WINAPI *closest)(const WCHAR *, const WCHAR *, WCHAR, double *) = (void *)GetProcAddress(m, "GetDistanceOfClosestLanguageInList");
    setvbuf(stdout, NULL, _IONBF, 0);
    printf("there: %d %d %d\n", !!m, !!well, !!closest);
    if (well) for (i = 0; i < sizeof tags / sizeof tags[0]; i++) { const WCHAR *w; printf("\""); for (w = tags[i]; *w; w++) if (*w < 127) printf("%c", *w); else printf("\\%04x", *w); printf("\" %d\n", well(tags[i])); }
    if (closest) for (i = 0; i < sizeof far_ / sizeof far_[0]; i++) { double d = -7; HRESULT hr = closest(far_[i].one, far_[i].list, far_[i].by, &d); printf("%ls in \"%ls\" by %lc: %08lx %.4f\n", far_[i].one, far_[i].list, far_[i].by, (long)hr, d); }
    if (well) printf("nothing %d\n", well(NULL));
    return 0;
}
