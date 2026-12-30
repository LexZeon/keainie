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

#include "kqone.h"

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
