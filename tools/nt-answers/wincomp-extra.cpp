// SPDX-License-Identifier: MIT
// Learn：Compositor.CreateImplicitAnimationCollection、IGraphicsEffectD2D1Interop、
// Direct2D Flood。Wine 的 IDL 缺这几个接口，真机用公开的 Windows SDK 投影取编号。
// 在同位数的开发者命令行编译，命令见 docs/research/composition.md。
#include <windows.h>
#include <windows.graphics.effects.interop.h>
#include <d2d1effects.h>
#include <winrt/Windows.Foundation.Collections.h>
#include <winrt/Windows.Graphics.Effects.h>
#include <winrt/Windows.UI.Composition.h>
#include <cstdio>
#include <chrono>

namespace comp = winrt::Windows::UI::Composition;
namespace fx = winrt::Windows::Graphics::Effects;
namespace foundation = winrt::Windows::Foundation;

namespace {
using namespace ABI::Windows::Graphics::Effects;

struct Flood : winrt::implements<Flood, fx::IGraphicsEffect, fx::IGraphicsEffectSource, IGraphicsEffectD2D1Interop>
{
    winrt::hstring name{L"Green"};
    winrt::hstring Name() const { return name; }
    void Name(winrt::hstring const &s) { name = s; }
    HRESULT __stdcall GetEffectId(GUID *id) noexcept override
    {
        *id = CLSID_D2D1Flood;
        return S_OK;
    }
    HRESULT __stdcall GetNamedPropertyMapping(LPCWSTR key, UINT *index,
                                             GRAPHICS_EFFECT_PROPERTY_MAPPING *mapping) noexcept override
    {
        if (wcscmp(key, L"Color")) return E_INVALIDARG;
        *index = D2D1_FLOOD_PROP_COLOR;
        *mapping = GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT;
        return S_OK;
    }
    HRESULT __stdcall GetPropertyCount(UINT *count) noexcept override { *count = 1; return S_OK; }
    HRESULT __stdcall GetProperty(UINT index, ABI::Windows::Foundation::IPropertyValue **out) noexcept override
    {
        *out = nullptr;
        if (index != D2D1_FLOOD_PROP_COLOR) return E_INVALIDARG;
        try {
            const float rgba[] = {0, 1, 0, 1};
            auto value = foundation::PropertyValue::CreateSingleArray(rgba);
            return reinterpret_cast<::IUnknown *>(winrt::get_abi(value))->QueryInterface(IID_PPV_ARGS(out));
        } catch (...) { return winrt::to_hresult(); }
    }
    HRESULT __stdcall GetSourceCount(UINT *count) noexcept override { *count = 0; return S_OK; }
    HRESULT __stdcall GetSource(UINT, ABI::Windows::Graphics::Effects::IGraphicsEffectSource **out) noexcept override
    {
        *out = nullptr;
        return E_INVALIDARG;
    }
};
}

// C++/WinRT 把失败转成异常，逐步记下出错的位置和原 HRESULT。
#ifdef _M_IX86
#pragma comment(linker, "/export:probe=_probe")
#endif
extern "C" __declspec(dllexport) HRESULT __cdecl probe(void *compositor, void *sprite, BOOL implicit) noexcept
{
    const char *step = "attach";
#define STEP(x) step = #x; x; std::printf("%s ok\n", step)
    try {
        comp::Compositor c{nullptr};
        comp::SpriteVisual s{nullptr};
        winrt::copy_from_abi(c, compositor);
        winrt::copy_from_abi(s, sprite);
        if (implicit) {
            STEP(auto collection = c.CreateImplicitAnimationCollection());
            STEP(auto animation = c.CreateScalarKeyFrameAnimation());
            STEP(animation.Target(L"Opacity"));
            STEP(animation.InsertExpressionKeyFrame(0, L"this.StartingValue"));
            STEP(animation.InsertExpressionKeyFrame(1, L"this.FinalValue"));
            STEP(animation.Duration(std::chrono::seconds(1)));
            STEP(collection.Insert(L"Opacity", animation));
            STEP(s.ImplicitAnimations(collection));
            STEP(s.Opacity(0.25f));
        } else {
            STEP(auto effect = winrt::make<Flood>());
            STEP(auto factory = c.CreateEffectFactory(effect));
            std::printf("load %d error %08lx\n", int(factory.LoadStatus()), long(factory.ExtendedError()));
            STEP(auto brush = factory.CreateBrush());
            STEP(s.Brush(brush));
        }
        return S_OK;
    } catch (...) {
        HRESULT hr = winrt::to_hresult();
        std::printf("%s %08lx\n", step, hr);
        return hr;
    }
}

#if !defined(_WINDLL) && !defined(WINCOMP_DLL)
// Learn：CreateDispatcherQueueController。单文件也能交给 ask.sh 编成程序，
// 与 DLL 共用题目。这次只问创建和提交，颜色仍由带窗口的 wincomp 题另问。
#include <dispatcherqueue.h>
#include <winrt/Windows.System.h>
#include <winrt/Windows.UI.Composition.Core.h>
int main()
{
    std::setbuf(stdout,nullptr);
    try {
        winrt::init_apartment(winrt::apartment_type::single_threaded);
        DispatcherQueueOptions options{sizeof(options),DQTYPE_THREAD_CURRENT,DQTAT_COM_NONE};
        winrt::Windows::System::DispatcherQueueController queue{nullptr};
        winrt::check_hresult(CreateDispatcherQueueController(options,
                reinterpret_cast<PDISPATCHERQUEUECONTROLLER *>(winrt::put_abi(queue))));
        comp::Core::CompositorController controller;
        auto c = controller.Compositor();
        for (int implicit = 0; implicit <= 1; ++implicit) {
            auto sprite = c.CreateSpriteVisual();
            HRESULT hr = probe(winrt::get_abi(c),winrt::get_abi(sprite),implicit);
            std::printf("probe %d %08lx\n",implicit,hr);
            try {
                controller.Commit();
                std::puts("commit ok");
            } catch (...) {
                std::printf("commit %08lx\n",long(winrt::to_hresult()));
            }
        }
        return 0;
    } catch (...) {
        std::printf("setup %08lx\n",long(winrt::to_hresult()));
        return 1;
    }
}
#endif
