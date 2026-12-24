/* SPDX-License-Identifier: MIT
 * 没有的字体换成哪个（文档「CreateFontW」的 iCharSet、iPitchAndFamily、「LOGFONTW」）：名字没装时照字符集、照等宽还是有衬线挑；
 * 名字给空的也一样。window.c 在 main 前包含这个文件，调 probe_nofont()。 */
static void probe_nofont(void)
{
    static const BYTE sets[] = {0, 1, 2, 128, 129, 134, 136, 161, 162, 177, 178, 186, 204, 222, 238, 255, 77};
    static const struct { const char *name; BYTE pitch; } kinds[] = {
        {"any", 0}, {"fixed", FIXED_PITCH}, {"modern", FF_MODERN}, {"fixed_modern", FIXED_PITCH | FF_MODERN}, {"roman", FF_ROMAN}, {"swiss", FF_SWISS},
        {"variable_roman", VARIABLE_PITCH | FF_ROMAN}, {"variable_swiss", VARIABLE_PITCH | FF_SWISS}, {"script", FF_SCRIPT}, {"decorative", FF_DECORATIVE},
        {"fixed_roman", FIXED_PITCH | FF_ROMAN}, {"variable_modern", VARIABLE_PITCH | FF_MODERN}};
    static const WCHAR *const faces[] = {L"KeainieNoSuchFont", L""};
    HDC dc = CreateCompatibleDC(NULL); int i, k, f;
    for (f = 0; f < 2; f++) for (k = 0; k < (int)(sizeof kinds / sizeof kinds[0]); k++) {
        printf("Window/nofont_%s_%s\t", f ? "empty" : "missing", kinds[k].name);
        for (i = 0; i < (int)sizeof sets; i++) {
            LOGFONTW lf = {0}; HFONT font; HGDIOBJ old; WCHAR face[LF_FACESIZE] = {0}; TEXTMETRICW tm = {0};
            lf.lfHeight = -16; lf.lfWeight = 400; lf.lfCharSet = sets[i]; lf.lfPitchAndFamily = kinds[k].pitch; lstrcpynW(lf.lfFaceName, faces[f], LF_FACESIZE);
            font = CreateFontIndirectW(&lf); old = SelectObject(dc, font);
            GetTextFaceW(dc, LF_FACESIZE, face); GetTextMetricsW(dc, &tm);
            printf("%s%d:%ls/%d", i ? "," : "", sets[i], face, tm.tmCharSet);
            SelectObject(dc, old); DeleteObject(font);
        }
        printf("\n");
    }
    DeleteDC(dc);
}
