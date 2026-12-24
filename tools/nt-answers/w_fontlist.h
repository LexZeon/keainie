/* SPDX-License-Identifier: MIT
 * 列字体（里程碑 M9：Qt 写的程序——VLC——靠它认有哪些字体，列不出来菜单上一个字都没有）。文档「EnumFontFamiliesExW」
 * 「EnumFontFamiliesW」「EnumFontsW」「ENUMLOGFONTEXW」「NEWTEXTMETRICEXW」「Font Families」：
 * 给名字列这个家族的每一样、每一种字符集各一回；不给名字每个家族列一回；回调答 0 就停，答的是最后一回回调答的。
 * 规矩打出来（几回、各是什么、次序、度量里哪几格填什么），和机器上装了哪些字体无关的才当题，跟字体版本有关的打成 fontlist_info_。
 * window.c 在 probe_numfmt() 以后调 probe_fontlist()。 */
struct fl_one {
    DWORD type;
    ENUMLOGFONTEXW lf;
    NEWTEXTMETRICEXW tm;
};
#define FL_MOST 6000
static struct fl_one *fl_all;
static int fl_n, fl_answer, fl_stop_after;

static int CALLBACK fl_each(const LOGFONTW *lf, const TEXTMETRICW *tm, DWORD type, LPARAM extended)
{
    if (fl_n < FL_MOST) {
        struct fl_one *o = &fl_all[fl_n];
        memset(o, 0, sizeof *o);
        o->type = type;
        if (extended) {
            memcpy(&o->lf, lf, sizeof o->lf);
            if (type & TRUETYPE_FONTTYPE) memcpy(&o->tm, tm, sizeof o->tm);
            else memcpy(&o->tm, tm, sizeof(TEXTMETRICW));
        } else {
            memcpy(&o->lf, lf, sizeof *lf);
            memcpy(&o->tm, tm, sizeof *tm);
        }
    }
    fl_n++;
    if (fl_stop_after && fl_n >= fl_stop_after) return 0;
    return fl_answer;
}

static int fl_ask(HDC dc, const WCHAR *face, BYTE char_set)
{
    LOGFONTW lf;
    memset(&lf, 0, sizeof lf);
    lf.lfCharSet = char_set;
    if (face) lstrcpynW(lf.lfFaceName, face, LF_FACESIZE);
    fl_n = 0;
    fl_answer = 1;
    fl_stop_after = 0;
    return EnumFontFamiliesExW(dc, &lf, fl_each, 1, 0);
}

static void fl_word(const WCHAR *w)
{
    for (; *w; w++) {
        if (*w == ' ') printf("_");
        else if (*w > 32 && *w < 127) printf("%c", (char)*w);
        else printf("<%04x>", *w);
    }
}

/* 每一回：家族/样式/字符集的名字:字符集号,粗细,斜不斜,类型 */
static void fl_list(const char *name, int ret, int with_family)
{
    int i;
    printf("Window/fontlist_%s\tret=%d n=%d", name, ret, fl_n);
    for (i = 0; i < fl_n && i < 40; i++) {
        const struct fl_one *o = &fl_all[i];
        printf(" | ");
        if (with_family) { fl_word(o->lf.elfLogFont.lfFaceName); printf("/"); }
        fl_word(o->lf.elfStyle);
        printf("/");
        fl_word(o->lf.elfScript);
        printf(":%d,%ld,%d,%lu", o->lf.elfLogFont.lfCharSet, o->lf.elfLogFont.lfWeight, o->lf.elfLogFont.lfItalic, o->type);
    }
    printf("\n");
}

static void fl_numbers(const char *name, const struct fl_one *o)
{
    const LOGFONTW *l = &o->lf.elfLogFont;
    const NEWTEXTMETRICW *t = &o->tm.ntmTm;
    printf("Window/fontlist_%s\tfull=", name);
    fl_word(o->lf.elfFullName);
    printf(" lf=%ld,%ld,%ld,%ld,%ld,%d%d%d,cs%d,out%d,clip%d,q%d,pf%02x", l->lfHeight, l->lfWidth, l->lfEscapement, l->lfOrientation,
           l->lfWeight, l->lfItalic, l->lfUnderline, l->lfStrikeOut, l->lfCharSet, l->lfOutPrecision, l->lfClipPrecision, l->lfQuality,
           l->lfPitchAndFamily);
    printf(" tm=%ld,%ld,%ld,%ld,%ld,%ld,%ld,w%ld,o%ld,%ld,%ld,%04x-%04x,%04x,%04x,%d%d%d,pf%02x,cs%d", t->tmHeight, t->tmAscent, t->tmDescent,
           t->tmInternalLeading, t->tmExternalLeading, t->tmAveCharWidth, t->tmMaxCharWidth, t->tmWeight, t->tmOverhang,
           t->tmDigitizedAspectX, t->tmDigitizedAspectY, t->tmFirstChar, t->tmLastChar, t->tmDefaultChar, t->tmBreakChar, t->tmItalic,
           t->tmUnderlined, t->tmStruckOut, t->tmPitchAndFamily, t->tmCharSet);
    printf(" ntm=%08lx,%u,%u,%u", t->ntmFlags, t->ntmSizeEM, t->ntmCellHeight, t->ntmAvgWidth);
    printf(" sig=%08lx,%08lx,%08lx,%08lx,%08lx,%08lx\n", o->tm.ntmFontSig.fsUsb[0], o->tm.ntmFontSig.fsUsb[1], o->tm.ntmFontSig.fsUsb[2],
           o->tm.ntmFontSig.fsUsb[3], o->tm.ntmFontSig.fsCsb[0], o->tm.ntmFontSig.fsCsb[1]);
}

static int fl_same_family(int a, int b)
{
    return !lstrcmpiW(fl_all[a].lf.elfLogFont.lfFaceName, fl_all[b].lf.elfLogFont.lfFaceName);
}

static void probe_fontlist(void)
{
    static const WCHAR *const others[] = {L"MS Shell Dlg", L"MS Shell Dlg 2", L"Helv", L"Helvetica", L"Tms Rmn", L"Times", L"Arial Bold",
                                          L"Arial,Bold", L"Arial ", L"ARIAL", L"Arial Black", L"Arial CE", L"No Such Font 123",
                                          L"System", L"Courier", L"MS Sans Serif", L"Fixedsys", L"Terminal", L"MS Serif", L"Small Fonts"};
    static const WCHAR *const cjk[] = {L"SimSun", L"\x5b8b\x4f53", L"@SimSun", L"Microsoft YaHei", L"\x5fae\x8f6f\x96c5\x9ed1", L"MS Gothic",
                                       L"@MS Gothic", L"\xff2d\xff33 \x30b4\x30b7\x30c3\x30af"};
    static const WCHAR *const symbols[] = {L"Symbol", L"Wingdings", L"Webdings"};
    static const BYTE sets[] = {ANSI_CHARSET, SYMBOL_CHARSET, SHIFTJIS_CHARSET, GB2312_CHARSET, RUSSIAN_CHARSET, OEM_CHARSET, 77, 99};
    HDC dc = GetDC(NULL), mem = CreateCompatibleDC(dc);
    int ret, i, j, n;
    fl_all = HeapAlloc(GetProcessHeap(), 0, FL_MOST * sizeof *fl_all);

    /* 一个家族：每一样、每一种字符集各一回 */
    ret = fl_ask(dc, L"Arial", DEFAULT_CHARSET);
    fl_list("arial", ret, 0);
    for (i = 0; i < fl_n; i++) {
        static const char *const names[] = {"arial_regular", "arial_bold", "arial_italic"};
        const LOGFONTW *l = &fl_all[i].lf.elfLogFont;
        if (l->lfCharSet != ANSI_CHARSET) continue;
        j = l->lfWeight == 400 && !l->lfItalic ? 0 : l->lfWeight == 700 && !l->lfItalic ? 1 : l->lfWeight == 400 ? 2 : -1;
        if (j >= 0) fl_numbers(names[j], &fl_all[i]);
    }
    /* 照给的 LOGFONT 原样建出来，度量和列的时候给的一不一样 */
    if (fl_n) {
        HFONT f = CreateFontIndirectW(&fl_all[0].lf.elfLogFont);
        HGDIOBJ old = SelectObject(dc, f);
        TEXTMETRICW tm;
        GetTextMetricsW(dc, &tm);
        printf("Window/fontlist_round_trip\tsame=%d height=%ld,%ld ave=%ld,%ld\n", !memcmp(&tm, &fl_all[0].tm, offsetof(TEXTMETRICW, tmFirstChar)),
               tm.tmHeight, fl_all[0].tm.ntmTm.tmHeight, tm.tmAveCharWidth, fl_all[0].tm.ntmTm.tmAveCharWidth);
        SelectObject(dc, old);
        DeleteObject(f);
    }
    ret = fl_ask(dc, L"Courier New", ANSI_CHARSET);
    fl_list("courier_new_ansi", ret, 1);
    if (fl_n) fl_numbers("courier_new_numbers", &fl_all[0]);
    ret = fl_ask(dc, L"Times New Roman", ANSI_CHARSET);
    fl_list("times_ansi", ret, 1);
    if (fl_n) fl_numbers("times_numbers", &fl_all[0]);

    /* 一种字符集 */
    for (i = 0; i < (int)(sizeof sets); i++) {
        char name[32];
        ret = fl_ask(dc, L"Arial", sets[i]);
        sprintf(name, "arial_cs%d", sets[i]);
        fl_list(name, ret, 0);
    }

    /* 别的名字：替换的、没有的、点阵的 */
    for (i = 0; i < (int)(sizeof others / sizeof others[0]); i++) {
        SetLastError(0xdead);
        ret = fl_ask(dc, others[i], DEFAULT_CHARSET);
        printf("Window/fontlist_%s", lstrcmpW(others[i], L"MS Shell Dlg") && lstrcmpW(others[i], L"MS Shell Dlg 2") ? "name_" : "dialog_");
        fl_word(others[i]);
        printf("\tret=%d n=%d", ret, fl_n);
        for (j = 0; j < fl_n && j < 3; j++) {
            printf(" | ");
            fl_word(fl_all[j].lf.elfLogFont.lfFaceName);
            printf("/");
            fl_word(fl_all[j].lf.elfStyle);
            printf(":%d,%ld,%lu", fl_all[j].lf.elfLogFont.lfCharSet, fl_all[j].type & 1 ? fl_all[j].lf.elfLogFont.lfHeight : 0, fl_all[j].type);
        }
        printf("\n");
    }
    for (i = 0; i < (int)(sizeof cjk / sizeof cjk[0]); i++) {
        ret = fl_ask(dc, cjk[i], DEFAULT_CHARSET);
        printf("Window/fontlist_cjk_");
        fl_word(cjk[i]);
        printf("\tret=%d n=%d", ret, fl_n);
        for (j = 0; j < fl_n && j < 12; j++) {
            printf(" | ");
            fl_word(fl_all[j].lf.elfLogFont.lfFaceName);
            printf("/");
            fl_word(fl_all[j].lf.elfStyle);
            printf(":%d,pf%02x,full=", fl_all[j].lf.elfLogFont.lfCharSet, fl_all[j].lf.elfLogFont.lfPitchAndFamily);
            fl_word(fl_all[j].lf.elfFullName);
        }
        printf("\n");
    }
    for (i = 0; i < 3; i++) {
        ret = fl_ask(dc, symbols[i], DEFAULT_CHARSET);
        printf("Window/fontlist_symbol_");
        fl_word(symbols[i]);
        printf("\tret=%d n=%d", ret, fl_n);
        for (j = 0; j < fl_n && j < 3; j++) {
            printf(" | cs%d,pf%02x,", fl_all[j].lf.elfLogFont.lfCharSet, fl_all[j].lf.elfLogFont.lfPitchAndFamily);
            fl_word(fl_all[j].lf.elfScript);
        }
        printf(" ansi=%d,%d", fl_ask(dc, symbols[i], ANSI_CHARSET), fl_n);
        printf("\n");
    }

    /* 停、答几 */
    {
        LOGFONTW lf;
        memset(&lf, 0, sizeof lf);
        lf.lfCharSet = DEFAULT_CHARSET;
        lstrcpyW(lf.lfFaceName, L"Arial");
        fl_n = 0; fl_answer = 7; fl_stop_after = 0;
        ret = EnumFontFamiliesExW(dc, &lf, fl_each, 1, 0);
        printf("Window/fontlist_answer\tseven=%d,%d", ret, fl_n > 1);
        fl_n = 0; fl_stop_after = 1;
        ret = EnumFontFamiliesExW(dc, &lf, fl_each, 1, 0);
        printf(" stop=%d,%d", ret, fl_n);
        fl_n = 0; fl_stop_after = 0; fl_answer = -3;
        ret = EnumFontFamiliesExW(dc, &lf, fl_each, 1, 0);
        printf(" minus=%d\n", ret);
    }

    /* 不给名字：同一个家族、同一种字符集只来一回；Arial 来哪几回；类型有哪几种 */
    ret = fl_ask(dc, NULL, DEFAULT_CHARSET);
    n = fl_n < FL_MOST ? fl_n : FL_MOST;
    {
        int twice = 0, apart = 0, types = 0, at = 0, extra = 0;
        for (i = 0; i < n; i++) {
            types |= 1 << fl_all[i].type;
            if (at == 0 || !fl_same_family(i, i - 1)) {
                for (j = 0; j < i - 1; j++) if (fl_same_family(i, j)) { apart++; break; }
            }
            at = 1;
            for (j = 0; j < i; j++) {
                if (fl_same_family(i, j) && fl_all[i].lf.elfLogFont.lfCharSet == fl_all[j].lf.elfLogFont.lfCharSet) { twice++; break; }
            }
            if (fl_all[i].lf.elfLogFont.lfFaceName[0] == '@') extra++;
        }
        printf("Window/fontlist_all\tret=%d some=%d twice=%d apart=%d types=%x vertical=%d", ret, fl_n > 30, twice, apart, types, extra > 0);
        for (i = 0; i < n; i++) {
            if (lstrcmpW(fl_all[i].lf.elfLogFont.lfFaceName, L"Arial")) continue;
            printf(" | ");
            fl_word(fl_all[i].lf.elfStyle);
            printf("/");
            fl_word(fl_all[i].lf.elfScript);
        }
        printf("\n");
        printf("Window/fontlist_info_names\tn=%d", fl_n);
        for (i = 0; i < n; i++) {
            if (i && fl_same_family(i, i - 1)) continue;
            printf(" ");
            fl_word(fl_all[i].lf.elfLogFont.lfFaceName);
        }
        printf("\n");
    }
    {
        int all = fl_n, wrong = 0;
        LOGFONTW lf;
        memset(&lf, 0, sizeof lf);
        lf.lfCharSet = ANSI_CHARSET;
        fl_n = 0; fl_answer = 1;
        ret = EnumFontFamiliesExW(dc, &lf, fl_each, 1, 0);
        for (i = 0; i < fl_n && i < FL_MOST; i++) wrong += fl_all[i].lf.elfLogFont.lfCharSet != ANSI_CHARSET;
        printf("Window/fontlist_all_ansi\tret=%d fewer=%d wrong=%d", ret, fl_n < all, wrong);
        fl_n = 0;
        ret = EnumFontFamiliesExW(dc, NULL, fl_each, 1, 0);
        printf(" null=%d,%d", ret, fl_n == all);
        /* 粗细、斜体、高给了什么不管 */
        lf.lfCharSet = DEFAULT_CHARSET;
        lf.lfWeight = 700;
        lf.lfItalic = 1;
        lf.lfHeight = 5;
        lf.lfPitchAndFamily = FIXED_PITCH;
        fl_n = 0;
        ret = EnumFontFamiliesExW(dc, &lf, fl_each, 1, 0);
        printf(" others=%d,%d\n", ret, fl_n == all);
    }

    /* 老的两个：EnumFontFamiliesW、EnumFontsW */
    fl_n = 0;
    ret = EnumFontFamiliesW(dc, L"Arial", fl_each, 1);
    fl_list("families_arial", ret, 1);
    fl_n = 0;
    ret = EnumFontFamiliesW(dc, NULL, fl_each, 1);
    {
        int twice = 0;
        n = fl_n < FL_MOST ? fl_n : FL_MOST;
        for (i = 0; i < n; i++) for (j = 0; j < i; j++) if (fl_same_family(i, j)) { twice++; break; }
        printf("Window/fontlist_families_all\tret=%d twice=%d", ret, twice);
        for (i = 0; i < n; i++) {
            if (lstrcmpW(fl_all[i].lf.elfLogFont.lfFaceName, L"Arial")) continue;
            printf(" | ");
            fl_word(fl_all[i].lf.elfStyle);
            printf(":%d,", fl_all[i].lf.elfLogFont.lfCharSet);
            fl_word(fl_all[i].lf.elfScript);
        }
        printf("\n");
    }
    fl_n = 0;
    ret = EnumFontsW(dc, L"Arial", fl_each, 0);
    printf("Window/fontlist_fonts_arial\tret=%d n=%d", ret, fl_n);
    for (i = 0; i < fl_n && i < 8; i++)
        printf(" | %ld,%d,cs%d,%lu", fl_all[i].lf.elfLogFont.lfWeight, fl_all[i].lf.elfLogFont.lfItalic, fl_all[i].lf.elfLogFont.lfCharSet,
               fl_all[i].type);
    printf("\n");

    /* 内存 DC、不对的 DC、没有 DC */
    n = fl_ask(dc, L"Arial", DEFAULT_CHARSET) ? fl_n : -1;
    ret = fl_ask(mem, L"Arial", DEFAULT_CHARSET);
    printf("Window/fontlist_dc\tmem=%d,%d", ret, fl_n == n);
    SetLastError(0xdead);
    ret = fl_ask(NULL, L"Arial", DEFAULT_CHARSET);
    printf(" null=%d,%d,e%lx", ret, fl_n, GetLastError());
    SetLastError(0xdead);
    ret = fl_ask((HDC)(ULONG_PTR)0x12345678, L"Arial", DEFAULT_CHARSET);
    printf(" bad=%d,%d,e%lx\n", ret, fl_n, GetLastError());

    HeapFree(GetProcessHeap(), 0, fl_all);
    DeleteDC(mem);
    ReleaseDC(NULL, dc);
}
