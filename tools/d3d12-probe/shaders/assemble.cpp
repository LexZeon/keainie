// SPDX-License-Identifier: MIT
// 把 DXIL 的汇编文本（dxc -Fc 出的那种 .ll）装成容器、校验、签名：assemble.exe <dxc 那个文件夹> <进.ll> <出.dxil>。在 CI 的真 Windows 上跑（ask.sh ll）。
// 有些指令微软的编译器自己不生成（取位、插位、带高低两半的乘），别家编译器出的字节码里到处是，只能这样出题。用的是公开接口 IDxcAssembler、IDxcValidator
#include <windows.h>
#include <unknwn.h>
#include <dxcapi.h>
#include <cstdio>
#include <string>
#include <vector>

static const CLSID ASSEMBLER = { 0xd728db68, 0xf903, 0x4f80, { 0x94, 0xcd, 0xdc, 0xcf, 0x76, 0xec, 0x71, 0x51 } }, VALIDATOR = { 0x8ca3e215, 0xf728, 0x4cf3, { 0x8c, 0xdd, 0x88, 0xaf, 0x91, 0x75, 0x87, 0xa1 } },
                   LIBRARY = { 0x6245d6af, 0x66e0, 0x48fd, { 0x80, 0xb4, 0x4d, 0x27, 0x17, 0x96, 0x74, 0x8c } };

static bool failed(IDxcOperationResult *result, const char *what)
{
    HRESULT status = E_FAIL;
    if (result) result->GetStatus(&status);
    if (SUCCEEDED(status)) return false;
    IDxcBlobEncoding *said = NULL;
    if (result) result->GetErrorBuffer(&said);
    printf("error %s %08lx: %.*s\n", what, status, said ? (int)said->GetBufferSize() : 0, said ? (const char *)said->GetBufferPointer() : "");
    return true;
}
int main(int argc, char **argv)
{
    if (argc < 4) return 2;
    std::vector<char> text;
    FILE *in = fopen(argv[2], "rb");
    if (!in) return printf("error 打不开 %s\n", argv[2]), 1;
    for (int c; (c = fgetc(in)) != EOF;) text.push_back((char)c);
    fclose(in);
    typedef HRESULT(__stdcall * Create)(REFCLSID, REFIID, void **);
    SetDllDirectoryA(argv[1]);
    HMODULE compiler = LoadLibraryA("dxcompiler.dll"), signer = LoadLibraryA("dxil.dll");
    Create make = compiler ? (Create)(void *)GetProcAddress(compiler, "DxcCreateInstance") : NULL, make_signer = signer ? (Create)(void *)GetProcAddress(signer, "DxcCreateInstance") : NULL;
    if (!make || !make_signer) return printf("error 没有 dxcompiler.dll 或 dxil.dll\n"), 1;
    IDxcLibrary *library = NULL;
    IDxcAssembler *assembler = NULL;
    IDxcValidator *validator = NULL;
    IDxcBlobEncoding *source = NULL;
    if (FAILED(make(LIBRARY, __uuidof(IDxcLibrary), (void **)&library)) || FAILED(make(ASSEMBLER, __uuidof(IDxcAssembler), (void **)&assembler)) || FAILED(make_signer(VALIDATOR, __uuidof(IDxcValidator), (void **)&validator)))
        return printf("error 拿不到接口\n"), 1;
    if (FAILED(library->CreateBlobWithEncodingFromPinned(text.data(), (UINT32)text.size(), CP_UTF8, &source))) return printf("error 读不进去\n"), 1;
    IDxcOperationResult *made = NULL, *checked = NULL;
    assembler->AssembleToContainer(source, &made);
    if (failed(made, "装配")) return 1;
    IDxcBlob *container = NULL;
    made->GetResult(&container);
    validator->Validate(container, 1 /* DxcValidatorFlags_InPlaceEdit：签名写回原处 */, &checked);
    if (failed(checked, "校验")) return 1;
    FILE *out = fopen(argv[3], "wb");
    if (!out) return 1;
    fwrite(container->GetBufferPointer(), 1, container->GetBufferSize(), out);
    fclose(out);
    return 0;
}
