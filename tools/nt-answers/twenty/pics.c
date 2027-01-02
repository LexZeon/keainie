// SPDX-License-Identifier: MIT
// WebP、HEIF、AVIF：自带的几张小图读一遍，说格式、大小、帧数和像素；给了文件名就读那些文件。
// 问得到的真 Windows（GitHub 那几台）没装扩展，一律答 88982f8b，所以答案是自己定的：像素格式照真机的组件自己说的
// （wic/windows-2025.tsv 里那三行 formats），像素照自己造图时写进去的颜色，HEIC、AVIF 是有损的，差几级。
// 图都是自己造的：WebP 手写，别的用 Mac 的 ImageIO 从 6x4 的渐变编出来。
#define COBJMACROS
#include <initguid.h>
#include <windows.h>
#include <wincodec.h>
#include <stdio.h>
#include <string.h>
static IWICImagingFactory *fac;
static const char *name(const GUID *f)
{
    static char b[64];
    if (IsEqualGUID(f, &GUID_WICPixelFormat32bppRGBA)) return "RGBA"; if (IsEqualGUID(f, &GUID_WICPixelFormat32bppBGR)) return "BGRX";
    if (IsEqualGUID(f, &GUID_WICPixelFormat24bppRGB)) return "RGB24"; if (IsEqualGUID(f, &GUID_WICPixelFormat32bppBGRA)) return "BGRA";
    sprintf(b, "%08lx", f->Data1); return b;
}
static void show(const char *what, IWICBitmapDecoder *d)
{
    UINT n = 0, k, w, h, x; GUID c = {0}, f; IWICBitmapFrameDecode *r; BYTE b[256]; HRESULT hr; double dx, dy; IWICFormatConverter *cv; IWICBitmapSource *t; DWORD caps = 0;
    IWICBitmapDecoder_GetFrameCount(d, &n); IWICBitmapDecoder_GetContainerFormat(d, &c); IWICBitmapDecoder_QueryCapability(d, NULL, &caps);
    printf("%s 容器 %08lx 帧 %u\n", what, c.Data1, n);
    for (k = 0; k < n && k < 4; k++) {
        if ((hr = IWICBitmapDecoder_GetFrame(d, k, &r))) { printf("  %u 帧 %08lx\n", k, hr); continue; }
        IWICBitmapFrameDecode_GetPixelFormat(r, &f); IWICBitmapFrameDecode_GetSize(r, &w, &h); IWICBitmapFrameDecode_GetResolution(r, &dx, &dy); x = 9; IWICBitmapFrameDecode_GetColorContexts(r, 0, NULL, &x);
        printf("  %u %s %ux%u %.0f,%.0f 色彩 %u", k, name(&f), w, h, dx, dy, x);
        { WICRect one = { 0, 0, w < 8 ? w : 8, h < 2 ? h : 2 }; memset(b, 0xcc, sizeof(b)); hr = IWICBitmapFrameDecode_CopyPixels(r, &one, 32, 64, b); printf(" %08lx", hr); for (x = 0; x < one.Width * 4; x++) printf("%s%02x", x % 4 ? "" : " ", b[x]); }
        IWICImagingFactory_CreateFormatConverter(fac, &cv); hr = IWICFormatConverter_Initialize(cv, (IWICBitmapSource *)r, &GUID_WICPixelFormat32bppPBGRA, 0, NULL, 0, 0); memset(b, 0xcc, sizeof(b));
        { WICRect last = { w - 1, h - 1, 1, 1 }; if (!hr) hr = IWICFormatConverter_CopyPixels(cv, &last, 4, 4, b); printf(" 末点 %08lx %02x%02x%02x%02x\n", hr, b[0], b[1], b[2], b[3]); }
        IWICFormatConverter_Release(cv); IWICBitmapFrameDecode_Release(r);
    }
}
static const struct { const char *what; const char *b; } own[] = {
    { "有损的 WebP",
      "UklGRiIAAABXRUJQVlA4IBYAAAAwAQCdASoBAAEADsD+JaQAA3AAAAAA" },
    { "无损半透明的 WebP",
      "UklGRhoAAABXRUJQVlA4TA0AAAAvAkAAEChZkStTwAIAAA==" },
    { "会动的 WebP",
      "UklGRoAAAABXRUJQVlA4WAoAAAASAAAAAwAAAQAAQU5JTQYAAAAAAAAAAABBTk1GJgAAAAAAAAAAAAMAAAEAAGQAAABWUDhMDQAAAC8DQAAAKE"
      "D/C9D/AgAAQU5NRiYAAAABAAAAAAABAAABAADIAAAAVlA4TA0AAAAvAUAAAChAAfrf/wIAAA==" },
    { "HEIC",
      "AAAAKGZ0eXBoZWljAAAAAG1pZjFNaUhFTWlQcm1pYWZNaUhCaGVpYwAAAoFtZXRhAAAAAAAAACFoZGxyAAAAAAAAAABwaWN0AAAAAAAAAAAAAA"
      "AAAAAAACRkaW5mAAAAHGRyZWYAAAAAAAAAAQAAAAx1cmwgAAAAAQAAAA5waXRtAAAAAAABAAAAOGlpbmYAAAAAAAIAAAAVaW5mZQIAAAAAAQAA"
      "aHZjMQAAAAAVaW5mZQIAAAEAAgAAaHZjMQAAAAAaaXJlZgAAAAAAAAAOYXV4bAACAAEAAQAAAaRpcHJwAAABe2lwY28AAAATY29scm5jbHgAAg"
      "ACAAaAAAAADGNsbGkAywBAAAAAFGlzcGUAAAAAAAAABgAAAAQAAAAJaXJvdAAAAAAQcGl4aQAAAAADCAgIAAAADnBpeGkAAAAAAQgAAAA3YXV4"
      "QwAAAAB1cm46bXBlZzpoZXZjOjIwMTU6YXV4aWQ6MQAAAAAMAAAACE4BpQQAAf5AAAAAcWh2Y0MBA3AAAACwAAAAAAAe8AD8/fj4AAALA6AAAQ"
      "AXQAEMAf//A3AAAAMAsAAAAwAAAwAecCShAAEAI0IBAQNwAAADALAAAAMAAAMAHqAUIEHAnQ/iHuRZVNwICBgCogABAAlEAcBhcshEU2QAAABx"
      "aHZjQwEECAAAAL/IAAAAAB7wAPz8+PgAAAsDoAABABdAAQwB//8ECAAAAwC/yAAAAwAAHhcCQKEAAQAjQgEBBAgAAAMAv8gAAAMAAB7AUIEHAT"
      "cHuIF7kWVTcCAgIAiiAAEACUQBwGHSyERTZAAAACFpcG1hAAAAAAAAAAIAAQaBAgMFiIQAAgUDBoeJhAAAACxpbG9jAAAAAEQAAAIAAQAAAAEA"
      "AAK5AAAAUwACAAAAAQAAAwwAAAA2AAAAAW1kYXQAAAAAAAAAmQAAAE8oAa+jcRphLbC7q0/5FwWx7x6upp9mwvllYc7YPPdvRpdolH//uPJESF"
      "PA+jVe4TUnnmU/eles/8BSxjtvOjxYog/5cH9elo81H02wsKsGAAAAMigBr0aCItPPIDyglCdG7QhsPguEZ0roGC/FI/JezkzJ//eKbWlUMe5Y"
      "/qV8HV5/SMGA" },
    { "转过的 HEIC",
      "AAAAKGZ0eXBoZWljAAAAAG1pZjFNaUhFTWlQcm1pYWZNaUhCaGVpYwAAArJtZXRhAAAAAAAAACFoZGxyAAAAAAAAAABwaWN0AAAAAAAAAAAAAA"
      "AAAAAAACRkaW5mAAAAHGRyZWYAAAAAAAAAAQAAAAx1cmwgAAAAAQAAAA5waXRtAAAAAAABAAAATWlpbmYAAAAAAAMAAAAVaW5mZQIAAAAAAQAA"
      "aHZjMQAAAAAVaW5mZQIAAAEAAgAAaHZjMQAAAAAVaW5mZQIAAAEAAwAARXhpZgAAAAAoaXJlZgAAAAAAAAAOYXV4bAACAAEAAQAAAA5jZHNjAA"
      "MAAQABAAABpGlwcnAAAAF7aXBjbwAAABNjb2xybmNseAACAAIABoAAAAAMY2xsaQDLAEAAAAAUaXNwZQAAAAAAAAAGAAAABAAAAAlpcm90AwAA"
      "ABBwaXhpAAAAAAMICAgAAAAOcGl4aQAAAAABCAAAADdhdXhDAAAAAHVybjptcGVnOmhldmM6MjAxNTphdXhpZDoxAAAAAAwAAAAITgGlBAAB/k"
      "AAAABxaHZjQwEDcAAAALAAAAAAAB7wAPz9+PgAAAsDoAABABdAAQwB//8DcAAAAwCwAAADAAADAB5wJKEAAQAjQgEBA3AAAAMAsAAAAwAAAwAe"
      "oBQgQcCdD+Ie5FlU3AgIGAKiAAEACUQBwGFyyERTZAAAAHFodmNDAQQIAAAAv8gAAAAAHvAA/Pz4+AAACwOgAAEAF0ABDAH//wQIAAADAL/IAA"
      "ADAAAeFwJAoQABACNCAQEECAAAAwC/yAAAAwAAHsBQgQcBNwe4gXuRZVNwICAgCKIAAQAJRAHAYdLIRFNkAAAAIWlwbWEAAAAAAAAAAgABBoEC"
      "AwWIhAACBQMGh4mEAAAAOmlsb2MAAAAARAAAAwABAAAAAQAAAw4AAABTAAIAAAABAAADYQAAADYAAwAAAAEAAALqAAAAJAAAAAFtZGF0AAAAAA"
      "AAAL0AAAAGRXhpZgAATU0AKgAAAAgAAQESAAMAAAABAAYAAAAAAAAAAABPKAGvo3EaYS2wu6tP+RcFse8erqafZsL5ZWHO2Dz3b0aXaJR//7jy"
      "REhTwPo1XuE1J55lP3pXrP/AUsY7bzo8WKIP+XB/XpaPNR9NsLCrBgAAADIoAa9GgiLTzyA8oJQnRu0IbD4LhGdK6BgvxSPyXs5Myf/3im1pVD"
      "HuWP6lfB1ef0jBgA==" },
    { "带色彩配置的 HEIC",
      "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"
      "==" },
    { "AVIF",
      "AAAAIGZ0eXBhdmlmAAAAAE1pUHJhdmlmbWlhZm1pZjEAAAG3bWV0YQAAAAAAAAAhaGRscgAAAAAAAAAAcGljdAAAAAAAAAAAAAAAAAAAAAAkZG"
      "luZgAAABxkcmVmAAAAAAAAAAEAAAAMdXJsIAAAAAEAAAAOcGl0bQAAAAAAAQAAADhpaW5mAAAAAAACAAAAFWluZmUCAAAAAAEAAGF2MDEAAAAA"
      "FWluZmUCAAABAAIAAGF2MDEAAAAAGmlyZWYAAAAAAAAADmF1eGwAAgABAAEAAADaaXBycAAAALFpcGNvAAAAE2NvbHJuY2x4AAIAAgAGgAAAAA"
      "xjbGxpAMsAQAAAABRpc3BlAAAAAAAAAAYAAAAEAAAACWlyb3QAAAAAEHBpeGkAAAAAAwgICAAAAA5waXhpAAAAAAEIAAAAN2F1eEMAAAAAdXJu"
      "Om1wZWc6aGV2YzoyMDE1OmF1eGlkOjEAAAAADAAAAAhOAaUEAAH+QAAAAAxhdjFDgQAMAAAAAAxhdjFDgQAcAAAAACFpcG1hAAAAAAAAAAIAAQ"
      "aBAgMFiIQAAgUDBoeJhAAAACxpbG9jAAAAAEQAAAIAAQAAAAEAAAHnAAAAOgACAAAAAQAAAiEAAAApAAAAAW1kYXQAAAAAAAAAcxIACgwAAAAB"
      "Dc//gQICBoQyKBABkgAIIIIgPO6ldXfXH09CwNPzD9xGzu1JaP0j6jE/lcHz0UPDBGASAAoJAAAAAQ3P/4KgMhoQAY4AIIoKpNaCGmTUo62G7f"
      "HWOgCxZ44KJQ==" },
    { "只有头",
      "UklGRgQAAABXRUJQ" },
    { "没写完",
      "UklGRiIAAABXRUJQVlA4IBYAAAAwAQA=" },
};
static int unpack(const char *s, BYTE *out)
{
    static const char abc[] = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    unsigned v = 0; int have = 0, n = 0;
    for (; *s && *s != '='; s++) { v = v << 6 | (unsigned)(strchr(abc, *s) - abc); have += 6; if (have >= 8) { have -= 8; out[n++] = (BYTE)(v >> have); } }
    return n;
}
int main(int c, char **v)
{
    static BYTE bytes[4096]; int i, n; HRESULT hr; IWICBitmapDecoder *d; WCHAR w[300];
    CoInitialize(NULL); CoCreateInstance(&CLSID_WICImagingFactory, NULL, CLSCTX_INPROC_SERVER, &IID_IWICImagingFactory, (void **)&fac);
    for (i = 0; c < 2 && i < (int)ARRAYSIZE(own); i++) {
        IWICStream *s; d = NULL; n = unpack(own[i].b, bytes); IWICImagingFactory_CreateStream(fac, &s); IWICStream_InitializeFromMemory(s, bytes, n);
        hr = IWICImagingFactory_CreateDecoderFromStream(fac, (IStream *)s, NULL, WICDecodeMetadataCacheOnDemand, &d);
        if (hr) printf("%s %08lx\n", own[i].what, hr); else show(own[i].what, d);
    }
    for (i = 1; i < c; i++) {
        d = NULL; MultiByteToWideChar(CP_ACP, 0, v[i], -1, w, 300); hr = IWICImagingFactory_CreateDecoderFromFilename(fac, w, NULL, GENERIC_READ, WICDecodeMetadataCacheOnDemand, &d);
        if (hr) printf("%s %08lx\n", strrchr(v[i], '\\') ? strrchr(v[i], '\\') + 1 : v[i], hr); else show(strrchr(v[i], '\\') ? strrchr(v[i], '\\') + 1 : v[i], d);
    }
    return 0;
}
