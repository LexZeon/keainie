/* SPDX-License-Identifier: MIT
 * 按 wic.c 的编法。Learn 的 IWICMetadataQueryWriter::SetMetadataByName
 * 没说明写完第一行后能否再改属性。分别问返回码和文件里的值。 */
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <wincodec.h>
#include <stdio.h>

#define TRY(call) do { HRESULT hr_ = (call); if (FAILED(hr_)) { \
    printf(" line=%d hr=%08lx", __LINE__, hr_); goto done; } } while (0)
#define DROP(obj) do { if (obj) IUnknown_Release((IUnknown *)(obj)); } while (0)

static void ask(IWICImagingFactory *factory, const char *name, const GUID *container, LPCWSTR path)
{
    IStream *s = NULL;
    IWICBitmapEncoder *e = NULL;
    IWICBitmapFrameEncode *frame = NULL;
    IWICMetadataQueryWriter *writer = NULL;
    IWICBitmapDecoder *d = NULL;
    IWICBitmapFrameDecode *image = NULL;
    IWICMetadataQueryReader *reader = NULL;
    GUID fmt = GUID_WICPixelFormat24bppBGR;
    LARGE_INTEGER zero = {0};
    PROPVARIANT input = {0}, output = {0};
    BYTE pixel[3] = {16, 32, 64};
    char *values[] = {"first", "middle", "last"};
    UINT i;
    printf("WicLate/%s\t", name);
    TRY(CreateStreamOnHGlobal(NULL, TRUE, &s));
    TRY(IWICImagingFactory_CreateEncoder(factory, container, NULL, &e));
    TRY(IWICBitmapEncoder_Initialize(e, s, WICBitmapEncoderNoCache));
    TRY(IWICBitmapEncoder_CreateNewFrame(e, &frame, NULL));
    TRY(IWICBitmapFrameEncode_Initialize(frame, NULL));
    TRY(IWICBitmapFrameEncode_SetSize(frame, 1, 2));
    TRY(IWICBitmapFrameEncode_SetPixelFormat(frame, &fmt));
    TRY(IWICBitmapFrameEncode_GetMetadataQueryWriter(frame, &writer));
    input.vt = VT_LPSTR;
    for (i = 0; i < 3; ++i)
    {
        input.pszVal = values[i];
        printf(" %s=%08lx", values[i], IWICMetadataQueryWriter_SetMetadataByName(writer, path, &input));
        if (i < 2) TRY(IWICBitmapFrameEncode_WritePixels(frame, 1, sizeof(pixel), sizeof(pixel), pixel));
    }
    TRY(IWICBitmapFrameEncode_Commit(frame));
    TRY(IWICBitmapEncoder_Commit(e));
    TRY(IStream_Seek(s, zero, STREAM_SEEK_SET, NULL));
    TRY(IWICImagingFactory_CreateDecoderFromStream(factory, s, NULL, WICDecodeMetadataCacheOnLoad, &d));
    TRY(IWICBitmapDecoder_GetFrame(d, 0, &image));
    TRY(IWICBitmapFrameDecode_GetMetadataQueryReader(image, &reader));
    TRY(IWICMetadataQueryReader_GetMetadataByName(reader, path, &output));
    printf(" result=%u/%s", output.vt, output.vt == VT_LPSTR ? output.pszVal : "-");
done:
    puts("");
    PropVariantClear(&output);
    DROP(reader); DROP(image); DROP(d); DROP(writer); DROP(frame); DROP(e); DROP(s);
}

int main(void)
{
    IWICImagingFactory *factory = NULL;
    if (FAILED(CoInitialize(NULL))) return 2;
    if (FAILED(CoCreateInstance(&CLSID_WICImagingFactory, NULL, CLSCTX_INPROC_SERVER,
                                &IID_IWICImagingFactory, (void **)&factory)))
    {
        CoUninitialize();
        return 2;
    }
    ask(factory, "png", &GUID_ContainerFormatPng, L"/tEXt/{str=Title}");
    ask(factory, "jpeg", &GUID_ContainerFormatJpeg, L"/app1/ifd/{ushort=315}");
    ask(factory, "tiff", &GUID_ContainerFormatTiff, L"/ifd/{ushort=315}");
    DROP(factory);
    CoUninitialize();
    return 0;
}
