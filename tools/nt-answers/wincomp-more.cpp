// SPDX-License-Identifier: MIT
// Learn：Compositor、CompositionGraphicsDevice、CompositionDrawingSurface、KeyFrameAnimation。
// 用公开 SDK 做接口查询、记录异常。每项分开，避免前一个失败盖掉后一个。
#include <windows.h>
#include <dispatcherqueue.h>
#include <roapi.h>
#include <activation.h>
#include <initializer_list>
#include <d3d11.h>
#include <windows.ui.composition.interop.h>
#include <windows.graphics.effects.interop.h>
#include <winrt/Windows.Foundation.Collections.h>
#include <winrt/Windows.Graphics.h>
#include <winrt/Windows.Graphics.DirectX.h>
#include <winrt/Windows.Graphics.Effects.h>
#include <winrt/Windows.System.h>
#include <winrt/Windows.UI.Composition.h>
#include <winrt/Windows.UI.Composition.Core.h>
#include <cstdio>

using namespace winrt;
using namespace winrt::Windows::UI::Composition;
namespace dx = winrt::Windows::Graphics::DirectX;
namespace inter = ABI::Windows::UI::Composition;
template<typename T> void iid(char const *name)
{
    std::printf("%s %ls\n",name,to_hstring(guid_of<T>()).c_str());
}
#define ID(T) iid<T>(#T)
#define COM_ID(T) do { wchar_t value[40]{}; StringFromGUID2(__uuidof(T),value,40); \
    std::printf(#T " %ls\n",value); } while(0)
#define ASK(x) do { try { (void)(x); std::printf(#x " ok\n"); } \
    catch (hresult_error const &e) { std::printf(#x " %08lx\n",long(e.code())); } } while(0)

int main()
{
    std::setbuf(stdout,nullptr);
    try {
        init_apartment(apartment_type::single_threaded);
        ID(ICompositor2); ID(ICompositor3); ID(ICompositor4); ID(ICompositor5); ID(ICompositor6);
        ID(ICompositionGraphicsDevice2); ID(ICompositionGraphicsDevice3);
        ID(ICompositionDrawingSurface2); ID(ICompositionObject2); ID(ICompositionObject3);
        ID(ICompositionSurfaceBrush2); ID(ICompositionSurfaceBrush3); ID(ICompositionPropertySet2);
        ID(ICompositionAnimation2); ID(IKeyFrameAnimation); ID(IImplicitAnimationCollection);
        COM_ID(inter::ICompositionDrawingSurfaceInterop); COM_ID(inter::ICompositionGraphicsDeviceInterop);
        COM_ID(ABI::Windows::Graphics::Effects::IGraphicsEffectD2D1Interop);
        ID(ICompositionEffectFactory); ID(ICompositionEffectBrush);
        ID(ICompositionEffectSourceParameter); ID(ICompositionEffectSourceParameterFactory);
        using Map = winrt::Windows::Foundation::Collections::IMap<hstring,ICompositionAnimationBase>;
        ID(Map);
        // 和 wincomp.c 的 registry 题核对 WindowsRuntime 登记值。
        const wchar_t path[]=L"SOFTWARE\\Microsoft\\WindowsRuntime\\ActivatableClassId\\Windows.UI.Composition.Core.CompositorController";
        for (auto name : {L"Threading",L"TrustLevel"}) {
            DWORD value=0,size=sizeof(value);
            auto error=RegGetValueW(HKEY_LOCAL_MACHINE,path,name,RRF_RT_REG_DWORD,nullptr,&value,&size);
            std::printf("%ls error %ld value %lu\n",name,error,value);
        }
        wchar_t dll[MAX_PATH]{};
        DWORD bytes=sizeof(dll);
        auto error=RegGetValueW(HKEY_LOCAL_MACHINE,path,L"DllPath",RRF_RT_REG_SZ,nullptr,dll,&bytes);
        std::printf("DllPath error %ld %ls\n",error,dll);
        ASK(Core::CompositorController{});
        DispatcherQueueOptions options={sizeof(options),DQTYPE_THREAD_CURRENT,DQTAT_COM_NONE};
        winrt::Windows::System::DispatcherQueueController queue{nullptr};
        check_hresult(CreateDispatcherQueueController(options,
                reinterpret_cast<PDISPATCHERQUEUECONTROLLER *>(put_abi(queue))));
        Core::CompositorController controller;
        auto c=controller.Compositor();
        // registry 段只问过登记表。分开量取工厂和直接激活，不能用 Win32 的 2 代替 HRESULT。
        for (auto name : {L"Windows.UI.Composition.Core.CompositorController",
                          L"Windows.UI.Composition.ExpressionAnimation",
                          L"Windows.UI.Composition.CompositionEffectBrush",
                          L"Windows.UI.Composition.CompositionEffectSourceParameter",
                          L"Windows.UI.Composition.CompositionDrawingSurface",
                          L"Windows.UI.Composition.CompositionGraphicsDevice",
                          L"Windows.UI.Composition.Desktop.DesktopWindowTarget",
                          L"Windows.UI.Composition.ScalarKeyFrameAnimation",
                          L"Windows.Graphics.Capture.GraphicsCaptureItem",
                          L"Windows.Graphics.Imaging.SoftwareBitmap"}) {
            hstring cls{name};
            com_ptr<::IActivationFactory> factory;
            com_ptr<::IInspectable> instance;
            HRESULT f=RoGetActivationFactory(reinterpret_cast<HSTRING>(get_abi(cls)),IID_PPV_ARGS(factory.put()));
            HRESULT a=RoActivateInstance(reinterpret_cast<HSTRING>(get_abi(cls)),instance.put());
            std::printf("%ls factory %08lx activate %08lx\n",name,f,a);
        }
        ASK(c.CreateTargetForCurrentView());
        ASK(c.CreateColorKeyFrameAnimation());
        ASK(c.CreateQuaternionKeyFrameAnimation());
        ASK(c.CreateVector2KeyFrameAnimation());
        ASK(c.CreateVector3KeyFrameAnimation());
        ASK(c.CreateVector4KeyFrameAnimation());
        ASK(c.CreateEffectFactory(nullptr));
        ASK(c.CreateScopedBatch(static_cast<CompositionBatchTypes>(0)));
        ASK(c.GetCommitBatch(static_cast<CompositionBatchTypes>(0)));
        ASK(c.CreateBackdropBrush());
        ASK(c.CreateHostBackdropBrush());
        ASK(c.CreateImplicitAnimationCollection());
        ASK(c.CreateExpressionAnimation(L"("));
        auto keys=c.CreateScalarKeyFrameAnimation();
        std::printf("duration %lld delay %lld iterations %d\n",(long long)keys.Duration().count(),
                    (long long)keys.DelayTime().count(),keys.IterationCount());
        ASK(keys.InsertKeyFrame(-1,1));
        ASK(keys.InsertKeyFrame(2,1));
        auto v=c.CreateSpriteVisual();
        ASK(v.StartAnimation(L"Opacity",keys));
        ASK(v.StartAnimation(L"Bogus",keys));
        ASK(v.StopAnimation(L"Bogus"));
        ASK(v.StartAnimation(L"Opacity",c.CreateExpressionAnimation(L"(")));
        auto batch=c.CreateScopedBatch(CompositionBatchTypes::Animation);
        ASK(batch.End()); ASK(batch.End()); ASK(batch.Resume()); ASK(batch.Suspend());
        auto props=c.CreatePropertySet();
        ASK(props.InsertScalar(L"",1));
        props.InsertScalar(L"Foo",1);
        float f=0;
        std::printf("case %d\n",int(props.TryGetScalar(L"foo",f)));
        ASK(props.InsertVector2(L"Foo",{1,2}));
        auto io=c.as<inter::ICompositorInterop>();
        ICompositionSurface surf{nullptr};
        std::printf("null handle %08lx\n",io->CreateCompositionSurfaceForHandle(nullptr,
                reinterpret_cast<inter::ICompositionSurface **>(put_abi(surf))));
        com_ptr<ID3D11Device> gpu;
        check_hresult(D3D11CreateDevice(nullptr,D3D_DRIVER_TYPE_WARP,nullptr,D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                nullptr,0,D3D11_SDK_VERSION,gpu.put(),nullptr,nullptr));
        auto dev=gpu.as<IDXGIDevice>();
        CompositionGraphicsDevice graphics{nullptr};
        std::printf("null device %08lx\n",io->CreateGraphicsDevice(nullptr,
                reinterpret_cast<inter::ICompositionGraphicsDevice **>(put_abi(graphics))));
        check_hresult(io->CreateGraphicsDevice(dev.get(),reinterpret_cast<inter::ICompositionGraphicsDevice **>(put_abi(graphics))));
        auto draw=[&](float w,float h) {
            auto image=graphics.CreateDrawingSurface({w,h},dx::DirectXPixelFormat::B8G8R8A8UIntNormalized,
                    dx::DirectXAlphaMode::Premultiplied);
            auto size=image.Size();
            std::printf("size %g %g\n",size.Width,size.Height);
            return image;
        };
        ASK(draw(0,0)); ASK(draw(0,8)); ASK(draw(-1,8)); ASK(draw(8.5f,8.1f));
        auto a=draw(64,64).as<inter::ICompositionDrawingSurfaceInterop>();
        auto b=draw(64,64).as<inter::ICompositionDrawingSurfaceInterop>();
        POINT pt{};
        com_ptr<IDXGISurface> update;
        auto begin=[&](auto const &target) {
            update=nullptr;
            check_hresult(target->BeginDraw(nullptr,__uuidof(IDXGISurface),update.put_void(),&pt));
            std::printf("offset %ld %ld\n",pt.x,pt.y);
        };
        ASK(begin(a)); ASK(begin(b)); ASK(check_hresult(a->SuspendDraw()));
        ASK(begin(b)); ASK(check_hresult(b->EndDraw())); ASK(check_hresult(a->ResumeDraw()));
        ASK(check_hresult(a->EndDraw())); ASK(check_hresult(a->EndDraw()));
        ASK(check_hresult(a->Resize({0,0})));
    } catch (hresult_error const &e) {
        std::printf("error %08lx\n",long(e.code()));
        return 1;
    }
    return 0;
}
