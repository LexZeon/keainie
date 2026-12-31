// SPDX-License-Identifier: MIT
// D2D1InvertMatrix、D2D1IsMatrixInvertible 逐位的答案：零带不带负号，求不了逆的那几种动不动原来的数
#include <windows.h>
#include <d2d1_1.h>
#include <stdio.h>
#include <string.h>
#include <math.h>
static void one(const char *n, float a, float b, float c, float d, float e, float f)
{
    float m[6] = {a, b, c, d, e, f}; unsigned u[6]; BOOL can = D2D1IsMatrixInvertible((D2D1_MATRIX_3X2_F *)m), r = D2D1InvertMatrix((D2D1_MATRIX_3X2_F *)m); memcpy(u, m, sizeof u);
    printf("%s: %d %d", n, can, r); for (int i = 0; i < 6; i++) printf(" %08x", u[i]); printf("\n");
}
int main()
{
    one("identity", 1, 0, 0, 1, 0, 0); one("moved", 1, 0, 0, 1, 1, 1); one("moved back", 1, 0, 0, 1, -3, -5); one("moved right", 1, 0, 0, 1, 7, 0); one("twice", 2, 0, 0, 2, 0, 0); one("twice and moved", 2, 0, 0, 4, 10, 6); one("mirrored", -1, 0, 0, 1, 0, 0); one("negative zeros", 1, -0.0f, -0.0f, 1, -0.0f, -0.0f);
    one("turned", 0, 1, -1, 0, 3, 4); one("leaning", 1, 0.5f, 0.25f, 1, 3, 4); one("thirds", 3, 0, 0, 7, 1, 1); one("general", 1.5f, 0.3f, -0.7f, 2.1f, 13, -8); one("flat", 1, 2, 2, 4, 5, 6); one("nothing", 0, 0, 0, 0, 1, 2); one("tiny", 1e-20f, 0, 0, 1e-20f, 1, 2); one("tinier", 1e-30f, 0, 0, 1e-30f, 1, 2); one("huge", 1e30f, 0, 0, 1e30f, 1, 2); one("no number", NAN, 0, 0, 1, 1, 2);
    return 0;
}
