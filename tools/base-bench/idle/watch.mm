// SPDX-License-Identifier: MIT
// 微软 Timeout Detection and Recovery。只给看守线程交号，不创建设备，也不交真命令。
// 先交第二号，第一号还没编完，不能报挂。第一号做完以后第二号一直不回，必须能报挂。
#include "../../../base/d3d12/unix/gpu.mm"
#include <libproc.h>

int main()
{
    std::thread(hang_watch, 0.2, 0.0).detach();
    ticket_sent(2);
    rusage_info_v0 before{}, after{};
    if (proc_pid_rusage(getpid(), RUSAGE_INFO_V0, (rusage_info_t *)&before)) return 2;
    sleep(2);
    if (proc_pid_rusage(getpid(), RUSAGE_INFO_V0, (rusage_info_t *)&after)) return 2;
    if (gpu_hung.load()) return 3;
    auto wakes = after.ri_interrupt_wkups - before.ri_interrupt_wkups;
    printf("前一号未提交，中断唤醒 %llu\n", (unsigned long long)wakes);
    ticket_sent(1);
    ticket_done(1);
    std::unique_lock<std::mutex> guard(done_lock);
    if (!done_changed.wait_for(guard, std::chrono::seconds(3), [] { return gpu_hung.load(); })) return 4;
    guard.unlock();
    return wakes > 10;
}
