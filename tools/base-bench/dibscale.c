/* SPDX-License-Identifier: MIT
 * 微软文档 StretchDIBits、GetDIBits，真机 Window/stretch_wide、stretch_dibits、al_stretchdi_*。
 * 在内存 DC 上放大不均匀的图。默认每批报每次纳秒和整图校验值，dump 输出小图每笔之后的整张彩色和单色位图。
 * half 按 Window/stretch_shrink 的前三种方式把宽高各减半，计时外逐点核对。
 * x86_64-w64-mingw32-gcc -O2 -Wall -Wextra -Werror -static dibscale.c -o dibscale.exe -lgdi32
 */
#include <windows.h>
#include <stdio.h>
#include <io.h>
#include <fcntl.h>

static BITMAPINFO info(int w, int h)
{
    BITMAPINFO b = { .bmiHeader = {sizeof(BITMAPINFOHEADER), w, h, 1, 32, BI_RGB} };
    return b;
}

static int run(int w, int h, int dw, int dh, int mono, int dump, int half_mode)
{
    BITMAPINFO src = info(w, -h), dst = info(dw, -dh);
    HDC dc = CreateCompatibleDC(NULL);
    /* Window/memdc_bitmap：新内存 DC 选着单色库存图。彩色单独建，先核实位深。 */
    HBITMAP bitmap = mono ? CreateCompatibleBitmap(dc, dw, dh) : CreateBitmap(dw, dh, 1, 32, NULL);
    BITMAP desc;
    DWORD *in = malloc(w * h * sizeof(*in)), *out = malloc(dw * dh * sizeof(*out));
    HGDIOBJ old = SelectObject(dc, bitmap);
    LARGE_INTEGER freq, start, end;
    int ok = 0;
    if (!dc || !bitmap || !old || !in || !out || !QueryPerformanceFrequency(&freq)) goto done;
    if (GetObjectW(bitmap, sizeof(desc), &desc) != sizeof(desc) || desc.bmBitsPixel != (mono ? 1 : 32)) goto done;
    if (half_mode && (dw * 2 != w || dh * 2 != h || !SetStretchBltMode(dc, half_mode))) goto done;
    for (int i = 0; i < w * h; ++i) in[i] = i * 0x7a521d93u + 0x456789abu;
    if (!PatBlt(dc, 0, 0, dw, dh, WHITENESS)) goto done;
    for (int i = 0; i < (dump ? 48 : 6); ++i) {
        int count = dump ? 1 : 24;
        int x = 0, y = 0, width = dw, height = dh, sx = 0, sy = 0, sw = w, sh = h;
        DWORD rop = SRCCOPY;
        if (dump) {
            /* 两种行序、四种缩放方式，奇数起点和终点、裁剪孔洞、翻转、缩小和另一种光栅操作。 */
            src.bmiHeader.biHeight = i & 1 ? h : -h;
            if (!SetStretchBltMode(dc, i / 12 + 1) || SelectClipRgn(dc, NULL) == ERROR
                || !PatBlt(dc, 0, 0, dw, dh, WHITENESS)) goto done;
            x = -3; y = -1; sx = 1; sy = 2; sw -= 2; sh -= 3;
            width = 2 * sw; height = 2 * sh;
            switch (i / 2 % 6) {
            case 0: if (ExcludeClipRect(dc, 5, 3, 17, 7) == ERROR) goto done; break;
            case 1: x = 2; width = sw; height = sh + 3; break;
            case 2: y = dh - 2; height = -height; break;
            case 3: x = dw - 3; width = -width; break;
            case 4: height = sh / 2; break;
            case 5: rop = SRCINVERT; break;
            }
        }
        if (!QueryPerformanceCounter(&start)) goto done;
        for (int n = 0; n < count; ++n) {
            if (StretchDIBits(dc, x, y, width, height, sx, sy, sw, sh, in, &src, DIB_RGB_COLORS, rop) != h) goto done;
        }
        if (!GdiFlush() || !QueryPerformanceCounter(&end) || !SelectObject(dc, old)
            || GetDIBits(dc, bitmap, 0, dh, out, &dst, DIB_RGB_COLORS) != dh || !SelectObject(dc, bitmap)) goto done;
        if (half_mode) {
            for (int row = 0; row < dh; ++row) {
                for (int col = 0; col < dw; ++col) {
                    const DWORD *p = in + 2 * (row * w + col);
                    DWORD want = p[w + 1];
                    if (half_mode == BLACKONWHITE) want &= p[0] & p[1] & p[w];
                    if (half_mode == WHITEONBLACK) want |= p[0] | p[1] | p[w];
                    if (out[row * dw + col] != want) {
                        fprintf(stderr, "mode=%d (%d,%d) %08lx != %08lx\n", half_mode, col, row, out[row * dw + col], want);
                        goto done;
                    }
                }
            }
        }
        if (dump) {
            if (fwrite(out, sizeof(*out), dw * dh, stdout) != (size_t)(dw * dh)) goto done;
        } else if (i) {
            DWORD hash = 0;
            for (int p = 0; p < dw * dh; ++p) hash = hash * 16777619u ^ out[p];
            if (half_mode) printf("mode=%d ", half_mode);
            printf("%dx%d-%u %.1f %08lx\n", dw, dh, (unsigned)desc.bmBitsPixel, (end.QuadPart - start.QuadPart) * 1e9 / freq.QuadPart / count, hash);
        }
    }
    ok = 1;
done:
    if (dc) DeleteDC(dc);
    if (bitmap) DeleteObject(bitmap);
    free(in);
    free(out);
    return ok;
}

int main(int argc, char **argv)
{
    if (argc == 2 && !strcmp(argv[1], "dump")) {
        return _setmode(_fileno(stdout), _O_BINARY) == -1 || !run(23, 17, 36, 25, 0, 1, 0) || !run(23, 17, 36, 25, 1, 1, 0);
    }
    if (argc == 2 && !strcmp(argv[1], "half")) {
        for (int mode = BLACKONWHITE; mode <= COLORONCOLOR; ++mode)
            if (!run(960, 540, 480, 270, 0, 0, mode)) return 1;
        return 0;
    }
    return !run(960, 540, 1920, 1080, 0, 0, 0) || !run(960, 540, 1920, 1080, 1, 0, 0)
        || !run(960, 540, 960, 1080, 0, 0, 0) || !run(960, 540, 1440, 810, 0, 0, 0);
}
