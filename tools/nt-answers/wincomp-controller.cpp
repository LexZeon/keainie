// SPDX-License-Identifier: MIT
// Learn：CompositorController、DispatcherQueue、IAsyncAction。用公开 SDK 的类型投影
// 问真 Windows 的编号、回调线程和通知次序。不接窗口，不读取系统 DLL 的内容。
#include <windows.h>
#include <dispatcherqueue.h>
#include <winrt/Windows.Foundation.h>
#include <winrt/Windows.System.h>
#include <winrt/Windows.UI.Composition.h>
#include <winrt/Windows.UI.Composition.Core.h>
#include <winrt/Windows.UI.Composition.Desktop.h>
#include <atomic>
#include <cstdio>

using namespace winrt;
namespace wf=winrt::Windows::Foundation;
using namespace winrt::Windows::UI::Composition;
using Core::CompositorController;

static void pump(DWORD ms)
{
    ULONGLONG end=GetTickCount64()+ms;
    do {
        MSG msg;
        while (PeekMessageW(&msg,nullptr,0,0,PM_REMOVE)) {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        MsgWaitForMultipleObjects(0,nullptr,FALSE,10,QS_ALLINPUT);
    } while (GetTickCount64()<end);
}

static void wait_for(const char *name,wf::IAsyncAction const &action)
{
    ULONGLONG end=GetTickCount64()+5000;
    std::printf("%s initial %d\n",name,int(action.Status()));
    while (action.Status()==wf::AsyncStatus::Started && GetTickCount64()<end) pump(10);
    std::printf("%s final %d error %08lx\n",name,int(action.Status()),long(action.ErrorCode()));
    if (action.Status()==wf::AsyncStatus::Completed) action.GetResults();
}

static void observe()
{
    CompositorController controller;
    auto c=controller.Compositor();
    DWORD caller=GetCurrentThreadId();
    static std::atomic<unsigned> count;
    static std::atomic<bool> commit;
    std::puts("activated");
    wait_for("empty",controller.EnsurePreviousCommitCompletedAsync());
    auto sprite=c.CreateSpriteVisual();
    auto token=controller.CommitNeeded([caller,controller](auto const &,auto const &args) {
        std::printf("needed %u caller %d args %d\n",++count,GetCurrentThreadId()==caller,bool(args));
        if (commit) {
            try {
                controller.Commit();
                std::puts("callback commit ok");
            } catch (hresult_error const &e) {
                std::printf("callback commit %08lx\n",long(e.code()));
            }
        }
    });
    sprite.Opacity(0.1f);
    sprite.Opacity(0.2f);
    std::printf("before pump %u\n",count.load());
    pump(150);
    std::printf("after pump %u\n",count.load());
    controller.Commit();
    wait_for("previous",controller.EnsurePreviousCommitCompletedAsync());
    sprite.Opacity(0.3f);
    controller.Commit();
    pump(150);
    std::printf("early commit %u\n",count.load());
    commit=true;
    sprite.Opacity(0.4f);
    pump(150);
    controller.CommitNeeded(token);
    std::printf("after callback %u\n",count.load());
    sprite.Opacity(0.5f);
    pump(150);
    std::printf("removed %u\n",count.load());
}

int main()
{
    std::setbuf(stdout,nullptr);
    try {
        init_apartment(apartment_type::single_threaded);
        std::printf("ICompositorController %ls\n",to_hstring(guid_of<CompositorController>()).c_str());
        std::printf("IDesktopWindowTarget %ls\n",to_hstring(guid_of<Desktop::DesktopWindowTarget>()).c_str());
        DispatcherQueueOptions options={sizeof(options),DQTYPE_THREAD_CURRENT,DQTAT_COM_NONE};
        winrt::Windows::System::DispatcherQueueController queue{nullptr};
        check_hresult(CreateDispatcherQueueController(options,
                reinterpret_cast<PDISPATCHERQUEUECONTROLLER *>(put_abi(queue))));
        observe();
        wait_for("shutdown",queue.ShutdownQueueAsync());
    } catch (hresult_error const &e) {
        std::printf("error %08lx\n",long(e.code()));
        return 1;
    }
    return 0;
}
