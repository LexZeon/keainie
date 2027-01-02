/* SPDX-License-Identifier: MIT */
/* How a number that is not a number is printed, by the system's own library and by the universal one. */
#include <windows.h>
#include <stdio.h>
#include <string.h>

typedef int (__cdecl *common_t)(unsigned __int64, char *, size_t, const char *, void *, va_list);
typedef int (__cdecl *old_t)(char *, size_t, const char *, va_list);
static common_t common;
static old_t old;
static unsigned __int64 options;

static int print(char *out, size_t size, const char *format, ...)
{
    va_list ap;
    int ret;

    va_start(ap, format);
    ret = common ? common(options, out, size, format, NULL, ap) : old(out, size, format, ap);
    va_end(ap);
    return ret;
}

int main(int argc, char **argv)
{
    static const unsigned __int64 bits[] = {
        0x7ff0000000000000ull, 0xfff0000000000000ull, 0x7ff8000000000000ull, 0xfff8000000000000ull,
        0x7ff0000000000001ull, 0xfff0000000000001ull, 0x7fffffffffffffffull, 0xffffffffffffffffull,
        0x7ff8000000000001ull, 0xfff8000000000001ull, 0xfff4000000000000ull, 0x0000000000000001ull, 0x8000000000000000ull };
    static const char *const formats[] = { "%f", "%F", "%e", "%E", "%g", "%G", "%a", "%A", "%12f", "%-12f|", "%+f", "% f",
        "%012f", "%.3f", "%#.0f", "%.1e", "%+012a", "%.0a" };
    char out[500];
    unsigned int i, k;
    int ret;

    setvbuf(stdout, NULL, _IONBF, 0);
    if (argc < 2) return 1;
    if (argv[1][0] == 'n')
        common = (common_t)(void *)GetProcAddress(LoadLibraryA("ucrtbase.dll"), "__stdio_common_vsprintf");
    else
        old = (old_t)(void *)GetProcAddress(LoadLibraryA("msvcrt.dll"), "_vsnprintf");
    if (argv[1][0] && argv[1][1]) options = argv[1][1] - '0';
    for (i = 0; i < ARRAYSIZE(bits); i++)
    {
        double v;

        memcpy(&v, &bits[i], sizeof(v));
        printf("%08x%08x", (unsigned int)(bits[i] >> 32), (unsigned int)bits[i]);
        for (k = 0; k < ARRAYSIZE(formats); k++)
        {
            memset(out, 0, sizeof(out));
            ret = print(out, sizeof(out) - 1, formats[k], v);
            if (ret > 30) printf(" %d", ret);
            else printf(" %d<%s>", ret, out);
        }
        printf("\n");
    }
    fflush(stdout);
    TerminateProcess(GetCurrentProcess(), 0);
    return 0;
}
