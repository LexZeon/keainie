// SPDX-License-Identifier: MIT
// 系统自带的文件类型：双击快捷方式、.exe、.bat、.msi、.reg 靠 HKEY_CLASSES_ROOT 里登记的这些。一行一格：键、值的名字、种类、内容。
// 只问开得起来要的（文档「File Types」「Verbs and File Associations」）：扩展名是哪一类，这一类的默认动词、每个动词的命令、图标、几个记号。
// 资源里的字（@ 开头的）、每台机器不一样的不问。 库：-ladvapi32
#include <stdio.h>
#include <string.h>
#include <windows.h>

static void value(HKEY k, const char *path, const char *name)
{
    BYTE data[2000];
    DWORD size = sizeof data - 1, kind;
    if (RegQueryValueExA(k, name, NULL, &kind, data, &size)) return;
    data[size] = 0;
    if ((kind == REG_SZ || kind == REG_EXPAND_SZ) && data[0] == '@') return;
    printf("%s/%s\t%lu ", path, *name ? name : "default", kind);
    if (kind == REG_SZ || kind == REG_EXPAND_SZ) printf("%s\n", (char *)data);
    else {
        for (DWORD i = 0; i < size && i < 64; i++) printf("%02x", data[i]);
        printf("\n");
    }
}

static HKEY open(const char *path)
{
    HKEY k;
    return RegOpenKeyExA(HKEY_CLASSES_ROOT, path, 0, KEY_READ, &k) ? NULL : k;
}

static void kind_of(const char *name)
{
    static const char *flags[] = { "", "EditFlags", "IsShortcut", "NeverShowExt", "AlwaysShowExt", "BrowserFlags" };
    static const char *each[] = { "", "HasLUAShield", "Extended", "LegacyDisable", "MultiSelectModel", "NeverDefault", "SuppressionPolicy" };
    static const char *commands[] = { "", "IsolatedCommand", "DelegateExecute" };
    char path[600], verb[300];
    HKEY k = open(name);
    printf("%s/there\t%d\n", name, k != NULL);
    if (!k) return;
    for (int i = 0; i < 6; i++) value(k, name, flags[i]);
    RegCloseKey(k);
    sprintf(path, "%s\\DefaultIcon", name);
    if ((k = open(path))) { value(k, path, ""); RegCloseKey(k); }
    sprintf(path, "%s\\shell", name);
    HKEY shell = open(path);
    if (shell) {
        value(shell, path, "");
        for (DWORD i = 0;; i++) {
            DWORD n = sizeof verb;
            if (RegEnumKeyExA(shell, i, verb, &n, NULL, NULL, NULL, NULL)) break;
            sprintf(path, "%s\\shell\\%s", name, verb);
            printf("%s/there\t1\n", path);
            if ((k = open(path))) { for (int j = 0; j < 7; j++) value(k, path, each[j]); RegCloseKey(k); }
            strcat(path, "\\command");
            if ((k = open(path))) { for (int j = 0; j < 3; j++) value(k, path, commands[j]); RegCloseKey(k); }
        }
        RegCloseKey(shell);
    }
    sprintf(path, "%s\\shellex\\ContextMenuHandlers", name);
    HKEY handlers = open(path);
    if (handlers) {
        for (DWORD i = 0;; i++) {
            DWORD n = sizeof verb;
            if (RegEnumKeyExA(handlers, i, verb, &n, NULL, NULL, NULL, NULL)) break;
            sprintf(path, "%s\\shellex\\ContextMenuHandlers\\%s", name, verb);
            printf("%s/there\t1\n", path);
            if ((k = open(path))) { value(k, path, ""); RegCloseKey(k); }
        }
        RegCloseKey(handlers);
    }
    sprintf(path, "%s\\shellex\\IconHandler", name);
    if ((k = open(path))) { value(k, path, ""); RegCloseKey(k); }
}

int main(void)
{
    static const char *extensions[] = { ".lnk", ".exe", ".com", ".bat", ".cmd", ".pif", ".scr", ".msi", ".msp", ".reg", ".txt", ".log", ".ini", ".inf",
        ".dll", ".sys", ".cpl", ".url", ".vbs", ".vbe", ".js", ".jse", ".wsf", ".wsh", ".hta", ".chm", ".hlp", ".ico", ".cur", ".ani", ".fon", ".ttf", ".ttc", ".otf",
        ".ocx", ".drv", ".cat", ".cer", ".msc", ".scf", ".library-ms", ".theme", ".cab", ".zip", ".rtf", ".xml", ".htm", ".html", ".bmp", ".png", ".jpg", ".gif" };
    static const char *kinds[] = { "lnkfile", "exefile", "comfile", "batfile", "cmdfile", "piffile", "scrfile", "Msi.Package", "Msi.Patch", "regfile", "txtfile",
        "txtfilelegacy", "inifile", "inffile", "dllfile", "sysfile", "cplfile", "InternetShortcut", "VBSFile", "VBEFile", "JSFile", "JSEFile", "WSFFile", "WSHFile", "htafile",
        "chm.file", "hlpfile", "icofile", "curfile", "anifile", "fonfile", "ttffile", "ttcfile", "otffile", "ocxfile", "drvfile", "MSCFile", "themefile",
        "Folder", "Directory", "Drive", "*", "AllFilesystemObjects", "Unknown", "SHCmdFile" };
    for (int i = 0; i < (int)(sizeof extensions / sizeof *extensions); i++) {
        HKEY k = open(extensions[i]);
        printf("%s/there\t%d\n", extensions[i], k != NULL);
        if (!k) continue;
        value(k, extensions[i], "");
        value(k, extensions[i], "Content Type");
        value(k, extensions[i], "PerceivedType");
        RegCloseKey(k);
    }
    for (int i = 0; i < (int)(sizeof kinds / sizeof *kinds); i++) kind_of(kinds[i]);
    return 0;
}
