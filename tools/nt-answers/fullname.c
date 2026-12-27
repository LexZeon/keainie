// SPDX-License-Identifier: MIT
// 照字体的完整名（「Arial Bold」）建字体，再问它叫什么、拿到 DirectWrite 里：libass（mpv、Aegisub、HandBrake 烧字幕）这样找字体，
// 问回来的名字和要的不一样就不收。每个字体族列出来的每一个（同一个完整名只看头一条，真 Windows 还列「Arial Baltic」这些别名）：
// 完整名、式样名、建了以后 GetTextFace 答的、OUTLINETEXTMETRIC 里的三个名字、CreateFontFaceFromHdc 成没成、那个字体面的几个名字、
// 系统字体集认不认得回它（GetFontFromFontFace）。另外几格：照族名加粗建的、名字大小写不同的、没有的名字、程序自己带来的（内存、文件）。
#define COBJMACROS
#include <initguid.h>
#include <windows.h>
#include <dwrite_3.h>
#include <stdio.h>
#include <wchar.h>

static IDWriteGdiInterop *interop;
static HDC dc;
static IDWriteFontCollection *collection;

static void face_of(const char *row)
{
    IDWriteFontFace *face = NULL;
    HRESULT hr = IDWriteGdiInterop_CreateFontFaceFromHdc(interop, dc, &face);
    printf("%s/face\t%08lx", row, hr);
    if (!face) {
        printf("\n");
        return;
    }
    IDWriteFontFace3 *three = NULL;
    if (SUCCEEDED(IDWriteFontFace_QueryInterface(face, &IID_IDWriteFontFace3, (void **)&three)) && three) {
        static const DWRITE_INFORMATIONAL_STRING_ID ids[] = {DWRITE_INFORMATIONAL_STRING_WIN32_FAMILY_NAMES,
            DWRITE_INFORMATIONAL_STRING_FULL_NAME, DWRITE_INFORMATIONAL_STRING_POSTSCRIPT_NAME};
        printf(" weight=%d stretch=%d style=%d", IDWriteFontFace3_GetWeight(three), IDWriteFontFace3_GetStretch(three), IDWriteFontFace3_GetStyle(three));
        for (int i = 0; i < 3; i++) {
            IDWriteLocalizedStrings *names = NULL;
            BOOL exists = FALSE;
            WCHAR name[100] = L"";
            hr = IDWriteFontFace3_GetInformationalStrings(three, ids[i], &names, &exists);
            if (SUCCEEDED(hr) && exists && names) IDWriteLocalizedStrings_GetString(names, 0, name, 100);
            printf(" | %lx %d %ls", hr, exists, name);
            if (names) IDWriteLocalizedStrings_Release(names);
        }
        IDWriteFontFace3_Release(three);
    } else {
        printf(" 没有 IDWriteFontFace3");
    }
    IDWriteFont *font = NULL;
    hr = IDWriteFontCollection_GetFontFromFontFace(collection, face, &font);
    printf("\n%s/found\t%08lx weight=%d simulations=%d\n", row, hr, font ? IDWriteFont_GetWeight(font) : 0, IDWriteFontFace_GetSimulations(face));
    if (font) IDWriteFont_Release(font);
    IDWriteFontFace_Release(face);
}

static void make(const char *row, const LOGFONTW *lf)
{
    WCHAR name[LF_FACESIZE] = L"";
    HFONT font = CreateFontIndirectW(lf);
    HGDIOBJ old = SelectObject(dc, font);
    int size = GetTextFaceW(dc, LF_FACESIZE, name);
    printf("%s/text_face\t%d %ls\n", row, size, name);
    UINT need = GetOutlineTextMetricsW(dc, 0, NULL);
    OUTLINETEXTMETRICW *otm = calloc(1, need + 16);
    if (need && GetOutlineTextMetricsW(dc, need, otm)) {
        const char *base = (const char *)otm;
        printf("%s/otm\t%ls | %ls | %ls | weight=%ld italic=%d\n", row, (const WCHAR *)(base + (ULONG_PTR)otm->otmpFamilyName),
               (const WCHAR *)(base + (ULONG_PTR)otm->otmpFaceName), (const WCHAR *)(base + (ULONG_PTR)otm->otmpStyleName),
               otm->otmTextMetrics.tmWeight, otm->otmTextMetrics.tmItalic != 0);
    } else {
        printf("%s/otm\t没有\n", row);
    }
    free(otm);
    face_of(row);
    SelectObject(dc, old);
    DeleteObject(font);
}

// 自己造的最小字体（和 w_memfont.h 里的是同一份），家族叫 KQone
static const DWORD KQONE[] = {
    0x00000100, 0x80000a00, 0x20000300, 0x322f534f, 0x95522b4a, 0x28010000, 0x60000000, 0x70616d63,
    0x5c007500, 0x98010000, 0x3c000000, 0x66796c67, 0x40b84545, 0xe0010000, 0x4e000000, 0x64616568,
    0xd7429b62, 0xac000000, 0x36000000, 0x61656868, 0x5703a606, 0xe4000000, 0x24000000, 0x78746d68,
    0x96006608, 0x88010000, 0x10000000, 0x61636f6c, 0x27003400, 0xd4010000, 0x0a000000, 0x7078616d,
    0x06000600, 0x08010000, 0x20000000, 0x656d616e, 0xf41c7604, 0x30020000, 0x7c000000, 0x74736f70,
    0x24002e00, 0xac020000, 0x2a000000, 0x00000100, 0x00000100, 0x23bdc198, 0xf53c0f5f, 0xe8030300,
    0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x38ff0000, 0xbc028403, 0x06000000, 0x00000200,
    0x00000000, 0x00000100, 0x38ff2003, 0xe8030000, 0x32000000, 0x01008403, 0x00000000, 0x00000000,
    0x00000000, 0x04000000, 0x00000100, 0x04000400, 0x00000100, 0x02000000, 0x00000000, 0x00000000,
    0x00000000, 0x00000000, 0x19020300, 0x05009001, 0x00000400, 0x00000000, 0x00000000, 0x00000000,
    0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000100, 0x00000000, 0x00000000,
    0x454b0000, 0x40004941, 0x42002000, 0x38ff2003, 0x84030000, 0x00002c01, 0x00000100, 0xf4010000,
    0x0000bc02, 0x00002000, 0x3200f401, 0x0000fa00, 0x6400e803, 0x00009001, 0x02000000, 0x03000000,
    0x14000000, 0x01000300, 0x14000000, 0x28000400, 0x06000000, 0x01000400, 0x20000200, 0xffff4200,
    0x20000000, 0xffff4100, 0xc1ffe1ff, 0x00000100, 0x00000000, 0x0d000000, 0x1a000d00, 0x00002700,
    0x32000100, 0xc2010000, 0x0300bc02, 0x11330000, 0x01321121, 0xfdbc0290, 0x01000044, 0x00006400,
    0xbc028403, 0x00000300, 0x11211133, 0x02200364, 0x0044fdbc, 0x00000100, 0x2c0138ff, 0x03002c01,
    0x11150000, 0x2c011121, 0xfef401c8, 0x0000000c, 0x06000000, 0x03004e00, 0x09040100, 0x0a000100,
    0x03000000, 0x09040100, 0x0e000200, 0x03000a00, 0x09040100, 0x0a000300, 0x03000000, 0x09040100,
    0x0a000400, 0x03000000, 0x09040100, 0x16000500, 0x03001800, 0x09040100, 0x0a000600, 0x4b000000,
    0x6f005100, 0x65006e00, 0x65005200, 0x75006700, 0x61006c00, 0x56007200, 0x72006500, 0x69007300,
    0x6e006f00, 0x31002000, 0x30002e00, 0x00000200, 0x00000000, 0x00000000, 0x00000000, 0x00000000,
    0x00000000, 0x00000000, 0x00000000, 0x00000400, 0x24000300, 0x00002500,
};

static const char *family;
static int count;
static WCHAR seen[64][LF_FULLFACESIZE];

static int CALLBACK each(const LOGFONTW *lf, const TEXTMETRICW *metrics, DWORD type, LPARAM extra)
{
    const ENUMLOGFONTW *one = (const ENUMLOGFONTW *)lf;
    char row[100];
    (void)metrics;
    (void)extra;
    for (int i = 0; i < count; i++)
        if (!wcscmp(seen[i], one->elfFullName)) return 1;
    if (count == 64) return 0;
    wcscpy(seen[count], one->elfFullName);
    snprintf(row, sizeof(row), "FullName/%s_%d", family, count++);
    printf("%s/listed\t%ls | %ls | %ls | weight=%ld italic=%d type=%lx\n", row, lf->lfFaceName, one->elfFullName, one->elfStyle,
           lf->lfWeight, lf->lfItalic != 0, type);
    LOGFONTW by_full = *lf;
    wcsncpy(by_full.lfFaceName, one->elfFullName, LF_FACESIZE - 1);
    by_full.lfFaceName[LF_FACESIZE - 1] = 0;
    make(row, &by_full);
    return 1;
}

int main(void)
{
    static const struct { const char *row; const WCHAR *name; } families[] = {
        {"arial", L"Arial"}, {"times", L"Times New Roman"}, {"courier", L"Courier New"}, {"segoe", L"Segoe UI"}, {"lower", L"arial"},
        {"by_full", L"Arial Bold"}, {"none", L"No Such Font"}, {"empty", L""}};
    static const struct { const char *row; const WCHAR *name; int weight, italic; } made[] = {
        {"bold", L"Arial", 700, 0}, {"bold_italic", L"Arial", 700, 1}, {"full", L"Arial Bold", 400, 0}, {"full_bold", L"Arial Bold", 700, 0},
        {"full_lower", L"arial bold", 400, 0}, {"full_italic", L"Arial Bold Italic", 400, 0}, {"dash", L"Arial-BoldMT", 400, 0},
        {"nothing", L"No Such Font", 400, 0}, {"shell", L"MS Shell Dlg", 400, 0}, {"helv", L"Helv", 400, 0}};
    IDWriteFactory *factory = NULL;
    HDC screen = GetDC(NULL);
    dc = CreateCompatibleDC(screen);
    ReleaseDC(NULL, screen);
    DWriteCreateFactory(DWRITE_FACTORY_TYPE_ISOLATED, &IID_IDWriteFactory, (IUnknown **)&factory);
    IDWriteFactory_GetGdiInterop(factory, &interop);
    IDWriteFactory_GetSystemFontCollection(factory, &collection, FALSE);
    for (int i = 0; i < (int)(sizeof(families) / sizeof(*families)); i++) {
        family = families[i].row;
        count = 0;
        EnumFontFamiliesW(dc, families[i].name, each, 0);
        printf("FullName/%s\t%d\n", family, count);
    }
    for (int i = 0; i < (int)(sizeof(made) / sizeof(*made)); i++) {
        LOGFONTW lf = {.lfHeight = -20, .lfWeight = made[i].weight, .lfItalic = made[i].italic, .lfCharSet = DEFAULT_CHARSET};
        char row[60];
        wcscpy(lf.lfFaceName, made[i].name);
        snprintf(row, sizeof(row), "FullName/made_%s", made[i].row);
        make(row, &lf);
    }
    // 程序自己带来的：内存里来的，再是文件里来的
    DWORD fonts = 0;
    HANDLE memory = AddFontMemResourceEx((void *)KQONE, sizeof(KQONE), NULL, &fonts);
    LOGFONTW own = {.lfHeight = -20, .lfWeight = 400, .lfCharSet = DEFAULT_CHARSET, .lfFaceName = L"KQone"};
    make("FullName/own_memory", &own);
    own.lfWeight = 700;
    own.lfItalic = 1;
    make("FullName/own_made_up", &own);
    RemoveFontMemResourceEx(memory);
    WCHAR path[MAX_PATH];
    GetTempPathW(MAX_PATH, path);
    wcscat(path, L"kqone-fullname.ttf");
    HANDLE file = CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    DWORD wrote;
    WriteFile(file, KQONE, sizeof(KQONE), &wrote, NULL);
    CloseHandle(file);
    AddFontResourceExW(path, FR_PRIVATE, NULL);
    make("FullName/own_file", &own);
    RemoveFontResourceExW(path, FR_PRIVATE, NULL);
    DeleteFileW(path);
    return 0;
}
