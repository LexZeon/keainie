/* 按 LOGFONT 挑字体：粗细从哪个数起换成粗的、从哪个数起描粗；字体的全名 */
#define COBJMACROS
#include <initguid.h>
#include <stdio.h>
#include <windows.h>
#include <dwrite.h>
static IDWriteFactory *fac; static IDWriteGdiInterop *gdi; static IDWriteFontCollection *all;
static void one(const WCHAR *name, int w, int it)
{
    LOGFONTW l = {0}; IDWriteFont *f = NULL; HRESULT hr; l.lfHeight = -12; l.lfWeight = w; l.lfItalic = it; l.lfCharSet = DEFAULT_CHARSET; wcscpy(l.lfFaceName, name); hr = IDWriteGdiInterop_CreateFontFromLOGFONT(gdi, &l, &f);
    printf("%ls %d %d: %08lx", name, w, it, hr); if (f) { printf(" %d/%d/%d/%d", IDWriteFont_GetWeight(f), IDWriteFont_GetStretch(f), IDWriteFont_GetStyle(f), IDWriteFont_GetSimulations(f)); } printf("\n");
}
int main(void)
{
    static const WCHAR *const full[] = { L"Segoe UI Italic", L"Segoe UI Bold Italic", L"Segoe UI Light Italic", L"Segoe UI Semibold Italic", L"Arial Italic", L"Arial Bold Italic", L"SegoeUI", L"SegoeUI-Bold", L"ArialMT", L"Arial Black Regular", L"SEGOE UI BOLD" }; int i, k; setvbuf(stdout, NULL, _IONBF, 0);
    DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED, &IID_IDWriteFactory, (IUnknown **)&fac); IDWriteFactory_GetGdiInterop(fac, &gdi);
    for (k = 0; k < 2; k++) { for (i = 540; i <= 710; i += 10) one(L"Arial", i, k); one(L"Arial", 551, k); one(L"Arial", 549, k); one(L"Arial", 601, k); one(L"Arial", 625, k); one(L"Arial", 626, k); one(L"Arial", 650, k); one(L"Arial", 651, k); one(L"Arial", 699, k); one(L"Arial", 849, k); one(L"Arial", 850, k); one(L"Arial", 851, k); one(L"Segoe UI Light", 449, k); one(L"Segoe UI Light", 450, k); one(L"Segoe UI Light", 451, k); one(L"Arial Black", 1049, k); one(L"Arial Black", 1051, k); one(L"Arial Black", 65536, k); one(L"Segoe UI Light", -451, k); }
    for (i = 0; i < 11; i++) for (k = 0; k < 4; k++) one(full[i], k & 2 ? 700 : 0, k & 1); return 0;
}
