// SPDX-License-Identifier: MIT
// Learn：KeyFrameAnimation.Duration、AnimationController.Progress、AnimationStopBehavior。
// 让动画暂停在指定进度，停止后读 Opacity。以同进度的线性曲线作对照，
// 若连线性值也读不出，就不能用这些值推断缺省缓动。全程不建窗口。
#include <windows.h>
#include <dispatcherqueue.h>
#include <winrt/Windows.Foundation.h>
#include <winrt/Windows.System.h>
#include <winrt/Windows.UI.Composition.h>
#include <winrt/Windows.UI.Composition.Core.h>
#include <chrono>
#include <cstdio>
#include <initializer_list>

using namespace winrt;
using namespace winrt::Windows::UI::Composition;
namespace wf = winrt::Windows::Foundation;
using Core::CompositorController;

static void wait_for(wf::IAsyncAction const &done)
{
    auto end=GetTickCount64()+1500;
    while (done.Status()==wf::AsyncStatus::Started && GetTickCount64()<end) {
        MSG msg;
        while (PeekMessageW(&msg,nullptr,0,0,PM_REMOVE)) {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        MsgWaitForMultipleObjects(0,nullptr,FALSE,5,QS_ALLINPUT);
    }
    if (done.Status()!=wf::AsyncStatus::Completed) {
        std::printf("wait %d %08lx\n",int(done.Status()),long(done.ErrorCode()));
        throw hresult_error(E_FAIL);
    }
    done.GetResults();
}

static void flush(CompositorController const &controller)
{
    controller.Commit();
    wait_for(controller.EnsurePreviousCommitCompletedAsync());
}

static void sample(CompositorController const &controller,float t,bool linear)
{
    auto c=controller.Compositor();
    auto visual=c.CreateSpriteVisual();
    visual.Opacity(0.0f);
    auto keys=c.CreateScalarKeyFrameAnimation();
    keys.Duration(std::chrono::seconds(5));
    keys.StopBehavior(AnimationStopBehavior::LeaveCurrentValue);
    keys.InsertKeyFrame(0,0);
    if (linear) keys.InsertKeyFrame(1,1,c.CreateLinearEasingFunction());
    else keys.InsertKeyFrame(1,1);
    visual.StartAnimation(L"Opacity",keys);
    auto player=visual.TryGetAnimationController(L"Opacity");
    if (!player) { std::puts("no controller"); return; }
    player.Pause();
    player.Progress(t);
    flush(controller);
    float progress=player.Progress();
    visual.StopAnimation(L"Opacity");
    flush(controller);
    std::printf("linear %d at %g progress %g opacity %g\n",linear,t,progress,visual.Opacity());
}

int main()
{
    std::setbuf(stdout,nullptr);
    try {
        init_apartment(apartment_type::single_threaded);
        DispatcherQueueOptions options{sizeof(options),DQTYPE_THREAD_CURRENT,DQTAT_COM_NONE};
        winrt::Windows::System::DispatcherQueueController queue{nullptr};
        check_hresult(CreateDispatcherQueueController(options,
                reinterpret_cast<PDISPATCHERQUEUECONTROLLER *>(put_abi(queue))));
        {
            CompositorController controller;
            auto keys=controller.Compositor().CreateScalarKeyFrameAnimation();
            std::printf("duration %lld delay %lld count %d behavior %d stop %d\n",
                    (long long)keys.Duration().count(),(long long)keys.DelayTime().count(),
                    keys.IterationCount(),int(keys.IterationBehavior()),int(keys.StopBehavior()));
            auto empty=controller.EnsurePreviousCommitCompletedAsync();
            flush(controller);
            std::printf("empty after commit %d\n",int(empty.Status()));
            for (float t : {0.125f,0.25f,0.5f,0.75f,0.875f}) {
                sample(controller,t,true);
                sample(controller,t,false);
            }
        }
        wait_for(queue.ShutdownQueueAsync());
    } catch (hresult_error const &e) {
        std::printf("error %08lx\n",long(e.code()));
        return 1;
    }
    return 0;
}
