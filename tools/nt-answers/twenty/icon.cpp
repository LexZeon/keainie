// SPDX-License-Identifier: MIT
// 系统给的小图标：SHGetFileInfo 拿 .txt、文件夹、.zip、.exe 的 HICON，看位图里哪些点不透明、右边下边有没有多出黑边；
// 再走 WIC 的 CreateBitmapFromHICON（WPF 的 CreateBitmapSourceFromHIcon 就是它）和 DrawIconEx。
// x86_64-w64-mingw32-g++ -O1 -static icon.cpp -lshell32 -lgdi32 -luser32 -lole32 -lwindowscodecs -luuid
#define INITGUID
#include <windows.h>
#include <shellapi.h>
#include <objidl.h>
#include <gdiplus.h>
#pragma comment(lib, "gdiplus.lib")
#include <wincodec.h>
#include <stdio.h>
#pragma comment(lib, "windowscodecs.lib")
static void look(const char *what, const DWORD *p, int w, int h) {
    int clear = 0, solid = 0, black = 0, edge = 0; for (int y = 0; y < h; y++) for (int x = 0; x < w; x++) { DWORD v = p[y * w + x]; int a = v >> 24; clear += a == 0; solid += a == 255; if (a == 255 && !(v & 0xffffff)) { black++; edge += x == w - 1 || y == h - 1; } }
    printf("    %-10s %dx%d clear %s solid %s, opaque black in last row or column: %s\n", what, w, h, clear ? "some" : "none", solid ? "some" : "none", edge ? "YES" : "no");
}
int main() {
    CoInitialize(0); IWICImagingFactory *f; CoCreateInstance(CLSID_WICImagingFactory, 0, CLSCTX_INPROC_SERVER, __uuidof(IWICImagingFactory), (void **)&f);
    struct { const wchar_t *n; DWORD a; } t[] = { { L"a.txt", FILE_ATTRIBUTE_NORMAL }, { L"folder", FILE_ATTRIBUTE_DIRECTORY }, { L"a.zip", FILE_ATTRIBUTE_NORMAL }, { L"a.exe", FILE_ATTRIBUTE_NORMAL }, { L"a.nosuchext", FILE_ATTRIBUTE_NORMAL } }; HDC dc = CreateCompatibleDC(0); int idx[5][2];
    for (int k = 0; k < 5; k++) for (int s = 0; s < 2; s++) {
        SHFILEINFOW i = {}; DWORD_PTR r = SHGetFileInfoW(t[k].n, t[k].a, &i, sizeof i, SHGFI_ICON | SHGFI_USEFILEATTRIBUTES | SHGFI_SYSICONINDEX | (s ? SHGFI_LARGEICON : SHGFI_SMALLICON)); idx[k][s] = i.iIcon; ICONINFO ii = {}; BITMAP b = {}; GetIconInfo(i.hIcon, &ii); GetObjectW(ii.hbmColor ? ii.hbmColor : ii.hbmMask, sizeof b, &b);
        printf("%ls %s: got %d icon %d, color %d bpp %d\n", t[k].n, s ? "large" : "small", r != 0, !!i.hIcon, !!ii.hbmColor, b.bmBitsPixel); if (!i.hIcon) continue;
        int w = b.bmWidth, h = b.bmHeight; BITMAPINFO bi = { { sizeof(BITMAPINFOHEADER), w, -h, 1, 32 } }; DWORD *p = new DWORD[w * h](); GetDIBits(dc, ii.hbmColor, 0, h, p, &bi, 0); look("color", p, w, h);
        IWICBitmap *wb = 0; HRESULT hr = f->CreateBitmapFromHICON(i.hIcon, &wb); UINT ww = 0, wh = 0; if (!hr) { wb->GetSize(&ww, &wh); DWORD *q = new DWORD[ww * wh]; wb->CopyPixels(0, ww * 4, ww * wh * 4, (BYTE *)q); look("wic", q, ww, wh); } else printf("    wic %08lx\n", hr);
        void *bits; HBITMAP d = CreateDIBSection(0, &bi, 0, &bits, 0, 0); HGDIOBJ o = SelectObject(dc, d); for (int j = 0; j < w * h; j++) ((DWORD *)bits)[j] = 0x00ffffff; DrawIconEx(dc, 0, 0, i.hIcon, w, h, 0, 0, DI_NORMAL); GdiFlush(); int bl = 0; for (int y = 0; y < h; y++) for (int x = 0; x < w; x++) if ((x == w - 1 || y == h - 1) && !(((DWORD *)bits)[y * w + x] & 0xffffff)) bl++; printf("    DrawIconEx on white, black in last row or column: %s\n", bl ? "YES" : "no"); SelectObject(dc, o);
    }
    /* HBITMAP 那条路：WIC 的 CreateBitmapFromHBITMAP 三种选项，GDI+ 的 Icon 转 Bitmap 再出 HBITMAP（WinForms 的 Icon.ToBitmap、GetHbitmap） */
    { SHFILEINFOW i = {}; SHGetFileInfoW(L"a.txt", FILE_ATTRIBUTE_NORMAL, &i, sizeof i, SHGFI_ICON | SHGFI_USEFILEATTRIBUTES | SHGFI_SMALLICON); ICONINFO ii = {}; GetIconInfo(i.hIcon, &ii); ULONG_PTR tok; Gdiplus::GdiplusStartupInput in; Gdiplus::GdiplusStartup(&tok, &in, 0);
      Gdiplus::Bitmap *g = Gdiplus::Bitmap::FromHICON(i.hIcon); printf("gdiplus from icon: format %08x size %ux%u\n", g->GetPixelFormat(), g->GetWidth(), g->GetHeight()); HBITMAP h2 = 0; int st = g->GetHBITMAP(Gdiplus::Color(0, 0, 0, 0), &h2); printf("GetHBITMAP %d\n", st);
      HBITMAP hs[2] = { ii.hbmColor, h2 }; for (int k = 0; k < 2; k++) for (int o = 0; o < 3; o++) { IWICBitmap *b = 0; HRESULT hr = f->CreateBitmapFromHBITMAP(hs[k], 0, (WICBitmapAlphaChannelOption)o, &b); if (hr) { printf("hbitmap %d option %d %08lx\n", k, o, hr); continue; } GUID u; b->GetPixelFormat(&u); UINT ww, wh; b->GetSize(&ww, &wh); DWORD *q = new DWORD[ww * wh]; b->CopyPixels(0, ww * 4, ww * wh * 4, (BYTE *)q); int z = 0; for (UINT j = 0; j < ww * wh; j++) z += q[j] >> 24 == 0; printf("hbitmap %d option %d format ..%02x clear %s\n", k, o, u.Data4[7], z ? "some" : "none"); } }
    printf("folder icon differs from .txt %d, .zip differs from unknown %d, .exe differs from unknown %d\n", idx[1][0] != idx[0][0], idx[2][0] != idx[4][0], idx[3][0] != idx[4][0]);
    /* 真的文件夹（不是凭属性） */ SHFILEINFOW a = {}, b = {}; wchar_t w[MAX_PATH]; GetWindowsDirectoryW(w, MAX_PATH); SHGetFileInfoW(w, 0, &a, sizeof a, SHGFI_SYSICONINDEX | SHGFI_SMALLICON); printf("real folder same icon as folder by attributes %d\n", a.iIcon == idx[1][0]);
    printf("icon size small %d large %d\n", GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CXICON));
}
