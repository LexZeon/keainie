/* SPDX-License-Identifier: MIT
 * Unicode UTS #35 Dates、Numbers，ICU4C udat.h、unum.h、ulocdata.h。
 * 和 icu.c 一样走程序实际加载的 icu.dll。固定 UTC，保留方向符和不换行空格。
 * 第一列是界面语言，第二列是这次取样的地区，不改变程序自己的默认地区。 */
#include <windows.h>
#include <stdio.h>
#include <stdint.h>

#define API(ret, name, args) ret (__cdecl *name) args = (void *)GetProcAddress(lib, #name); if (!name) return 2
static int field(const WCHAR *s, int n, int error)
{
    char text[512];
    if (error > 0 || n <= 0 || n >= 128) return 0;
    int bytes = WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, s, n, text, sizeof text, NULL, NULL);
    if (bytes <= 0) return 0;
    putchar('\t');
    return fwrite(text, 1, bytes, stdout) == (size_t)bytes;
}

int main(void)
{
    HMODULE lib = LoadLibraryA("icu.dll");
    if (!lib) return 1;
    API(void, ulocdata_getCLDRVersion, (unsigned char *, int *));
    API(void *, udat_open, (int, int, const char *, const WCHAR *, int, const WCHAR *, int, int *));
    API(int, udat_format, (void *, double, WCHAR *, int, void *, int *));
    API(int, udat_toPattern, (void *, int8_t, WCHAR *, int, int *));
    API(void, udat_close, (void *));
    API(void *, unum_open, (int, const WCHAR *, int, const char *, void *, int *));
    API(int, unum_formatDouble, (void *, double, WCHAR *, int, void *, int *));
    API(void, unum_close, (void *));
    const char *samples[][2] = {
        {"ar","ar_EG"}, {"cs","cs_CZ"}, {"da","da_DK"}, {"de","de_DE"}, {"el","el_GR"},
        {"en","en_US"}, {"es","es_ES"}, {"fi","fi_FI"}, {"fr","fr_FR"}, {"he","he_IL"},
        {"hi","hi_IN"}, {"hu","hu_HU"}, {"id","id_ID"}, {"it","it_IT"}, {"ja","ja_JP"},
        {"ko","ko_KR"}, {"ms","ms_MY"}, {"nb","nb_NO"}, {"nl","nl_NL"}, {"pl","pl_PL"},
        {"pt","pt_BR"}, {"ro","ro_RO"}, {"ru","ru_RU"}, {"sv","sv_SE"}, {"th","th_TH"},
        {"tr","tr_TR"}, {"uk","uk_UA"}, {"vi","vi_VN"}, {"zh-Hans","zh_CN"}, {"zh-Hant","zh_TW"}
    };
    int error = 0;
    unsigned char version[4] = {0};
    ulocdata_getCLDRVersion(version, &error);
    if (error > 0) return 3;
    printf("CLDR\t%u.%u.%u.%u\n",version[0],version[1],version[2],version[3]);
    for (unsigned i = 0; i < sizeof samples / sizeof *samples; ++i) {
        WCHAR out[128];
        const char *locale = samples[i][1];
        printf("%s\t%s",samples[i][0],locale);
        error = 0;
        /* UDAT_NONE、UDAT_SHORT。2024 年 2 月 29 日 UTC 零点。 */
        void *date = udat_open(-1, 3, locale, L"UTC", -1, NULL, 0, &error);
        if (!date || error > 0) return 4;
        int n = udat_format(date, 1709164800000., out, 128, NULL, &error);
        if (!field(out, n, error)) return 5;
        n = udat_toPattern(date, 0, out, 128, &error);
        udat_close(date);
        if (!field(out, n, error)) return 5;
        /* UNUM_DECIMAL、UNUM_CURRENCY。取三位小数，看货币舍入。 */
        for (int style = 1; style <= 2; ++style) {
            error = 0;
            void *fmt = unum_open(style, NULL, 0, locale, NULL, &error);
            if (!fmt || error > 0) return 6;
            n = unum_formatDouble(fmt, style == 1 ? 1234567.891 : -1234567.891, out, 128, NULL, &error);
            if (!field(out, n, error)) return 7;
            if (style == 2) {
                n = unum_formatDouble(fmt, 1234567.891, out, 128, NULL, &error);
                if (!field(out, n, error)) return 7;
            }
            unum_close(fmt);
        }
        putchar('\n');
    }
    return 0;
}

