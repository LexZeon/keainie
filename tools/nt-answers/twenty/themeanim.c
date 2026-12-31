/* SPDX-License-Identifier: MIT
 * 主题里的动画：公开的 GetThemeAnimationProperty、GetThemeAnimationTransform、GetThemeTimingFunction 答什么。
 * table：每个故事、每个目标的性质和每一段变换；curves：快慢曲线；wrong：给错了怎么答。 */
#include <windows.h>
#include <uxtheme.h>
#include <stdio.h>
#include <string.h>
static HRESULT (WINAPI *property)(HTHEME, int, int, TA_PROPERTY, void *, DWORD, DWORD *);
static HRESULT (WINAPI *transform)(HTHEME, int, int, DWORD, TA_TRANSFORM *, DWORD, DWORD *);
static HRESULT (WINAPI *curve)(HTHEME, int, TA_TIMINGFUNCTION *, DWORD, DWORD *);
static void table(HTHEME t)
{
    for (int s = 0; s < 80; s++) for (int g = 0; g < 24; g++)
    {
        DWORD v[6] = {0}, n = 0, got = 0; HRESULT h[6]; int any = 0;
        for (int p = 0; p < 6; p++) { h[p] = property(t, s, g, p, &v[p], 4, &n); if (SUCCEEDED(h[p])) any = 1; }
        if (!any) continue;
        printf("%d.%d:", s, g); for (int p = 0; p < 6; p++) if (h[p]) printf(" !%08lx", (long)h[p]); else if (p == 4) printf(" %g", *(float *)&v[p]); else printf(" %ld", (long)v[p]);
        for (DWORD i = 0; i < v[1] && i < 16; i++)
        {
            union { TA_TRANSFORM t; DWORD d[40]; float f[40]; } u; memset(&u, 0, sizeof(u)); HRESULT r = transform(t, s, g, i, &u.t, sizeof(u), &got);
            printf(" |"); if (r) { printf(" !%08lx", (long)r); continue; }
            for (int k = 0; k < 5; k++) printf(" %lu", (unsigned long)u.d[k]); printf(","); for (DWORD k = 5; k < got / 4; k++) printf(" %g", u.f[k]);
        }
        printf("\n");
    }
}
static void curves(HTHEME t)
{
    for (int i = -1; i < 40; i++) { union { TA_TIMINGFUNCTION t; float f[10]; } u; DWORD got = 0; memset(&u, 0, sizeof(u)); HRESULT r = curve(t, i, &u.t, sizeof(u), &got); if (r) { if (i < 9) printf("%d: %08lx, %lu\n", i, (long)r, got); continue; } printf("%d: type %d, %lu bytes, %g %g %g %g\n", i, u.t.eTimingFunctionType, got, u.f[1], u.f[2], u.f[3], u.f[4]); }
}
#define SAY(n, x) do { DWORD got = 0xcc; memset(b, 0xcc, sizeof(b)); HRESULT r = x; int k = 0; while (k < 60 && b[k] != 0xcccccccc) k++; printf("%s: %08lx, size %lx, %d written\n", n, (long)r, (unsigned long)got, k); } while (0)
static void wrong(HTHEME a, HTHEME c, HTHEME b0)
{
    DWORD b[60]; TA_TRANSFORM *x = (void *)b; TA_TIMINGFUNCTION *y = (void *)b;
    SAY("property, right", property(a, 1, 1, TAP_FLAGS, b, 4, &got)); SAY("room to spare", property(a, 1, 1, TAP_FLAGS, b, 16, &got)); SAY("too small", property(a, 1, 1, TAP_FLAGS, b, 3, &got)); SAY("no room", property(a, 1, 1, TAP_FLAGS, b, 0, &got)); SAY("no place", property(a, 1, 1, TAP_FLAGS, NULL, 4, &got)); SAY("ask the size", property(a, 1, 1, TAP_FLAGS, NULL, 0, &got)); SAY("no size", property(a, 1, 1, TAP_FLAGS, b, 4, NULL));
    SAY("property 6", property(a, 1, 1, 6, b, 4, &got)); SAY("property -1", property(a, 1, 1, -1, b, 4, &got)); SAY("story 0", property(a, 0, 1, 0, b, 4, &got)); SAY("story 99", property(a, 99, 1, 0, b, 4, &got)); SAY("target 0", property(a, 1, 0, 0, b, 4, &got)); SAY("target 99", property(a, 1, 99, 0, b, 4, &got));
    SAY("no theme", property(NULL, 1, 1, 0, b, 4, &got)); SAY("a wrong theme", property((HTHEME)0x1234, 1, 1, 0, b, 4, &got)); SAY("curves for it", property(c, 1, 1, 0, b, 4, &got)); SAY("buttons for it", property(b0, 1, 1, 0, b, 4, &got));
    SAY("transform, right", transform(a, 1, 1, 0, x, sizeof(b), &got)); DWORD full = b[0] == 2 ? 28 : b[0] == 3 ? 52 : 44; SAY("just enough", transform(a, 1, 1, 0, x, full, &got)); SAY("one short", transform(a, 1, 1, 0, x, full - 1, &got)); SAY("the head only", transform(a, 1, 1, 0, x, 20, &got)); SAY("no room", transform(a, 1, 1, 0, x, 0, &got)); SAY("no place, no room", transform(a, 1, 1, 0, NULL, 0, &got)); SAY("no place", transform(a, 1, 1, 0, NULL, 60, &got)); SAY("no size", transform(a, 1, 1, 0, x, sizeof(b), NULL));
    SAY("index 99", transform(a, 1, 1, 99, x, sizeof(b), &got)); SAY("story 99", transform(a, 99, 1, 0, x, sizeof(b), &got)); SAY("target 99", transform(a, 1, 99, 0, x, sizeof(b), &got)); SAY("no theme", transform(NULL, 1, 1, 0, x, sizeof(b), &got)); SAY("curves for it", transform(c, 1, 1, 0, x, sizeof(b), &got));
    SAY("curve, right", curve(c, 1, y, sizeof(b), &got)); SAY("just enough", curve(c, 1, y, 20, &got)); SAY("one short", curve(c, 1, y, 19, &got)); SAY("the head only", curve(c, 1, y, 4, &got)); SAY("no place, no room", curve(c, 1, NULL, 0, &got)); SAY("no place", curve(c, 1, NULL, 60, &got)); SAY("no size", curve(c, 1, y, sizeof(b), NULL)); SAY("curve 99", curve(c, 99, y, sizeof(b), &got)); SAY("no theme", curve(NULL, 1, y, sizeof(b), &got)); SAY("animations for it", curve(a, 1, y, sizeof(b), &got));
}
int main(int n, char **v)
{
    HMODULE u = LoadLibraryA("uxtheme"); const char *how = n > 1 ? v[1] : "table"; setvbuf(stdout, NULL, _IONBF, 0);
    property = (void *)GetProcAddress(u, "GetThemeAnimationProperty"); transform = (void *)GetProcAddress(u, "GetThemeAnimationTransform"); curve = (void *)GetProcAddress(u, "GetThemeTimingFunction");
    HTHEME a = OpenThemeData(NULL, L"Animations"), c = OpenThemeData(NULL, L"timingfunction"), b = OpenThemeData(NULL, L"Button"); printf("animations %d, curves %d, button %d\n", !!a, !!c, !!b);
    if (!strcmp(how, "table")) table(a); else if (!strcmp(how, "curves")) curves(c); else wrong(a, c, b);
    return 0;
}
