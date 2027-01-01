// SPDX-License-Identifier: MIT
// 自己翻 C:\Windows\Fonts 认字体的程序（Rust 的 fontdb、egui、Bevy、Lapce，很多游戏引擎）看得到什么：每个文件里几个字体，
// 各叫什么（OpenType 规格「name — Naming Table」1、2、4、6、16、17 号，美国英语那份，另数有几种语言写了 1 号），粗细、几个标志、每格多少、行高。
// 用法：fontfiles <段>；段：list 有哪些文件；names 名字；marks 粗细、标志、行高（行高写成一个字高的百分之几，
// 各个字体一个字高分多少格不一样）；local 别的语言里的家族名；keys 登记表里每个文件登记成什么名字
#include <stdio.h>
#include <string.h>
#include <stdlib.h>
#include <windows.h>

static const char *const wanted[] = {
    "segoeui.ttf", "segoeuib.ttf", "segoeuii.ttf", "segoeuiz.ttf", "segoeuil.ttf", "segoeuisl.ttf", "seguisb.ttf", "seguisym.ttf", "seguiemj.ttf",
    "consola.ttf", "consolab.ttf", "consolai.ttf", "consolaz.ttf", "lucon.ttf", "msyh.ttc", "msyhbd.ttc", "msyhl.ttc", "simsun.ttc", "simhei.ttf",
    "simkai.ttf", "simfang.ttf", "Deng.ttf", "Dengb.ttf", "msgothic.ttc", "meiryo.ttc", "YuGothR.ttc", "YuGothM.ttc", "YuGothB.ttc", "malgun.ttf", "malgunbd.ttf",
    "gulim.ttc", "msjh.ttc", "msjhbd.ttc", "mingliub.ttc", "calibri.ttf", "cambria.ttc", "arial.ttf", "micross.ttf", "marlett.ttf", "symbol.ttf", "l_10646.ttf", "SegUIVar.ttf", "CascadiaMono.ttf",
};
static BYTE *data;
static DWORD size;
static unsigned int u16_at(DWORD at) { return at + 2 <= size ? data[at] << 8 | data[at + 1] : 0; }
static DWORD u32_at(DWORD at) { return u16_at(at) << 16 | u16_at(at + 2); }
static DWORD table(DWORD face, const char *tag, DWORD *length)
{
    unsigned int i, n = u16_at(face + 4);
    for (i = 0; i < n; ++i) if (!memcmp(data + face + 12 + i * 16, tag, 4)) { if (length) *length = u32_at(face + 12 + i * 16 + 12); return u32_at(face + 12 + i * 16 + 8); }
    return 0;
}
static int name_of(DWORD face, unsigned int id, WCHAR *out, int *languages)
{
    DWORD at = table(face, "name", NULL), text = at + u16_at(at + 4);
    unsigned int i, n = u16_at(at + 2), k, found = 0;
    *languages = 0;
    for (i = 0; at && i < n; ++i)
    {
        DWORD r = at + 6 + i * 12;
        if (u16_at(r) != 3 || u16_at(r + 2) == 2 || u16_at(r + 6) != id) continue; /* 2 是日文旧编码又写一份的 */
        ++*languages;
        if (u16_at(r + 4) != 0x409) continue;
        for (k = 0; k < u16_at(r + 8) / 2 && k < 127; ++k) out[k] = u16_at(text + u16_at(r + 10) + k * 2);
        out[k] = 0;
        found = 1;
    }
    return found;
}
static void show(const WCHAR *text);
/* 家族名（1 号）在英语以外的语言里是什么 */
static void local_names(DWORD face)
{
    DWORD at = table(face, "name", NULL), text = at + u16_at(at + 4);
    unsigned int i, n = u16_at(at + 2), k;
    for (i = 0; at && i < n; ++i)
    {
        DWORD r = at + 6 + i * 12;
        WCHAR out[128];
        if (u16_at(r) != 3 || u16_at(r + 2) == 2 || u16_at(r + 6) != 1 || u16_at(r + 4) == 0x409) continue;
        for (k = 0; k < u16_at(r + 8) / 2 && k < 127; ++k) out[k] = u16_at(text + u16_at(r + 10) + k * 2);
        out[k] = 0;
        printf(" | %x ", u16_at(r + 4)); show(out);
    }
}
static void show(const WCHAR *text)
{
    char line[512];
    WideCharToMultiByte(CP_UTF8, 0, text, -1, line, sizeof(line), NULL, NULL);
    printf("%s", line);
}

/* 登记表「Fonts」一项里，内容是单子上的文件的那几条 */
static void keys(void)
{
    unsigned int i;
    for (i = 0; i < sizeof(wanted) / sizeof(*wanted); ++i)
    {
        HKEY key;
        DWORD at;
        RegOpenKeyExA(HKEY_LOCAL_MACHINE, "Software\\Microsoft\\Windows NT\\CurrentVersion\\Fonts", 0, KEY_READ, &key);
        for (at = 0;; ++at)
        {
            WCHAR name[512], file[300];
            char plain[300];
            DWORD n = 512, bytes = sizeof(file) - 2, type;
            memset(file, 0, sizeof(file));
            if (RegEnumValueW(key, at, name, &n, NULL, &type, (BYTE *)file, &bytes)) break;
            WideCharToMultiByte(CP_UTF8, 0, file, -1, plain, sizeof(plain), NULL, NULL);
            if (_stricmp(plain, wanted[i])) continue;
            printf("%s = ", wanted[i]); show(name); printf("\n");
        }
        RegCloseKey(key);
    }
}

int main(int argc, char **argv)
{
    const char *what = argc > 1 ? argv[1] : "list";
    static const unsigned int ids[] = {1, 2, 4, 6, 16, 17};
    unsigned int i, f, k;
    setvbuf(stdout, NULL, _IONBF, 0);
    if (!strcmp(what, "keys")) { keys(); TerminateProcess(GetCurrentProcess(), 0); }
    for (i = 0; i < sizeof(wanted) / sizeof(*wanted); ++i)
    {
        char path[MAX_PATH];
        HANDLE file;
        DWORD got;
        unsigned int faces;
        sprintf(path, "C:\\Windows\\Fonts\\%s", wanted[i]);
        file = CreateFileA(path, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_DELETE, NULL, OPEN_EXISTING, 0, NULL);
        if (file == INVALID_HANDLE_VALUE) { if (!strcmp(what, "list")) printf("%s 没有 %lu\n", wanted[i], GetLastError()); continue; }
        size = GetFileSize(file, NULL);
        data = malloc(size);
        ReadFile(file, data, size, &got, NULL);
        CloseHandle(file);
        faces = !memcmp(data, "ttcf", 4) ? u32_at(8) : 1;
        if (!strcmp(what, "list")) printf("%s %u 个字体\n", wanted[i], faces);
        for (f = 0; f < faces && strcmp(what, "list"); ++f)
        {
            DWORD face = !memcmp(data, "ttcf", 4) ? u32_at(12 + f * 4) : 0, os2 = table(face, "OS/2", NULL), head = table(face, "head", NULL), hhea = table(face, "hhea", NULL);
            printf("%s/%u", wanted[i], f);
            if (!strcmp(what, "names")) for (k = 0; k < 6; ++k)
            {
                WCHAR text[128];
                int languages;
                if (name_of(face, ids[k], text, &languages)) { printf(" | %u ", ids[k]); show(text); if (k == 0) printf(" 共%d", languages); }
            }
            else if (!strcmp(what, "local")) local_names(face);
            else
            {
                int per = u16_at(head + 18);
#define PART(at) ((int)(((short)u16_at(at) * 200 + ((short)u16_at(at) < 0 ? -per : per)) / (2 * per)))
                printf(" 粗%u 宽%u 选%x 类%x 样%x 上%d 下%d 空%d 排上%d 排下%d 排空%d 窗上%d 窗下%d", u16_at(os2 + 4), u16_at(os2 + 6), u16_at(os2 + 62), u16_at(os2 + 30), u16_at(head + 44),
                       PART(hhea + 4), PART(hhea + 6), PART(hhea + 8), PART(os2 + 68), PART(os2 + 70), PART(os2 + 72), PART(os2 + 74), PART(os2 + 76));
            }
            printf("\n");
        }
        free(data);
    }
    TerminateProcess(GetCurrentProcess(), 0);
}
