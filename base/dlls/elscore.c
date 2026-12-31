/* SPDX-License-Identifier: MIT
 * elscore.dll：「扩展语言服务」（认是哪种语言、哪种文字，转写）。Windows App SDK 的文本框（WinUIEdit.dll）直接链着它。
 * 照公开文档「Extended Linguistic Services」：这里一样服务都没有，问有哪些就答零个，程序照文档本来就要能应付少一样服务。 */
#include <windows.h>
/* 头文件里声明成「从别处来的」，这里就是那个别处 */
#undef DECLSPEC_IMPORT
#define DECLSPEC_IMPORT __declspec(dllexport)
#include <elscore.h>

BOOL WINAPI DllMain(HINSTANCE self, DWORD why, void *reserved)
{
    (void)reserved;
    if (why == DLL_PROCESS_ATTACH) DisableThreadLibraryCalls(self);
    return TRUE;
}

__declspec(dllexport) HRESULT WINAPI MappingGetServices(MAPPING_ENUM_OPTIONS *options, MAPPING_SERVICE_INFO **services, DWORD *count)
{
    if (options && options->Size != sizeof *options) return E_INVALIDARG;
    if (!services || !count) return E_INVALIDARG;
    *services = NULL;
    *count = 0;
    return S_OK;
}

__declspec(dllexport) HRESULT WINAPI MappingFreeServices(MAPPING_SERVICE_INFO *services)
{
    return services ? S_OK : E_INVALIDARG;
}

/* 下面三个都要先有上面给的服务，或者上一回的结果：都给不出来 */
__declspec(dllexport) HRESULT WINAPI MappingRecognizeText(MAPPING_SERVICE_INFO *service, LPCWSTR text, DWORD length, DWORD index, MAPPING_OPTIONS *options, MAPPING_PROPERTY_BAG *bag)
{
    (void)service; (void)text; (void)length; (void)index; (void)options; (void)bag;
    return E_INVALIDARG;
}

__declspec(dllexport) HRESULT WINAPI MappingDoAction(MAPPING_PROPERTY_BAG *bag, DWORD range, LPCWSTR action)
{
    (void)bag; (void)range; (void)action;
    return E_INVALIDARG;
}

__declspec(dllexport) HRESULT WINAPI MappingFreePropertyBag(MAPPING_PROPERTY_BAG *bag)
{
    (void)bag;
    return E_INVALIDARG;
}
