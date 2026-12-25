// 几条线程正拿同一张位图读写，另一条不停删了它、建大小和位深都不同的新的：文档「DeleteObject」只说删了以后句柄作废，
// 没说正用着的怎么办。问真 Windows：进程一直好好的，对没了的位图答失败；新建的位图里不会有别人照旧句柄画的东西
#include <windows.h>
#include <stdio.h>

static void say(const char *name, const char *format, ...)
{
    va_list args;
    printf("BitmapRace/%s\t", name);
    va_start(args, format);
    vprintf(format, args);
    va_end(args);
    printf("\n");
    fflush(stdout);
}

#define WIDE 80
#define HIGH 60
static HBITMAP volatile shared;
static volatile LONG finished, wrote, read_back, odd;

static BITMAPINFO *head(BYTE *room, int width, int height)
{
    BITMAPINFO *info = (BITMAPINFO *)room;
    ZeroMemory(info, sizeof(BITMAPINFOHEADER));
    info->bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
    info->bmiHeader.biWidth = width;
    info->bmiHeader.biHeight = -height;
    info->bmiHeader.biPlanes = 1;
    info->bmiHeader.biBitCount = 32;
    return info;
}

// 三条线程：读、写、画
static DWORD WINAPI uses(void *which)
{
    BYTE room[sizeof(BITMAPINFOHEADER) + 1024];
    DWORD *pixels = malloc(WIDE * HIGH * 4);
    HDC dc = CreateCompatibleDC(NULL);
    int i, got;
    while (!finished) {
        HBITMAP bitmap = shared;
        for (i = 0; i < WIDE * HIGH; i++) pixels[i] = 0x00ffffff;
        if ((INT_PTR)which == 0) {
            got = SetDIBits(dc, bitmap, 0, HIGH, pixels, head(room, WIDE, HIGH), DIB_RGB_COLORS);
            if (got == HIGH) wrote++;
            else if (got) odd++;
        } else {
            got = GetDIBits(dc, bitmap, 0, HIGH, pixels, head(room, WIDE, HIGH), DIB_RGB_COLORS);
            if (got) read_back++;
            if (got < 0 || got > HIGH) odd++;
        }
    }
    DeleteDC(dc);
    free(pixels);
    return 0;
}

int main(void)
{
    HANDLE threads[3];
    DWORD until = GetTickCount() + 3000;
    int i, made = 0, not_made = 0, not_deleted = 0, still_there = 0;
    shared = CreateBitmap(WIDE, HIGH, 1, 1, NULL);
    for (i = 0; i < 3; i++) threads[i] = CreateThread(NULL, 0, uses, (void *)(INT_PTR)(i % 2), 0, NULL);
    while ((int)(until - GetTickCount()) > 0) {
        HBITMAP old = shared, next;
        int small = made++ % 2;
        if (!DeleteObject(old)) {
            BITMAP is;
            not_deleted++;
            if (GetObjectW(old, sizeof(is), &is)) still_there++;
        }
        next = CreateBitmap(small ? 7 : WIDE, small ? 5 : HIGH, 1, made % 3 ? 1 : 32, NULL);
        if (!next) not_made++;
        shared = next;
    }
    finished = 1;
    WaitForMultipleObjects(3, threads, TRUE, INFINITE);
    say("used", "wrote=%d read=%d made=%d", wrote > 0, read_back > 0, made > 100);
    say("wrong", "not_made=%d odd=%ld", not_made, odd);
    // 真 Windows：别的线程正用着的，DeleteObject 有时答 0（底座总删得掉，答 1）
    say("info_delete", "not_deleted=%d still_there=%d made=%d", not_deleted, still_there, made);
    say("END", "ok");
    return 0;
}
