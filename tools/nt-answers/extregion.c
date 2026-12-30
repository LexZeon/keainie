/* SPDX-License-Identifier: MIT
 * 微软文档「ExtCreateRegion」「XFORM」「GetRegionData」。问变换后的边落在哪，
 * 有没有保留中间的孔，和压扁、越界时的返回值。只建区域，不用窗口或 DC。链接 -lgdi32。 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

static void ask(const char *name, const XFORM *map, const RECT *rects, DWORD n, RECT bounds)
{
    union { RGNDATA d; BYTE bytes[sizeof(RGNDATAHEADER) + 4 * sizeof(RECT)]; } in = {0};
    union { RGNDATA d; BYTE bytes[sizeof(RGNDATAHEADER) + 64 * sizeof(RECT)]; } out = {0};
    DWORD len = n * sizeof(RECT);
    in.d.rdh = (RGNDATAHEADER){sizeof(RGNDATAHEADER), RDH_RECTANGLES, n, len, bounds};
    memcpy(in.bytes + sizeof(RGNDATAHEADER), rects, len);
    SetLastError(0x1234);
    HRGN h = ExtCreateRegion(map, sizeof(RGNDATAHEADER) + len, &in.d);
    DWORD error = GetLastError();
    printf("ExtRegion/%s\tmade=%d error=%lu", name, h != NULL, error);
    if (h) {
        DWORD got = GetRegionData(h, sizeof out, &out.d);
        RECT r = out.d.rdh.rcBound;
        printf(" bytes=%lu box=%ld,%ld,%ld,%ld n=%lu", got, r.left, r.top, r.right, r.bottom, out.d.rdh.nCount);
        for (DWORD i = 0; i < out.d.rdh.nCount && i < 64; ++i) {
            memcpy(&r, out.bytes + sizeof(RGNDATAHEADER) + i * sizeof(RECT), sizeof r);
            printf(" %ld,%ld,%ld,%ld", r.left, r.top, r.right, r.bottom);
        }
        DeleteObject(h);
    }
    putchar('\n');
}

int main(void)
{
    static const RECT ring[] = {{0,0,8,2}, {0,2,2,4}, {6,2,8,4}, {0,4,8,6}};
    static const RECT bounds = {0,0,8,6}, odd = {1,1,7,5}, edge = {0,0,7,1};
    static const struct { const char *name; XFORM map; } cases[] = {
        {"identity", {1,0,0,1,0,0}}, {"move", {1,0,0,1,-2,-3}},
        {"mirror", {-1,0,0,1,8,0}}, {"scale", {1.5f,0,0,-0.5f,1,3}},
        {"quarter", {0,1,-1,0,6,0}}, {"swap", {0,-0.5f,-1.5f,0,12,12}},
        {"half", {1,0,0,1,0.5f,-0.5f}}, {"near", {1,0,0,1,0.48f,-0.52f}},
        {"slant", {1,0,0.5f,1,0,0}}, {"turn", {0.8f,0.6f,-0.6f,0.8f,5,0}},
        {"flat", {0,0,0,1,0,0}}, {"point", {0,0,0,0,0,0}}
    };
    ask("plain", NULL, ring, 4, bounds);
    for (size_t i = 0; i < sizeof cases / sizeof *cases; ++i)
        ask(cases[i].name, &cases[i].map, ring, 4, bounds);
    ask("cancel", &(XFORM){0.5f,0,0,0.5f,-0.5f,0.5f}, &odd, 1, odd);
    ask("odd", &(XFORM){0.5f,0,0,0.5f,0,0}, &odd, 1, odd);
    ask("empty", &cases[0].map, ring, 0, (RECT){0,0,0,0});
    ask("limit", &(XFORM){1,0,0,1,134217720.f,0}, &edge, 1, edge);
    ask("past", &(XFORM){1,0,0,1,134217728.f,0}, &edge, 1, edge);
    return 0;
}
