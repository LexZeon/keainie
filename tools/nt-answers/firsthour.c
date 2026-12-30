// SPDX-License-Identifier: MIT
/* 微软 [MS-SHLLINK] 2.1、2.3、2.4、2.5.4，IPersistStream::Load、IShellLinkW::GetPath。
 * 同一快捷方式的本地路径、相对路径、环境块各说各的，GetPath 取谁？
 * 只拼内存流，不保存快捷方式，不调用 Resolve，不打开目标。变量只设在本进程里。 */
#define COBJMACROS
#include <windows.h>
#include <shlobj.h>
#include <stdio.h>
#include <string.h>

static void put32(BYTE *p, DWORD v) { memcpy(p, &v, sizeof v); }

/* 只用下列定长样本。LinkInfo 的本地路径用 ASCII，环境块两种写法相同。 */
static ULONG sample(BYTE *b, DWORD flags)
{
    static const char local[] = "C:\\KHLocal\\a.exe";
    static const WCHAR relative[] = L".\\relative.exe";
    static const char var[] = "%KH_HOUR%\\env.exe";
    static const WCHAR wide[] = L"%KH_HOUR%\\env.exe";
    BYTE *p = b + 0x4c;
    put32(b, 0x4c);
    memcpy(b + 4, &CLSID_ShellLink, sizeof(CLSID_ShellLink));
    put32(b + 0x14, flags | 0x80);
    put32(b + 0x3c, SW_SHOWNORMAL);
    if (flags & 2) {
        const DWORD base = 28 + 17, suffix = base + sizeof local;
        put32(p, suffix + 1);
        put32(p + 4, 28);
        put32(p + 8, 1);
        put32(p + 12, 28);
        put32(p + 16, base);
        put32(p + 24, suffix);
        put32(p + 28, 17);
        put32(p + 32, DRIVE_FIXED);
        put32(p + 40, 16);
        memcpy(p + base, local, sizeof local);
        p += suffix + 1;
    }
    if (flags & 8) {
        WORD len = ARRAYSIZE(relative) - 1;
        memcpy(p, &len, 2);
        memcpy(p + 2, relative, len * 2);
        p += 2 + len * 2;
    }
    if (flags & 0x200) {
        put32(p, 0x314);
        put32(p + 4, 0xa0000001);
        memcpy(p + 8, var, sizeof var);
        memcpy(p + 268, wide, sizeof wide);
        p += 0x314;
    }
    put32(p, 0);
    return (ULONG)(p + 4 - b);
}

static void ask(DWORD flags, DWORD how)
{
    BYTE bytes[2048] = {0};
    ULONG size = sample(bytes, flags), written = 0;
    IStream *stream = NULL;
    IPersistStream *load = NULL;
    IShellLinkW *link = NULL;
    LARGE_INTEGER start = {0};
    WCHAR path[MAX_PATH] = {0};
    HRESULT hr = CreateStreamOnHGlobal(NULL, TRUE, &stream);
    if (SUCCEEDED(hr)) hr = IStream_Write(stream, bytes, size, &written);
    if (SUCCEEDED(hr) && written != size) hr = E_FAIL;
    if (SUCCEEDED(hr)) hr = IStream_Seek(stream, start, STREAM_SEEK_SET, NULL);
    if (SUCCEEDED(hr)) hr = CoCreateInstance(&CLSID_ShellLink, NULL, CLSCTX_INPROC_SERVER,
                                            &IID_IShellLinkW, (void **)&link);
    if (SUCCEEDED(hr)) hr = IShellLinkW_QueryInterface(link, &IID_IPersistStream, (void **)&load);
    if (SUCCEEDED(hr)) hr = IPersistStream_Load(load, stream);
    printf("Hour/%08lx_%lu\tload=%08lx", flags, how, (DWORD)hr);
    if (SUCCEEDED(hr)) {
        hr = IShellLinkW_GetPath(link, path, ARRAYSIZE(path), NULL, how);
        path[ARRAYSIZE(path)-1] = 0;
        /* 不打印真目录。 */
        const char *answer = !path[0] ? "empty" : wcsstr(path,L"%KH_HOUR%") ? "raw" :
            wcsstr(path,L"env.exe") ? "env" : wcsstr(path,L"relative.exe") ? "relative" :
            wcsstr(path,L"a.exe") ? "local" : "other";
        printf(" get=%08lx path=%s", (DWORD)hr, answer);
    }
    puts("");
    if (load) IPersistStream_Release(load);
    if (link) IShellLinkW_Release(link);
    if (stream) IStream_Release(stream);
}

int main(void)
{
    /* HasLinkInfo、HasRelativePath、HasExpString、PreferEnvironmentPath。每次重建，免得前一次缓存。 */
    const DWORD cases[] = {2, 8, 0x200, 0x202, 0x208, 0x20a, 0x02000202, 0x0200020a};
    if (!SetEnvironmentVariableW(L"KH_HOUR", L"C:\\KHVariable")) return 1;
    if (FAILED(CoInitializeEx(NULL, COINIT_APARTMENTTHREADED))) return 2;
    for (unsigned i = 0; i < ARRAYSIZE(cases); ++i) {
        ask(cases[i], 0);
        ask(cases[i], SLGP_RAWPATH);
    }
    CoUninitialize();
    return 0;
}
