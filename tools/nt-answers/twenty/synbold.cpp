// SPDX-License-Identifier: MIT
// bold of a family that has no bold file: how wide, and what it is called
#include <stdio.h>
#include <initializer_list>
#include <windows.h>
#include <objidl.h>
#include <gdiplus.h>
using namespace Gdiplus;
static const wchar_t *const faces[] = { L"Microsoft Sans Serif", L"MS Shell Dlg", L"MS Shell Dlg 2", L"Tahoma", L"Arial", L"Segoe UI", L"Impact", L"Comic Sans MS", L"Webdings" };
int main(int argc, char **argv)
{
    ULONG_PTR token; GdiplusStartupInput input; GdiplusStartup(&token, &input, 0); HDC dc = CreateCompatibleDC(0);
    if (argc > 1 && argv[1][0] == 'g')
        for (const wchar_t *face : faces) for (int size : { -11, -13, -16, -32 }) for (int look = 0; look < 4; look++)
        {
            LOGFONTW lf = { size, 0, 0, 0, look & 1 ? 700 : 400, (BYTE)(look & 2), 0, 0, 1 }; lstrcpyW(lf.lfFaceName, face); HGDIOBJ old = SelectObject(dc, CreateFontIndirectW(&lf));
            TEXTMETRICW tm; SIZE a, b; ABC abc[2]; INT w[3]; wchar_t name[40]; GetTextMetricsW(dc, &tm); GetTextExtentPoint32W(dc, L"Connection", 10, &a); GetTextExtentPoint32W(dc, L"Display", 7, &b); GetTextFaceW(dc, 40, name);
            BOOL ok = GetCharABCWidthsW(dc, 'y', 'y', abc); GetCharWidth32W(dc, 'm', 'n', w);
            printf("gdi %ls %d %s%s: %ls weight %ld overhang %ld ave %ld max %ld height %ld | %ld %ld | y %d %d %u %d | m %d n %d\n", face, size, look & 1 ? "bold" : "plain", look & 2 ? " italic" : "", name, tm.tmWeight, tm.tmOverhang, tm.tmAveCharWidth, tm.tmMaxCharWidth, tm.tmHeight, a.cx, b.cx, ok, abc[0].abcA, abc[0].abcB, abc[0].abcC, w[0], w[1]);
            DeleteObject(SelectObject(dc, old));
        }
    else if (argc > 1 && argv[1][0] == 'w') // a width asked for, the average one of the font among them
        for (const wchar_t *face : { L"Microsoft Sans Serif", L"Tahoma", L"Impact", L"Arial" }) for (int size : { -11, -16, -32 }) for (int look = 0; look < 2; look++)
        {
            int own = 0;
            for (int step = -3; step < 4; step++)
            {
                LOGFONTW lf = { size, step == -3 ? 0 : own + step, 0, 0, look ? 700 : 400, 0, 0, 0, 1 }; lstrcpyW(lf.lfFaceName, face); HGDIOBJ old = SelectObject(dc, CreateFontIndirectW(&lf));
                TEXTMETRICW tm; SIZE a; INT w[2]; GetTextMetricsW(dc, &tm); GetTextExtentPoint32W(dc, L"Connection", 10, &a); GetCharWidth32W(dc, 'm', 'n', w); if (step == -3) own = tm.tmAveCharWidth;
                if (step == -3) printf("width %ls %d %s own: extent %ld m %d n %d\n", face, size, look ? "bold" : "plain", a.cx, w[0], w[1]); else printf("width %ls %d %s own%+d: average moves %ld, extent %ld m %d n %d\n", face, size, look ? "bold" : "plain", step, tm.tmAveCharWidth - own, a.cx, w[0], w[1]);
                DeleteObject(SelectObject(dc, old));
            }
        }
    else if (argc > 1 && argv[1][0] == 'm') // how much wider a made bold is
    {
        Bitmap bitmap(300, 80, PixelFormat32bppARGB); Graphics g(&bitmap); g.SetTextRenderingHint(TextRenderingHintAntiAlias);
        for (const wchar_t *face : { L"Microsoft Sans Serif", L"Impact", L"Webdings", L"Symbol", L"Segoe UI Symbol" }) for (REAL size : { 8.0f, 11.0f, 16.0f, 24.0f, 48.0f, 100.0f, 200.0f })
        {
            FontFamily family(face); RectF a, b, c; StringFormat typographic(StringFormat::GenericTypographic()); Font plain(&family, size, 0, UnitPixel), bold(&family, size, 1, UnitPixel), slant(&family, size, 2, UnitPixel);
            g.MeasureString(L"mmmmmmmmmm", 10, &plain, PointF(0, 0), &typographic, &a); g.MeasureString(L"mmmmmmmmmm", 10, &bold, PointF(0, 0), &typographic, &b); g.MeasureString(L"mmmmmmmmmm", 10, &slant, PointF(0, 0), &typographic, &c);
            printf("made %ls %.0f: plain %.3f bold %+.3f of the em %.5f slanted %+.3f\n", face, size, a.Width, b.Width - a.Width, (b.Width - a.Width) / 10 / size, c.Width - a.Width);
        }
    }
    else if (argc > 1 && argv[1][0] == 's') // which looks a family says it has
        for (const wchar_t *face : { L"Arial", L"Arial Black", L"Microsoft Sans Serif", L"Impact", L"Segoe UI", L"Segoe UI Light", L"Segoe UI Semibold", L"Webdings", L"Wingdings", L"Courier New", L"Marlett", L"Gabriola", L"Sylfaen", L"Consolas", L"Monotype Corsiva" })
        {
            FontFamily family(face); printf("looks %ls: status %d |", face, family.GetLastStatus()); for (int look = 0; look < 16; look++) { Font font(&family, 12, look); printf(" %d%d", family.IsStyleAvailable(look), font.GetLastStatus()); } printf("\n");
        }
    else
    {
        Bitmap bitmap(300, 80, PixelFormat32bppARGB); Graphics g(&bitmap); 
        for (const wchar_t *face : faces) for (int look = 0; look < 4; look++)
        {
            FontFamily family(face); Font font(&family, 8.25f, look); RectF a, b, c; StringFormat typographic(StringFormat::GenericTypographic()); wchar_t name[40] = L"";
            family.GetFamilyName(name); g.MeasureString(L"Connection", 10, &font, PointF(0, 0), &a); g.MeasureString(L"Connection", 10, &font, PointF(0, 0), &typographic, &b); g.MeasureString(L"Display", 7, &font, PointF(0, 0), &typographic, &c);
            g.SetTextRenderingHint(TextRenderingHintSingleBitPerPixelGridFit); g.Clear(Color(255, 255, 255, 255)); SolidBrush black(Color(255, 0, 0, 0)); g.DrawString(L"Connection", 10, &font, PointF(10, 10), &typographic, &black); g.Flush(FlushIntentionSync);
            int left = 999, right = -1, dots = 0; for (int y = 0; y < 80; y++) for (int x = 0; x < 300; x++) { Color p; bitmap.GetPixel(x, y, &p); if (p.GetR() < 128) { if (x < left) left = x; if (x > right) right = x; dots++; } }
            printf("plus %ls look %d: available %d %ls | %.1f %.1f %.1f x %.1f | ink %d..%d %s\n", face, look, family.IsStyleAvailable(look), name, a.Width, b.Width, c.Width, a.Height, left, right, dots ? "drawn" : "empty");
        }
    }
    fflush(stdout); TerminateProcess(GetCurrentProcess(), 0);
}
