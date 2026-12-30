// SPDX-License-Identifier: MIT
/* 微软 OffsetClipRgn、SetMetaRgn、GetClipRgn、GetMetaRgn、SetWorldTransform。
 * 接 Window/clip_offset。只用内存 DC。设备上的位移恰好半格时，每次取整还是合并后取整？
 * 记程序区域和元区域的设备坐标，再用 PtVisible 量实际能画的点。库 -lgdi32。 */
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>

static void show(HDC dc, HRGN r, int meta)
{
    RECT box;
    int ok = meta ? GetMetaRgn(dc, r) : GetClipRgn(dc, r);
    printf(" %s=%d", meta ? "meta" : "clip", ok);
    if (ok == 1 && GetRgnBox(r, &box))
        printf(":%ld,%ld,%ld,%ld", box.left, box.top, box.right, box.bottom);
}

static int measure(HDC dc, HRGN r, int dx, int repeats, int origin, int shear)
{
    XFORM map = {1.5f, 0, shear ? .5f : 0, 1, .5f * origin, 0};
    int save = SaveDC(dc), step, x;
    if (!save || !IntersectClipRect(dc, 1, 1, 23, 7) || !ExcludeClipRect(dc, 10, 1, 12, 7) ||
        !SetMetaRgn(dc) || !IntersectClipRect(dc, 6, 1, 16, 7) ||
        !SetGraphicsMode(dc, GM_ADVANCED) || !SetWorldTransform(dc, &map)) return 0;
    printf("dx=%d n=%d half=%d shear=%d", dx, repeats, origin, shear);
    for (step = 0; step < repeats; step++)
        printf(" move=%d", OffsetClipRgn(dc, dx, shear * abs(dx)));
    if (!ModifyWorldTransform(dc, NULL, MWT_IDENTITY)) return 0;
    show(dc, r, 0);
    show(dc, r, 1);
    printf(" row=");
    for (x = 0; x < 24; x++) putchar(PtVisible(dc, x, 4) ? '#' : '.');
    putchar('\n');
    return RestoreDC(dc, save);
}

int main(void)
{
    HDC dc = CreateCompatibleDC(NULL);
    HBITMAP bmp = CreateBitmap(24, 8, 1, 1, NULL);
    HRGN r = CreateRectRgn(0, 0, 0, 0);
    HGDIOBJ old = dc && bmp ? SelectObject(dc, bmp) : NULL;
    int dx, n, origin, shear, ok = old && r;
    for (dx = -2; ok && dx <= 2; dx++)
        for (n = 1; ok && dx && n <= 3 - abs(dx); n++)
            for (origin = 0; ok && origin <= 1; origin++)
                for (shear = 0; ok && shear <= 1; shear++)
                    ok = measure(dc, r, dx, n, origin, shear);
    if (old) SelectObject(dc, old);
    if (dc) DeleteDC(dc);
    if (bmp) DeleteObject(bmp);
    if (r) DeleteObject(r);
    return !ok;
}
