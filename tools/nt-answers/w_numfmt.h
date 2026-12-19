/* SPDX-License-Identifier: MIT
 * 数字格式（里程碑 M5：Everything 把 0 字节的文件显示成「 KB」，少了 0；借来的 kernelbase（Wine）的 GetNumberFormatW 在自己给的
 * NUMBERFMT 里 LeadingZero 是 0 时把 "0" 格式化成空串）。文档「GetNumberFormatW」「NUMBERFMTW」：LeadingZero 是小数点前要不要补 0。
 * 几种数、两种 LeadingZero、0 位和 2 位小数各问一次，打出答的长度和字。window.c 在 probe_nearest() 以后调 probe_numfmt()。 */
static void nf_ask(const char *name, const WCHAR *value, UINT digits, UINT leading)
{
    WCHAR out[64], dot[] = L".", comma[] = L",";
    NUMBERFMTW f;
    int n, i;
    f.NumDigits = digits;
    f.LeadingZero = leading;
    f.Grouping = 3;
    f.lpDecimalSep = dot;
    f.lpThousandSep = comma;
    f.NegativeOrder = 1;
    SetLastError(0xdead);
    n = GetNumberFormatW(MAKELCID(MAKELANGID(LANG_ENGLISH, SUBLANG_ENGLISH_US), SORT_DEFAULT), 0, value, &f, out, 64);
    printf("Window/numfmt_%s\t%d[", name, n);
    for (i = 0; n > 0 && i < n - 1; i++) printf("%c", out[i] < 128 ? (char)out[i] : '?');
    printf("]");
    if (n == 0) printf(" e%lu", GetLastError());
    printf("\n");
}

static void probe_numfmt(void)
{
    nf_ask("zero_d0_l0", L"0", 0, 0);
    nf_ask("zero_d0_l1", L"0", 0, 1);
    nf_ask("zero_d2_l0", L"0", 2, 0);
    nf_ask("half_d1_l0", L"0.5", 1, 0);
    nf_ask("small_d0_l0", L"0.4", 0, 0);
    nf_ask("big_d0_l0", L"1234", 0, 0);
}
