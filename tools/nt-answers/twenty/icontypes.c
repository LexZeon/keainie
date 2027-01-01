/* 常见文件类型：扩展名 → 类 → 显示名、图标、大类；此电脑这些的名字 */
#include <stdio.h>
#include <windows.h>
#include <shlobj.h>
#include <shellapi.h>
static const char *ext[] = { ".7z",".aac",".ai",".aif",".aiff",".apk",".appx",".asf",".au",".avi",".bin",".bmp",".c",".cab",".cbz",".cda",".config",".cpp",".cs",".css",".csv",".cur",".dat",".db",".dds",".dib",".doc",".docx",".emf",".epub",".eps",".flac",".flv",".gif",".gz",".h",".heic",".htm",".html",".ico",".ini",".iso",".jar",".java",".jfif",".jpe",".jpeg",".jpg",".js",".json",".log",".m2ts",".m3u",".m4a",".m4v",".md",".mid",".midi",".mka",".mkv",".mov",".mp2",".mp3",".mp4",".mpeg",".mpg",".mts",".nfo",".odt",".ogg",".ogv",".opus",".otf",".pdf",".php",".png",".ppt",".pptx",".ps1",".psd",".py",".rar",".raw",".rtf",".sh",".sql",".svg",".tar",".tga",".tif",".tiff",".toml",".torrent",".ts",".ttc",".ttf",".txt",".vhd",".vhdx",".vob",".wav",".webm",".webp",".wma",".wmf",".wmv",".woff",".wpl",".xaml",".xls",".xlsx",".xml",".xps",".xz",".yaml",".yml",".zip" };
static void val(const char *key, const char *name) { char b[400] = "-"; DWORD n = sizeof b; if (RegGetValueA(HKEY_CLASSES_ROOT, key, name, RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND, NULL, b, &n)) strcpy(b, "-"); printf(" [%s]", b); }
int main(void)
{
    static const char *ids[] = { "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}", "::{208D2C60-3AEA-1069-A2D7-08002B30309D}", "::{645FF040-5081-101B-9F08-00AA002F954E}", "::{26EE0668-A00A-44D7-9371-BEB064C98683}", "::{21EC2020-3AEA-1069-A2DD-08002B30309D}", "::{450D8FBA-AD25-11D0-98A8-0800361B1103}", "::{59031a47-3f72-44a7-89c5-5595fe6b30ee}", "::{031E4825-7B94-4dc3-B131-E946B44C8DD5}", "::{2227A280-3AEA-1069-A2DE-08002B30309D}", "::{F02C1A0D-BE21-4350-88B0-7367FC96EF3C}", "::{374DE290-123F-4565-9164-39C4925E467B}", "::{B4BFCC3A-DB2C-424C-B029-7FE99A87C641}" };
    static const char *seen[] = { "image", "audio", "video", "text", "compressed", "document", "system", "application", "gamemedia", "contacts" }; int i; setvbuf(stdout, NULL, _IONBF, 0); CoInitialize(NULL);
    for (i = 0; i < (int)(sizeof ext / sizeof *ext); i++) {
        char c[200] = "", k[300], name[40]; DWORD n = sizeof c; SHFILEINFOA f = {{0}}; RegGetValueA(HKEY_CLASSES_ROOT, ext[i], NULL, RRF_RT_REG_SZ, NULL, c, &n); printf("%s class [%s]\n", ext[i], c);
        if (*c) { printf("%s name", ext[i]); val(c, NULL); sprintf(k, "%s\\DefaultIcon", c); printf("\n%s icon", ext[i]); val(k, NULL); printf("\n"); }
        printf("%s kind", ext[i]); val(ext[i], "PerceivedType"); val(ext[i], "Content Type"); sprintf(k, "SystemFileAssociations\\%s\\DefaultIcon", ext[i]); val(k, NULL); sprintf(name, "x%s", ext[i]);
        SHGetFileInfoA(name, 0x80, &f, sizeof f, SHGFI_USEFILEATTRIBUTES | SHGFI_TYPENAME); printf("\n%s type {%s}\n", ext[i], f.szTypeName);
    }
    for (i = 0; i < (int)(sizeof seen / sizeof *seen); i++) { char k[200]; printf("seen %s", seen[i]); sprintf(k, "SystemFileAssociations\\%s\\DefaultIcon", seen[i]); val(k, NULL); sprintf(k, "SystemFileAssociations\\%s", seen[i]); val(k, NULL); printf("\n"); }
    for (i = 0; i < (int)(sizeof ids / sizeof *ids); i++) {
        WCHAR w[80]; PIDLIST_ABSOLUTE p = NULL; HRESULT hr; SHFILEINFOA f = {{0}}; MultiByteToWideChar(CP_ACP, 0, ids[i], -1, w, 80); hr = SHParseDisplayName(w, NULL, &p, 0, NULL); printf("%s %08lx", ids[i] + 2, hr);
        if (p) { SHGetFileInfoA((char *)p, 0, &f, sizeof f, SHGFI_PIDL | SHGFI_DISPLAYNAME | SHGFI_TYPENAME); printf(" {%s} {%s}", f.szDisplayName, f.szTypeName); memset(&f, 0, sizeof f); SHGetFileInfoA((char *)p, 0, &f, sizeof f, SHGFI_PIDL | SHGFI_ICONLOCATION); printf(" %s %d", strrchr(f.szDisplayName, '\\') ? strrchr(f.szDisplayName, '\\') + 1 : f.szDisplayName, f.iIcon); } printf("\n");
    }
    return 0;
}
