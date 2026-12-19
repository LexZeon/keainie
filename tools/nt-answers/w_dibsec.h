/* SPDX-License-Identifier: MIT
 * 像素放在文件映射里的 DIB section（里程碑 M3；文档「CreateDIBSection」「DIBSECTION」「CreateFileMapping」「MapViewOfFile」
 * 「GetObject」「DeleteObject」「VirtualQuery」「GdiFlush」）。
 * SumatraPDF 画页面时 CreateDIBSection 给了文件映射（hSection），底座只做了自己要一块内存的那种，答 0，程序往空指针里写就崩了。
 * dibsec_basic：偏移 0，像素就是映射里的那一块（先经 MapViewOfFile 写的看得到，经像素写的另一个视图也看得到），DIBSECTION 记着什么；
 * dibsec_offset*：偏移 4100、2（文档说要是 DWORD 的倍数）、放不下（映射没那么大）；dibsec_view：像素地址减偏移是不是对齐到 64 KB；
 * dibsec_close：映射的句柄关了位图还能不能用；dibsec_delete：DeleteObject 以后像素那一块还在不在；dibsec_readonly：只读的映射；
 * dibsec_24：24 位。只打对错和固定值，不打地址和句柄。错误码先设成 0xdead 再看。
 * window.c 在 main 前包含这个文件，probe_menubar() 以后调 probe_dibsec()。 */

/* 建 w×h、bpp 位、从上往下的 DIB section，像素在 mapping 的 offset 处 */
static HBITMAP ds_make(HDC dc, HANDLE mapping, DWORD offset, int w, int h, int bpp, BYTE **bits)
{
    BITMAPINFO bi;
    memset(&bi, 0, sizeof bi);
    bi.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
    bi.bmiHeader.biWidth = w;
    bi.bmiHeader.biHeight = -h;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = (WORD)bpp;
    bi.bmiHeader.biCompression = BI_RGB;
    *bits = NULL;
    return CreateDIBSection(dc, &bi, DIB_RGB_COLORS, (void **)bits, mapping, offset);
}

/* VirtualQuery 的状态：1 是提交了、2 是保留、0 是没有 */
static int ds_state(const void *at)
{
    MEMORY_BASIC_INFORMATION mi;
    if (!VirtualQuery(at, &mi, sizeof mi))
        return -1;
    return mi.State == MEM_COMMIT ? 1 : mi.State == MEM_RESERVE ? 2 : 0;
}

static void probe_dibsec(void)
{
    HDC screen = GetDC(NULL), dc = CreateCompatibleDC(screen);
    HANDLE m = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 0x20000, NULL);
    BYTE *view = m ? (BYTE *)MapViewOfFile(m, FILE_MAP_ALL_ACCESS, 0, 0, 0x20000) : NULL;
    BYTE *bits;
    HBITMAP b;
    DIBSECTION ds;
    DWORD e;
    int got, i;

    if (!view) {
        printf("Window/dibsec_basic\tmapping=0\n");
        return;
    }
    for (i = 0; i < 0x20000; i++)
        view[i] = (BYTE)(i * 7 + 1);

    /* 偏移 0：像素就是映射开头那一块 */
    SetLastError(0xdead);
    b = ds_make(dc, m, 0, 16, 16, 32, &bits);
    e = GetLastError();
    printf("Window/dibsec_basic\tok=%d error=%lu bits=%d", b != NULL, e, bits != NULL);
    if (b && bits) {
        int seen = bits[0] == view[0] && bits[1023] == view[1023];
        COLORREF c;
        HGDIOBJ old;
        bits[4] = 0x5A;
        old = SelectObject(dc, b);
        c = GetPixel(dc, 1, 0);
        SelectObject(dc, old);
        memset(&ds, 0x55, sizeof ds);
        got = GetObjectW(b, sizeof ds, &ds);
        printf(" same=%d shared=%d pixel=%06lX got=%d section=%d offset=%lu bm_bits=%d image=%lu", seen, view[4] == 0x5A,
               (unsigned long)c, got, ds.dshSection == m, (unsigned long)ds.dsOffset, ds.dsBm.bmBits == bits,
               (unsigned long)ds.dsBmih.biSizeImage);
        /* 像素地址减偏移落在 64 KB 的边上吗（GDI 自己映射的视图从哪儿起） */
        printf(" aligned=%d", ((ULONG_PTR)bits & 0xFFFF) == 0);
        DeleteObject(b);
    }
    printf("\n");

    /* 偏移 4100：不是 64 KB 的倍数，是 4 的倍数 */
    SetLastError(0xdead);
    b = ds_make(dc, m, 4100, 16, 16, 32, &bits);
    e = GetLastError();
    printf("Window/dibsec_offset\tok=%d error=%lu bits=%d", b != NULL, e, bits != NULL);
    if (b && bits) {
        memset(&ds, 0x55, sizeof ds);
        got = GetObjectW(b, sizeof ds, &ds);
        printf(" same=%d got=%d offset=%lu low=%lX", bits[0] == view[4100] && bits[1023] == view[4100 + 1023], got,
               (unsigned long)ds.dsOffset, (unsigned long)((ULONG_PTR)bits & 0xFFFF));
        DeleteObject(b);
    }
    printf("\n");

    /* 偏移 2：文档说要是 DWORD 的倍数 */
    SetLastError(0xdead);
    b = ds_make(dc, m, 2, 16, 16, 32, &bits);
    e = GetLastError();
    printf("Window/dibsec_offset_odd\tok=%d error=%lu bits=%d", b != NULL, e, bits != NULL);
    if (b && bits) {
        memset(&ds, 0x55, sizeof ds);
        GetObjectW(b, sizeof ds, &ds);
        printf(" same=%d offset=%lu", bits[0] == view[2], (unsigned long)ds.dsOffset);
        DeleteObject(b);
    }
    printf("\n");

    /* 放不下：映射 128 KB，从 127 KB 起要 16×16×4 = 1 KB 正好放下，要 2 KB 放不下 */
    SetLastError(0xdead);
    b = ds_make(dc, m, 0x1FC00, 16, 16, 32, &bits);
    e = GetLastError();
    printf("Window/dibsec_offset_end\tfits=%d error=%lu", b != NULL, e);
    if (b)
        DeleteObject(b);
    SetLastError(0xdead);
    b = ds_make(dc, m, 0x1FC00, 16, 32, 32, &bits);
    e = GetLastError();
    printf(" over=%d error=%lu bits=%d", b != NULL, e, bits != NULL);
    if (b)
        DeleteObject(b);
    SetLastError(0xdead);
    b = ds_make(dc, m, 0x30000, 16, 16, 32, &bits);
    e = GetLastError();
    printf(" past=%d error=%lu\n", b != NULL, e);
    if (b)
        DeleteObject(b);

    /* 映射的句柄关了以后位图还能用吗；DeleteObject 以后像素那一块还在吗 */
    {
        HANDLE m2 = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 0x10000, NULL);
        COLORREF c = 0;
        HGDIOBJ old;
        int before, after;
        b = m2 ? ds_make(dc, m2, 0, 8, 8, 32, &bits) : NULL;
        if (m2)
            CloseHandle(m2);
        printf("Window/dibsec_close\tok=%d", b != NULL);
        if (b && bits) {
            bits[0] = 0x11;
            bits[1] = 0x22;
            bits[2] = 0x33;
            old = SelectObject(dc, b);
            c = GetPixel(dc, 0, 0);
            SetPixel(dc, 1, 0, RGB(0xAB, 0xCD, 0xEF));
            SelectObject(dc, old);
            memset(&ds, 0x55, sizeof ds);
            GetObjectW(b, sizeof ds, &ds);
            printf(" pixel=%06lX written=%02X%02X%02X section=%d", (unsigned long)c, bits[4], bits[5], bits[6], ds.dshSection != NULL);
            before = ds_state(bits);
            DeleteObject(b);
            after = ds_state(bits);
            printf(" before=%d after=%d", before, after);
        }
        printf("\n");
    }

    /* 自己要内存的那种 DeleteObject 以后（对照） */
    b = ds_make(dc, NULL, 0, 8, 8, 32, &bits);
    if (b && bits) {
        int before = ds_state(bits), after;
        DeleteObject(b);
        after = ds_state(bits);
        printf("Window/dibsec_delete\tplain_before=%d plain_after=%d", before, after);
    } else {
        printf("Window/dibsec_delete\tplain=0");
    }
    /* 映射的句柄还开着时 DeleteObject：程序自己的视图不受影响 */
    b = ds_make(dc, m, 0, 8, 8, 32, &bits);
    if (b && bits) {
        DeleteObject(b);
        printf(" own_view=%d first=%d\n", ds_state(view), view[0] == 1);
    } else {
        printf(" mapped=0\n");
    }

    /* 只读的映射 */
    {
        HANDLE ro = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READONLY, 0, 0x10000, NULL);
        SetLastError(0xdead);
        b = ro ? ds_make(dc, ro, 0, 8, 8, 32, &bits) : NULL;
        e = GetLastError();
        printf("Window/dibsec_readonly\tmapping=%d ok=%d error=%lu bits=%d\n", ro != NULL, b != NULL, e, bits != NULL);
        if (b)
            DeleteObject(b);
        if (ro)
            CloseHandle(ro);
    }

    /* 24 位，每行补到 4 字节：3 个像素一行 9 字节、占 12 字节 */
    SetLastError(0xdead);
    b = ds_make(dc, m, 8192, 3, 2, 24, &bits);
    e = GetLastError();
    printf("Window/dibsec_24\tok=%d error=%lu", b != NULL, e);
    if (b && bits) {
        COLORREF c;
        HGDIOBJ old = SelectObject(dc, b);
        c = GetPixel(dc, 0, 1);
        SelectObject(dc, old);
        memset(&ds, 0x55, sizeof ds);
        GetObjectW(b, sizeof ds, &ds);
        printf(" pixel=%06lX expect=%02X%02X%02X stride=%ld image=%lu offset=%lu", (unsigned long)c, view[8192 + 12], view[8192 + 12 + 1],
               view[8192 + 12 + 2], ds.dsBm.bmWidthBytes, (unsigned long)ds.dsBmih.biSizeImage, (unsigned long)ds.dsOffset);
        DeleteObject(b);
    }
    printf("\n");

    UnmapViewOfFile(view);
    CloseHandle(m);
    DeleteDC(dc);
    ReleaseDC(NULL, screen);
}
